//! Yaesu FT-817, FT-817ND and FT-818ND (`yaesu_ft817`, `yaesu_ft817nd`,
//! `yaesu_ft818nd`) — Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/ft817.py` and `ft818.py`
//! (GPLv2-or-later, by Filippi Marco IZ3GME, Vinny Stipo (FT-818) and the CHIRP
//! contributors; CHIRP b63b38d1), and checked against G4HFQ's FTBasicMMO
//! 1.3.7, a clone programmer for exactly these radios, driven in a VM against
//! a mock radio on a named pipe. It read and wrote all five of CHIRP's models
//! (FT-817, FT-817ND, FT-817ND US, FT-818ND, FT-818ND US) with this framing
//! and these block tables. Nobody here owns one of these radios: nothing about
//! them has been confirmed on hardware, so they ship Experimental and the app
//! warns before every write. See `docs/radios/yaesu-ft817-family.md`.
//!
//! One driver per model, all from this module ([`Variant`]): the three share
//! the record, the settings block and the protocol, and differ in the layout
//! (the FT-818ND's extra VFO pair moves everything after it by 0x34; the
//! original FT-817 has no 60 m channels) and in the form (the FT-817 has two
//! display colours and no EMERGENCY). The US models are not separate drivers:
//! a US radio sends one more block, so the radio says which it is.
//!
//! This is not the FT-857D's driver and shares no code with it. Their clone
//! frame is the same shape, but the block tables, the keys and the record all
//! differ, and the FT-857D is hardware-verified and untouched.
//!
//! ## The front-panel session
//!
//! The clone has no handshake; the radio's keys start it. A program is three
//! operator steps on one open port: [A] to send the backup, [C] (RX) and
//! Continue for the write, [A] for the read-back. A restore reads first too —
//! the file's kind (US or export) has to match the radio's before a byte goes
//! out. The operator is told each step through [`Panel`], which the tests
//! replace with one that presses the mock radio's keys.
//!
//! ⚠ What the mock proves is the session's sequencing against the protocol
//! CHIRP and FTBasicMMO speak, not the radio.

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
    with_restore_hint, CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest,
    ImageProgrammer, ImageReader, ImageRestorer, RadioDriver, RadioIdentity, SettingsCapture,
    SettingsReader, SettingsWriteReport, SettingsWriter,
};
use crate::radios::operator;
use layout::{Layout, CHANNEL_COUNT};
use protocol::{Patience, CLONE_MODE_STEP, PATIENCE, RCV_STEP, SEND_STEP};

/// One model of the family.
pub(crate) struct Variant {
    pub key: &'static str,
    pub display_name: &'static str,
    /// What errors and the protocol call it ("FT-817ND").
    pub short: &'static str,
    pub layout: &'static Layout,
    /// The model names CHIRP writes in an `.img`'s metadata for this radio.
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`ft817nd-prewrite-….img`).
    pub file_prefix: &'static str,
}

pub(crate) static FT817: Variant = Variant {
    key: "yaesu_ft817",
    display_name: "Yaesu FT-817",
    short: "FT-817",
    layout: &layout::FT817,
    chirp_models: &["FT-817"],
    file_prefix: "ft817",
};

pub(crate) static FT817ND: Variant = Variant {
    key: "yaesu_ft817nd",
    display_name: "Yaesu FT-817ND",
    short: "FT-817ND",
    layout: &layout::FT817ND,
    chirp_models: &["FT-817ND", "FT-817ND (US)"],
    file_prefix: "ft817nd",
};

/// CHIRP calls the export model "FT-818" and the US one "FT-818ND (US)"; the
/// radio is an FT-818ND either way (Yaesu's manual).
pub(crate) static FT818ND: Variant = Variant {
    key: "yaesu_ft818nd",
    display_name: "Yaesu FT-818ND",
    short: "FT-818ND",
    layout: &layout::FT818,
    chirp_models: &["FT-818", "FT-818ND (US)"],
    file_prefix: "ft818nd",
};

/// The driver for one [`Variant`].
pub(crate) struct YaesuFt817Family(pub &'static Variant);

/// Registry entries.
pub(crate) static DRIVER_FT817: YaesuFt817Family = YaesuFt817Family(&FT817);
pub(crate) static DRIVER_FT817ND: YaesuFt817Family = YaesuFt817Family(&FT817ND);
pub(crate) static DRIVER_FT818ND: YaesuFt817Family = YaesuFt817Family(&FT818ND);

impl RadioDriver for YaesuFt817Family {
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

    /// Over CAT, with the radio switched on normally: the clone has no
    /// handshake. Reads nothing but the displayed frequency, and cannot tell
    /// the three models apart — the clone's block lengths do that.
    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let (baud, reply) = protocol::cat_identify(port)?;
        Ok(RadioIdentity {
            matched: format!("FT-817/818 CAT at {baud}"),
            ident_hex: hex(&reply),
            ident_ascii: Some(protocol::cat_reply_text(&reply)),
        })
    }

    /// `memory.rs` writes every mode the channel library has an analog name for.
    fn analog_modes(&self) -> &'static [&'static str] {
        &["FM", "NFM", "AM", "USB", "LSB", "CW"]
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

// ============================================================
// The operator
// ============================================================

/// Who presses the radio's keys. [`OperatorPanel`] tells the person at the
/// radio; the tests press the mock radio's.
pub(crate) trait Panel {
    /// An instruction the radio confirms itself (its data arriving).
    fn say(&self, text: &str);
    /// An instruction nothing can confirm (a radio in RX is silent): block
    /// until the operator clicks Continue.
    fn wait(&self, text: &str) -> Result<(), String>;
}

pub(crate) struct OperatorPanel;

impl Panel for OperatorPanel {
    fn say(&self, text: &str) {
        operator::say(text);
    }

    fn wait(&self, text: &str) -> Result<(), String> {
        operator::wait(text, operator::WAIT_LIMIT)
    }
}

/// One session on one open port.
pub(crate) struct Session<'a> {
    pub v: &'static Variant,
    pub p: &'a mut dyn SerialPort,
    pub panel: &'a dyn Panel,
    pub patience: Patience,
}

impl Session<'_> {
    /// Listen, ask for [A], and take the image.
    fn read(&mut self, purpose: &str) -> Result<Vec<u8>, String> {
        let _ = self.p.clear(serialport::ClearBuffer::Input);
        self.panel.say(&format!(
            "{purpose}: if the radio is not showing CLONE MODE — {CLONE_MODE_STEP}. Then \
             {SEND_STEP}. The app is listening."
        ));
        protocol::read_clone(&mut *self.p, self.v.layout, self.v.short, self.patience, &mut |_, _| {})
    }

    /// Ask for [C], wait for Continue, and send the image.
    fn write(&mut self, image: &[u8], purpose: &str) -> Result<(), String> {
        protocol::check_image(self.v.layout, self.v.short, image)?;
        self.panel.wait(&format!(
            "{purpose}: if the radio is not showing CLONE MODE — {CLONE_MODE_STEP}. Then \
             {RCV_STEP} and click Continue."
        ))?;
        protocol::write_clone(&mut *self.p, self.v.layout, self.v.short, image, self.patience, &mut |_, _| {})
    }

    /// Read the radio back and compare with what was written. Non-fatal: every
    /// block was acknowledged by now.
    fn verify(&mut self, written: &[u8], purpose: &str) -> (bool, Option<String>) {
        match self.read(purpose) {
            Ok(after) if after == written => (true, None),
            Ok(after) if after.len() != written.len() => (
                false,
                Some(format!(
                    "Every block was acknowledged, but the read-back is {} bytes where {} were \
                     written. Download again to see what the radio holds.",
                    after.len(),
                    written.len()
                )),
            ),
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

    /// Back up, patch channels and the profile's settings into THAT image,
    /// write, read back.
    pub(crate) fn program(&mut self, req: &ImageProgramRequest) -> Result<CodeplugProgramReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = req.backup_dir.join(backup_filename(self.v, "prewrite", req.label, &stamp));

        // 1. Back up what the radio holds now.
        let base = self.read("Programming, step 1 of 3 — first, a backup of the radio")?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        // 2. Patch — refused whole, before the operator is asked for anything,
        //    if a channel cannot be held.
        let mut image = program::build_image(self.v.layout, req.model, req.channels, &base)?;
        let mut warnings = Vec::new();
        let settings_written = match req.settings {
            Some((settings, schema)) => {
                let (n, refused) = settings::apply_settings(self.v.layout, &mut image, schema, settings)?;
                warnings.extend(settings::not_written(&refused));
                Some(n)
            }
            None => None,
        };

        // 3. Write.
        self.write(&image, "Programming, step 2 of 3 — the write").map_err(|e| {
            with_restore_hint(
                e,
                &backup_path,
                "Keep that file. \"Restore backup…\" in this dialog sends it back over the same \
                 cable — it is the only copy of what was on the radio before this write.",
            )
        })?;

        // 4. Read back.
        let (verified, note) = self.verify(&image, "Programming, step 3 of 3 — checking the write");

        Ok(CodeplugProgramReport {
            channels_written: req.channels.len(),
            slots_cleared: CHANNEL_COUNT - req.channels.len(),
            settings_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            channels: program::decode_sample(self.v.layout, &image),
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

    /// The settings alone, channels untouched: back up, patch, write, read
    /// back. A profile that changes nothing skips the write and its
    /// front-panel steps.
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
        let (fields_written, refused) = settings::apply_settings(self.v.layout, &mut image, schema_json, settings)?;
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
                "Keep that file — it is the radio as it was read, and \"Restore backup…\" sends \
                 it back over the same cable.",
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

    /// Read the radio, refuse a backup of the other kind (US or export), write
    /// the backup, read back and compare.
    pub(crate) fn restore(&mut self, image: &[u8]) -> Result<(), String> {
        let image = restore_image(self.v, image)?;
        let radio = self.read("Restore, step 1 of 3 — checking which radio this is")?;
        if radio.len() != image.len() {
            let kind = |n: usize| if Some(n) == self.v.layout.us_len { "a US" } else { "an export" };
            return Err(format!(
                "This backup is {} {}'s ({} bytes) and the radio is {} {} ({} bytes). Nothing was \
                 written.",
                kind(image.len()),
                self.v.short,
                image.len(),
                kind(radio.len()),
                self.v.short,
                radio.len()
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

/// `ft817nd-prewrite-my-codeplug-20261205-101500.img`.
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
/// is dropped when it starts exactly where one of this model's image lengths
/// ends, and the file is refused unless CHIRP saved it as this model. Then
/// the shape is checked.
pub(crate) fn restore_image<'a>(v: &Variant, file: &'a [u8]) -> Result<Cow<'a, [u8]>, String> {
    let l = v.layout;
    for len in [Some(l.image_len), l.us_len].into_iter().flatten() {
        if file.len() > len && file[len..].starts_with(CHIRP_METADATA_MAGIC) {
            let model = chirp_metadata_model(&file[len + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
                "this file has CHIRP's metadata, but it does not say which radio it came from, so \
                 it is not written to one."
                    .to_string()
            })?;
            if !v.chirp_models.iter().any(|m| m.eq_ignore_ascii_case(&model)) {
                return Err(format!(
                    "CHIRP saved this file as a {model}, not an {}. Pick a backup taken from an {}.",
                    v.short, v.short
                ));
            }
            return Ok(Cow::Borrowed(&file[..len]));
        }
    }
    protocol::check_image(l, v.short, file)?;
    Ok(Cow::Borrowed(file))
}

fn identity_of(v: &Variant, image: &[u8]) -> RadioIdentity {
    RadioIdentity {
        matched: v.short.to_string(),
        ident_hex: hex(&image[..2.min(image.len())]),
        ident_ascii: Some(
            if v.layout.is_us(image) { "US model (sent its 60 m channels)" } else { "export model" }.into(),
        ),
    }
}

impl YaesuFt817Family {
    fn with_session<T>(&self, port: &str, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
        let mut p = protocol::open_port(port)?;
        let mut s = Session { v: self.0, p: &mut *p, panel: &OperatorPanel, patience: PATIENCE };
        f(&mut s)
    }
}

impl ImageReader for YaesuFt817Family {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let image = self.with_session(port, |s| s.read("Backup"))?;
        Ok((identity_of(self.0, &image), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        program::decode_sample(self.0.layout, image)
    }
}

impl ImageProgrammer for YaesuFt817Family {
    /// Yes: the settings sit in the same image, and the encoder is a patch — a
    /// key the profile does not carry stays as the radio had it.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        self.with_session(port, |s| s.write(image, "Write"))
    }

    fn build_image(&self, model: &RadioModel, channels: &[SlotChannel], base: &[u8]) -> Result<Vec<u8>, String> {
        protocol::check_image(self.0.layout, self.0.short, base)?;
        program::build_image(self.0.layout, model, channels, base)
    }

    /// Back up, patch, write, read back — three trips to the radio's front
    /// panel, one session.
    fn program_codeplug(&self, port: &str, req: &ImageProgramRequest) -> Result<CodeplugProgramReport, String> {
        self.with_session(port, |s| s.program(req))
    }
}

impl ImageRestorer for YaesuFt817Family {
    /// Shape (and CHIRP's model name, when the file carries one). Whether the
    /// radio is the same kind — US or export — is checked against the radio
    /// itself before the write.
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

impl SettingsReader for YaesuFt817Family {
    /// A clone read ([A]); the image is the session's backup.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let image = self.with_session(port, |s| s.read("Read settings"))?;
        let settings = settings::decode_settings(self.0.layout, &image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for YaesuFt817Family {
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
