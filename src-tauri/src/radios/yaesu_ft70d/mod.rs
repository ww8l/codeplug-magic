//! Yaesu FT-70D (`yaesu_ft70d`) — Experimental (#168).
//!
//! The map is CHIRP's `chirp/drivers/ft70.py` (GPLv3-or-later; Dan Smith,
//! Nicolas Pike and Federico Zotti; CHIRP 7dd6b67) held against Yaesu's own
//! programmer for the radio, ADMS-10 1.0.1.0, and the FT-70DR/DE manuals; where
//! they differ the module that follows one says which and why. Nobody here owns
//! an FT-70D: nothing about it has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/yaesu-ft70d.md`.
//!
//! ## The front-panel session
//!
//! The clone is started from the radio's keys. A program is three operator
//! steps on one open port: [BAND] to send the backup, [MODE] (-WAIT-) and
//! Continue for the write, [BAND] for the read-back. The operator is told each
//! step through [`Panel`], which the tests replace with one that presses the
//! mock radio's keys.
//!
//! ⚠ What the mock proves is the session's sequencing against the protocol
//! CHIRP and ADMS-10 speak, not the radio.

pub(crate) mod layout;
pub(crate) mod memory;
pub(crate) mod program;
pub(crate) mod protocol;
pub(crate) mod settings;
pub(crate) mod settings_table;

#[cfg(test)]
mod fake_tests;
#[cfg(all(test, unix))]
mod pty_tests;
#[cfg(test)]
mod oracle;

use std::borrow::Cow;
use std::path::Path;

use serde_json::Value;
use serialport::SerialPort;

use crate::commands::export::SlotChannel;
use crate::models::RadioModel;
use crate::radios::baofeng_uv5r::{chirp_metadata_model, CHIRP_METADATA_MAGIC};
use crate::radios::driver::{
    CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest, ImageProgrammer,
    ImageReader, ImageRestorer, RadioDriver, RadioIdentity, SettingsCapture, SettingsReader, SettingsWriteReport,
    SettingsWriter,
};
use crate::radios::yaesu_ft60::{write_failed, OperatorPanel, Panel};
use layout::{check_image, fix_checksums, CHANNEL_COUNT, HEADER_LEN, IMAGE_LEN};
use protocol::{Patience, CLONE_MODE_STEP, PATIENCE, RCV_STEP, SEND_STEP};

/// The models CHIRP writes in an `.img`'s metadata for this radio.
const CHIRP_MODELS: &[&str] = &["FT-70D"];

pub(crate) struct YaesuFt70d;

pub(crate) static DRIVER: YaesuFt70d = YaesuFt70d;

impl RadioDriver for YaesuFt70d {
    fn key(&self) -> &'static str {
        "yaesu_ft70d"
    }

    fn display_name(&self) -> &'static str {
        "Yaesu FT-70D"
    }

    fn hardware_verified(&self) -> bool {
        false
    }

    fn baud(&self) -> u32 {
        protocol::BAUD
    }

    /// The only thing an FT-70D says to a program is its clone, so identify is
    /// a read — the operator sends from the radio, the app
    /// checks the model code and the checksum. It writes nothing.
    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let image = self.with_session(port, |s| s.read("Identify"))?;
        Ok(identity_of(&image))
    }

    fn connection_hint(&self) -> Option<&'static str> {
        Some(
            "The FT-70D connects with a plain USB cable to its DATA jack, and every transfer is \
             started from the radio's own keys: the app says which key to press, and when.",
        )
    }

    /// The C4FM modes are `ysf_capable`'s.
    fn analog_modes(&self) -> &'static [&'static str] {
        &["FM", "NFM", "AM"]
    }

    fn am_receive_only(&self) -> bool {
        true
    }

    /// The record holds whole kHz and a tuning step that brings the rest back.
    fn unstorable_frequency(&self, rx_mhz: f64) -> Option<String> {
        memory::unstorable((rx_mhz * 1e6).round() as u64)
    }

    /// Whatever the encoder would refuse.
    fn unstorable_channel(&self, c: &crate::models::Channel) -> Option<String> {
        memory::encode_channel(c, "", None, None).err()
    }

    fn memory_options(&self) -> &'static [crate::radios::driver::MemoryOption] {
        memory::OPTIONS
    }

    fn as_image_programmer(&self) -> Option<&dyn ImageProgrammer> {
        Some(self)
    }

    fn as_image_restorer(&self) -> Option<&dyn ImageRestorer> {
        Some(self)
    }

    fn as_settings_reader(&self) -> Option<&dyn SettingsReader> {
        Some(self)
    }

    fn as_settings_writer(&self) -> Option<&dyn SettingsWriter> {
        Some(self)
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

fn identity_of(image: &[u8]) -> RadioIdentity {
    RadioIdentity {
        matched: "FT-70D".to_string(),
        ident_hex: hex(&image[..HEADER_LEN.min(image.len())]),
        ident_ascii: Some(String::from_utf8_lossy(&image[..5.min(image.len())]).into_owned()),
    }
}

// ============================================================
// The session
// ============================================================

pub(crate) struct Session<'a> {
    pub p: &'a mut dyn SerialPort,
    pub panel: &'a dyn Panel,
    pub patience: Patience,
}

impl Session<'_> {
    fn read(&mut self, purpose: &str) -> Result<Vec<u8>, String> {
        let _ = self.p.clear(serialport::ClearBuffer::Input);
        self.panel.say(&format!(
            "{purpose}: if the radio is not showing ADMS — {CLONE_MODE_STEP}. Then {SEND_STEP}. \
             The app is listening."
        ));
        protocol::read_clone(&mut *self.p, self.patience)
    }

    fn write(&mut self, image: &[u8], purpose: &str) -> Result<(), String> {
        check_image(image)?;
        self.panel.wait(&format!(
            "{purpose}: if the radio is not showing ADMS — {CLONE_MODE_STEP}. Then {RCV_STEP} \
             and click Continue."
        ))?;
        protocol::write_clone(&mut *self.p, image, self.patience)
    }

    /// Read the radio back and compare. Non-fatal, but the only evidence there
    /// is: the radio acknowledges a write's header and nothing after it.
    fn verify(&mut self, written: &[u8], purpose: &str) -> (bool, Option<String>) {
        match self.read(purpose) {
            Ok(after) if after == written => (true, None),
            Ok(after) => {
                let differ = after.iter().zip(written).filter(|(a, b)| a != b).count();
                (
                    false,
                    Some(format!(
                        "The read-back differs from what was sent in {differ} bytes{}. Download \
                         again to see what the radio holds.",
                        if codeplug_matches(&after, written) {
                            ", none of them in the memories or banks"
                        } else {
                            ""
                        }
                    )),
                )
            }
            Err(e) => (false, Some(format!("Sent, but the read-back check could not run ({e})."))),
        }
    }

    pub(crate) fn program(&mut self, req: &ImageProgramRequest) -> Result<CodeplugProgramReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = req.backup_dir.join(backup_filename("prewrite", req.label, &stamp));

        let base = self.read("Programming, step 1 of 3 — first, a backup of the radio")?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        // Refused whole, before the operator is asked for anything, if a
        // channel cannot be held.
        let built = program::build_image(req.model, req.channels, req.banks, &base, req.memory_options)?;
        let mut image = built.image;
        let mut warnings = built.warnings;
        let settings_written = match req.settings {
            Some((settings, schema)) => {
                let (n, refused) = settings::apply_settings(&mut image, schema, settings)?;
                warnings.extend(settings::not_written(&refused));
                Some(n)
            }
            None => None,
        };
        warnings.extend(program::menu_warnings(&image));
        fix_checksums(&mut image);

        self.write(&image, "Programming, step 2 of 3 — the write").map_err(|e| write_failed(e, &backup_path))?;
        let (verified, note) = self.verify(&image, "Programming, step 3 of 3 — checking the write");

        Ok(CodeplugProgramReport {
            channels_written: req.channels.len(),
            slots_cleared: CHANNEL_COUNT - req.channels.len(),
            settings_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            channels: program::decode_sample(&image),
            zones_written: 0,
            zones_cleared: 0,
            banks_written: built.banks_written,
            scan_lists_written: 0,
            scan_lists_cleared: 0,
            contacts_written: 0,
            contacts_cleared: 0,
            expected_path: None,
            windows_written: Vec::new(),
            skipped: Vec::new(),
            warnings,
        })
    }

    pub(crate) fn write_settings(
        &mut self,
        settings: &Value,
        schema_json: &str,
        backup_dir: &Path,
    ) -> Result<SettingsWriteReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = backup_dir.join(backup_filename("presettings", "", &stamp));
        let base = self.read("Writing settings, step 1 of 3 — first, a backup of the radio")?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let mut image = base.clone();
        let (fields_written, refused) = settings::apply_settings(&mut image, schema_json, settings)?;
        fix_checksums(&mut image);
        let mut notes: Vec<String> = settings::not_written(&refused).into_iter().collect();
        if image == base {
            notes.push("The radio already holds every value in the profile; nothing was written.".into());
            return Ok(SettingsWriteReport {
                fields_written,
                verified: Some(true),
                note: Some(notes.join(" ")),
                backup_path: backup_path.to_string_lossy().to_string(),
                expected_path: None,
                windows_written: Vec::new(),
            });
        }

        self.write(&image, "Writing settings, step 2 of 3 — the write").map_err(|e| write_failed(e, &backup_path))?;
        let (verified, note) = self.verify(&image, "Writing settings, step 3 of 3 — checking the write");
        notes.extend(note);
        Ok(SettingsWriteReport {
            fields_written,
            verified: Some(verified),
            note: (!notes.is_empty()).then(|| notes.join(" ")),
            backup_path: backup_path.to_string_lossy().to_string(),
            expected_path: None,
            windows_written: Vec::new(),
        })
    }

    /// Read first, write the file, read back. The file must carry the header of
    /// the radio on the cable: its last bytes are the CPU type, the country and
    /// the expansion, and ADMS-10 refuses a pair that differs.
    pub(crate) fn restore(&mut self, file: &[u8]) -> Result<(), String> {
        let image = restore_image(file)?;
        let now = self.read("Restore, step 1 of 3 — checking which radio this is")?;
        if now[..HEADER_LEN] != image[..HEADER_LEN] {
            return Err(format!(
                "This file is from an FT-70D of another region or type (its header is {}, this \
                 radio's {}). Nothing was written.",
                hex(&image[..HEADER_LEN]),
                hex(&now[..HEADER_LEN])
            ));
        }
        self.write(&image, "Restore, step 2 of 3 — the write")?;
        match self.verify(&image, "Restore, step 3 of 3 — checking the write") {
            (true, _) => Ok(()),
            (false, note) => Err(format!(
                "The restore was sent, but not confirmed: {}",
                note.unwrap_or_default()
            )),
        }
    }
}

/// Whether every memory, bank and flag came back as written.
fn codeplug_matches(a: &[u8], b: &[u8]) -> bool {
    let banks = layout::BANK_USED_A..layout::BLOCK_SUMS[0].0;
    let rest = layout::BANK_NAMES_AT..layout::memory_offset(CHANNEL_COUNT);
    a.len() == b.len() && a[banks.clone()] == b[banks] && a[rest.clone()] == b[rest]
}

/// `ft70d-prewrite-my-codeplug-20261227-101500.img`.
pub(crate) fn backup_filename(kind: &str, label: &str, stamp: &impl std::fmt::Display) -> String {
    let mut slug = String::new();
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug.trim_end_matches('-').chars().take(40).collect();
    if slug.is_empty() {
        format!("ft70d-{kind}-{stamp}.img")
    } else {
        format!("ft70d-{kind}-{slug}-{stamp}.img")
    }
}

/// A file picked for restore, as an FT-70D image: CHIRP's metadata trailer is
/// dropped, and the file refused unless CHIRP saved it as an FT-70D. Then the
/// shape, model code and checksum are checked.
pub(crate) fn restore_image(file: &[u8]) -> Result<Cow<'_, [u8]>, String> {
    if file.len() > IMAGE_LEN && file[IMAGE_LEN..].starts_with(CHIRP_METADATA_MAGIC) {
        let model = chirp_metadata_model(&file[IMAGE_LEN + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
            "this file has CHIRP's metadata, but it does not say which radio it came from, so it is \
             not written to one."
                .to_string()
        })?;
        if !CHIRP_MODELS.iter().any(|m| m.eq_ignore_ascii_case(&model)) {
            return Err(format!("CHIRP saved this file as a {model}, not an FT-70D. Pick a backup taken from an FT-70D."));
        }
        let image = &file[..IMAGE_LEN];
        check_image(image)?;
        return Ok(Cow::Borrowed(image));
    }
    check_image(file)?;
    Ok(Cow::Borrowed(file))
}

impl YaesuFt70d {
    fn with_session<T>(&self, port: &str, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
        let mut p = protocol::open_port(port)?;
        let mut s = Session { p: &mut *p, panel: &OperatorPanel, patience: PATIENCE };
        f(&mut s)
    }
}

impl ImageReader for YaesuFt70d {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let image = self.with_session(port, |s| s.read("Backup"))?;
        Ok((identity_of(&image), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        program::decode_sample(image)
    }
}

impl ImageProgrammer for YaesuFt70d {
    /// The settings sit in the same image, and the encoder is a patch.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        self.with_session(port, |s| s.write(image, "Write"))
    }

    fn build_image(&self, model: &RadioModel, channels: &[SlotChannel], base: &[u8]) -> Result<Vec<u8>, String> {
        check_image(base)?;
        program::build_image(model, channels, &[], base, &Default::default()).map(|b| b.image)
    }

    fn program_codeplug(&self, port: &str, req: &ImageProgramRequest) -> Result<CodeplugProgramReport, String> {
        self.with_session(port, |s| s.program(req))
    }
}

impl ImageRestorer for YaesuFt70d {
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        restore_image(image).map(|_| ())
    }

    /// CHIRP's trailer is not sent.
    fn restore_len(&self, image: &[u8]) -> usize {
        restore_image(image).map_or(image.len(), |i| i.len())
    }

    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        self.with_session(port, |s| s.restore(image))
    }
}

impl SettingsReader for YaesuFt70d {
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let image = self.with_session(port, |s| s.read("Read settings"))?;
        let settings = settings::decode_settings(&image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for YaesuFt70d {
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &Path,
    ) -> Result<SettingsWriteReport, String> {
        self.with_session(port, |s| s.write_settings(settings, schema_json, backup_dir))
    }
}
