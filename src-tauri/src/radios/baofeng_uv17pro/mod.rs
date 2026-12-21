//! Baofeng UV-17Pro family (`driver_key = "baofeng_uv17pro"` and its
//! siblings) — Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/baofeng_uv17Pro.py` (GPLv2-or-later, by
//! Sander van der Wel, Jim Unroe and the CHIRP contributors; CHIRP b63b38d1).
//! Nobody here owns one of these radios: nothing about them has been confirmed
//! on hardware, so every model ships Experimental and the app warns before
//! every write. See `docs/radios/baofeng-uv17pro-family.md`.
//!
//! One `Variant` per CHIRP class, each in a folder of its own holding a
//! `Variant` and a [`BaofengUv17Pro`] around it (the UV-5R family's pattern).
//! The classes ported here share the UV-17Pro's memory layout and differ only
//! in what CHIRP says differs: the ident string, the length of the `M` reply,
//! the `SEND` frame (so the keystream), the power levels and the bands. The
//! BF-F8HP-PRO, K6 and UV-5R Mini have layouts of their own and are not here.
//!
//! ## The clone session
//!
//! 115200 8N1. The handshake is the BT-9000's (`binteradio_bt9000`, same
//! platform family, hardware-proven there): a 16-byte ident answered with
//! `0x06`, an `F` probe answered with 16 bytes, an `M` query, then a 25-byte
//! `SEND` frame that selects one row of the 20-entry keystream table. Every
//! data byte after that is XORed with the row, with the BT-9000's skip rule.
//! [`binteradio_bt9000::key_for_frame`] — the BT-9000's own derivation of the
//! row from the frame — picks the row CHIRP names (`_encrsym`) for every frame
//! here, which is the one cross-check between the two sources.
//!
//! Blocks are 0x40 bytes: `R hi lo 40` answered with a 4-byte header and 0x40
//! bytes; `W hi lo 40 <data>` answered with `0x06`. The image is four radio
//! segments packed end to end, exactly CHIRP's `.img` body:
//!
//! | radio | length | image | holds |
//! |---|---|---|---|
//! | 0x0000 | 0x8040 | 0x0000 | 1000 channels × 32, then VFO A / B at 0x8000 |
//! | 0x9000 | 0x0040 | 0x8040 | the settings struct |
//! | 0xA000 | 0x02C0 | 0x8080 | ANI, 20 PTT-ID codes, up/down codes, bank names |
//! | 0xD000 | 0x0040 | 0x8340 | nothing CHIRP maps; read and written back |
//!
//! ⚠ What a mock radio proves here is the port, not the radio: the session is
//! tested against a fake that answers the protocol CHIRP believes in.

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
    chirp_metadata_model, decode_tone_summary, encode_tones, freq_to_lbcd, lbcd_to_u32,
    CHIRP_METADATA_MAGIC,
};
use crate::radios::binteradio_bt9000::{apply_xor, key_for_frame};
use crate::radios::driver::{
    CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest, ImageProgrammer, ImageReader,
    ImageRestorer, RadioDriver, RadioIdentity,
};

const BAUD: u32 = 115_200;
const TIMEOUT: Duration = Duration::from_secs(3);
/// A write ACK can take far longer than a read reply on this platform: the
/// BT-9000 took up to 15 s at a flash-erase boundary. Generous on purpose; a
/// timeout mid-write leaves the radio half-written.
const ACK_TIMEOUT: Duration = Duration::from_secs(15);
/// Between one clone session and the next. The BT-9000 needed three seconds
/// after a full read before it answered again; the same headroom here.
pub(crate) const SETTLE: Duration = Duration::from_secs(5);

const ACK: u8 = 0x06;
const CMD_READ: u8 = b'R';
const CMD_WRITE: u8 = b'W';
/// Ends a clone session. CHIRP's `baofeng_uv17Pro.py` never sends it: each of
/// its reads and writes is a session of its own, started by the operator. A
/// program here is three sessions on one port (read, write, read back), and a
/// radio left in clone mode would not answer the next ident. The BT-9000 —
/// the same handshake and keystream, hardware-proven here — and CHIRP's
/// RT-900 (`radtel_rt900.py`, the same keystream) both end with `E`, so this
/// driver does too. Unconfirmed on any UV-17Pro-family radio.
const END: u8 = b'E';
const BLOCK: usize = 0x40;

/// The whole image: CHIRP's `MEM_TOTAL`.
pub(crate) const IMAGE_LEN: usize = 0x8380;

/// One radio segment and where it sits in the image.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Segment {
    pub address: u16,
    pub length: usize,
    pub file_offset: usize,
}

/// CHIRP's `MEM_STARTS` / `MEM_SIZES`, in the order it reads and writes them.
pub(crate) const SEGMENTS: [Segment; 4] = [
    Segment { address: 0x0000, length: 0x8040, file_offset: 0x0000 },
    Segment { address: 0x9000, length: 0x0040, file_offset: 0x8040 },
    Segment { address: 0xA000, length: 0x02C0, file_offset: 0x8080 },
    Segment { address: 0xD000, length: 0x0040, file_offset: 0x8340 },
];

pub(crate) const CHANNEL_COUNT: usize = 1000;
const ENTRY_LEN: usize = 32;
const NAME_AT: usize = 20;
pub(crate) const NAME_LEN: usize = 12;

/// The ident the UV-17Pro and its non-GPS siblings answer (CHIRP `MSTRING_UV17L`).
pub(crate) const IDENT_NORMAL: &[u8; 16] = b"PROGRAMBFNORMALU";
/// The ident the GPS class answers (CHIRP `MSTRING_UV17PROGPS`).
pub(crate) const IDENT_COLORPRO: &[u8; 16] = b"PROGRAMCOLORPROU";

/// The `SEND` frame CHIRP sends for keystream row 1 ("CO 7"), `_encrsym = 1`.
pub(crate) const SEND_ROW1: &[u8; 25] =
    b"SEND\x21\x05\x0D\x01\x01\x01\x04\x11\x08\x05\x0D\x0D\x01\x11\x0F\x09\x12\x09\x10\x04\x00";
/// The UV-5RM Plus's frame, row 13 ("C SL"), `_encrsym = 13`.
pub(crate) const SEND_ROW13: &[u8; 25] =
    b"SEND\x13\x0F\x0D\x13\x0E\x0E\x0E\x0D\x0A\x0E\x0E\x02\x0F\x08\x04\x11\x0C\x00\x0D\x0E\x00";

/// CHIRP's power levels, in stored order: High 0, Low 1.
pub(crate) const POWER_HL: &[&str] = &["High", "Low"];
/// High 0, Low 1, Medium 2 — Medium LAST, as CHIRP lists it and stores it.
pub(crate) const POWER_HLM: &[&str] = &["High", "Low", "Medium"];

/// One model on the UV-17Pro layout.
pub(crate) struct Variant {
    /// `driver_key`, which is also the folder name.
    pub key: &'static str,
    /// What the app and the README call it.
    pub display_name: &'static str,
    /// Short model name for messages.
    pub short: &'static str,
    /// The 16-byte ident; a radio that does not answer it `0x06` is not this
    /// model and nothing is read or written. Shared by siblings, so a sibling on
    /// the cable answers too — pick the model that matches the radio.
    pub ident: &'static [u8; 16],
    /// How many bytes the radio answers to `M` (CHIRP `_magics[1]`): 15, or 7
    /// on the GPS class.
    pub m_len: usize,
    /// The `SEND` frame, which selects the keystream.
    pub send: &'static [u8; 25],
    /// CHIRP's `POWER_LEVELS` labels, in stored order.
    pub power: &'static [&'static str],
    /// CHIRP's `VALID_BANDS`, in Hz, top exclusive as its VFO check reads them.
    /// Used only to refuse a VFO frequency the radio cannot tune.
    pub bands: &'static [(u64, u64)],
    /// CHIRP lists AM among the model's modes. The radio has no AM bit: a
    /// memory in 108-136 MHz is AM because of where it is.
    pub am: bool,
    /// The model names CHIRP writes in an `.img`'s metadata for this radio.
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`uv17pro-prewrite-….img`).
    pub file_prefix: &'static str,
    /// [`RadioDriver::hardware_verified`].
    pub hardware_verified: bool,
}

/// Every family member's backup prefix and name, so a restore can refuse a
/// sibling's backup, whose image is exactly the same shape.
const FAMILY_PREFIXES: &[(&str, &str)] = &[
    ("uv17pro", "UV-17Pro"),
    ("uv21prov2", "UV-21Pro V2"),
    ("uv25", "UV-25"),
    ("uv17rplus", "UV-17R Plus"),
    ("5rm", "5RM"),
    ("p15", "MaxTalker P15"),
    ("mt5rm", "MaxTalker MT-5RM"),
    ("k5plus", "K5-Plus"),
    ("uv5rh", "UV-5RH"),
    ("uv5rmplus", "UV-5RM Plus"),
    ("uv17progps", "UV-17Pro GPS"),
    ("uv21progps", "UV-21Pro GPS"),
    ("uv28plus", "UV-28Plus"),
    ("uv32", "UV-32"),
];

/// CHIRP `UV17Pro.VALID_BANDS`: 136-174, 200-260, 400-520 MHz.
pub(crate) const BANDS_UV17PRO: &[(u64, u64)] =
    &[(136_000_000, 174_000_000), (200_000_000, 260_000_000), (400_000_000, 520_000_000)];
/// The five-band list most of the family has: the air band, 136-174, 200-260,
/// 400-520 and 350-390 MHz.
pub(crate) const BANDS_FIVE: &[(u64, u64)] = &[
    (108_000_000, 135_999_999),
    (136_000_000, 174_000_000),
    (200_000_000, 260_000_000),
    (400_000_000, 520_000_000),
    (350_000_000, 390_000_000),
];
/// CHIRP `UV21ProV2.VALID_BANDS` (also the UV-21Pro GPS and UV-28Plus).
pub(crate) const BANDS_UV21: &[(u64, u64)] = &[
    (108_000_000, 135_999_999),
    (136_000_000, 174_000_000),
    (220_000_000, 260_000_000),
    (350_000_000, 390_000_000),
    (400_000_000, 479_999_999),
    (480_000_000, 520_000_000),
];

/// The driver: a [`Variant`] and the shared session code.
pub(crate) struct BaofengUv17Pro(pub &'static Variant);

/// The UV-17Pro itself.
pub(crate) static UV17PRO: Variant = Variant {
    key: "baofeng_uv17pro",
    display_name: "Baofeng UV-17Pro",
    short: "UV-17Pro",
    ident: IDENT_NORMAL,
    m_len: 15,
    send: SEND_ROW1,
    power: POWER_HL,
    bands: BANDS_UV17PRO,
    am: false,
    chirp_models: &["UV-17Pro"],
    file_prefix: "uv17pro",
    hardware_verified: false,
};

/// Registry entry for the UV-17Pro itself.
pub(crate) static DRIVER: BaofengUv17Pro = BaofengUv17Pro(&UV17PRO);

/// Every family member, for tests that must cover them all.
#[cfg(test)]
pub(crate) fn family() -> Vec<&'static Variant> {
    vec![
        &UV17PRO,
        &crate::radios::baofeng_uv21prov2::VARIANT,
        &crate::radios::baofeng_uv25::VARIANT,
        &crate::radios::baofeng_uv17rplus::VARIANT,
        &crate::radios::baofeng_5rm::VARIANT,
        &crate::radios::maxtalker_p15::VARIANT,
        &crate::radios::maxtalker_mt5rm::VARIANT,
        &crate::radios::baofeng_k5plus::VARIANT,
        &crate::radios::baofeng_uv5rh::VARIANT,
        &crate::radios::baofeng_uv5rmplus::VARIANT,
        &crate::radios::baofeng_uv17progps::VARIANT,
        &crate::radios::baofeng_uv21progps::VARIANT,
        &crate::radios::baofeng_uv28plus::VARIANT,
        &crate::radios::baofeng_uv32::VARIANT,
    ]
}

impl RadioDriver for BaofengUv17Pro {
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

    fn analog_modes(&self) -> &'static [&'static str] {
        if self.0.am {
            &["FM", "NFM", "AM"]
        } else {
            &["FM", "NFM"]
        }
    }

    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, self.0)?;
        end_session(&mut *p);
        Ok(identity(self.0, &hs))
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

fn identity(v: &Variant, hs: &Handshake) -> RadioIdentity {
    RadioIdentity {
        matched: v.short.to_string(),
        ident_hex: hex(&hs.probe),
        // What the radio answers to `M`, for the record. Not a gate: no source
        // says what it should hold.
        ident_ascii: Some(printable(&hs.model)),
    }
}

impl ImageRestorer for BaofengUv17Pro {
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

    /// Every segment back, as CHIRP's upload writes them, then a read-back of
    /// all of them. A restore that cannot be confirmed says so.
    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        let image = restore_image_for(self.0, image)?;
        check_restore_image_for(self.0, &image)?;
        let v = self.0;
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, v)?;
        let all: Vec<Segment> = SEGMENTS.to_vec();
        upload_segments(&mut *p, &hs, &image, &all)?;
        std::thread::sleep(SETTLE);
        // Every block was acknowledged by now: a read-back that cannot run must
        // say so, or it reads as a restore that never happened.
        let unconfirmed = |e: String| {
            format!(
                "the radio acknowledged every block of the restore, but it could not be read \
                 back to confirm ({e}). Power-cycle the radio and use Download to check it \
                 before restoring again."
            )
        };
        let hs = handshake_with_retry(&mut *p, v).map_err(unconfirmed)?;
        let back = download(&mut *p, &hs).map_err(unconfirmed)?;
        match compare_segments(&image, &back, &all) {
            None => Ok(()),
            Some(why) => Err(format!(
                "the radio acknowledged the restore, but {why}. The radio does NOT hold this \
                 backup. Power-cycle it and try the restore again."
            )),
        }
    }
}

impl ImageReader for BaofengUv17Pro {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, self.0)?;
        let image = download(&mut *p, &hs)?;
        Ok((identity(self.0, &hs), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        decode_channels(self.0, image).into_iter().map(decoded_to_sample).collect()
    }
}

impl ImageProgrammer for BaofengUv17Pro {
    /// Yes: a program writes the profile's settings with the channels. The
    /// settings sit in segments the program writes anyway, and the encoder is a
    /// patch — a key the profile does not carry stays as the radio had it.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        check_restore_image_for(self.0, image)?;
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, self.0)?;
        upload_segments(&mut *p, &hs, image, &SEGMENTS)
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
        patch_image(self.0, model, &mut image, channels);
        Ok(image)
    }

    /// Download and back up, patch channels (and the profile's settings) into
    /// that image so every byte not owned goes back as read, write the segments
    /// that changed, read back and compare them.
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
        let hs = handshake(&mut *p, v)?;
        let base = download(&mut *p, &hs)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        // 2. Patch channels, then the profile's settings, into what was read.
        let mut image = base.clone();
        let channels_written = req.channels.len();
        patch_image(v, req.model, &mut image, req.channels);
        let settings_written = match req.settings {
            Some((settings, schema)) => {
                let settings_json = serde_json::to_string(settings).estr()?;
                Some(settings::apply_profile_settings_for(v, &mut image, schema, &settings_json)?)
            }
            None => None,
        };

        // 3. Write the segments that changed, in a fresh session.
        let restore_hint = |e: String| {
            crate::radios::driver::with_restore_hint(
                e,
                &backup_path,
                "Restore it with \"Restore backup…\" in the Program dialog and pick that \
                 file. Do not program again first — a second write would overwrite the \
                 half-written contents with a fresh backup of them.",
            )
        };
        let segments = changed_segments(&base, &image);
        let (verified, note) = if segments.is_empty() {
            (true, Some("The radio already held this codeplug — nothing was written.".into()))
        } else {
            std::thread::sleep(SETTLE);
            let hs = handshake_with_retry(&mut *p, v).map_err(restore_hint)?;
            upload_segments(&mut *p, &hs, &image, &segments).map_err(restore_hint)?;
            // 4. Read back and verify. Non-fatal: every block was acknowledged.
            std::thread::sleep(SETTLE);
            match verify_after_write(&mut *p, v, &image, &segments) {
                Ok(r) => r,
                Err(e) => (
                    false,
                    Some(format!(
                        "Write completed, but read-back verification could not run ({e}). \
                         Power-cycle the radio and use Download to confirm."
                    )),
                ),
            }
        };

        Ok(CodeplugProgramReport {
            channels_written,
            slots_cleared: CHANNEL_COUNT - channels_written,
            settings_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            channels: decode_channels(v, &image).into_iter().map(decoded_to_sample).collect(),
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

// ============================================================
// Restore files
// ============================================================

/// A file picked for restore, as this driver's image. A CHIRP-saved `.img` is
/// this image followed by the model name and CHIRP's metadata trailer; both
/// are dropped, and the file is refused unless the metadata names one of this
/// model's [`Variant::chirp_models`] — the layout alone is shared by every
/// model in the family.
pub(crate) fn restore_image_for<'a>(
    v: &Variant,
    file: &'a [u8],
) -> Result<std::borrow::Cow<'a, [u8]>, String> {
    if file.len() <= IMAGE_LEN {
        return Ok(std::borrow::Cow::Borrowed(file));
    }
    let tail = &file[IMAGE_LEN..];
    let Some(at) = find(tail, CHIRP_METADATA_MAGIC) else {
        return Ok(std::borrow::Cow::Borrowed(file));
    };
    let model = chirp_metadata_model(&tail[at + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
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

pub(crate) fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The image is exactly [`IMAGE_LEN`] bytes. Shape only: there is no ident,
/// serial or checksum in it to say which unit it came from.
pub(crate) fn check_restore_image_for(v: &Variant, image: &[u8]) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        let short = v.short;
        return Err(format!(
            "this file is {} bytes — a {short} backup is exactly {IMAGE_LEN}. Pick a .img taken \
             from a {short} (radio-backups/ also holds images for other radios, which must not \
             be written to this one).",
            image.len()
        ));
    }
    Ok(())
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
            "{file_name} is a backup this app took from a {model}, not a {}. Its power levels \
             and bands mean something else on this radio, so it is not written here. Pick a \
             {}-… backup.",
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
    backup_name(v.file_prefix, kind, label, stamp)
}

/// `prefix-kind-label-stamp.img`, the label slugged and optional.
pub(crate) fn backup_name(
    prefix: &str,
    kind: &str,
    label: &str,
    stamp: &impl std::fmt::Display,
) -> String {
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
// Serial protocol (CHIRP `_do_ident`, `_download`, `_upload`)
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

pub(crate) fn read_exact(p: &mut dyn SerialPort, n: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; n];
    std::io::Read::read_exact(p, &mut buf)
        .map_err(|e| format!("timed out reading {n} bytes from the radio: {e}"))?;
    Ok(buf)
}

pub(crate) fn write_all(p: &mut dyn SerialPort, data: &[u8]) -> Result<(), String> {
    std::io::Write::write_all(p, data).map_err(|e| format!("serial write failed: {e}"))
}

/// An open clone session.
pub(crate) struct Handshake {
    /// The 16 bytes the `F` probe returns.
    pub probe: Vec<u8>,
    /// What the radio answers to `M`.
    pub model: Vec<u8>,
    key: [u8; 4],
}

/// Open a clone session as `v`. Reads no memory.
pub(crate) fn handshake(p: &mut dyn SerialPort, v: &Variant) -> Result<Handshake, String> {
    let _ = p.clear(ClearBuffer::All);
    write_all(p, v.ident)?;
    let ack = read_exact(p, 1).map_err(|e| {
        format!(
            "no answer to the {} clone handshake ({e}). Check the cable, that the radio is \
             switched on, and that the model picked is the radio on the cable.",
            v.short
        )
    })?;
    if ack[0] != ACK {
        return Err(format!(
            "the radio answered the {} clone handshake with 0x{:02X}, not 0x{ACK:02X} — it is \
             not this model, or not ready. Nothing was read or written.",
            v.short, ack[0]
        ));
    }
    write_all(p, b"F")?;
    let probe = read_exact(p, 16)?;
    write_all(p, b"M")?;
    let model = read_exact(p, v.m_len)?;
    write_all(p, v.send)?;
    // CHIRP reads the one-byte answer to SEND and does not look at it.
    read_exact(p, 1)?;
    Ok(Handshake { probe, model, key: key_for_frame(v.send) })
}

/// [`handshake`] for the second session of a program, which may find the radio
/// still busy with the first.
pub(crate) fn handshake_with_retry(p: &mut dyn SerialPort, v: &Variant) -> Result<Handshake, String> {
    let mut last = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(2));
        }
        match handshake(p, v) {
            Ok(hs) => return Ok(hs),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Leave clone mode. Best effort: the session's work is already done.
fn end_session(p: &mut dyn SerialPort) {
    let _ = write_all(p, &[END]);
}

/// Read the whole image: every segment, in CHIRP's order, then end the session.
pub(crate) fn download(p: &mut dyn SerialPort, hs: &Handshake) -> Result<Vec<u8>, String> {
    let mut image = vec![0u8; IMAGE_LEN];
    for seg in SEGMENTS {
        for off in (0..seg.length).step_by(BLOCK) {
            let addr = seg.address + off as u16;
            write_all(p, &[CMD_READ, (addr >> 8) as u8, addr as u8, BLOCK as u8])?;
            let reply = read_exact(p, 4 + BLOCK)
                .map_err(|e| format!("reading radio address 0x{addr:04X}: {e}"))?;
            // Baofeng's own programmers (T6UV, UV-28) refuse a reply whose first
            // byte is not `R`; they do not look at the echoed address, so
            // neither does this. A reply out of step with the request would
            // otherwise land in the backup and in what is written back.
            if reply[0] != CMD_READ {
                return Err(format!(
                    "the radio's reply for address 0x{addr:04X} began 0x{:02X}, not 'R' — the \
                     read is out of step. Nothing was written; power-cycle the radio and try again.",
                    reply[0]
                ));
            }
            let at = seg.file_offset + off;
            let slice = &mut image[at..at + BLOCK];
            slice.copy_from_slice(&reply[4..]);
            apply_xor(slice, &hs.key);
        }
    }
    end_session(p);
    Ok(image)
}

/// Write `segments` of `image`, whole, in CHIRP's order, then end the
/// session. Stops at the first
/// block the radio does not acknowledge: streaming on past a refusal
/// desynchronises the radio's write pointer.
pub(crate) fn upload_segments(
    p: &mut dyn SerialPort,
    hs: &Handshake,
    image: &[u8],
    segments: &[Segment],
) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        return Err(format!(
            "refusing to write a {}-byte image; this radio's image is exactly {IMAGE_LEN}",
            image.len()
        ));
    }
    p.set_timeout(ACK_TIMEOUT)
        .map_err(|e| format!("could not extend the serial timeout for writing: {e}"))?;
    let result = write_blocks(p, hs, image, segments);
    // On success and on a refusal alike: back to the read timeout, and out of
    // clone mode, so whatever this port does next starts from a clean session.
    let _ = p.set_timeout(TIMEOUT);
    end_session(p);
    result
}

/// The block loop of [`upload_segments`]: stop at the first block not acknowledged.
fn write_blocks(
    p: &mut dyn SerialPort,
    hs: &Handshake,
    image: &[u8],
    segments: &[Segment],
) -> Result<(), String> {
    for seg in segments {
        for off in (0..seg.length).step_by(BLOCK) {
            let addr = seg.address + off as u16;
            let at = seg.file_offset + off;
            let mut frame = vec![CMD_WRITE, (addr >> 8) as u8, addr as u8, BLOCK as u8];
            let mut payload = image[at..at + BLOCK].to_vec();
            apply_xor(&mut payload, &hs.key);
            frame.extend_from_slice(&payload);
            write_all(p, &frame)?;
            let ack = read_exact(p, 1).map_err(|e| {
                format!("no acknowledgement for the block at 0x{addr:04X} ({e}); write stopped there")
            })?;
            if ack[0] != ACK {
                return Err(format!(
                    "radio rejected the block at 0x{addr:04X} (answered 0x{:02X}); write \
                     stopped there",
                    ack[0]
                ));
            }
        }
    }
    Ok(())
}

/// The segments whose bytes differ between two images, in CHIRP's order. A
/// segment goes out whole, as CHIRP writes it: nobody has measured whether this
/// radio commits a block written alone in the middle of one.
pub(crate) fn changed_segments(before: &[u8], after: &[u8]) -> Vec<Segment> {
    SEGMENTS
        .iter()
        .copied()
        .filter(|s| {
            let r = s.file_offset..s.file_offset + s.length;
            before[r.clone()] != after[r]
        })
        .collect()
}

/// `None` when every byte of `segments` matches, else where it first does not.
fn compare_segments(want: &[u8], got: &[u8], segments: &[Segment]) -> Option<String> {
    let mut differing = 0usize;
    let mut first: Option<(usize, u8, u8, u16)> = None;
    for s in segments {
        for i in 0..s.length {
            let at = s.file_offset + i;
            if want[at] != got[at] {
                differing += 1;
                first.get_or_insert((at, want[at], got[at], s.address + i as u16));
            }
        }
    }
    first.map(|(_, w, g, addr)| {
        format!(
            "{differing} byte(s) read back differently, first at radio address 0x{addr:04X} \
             (wrote 0x{w:02X}, read back 0x{g:02X})"
        )
    })
}

/// Fresh session, full read, compare exactly the segments written.
pub(crate) fn verify_after_write(
    p: &mut dyn SerialPort,
    v: &Variant,
    intended: &[u8],
    written: &[Segment],
) -> Result<(bool, Option<String>), String> {
    let hs = handshake_with_retry(p, v)?;
    let back = download(p, &hs)?;
    Ok(match compare_segments(intended, &back, written) {
        None => (true, None),
        Some(why) => (
            false,
            Some(format!(
                "Read-back differs from what was written: {why}. The backup is saved if you \
                 need to revert."
            )),
        ),
    })
}

// ============================================================
// Channels (CHIRP `get_memory_common` / `set_memory`)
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

/// The air band, where the radio receives AM whatever the channel says.
fn in_airband(mhz: f64) -> bool {
    (108.0..136.0).contains(&mhz)
}

pub(crate) fn decode_channels(v: &Variant, image: &[u8]) -> Vec<DecodedChannel> {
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
        let power = v.power.get((m[14] & 0x03) as usize).unwrap_or(&v.power[0]).to_string();
        let mode = if in_airband(rx_mhz) {
            "AM"
        } else if m[15] & 0x40 != 0 {
            "NFM"
        } else {
            "FM"
        };
        out.push(DecodedChannel {
            index: i,
            name: decode_name(&m[NAME_AT..NAME_AT + NAME_LEN]),
            rx_mhz,
            tx_mhz,
            tone: decode_tone_summary(rxtone, txtone),
            power,
            mode: mode.to_string(),
        });
    }
    out
}

fn decode_name(raw: &[u8]) -> String {
    raw.iter()
        .map(|&b| if b == 0xFF || b == 0x00 { ' ' } else { b as char })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// CHIRP's `VALID_CHARS`: letters, digits, space and these.
const NAME_PUNCT: &str = "!@#$%^&*()+-=[]:\";'<>?,./";

/// The 12 name cells: CHIRP's character set as typed (lower case included —
/// CHIRP allows it and no vendor programmer has been checked), anything else
/// as a space, unused cells 0xFF.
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

/// The stored power index for the channel's level, by name in the model's own
/// list. An unset or unknown level is High, as on the UV-5R; "Med" and "Mid"
/// are this family's Medium. Medium on a model without it is Low, not High:
/// the library is shared with the three-level models, and a channel asked for
/// less than full power should not be sent out at full power.
fn power_index(v: &Variant, c: &Channel) -> u8 {
    let p = c.power.as_deref().unwrap_or("");
    let p = if p.eq_ignore_ascii_case("Med") || p.eq_ignore_ascii_case("Mid") { "Medium" } else { p };
    let found = v.power.iter().position(|l| l.eq_ignore_ascii_case(p));
    let fallback = if p == "Medium" { v.power.iter().position(|l| *l == "Low") } else { None };
    found.or(fallback).unwrap_or(0) as u8
}

/// One 32-byte record, as CHIRP's `set_memory` builds it with no extras:
/// `00`×16 + `FF`×16, then the name, frequencies, tones, scan on, bandwidth
/// and power. BCL, PTT-ID, S-CODE, scramble and the rest stay zero.
fn encode_channel(v: &Variant, c: &Channel, name: &str, rx_only: bool) -> [u8; ENTRY_LEN] {
    let mut m = [0u8; ENTRY_LEN];
    m[16..].fill(0xFF);
    m[NAME_AT..NAME_AT + NAME_LEN].copy_from_slice(&name_bytes(name));
    m[0..4].copy_from_slice(&freq_to_lbcd(c.rx_freq));
    if rx_only {
        m[4..8].fill(0xFF); // CHIRP duplex "off"
    } else {
        m[4..8].copy_from_slice(&freq_to_lbcd(export::tx_frequency(c)));
    }
    let (rxtone, txtone) = encode_tones(c);
    m[8..10].copy_from_slice(&rxtone.to_le_bytes());
    m[10..12].copy_from_slice(&txtone.to_le_bytes());
    m[14] = power_index(v, c);
    // Byte 15: bit 6 is CHIRP's `wide`, set for NFM (`wide = mode == MODES[0]`,
    // and MODES[0] is "NFM"); bit 2 is scan.
    let narrow = c.mode.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("NFM"));
    m[15] = (u8::from(narrow) << 6) | (1 << 2);
    m
}

/// Lay the channels into their slots; every slot not filled is emptied.
pub(crate) fn patch_image(v: &Variant, model: &RadioModel, image: &mut [u8], slots: &[SlotChannel]) {
    let mut assigned: Vec<Option<&SlotChannel>> = vec![None; CHANNEL_COUNT];
    for s in slots {
        if s.slot < CHANNEL_COUNT {
            assigned[s.slot] = Some(s);
        }
    }
    for (i, slot) in assigned.iter().enumerate() {
        let at = i * ENTRY_LEN;
        let rec = match slot {
            Some(s) => {
                let rx_only = matches!(
                    export::channel_fit(&s.channel, model),
                    export::ChannelFit::ReceiveOnly(_)
                );
                encode_channel(v, &s.channel, &s.name, rx_only)
            }
            None => [0xFF; ENTRY_LEN],
        };
        image[at..at + ENTRY_LEN].copy_from_slice(&rec);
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
    bytes.iter().map(|b| format!("{b:02X}")).collect()
}

pub(crate) fn printable(bytes: &[u8]) -> String {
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
        Channel { rx_freq: rx, ..Default::default() }
    }

    #[test]
    fn every_send_frame_selects_the_row_chirp_names() {
        // CHIRP `_encrsym`: 1 for the UV-17Pro's frame, 13 for the UV-5RM Plus's.
        use crate::radios::binteradio_bt9000::ENCRYPT_STRINGS;
        assert_eq!(&key_for_frame(SEND_ROW1), ENCRYPT_STRINGS[1]);
        assert_eq!(&key_for_frame(SEND_ROW13), ENCRYPT_STRINGS[13]);
        for v in family() {
            let row = if v.send == SEND_ROW13 { 13 } else { 1 };
            assert_eq!(&key_for_frame(v.send), ENCRYPT_STRINGS[row], "{}", v.key);
        }
    }

    #[test]
    fn segments_pack_into_chirps_image() {
        let mut at = 0;
        for s in SEGMENTS {
            assert_eq!(s.file_offset, at);
            assert_eq!(s.length % BLOCK, 0);
            at += s.length;
        }
        assert_eq!(at, IMAGE_LEN);
    }

    #[test]
    fn a_channel_encodes_as_chirps_set_memory() {
        let mut c = chan(146.52);
        c.mode = Some("NFM".into());
        c.power = Some("Low".into());
        let m = encode_channel(&UV17PRO, &c, "Simplex", false);
        assert_eq!(&m[0..4], &[0x00, 0x20, 0x65, 0x14]);
        assert_eq!(&m[4..8], &[0x00, 0x20, 0x65, 0x14]);
        assert_eq!(m[14], 1);
        assert_eq!(m[15], 0x44);
        assert_eq!(&m[16..20], &[0xFF; 4]);
        assert_eq!(&m[20..32], b"Simplex\xFF\xFF\xFF\xFF\xFF");
        let rx_only = encode_channel(&UV17PRO, &c, "X", true);
        assert_eq!(&rx_only[4..8], &[0xFF; 4]);
    }

    #[test]
    fn medium_is_stored_last() {
        let v = &crate::radios::baofeng_5rm::VARIANT;
        let mut c = chan(146.52);
        for (label, want) in [("High", 0), ("Low", 1), ("Med", 2), ("Medium", 2), ("", 0)] {
            c.power = Some(label.into());
            assert_eq!(power_index(v, &c), want, "{label}");
        }
        c.power = Some("Medium".into());
        assert_eq!(power_index(&UV17PRO, &c), 1, "Medium on a two-level model is Low");
        c.power = Some("Mid".into());
        assert_eq!(power_index(&UV17PRO, &c), 1, "so is Mid");
        c.power = Some("Turbo".into());
        assert_eq!(power_index(&UV17PRO, &c), 0, "an unknown level is High");
    }

    #[test]
    fn restore_takes_our_image_and_refuses_a_sibling_by_name() {
        let img = vec![0xFFu8; IMAGE_LEN];
        assert!(check_restore_image_for(&UV17PRO, &restore_image_for(&UV17PRO, &img).unwrap()).is_ok());
        assert!(check_restore_image_for(&UV17PRO, &img[..IMAGE_LEN - 1]).is_err());
        assert!(check_restore_file_name_for(&UV17PRO, "uv17pro-prewrite-20261204.img").is_ok());
        assert!(check_restore_file_name_for(&UV17PRO, "uv17progps-prewrite-20261204.img").is_err());
        assert!(check_restore_file_name_for(&UV17PRO, "5rm-prewrite-20261204.img").is_err());
        assert!(check_restore_file_name_for(&UV17PRO, "my radio.img").is_ok());
    }

    #[test]
    fn family_prefixes_and_keys_are_unique_and_listed() {
        let mut keys = std::collections::HashSet::new();
        let mut prefixes = std::collections::HashSet::new();
        for v in family() {
            assert!(keys.insert(v.key), "{}", v.key);
            assert!(prefixes.insert(v.file_prefix), "{}", v.file_prefix);
            assert!(FAMILY_PREFIXES.iter().any(|(p, _)| *p == v.file_prefix), "{}", v.key);
            assert!(!v.hardware_verified, "{} has not been on a radio", v.key);
            assert!(crate::radios::registry::driver_for_key(v.key).is_some(), "{}", v.key);
        }
        assert_eq!(FAMILY_PREFIXES.len(), family().len());
    }
}
