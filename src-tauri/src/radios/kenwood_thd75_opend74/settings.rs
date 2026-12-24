//! The menu settings over USB: the stock radio's measured table, applied to the
//! image `usb.rs` reads instead of to a `.d75` from the card.
//!
//! OpenD74's own settings (the DMR ID in menu 993 and its neighbours) are not in
//! that table, so nothing here reads or changes them.

use std::path::Path;

use serde_json::Value;
use serialport::SerialPort;

use crate::radios::driver::{
    with_restore_hint, SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter,
};
use crate::radios::kenwood_thd75::{d75::RADIO_BODY_LEN, settings as stock};

use super::usb::{connect, read_image, session, write_changes, BLOCK_LEN, MEMORY_BLOCKS};
use super::KenwoodThd75OpenD74;

/// Every setting is in front of the memories.
const SETTINGS_BLOCKS: std::ops::Range<usize> = 0..MEMORY_BLOCKS.start;

/// A settings write also starts from the profile page, which has no restore of
/// its own, so this names the dialog that does.
const RESTORE_HOW: &str = "Put it back with \"Restore backup…\" in the Program Radio dialog: open a \
                           codeplug for this radio under Codeplugs and pick that file.";

fn read_on(p: &mut dyn SerialPort) -> Result<SettingsCapture, String> {
    session(p, |p, _| {
        let image = read_image(p)?;
        Ok(SettingsCapture {
            settings: stock::decode_settings(&image[..RADIO_BODY_LEN]),
            backup: image,
            backup_ext: "img",
        })
    })
}

fn write_on(
    p: &mut dyn SerialPort,
    settings: &Value,
    backup: &Path,
) -> Result<SettingsWriteReport, String> {
    let settings = settings.as_object().ok_or("This profile's settings are not a list of settings.")?;
    session(p, |p, _| {
        let base = read_image(p)?;
        std::fs::write(backup, &base)
            .map_err(|e| format!("could not write {}: {e}", backup.display()))?;
        let mut image = base.clone();
        let fields = stock::apply_settings(&mut image[..RADIO_BODY_LEN], settings);
        let (blocks, bad) = write_changes(p, &base, &image, SETTINGS_BLOCKS)
            .map_err(|e| with_restore_hint(e, backup, RESTORE_HOW))?;
        let note = if blocks.is_empty() {
            Some("The radio already holds these settings; nothing was written.".into())
        } else if bad.is_empty() {
            None
        } else {
            Some(format!(
                "{} of {} blocks read back differently. Keep the backup; restore it if the radio \
                 misbehaves.",
                bad.len(),
                blocks.len()
            ))
        };
        Ok(SettingsWriteReport {
            fields_written: if blocks.is_empty() { 0 } else { fields },
            verified: Some(bad.is_empty()),
            note,
            backup_path: backup.to_string_lossy().into_owned(),
            expected_path: None,
            windows_written: blocks.iter().map(|b| format!("{:#07X}", b * BLOCK_LEN)).collect(),
        })
    })
}

impl SettingsReader for KenwoodThd75OpenD74 {
    fn read_settings(&self, port: &str, _schema_json: &str) -> Result<SettingsCapture, String> {
        read_on(&mut *connect(port)?.0)
    }
}

impl SettingsWriter for KenwoodThd75OpenD74 {
    /// The values arrive already checked against the schema's ranges, blanks removed.
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        _schema_json: &str,
        backup_dir: &Path,
    ) -> Result<SettingsWriteReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup = backup_dir.join(format!("kenwood_thd75_opend74-presettings-{stamp}.img"));
        write_on(&mut *connect(port)?.0, settings, &backup)
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
