//! BTECH UV-5X3 (`driver_key = "btech_uv5x3"`) and MTC UV-5R-3
//! (`mtc_uv5r3`) — Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/uv5x3.py` and `baofeng_common.py`
//! (GPLv2-or-later, by Jim Unroe and the CHIRP contributors; CHIRP b63b38d1).
//! Nobody here owns one of these radios: nothing about them has been confirmed
//! on hardware, so both ship Experimental and the app warns before every
//! write. See `docs/radios/btech-uv5x3.md`.
//!
//! ## Why this is not a UV-5R variant
//!
//! The clone protocol is `baofeng_common`'s, which the WP970I class already
//! runs on the UV-5R's session code. The UV-5X3 differs where that code is
//! fixed: its identify reply is 14 bytes (the UV-5R session reads at most
//! 12), its map uses radio memory the UV-5R image leaves out (0x1E00-0x1EC0),
//! and its settings sit at UV-5R addresses with other meanings. So it has a
//! module of its own, and shares only the UV-5R's block read
//! ([`baofeng_uv5r::read_block`], `baofeng_common._read_block` byte for byte)
//! and its tone and BCD helpers. Nothing the hardware-verified UV-5R does has
//! changed.
//!
//! ## The clone session (`baofeng_common._download` / `_upload`)
//!
//! 9600 8N1. Identify: the 7-byte magic, answered `06`; `02`, answered with a
//! 14-byte ident `AA … DD` (it carries the band limits); `06`, answered `06`.
//! Read: three probe blocks (0x1E80 with no leading ack, 0x1EC0, 0x1FC0; a
//! 0xFF at 0x1FCF flags the "dropped byte" firmware), then 0x0000-0x2000 in
//! 0x40 blocks, each `S hi lo 40`, answered `06`, `X hi lo 40` and the data,
//! acked `06`. On a dropped-byte radio the last 0x40 is re-read as four 0x10
//! blocks. Write: identify, read six aux blocks (0x1E80-0x2000), then `X hi
//! lo 10 <data>` per 0x10 block, each answered `06`.
//!
//! The image is CHIRP's `.img` body: radio 0x0000-0x2000, then the 14-byte
//! ident. A radio address is its image offset.
//!
//! ⚠ What a mock radio proves here is the port, not the radio.

pub(crate) mod settings;
pub(crate) mod settings_table;

#[cfg(test)]
mod fake_tests;
#[cfg(test)]
mod oracle;

use std::time::Duration;

use serde::Serialize;
use serialport::{ClearBuffer, SerialPort};

use crate::commands::export;
use crate::commands::export::SlotChannel;
use crate::error::MapErrString;
use crate::models::{Channel, RadioModel};
use crate::radios::baofeng_uv5r::{
    chirp_metadata_model, decode_tone_summary, encode_tones, freq_to_lbcd, lbcd_to_u32, read_block,
    CHIRP_METADATA_MAGIC,
};
use crate::radios::driver::{
    CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest, ImageProgrammer, ImageReader,
    ImageRestorer, RadioDriver, RadioIdentity,
};

const BAUD: u32 = 9600;
/// CHIRP `baofeng_common.STIMEOUT`.
const TIMEOUT: Duration = Duration::from_millis(1500);
const ACK: u8 = 0x06;
/// The pause after a full read before the radio is spoken to again, and after
/// a write before it is read back. None in tests: the mock radio needs none.
const SETTLE: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_secs(1) };
/// CHIRP's `time.sleep(0.05)` after each written block.
const WRITE_PAUSE: Duration = if cfg!(test) { Duration::ZERO } else { Duration::from_millis(50) };

/// Radio memory, 0x0000-0x2000 (CHIRP `_mem_size`).
pub(crate) const MEM_LEN: usize = 0x2000;
/// The identify reply (CHIRP `_magic_response_length`).
pub(crate) const IDENT_LEN: usize = 14;
/// The whole image: CHIRP's `.img` body.
pub(crate) const IMAGE_LEN: usize = MEM_LEN + IDENT_LEN;
const READ_BLOCK: u8 = 0x40;
/// CHIRP `_send_block_size`.
const WRITE_BLOCK: usize = 0x10;

pub(crate) const CHANNEL_COUNT: usize = 128;
const ENTRY_LEN: usize = 16;
const NAME_BASE: usize = 0x1000;
const NAME_LEN: usize = 7;
/// Where the firmware string sits (CHIRP `_fw_ver_start`, `firmware_msg`).
pub(crate) const FIRMWARE_AT: usize = 0x1EF0;

/// A radio-address range `[start, end)`.
pub(crate) type Range = (usize, usize);

/// CHIRP `UV5X3._ranges`: what its upload writes on a BTECH radio, and on any
/// radio whose aux memory differs from the image's.
pub(crate) const RANGES: &[Range] = &[
    (0x0000, 0x0DF0),
    (0x0E00, 0x1800),
    (0x1E00, 0x1E70),
    (0x1EE0, 0x1EF0),
    (0x1F60, 0x1F70),
    (0x1F80, 0x1F90),
    (0x1FA0, 0x1FB0),
    (0x1FE0, 0x2000),
];
/// What `baofeng_common._upload` writes instead on a dropped-byte radio, or on
/// a radio of another vendor whose aux memory matches the image's.
pub(crate) const RANGES_AUX: &[Range] = &[(0x0000, 0x0DF0), (0x0E00, 0x1800), (0x1E80, 0x2000)];

/// One model on this map.
pub(crate) struct Variant {
    /// `driver_key`, which is also the folder name.
    pub key: &'static str,
    /// What the app and the README call it.
    pub display_name: &'static str,
    /// Short model name for messages.
    pub short: &'static str,
    /// The identify magic (CHIRP `_magic`). A radio that does not answer it is
    /// not this model and nothing is read or written.
    pub magic: &'static [u8; 7],
    /// The firmware strings at 0x1EF0 CHIRP knows for this model
    /// (`_fileid`). A radio or file holding another is not written to.
    pub firmwares: &'static [&'static [u8; 7]],
    /// CHIRP's `VENDOR == "BTECH"`, which picks the upload ranges.
    pub btech: bool,
    /// The model names CHIRP writes in an `.img`'s metadata for this radio.
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`uv5x3-prewrite-….img`).
    pub file_prefix: &'static str,
    /// [`RadioDriver::hardware_verified`].
    pub hardware_verified: bool,
}

/// CHIRP `MSTRING_UV5X3`.
pub(crate) const MAGIC_UV5X3: &[u8; 7] = b"\x50\x0D\x0C\x20\x16\x03\x28";
/// CHIRP `MSTRING_UV5R3`.
pub(crate) const MAGIC_UV5R3: &[u8; 7] = b"\x50\x0D\x0C\x20\x17\x09\x19";

/// The BTECH UV-5X3.
pub(crate) static UV5X3: Variant = Variant {
    key: "btech_uv5x3",
    display_name: "BTECH UV-5X3",
    short: "UV-5X3",
    magic: MAGIC_UV5X3,
    // CHIRP UV5X3_fp3, fp2, fp1: UVV306, UVV300 and BFB300 originals.
    firmwares: &[b"UVVG306", b"UVVG301", b"UVVG302"],
    btech: true,
    chirp_models: &["UV-5X3"],
    file_prefix: "uv5x3",
    hardware_verified: false,
};

/// Registry entry for the UV-5X3.
pub(crate) static DRIVER: BtechUv5x3 = BtechUv5x3(&UV5X3);

/// Every family member's backup prefix and name, so a restore can refuse a
/// sibling's backup, whose image is exactly the same shape.
const FAMILY_PREFIXES: &[(&str, &str)] = &[("uv5x3", "UV-5X3"), ("uv5r3", "UV-5R-3")];

/// The driver: a [`Variant`] and the shared session code.
pub(crate) struct BtechUv5x3(pub &'static Variant);

/// Every family member, for tests that must cover them all.
#[cfg(test)]
pub(crate) fn family() -> Vec<&'static Variant> {
    vec![&UV5X3, &crate::radios::mtc_uv5r3::VARIANT]
}

impl RadioDriver for BtechUv5x3 {
    fn key(&self) -> &'static str {
        self.0.key
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name
    }

    fn hardware_verified(&self) -> bool {
        self.0.hardware_verified
    }

    fn baud(&self) -> u32 {
        BAUD
    }

    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p, self.0)?;
        Ok(identity(self.0, &ident))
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

    fn as_settings_writer(&self) -> Option<&dyn crate::radios::driver::SettingsWriter> {
        Some(self)
    }
}

fn identity(v: &Variant, ident: &[u8]) -> RadioIdentity {
    RadioIdentity {
        matched: v.short.to_string(),
        ident_hex: hex(ident),
        // The ident's middle twelve bytes are the band limits as BCD digits
        // (`01 30 01 79` = 130-179 MHz). Shown for the record, not a gate.
        ident_ascii: band_limits_from_ident(ident),
    }
}

/// "130-179, 222-225, 400-520 MHz" out of an ident like the test image's
/// `AA 01 30 01 79 02 22 02 25 04 00 05 20 DD`, or `None` if it is not BCD.
fn band_limits_from_ident(ident: &[u8]) -> Option<String> {
    if ident.len() != IDENT_LEN {
        return None;
    }
    let bcd = |b: &[u8]| -> Option<u32> {
        let mut n = 0;
        for &x in b {
            let (hi, lo) = (x >> 4, x & 0x0F);
            if hi > 9 || lo > 9 {
                return None;
            }
            n = n * 100 + u32::from(hi) * 10 + u32::from(lo);
        }
        Some(n)
    };
    let mut bands = Vec::new();
    for i in 0..3 {
        let at = 1 + i * 4;
        bands.push(format!("{}-{}", bcd(&ident[at..at + 2])?, bcd(&ident[at + 2..at + 4])?));
    }
    Some(format!("{} MHz", bands.join(", ")))
}

impl ImageRestorer for BtechUv5x3 {
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        check_restore_image_for(self.0, &restore_image_for(self.0, image)?)
    }

    /// CHIRP's trailer is not sent.
    fn restore_len(&self, image: &[u8]) -> usize {
        restore_image_for(self.0, image).map_or(image.len(), |i| i.len())
    }

    fn check_restore_file_name(&self, file_name: &str) -> Result<(), String> {
        check_restore_file_name_for(self.0, file_name)
    }

    /// The whole backup back, over the ranges CHIRP's upload would write to
    /// this radio, then a read-back of every byte written.
    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        let image = restore_image_for(self.0, image)?;
        check_restore_image_for(self.0, &image)?;
        let v = self.0;
        let mut p = open_port(port)?;
        ident_radio(&mut *p, v)?;
        let aux = read_aux(&mut *p)?;
        let ranges = upload_ranges(v, &aux, &image)?;
        let blocks: Vec<usize> = ranges
            .iter()
            .flat_map(|&(s, e)| (s..e).step_by(WRITE_BLOCK))
            .collect();
        write_blocks(&mut *p, &image, &blocks)?;
        // Every block was acknowledged by now: a read-back that cannot run must
        // say so, or it reads as a restore that never happened.
        let unconfirmed = |e: String| {
            format!(
                "the radio acknowledged every block of the restore, but it could not be read \
                 back to confirm ({e}). Power-cycle the radio and use Download to check it \
                 before restoring again."
            )
        };
        std::thread::sleep(SETTLE);
        let ident = reident_with_retry(&mut *p, v).map_err(unconfirmed)?;
        let back = download(&mut *p, &ident).map_err(unconfirmed)?;
        match compare_blocks(&image, &back, &blocks) {
            None => Ok(()),
            Some(why) => Err(format!(
                "the radio acknowledged the restore, but {why}. The radio does NOT hold this \
                 backup. Power-cycle it and try the restore again."
            )),
        }
    }
}

impl ImageReader for BtechUv5x3 {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p, self.0)?;
        let image = download(&mut *p, &ident)?;
        Ok((identity(self.0, &ident), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        decode_channels(image).into_iter().map(decoded_to_sample).collect()
    }
}

impl ImageProgrammer for BtechUv5x3 {
    /// Yes: the settings sit in the same image, and the encoder is a patch — a
    /// key the profile does not carry stays as the radio had it.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        check_restore_image_for(self.0, image)?;
        let mut p = open_port(port)?;
        ident_radio(&mut *p, self.0)?;
        let aux = read_aux(&mut *p)?;
        let ranges = upload_ranges(self.0, &aux, image)?;
        let blocks: Vec<usize> = ranges
            .iter()
            .flat_map(|&(s, e)| (s..e).step_by(WRITE_BLOCK))
            .collect();
        write_blocks(&mut *p, image, &blocks)
    }

    fn build_image(
        &self,
        model: &RadioModel,
        channels: &[SlotChannel],
        base: &[u8],
    ) -> Result<Vec<u8>, String> {
        let short = self.0.short;
        if base.len() != IMAGE_LEN {
            return Err(format!(
                "base image is {} bytes, not a {short} image ({IMAGE_LEN}).",
                base.len()
            ));
        }
        if channels.len() > CHANNEL_COUNT {
            return Err(format!(
                "{} channels exceed the {short}'s {CHANNEL_COUNT} memories.",
                channels.len()
            ));
        }
        let mut image = base.to_vec();
        patch_image(model, &mut image, channels);
        Ok(image)
    }

    /// Download and back up, patch channels (and the profile's settings) into
    /// that image so every byte not owned goes back as read, write the 0x10
    /// blocks that changed, read back and compare them.
    fn program_codeplug(
        &self,
        port: &str,
        req: &ImageProgramRequest,
    ) -> Result<CodeplugProgramReport, String> {
        let v = self.0;
        if req.channels.len() > CHANNEL_COUNT {
            return Err(format!(
                "Codeplug has {} programmable channels, but the {} holds only {CHANNEL_COUNT}.",
                req.channels.len(),
                v.short
            ));
        }
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = req.backup_dir.join(backup_filename(v, "prewrite", req.label, &stamp));

        // 1. Download + back up.
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p, v)?;
        let base = download(&mut *p, &ident)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;
        check_firmware(v, &base, "radio")?;

        // 2. Patch channels, then the profile's settings, into what was read.
        let mut image = base.clone();
        let channels_written = req.channels.len();
        patch_image(req.model, &mut image, req.channels);
        let settings_written = match req.settings {
            Some((settings, schema)) => {
                let settings_json = serde_json::to_string(settings).estr()?;
                Some(settings::apply_profile_settings_for(v, &mut image, schema, &settings_json)?)
            }
            None => None,
        };

        // 3. Write the blocks that changed, in a fresh session.
        let restore_hint = |e: String| {
            crate::radios::driver::with_restore_hint(
                e,
                &backup_path,
                "Restore it with \"Restore backup…\" in the Program dialog and pick that \
                 file. Do not program again first — a second write would overwrite the \
                 half-written contents with a fresh backup of them.",
            )
        };
        let (verified, note) = write_changed(&mut *p, v, &base, &image, restore_hint)?;

        Ok(CodeplugProgramReport {
            channels_written,
            slots_cleared: CHANNEL_COUNT - channels_written,
            settings_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            channels: decode_channels(&image).into_iter().map(decoded_to_sample).collect(),
            zones_written: 0,
            zones_cleared: 0,
            banks_written: 0,
            scan_lists_written: 0,
            scan_lists_cleared: 0,
            contacts_written: 0,
            contacts_cleared: 0,
            expected_path: None,
            windows_written: Vec::new(),
            skipped: Vec::new(),
            warnings: Vec::new(),
        })
    }
}

/// Steps 3 and 4 of a program or a settings write: write the 0x10 blocks in
/// which `image` differs from `base` (the radio as just read), then read the
/// radio back and compare those blocks. Refuses, before writing anything, a
/// change outside the ranges CHIRP's upload would write to this radio.
///
/// The outer error is a failure before or during the write; the caller has
/// attached its backup to it. The verification is non-fatal: `(false, note)`.
pub(crate) fn write_changed(
    p: &mut dyn SerialPort,
    v: &Variant,
    base: &[u8],
    image: &[u8],
    restore_hint: impl Fn(String) -> String,
) -> Result<(bool, Option<String>), String> {
    let blocks = changed_blocks(base, image);
    if blocks.is_empty() {
        return Ok((true, Some("The radio already held all of this — nothing was written.".into())));
    }
    // The radio may take a moment to answer again after the full read.
    std::thread::sleep(SETTLE);
    reident_with_retry(p, v).map_err(&restore_hint)?;
    let aux = read_aux(p).map_err(&restore_hint)?;
    let ranges = upload_ranges(v, &aux, image)?;
    if let Some(&b) = blocks.iter().find(|&&b| !ranges.iter().any(|&(s, e)| b >= s && b + WRITE_BLOCK <= e)) {
        return Err(format!(
            "this write would change radio memory at 0x{b:04X}, which CHIRP's upload never \
             writes to this radio in its current state. Nothing was written."
        ));
    }
    write_blocks(p, image, &blocks).map_err(&restore_hint)?;
    std::thread::sleep(SETTLE);
    let check = reident_with_retry(p, v)
        .and_then(|ident| download(p, &ident))
        .map(|back| compare_blocks(image, &back, &blocks));
    Ok(match check {
        Ok(None) => (true, None),
        Ok(Some(why)) => (
            false,
            Some(format!(
                "Read-back differs from what was written: {why}. The backup is saved if you \
                 need to revert."
            )),
        ),
        Err(e) => (
            false,
            Some(format!(
                "Write completed, but read-back verification could not run ({e}). \
                 Power-cycle the radio and use Download to confirm."
            )),
        ),
    })
}

// ============================================================
// Restore files
// ============================================================

/// A file picked for restore, as this driver's image. A CHIRP-saved `.img` is
/// this image followed by CHIRP's metadata trailer, which is dropped; the file
/// is then refused unless the metadata names one of this model's
/// [`Variant::chirp_models`]. (Older CHIRP saved no trailer at all; such a
/// file is judged on its contents alone.)
pub(crate) fn restore_image_for<'a>(
    v: &Variant,
    file: &'a [u8],
) -> Result<std::borrow::Cow<'a, [u8]>, String> {
    if file.len() <= IMAGE_LEN || !file[IMAGE_LEN..].starts_with(CHIRP_METADATA_MAGIC) {
        return Ok(std::borrow::Cow::Borrowed(file));
    }
    let model = chirp_metadata_model(&file[IMAGE_LEN + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
        "this file has CHIRP's metadata, but it does not say which radio it came from, so it \
         is not written to one."
            .to_string()
    })?;
    if !v.chirp_models.iter().any(|m| m.eq_ignore_ascii_case(&model)) {
        return Err(format!(
            "CHIRP saved this file as a {model}, not a {}. Pick a backup taken from a {}.",
            v.short, v.short
        ));
    }
    Ok(std::borrow::Cow::Borrowed(&file[..IMAGE_LEN]))
}

/// The image is [`IMAGE_LEN`] bytes, ends with an ident (`AA … DD`), and holds
/// one of this model's firmware strings. A TD-H3 or WP970I-class backup is
/// 0x2008 bytes, so length alone separates them.
pub(crate) fn check_restore_image_for(v: &Variant, image: &[u8]) -> Result<(), String> {
    let short = v.short;
    if image.len() != IMAGE_LEN {
        return Err(format!(
            "this file is {} bytes — a {short} backup is exactly {IMAGE_LEN}. Pick a .img taken \
             from a {short} (radio-backups/ also holds images for other radios, which must not \
             be written to this one).",
            image.len()
        ));
    }
    if image[MEM_LEN] != 0xAA || image[IMAGE_LEN - 1] != 0xDD {
        return Err(format!(
            "this file does not end with a {short}'s ident (AA … DD) — it is not a {short} \
             backup image."
        ));
    }
    check_firmware(v, image, "file")
}

/// The firmware string at 0x1EF0 is one CHIRP knows for this model. `what`
/// says whose image it is ("radio" or "file") in the refusal.
pub(crate) fn check_firmware(v: &Variant, image: &[u8], what: &str) -> Result<(), String> {
    let fw = &image[FIRMWARE_AT..FIRMWARE_AT + 7];
    if v.firmwares.iter().any(|f| f.as_slice() == fw) {
        return Ok(());
    }
    Err(format!(
        "the {what}'s firmware string is \"{}\", which is not one CHIRP knows for the {} ({}). \
         Nothing was written: this may be another model, or a firmware nobody has mapped.",
        printable(fw),
        v.short,
        v.firmwares.iter().map(|f| printable(f.as_slice())).collect::<Vec<_>>().join(", ")
    ))
}

/// A backup this app took from a sibling is the same shape as this model's
/// own; refuse it by the prefix in its name. A name with no family prefix (a
/// CHIRP `.img`, a renamed file) is allowed.
pub(crate) fn check_restore_file_name_for(v: &Variant, file_name: &str) -> Result<(), String> {
    let lower = file_name.to_ascii_lowercase();
    let writer = FAMILY_PREFIXES
        .iter()
        .filter(|(prefix, _)| lower.starts_with(&format!("{prefix}-")))
        .max_by_key(|(prefix, _)| prefix.len());
    match writer {
        Some((prefix, model)) if *prefix != v.file_prefix && *prefix != v.key => Err(format!(
            "{file_name} is a backup this app took from a {model}, not a {}. Its band limits \
             mean something else on this radio, so it is not written here. Pick a {}-… backup.",
            v.short, v.file_prefix
        )),
        _ => Ok(()),
    }
}

pub(crate) fn backup_filename(
    v: &Variant,
    kind: &str,
    label: &str,
    stamp: &impl std::fmt::Display,
) -> String {
    let prefix = v.file_prefix;
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug: String = slug.trim_end_matches('-').chars().take(40).collect();
    if slug.is_empty() {
        format!("{prefix}-{kind}-{stamp}.img")
    } else {
        format!("{prefix}-{kind}-{slug}-{stamp}.img")
    }
}

// ============================================================
// Serial protocol (CHIRP `baofeng_common`)
// ============================================================

pub(crate) fn open_port(port: &str) -> Result<Box<dyn SerialPort>, String> {
    serialport::new(port, BAUD)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(TIMEOUT)
        .open()
        .map_err(|e| format!("could not open {port}: {e}"))
}

fn read_exact(p: &mut dyn SerialPort, n: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; n];
    std::io::Read::read_exact(p, &mut buf)
        .map_err(|e| format!("timed out reading {n} bytes from the radio: {e}"))?;
    Ok(buf)
}

fn write_all(p: &mut dyn SerialPort, data: &[u8]) -> Result<(), String> {
    std::io::Write::write_all(p, data).map_err(|e| format!("serial write failed: {e}"))
}

/// CHIRP `_do_ident`: returns the 14-byte ident. The magic goes out in one
/// write, as `baofeng_common` sends it (the UV-5R's `uv5r.py` sends its magic a
/// byte at a time; this radio's driver does not).
pub(crate) fn ident_radio(p: &mut dyn SerialPort, v: &Variant) -> Result<Vec<u8>, String> {
    let fail = |e: String| {
        format!(
            "{e}. The radio did not answer as a {} — check the model chosen for this radio, the \
             cable, and that the radio is on.",
            v.short
        )
    };
    let _ = p.clear(ClearBuffer::All);
    write_all(p, v.magic)?;
    let ack = read_exact(p, 1).map_err(|e| fail(format!("no response to identify ({e})")))?;
    if ack[0] != ACK {
        return Err(fail(format!("unexpected response 0x{:02X} to identify", ack[0])));
    }
    write_all(p, &[0x02])?;
    let ident = read_exact(p, IDENT_LEN).map_err(|e| fail(format!("no ident ({e})")))?;
    if ident[0] != 0xAA || ident[IDENT_LEN - 1] != 0xDD {
        return Err(fail(format!("unexpected ident {}", hex(&ident))));
    }
    write_all(p, &[ACK])?;
    let ack = read_exact(p, 1).map_err(|e| fail(format!("radio refused clone ({e})")))?;
    if ack[0] != ACK {
        return Err(fail("radio refused clone".into()));
    }
    Ok(ident)
}

/// [`ident_radio`] for the second session of a program, which may find the
/// radio still settling after the first (the UV-5R's retry window).
pub(crate) fn reident_with_retry(p: &mut dyn SerialPort, v: &Variant) -> Result<Vec<u8>, String> {
    let mut last = String::new();
    for attempt in 0..5 {
        if attempt > 0 {
            std::thread::sleep(SETTLE.mul_f32(1.5));
        }
        match ident_radio(p, v) {
            Ok(ident) => return Ok(ident),
            Err(e) => last = e,
        }
    }
    Err(format!(
        "radio did not re-enter clone mode after the previous step ({last}). If the radio \
         rebooted out of clone mode, put it back in clone mode and retry."
    ))
}

/// CHIRP `_download`: the three probe blocks, then 0x0000-0x2000, then the
/// ident appended. Returns the whole image.
pub(crate) fn download(p: &mut dyn SerialPort, ident: &[u8]) -> Result<Vec<u8>, String> {
    // "New radios will reply with 'alternative' (aka: bad) data if the Aux
    // memory area is read without first reading a block from another area" —
    // CHIRP reads and discards 0x1E80 first.
    let _ = read_block(p, 0x1E80, READ_BLOCK, true)?;
    let _ = read_block(p, 0x1EC0, READ_BLOCK, false)?;
    let probe = read_block(p, 0x1FC0, READ_BLOCK, false)?;
    let dropped = probe.get(15) == Some(&0xFF);

    let mut image = Vec::with_capacity(IMAGE_LEN);
    let end = if dropped { MEM_LEN - READ_BLOCK as usize } else { MEM_LEN };
    for addr in (0..end).step_by(READ_BLOCK as usize) {
        image.extend(read_block(p, addr as u16, READ_BLOCK, false)?);
    }
    if dropped {
        for addr in (end..MEM_LEN).step_by(WRITE_BLOCK) {
            image.extend(read_block(p, addr as u16, WRITE_BLOCK as u8, false)?);
        }
    }
    image.extend_from_slice(ident);
    Ok(image)
}

/// What `_get_aux_data_from_radio` reads before every upload.
pub(crate) struct Aux {
    /// 0x1F00-0x1F60, 0x1F70-0x1F80, 0x1F90-0x1FC0.
    areas: [Vec<u8>; 3],
    /// The radio drops the byte at 0x1FCF in 0x40-byte reads.
    pub dropped: bool,
}

pub(crate) fn read_aux(p: &mut dyn SerialPort) -> Result<Aux, String> {
    let _b0 = read_block(p, 0x1E80, READ_BLOCK, true)?;
    let _b1 = read_block(p, 0x1EC0, READ_BLOCK, false)?;
    let b2 = read_block(p, 0x1F00, READ_BLOCK, false)?;
    let b3 = read_block(p, 0x1F40, READ_BLOCK, false)?;
    let b4 = read_block(p, 0x1F80, READ_BLOCK, false)?;
    let b5 = read_block(p, 0x1FC0, READ_BLOCK, false)?;
    let mut a1 = b2;
    a1.extend_from_slice(&b3[0..32]);
    Ok(Aux { areas: [a1, b3[48..64].to_vec(), b4[16..64].to_vec()], dropped: b5[15] == 0xFF })
}

/// CHIRP `_upload`'s choice of what to write, for this radio and image.
pub(crate) fn upload_ranges(v: &Variant, aux: &Aux, image: &[u8]) -> Result<&'static [Range], String> {
    let matched = aux.areas[0] == image[0x1F00..0x1F60]
        && aux.areas[1] == image[0x1F70..0x1F80]
        && aux.areas[2] == image[0x1F90..0x1FC0];
    if aux.dropped && !matched {
        return Err(
            "this radio drops a byte when its aux memory is read, and its aux memory does not \
             match this image's, so CHIRP refuses to write it (\"Image not supported by \
             radio\"). Download from this radio, make the changes, and write back to the same \
             radio. Nothing was written."
                .into(),
        );
    }
    Ok(if aux.dropped || (matched && !v.btech) { RANGES_AUX } else { RANGES })
}

/// Write each 0x10 block at `addrs`, in order, stopping at the first the radio
/// does not acknowledge.
pub(crate) fn write_blocks(p: &mut dyn SerialPort, image: &[u8], addrs: &[usize]) -> Result<(), String> {
    for &addr in addrs {
        let mut frame = vec![b'X', (addr >> 8) as u8, addr as u8, WRITE_BLOCK as u8];
        frame.extend_from_slice(&image[addr..addr + WRITE_BLOCK]);
        write_all(p, &frame)?;
        std::thread::sleep(WRITE_PAUSE);
        let ack = read_exact(p, 1).map_err(|e| {
            format!("no acknowledgement for the block at 0x{addr:04X} ({e}); write stopped there")
        })?;
        if ack[0] != ACK {
            return Err(format!(
                "radio rejected the block at 0x{addr:04X} (answered 0x{:02X}); write stopped there",
                ack[0]
            ));
        }
    }
    Ok(())
}

/// The 0x10 blocks of radio memory that differ between two images.
pub(crate) fn changed_blocks(before: &[u8], after: &[u8]) -> Vec<usize> {
    (0..MEM_LEN)
        .step_by(WRITE_BLOCK)
        .filter(|&a| before[a..a + WRITE_BLOCK] != after[a..a + WRITE_BLOCK])
        .collect()
}

/// `None` when every byte of `blocks` matches, else where it first does not.
fn compare_blocks(want: &[u8], got: &[u8], blocks: &[usize]) -> Option<String> {
    if got.len() < MEM_LEN {
        return Some(format!("only {} bytes were read back", got.len()));
    }
    let mut differing = 0usize;
    let mut first: Option<(usize, u8, u8)> = None;
    for &b in blocks {
        for at in b..b + WRITE_BLOCK {
            if want[at] != got[at] {
                differing += 1;
                first.get_or_insert((at, want[at], got[at]));
            }
        }
    }
    first.map(|(at, w, g)| {
        format!(
            "{differing} byte(s) read back differently, first at radio address 0x{at:04X} \
             (wrote 0x{w:02X}, read back 0x{g:02X})"
        )
    })
}

// ============================================================
// Channels (CHIRP `BaofengCommonHT.get_memory` / `set_memory`)
// ============================================================

/// One memory as decoded from an image.
#[derive(Debug, Clone, Serialize)]
pub struct DecodedChannel {
    pub index: usize,
    pub name: String,
    pub rx_mhz: f64,
    /// `None` = no transmit frequency (CHIRP duplex "off").
    pub tx_mhz: Option<f64>,
    pub tone: String,
    pub power: String,
    pub mode: String,
}

pub(crate) fn decode_channels(image: &[u8]) -> Vec<DecodedChannel> {
    let mut out = Vec::new();
    for i in 0..CHANNEL_COUNT {
        let m = &image[i * ENTRY_LEN..(i + 1) * ENTRY_LEN];
        if m[0] == 0xFF {
            continue; // CHIRP: an empty slot starts with 0xFF
        }
        let rx_mhz = lbcd_to_u32(&m[0..4]) as f64 / 100_000.0;
        let tx_mhz = if m[4..8] == [0xFF; 4] || m[4..8] == [0x00; 4] {
            None
        } else {
            Some(lbcd_to_u32(&m[4..8]) as f64 / 100_000.0)
        };
        let rxtone = u16::from_le_bytes([m[8], m[9]]);
        let txtone = u16::from_le_bytes([m[10], m[11]]);
        let at = NAME_BASE + i * ENTRY_LEN;
        out.push(DecodedChannel {
            index: i,
            name: decode_name(&image[at..at + NAME_LEN]),
            rx_mhz,
            tx_mhz,
            tone: decode_tone_summary(rxtone, txtone),
            power: if m[14] & 0x01 != 0 { "Low" } else { "High" }.to_string(),
            mode: if m[15] & 0x40 != 0 { "FM" } else { "NFM" }.to_string(),
        });
    }
    out
}

/// CHIRP: a 0xFF cell is a space ("the OEM software may have 0xFF mid-name"),
/// trailing spaces trimmed.
fn decode_name(raw: &[u8]) -> String {
    raw.iter()
        .map(|&b| if b == 0xFF || !(0x20..0x7F).contains(&b) { ' ' } else { b as char })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// CHIRP's `VALID_CHARS` beyond letters and digits.
const NAME_PUNCT: &str = "!@#$%^&*()+-=[]:\";'<>?,./";

/// The 7 name cells: CHIRP's character set as typed (lower case included —
/// CHIRP allows it and there is no vendor programmer to say otherwise),
/// anything else as a space, unused cells 0xFF.
fn name_bytes(name: &str) -> [u8; NAME_LEN] {
    let mut out = [0xFFu8; NAME_LEN];
    for (i, ch) in name.chars().take(NAME_LEN).enumerate() {
        out[i] = if ch.is_ascii_alphanumeric() || ch == ' ' || NAME_PUNCT.contains(ch) {
            ch as u8
        } else {
            b' '
        };
    }
    out
}

/// CHIRP's `POWER_LEVELS` are High (0) and Low (1). Medium is Low here, not
/// High: the library is shared with three-level radios, and a channel asked
/// for less than full power should not go out at full power (the UV-17Pro
/// family's rule).
fn lowpower(c: &Channel) -> u8 {
    let p = c.power.as_deref().unwrap_or("");
    let low = ["Low", "Med", "Medium", "Mid"].iter().any(|l| p.eq_ignore_ascii_case(l));
    u8::from(low)
}

/// One 16-byte record, as CHIRP's `set_memory` builds it with no extras: zeros,
/// then frequencies, tones, power, bandwidth and scan. BCL, PTT-ID and S-CODE
/// stay zero, as CHIRP's defaults.
fn encode_channel(c: &Channel, rx_only: bool) -> [u8; ENTRY_LEN] {
    let mut m = [0u8; ENTRY_LEN];
    m[0..4].copy_from_slice(&freq_to_lbcd(c.rx_freq));
    if rx_only {
        m[4..8].fill(0xFF); // CHIRP duplex "off"
    } else {
        m[4..8].copy_from_slice(&freq_to_lbcd(export::tx_frequency(c)));
    }
    let (rxtone, txtone) = encode_tones(c);
    m[8..10].copy_from_slice(&rxtone.to_le_bytes());
    m[10..12].copy_from_slice(&txtone.to_le_bytes());
    m[14] = lowpower(c);
    // Byte 15: bit 6 `wide` (FM), bit 2 `scan`.
    let narrow = c.mode.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("NFM"));
    m[15] = (u8::from(!narrow) << 6) | (1 << 2);
    m
}

/// Lay the channels into their slots; every slot not filled is emptied (CHIRP
/// `set_raw("\xff" * 16)` on the memory and the name). A filled slot's name
/// record keeps its last nine bytes as read: CHIRP writes only the 7 cells.
pub(crate) fn patch_image(model: &RadioModel, image: &mut [u8], slots: &[SlotChannel]) {
    let mut assigned: Vec<Option<&SlotChannel>> = vec![None; CHANNEL_COUNT];
    for s in slots {
        if s.slot < CHANNEL_COUNT {
            assigned[s.slot] = Some(s);
        }
    }
    for (i, slot) in assigned.iter().enumerate() {
        let at = i * ENTRY_LEN;
        let name_at = NAME_BASE + i * ENTRY_LEN;
        match slot {
            Some(s) => {
                let rx_only = matches!(
                    export::channel_fit(&s.channel, model),
                    export::ChannelFit::ReceiveOnly(_)
                );
                image[at..at + ENTRY_LEN].copy_from_slice(&encode_channel(&s.channel, rx_only));
                image[name_at..name_at + NAME_LEN].copy_from_slice(&name_bytes(&s.name));
            }
            None => {
                image[at..at + ENTRY_LEN].fill(0xFF);
                image[name_at..name_at + ENTRY_LEN].fill(0xFF);
            }
        }
    }
}

fn decoded_to_sample(c: DecodedChannel) -> DecodedChannelSample {
    DecodedChannelSample {
        index: c.index,
        name: c.name,
        rx_mhz: c.rx_mhz,
        shift: Some(match c.tx_mhz {
            None => "RX-only".to_string(),
            Some(tx) if (tx - c.rx_mhz).abs() < 1e-9 => String::new(),
            Some(tx) => format!("{:+.3}", tx - c.rx_mhz),
        }),
        tone: c.tone,
        power: c.power,
        mode: Some(c.mode),
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

fn printable(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { '.' })
        .collect::<String>()
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chan(rx: f64) -> Channel {
        Channel { rx_freq: rx, mode: Some("FM".into()), ..Default::default() }
    }

    #[test]
    fn a_channel_encodes_as_chirps_set_memory() {
        let mut c = chan(146.52);
        c.mode = Some("NFM".into());
        c.power = Some("Low".into());
        let m = encode_channel(&c, false);
        assert_eq!(&m[0..8], &[0x00, 0x20, 0x65, 0x14, 0x00, 0x20, 0x65, 0x14]);
        assert_eq!(m[12..16], [0, 0, 1, 0x04]);
        c.mode = Some("FM".into());
        c.power = Some("High".into());
        let m = encode_channel(&c, true);
        assert_eq!(&m[4..8], &[0xFF; 4], "receive-only: no TX frequency");
        assert_eq!(m[14..16], [0, 0x44]);
    }

    #[test]
    fn medium_is_low_and_an_unknown_level_is_high() {
        let mut c = chan(146.52);
        for (p, want) in [("Med", 1), ("Medium", 1), ("Mid", 1), ("High", 0), ("Turbo", 0), ("", 0)] {
            c.power = Some(p.into());
            assert_eq!(lowpower(&c), want, "{p}");
        }
    }

    #[test]
    fn names_keep_chirps_charset_and_pad_with_ff() {
        assert_eq!(name_bytes("Rpt-1"), *b"Rpt-1\xFF\xFF");
        assert_eq!(name_bytes("a_b\u{e9}cdefgh"), *b"a b cde");
    }

    #[test]
    fn the_test_images_ident_reads_as_its_band_limits() {
        let ident = [0xAA, 0x01, 0x30, 0x01, 0x79, 0x02, 0x22, 0x02, 0x25, 0x04, 0x00, 0x05, 0x20, 0xDD];
        assert_eq!(band_limits_from_ident(&ident).as_deref(), Some("130-179, 222-225, 400-520 MHz"));
        assert_eq!(band_limits_from_ident(&[0xAA; 14]), None);
    }

    #[test]
    fn upload_ranges_follow_chirps_vendor_and_dropped_byte_rules() {
        let image = vec![0u8; IMAGE_LEN];
        let aux = |dropped, same: bool| Aux {
            areas: [vec![u8::from(!same); 0x60], vec![0; 0x10], vec![0; 0x30]],
            dropped,
        };
        let mtc = &crate::radios::mtc_uv5r3::VARIANT;
        assert_eq!(upload_ranges(&UV5X3, &aux(false, true), &image).unwrap(), RANGES);
        assert_eq!(upload_ranges(&UV5X3, &aux(false, false), &image).unwrap(), RANGES);
        assert_eq!(upload_ranges(mtc, &aux(false, true), &image).unwrap(), RANGES_AUX);
        assert_eq!(upload_ranges(mtc, &aux(false, false), &image).unwrap(), RANGES);
        assert_eq!(upload_ranges(&UV5X3, &aux(true, true), &image).unwrap(), RANGES_AUX);
        assert!(upload_ranges(&UV5X3, &aux(true, false), &image).is_err());
    }

    #[test]
    fn a_change_outside_chirps_ranges_is_refused_before_anything_is_written() {
        // 0x0DF0-0x0E00 is in neither range set.
        assert!(!RANGES.iter().chain(RANGES_AUX).any(|&(s, e)| 0x0DF0 >= s && 0x0E00 <= e));
        let before = vec![0u8; IMAGE_LEN];
        let mut after = before.clone();
        after[0x0DF5] = 1;
        assert_eq!(changed_blocks(&before, &after), vec![0x0DF0]);
    }

    #[test]
    fn restore_needs_the_shape_the_ident_and_a_known_firmware() {
        let mut img = vec![0xFFu8; IMAGE_LEN];
        img[MEM_LEN] = 0xAA;
        img[IMAGE_LEN - 1] = 0xDD;
        img[FIRMWARE_AT..FIRMWARE_AT + 7].copy_from_slice(b"UVVG301");
        assert!(check_restore_image_for(&UV5X3, &img).is_ok());
        let mtc = &crate::radios::mtc_uv5r3::VARIANT;
        assert!(check_restore_image_for(mtc, &img).is_err(), "not an MTC firmware");
        assert!(check_restore_image_for(&UV5X3, &img[..IMAGE_LEN - 1]).is_err());
        let mut no_ident = img.clone();
        no_ident[IMAGE_LEN - 1] = 0xFF;
        assert!(check_restore_image_for(&UV5X3, &no_ident).is_err());
        assert!(check_restore_file_name_for(&UV5X3, "uv5x3-prewrite-20261205.img").is_ok());
        assert!(check_restore_file_name_for(&UV5X3, "uv5r3-prewrite-20261205.img").is_err());
        assert!(check_restore_file_name_for(&UV5X3, "BTECH_UV-5X3.img").is_ok());
    }

    #[test]
    fn family_prefixes_and_keys_are_unique_and_listed() {
        let mut keys = std::collections::HashSet::new();
        for v in family() {
            assert!(keys.insert(v.key), "{}", v.key);
            assert!(FAMILY_PREFIXES.iter().any(|(p, _)| *p == v.file_prefix), "{}", v.key);
            assert!(!v.hardware_verified, "{} has not been on a radio", v.key);
            assert!(crate::radios::registry::driver_for_key(v.key).is_some(), "{}", v.key);
        }
        assert_eq!(FAMILY_PREFIXES.len(), family().len());
    }
}
