//! Yaesu FT-7800, FT-7900, FT-8800 and FT-8900 (`yaesu_ft7800`,
//! `yaesu_ft7900`, `yaesu_ft8800`, `yaesu_ft8900`) — Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/ft7800.py` (GPLv3-or-later, Dan Smith
//! and the CHIRP contributors; CHIRP b63b38d1) and checked against G4HFQ's
//! FTB7800, FTB7900, FTB8800 and FTB8900, C. Minyard's `yaesuconf` and the four
//! operating manuals. Nobody here owns one of these radios: nothing about them
//! has been confirmed on hardware, so they ship Experimental and the app warns
//! before every write. See `docs/radios/yaesu-ft7800-family.md`.
//!
//! One driver per model, all from this module ([`Variant`]). The FT-7800 and
//! FT-7900 send the same header and hold the same map, so the clone cannot tell
//! them apart. The FT-8800 has two memory sets, and the codeplug goes to both.
//!
//! ## The front-panel session
//!
//! As on the FT-60: the clone has no handshake; the radio's keys start it. A
//! program is three operator steps on one open port: the send key for the
//! backup, the receive key and Continue for the write, the send key again for
//! the read-back. The operator is told each step through [`Panel`], which the
//! tests replace with one that presses the mock radio's keys.
//!
//! ⚠ What the mock proves is the session's sequencing against the protocol
//! CHIRP speaks, not the radio.

pub(crate) mod layout;
pub(crate) mod memory;
pub(crate) mod program;
pub(crate) mod protocol;
pub(crate) mod settings;
pub(crate) mod settings_table;

#[cfg(test)]
mod fake_tests;
#[cfg(test)]
mod oracle;
#[cfg(test)]
mod real_images;

use std::borrow::Cow;
use std::path::Path;

use serde_json::Value;
use serialport::SerialPort;

use crate::commands::export::SlotChannel;
use crate::models::RadioModel;
use crate::radios::baofeng_uv5r::{chirp_metadata_model, CHIRP_METADATA_MAGIC};
use crate::radios::driver::{
    with_restore_hint, CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest, ImageProgrammer,
    ImageReader, ImageRestorer, RadioDriver, RadioIdentity, SettingsCapture, SettingsReader, SettingsWriteReport,
    SettingsWriter,
};
use crate::radios::yaesu_ft60::{OperatorPanel, Panel};
use layout::{check_image, fix_checksum, Layout, HEADER_LEN};
use protocol::{Patience, PATIENCE};
use settings_table::Field;

/// What the operator does, worded once per panel. The manuals' "Cloning" pages
/// and CHIRP's prompts agree on every step.
pub(crate) struct PanelKeys {
    pub clone_mode: &'static str,
    pub send: &'static str,
    pub receive: &'static str,
}

const SINGLE: PanelKeys = PanelKeys {
    clone_mode: "Turn the radio off, connect the cable to the DATA jack, hold [MHz(PRI)] while switching \
                 the radio on, turn the DIAL to F-7 CLONE and hold [BAND(SET)] until it shows CLONE",
    send: "press [V/M(MW)] on the radio to send",
    receive: "press [LOW(ACC)] on the radio (it shows --RX--)",
};

const DUAL: PanelKeys = PanelKeys {
    clone_mode: "Turn the radio off, connect the cable to the DATA jack, hold the left [V/M] while \
                 switching the radio on, turn the right DIAL to CLONE START and press [SET] until it shows \
                 CLONE",
    send: "press the left [V/M] on the radio to send",
    receive: "press the left [LOW] on the radio (it shows CLONE -RX-)",
};

/// One model of the family.
pub(crate) struct Variant {
    pub key: &'static str,
    pub display_name: &'static str,
    /// What errors and the protocol call it ("FT-8800").
    pub short: &'static str,
    pub layout: &'static Layout,
    pub fields: &'static [Field],
    pub keys: PanelKeys,
    /// The model names CHIRP writes in an `.img`'s metadata for this radio.
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`ft8800-prewrite-….img`).
    pub file_prefix: &'static str,
}

/// CHIRP has one class for the FT-7800 and FT-7900.
const CHIRP_78: &[&str] = &["FT-7800/7900", "FT-7800", "FT-7900"];

pub(crate) static FT7800: Variant = Variant {
    key: "yaesu_ft7800",
    display_name: "Yaesu FT-7800",
    short: "FT-7800",
    layout: &layout::FT7800,
    fields: settings_table::FT7800,
    keys: SINGLE,
    chirp_models: CHIRP_78,
    file_prefix: "ft7800",
};

pub(crate) static FT7900: Variant = Variant {
    key: "yaesu_ft7900",
    display_name: "Yaesu FT-7900",
    short: "FT-7900",
    layout: &layout::FT7800,
    fields: settings_table::FT7800,
    keys: SINGLE,
    chirp_models: CHIRP_78,
    file_prefix: "ft7900",
};

pub(crate) static FT8800: Variant = Variant {
    key: "yaesu_ft8800",
    display_name: "Yaesu FT-8800",
    short: "FT-8800",
    layout: &layout::FT8800,
    fields: settings_table::FT8800,
    keys: DUAL,
    chirp_models: &["FT-8800"],
    file_prefix: "ft8800",
};

pub(crate) static FT8900: Variant = Variant {
    key: "yaesu_ft8900",
    display_name: "Yaesu FT-8900",
    short: "FT-8900",
    layout: &layout::FT8900,
    fields: settings_table::FT8900,
    keys: DUAL,
    chirp_models: &["FT-8900"],
    file_prefix: "ft8900",
};

/// The driver for one [`Variant`].
pub(crate) struct YaesuFt7800Family(pub &'static Variant);

/// Registry entries.
pub(crate) static DRIVER_FT7800: YaesuFt7800Family = YaesuFt7800Family(&FT7800);
pub(crate) static DRIVER_FT7900: YaesuFt7800Family = YaesuFt7800Family(&FT7900);
pub(crate) static DRIVER_FT8800: YaesuFt7800Family = YaesuFt7800Family(&FT8800);
pub(crate) static DRIVER_FT8900: YaesuFt7800Family = YaesuFt7800Family(&FT8900);

impl RadioDriver for YaesuFt7800Family {
    fn key(&self) -> &'static str {
        self.0.key
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name
    }

    fn hardware_verified(&self) -> bool {
        false
    }

    fn baud(&self) -> u32 {
        protocol::BAUD
    }

    /// These radios have no command port: the only thing they ever say is the
    /// clone. Identify is a read — the operator sends from the radio, the app
    /// checks the model code and the checksum. It writes nothing.
    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let image = self.with_session(port, |s| s.read("Identify"))?;
        Ok(identity_of(self.0, &image))
    }

    fn connection_hint(&self) -> Option<&'static str> {
        Some(
            "The clone cable plugs into the DATA jack on the back, and the radio starts every transfer \
             from its own front panel: the app says which key to press, and when.",
        )
    }

    /// FM, NFM and AM are what the record holds.
    fn analog_modes(&self) -> &'static [&'static str] {
        &["FM", "NFM", "AM"]
    }

    /// The record stores 10 kHz units plus a +5 kHz and a 12.5 kHz-step flag:
    /// every 5 kHz and 12.5 kHz frequency, nothing finer.
    fn unstorable_frequency(&self, rx_mhz: f64) -> Option<String> {
        crate::radios::yaesu_ft60::memory::encode_freq((rx_mhz * 1e6).round() as u64).err()
    }

    /// Whatever the encoder would refuse.
    fn unstorable_channel(&self, c: &crate::models::Channel) -> Option<String> {
        memory::encode_channel(self.0.layout, c, &[0; layout::ENTRY_LEN]).err()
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

fn identity_of(v: &Variant, image: &[u8]) -> RadioIdentity {
    RadioIdentity {
        matched: v.short.to_string(),
        ident_hex: hex(&image[..HEADER_LEN.min(image.len())]),
        ident_ascii: Some(String::from_utf8_lossy(&image[..5.min(image.len())]).into_owned()),
    }
}

pub(crate) struct Session<'a> {
    pub v: &'static Variant,
    pub p: &'a mut dyn SerialPort,
    pub panel: &'a dyn Panel,
    pub patience: Patience,
}

impl Session<'_> {
    fn read(&mut self, purpose: &str) -> Result<Vec<u8>, String> {
        let _ = self.p.clear(serialport::ClearBuffer::Input);
        self.panel.say(&format!(
            "{purpose}: if the radio is not showing CLONE — {}. Then {}. \
             The app is listening.",
            self.v.keys.clone_mode, self.v.keys.send
        ));
        protocol::read_clone(self.v, &mut *self.p, self.patience)
    }

    fn write(&mut self, image: &[u8], purpose: &str) -> Result<(), String> {
        check_image(self.v.layout, self.v.short, image)?;
        self.panel.wait(&format!(
            "{purpose}: if the radio is not showing CLONE — {}. Then {} \
             and click Continue.",
            self.v.keys.clone_mode, self.v.keys.receive
        ))?;
        protocol::write_clone(self.v, &mut *self.p, image, self.patience)
    }

    /// Read the radio back and compare. Non-fatal: every block was
    /// acknowledged by now.
    fn verify(&mut self, written: &[u8], purpose: &str) -> (bool, Option<String>) {
        match self.read(purpose) {
            Ok(after) if after == written => (true, None),
            Ok(after) => {
                let differ = after.iter().zip(written).filter(|(a, b)| a != b).count();
                (
                    false,
                    Some(format!(
                        "Every block was acknowledged, but the read-back differs from what was \
                         written in {differ} bytes. Download again to see what the radio holds."
                    )),
                )
            }
            Err(e) => (false, Some(format!("Written, but the read-back check could not run ({e})."))),
        }
    }

    pub(crate) fn program(&mut self, req: &ImageProgramRequest) -> Result<CodeplugProgramReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = req.backup_dir.join(backup_filename(self.v, "prewrite", req.label, &stamp));

        let base = self.read("Programming, step 1 of 3 — first, a backup of the radio")?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        // Refused whole, before the operator is asked for anything, if a
        // channel cannot be held.
        let built = program::build_image(self.v, req.model, req.channels, req.banks, &base)?;
        let mut image = built.image;
        let mut warnings = built.warnings;
        let settings_written = match req.settings {
            Some((settings, schema)) => {
                let (n, refused) = settings::apply_settings(self.v.fields, &mut image, schema, settings)?;
                warnings.extend(settings::not_written(&refused));
                Some(n)
            }
            None => None,
        };
        fix_checksum(self.v.layout, &mut image);

        self.write(&image, "Programming, step 2 of 3 — the write").map_err(|e| {
            with_restore_hint(
                e,
                &backup_path,
                "Keep that file. \"Restore backup…\" in this dialog sends it back over the same \
                 cable — it is the only copy of what was on the radio before this write.",
            )
        })?;
        let (verified, note) = self.verify(&image, "Programming, step 3 of 3 — checking the write");

        Ok(CodeplugProgramReport {
            channels_written: req.channels.len(),
            slots_cleared: self.v.layout.slots - req.channels.len(),
            settings_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            channels: program::decode_sample(self.v.layout, &image),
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
        let backup_path = backup_dir.join(backup_filename(self.v, "presettings", "", &stamp));
        let base = self.read("Writing settings, step 1 of 3 — first, a backup of the radio")?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let mut image = base.clone();
        let (fields_written, refused) = settings::apply_settings(self.v.fields, &mut image, schema_json, settings)?;
        fix_checksum(self.v.layout, &mut image);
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

        self.write(&image, "Writing settings, step 2 of 3 — the write").map_err(|e| {
            with_restore_hint(
                e,
                &backup_path,
                "Keep that file — it is the radio as it was read, and \"Restore backup…\" sends it \
                 back over the same cable.",
            )
        })?;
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

    /// Read first — the radio on the cable has to be this model, and the same
    /// US or European version as the file — then write the backup and read back.
    pub(crate) fn restore(&mut self, file: &[u8]) -> Result<(), String> {
        let image = restore_image(self.v, file)?;
        let now = self.read("Restore, step 1 of 3 — checking which radio this is")?;
        if now[..HEADER_LEN] != image[..HEADER_LEN] {
            return Err(format!(
                "This backup came from a different version of the {} (header {}; this radio sends {}), a US \
                 radio's from a European one's or the other way round. Nothing was written.",
                self.v.short,
                hex(&image[..HEADER_LEN]),
                hex(&now[..HEADER_LEN])
            ));
        }
        self.write(&image, "Restore, step 2 of 3 — the write")?;
        match self.verify(&image, "Restore, step 3 of 3 — checking the write") {
            (true, _) => Ok(()),
            (false, note) => Err(format!(
                "The radio acknowledged every block of the restore, but it was not confirmed: {}",
                note.unwrap_or_default()
            )),
        }
    }
}

/// `ft8800-prewrite-my-codeplug-20261220-101500.img`.
pub(crate) fn backup_filename(v: &Variant, kind: &str, label: &str, stamp: &impl std::fmt::Display) -> String {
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
        format!("{}-{kind}-{stamp}.img", v.file_prefix)
    } else {
        format!("{}-{kind}-{slug}-{stamp}.img", v.file_prefix)
    }
}

/// A file picked for restore, as this model's image: CHIRP's metadata trailer
/// is dropped, and the file refused unless CHIRP saved it as this model. Then
/// the shape, model code and checksum are checked.
pub(crate) fn restore_image<'a>(v: &Variant, file: &'a [u8]) -> Result<Cow<'a, [u8]>, String> {
    let len = v.layout.image_len;
    let mut image = file;
    if file.len() > len && file[len..].starts_with(CHIRP_METADATA_MAGIC) {
        let model = chirp_metadata_model(&file[len + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
            "this file has CHIRP's metadata, but it does not say which radio it came from, so it is \
             not written to one."
                .to_string()
        })?;
        if !v.chirp_models.iter().any(|m| m.eq_ignore_ascii_case(&model)) {
            return Err(format!(
                "CHIRP saved this file as a {model}, not an {}. Pick a backup taken from an {}.",
                v.short, v.short
            ));
        }
        image = &file[..len];
    }
    check_image(v.layout, v.short, image)?;
    Ok(Cow::Borrowed(image))
}

impl YaesuFt7800Family {
    fn with_session<T>(&self, port: &str, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
        let mut p = protocol::open_port(port)?;
        let mut s = Session { v: self.0, p: &mut *p, panel: &OperatorPanel, patience: PATIENCE };
        f(&mut s)
    }
}

impl ImageReader for YaesuFt7800Family {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let image = self.with_session(port, |s| s.read("Backup"))?;
        Ok((identity_of(self.0, &image), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        program::decode_sample(self.0.layout, image)
    }
}

impl ImageProgrammer for YaesuFt7800Family {
    /// The settings sit in the same image, and the encoder is a patch.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        self.with_session(port, |s| s.write(image, "Write"))
    }

    fn build_image(&self, model: &RadioModel, channels: &[SlotChannel], base: &[u8]) -> Result<Vec<u8>, String> {
        check_image(self.0.layout, self.0.short, base)?;
        program::build_image(self.0, model, channels, &[], base).map(|b| b.image)
    }

    fn program_codeplug(&self, port: &str, req: &ImageProgramRequest) -> Result<CodeplugProgramReport, String> {
        self.with_session(port, |s| s.program(req))
    }
}

impl ImageRestorer for YaesuFt7800Family {
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        restore_image(self.0, image).map(|_| ())
    }

    /// CHIRP's trailer is not sent.
    fn restore_len(&self, image: &[u8]) -> usize {
        restore_image(self.0, image).map_or(image.len(), |i| i.len())
    }

    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        self.with_session(port, |s| s.restore(image))
    }
}

impl SettingsReader for YaesuFt7800Family {
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let image = self.with_session(port, |s| s.read("Read settings"))?;
        let settings = settings::decode_settings(self.0.fields, &image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for YaesuFt7800Family {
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
