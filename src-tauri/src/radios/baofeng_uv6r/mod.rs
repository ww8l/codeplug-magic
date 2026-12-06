//! Baofeng UV-6R (`driver_key = "baofeng_uv6r"`) — Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/uv6r.py` and `baofeng_common.py`
//! (GPLv2-or-later, by Jim Unroe and the CHIRP contributors; CHIRP b63b38d1),
//! and checked against Baofeng's own programmer, UV6R.exe 1.10, which speaks
//! the same handshake and was measured in a VM against a mock radio. Nobody
//! here owns a UV-6R: nothing about it has been confirmed on hardware, so it
//! ships Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv6r.md`.
//!
//! ## Why this is not a UV-5R variant
//!
//! The UV-6R speaks `baofeng_common`'s clone protocol, which the WP970I class
//! already runs on the UV-5R's session code, but it differs where that code is
//! fixed: no read is preceded by an ack (CHIRP `_ack_block = False`), its
//! 8-byte ident follows the map rather than leading it, and the map runs
//! 0x0000-0x2000 with the model's name at 0x1FD0. Nor is it the BTECH UV-5X3's
//! (a 14-byte ident, other settings at other addresses). So it has a module of
//! its own that shares only the UV-5R's block read
//! ([`baofeng_uv5r::read_block`], `baofeng_common._read_block` byte for byte),
//! tone encoding and BCD helpers. Nothing the hardware-verified UV-5R does,
//! and nothing the UV-5X3 does, has changed.
//!
//! ## The clone session (`baofeng_common._download` / `_upload`)
//!
//! 9600 8N1. Identify: the 7-byte magic, answered `06`; `02`, answered with an
//! 8-byte ident `AA … DD` (`AA 36 74 04 00 05 20 DD` = 136-174 / 400-520 MHz);
//! `06`, answered `06`. Read: three probe blocks (0x1E80, 0x1EC0, 0x1FC0; a
//! 0xFF at 0x1FCF flags the "dropped byte" firmware), then 0x0000-0x2000 in
//! 0x40 blocks, each `S hi lo 40` answered `X hi lo 40` and the data, acked
//! `06`. On a dropped-byte radio the last 0x40 is re-read as four 0x10 blocks.
//! Write: identify, read six aux blocks (0x1E80-0x2000), then `X hi lo 10
//! <data>` per 0x10 block, each answered `06`.
//!
//! Baofeng's programmer skips the probe reads and the per-block `06`, and
//! writes only 0x0000-0x1800 (its "Other" dialog writes the band limits and
//! power-on message in a session of its own). Both sessions work on the radio
//! by their authors' accounts; CHIRP's is the one ported here.
//!
//! The image is CHIRP's `.img` body: radio 0x0000-0x2000, then the 8-byte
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

/// CHIRP `MSTRING_UV6R`.
pub(crate) const MAGIC: &[u8; 7] = b"\x50\xBB\xFF\x20\x14\x11\x22";
/// Radio memory, 0x0000-0x2000 (CHIRP `_mem_size`).
pub(crate) const MEM_LEN: usize = 0x2000;
/// The identify reply (CHIRP `_magic_response_length`).
pub(crate) const IDENT_LEN: usize = 8;
/// The whole image: CHIRP's `.img` body.
pub(crate) const IMAGE_LEN: usize = MEM_LEN + IDENT_LEN;
const READ_BLOCK: u8 = 0x40;
/// CHIRP `_send_block_size`.
const WRITE_BLOCK: usize = 0x10;

pub(crate) const CHANNEL_COUNT: usize = 128;
const ENTRY_LEN: usize = 16;
const NAME_BASE: usize = 0x1000;
const NAME_LEN: usize = 7;

/// CHIRP `model_match`: the radio's id string (`firmware_msg.line2`) is one of
/// these …
pub(crate) const FILEID_AT: usize = 0x1FF8;
pub(crate) const FILEIDS: &[&[u8; 8]] = &[b" BF230#1", b" BF230#2"];
/// … and its model name (`sixpoweron_msg.line1`) is "UV-6R".
pub(crate) const MODEL_AT: usize = 0x1FD0;
pub(crate) const MODEL_NAME: &[u8; 5] = b"UV-6R";

/// A radio-address range `[start, end)`.
pub(crate) type Range = (usize, usize);

/// CHIRP `UV6R._ranges`: what its upload writes to a radio whose aux memory
/// differs from the image's.
pub(crate) const RANGES: &[Range] = &[(0x0000, 0x1800), (0x1F40, 0x1F50), (0x1FC0, 0x1FD0), (0x1FE0, 0x1FF0)];
/// What `baofeng_common._upload` writes instead on a dropped-byte radio, or on
/// a (non-BTECH) radio whose aux memory matches the image's — the UV-6R's
/// usual case, since it is a Baofeng.
pub(crate) const RANGES_AUX: &[Range] = &[(0x0000, 0x0DF0), (0x0E00, 0x1800), (0x1E80, 0x2000)];

/// What the app and the README call it.
const DISPLAY_NAME: &str = "Baofeng UV-6R";
const SHORT: &str = "UV-6R";
/// The model name CHIRP writes in an `.img`'s metadata for this radio.
const CHIRP_MODEL: &str = "UV-6R";
/// Backup file-name prefix (`uv6r-prewrite-….img`).
const FILE_PREFIX: &str = "uv6r";

/// The driver.
pub(crate) struct BaofengUv6r;

/// Registry entry.
pub(crate) static DRIVER: BaofengUv6r = BaofengUv6r;

impl RadioDriver for BaofengUv6r {
    fn key(&self) -> &'static str {
        "baofeng_uv6r"
    }

    fn display_name(&self) -> &'static str {
        DISPLAY_NAME
    }

    fn hardware_verified(&self) -> bool {
        false
    }

    fn baud(&self) -> u32 {
        BAUD
    }

    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p)?;
        Ok(identity(&ident))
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

fn identity(ident: &[u8]) -> RadioIdentity {
    RadioIdentity {
        matched: SHORT.to_string(),
        ident_hex: hex(ident),
        // The ident's middle six bytes are the band limits as BCD (Baofeng's
        // programmer shows them so). For the record, not a gate.
        ident_ascii: band_limits_from_ident(ident),
    }
}

/// "136-174, 400-520 MHz" out of `AA 36 74 04 00 05 20 DD`: one byte each for
/// the VHF edges (the hundreds implied), two each for UHF. `None` if it is not
/// BCD.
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
    Some(format!(
        "{}-{}, {}-{} MHz",
        100 + bcd(&ident[1..2])?,
        100 + bcd(&ident[2..3])?,
        bcd(&ident[3..5])?,
        bcd(&ident[5..7])?
    ))
}

impl ImageRestorer for BaofengUv6r {
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        check_restore_image(&restore_image(image)?)
    }

    /// CHIRP's trailer is not sent.
    fn restore_len(&self, image: &[u8]) -> usize {
        restore_image(image).map_or(image.len(), |i| i.len())
    }

    /// The whole backup back, over the ranges CHIRP's upload would write to
    /// this radio, then a read-back of every byte written.
    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        let image = restore_image(image)?;
        check_restore_image(&image)?;
        let mut p = open_port(port)?;
        ident_radio(&mut *p)?;
        let aux = read_aux(&mut *p)?;
        let ranges = upload_ranges(&aux, &image)?;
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
        let ident = reident_with_retry(&mut *p).map_err(unconfirmed)?;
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

impl ImageReader for BaofengUv6r {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p)?;
        let image = download(&mut *p, &ident)?;
        Ok((identity(&ident), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        decode_channels(image).into_iter().map(decoded_to_sample).collect()
    }
}

impl ImageProgrammer for BaofengUv6r {
    /// Yes: the settings sit in the same image, and the encoder is a patch — a
    /// key the profile does not carry stays as the radio had it.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        check_restore_image(image)?;
        let mut p = open_port(port)?;
        ident_radio(&mut *p)?;
        let aux = read_aux(&mut *p)?;
        let ranges = upload_ranges(&aux, image)?;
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
        if base.len() != IMAGE_LEN {
            return Err(format!(
                "base image is {} bytes, not a {SHORT} image ({IMAGE_LEN}).",
                base.len()
            ));
        }
        if channels.len() > CHANNEL_COUNT {
            return Err(format!(
                "{} channels exceed the {SHORT}'s {CHANNEL_COUNT} memories.",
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
        if req.channels.len() > CHANNEL_COUNT {
            return Err(format!(
                "Codeplug has {} programmable channels, but the {SHORT} holds only {CHANNEL_COUNT}.",
                req.channels.len()
            ));
        }
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = req.backup_dir.join(backup_filename("prewrite", req.label, &stamp));

        // 1. Download + back up.
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p)?;
        let base = download(&mut *p, &ident)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;
        check_model(&base, "radio")?;

        // 2. Patch channels, then the profile's settings, into what was read.
        let mut image = base.clone();
        let channels_written = req.channels.len();
        patch_image(req.model, &mut image, req.channels);
        let mut warnings = Vec::new();
        let settings_written = match req.settings {
            Some((settings, schema)) => {
                let settings_json = serde_json::to_string(settings).estr()?;
                let (n, refused) = settings::apply_profile_settings_noting(&mut image, schema, &settings_json)?;
                warnings.extend(settings::not_written(&refused));
                Some(n)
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
        let (verified, note) = write_changed(&mut *p, &base, &image, restore_hint)?;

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
            warnings,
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
    reident_with_retry(p).map_err(&restore_hint)?;
    let aux = read_aux(p).map_err(&restore_hint)?;
    let ranges = upload_ranges(&aux, image)?;
    if let Some(&b) = blocks.iter().find(|&&b| !ranges.iter().any(|&(s, e)| b >= s && b + WRITE_BLOCK <= e)) {
        return Err(format!(
            "this write would change radio memory at 0x{b:04X}, which CHIRP's upload never \
             writes to this radio in its current state. Nothing was written."
        ));
    }
    write_blocks(p, image, &blocks).map_err(&restore_hint)?;
    std::thread::sleep(SETTLE);
    let check = reident_with_retry(p)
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
/// is then refused unless the metadata names the UV-6R. (A file with no
/// trailer is judged on its contents alone.)
pub(crate) fn restore_image(file: &[u8]) -> Result<std::borrow::Cow<'_, [u8]>, String> {
    if file.len() <= IMAGE_LEN || !file[IMAGE_LEN..].starts_with(CHIRP_METADATA_MAGIC) {
        return Ok(std::borrow::Cow::Borrowed(file));
    }
    let model = chirp_metadata_model(&file[IMAGE_LEN + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
        "this file has CHIRP's metadata, but it does not say which radio it came from, so it \
         is not written to one."
            .to_string()
    })?;
    if !model.eq_ignore_ascii_case(CHIRP_MODEL) {
        return Err(format!(
            "CHIRP saved this file as a {model}, not a {SHORT}. Pick a backup taken from a {SHORT}."
        ));
    }
    Ok(std::borrow::Cow::Borrowed(&file[..IMAGE_LEN]))
}

/// The image is [`IMAGE_LEN`] bytes, ends with an ident (`AA … DD`), and is a
/// UV-6R's by CHIRP's own test. A WP970I-class or TD-H3 backup is also 0x2008
/// bytes, so the shape alone does not separate them; the model check does.
pub(crate) fn check_restore_image(image: &[u8]) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        return Err(format!(
            "this file is {} bytes — a {SHORT} backup is exactly {IMAGE_LEN}. Pick a .img taken \
             from a {SHORT} (radio-backups/ also holds images for other radios, which must not \
             be written to this one).",
            image.len()
        ));
    }
    if image[MEM_LEN] != 0xAA || image[IMAGE_LEN - 1] != 0xDD {
        return Err(format!(
            "this file does not end with a {SHORT}'s ident (AA … DD) — it is not a {SHORT} \
             backup image."
        ));
    }
    check_model(image, "file")
}

/// CHIRP's `model_match`: " BF230#1" or " BF230#2" at 0x1FF8, and "UV-6R" at
/// 0x1FD0. `what` says whose image it is ("radio" or "file") in the refusal.
pub(crate) fn check_model(image: &[u8], what: &str) -> Result<(), String> {
    let id = &image[FILEID_AT..FILEID_AT + 8];
    let model = &image[MODEL_AT..MODEL_AT + MODEL_NAME.len()];
    if FILEIDS.iter().any(|f| f.as_slice() == id) && model == MODEL_NAME {
        return Ok(());
    }
    Err(format!(
        "the {what} identifies as \"{}\" / \"{}\", not a {SHORT} (\"UV-6R\" with \" BF230#1\" or \
         \" BF230#2\", which CHIRP checks). Nothing was written: this may be another model, or \
         a firmware nobody has mapped.",
        printable(model),
        printable(id),
    ))
}

pub(crate) fn backup_filename(kind: &str, label: &str, stamp: &impl std::fmt::Display) -> String {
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
        format!("{FILE_PREFIX}-{kind}-{stamp}.img")
    } else {
        format!("{FILE_PREFIX}-{kind}-{slug}-{stamp}.img")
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

/// CHIRP `_do_ident`: returns the 8-byte ident. The magic goes out in one
/// write, as `baofeng_common` sends it.
pub(crate) fn ident_radio(p: &mut dyn SerialPort) -> Result<Vec<u8>, String> {
    let fail = |e: String| {
        format!(
            "{e}. The radio did not answer as a {SHORT} — check the model chosen for this radio, \
             the cable, and that the radio is on."
        )
    };
    let _ = p.clear(ClearBuffer::All);
    write_all(p, MAGIC)?;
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
pub(crate) fn reident_with_retry(p: &mut dyn SerialPort) -> Result<Vec<u8>, String> {
    let mut last = String::new();
    for attempt in 0..5 {
        if attempt > 0 {
            std::thread::sleep(SETTLE.mul_f32(1.5));
        }
        match ident_radio(p) {
            Ok(ident) => return Ok(ident),
            Err(e) => last = e,
        }
    }
    Err(format!(
        "radio did not re-enter clone mode after the previous step ({last}). If the radio \
         rebooted out of clone mode, put it back in clone mode and retry."
    ))
}

/// One block. The UV-6R never acks a read request (CHIRP `_ack_block =
/// False`), which is the UV-5R's read of the first block after an ident.
fn read(p: &mut dyn SerialPort, addr: u16, size: u8) -> Result<Vec<u8>, String> {
    read_block(p, addr, size, true)
}

/// CHIRP `_download`: the three probe blocks, then 0x0000-0x2000, then the
/// ident appended. Returns the whole image.
pub(crate) fn download(p: &mut dyn SerialPort, ident: &[u8]) -> Result<Vec<u8>, String> {
    // "New radios will reply with 'alternative' (aka: bad) data if the Aux
    // memory area is read without first reading a block from another area" —
    // CHIRP reads and discards 0x1E80 first.
    let _ = read(p, 0x1E80, READ_BLOCK)?;
    let _ = read(p, 0x1EC0, READ_BLOCK)?;
    let probe = read(p, 0x1FC0, READ_BLOCK)?;
    let dropped = probe.get(15) == Some(&0xFF);

    let mut image = Vec::with_capacity(IMAGE_LEN);
    let end = if dropped { MEM_LEN - READ_BLOCK as usize } else { MEM_LEN };
    for addr in (0..end).step_by(READ_BLOCK as usize) {
        image.extend(read(p, addr as u16, READ_BLOCK)?);
    }
    if dropped {
        for addr in (end..MEM_LEN).step_by(WRITE_BLOCK) {
            image.extend(read(p, addr as u16, WRITE_BLOCK as u8)?);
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
    let _b0 = read(p, 0x1E80, READ_BLOCK)?;
    let _b1 = read(p, 0x1EC0, READ_BLOCK)?;
    let b2 = read(p, 0x1F00, READ_BLOCK)?;
    let b3 = read(p, 0x1F40, READ_BLOCK)?;
    let b4 = read(p, 0x1F80, READ_BLOCK)?;
    let b5 = read(p, 0x1FC0, READ_BLOCK)?;
    let mut a1 = b2;
    a1.extend_from_slice(&b3[0..32]);
    Ok(Aux { areas: [a1, b3[48..64].to_vec(), b4[16..64].to_vec()], dropped: b5[15] == 0xFF })
}

/// CHIRP `_upload`'s choice of what to write, for this radio and image (the
/// UV-6R's VENDOR is Baofeng, not BTECH).
pub(crate) fn upload_ranges(aux: &Aux, image: &[u8]) -> Result<&'static [Range], String> {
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
    Ok(if aux.dropped || matched { RANGES_AUX } else { RANGES })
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

/// The 7 name cells: CHIRP's character set as typed (lower case included),
/// anything else as a space, unused cells 0xFF (CHIRP and Baofeng's programmer
/// both pad so).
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

/// One 16-byte record: frequencies, tones, power, bandwidth and scan as CHIRP's
/// `set_memory` builds them. Bytes 12 and 13 are `01 FF`, as Baofeng's
/// programmer writes a new channel and as every channel in the radio's own
/// image holds them — S-CODE 1 in byte 12's low nibble (the programmer stores
/// the code itself, 1-15), where CHIRP writes `00 00`, an S-CODE the
/// programmer cannot show. BCL and PTT-ID stay off, as both write them.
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
    m[12] = 0x01;
    m[13] = 0xFF;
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

    fn real_image() -> Vec<u8> {
        settings::tests::real_image()
    }

    #[test]
    fn a_channel_encodes_as_baofengs_programmer_writes_a_new_one() {
        // UV6R.exe 1.10, a new channel at 146.52 MHz, narrow, low power,
        // scan on: `00 20 65 14 00 20 65 14 00 00 00 00 01 FF 01 04` (the
        // measured record, with its pass's power and bandwidth).
        let mut c = chan(146.52);
        c.mode = Some("NFM".into());
        c.power = Some("Low".into());
        let m = encode_channel(&c, false);
        assert_eq!(&m[0..8], &[0x00, 0x20, 0x65, 0x14, 0x00, 0x20, 0x65, 0x14]);
        assert_eq!(m[8..16], [0, 0, 0, 0, 0x01, 0xFF, 1, 0x04]);
        c.mode = Some("FM".into());
        c.power = Some("High".into());
        let m = encode_channel(&c, true);
        assert_eq!(&m[4..8], &[0xFF; 4], "receive-only: no TX frequency");
        assert_eq!(m[12..16], [0x01, 0xFF, 0, 0x44], "the vendor's own new record: wide, high");
    }

    #[test]
    fn the_radios_own_channels_hold_the_bytes_the_encoder_writes() {
        // The same 01 FF in bytes 12-13 of every channel the radio wrote.
        let img = real_image();
        let used: Vec<_> = (0..CHANNEL_COUNT).filter(|&i| img[i * ENTRY_LEN] != 0xFF).collect();
        assert!(!used.is_empty());
        for i in used {
            assert_eq!(img[i * ENTRY_LEN + 12..i * ENTRY_LEN + 14], [0x01, 0xFF], "channel {i}");
        }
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
        // Baofeng's programmer shows 136-174 / 400-520 for this ident.
        let img = real_image();
        assert_eq!(band_limits_from_ident(&img[MEM_LEN..]).as_deref(), Some("136-174, 400-520 MHz"));
        assert_eq!(band_limits_from_ident(&[0xAA; 8]), None);
    }

    #[test]
    fn upload_ranges_follow_chirps_dropped_byte_rules() {
        let image = vec![0u8; IMAGE_LEN];
        let aux = |dropped, same: bool| Aux {
            areas: [vec![u8::from(!same); 0x60], vec![0; 0x10], vec![0; 0x30]],
            dropped,
        };
        // A Baofeng (not BTECH) whose aux matches: the aux area goes too.
        assert_eq!(upload_ranges(&aux(false, true), &image).unwrap(), RANGES_AUX);
        assert_eq!(upload_ranges(&aux(false, false), &image).unwrap(), RANGES);
        assert_eq!(upload_ranges(&aux(true, true), &image).unwrap(), RANGES_AUX);
        assert!(upload_ranges(&aux(true, false), &image).is_err());
    }

    #[test]
    fn restore_needs_the_shape_the_ident_and_the_uv6rs_ids() {
        let img = real_image();
        assert!(check_restore_image(&img).is_ok());
        assert!(check_restore_image(&img[..IMAGE_LEN - 1]).is_err());
        let mut no_ident = img.clone();
        no_ident[IMAGE_LEN - 1] = 0xFF;
        assert!(check_restore_image(&no_ident).is_err());
        let mut fp2 = img.clone();
        fp2[FILEID_AT..FILEID_AT + 8].copy_from_slice(b" BF230#2");
        assert!(check_restore_image(&fp2).is_ok());
        let mut other = img.clone();
        other[MODEL_AT..MODEL_AT + 5].copy_from_slice(b"UV-5R");
        let e = check_restore_image(&other).unwrap_err();
        assert!(e.contains("UV-5R"), "{e}");
        let mut fw = img.clone();
        fw[FILEID_AT..FILEID_AT + 8].copy_from_slice(b" BF230#3");
        assert!(check_restore_image(&fw).is_err());
    }

    #[test]
    fn a_same_length_backup_from_another_radio_is_refused() {
        // A WP970I-class CHIRP image and a TD-H3 backup are both 0x2008 bytes.
        let mut other = vec![0xFFu8; IMAGE_LEN];
        other[MEM_LEN] = 0xAA;
        other[IMAGE_LEN - 1] = 0xDD;
        assert!(check_restore_image(&other).is_err());
    }

    #[test]
    fn chirps_trailer_is_dropped_and_must_name_the_uv6r() {
        let img = real_image();
        let trailer = |model: &str| {
            let json = format!("{{\"rclass\": \"UV6R\", \"vendor\": \"Baofeng\", \"model\": \"{model}\"}}");
            let mut f = img.clone();
            f.extend_from_slice(CHIRP_METADATA_MAGIC);
            f.extend_from_slice(base64(json.as_bytes()).as_bytes());
            f
        };
        let ok = trailer("UV-6R");
        assert_eq!(restore_image(&ok).unwrap().len(), IMAGE_LEN);
        assert!(restore_image(&trailer("UV-5R")).unwrap_err().contains("UV-5R"));
    }

    fn base64(b: &[u8]) -> String {
        const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut s = String::new();
        for c in b.chunks(3) {
            let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
            for i in 0..4 {
                if i <= c.len() {
                    s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    s.push('=');
                }
            }
        }
        s
    }

    #[test]
    fn the_radio_image_decodes_sensibly() {
        let d = decode_channels(&real_image());
        assert!(!d.is_empty());
        assert!(d.iter().all(|c| (136.0..174.0).contains(&c.rx_mhz) || (400.0..520.0).contains(&c.rx_mhz)));
    }

    #[test]
    fn backups_are_named_for_the_uv6r_and_not_the_uv6() {
        let n = backup_filename("prewrite", "My Plan", &"20261205");
        assert_eq!(n, "uv6r-prewrite-my-plan-20261205.img");
        assert!(!n.starts_with("uv6-"), "the UV-5R family's UV-6 prefix is uv6-");
    }
}
