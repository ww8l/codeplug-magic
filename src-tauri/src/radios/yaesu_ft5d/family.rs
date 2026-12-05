//! The FT5D's siblings — FT-1D, FT2D, FT3D — as Experimental models (#168).
//!
//! Each is programmed exactly the way the hardware-verified FT5D is: the
//! operator backs the radio up to its microSD card, the app patches memories,
//! flags, banks and the profile's settings into that `BACKUP.dat`, and the
//! radio's own SD CARD → BACKUP → Read from SD loads it back. No cable.
//!
//! The memory map is CHIRP's `ft1d.py` (GPLv3-or-later, by the CHIRP
//! contributors), which `ft2d.py` subclasses for the FT2D and FT3D — the same
//! one the FT5D's writer was measured against. What each model changes — the
//! card file's layout and checksum, the model token, the character table — was
//! read out of Yaesu's own programmers (ADMS-6, ADMS-8, ADMS-11), decompiled;
//! see [`super::sd_image::Variant`]. Nobody here owns one of these radios, so
//! nothing in this file has been confirmed on hardware.

use crate::radios::driver::{
    CardSettingsWriter, CodeplugExporter, ExportRequest, RadioDriver, RadioIdentity,
};

use super::sd_image::{patch_backup_v, patch_settings_v, Variant};

/// One family model as a driver. `analog_modes`, the 900 slots and the banks
/// are the FT5D's, because the record format is.
pub(crate) struct YaesuFtFamily(pub &'static Variant);

impl RadioDriver for YaesuFtFamily {
    /// The record has an AM bit and no narrow one, as on the FT5D.
    fn analog_modes(&self) -> &'static [&'static str] {
        &["FM", "AM"]
    }

    fn key(&self) -> &'static str {
        self.0.key
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name
    }

    /// Experimental: built from CHIRP and Yaesu's programmers, never run on a
    /// radio here.
    fn hardware_verified(&self) -> bool {
        false
    }

    /// Unused: nothing here opens a port.
    fn baud(&self) -> u32 {
        38400
    }

    /// There is no cable path to identify over.
    fn identify(&self, _port: &str) -> Result<RadioIdentity, String> {
        Err(format!(
            "The {} is programmed from its microSD card, not over a cable. On the radio, \
             SD CARD → BACKUP → Write to SD, put the card in this computer, and use the \
             card actions instead.",
            self.0.short
        ))
    }

    fn as_codeplug_exporter(&self) -> Option<&dyn CodeplugExporter> {
        Some(self)
    }
}

impl CodeplugExporter for YaesuFtFamily {
    fn export_format(&self) -> &'static str {
        self.0.export_format
    }

    fn target_extensions(&self) -> &'static [&'static str] {
        &["dat"]
    }

    /// In place, `.orig` kept once — the FT5D's rule, for the same reason: the
    /// path is the one the radio's Read from SD loads.
    fn export(&self, path: &str, req: &ExportRequest) -> Result<usize, String> {
        let v = self.0;
        patch_in_place(v, path, |template| {
            let image = patch_backup_v(
                v,
                template,
                req.channels,
                req.groups,
                req.model,
                req.profile_settings,
            )?;
            Ok((image, req.channels.len()))
        })
    }

    fn as_card_settings_writer(&self) -> Option<&dyn CardSettingsWriter> {
        Some(self)
    }
}

impl CardSettingsWriter for YaesuFtFamily {
    fn export_settings(
        &self,
        path: &str,
        settings: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<usize, String> {
        let v = self.0;
        patch_in_place(v, path, |template| patch_settings_v(v, template, settings))
    }
}

/// The family model a card format belongs to — what the card finder and the
/// settings reader dispatch on.
pub(crate) fn variant_for_format(format: &str) -> Option<&'static Variant> {
    [
        &crate::radios::yaesu_ft1d::DRIVER,
        &crate::radios::yaesu_ft2d::DRIVER,
        &crate::radios::yaesu_ft3d::DRIVER,
    ]
    .into_iter()
    .map(|d| d.0)
    .find(|v| v.export_format == format)
}

fn patch_in_place(
    v: &Variant,
    path: &str,
    patch: impl FnOnce(&[u8]) -> Result<(Vec<u8>, usize), String>,
) -> Result<usize, String> {
    if let Some(other) = folder_mismatch(v, path) {
        return Err(other);
    }
    let hint = format!(
        "Pick {}/BACKUP/BACKUP.dat on the radio's microSD card — back the radio up \
         first if it is not there.",
        v.folder
    );
    crate::radios::card_file::patch_in_place(path, &hint, patch)
}

/// The FT2D and FT-1D write the same 131072-byte file with no model in it, so
/// the file alone cannot say which radio made it. The folder the radio wrote
/// it into can: refuse a file in `<MODEL>/BACKUP/` when MODEL is ANOTHER
/// family model. Only the folder directly above `BACKUP` counts — that is the
/// one the radio names; a card or folder the operator called "FT2D" elsewhere
/// in the path says nothing. A file not in such a folder (a copy on the
/// desktop) is let through — the size and checksum are still checked.
pub(crate) fn folder_mismatch(v: &Variant, path: &str) -> Option<String> {
    const FOLDERS: [&str; 4] = ["FT1D", "FT2D", "FT3D", "FT5D"];
    let backup = std::path::Path::new(path).parent()?;
    if !backup.file_name()?.to_str()?.eq_ignore_ascii_case("BACKUP") {
        return None;
    }
    let found = backup.parent()?.file_name()?.to_str()?;
    if !FOLDERS.iter().any(|f| found.eq_ignore_ascii_case(f)) || found.eq_ignore_ascii_case(v.folder) {
        return None;
    }
    Some(format!(
        "This file is in the radio's {found} folder, so it is an {found} backup — not an {}'s. \
         Pick {}/BACKUP/BACKUP.dat, or switch the profile to the {found}.",
        v.short, v.folder
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radios::driver::DriverCapabilities;

    #[test]
    fn family_models_advertise_export_and_card_settings_only() {
        for d in [
            &crate::radios::yaesu_ft1d::DRIVER,
            &crate::radios::yaesu_ft2d::DRIVER,
            &crate::radios::yaesu_ft3d::DRIVER,
        ] {
            let caps = DriverCapabilities::of(d);
            assert!(caps.export, "{}", d.key());
            assert!(caps.write_card_settings, "{}", d.key());
            assert!(caps.clears_unused_slots, "{}", d.key());
            assert!(!caps.hardware_verified, "{}", d.key());
            assert!(
                !(caps.download_image || caps.program_image || caps.read_settings
                    || caps.write_settings || caps.program_codeplug || caps.usb_direct),
                "{}: no cable path",
                d.key()
            );
        }
    }

    /// Step 6's gate, for each sibling: one export through the registry's
    /// exporter carries the memories AND the profile's settings into the radio's
    /// own file, in place, keeping the untouched original once.
    #[test]
    fn an_export_carries_memories_and_settings_together() {
        use crate::commands::export::ExpandedChannel;
        use crate::models::Channel;
        use crate::radios::yaesu_ft5d::sd_image::{read_settings_v, test_backup, test_label};

        for (fmt, model, name) in [
            ("yaesu_ft1d_sd", "FT-1D", vec![27u8, 52, 56, 36, 1, 0xFF]),
            ("yaesu_ft2d_sd", "FT2D", b"Rpt 1\xFF".to_vec()),
            ("yaesu_ft3d_sd", "FT3D", b"Rpt 1\xFF".to_vec()),
        ] {
            let v = variant_for_format(fmt).unwrap();
            let dir = std::env::temp_dir()
                .join(format!("yaesu-family-{}-{}", v.folder, std::process::id()))
                .join(v.folder)
                .join("BACKUP");
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join("BACKUP.dat");
            let template = test_backup(v, 0x00);
            std::fs::write(&path, &template).unwrap();

            let ec = ExpandedChannel {
                channel: Channel {
                    id: 7,
                    name_short: Some("Rpt 1".into()),
                    rx_freq: 146.94,
                    tx_freq: Some(146.34),
                    dcs_polarity: "NN".into(),
                    cross_mode: "Tone->Tone".into(),
                    source: "test".into(),
                    ..Default::default()
                },
                tg_label: None,
                timeslot: None,
                tg_number: None,
                tg_call_type: None,
                tg_inline: false,
            };
            let refs = [&ec];
            let m = crate::seed::test_model(model);
            assert_eq!(m.export_format.as_deref(), Some(fmt));
            let req = ExportRequest {
                channels: &refs,
                groups: &[],
                model: &m,
                profile_settings: Some(r#"{"squelch-vfo-a":"5","mycall-callsign":"W1AW"}"#),
                memory_group: &[],
            };
            let exporter = crate::radios::registry::exporter_for_format(fmt).expect("exporter");
            assert_eq!(exporter.export(path.to_str().unwrap(), &req).unwrap(), 1, "{fmt}");

            let out = std::fs::read(&path).unwrap();
            assert_eq!(&test_label(v, &out, 0)[..name.len()], &name[..], "{fmt} name");
            let s = read_settings_v(v, &out).expect("still a valid backup");
            assert_eq!(s["squelch-vfo-a"], "5", "{fmt}");
            assert_eq!(s["mycall-callsign"], "W1AW", "{fmt}");
            assert_eq!(std::fs::read(path.with_extension("dat.orig")).unwrap(), template);
            let _ = std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap());
        }
    }

    #[test]
    fn every_family_format_names_its_variant() {
        for (fmt, key) in [
            ("yaesu_ft1d_sd", "yaesu_ft1d"),
            ("yaesu_ft2d_sd", "yaesu_ft2d"),
            ("yaesu_ft3d_sd", "yaesu_ft3d"),
        ] {
            assert_eq!(variant_for_format(fmt).map(|v| v.key), Some(key));
        }
        // The FT5D keeps its own commands; it is not dispatched through here.
        assert!(variant_for_format("yaesu_ft5d_sd").is_none());
    }

    /// The US receiver's gaps, from ADMS-8/ADMS-6's own frequency table (cpuType 0,
    /// `add_StepFreq`), which throws on anything outside it, and the FT2D/FT-1D
    /// manuals' "803–999 MHz, cellular blocked". A channel in a gap is refused at
    /// export instead of landing as a memory the radio will not tune.
    #[test]
    fn the_us_receivers_blocked_ranges_are_refused() {
        use crate::commands::export::{channel_fit, ChannelFit};
        use crate::models::Channel;
        for model in ["FT-1D", "FT2D", "FT3D"] {
            let m = crate::seed::test_model(model);
            let at = |f: f64| {
                let ch = Channel { rx_freq: f, tx_freq: Some(f), ..Default::default() };
                channel_fit(&ch, &m)
            };
            for f in [780.0, 835.0, 880.0, 927.5, 975.0] {
                assert!(matches!(at(f), ChannelFit::Excluded(_)), "{model} {f}");
            }
            for f in [162.55, 770.0, 851.0, 900.0, 950.0, 990.0] {
                assert!(!matches!(at(f), ChannelFit::Excluded(_)), "{model} {f}");
            }
            assert!(matches!(at(146.52), ChannelFit::Included), "{model}");
        }
    }

    #[test]
    fn a_backup_in_another_models_folder_is_refused() {
        let ft2d = crate::radios::yaesu_ft2d::DRIVER.0;
        assert!(folder_mismatch(ft2d, "/Volumes/SD/FT2D/BACKUP/BACKUP.dat").is_none());
        assert!(folder_mismatch(ft2d, "/Volumes/SD/ft2d/BACKUP/BACKUP.dat").is_none());
        assert!(folder_mismatch(ft2d, "/Users/x/Desktop/BACKUP.dat").is_none());
        let e = folder_mismatch(ft2d, "/Volumes/SD/FT1D/BACKUP/BACKUP.dat").expect("refused");
        assert!(e.contains("FT1D"), "{e}");
        // Only the radio's own folder counts, not a volume or folder named
        // like a model further up the path.
        let ft1d = crate::radios::yaesu_ft1d::DRIVER.0;
        assert!(folder_mismatch(ft1d, "/Volumes/FT2D/FT1D/BACKUP/BACKUP.dat").is_none());
        assert!(folder_mismatch(ft1d, "/Users/x/FT2D/BACKUP.dat").is_none());
        assert!(folder_mismatch(ft1d, "/Volumes/FT1D/FT2D/BACKUP/BACKUP.dat").is_some());
    }
}
