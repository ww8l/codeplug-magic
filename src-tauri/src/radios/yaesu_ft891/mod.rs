//! Yaesu FT-891 (issue #53): HF/50 MHz all-mode, programmed over live CAT.
//!
//! The first radio here with no clone mode and no card: everything goes
//! record by record over the radio's own USB port, in the published CAT
//! command set (Yaesu's "FT-891 CAT Operation Reference Book"; CHIRP has no
//! FT-891 driver). The app's "image" is therefore a text record of the radio's
//! own CAT answers — see [`image`] — and a write sends only the memories that
//! differ from what the radio was just read to hold.
//!
//! Hardware status (Tim's FT-891, real Windows PC, 2026-11-28 — this module's
//! own code cross-built and run there; `scratchpad/yaesu_ft891/FINDINGS.md`):
//! - **read** proven: every MT/MR/EX answer and every tone, two reads identical;
//! - **write** proven on memory 099: a new memory, TSQL, a rename that keeps
//!   its tone, DCS, and the band edges 0.030-56.000 MHz (outside them the radio
//!   refuses the write; it never stores one silently). Tim's 68 memories and
//!   every menu read back untouched afterwards;
//! - a memory's own narrow, noise blanker, IPO, attenuator and AGC, and that
//!   an `MT` write resets them (2026-12-24, [`options`]);
//! - the tone protocol is NOT the book's — see [`memory::mt_set`] and
//!   [`session::write_memories`];
//! - CAT has **no command that erases a memory** (zero-frequency MW and MT are
//!   both refused), so a program reports the slots it could not clear instead
//!   of claiming it did;
//! - a codeplug programmed through the app itself, memory options included:
//!   Tim, 2026-12-24, from a Mac.

pub(crate) mod cat;
mod ft891_settings_table;
pub(crate) mod image;
pub(crate) mod memory;
pub(crate) mod options;
#[cfg(test)]
mod pc_db;
pub(crate) mod program;
#[cfg(test)]
mod real_dump;
pub(crate) mod session;
pub(crate) mod settings;

use crate::commands::export::SlotChannel;
use crate::models::RadioModel;
use crate::radios::driver::{
    with_restore_hint, CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest,
    ImageProgrammer, ImageReader, ImageRestorer, RadioDriver, RadioIdentity,
};
use image::Ft891Image;

pub(crate) struct YaesuFt891;

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: YaesuFt891 = YaesuFt891;

impl RadioDriver for YaesuFt891 {
    fn key(&self) -> &'static str {
        "yaesu_ft891"
    }

    fn display_name(&self) -> &'static str {
        "Yaesu FT-891"
    }

    fn hardware_verified(&self) -> bool {
        true
    }

    /// The menu default; the real rate is probed (Tim's radio is at 9600).
    fn baud(&self) -> u32 {
        4800
    }

    /// `ID;` only — reads nothing from memory and changes nothing.
    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let (_p, baud) = cat::open(port)?;
        Ok(RadioIdentity {
            matched: format!("FT-891 CAT at {baud}"),
            ident_hex: image::ID_ANSWER.bytes().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "),
            ident_ascii: Some(image::ID_ANSWER.to_string()),
        })
    }

    /// `memory.rs` writes each of these as itself (NFM = the radio's FM-N).
    fn analog_modes(&self) -> &'static [&'static str] {
        &["FM", "NFM", "AM", "USB", "LSB", "CW"]
    }

    fn memory_options(&self) -> &'static [crate::radios::driver::MemoryOption] {
        options::OPTIONS
    }

    fn as_image_programmer(&self) -> Option<&dyn ImageProgrammer> {
        Some(self)
    }

    fn as_image_restorer(&self) -> Option<&dyn ImageRestorer> {
        Some(self)
    }

    fn as_settings_reader(&self) -> Option<&dyn crate::radios::driver::SettingsReader> {
        Some(self)
    }

    /// Settings are their own write — read, back up, the menus that differ, read
    /// back — and a codeplug program leaves the radio's menus as it read them.
    fn as_settings_writer(&self) -> Option<&dyn crate::radios::driver::SettingsWriter> {
        Some(self)
    }
}

pub(crate) fn read_from_radio(port: &str) -> Result<(Box<dyn serialport::SerialPort>, Ft891Image), String> {
    let (mut p, _) = cat::open(port)?;
    let img = session::read_image(&mut *p, &mut |_, _| {})?;
    Ok((p, img))
}

fn not_cleared_warning(slots: &[usize]) -> Option<String> {
    if slots.is_empty() {
        return None;
    }
    let list: Vec<String> = slots.iter().map(|s| format!("{:03}", s + 1)).collect();
    let (what, them) = if slots.len() == 1 { ("memory", "it") } else { ("memories", "them") };
    Some(format!(
        "The radio still holds {what} {} — the codeplug leaves {them} empty, but the FT-891's \
         CAT has no command that erases a memory. Delete {them} on the radio if {} should go.",
        list.join(", "),
        if slots.len() == 1 { "it" } else { "they" }
    ))
}

impl ImageReader for YaesuFt891 {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let (_p, img) = read_from_radio(port)?;
        let id = RadioIdentity {
            matched: "CAT read".to_string(),
            ident_hex: String::new(),
            ident_ascii: Some(image::ID_ANSWER.to_string()),
        };
        Ok((id, img.to_bytes()))
    }

    fn decode_sample(&self, bytes: &[u8]) -> Vec<DecodedChannelSample> {
        Ft891Image::parse(bytes).map(|i| program::decode_sample(&i)).unwrap_or_default()
    }
}

impl ImageProgrammer for YaesuFt891 {
    /// Memories, then the emitted menus (never CAT RATE, RESET or calibration,
    /// whatever the file holds).
    fn upload_image(&self, port: &str, bytes: &[u8]) -> Result<(), String> {
        let target = Ft891Image::parse(bytes)?;
        let (mut p, current) = read_from_radio(port)?;
        let out = session::write_memories(&mut *p, &current, &target, &mut |_, _| {})?;
        let (_, menus_off) = settings::write_menus(&mut *p, &current, &target)?;
        let mut off = out.mismatched;
        off.extend(menus_off);
        if off.is_empty() {
            Ok(())
        } else {
            Err(format!("written, but the read-back differs: {}", off.join("; ")))
        }
    }

    /// CAT has no erase: unused slots keep what they hold, and the report
    /// names them.
    fn clears_unused_slots(&self) -> bool {
        false
    }

    fn build_image(
        &self,
        model: &RadioModel,
        channels: &[SlotChannel],
        base: &[u8],
    ) -> Result<Vec<u8>, String> {
        // The skipped list only reaches the operator through program_codeplug's
        // report; this primitive returns the image alone, as the trait says.
        let base = Ft891Image::parse(base)?;
        Ok(program::build_image(model, channels, &base, &Default::default())?.0.to_bytes())
    }

    /// Read (the backup), patch, write the differences, read each one back —
    /// one CAT session.
    fn program_codeplug(
        &self,
        port: &str,
        req: &ImageProgramRequest,
    ) -> Result<CodeplugProgramReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let slug: String = req
            .label
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
            .collect::<String>()
            .trim_matches('-')
            .to_string();
        let backup_path = req.backup_dir.join(if slug.is_empty() {
            format!("ft891-prewrite-{stamp}.txt")
        } else {
            format!("ft891-prewrite-{slug}-{stamp}.txt")
        });

        let (mut p, base) = read_from_radio(port)?;
        std::fs::write(&backup_path, base.to_bytes())
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let (built, skipped) = program::build_image(req.model, req.channels, &base, req.memory_options)?;

        let out = session::write_memories(&mut *p, &base, &built, &mut |_, _| {}).map_err(|e| {
            with_restore_hint(
                e,
                &backup_path,
                "Keep that file. \"Restore backup…\" in this dialog sends it back over the same \
                 cable — it is the only copy of what was on the radio before this write.",
            )
        })?;

        // What the radio actually holds now — uncleared slots included.
        let (channels, read_note) = match session::read_image(&mut *p, &mut |_, _| {}) {
            Ok(after) => (program::decode_sample(&after), None),
            Err(e) => (program::decode_sample(&built), Some(format!("The final read failed ({e}).")),),
        };
        let note = if out.mismatched.is_empty() {
            read_note
        } else {
            Some(format!("Written, but the read-back differs: {}", out.mismatched.join("; ")))
        };

        Ok(CodeplugProgramReport {
            channels_written: out.written.len(),
            slots_cleared: 0,
            settings_written: None,
            verified: Some(out.mismatched.is_empty()),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            channels,
            zones_written: 0,
            zones_cleared: 0,
            banks_written: 0,
            scan_lists_written: 0,
            scan_lists_cleared: 0,
            contacts_written: 0,
            contacts_cleared: 0,
            expected_path: None,
            windows_written: Vec::new(),
            skipped,
            warnings: not_cleared_warning(&out.not_cleared).into_iter().collect(),
        })
    }
}

impl ImageRestorer for YaesuFt891 {
    fn check_restore_image(&self, bytes: &[u8]) -> Result<(), String> {
        Ft891Image::parse(bytes).map(|_| ())
    }

    /// Memories and the emitted menus, as [`ImageProgrammer::upload_image`].
    fn restore_image(&self, port: &str, bytes: &[u8]) -> Result<(), String> {
        self.upload_image(port, bytes)
    }
}
