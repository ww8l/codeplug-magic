//! Yaesu FT-60 (`yaesu_ft60`) — Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/ft60.py` (GPLv3-or-later; Dan Smith,
//! with settings by K. Arvanitis and the CHIRP contributors; CHIRP b63b38d1)
//! and checked against the FT-60R Operating Manual. Nobody here owns an FT-60:
//! nothing about it has been confirmed on a radio, so it ships Experimental
//! and the app warns before every write. See `docs/radios/yaesu-ft60.md`.
//!
//! ## The front-panel session
//!
//! The clone has no handshake; the radio's keys start it. A program is three
//! operator steps on one open port: [PTT] to send the backup, [MONI]
//! (--RX--) and Continue for the write, [PTT] for the read-back. The operator
//! is told each step through [`Panel`], which the tests replace with one that
//! presses the mock radio's keys.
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
use crate::radios::operator;
use layout::{check_image, fix_checksum, CHANNEL_COUNT, HEADER_LEN, IMAGE_LEN};
use protocol::{Patience, CLONE_MODE_STEP, PARTLY_WRITTEN, PATIENCE, RCV_STEP, SEND_STEP};

/// The models CHIRP writes in an `.img`'s metadata for this radio.
const CHIRP_MODELS: &[&str] = &["FT-60"];

pub(crate) struct YaesuFt60;

pub(crate) static DRIVER: YaesuFt60 = YaesuFt60;

impl RadioDriver for YaesuFt60 {
    fn key(&self) -> &'static str {
        "yaesu_ft60"
    }

    fn display_name(&self) -> &'static str {
        "Yaesu FT-60"
    }

    fn hardware_verified(&self) -> bool {
        false
    }

    fn baud(&self) -> u32 {
        protocol::BAUD
    }

    /// The FT-60 has no command port: the only thing it ever says is its
    /// clone. Identify is a read — the operator sends from the radio, the app
    /// checks the model code and the checksum. It writes nothing.
    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let image = self.with_session(port, |s| s.read("Identify"))?;
        Ok(identity_of(&image))
    }

    fn connection_hint(&self) -> Option<&'static str> {
        Some(
            "The FT-60's cable plugs into the MIC/SP jack, and the radio starts every transfer \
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
        memory::encode_freq((rx_mhz * 1e6).round() as u64).err()
    }

    /// Whatever the encoder would refuse.
    fn unstorable_channel(&self, c: &crate::models::Channel) -> Option<String> {
        memory::encode_channel(c, None).err()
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
        matched: "FT-60".to_string(),
        ident_hex: hex(&image[..HEADER_LEN.min(image.len())]),
        ident_ascii: Some(String::from_utf8_lossy(&image[..5.min(image.len())]).into_owned()),
    }
}

// ============================================================
// The operator
// ============================================================

pub(crate) trait Panel {
    /// An instruction the radio confirms itself (its data arriving).
    fn say(&self, text: &str);
    /// An instruction nothing can confirm (a radio in --RX-- is silent):
    /// block until the operator clicks Continue.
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

pub(crate) struct Session<'a> {
    pub p: &'a mut dyn SerialPort,
    pub panel: &'a dyn Panel,
    pub patience: Patience,
}

impl Session<'_> {
    fn read(&mut self, purpose: &str) -> Result<Vec<u8>, String> {
        let _ = self.p.clear(serialport::ClearBuffer::Input);
        self.panel.say(&format!(
            "{purpose}: if the radio is not showing CLONE — {CLONE_MODE_STEP}. Then {SEND_STEP}. \
             The app is listening."
        ));
        protocol::read_clone(&mut *self.p, self.patience, &mut |_, _| {})
    }

    fn write(&mut self, image: &[u8], purpose: &str) -> Result<(), String> {
        check_image(image)?;
        self.panel.wait(&format!(
            "{purpose}: if the radio is not showing CLONE — {CLONE_MODE_STEP}. Then {RCV_STEP} \
             and click Continue."
        ))?;
        protocol::write_clone(&mut *self.p, image, self.patience, &mut |_, _| {})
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
        let backup_path = req.backup_dir.join(backup_filename("prewrite", req.label, &stamp));

        let base = self.read("Programming, step 1 of 3 — first, a backup of the radio")?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        // Refused whole, before the operator is asked for anything, if a
        // channel cannot be held.
        let built = program::build_image(req.model, req.channels, req.banks, &base)?;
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
        fix_checksum(&mut image);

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
        fix_checksum(&mut image);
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

    /// Read first (an FT-60 must be on the cable), write the backup, read back.
    pub(crate) fn restore(&mut self, file: &[u8]) -> Result<(), String> {
        let image = restore_image(file)?;
        self.read("Restore, step 1 of 3 — checking which radio this is")?;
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

/// `ft60-prewrite-my-codeplug-20261220-101500.img`.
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
        format!("ft60-{kind}-{stamp}.img")
    } else {
        format!("ft60-{kind}-{slug}-{stamp}.img")
    }
}

/// A write that stopped, with the backup's name. The restore advice only when
/// something reached the radio: a refused header or a Cancel changed nothing.
/// The profile editor shows this too, and has no Restore button of its own, so
/// the advice names the window that has it.
pub(crate) fn write_failed(e: String, backup: &Path) -> String {
    if e.contains(PARTLY_WRITTEN) {
        return with_restore_hint(
            e,
            backup,
            "Keep that file. \"Restore backup…\" in the Program Radio window sends it back over the \
             same cable — it is the only copy of what was on the radio before this write.",
        );
    }
    format!("{e}\n\nThe radio is as it was. The backup just read from it is:\n\n    {}", backup.display())
}

/// A file picked for restore, as an FT-60 image: CHIRP's metadata trailer is
/// dropped, and the file refused unless CHIRP saved it as an FT-60. Then the
/// shape, model code and checksum are checked.
pub(crate) fn restore_image(file: &[u8]) -> Result<Cow<'_, [u8]>, String> {
    if file.len() > IMAGE_LEN && file[IMAGE_LEN..].starts_with(CHIRP_METADATA_MAGIC) {
        let model = chirp_metadata_model(&file[IMAGE_LEN + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
            "this file has CHIRP's metadata, but it does not say which radio it came from, so it is \
             not written to one."
                .to_string()
        })?;
        if !CHIRP_MODELS.iter().any(|m| m.eq_ignore_ascii_case(&model)) {
            return Err(format!("CHIRP saved this file as a {model}, not an FT-60. Pick a backup taken from an FT-60."));
        }
        let image = &file[..IMAGE_LEN];
        check_image(image)?;
        return Ok(Cow::Borrowed(image));
    }
    check_image(file)?;
    Ok(Cow::Borrowed(file))
}

impl YaesuFt60 {
    fn with_session<T>(&self, port: &str, f: impl FnOnce(&mut Session) -> Result<T, String>) -> Result<T, String> {
        let mut p = protocol::open_port(port)?;
        let mut s = Session { p: &mut *p, panel: &OperatorPanel, patience: PATIENCE };
        f(&mut s)
    }
}

impl ImageReader for YaesuFt60 {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let image = self.with_session(port, |s| s.read("Backup"))?;
        Ok((identity_of(&image), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        program::decode_sample(image)
    }
}

impl ImageProgrammer for YaesuFt60 {
    /// The settings sit in the same image, and the encoder is a patch.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        self.with_session(port, |s| s.write(image, "Write"))
    }

    fn build_image(&self, model: &RadioModel, channels: &[SlotChannel], base: &[u8]) -> Result<Vec<u8>, String> {
        check_image(base)?;
        program::build_image(model, channels, &[], base).map(|b| b.image)
    }

    fn program_codeplug(&self, port: &str, req: &ImageProgramRequest) -> Result<CodeplugProgramReport, String> {
        self.with_session(port, |s| s.program(req))
    }
}

impl ImageRestorer for YaesuFt60 {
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

impl SettingsReader for YaesuFt60 {
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let image = self.with_session(port, |s| s.read("Read settings"))?;
        let settings = settings::decode_settings(&image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for YaesuFt60 {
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
