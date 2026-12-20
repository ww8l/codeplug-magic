//! TIDRADIO TD-H8 family (`driver_key = "tidradio_tdh8"` and its siblings) —
//! Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/tdh8.py` (GPLv2-or-later, by the CHIRP
//! contributors; CHIRP b63b38d1). Nobody here owns one of these radios: nothing
//! about them has been confirmed on hardware, so every model ships Experimental
//! and the app warns before every write. See `docs/radios/tidradio-tdh8-family.md`.
//! The exception is the TD-H3 Plus, which joined later and is Hardware verified
//! (`radios/tidradio_tdh3plus`).
//!
//! One `Variant` per CHIRP class, each in a folder of its own holding a
//! `Variant` and a [`TidradioTdh8`] around it (the UV-17Pro family's pattern).
//!
//! ## The clone session
//!
//! The TD-H3's, which is hardware-proven here (`radios/tidradio_tdh3`): 38400
//! 8N1; a 7-byte magic answered `0x06`, `0x02` answered with the 8-byte ident,
//! `0x06` answered `0x06`; then `R hi lo 20` reads and `W hi lo 20 <data> <sum>`
//! writes of 0x20 bytes, from 0 up to the model's `_memsize`, and `E` at the end
//! of a write. This driver calls the TD-H3's own functions with each model's
//! magic and memory size ([`tidradio_tdh3::do_ident_with`] and friends) — the
//! same bytes CHIRP sends, the only difference between the models on the wire.
//!
//! ## Four memory layouts
//!
//! | layout | models | image | names | used / scan bitmaps |
//! |---|---|---|---|---|
//! | H8 | TD-H8 (1st/2nd gen), TD-H8 HAM | 8 + 0x1F00 | 16-byte cells at 0x0D48 | 0x1A08 / 0x1A28 |
//! | H3 | TD-H8 3rd Gen (+ HAM) — the TD-H3's own layout | 8 + 0x2000 | 8-byte cells at 0x0D48 | 0x1908 / 0x1928 |
//! | H3 Plus | TD-H3 Plus | 8 + 0x3140, written to 0x1F80 | 8-byte cells at 0x0D48 | 0x1908 / 0x1928 |
//! | RT-730 | Radtel RT-730 | 8 + 0x6400 | 8-byte cells at 0x0D48 | 0x1A08 / 0x1A28 |
//!
//! Image offsets include the 8-byte ident the image starts with (CHIRP's
//! `#seekto` values). The 16-byte channel record at `0x0008 + 16 × N` is the
//! same in all three for every bit this driver writes. Channel N (1-199) keeps
//! its name and flags at N-1, as on the TD-H3.
//!
//! ⚠ What a mock radio proves here is the port, not the radio: the session is
//! tested against a fake that answers the protocol CHIRP believes in.

pub(crate) mod settings;
pub(crate) mod settings_table;

#[cfg(test)]
pub(crate) mod fake_tests;
#[cfg(test)]
mod oracle;

use std::time::Duration;

use serde::Serialize;
use serialport::SerialPort;

use crate::commands::export;
use crate::commands::export::SlotChannel;
use crate::models::{Channel, RadioModel};
use crate::radios::baofeng_uv5r::{chirp_metadata_model, CHIRP_METADATA_MAGIC};
use crate::radios::driver::{
    CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest, ImageProgrammer, ImageReader,
    ImageRestorer, RadioDriver, RadioIdentity,
};
use crate::radios::tidradio_tdh3 as tdh3;

use settings_table::{Field, FIELDS_H3, FIELDS_H8, FIELDS_RT730};

/// Between one clone session and the next. The TD-H3's program flow waits one
/// second before re-identifying and retries for several more.
const SETTLE: Duration = Duration::from_secs(1);
const BLOCK: usize = 0x20;
const IDENT_LEN: usize = 8;
const CHANNEL_BASE: usize = 0x0008;
const ENTRY_LEN: usize = 16;
const NAME_BASE: usize = 0x0D48;
const NAME_LEN: usize = 8;
/// Channels 1-199 (CHIRP `memory_bounds = (1, 199)`; `memory[0]` is unused).
pub(crate) const MAX_CHANNEL: usize = 199;

/// One of CHIRP's three memory formats.
pub(crate) struct Layout {
    pub name: &'static str,
    /// CHIRP `_memsize`: reads run in 0x20 blocks from 0 while below it, and a
    /// write covers the same range (`_ranges_main`).
    pub memsize: u16,
    /// Where a write stops. `memsize`, except on the TD-H3 Plus, whose memory
    /// above 0x2000 is read into every backup and never written.
    pub write_end: u16,
    /// Bit 0 of a channel's last byte is AM (the TD-H3 Plus). Elsewhere the radio
    /// decides by frequency.
    pub channel_am: bool,
    /// Distance between two names (`names[200]`): 16 on the H8, whose name cell
    /// is followed by 8 bytes CHIRP does not map.
    pub name_stride: usize,
    /// `lbit usedflags[200]`.
    pub used_base: usize,
    /// `lbit scanadd[200]`.
    pub scan_base: usize,
    pub fields: &'static [Field],
}

impl Layout {
    /// The whole image: the ident, then every block a download reads.
    pub(crate) const fn image_len(&self) -> usize {
        IDENT_LEN + (self.memsize as usize).div_ceil(BLOCK) * BLOCK
    }

    /// The end of the part of the image a write covers.
    pub(crate) const fn written_len(&self) -> usize {
        IDENT_LEN + (self.write_end as usize).div_ceil(BLOCK) * BLOCK
    }
}

/// CHIRP `MEM_FORMAT`: the 1st/2nd generation TD-H8.
pub(crate) static LAYOUT_H8: Layout = Layout {
    name: "H8",
    memsize: 0x1EEF,
    write_end: 0x1EEF,
    channel_am: false,
    name_stride: 16,
    used_base: 0x1A08,
    scan_base: 0x1A28,
    fields: FIELDS_H8,
};

/// CHIRP `MEM_FORMAT_H3`: the TD-H3's layout, used by the TD-H8 3rd Gen.
pub(crate) static LAYOUT_H3: Layout = Layout {
    name: "H3",
    memsize: 0x1FEF,
    write_end: 0x1FEF,
    channel_am: false,
    name_stride: 8,
    used_base: 0x1908,
    scan_base: 0x1928,
    fields: FIELDS_H3,
};

/// The TD-H3 Plus: the TD-H3's layout plus memory at 0x3000-0x313F
/// (`radios/tidradio_tdh3plus`).
pub(crate) static LAYOUT_H3PLUS: Layout = Layout {
    name: "H3 Plus",
    memsize: 0x3140,
    write_end: 0x1F80,
    channel_am: true,
    name_stride: 8,
    used_base: 0x1908,
    scan_base: 0x1928,
    fields: crate::radios::tidradio_tdh3plus::settings_table::FIELDS_H3PLUS,
};

/// CHIRP `MEM_FORMAT_RT730`.
pub(crate) static LAYOUT_RT730: Layout = Layout {
    name: "RT-730",
    memsize: 0x6400,
    write_end: 0x6400,
    channel_am: false,
    name_stride: 8,
    used_base: 0x1A08,
    scan_base: 0x1A28,
    fields: FIELDS_RT730,
};

/// CHIRP `TD_H8 = b'PVOJH\x1c\x14'`.
pub(crate) const MAGIC_H8: &[u8] = b"PVOJH\x1c\x14";
/// CHIRP `TD_H8_G3 = b'PVOJH<\x14'`.
pub(crate) const MAGIC_H8_G3: &[u8] = b"PVOJH\x3c\x14";
/// CHIRP `RT_730 = b'PGOJH\xc3D'`.
pub(crate) const MAGIC_RT730: &[u8] = b"PGOJH\xc3D";

/// The ident CHIRP's unrestricted classes expect (`ident_mode`, first six bytes).
pub(crate) const IDENT_OPEN: &[u8; 6] = b"P31183";
/// The ident of the HAM-locked units.
pub(crate) const IDENT_HAM: &[u8; 6] = b"P31185";
/// The GMRS units' ident: not supported (#168 skips GMRS radios).
const IDENT_GMRS: &[u8; 6] = b"P31184";

/// Low, Mid, High as stored (CHIRP `_tx_power`), in the app's spelling.
pub(crate) const POWER_LMH: &[&str] = &["Low", "Med", "High"];

/// One model.
pub(crate) struct Variant {
    /// `driver_key`, which is also the folder name.
    pub key: &'static str,
    /// What the app and the README call it.
    pub display_name: &'static str,
    /// Short model name for messages.
    pub short: &'static str,
    /// The handshake magic (CHIRP `_idents[0]`).
    pub magic: &'static [u8],
    /// The ident this model answers (CHIRP `ident_mode`). A radio answering the
    /// magic with another is refused before anything is read.
    pub ident: &'static [u8; 6],
    pub layout: &'static Layout,
    /// Power labels in stored order.
    pub power: &'static [&'static str],
    /// The model receives the 108-136 MHz air band (AM there, as CHIRP decodes).
    pub am: bool,
    /// The model names CHIRP writes in an `.img`'s metadata for this radio.
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`tdh8-prewrite-….img`).
    pub file_prefix: &'static str,
    /// [`RadioDriver::hardware_verified`].
    pub hardware_verified: bool,
}

/// The TD-H8 (1st / 2nd generation), unrestricted.
pub(crate) static TDH8: Variant = Variant {
    key: "tidradio_tdh8",
    display_name: "TIDRADIO TD-H8",
    short: "TD-H8",
    magic: MAGIC_H8,
    ident: IDENT_OPEN,
    layout: &LAYOUT_H8,
    power: POWER_LMH,
    am: false,
    chirp_models: &["TD-H8"],
    file_prefix: "tdh8",
    hardware_verified: false,
};

/// Registry entry for the TD-H8 itself.
pub(crate) static DRIVER: TidradioTdh8 = TidradioTdh8(&TDH8);

/// Every backup prefix in the family, and the TD-H3's: a sibling's backup is
/// the same shape (the TD-H3's and the 3rd Gen's are the same length and
/// ident), so a restore refuses it by name. Each model is listed twice: the
/// program and settings paths name a backup by `file_prefix`, the generic
/// Download by `driver_key` (`tidradio_tdh3-20260821-172203.img`).
const FAMILY_PREFIXES: &[(&str, &str)] = &[
    ("tdh8", "TD-H8"),
    ("tidradio_tdh8", "TD-H8"),
    ("tdh8ham", "TD-H8 HAM"),
    ("tidradio_tdh8ham", "TD-H8 HAM"),
    ("tdh8g3", "TD-H8 3rd Gen"),
    ("tidradio_tdh8g3", "TD-H8 3rd Gen"),
    ("tdh8g3ham", "TD-H8 3rd Gen HAM"),
    ("tidradio_tdh8g3ham", "TD-H8 3rd Gen HAM"),
    ("rt730", "RT-730"),
    ("radtel_rt730", "RT-730"),
    ("tdh3plus", "TD-H3 Plus"),
    ("tidradio_tdh3plus", "TD-H3 Plus"),
    ("tdh3", "TD-H3"),
    ("tidradio_tdh3", "TD-H3"),
];

/// Every family member, for tests that must cover them all.
#[cfg(test)]
pub(crate) fn family() -> Vec<&'static Variant> {
    vec![
        &TDH8,
        &crate::radios::tidradio_tdh8ham::VARIANT,
        &crate::radios::tidradio_tdh8g3::VARIANT,
        &crate::radios::tidradio_tdh8g3ham::VARIANT,
        &crate::radios::radtel_rt730::VARIANT,
        &crate::radios::tidradio_tdh3plus::VARIANT,
    ]
}

/// The driver: a [`Variant`] and the shared session code.
pub(crate) struct TidradioTdh8(pub &'static Variant);

impl RadioDriver for TidradioTdh8 {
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
        38400
    }

    fn analog_modes(&self) -> &'static [&'static str] {
        if self.0.am {
            &["FM", "NFM", "AM"]
        } else {
            &["FM", "NFM"]
        }
    }

    /// Seen on a real Plus (2026-12-20); nobody has checked the others.
    fn connection_hint(&self) -> Option<&'static str> {
        self.0.layout.channel_am.then_some(
            "If a read, write or restore says \u{201c}no response\u{201d} right after \
             another one, switch the radio off and on first.",
        )
    }

    /// The Plus transmits FM on an AM channel (CHIRP issue 11968).
    fn am_receive_only(&self) -> bool {
        self.0.layout.channel_am
    }

    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let mut p = tdh3::open_port(port)?;
        let ident = ident(&mut *p, self.0)?;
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
        matched: tdh3::ascii(&ident[..6.min(ident.len())]),
        ident_hex: tdh3::hex(ident),
        ident_ascii: Some(tdh3::ascii(ident)),
    }
}

impl ImageRestorer for TidradioTdh8 {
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

    /// The whole range back, as CHIRP's upload writes it, then a read-back.
    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        let image = restore_image_for(self.0, image)?;
        check_restore_image_for(self.0, &image)?;
        let v = self.0;
        let mut p = tdh3::open_port(port)?;
        restore_write(&mut *p, v, &image)?;
        std::thread::sleep(SETTLE);
        // Every block was acknowledged by now: a read-back that cannot run must
        // say so, or it reads as a restore that never happened.
        let back = reident(&mut *p, v).and_then(|i| download(&mut *p, v, &i)).map_err(|e| {
            format!(
                "the radio acknowledged every block of the restore, but it could not be read \
                 back to confirm ({e}). Power-cycle the radio and use Download to check it \
                 before restoring again."
            )
        })?;
        match compare(v, &image, &back) {
            None => Ok(()),
            Some(why) => Err(format!(
                "the radio acknowledged the restore, but {why}. The radio does NOT hold this \
                 backup. Power-cycle it and try the restore again."
            )),
        }
    }
}

/// The write half of a restore. A TD-H3 answers as a Plus, and a Plus backup
/// would erase its power calibration, so for the Plus that is compared first.
pub(crate) fn restore_write(p: &mut dyn SerialPort, v: &Variant, image: &[u8]) -> Result<(), String> {
    ident(p, v)?;
    if v.layout.channel_am {
        tdh3::check_calibration(p, image)?;
        std::thread::sleep(SETTLE);
        reident(p, v)?;
    }
    tdh3::upload_to(p, image, v.layout.write_end)
}

impl ImageReader for TidradioTdh8 {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let mut p = tdh3::open_port(port)?;
        let id = ident(&mut *p, self.0)?;
        let image = download(&mut *p, self.0, &id)?;
        Ok((identity(&id), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        decode_channels(self.0, image).into_iter().map(decoded_to_sample).collect()
    }
}

impl ImageProgrammer for TidradioTdh8 {
    /// Yes: the settings sit in the range a program writes anyway, and the
    /// encoder is a patch — a key the profile does not carry stays as read.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        check_restore_image_for(self.0, image)?;
        let mut p = tdh3::open_port(port)?;
        ident(&mut *p, self.0)?;
        tdh3::upload_to(&mut *p, image, self.0.layout.write_end)
    }

    fn build_image(
        &self,
        model: &RadioModel,
        channels: &[SlotChannel],
        base: &[u8],
    ) -> Result<Vec<u8>, String> {
        let v = self.0;
        let len = v.layout.image_len();
        if base.len() != len {
            return Err(format!(
                "base image is {} bytes, not a {} image ({len}).",
                base.len(),
                v.short
            ));
        }
        if channels.len() > MAX_CHANNEL {
            return Err(format!(
                "{} channels exceed the {}'s {MAX_CHANNEL} memories.",
                channels.len(),
                v.short
            ));
        }
        let mut image = base.to_vec();
        patch_image(v, model, &mut image, channels);
        Ok(image)
    }

    /// Download and back up, patch channels (and the profile's settings) into
    /// that image so every byte not owned goes back as read, write the range,
    /// read back and compare.
    fn program_codeplug(
        &self,
        port: &str,
        req: &ImageProgramRequest,
    ) -> Result<CodeplugProgramReport, String> {
        let v = self.0;
        if req.channels.len() > MAX_CHANNEL {
            return Err(format!(
                "Codeplug has {} programmable channels, but the {} holds only {MAX_CHANNEL}.",
                req.channels.len(),
                v.short
            ));
        }
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = req.backup_dir.join(backup_filename(v, "prewrite", req.label, &stamp));

        // 1. Download + back up.
        let mut p = tdh3::open_port(port)?;
        let id = ident(&mut *p, v)?;
        let base = download(&mut *p, v, &id)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        // 2. Patch channels, then the profile's settings, into what was read.
        let mut image = base.clone();
        let channels_written = req.channels.len();
        patch_image(v, req.model, &mut image, req.channels);
        let mut warnings = Vec::new();
        let settings_written = match req.settings {
            Some((settings, schema)) => {
                warnings.extend(
                    settings::rejected_settings(schema, settings, |one| {
                        settings::apply_profile_settings_for(v, &mut base.clone(), schema, one)
                    })?
                    .into_iter()
                    .map(|r| format!("Setting not written: {r}.")),
                );
                let settings_json = serde_json::to_string(settings)
                    .map_err(|e| format!("invalid profile settings: {e}"))?;
                Some(settings::apply_profile_settings_for(v, &mut image, schema, &settings_json)?)
            }
            None => None,
        };

        // 3. Write, in a fresh session, unless nothing changed.
        let (verified, note) = if image == base {
            (true, Some("The radio already held this codeplug — nothing was written.".into()))
        } else {
            let restore_hint = |e: String| {
                crate::radios::driver::with_restore_hint(
                    e,
                    &backup_path,
                    "Restore it with \"Restore backup…\" in the Program dialog and pick that \
                     file. Do not program again first — a second write would overwrite the \
                     half-written contents with a fresh backup of them.",
                )
            };
            write_and_verify(&mut *p, v, &image).map_err(restore_hint)?
        };

        Ok(CodeplugProgramReport {
            channels_written,
            slots_cleared: MAX_CHANNEL - channels_written,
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
            warnings,
        })
    }
}

/// Re-identify, write the whole range, read back and compare. An error means
/// the write itself failed; a read-back that cannot run or that differs is a
/// `(false, note)`, since every block was acknowledged.
///
/// The whole range goes out, as CHIRP writes it and as the TD-H3 is proven to
/// take it. Nobody has measured whether one of these radios commits a block
/// written alone, so a narrower write would be the untested path.
pub(crate) fn write_and_verify(
    p: &mut dyn SerialPort,
    v: &Variant,
    image: &[u8],
) -> Result<(bool, Option<String>), String> {
    std::thread::sleep(SETTLE);
    reident(p, v)?;
    tdh3::upload_to(p, image, v.layout.write_end)?;
    std::thread::sleep(SETTLE);
    Ok(match reident(p, v).and_then(|i| download(p, v, &i)) {
        Ok(back) => match compare(v, image, &back) {
            None => (true, None),
            Some(why) => (
                false,
                Some(format!(
                    "Read-back differs from what was written: {why}. The backup is saved if \
                     you need to revert."
                )),
            ),
        },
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
// Session (the TD-H3's functions, with this model's magic and size)
// ============================================================

/// Handshake with the model's magic and refuse a radio answering another
/// model's ident. Reads no memory.
pub(crate) fn ident(p: &mut dyn SerialPort, v: &Variant) -> Result<Vec<u8>, String> {
    let id = tdh3::do_ident_with(p, v.magic, v.short)?;
    check_ident(v, &id)?;
    Ok(id)
}

/// [`ident`] for the second session of a program, which may find the radio
/// still settling after a full read.
fn reident(p: &mut dyn SerialPort, v: &Variant) -> Result<Vec<u8>, String> {
    let id = tdh3::reident_with(p, v.magic, v.short)?;
    check_ident(v, &id)?;
    Ok(id)
}

/// The two bytes after the model code in every CHIRP `ident_mode`
/// (`b'P31183\xff\xff'`).
const IDENT_TAIL: &[u8; 2] = b"\xff\xff";

/// CHIRP's upload refuses a radio whose ident is not the class's whole 8-byte
/// `ident_mode` ("Model mismatch!"); this refuses it before the first read as
/// well.
pub(crate) fn check_ident(v: &Variant, id: &[u8]) -> Result<(), String> {
    if id.len() == IDENT_LEN && &id[..6] == v.ident && &id[6..] == IDENT_TAIL {
        return Ok(());
    }
    let seen = tdh3::ascii(id);
    let hint = if id.starts_with(v.ident) {
        " The model code matches, but the ident's last bytes are not the FF FF CHIRP expects \
         (another firmware?), so it is not treated as this model."
    } else if id.starts_with(IDENT_HAM) {
        " That is the ident of a HAM-locked unit: pick the HAM model of this radio, if the \
         app has one."
    } else if id.starts_with(IDENT_OPEN) {
        " That is the ident of an unrestricted unit: pick the model without HAM in its name."
    } else if id.starts_with(IDENT_GMRS) {
        " That is the ident of a GMRS unit, which CodePlug Magic does not support."
    } else {
        ""
    };
    Err(format!(
        "the radio identifies as \"{seen}\" ({}), not the {} this model expects (\"{}\" FF FF). \
         Nothing was read or written.{hint}",
        tdh3::hex(id),
        v.short,
        tdh3::ascii(v.ident)
    ))
}

/// The whole image, ident first: CHIRP's `_do_download`.
pub(crate) fn download(p: &mut dyn SerialPort, v: &Variant, id: &[u8]) -> Result<Vec<u8>, String> {
    let image = tdh3::download_to(p, id, v.layout.memsize).map_err(|e| {
        if v.layout.channel_am {
            format!("{e}. If this is a TD-H3 rather than a TD-H3 Plus, pick the TD-H3 model.")
        } else {
            e
        }
    })?;
    if image.len() != v.layout.image_len() {
        return Err(format!(
            "the read came back {} bytes, not the {} of a {} image (CHIRP's {} layout)",
            image.len(),
            v.layout.image_len(),
            v.short,
            v.layout.name
        ));
    }
    if v.layout.channel_am && is_a_plain_td_h3(&image) {
        return Err(
            "this looks like a TD-H3, not a TD-H3 Plus: it holds the TD-H3's power calibration \
             and nothing in the memory only the Plus has. Pick the TD-H3 model. Nothing was \
             written."
                .into(),
        );
    }
    Ok(image)
}

/// The TD-H3 answers the Plus's magic with the Plus's ident, so only memory can
/// tell them apart: a TD-H3 holds power calibration where both Plus images seen
/// so far hold 0xFF, and the Plus has contents above 0x3000. Both signs are
/// asked for, so neither alone can refuse a radio.
fn is_a_plain_td_h3(image: &[u8]) -> bool {
    !tdh3::power_tune_blank(image) && image[IDENT_LEN + 0x3000..].iter().all(|&b| b == 0xFF)
}

/// `None` when every byte a write covers reads back as sent, else how many
/// differ and where.
pub(crate) fn compare(v: &Variant, want: &[u8], got: &[u8]) -> Option<String> {
    if want.len() != got.len() {
        return Some(format!("{} bytes came back for {}", got.len(), want.len()));
    }
    let differ: Vec<usize> = (IDENT_LEN..want.len().min(v.layout.written_len())).filter(|&i| want[i] != got[i]).collect();
    differ.first().map(|&i| {
        format!(
            "{} byte(s) read back differently, first at radio address 0x{:04X} (wrote 0x{:02X}, \
             read back 0x{:02X})",
            differ.len(),
            i - IDENT_LEN,
            want[i],
            got[i]
        )
    })
}

// ============================================================
// Restore files
// ============================================================

/// A file picked for restore, as this driver's image. A CHIRP-saved `.img` is
/// the image followed by CHIRP's metadata trailer, which is dropped; the file
/// is refused unless the metadata names one of this model's
/// [`Variant::chirp_models`].
pub(crate) fn restore_image_for<'a>(
    v: &Variant,
    file: &'a [u8],
) -> Result<std::borrow::Cow<'a, [u8]>, String> {
    let n = v.layout.image_len();
    if file.len() <= n || !file[n..].starts_with(CHIRP_METADATA_MAGIC) {
        return Ok(std::borrow::Cow::Borrowed(file));
    }
    let model = chirp_metadata_model(&file[n + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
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
    Ok(std::borrow::Cow::Borrowed(&file[..n]))
}

/// Exactly the model's image length, starting with this model's ident.
pub(crate) fn check_restore_image_for(v: &Variant, image: &[u8]) -> Result<(), String> {
    let n = v.layout.image_len();
    let short = v.short;
    if image.len() != n {
        return Err(format!(
            "this file is {} bytes — a {short} backup is exactly {n}. Pick a .img taken from a \
             {short} (radio-backups/ also holds images for other radios, which must not be \
             written to this one).",
            image.len()
        ));
    }
    if &image[..6] != v.ident {
        return Err(format!(
            "this file starts with the ident \"{}\", not the {short}'s \"{}\" — it was taken \
             from another radio and is not written to this one.",
            tdh3::ascii(&image[..6]),
            tdh3::ascii(v.ident)
        ));
    }
    Ok(())
}

/// A backup this app took from a sibling (or from a TD-H3) can be the same
/// shape as this model's own; refuse it by the prefix in its name. A name with
/// no family prefix (a CHIRP `.img`, a renamed file) is allowed.
pub(crate) fn check_restore_file_name_for(v: &Variant, file_name: &str) -> Result<(), String> {
    check_prefix(v.file_prefix, v.key, v.short, file_name)
}

/// The same for a model named outright: the TD-H3, which is not a [`Variant`].
pub(crate) fn check_prefix(
    file_prefix: &str,
    key: &str,
    short: &str,
    file_name: &str,
) -> Result<(), String> {
    let lower = file_name.to_ascii_lowercase();
    let writer = FAMILY_PREFIXES
        .iter()
        .filter(|(prefix, _)| lower.starts_with(&format!("{prefix}-")))
        .max_by_key(|(prefix, _)| prefix.len());
    match writer {
        Some((prefix, model)) if *prefix != file_prefix && *prefix != key => Err(format!(
            "{file_name} is a backup this app took from a {model}, not a {short}. It is not \
             written to this radio. Pick a {file_prefix}-… backup."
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
    let slug = tdh3::slug_label(label);
    if slug.is_empty() {
        format!("{}-{kind}-{stamp}.img", v.file_prefix)
    } else {
        format!("{}-{kind}-{slug}-{stamp}.img", v.file_prefix)
    }
}

// ============================================================
// Channels (CHIRP `get_memory` / `set_memory`)
// ============================================================

/// One memory as decoded from an image.
#[derive(Debug, Clone, PartialEq, Serialize)]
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

/// CHIRP `AIRBAND = (108000000, 135999999)`: AM whatever the record says.
fn in_airband(mhz: f64) -> bool {
    (108.0..136.0).contains(&mhz)
}

pub(crate) fn name_at(v: &Variant, n: usize) -> usize {
    NAME_BASE + (n - 1) * v.layout.name_stride
}

pub(crate) fn decode_channels(v: &Variant, image: &[u8]) -> Vec<DecodedChannel> {
    let mut out = Vec::new();
    for n in 1..=MAX_CHANNEL {
        let at = CHANNEL_BASE + n * ENTRY_LEN;
        let m = &image[at..at + ENTRY_LEN];
        if m[0] == 0xFF {
            continue; // CHIRP: an empty slot starts with 0xFF
        }
        let rx_mhz = tdh3::lbcd_to_u32(&m[0..4]) as f64 / 100_000.0;
        let tx_mhz = if m[4..8] == [0xFF; 4] {
            None
        } else {
            Some(tdh3::lbcd_to_u32(&m[4..8]) as f64 / 100_000.0)
        };
        let rxtone = tdh3::lbcd_to_u32(&m[8..10]);
        let txtone = tdh3::lbcd_to_u32(&m[10..12]);
        // CHIRP falls back to the first level when the index is out of range.
        // A TD-H3 Plus shows a stored 2 as High (seen on its screen). The others
        // have three levels, and CHIRP reads a 3 as the lowest.
        let spare = if v.layout.channel_am { v.power.len() - 1 } else { 0 };
        let power = v.power.get(((m[14] >> 4) & 0x03) as usize).unwrap_or(&v.power[spare]);
        let am = if v.layout.channel_am { m[15] & 0x01 != 0 } else { in_airband(rx_mhz) };
        let mode = if am {
            "AM"
        } else if m[14] & 0x08 != 0 {
            "NFM"
        } else {
            "FM"
        };
        let na = name_at(v, n);
        let name = image[na..na + NAME_LEN]
            .iter()
            .take_while(|&&b| b != 0x00 && b != 0xFF)
            .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' })
            .collect::<String>()
            .trim_end()
            .to_string();
        out.push(DecodedChannel {
            index: n,
            name,
            rx_mhz,
            tx_mhz,
            tone: tdh3::decode_tone_summary(rxtone, txtone),
            power: power.to_string(),
            mode: mode.to_string(),
        });
    }
    out
}

/// CHIRP's `TDH8_CHARSET`: letters, digits, space and these.
const NAME_PUNCT: &str = "!@#$%^&*()+-=[]:\";'<>?,./";

/// The 8 name cells as CHIRP's `set_memory` writes them: the name, then 0x00.
/// A character outside CHIRP's set becomes a space.
fn name_bytes(name: &str) -> [u8; NAME_LEN] {
    let mut out = [0u8; NAME_LEN];
    for (i, ch) in name.chars().take(NAME_LEN).enumerate() {
        out[i] = if ch.is_ascii_alphanumeric() || ch == ' ' || NAME_PUNCT.contains(ch) {
            ch as u8
        } else {
            b' '
        };
    }
    out
}

/// The stored power index. CHIRP stores `_tx_power.index(mem.power or
/// _tx_power[-1])`: unset is the top level. "Mid" and "Medium" are this
/// family's Med.
fn power_index(v: &Variant, c: &Channel) -> u8 {
    let p = c.power.as_deref().unwrap_or("");
    let p = if p.eq_ignore_ascii_case("Mid") || p.eq_ignore_ascii_case("Medium") { "Med" } else { p };
    v.power
        .iter()
        .position(|l| l.eq_ignore_ascii_case(p))
        .unwrap_or(v.power.len() - 1) as u8
}

fn is_am(c: &Channel) -> bool {
    c.mode.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("AM"))
}

/// One 16-byte record as CHIRP's `set_memory` builds it with no extras: zeros,
/// then frequencies, tones, bandwidth and power. PTT-ID, BCL and frequency hop
/// stay zero.
fn encode_channel(v: &Variant, c: &Channel, rx_only: bool) -> [u8; ENTRY_LEN] {
    let mut m = [0u8; ENTRY_LEN];
    m[0..4].copy_from_slice(&tdh3::freq_to_lbcd(c.rx_freq));
    if rx_only {
        m[4..8].fill(0xFF); // CHIRP duplex "off", and any frequency off the TX bands
    } else {
        m[4..8].copy_from_slice(&tdh3::freq_to_lbcd(export::tx_frequency(c)));
    }
    let (rxtone, txtone) = tdh3::encode_tones(c);
    m[8..10].copy_from_slice(&rxtone);
    m[10..12].copy_from_slice(&txtone);
    // CHIRP: `wide = 0` for FM, 1 for anything else (NFM, and AM in the air band).
    let fm = c.mode.as_deref().is_none_or(|s| s.eq_ignore_ascii_case("FM"));
    // The Plus has an AM bit of its own, and there AM is not narrow.
    let am = v.layout.channel_am && is_am(c);
    m[14] = (power_index(v, c) << 4) | (u8::from(!fm && !am) << 3);
    m[15] = u8::from(am);
    // CHIRP's beta gives the Plus a shift direction as well as a transmit
    // frequency. The TD-H3 has the field and ignores it (measured), so only the
    // Plus is sent it.
    if v.layout.channel_am && !rx_only {
        m[14] |= match c.duplex.as_deref() {
            Some("-") => 1,
            Some("+") => 2,
            _ => 0,
        };
    }
    m
}

/// Set or clear bit `k` of an `lbit` bitmap.
fn set_flag(image: &mut [u8], base: usize, k: usize, on: bool) {
    let mask = 1u8 << (k % 8);
    if on {
        image[base + k / 8] |= mask;
    } else {
        image[base + k / 8] &= !mask;
    }
}

/// Lay the channels into their slots (slot s = channel s + 1); every other
/// channel is emptied as CHIRP empties one — the record to 0xFF and its used
/// flag cleared, its name and scan flag left as they were.
pub(crate) fn patch_image(v: &Variant, model: &RadioModel, image: &mut [u8], slots: &[SlotChannel]) {
    let mut assigned: Vec<Option<&SlotChannel>> = vec![None; MAX_CHANNEL + 1];
    for s in slots {
        if s.slot < MAX_CHANNEL {
            assigned[s.slot + 1] = Some(s);
        }
    }
    for (n, slot) in assigned.iter().enumerate().skip(1) {
        let at = CHANNEL_BASE + n * ENTRY_LEN;
        let k = n - 1;
        match slot {
            Some(s) => {
                let rx_only = matches!(
                    export::channel_fit(&s.channel, model),
                    export::ChannelFit::ReceiveOnly(_)
                );
                image[at..at + ENTRY_LEN].copy_from_slice(&encode_channel(v, &s.channel, rx_only));
                let na = name_at(v, n);
                image[na..na + NAME_LEN].copy_from_slice(&name_bytes(&s.name));
                set_flag(image, v.layout.used_base, k, true);
                set_flag(image, v.layout.scan_base, k, true);
            }
            None => {
                image[at..at + ENTRY_LEN].fill(0xFF);
                set_flag(image, v.layout.used_base, k, false);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_lengths_are_chirps() {
        // CHIRP's images: 8-byte ident + every 0x20 block below _memsize.
        assert_eq!(LAYOUT_H8.image_len(), 0x1F08);
        assert_eq!(LAYOUT_H3.image_len(), 0x2008);
        assert_eq!(LAYOUT_RT730.image_len(), 0x6408);
        // The 3rd Gen is the TD-H3's layout, so the TD-H3's image length.
        assert_eq!(LAYOUT_H3.image_len(), tdh3::MEMSIZE as usize + 8 + 0x11);
    }

    #[test]
    fn family_prefixes_and_keys_are_unique_and_listed() {
        let mut keys = std::collections::HashSet::new();
        let mut prefixes = std::collections::HashSet::new();
        for v in family() {
            assert!(keys.insert(v.key), "{} twice", v.key);
            assert!(prefixes.insert(v.file_prefix), "{} twice", v.file_prefix);
            assert!(
                FAMILY_PREFIXES.iter().any(|(p, _)| *p == v.file_prefix),
                "{} not in FAMILY_PREFIXES",
                v.file_prefix
            );
            // The one model someone has run the ladder on.
            assert_eq!(v.hardware_verified, v.key == "tidradio_tdh3plus", "{}", v.key);
        }
    }

    #[test]
    fn a_wrong_ident_is_refused_with_the_model_to_pick() {
        let e = check_ident(&TDH8, b"P31185\xff\xff").unwrap_err();
        assert!(e.contains("HAM model"), "{e}");
        let e = check_ident(&crate::radios::tidradio_tdh8ham::VARIANT, b"P31183\xff\xff").unwrap_err();
        assert!(e.contains("without HAM"), "{e}");
        assert!(check_ident(&TDH8, b"P31184\xff\xff").unwrap_err().contains("GMRS"));
        assert!(check_ident(&TDH8, b"P31183\xff\xff").is_ok());
        // CHIRP compares all eight bytes, so does this.
        let e = check_ident(&TDH8, b"P31183\x01\xff").unwrap_err();
        assert!(e.contains("last bytes"), "{e}");
        assert!(check_ident(&TDH8, b"P31183").is_err());
    }

    #[test]
    fn restore_refuses_a_td_h3_backup_on_the_3rd_gen() {
        let g3 = &crate::radios::tidradio_tdh8g3::VARIANT;
        assert!(check_restore_file_name_for(g3, "tdh3-prewrite-20260821.img").is_err());
        // The generic Download names a backup by driver key.
        assert!(check_restore_file_name_for(g3, "tidradio_tdh3-20260821-172203.img").is_err());
        assert!(check_restore_file_name_for(g3, "tidradio_tdh8g3-20261204-120000.img").is_ok());
        assert!(check_restore_file_name_for(&TDH8, "tidradio_tdh8g3-20261204.img").is_err());
        assert!(check_restore_file_name_for(g3, "tdh8g3-prewrite-20261204.img").is_ok());
        // `tdh8-` is a prefix of `tdh8g3-` and `tdh8ham-`: the longest one wins.
        assert!(check_restore_file_name_for(&TDH8, "tdh8g3-prewrite-x.img").is_err());
        assert!(check_restore_file_name_for(&TDH8, "tdh8-prewrite-x.img").is_ok());
        assert!(check_restore_file_name_for(&TDH8, "TIDRADIO_TD-H8.img").is_ok());
    }

    #[test]
    fn power_unset_is_high_and_mid_is_med() {
        let mut c = Channel { rx_freq: 146.52, ..Default::default() };
        assert_eq!(power_index(&TDH8, &c), 2);
        c.power = Some("Mid".into());
        assert_eq!(power_index(&TDH8, &c), 1);
        c.power = Some("Low".into());
        assert_eq!(power_index(&TDH8, &c), 0);
    }

    #[test]
    fn an_air_band_channel_decodes_as_am() {
        let v = &crate::radios::tidradio_tdh8g3::VARIANT;
        let mut image = vec![0xFFu8; v.layout.image_len()];
        let c = Channel {
            rx_freq: 121.5,
            mode: Some("AM".into()),
            dcs_polarity: "NN".into(),
            ..Default::default()
        };
        let at = CHANNEL_BASE + ENTRY_LEN;
        image[at..at + ENTRY_LEN].copy_from_slice(&encode_channel(v, &c, true));
        let d = decode_channels(v, &image);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].mode, "AM");
        assert_eq!(d[0].tx_mhz, None);
        assert_eq!(image[at + 14] & 0x08, 0x08, "CHIRP sets `wide` for AM");
    }
}
