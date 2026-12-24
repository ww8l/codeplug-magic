//! Icom IC-2730A and IC-2730E (`icom_ic2730a`, `icom_ic2730e`) — Experimental
//! (#168).
//!
//! Ported from CHIRP's `chirp/drivers/ic2730.py` (GPLv3-or-later; Rhett
//! Robinson, settings by Rick DeWitt, the IC-2730E by the CHIRP contributors;
//! CHIRP 7dd6b67) and its Icom clone protocol `icf.py`, and checked against the
//! IC-2730A/E manual and Icom's EXMENU reference. Nobody here owns an IC-2730:
//! nothing about it has been confirmed on a radio, so it ships Experimental and
//! the app warns before every write. See `docs/radios/icom-ic2730.md`.
//!
//! A dual-band mobile programmed over the clone cable in the SP2 jack by Icom's
//! clone protocol, the ID-5100's (hardware-proven here) with 2-byte addresses:
//! the whole 0x5340-byte image is read, patched and written back.
//!
//! - `layout`   — offsets, and what differs between the A and the E.
//! - `memory`   — 17-byte records, flag bitmaps, banks.
//! - `program`  — the codeplug build: channels + banks into a read image.
//! - `protocol` — the clone session.
//! - `settings` — the menu settings, riding out inside the same image.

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

use std::path::Path;
use std::time::Duration;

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
use layout::{Model, CHANNEL_COUNT, IC2730A, IC2730E, IMAGE_LEN, MEMORY_END, WRITE_COUNTER};

/// The driver for one [`Model`].
pub(crate) struct IcomIc2730(pub &'static Model);

/// Registry entries.
pub(crate) static DRIVER_A: IcomIc2730 = IcomIc2730(&IC2730A);
pub(crate) static DRIVER_E: IcomIc2730 = IcomIc2730(&IC2730E);

impl RadioDriver for IcomIc2730 {
    fn key(&self) -> &'static str {
        self.0.key
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name
    }

    fn hardware_verified(&self) -> bool {
        false
    }

    /// The rate the radio answers its ID query on. The clone itself switches
    /// to [`protocol::BAUD_CLONE`] mid-session.
    fn baud(&self) -> u32 {
        self.0.baud_initial
    }

    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        open_identified(self.0, port).map(|(_, id)| id)
    }

    fn connection_hint(&self) -> Option<&'static str> {
        Some(
            "The IC-2730's clone cable (OPC-478UC or equivalent) plugs into the SP2 speaker jack on the \
             back. Unplug it when you are done: while it is in, there is no right-side audio.",
        )
    }

    /// FM, FM-N and AM are what the record holds (and AM-N, which the app has
    /// no channel mode for).
    fn analog_modes(&self) -> &'static [&'static str] {
        &["FM", "NFM", "AM"]
    }

    /// Whatever the encoder would refuse.
    fn unstorable_channel(&self, c: &crate::models::Channel) -> Option<String> {
        let ec = crate::commands::export::ExpandedChannel {
            channel: c.clone(),
            tg_label: None,
            timeslot: None,
            tg_number: None,
            tg_call_type: None,
            tg_inline: false,
        };
        memory::encode_channel(&ec, "").err()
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

/// Open the port and identify, retrying silence. The ID-5100 (same protocol)
/// ignores ID queries for 6.8 s after a clone read ends — measured there, and
/// assumed here because it costs nothing: five attempts ~1.5 s apart.
fn open_identified(m: &'static Model, port: &str) -> Result<(Box<dyn SerialPort>, RadioIdentity), String> {
    let mut last = String::new();
    for attempt in 0..5 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(1500));
        }
        let opened = protocol::open_port(port, m).and_then(|mut p| protocol::identify(&mut *p, m).map(|id| (p, id)));
        match opened {
            Ok(pair) => return Ok(pair),
            // Only silence is worth waiting out.
            Err(e) if !e.contains("did not answer") => return Err(e),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn reopen(m: &'static Model, port: &str) -> Result<Box<dyn SerialPort>, String> {
    open_identified(m, port).map(|(p, _)| p)
}

/// The three clone sessions a write is made of, over one port name. The tests
/// replace it with one that talks to a fake radio.
pub(crate) trait Link {
    fn read(&mut self) -> Result<Vec<u8>, String>;
    fn write(&mut self, image: &[u8]) -> Result<(), String>;
}

struct SerialLink {
    m: &'static Model,
    port: String,
}

impl Link for SerialLink {
    fn read(&mut self) -> Result<Vec<u8>, String> {
        let mut p = reopen(self.m, &self.port)?;
        protocol::download(&mut *p, self.m)
    }

    fn write(&mut self, image: &[u8]) -> Result<(), String> {
        let mut p = reopen(self.m, &self.port)?;
        protocol::upload(&mut *p, self.m, image)
    }
}

/// Read the radio again after a write. CHIRP's upload prompt: "Cycle power on
/// the radio to exit clone mode". A read that fails while the operator does
/// that is retried within a bound.
fn read_back(link: &mut dyn Link, patience: Duration) -> Result<Vec<u8>, String> {
    let deadline = std::time::Instant::now() + patience;
    loop {
        match link.read() {
            Ok(image) => return Ok(image),
            Err(e) if std::time::Instant::now() >= deadline => return Err(e),
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// Addresses that did not read back as written.
///
/// The memory area — records, flag bitmaps, bank table, comment and bank names,
/// everything below [`MEMORY_END`] — must match. Above it the radio keeps
/// settings and its own state (VFO, last-used memories, the write counter), and
/// nobody has measured what it rewrites by itself around the power cycle a write
/// ends with; CS-2730 rewrites 24 such bytes in 0x5060-0x52FF. So above it only
/// the bytes this write CHANGED are held to it, as on the ID-5100.
fn mismatches(base: &[u8], built: &[u8], after: &[u8]) -> usize {
    (0..IMAGE_LEN)
        .filter(|&i| {
            let ours = i < MEMORY_END || base[i] != built[i];
            ours && !(WRITE_COUNTER..WRITE_COUNTER + 2).contains(&i) && built[i] != after[i]
        })
        .count()
}

/// Upload, then read back and count what did not stick. An upload failure is
/// an error, with `hint` attaching the backup path; the verification is not.
fn write_and_verify(
    m: &Model,
    link: &mut dyn Link,
    base: &[u8],
    image: &[u8],
    patience: Duration,
    hint: impl Fn(String) -> String,
) -> Result<(bool, Option<String>), String> {
    check_image(m, image)?;
    link.write(image).map_err(&hint)?;
    Ok(match read_back(link, patience) {
        Ok(after) => match mismatches(base, image, &after) {
            0 => (true, None),
            n => (
                false,
                Some(format!(
                    "The radio confirmed the write, but {n} bytes of what was written did not read back the \
                     same. Power-cycle the radio and use Download to confirm what it is holding."
                )),
            ),
        },
        Err(e) => (
            false,
            Some(format!(
                "Write completed, but read-back verification could not run ({e}). Power-cycle the radio and \
                 use Download to confirm."
            )),
        ),
    })
}

/// Refuse an image the radio might refuse — and answer by resetting itself.
/// Length, then every used memory's frequency against the receiver.
fn check_image(m: &Model, image: &[u8]) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        return Err(format!("this file is {} bytes; an {} image is {IMAGE_LEN}", image.len(), m.short));
    }
    for slot in (0..CHANNEL_COUNT).filter(|&s| memory::is_used(image, s)) {
        let mhz = memory::read_record(image, slot).rx_hz() / 1e6;
        if !layout::covers(m, mhz) {
            return Err(format!(
                "memory {slot} in this file is {mhz:.4} MHz, outside what the {} can receive. An Icom radio \
                 can reject a whole clone over such a memory and reset itself to factory defaults, so \
                 nothing was sent.",
                m.short
            ));
        }
    }
    Ok(())
}

/// A file picked for restore, as this model's image: CHIRP's metadata trailer
/// is dropped, and the file refused unless CHIRP saved it as this model.
pub(crate) fn restore_image<'a>(m: &Model, file: &'a [u8]) -> Result<&'a [u8], String> {
    let mut image = file;
    if file.len() > IMAGE_LEN && file[IMAGE_LEN..].starts_with(CHIRP_METADATA_MAGIC) {
        let model = chirp_metadata_model(&file[IMAGE_LEN + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
            "this file has CHIRP's metadata, but it does not say which radio it came from, so it is not \
             written to one."
                .to_string()
        })?;
        if !m.chirp_models.iter().any(|c| c.eq_ignore_ascii_case(&model)) {
            return Err(format!(
                "CHIRP saved this file as an {model}, not an {}. Pick a backup taken from an {}.",
                m.short, m.short
            ));
        }
        image = &file[..IMAGE_LEN];
    }
    check_image(m, image)?;
    Ok(image)
}

/// `ic2730a-prewrite-my-codeplug-20261221-101500.img`.
fn backup_filename(m: &Model, kind: &str, label: &str, stamp: &impl std::fmt::Display) -> String {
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
        format!("{}-{kind}-{stamp}.img", m.file_prefix)
    } else {
        format!("{}-{kind}-{slug}-{stamp}.img", m.file_prefix)
    }
}

fn save_backup(path: &Path, image: &[u8]) -> Result<(), String> {
    std::fs::write(path, image).map_err(|e| format!("could not write backup {}: {e}", path.display()))
}

const READ_BACK_PATIENCE: Duration = Duration::from_secs(120);

/// Download and back up, build the codeplug into THAT image, upload, read back.
pub(crate) fn program(
    m: &Model,
    link: &mut dyn Link,
    req: &ImageProgramRequest,
    patience: Duration,
) -> Result<CodeplugProgramReport, String> {
    if req.channels.len() > CHANNEL_COUNT {
        return Err(format!(
            "Codeplug has {} programmable channels, but the {} holds only {CHANNEL_COUNT}.",
            req.channels.len(),
            m.short
        ));
    }
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup_path = req.backup_dir.join(backup_filename(m, "prewrite", req.label, &stamp));
    let base = link.read()?;
    save_backup(&backup_path, &base)?;

    // Built before the radio is touched again, so a codeplug that cannot be
    // built never starts a write.
    let mut built = program::build_codeplug(m, req.model, req.channels, req.banks, &base)?;
    let settings_written = match req.settings {
        Some((values, schema)) => {
            let (n, refused) = settings::apply_settings(&mut built.image, schema, values)?;
            built.warnings.extend(settings::not_written(&refused));
            Some(n)
        }
        None => None,
    };
    let hint = |e: String| {
        with_restore_hint(
            e,
            &backup_path,
            "Keep that file. \"Restore backup…\" in this dialog sends it back over the same cable — it is \
             the only copy of what was on the radio before this write.",
        )
    };
    let (verified, note) = write_and_verify(m, link, &base, &built.image, patience, hint)?;

    Ok(CodeplugProgramReport {
        channels_written: req.channels.len(),
        slots_cleared: CHANNEL_COUNT - req.channels.len(),
        settings_written,
        verified: Some(verified),
        note,
        backup_path: backup_path.to_string_lossy().to_string(),
        channels: program::decode_sample(&built.image),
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
        warnings: built.warnings,
    })
}

pub(crate) fn write_settings(
    m: &Model,
    link: &mut dyn Link,
    settings: &Value,
    schema_json: &str,
    backup_dir: &Path,
    patience: Duration,
) -> Result<SettingsWriteReport, String> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup_path = backup_dir.join(backup_filename(m, "presettings", "", &stamp));
    let base = link.read()?;
    save_backup(&backup_path, &base)?;

    let mut image = base.clone();
    let (fields_written, refused) = settings::apply_settings(&mut image, schema_json, settings)?;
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
    let hint = |e: String| {
        with_restore_hint(
            e,
            &backup_path,
            "Keep that file — it is the radio as it was read, and \"Restore backup…\" sends it back over \
             the same cable.",
        )
    };
    let (verified, note) = write_and_verify(m, link, &base, &image, patience, hint)?;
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

/// Read first — the radio on the cable has to be this model, which the end
/// frame of its read proves — then write the backup and read back.
pub(crate) fn restore(m: &Model, link: &mut dyn Link, file: &[u8], patience: Duration) -> Result<(), String> {
    let image = restore_image(m, file)?;
    let base = link.read()?;
    match write_and_verify(m, link, &base, image, patience, |e| e)? {
        (true, _) => Ok(()),
        (false, note) => Err(format!(
            "The radio confirmed the restore, but it was not verified: {}",
            note.unwrap_or_default()
        )),
    }
}

impl IcomIc2730 {
    fn link(&self, port: &str) -> SerialLink {
        SerialLink { m: self.0, port: port.to_string() }
    }
}

impl ImageReader for IcomIc2730 {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let (mut p, ident) = open_identified(self.0, port)?;
        let image = protocol::download(&mut *p, self.0)?;
        Ok((ident, image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        program::decode_sample(image)
    }
}

impl ImageProgrammer for IcomIc2730 {
    /// The settings sit in the same image, and the encoder is a patch.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn after_write_instruction(&self) -> Option<&'static str> {
        Some(
            "When the write finishes, switch the radio off and on to leave clone mode (CHIRP's advice for \
             this radio). The app reads it back to verify once it is up again.",
        )
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        check_image(self.0, image)?;
        self.link(port).write(image)
    }

    fn build_image(&self, model: &RadioModel, channels: &[SlotChannel], base: &[u8]) -> Result<Vec<u8>, String> {
        program::build_codeplug(self.0, model, channels, &[], base).map(|b| b.image)
    }

    fn program_codeplug(&self, port: &str, req: &ImageProgramRequest) -> Result<CodeplugProgramReport, String> {
        program(self.0, &mut self.link(port), req, READ_BACK_PATIENCE)
    }
}

impl ImageRestorer for IcomIc2730 {
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        restore_image(self.0, image).map(|_| ())
    }

    /// CHIRP's trailer is not sent.
    fn restore_len(&self, image: &[u8]) -> usize {
        restore_image(self.0, image).map_or(image.len(), |i| i.len())
    }

    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        restore(self.0, &mut self.link(port), image, READ_BACK_PATIENCE)
    }
}

impl SettingsReader for IcomIc2730 {
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let image = self.link(port).read()?;
        let settings = settings::decode_settings(&image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for IcomIc2730 {
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &Path,
    ) -> Result<SettingsWriteReport, String> {
        write_settings(self.0, &mut self.link(port), settings, schema_json, backup_dir, READ_BACK_PATIENCE)
    }
}
