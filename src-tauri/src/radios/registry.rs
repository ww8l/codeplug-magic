//! Static registry of live-USB radio drivers (Chunk 3.2).
//!
//! One list, `all_drivers()`, holds every compiled-in driver as a
//! `&'static dyn RadioDriver`. Lookups resolve a `radio_models.driver_key`
//! (see migration 0014) to its driver. The command layer (3.6) dispatches
//! through here instead of matching on model names, so adding a radio means
//! adding its folder under `radios/<key>/` and one line to `all_drivers()` —
//! never a new arm in `lib.rs`, `Codeplugs.tsx`, or `export.rs`.
//!
//! Registered: `baofeng_uv5r` (3.3), `tidradio_tdh3` (3.4), `anytone_atd890uv`
//! (3.5), and `yaesu_ft5d` (issue #32, scaffolding — identify only, no
//! capabilities yet). `driver_for_key` is live as of 3.6c —
//! `identify_radio` and `download_image` dispatch through it, joined by the
//! settings and call-sign DB commands in 3.6d — so a lookup returning `None`
//! now means a bad `driver_key`, not an unmigrated radio.
//!
//! File export (3.8) looks up by `export_format` instead — see
//! [`exporter_for_format`] for why that is not the same lookup.

use super::driver::{CodeplugExporter, RadioDriver};
use crate::models::RadioModel;

/// Every driver compiled into the app. Order is not significant — lookups are
/// by `key()`, which is unique. (A static array rather than a slice literal:
/// references to statics aren't const-promotable inside a returned temporary.)
static DRIVERS: [&dyn RadioDriver; 105] = [
    &super::baofeng_uv5r::DRIVER,
    &super::baofeng_uv82::DRIVER,
    &super::baofeng_uv82hp::DRIVER,
    &super::radioddity_uv82x3::DRIVER,
    &super::baofeng_bff8hp::DRIVER,
    &super::baofeng_uv6::DRIVER,
    &super::baofeng_gt5r::DRIVER,
    &super::radioddity_uv5g::DRIVER,
    &super::baofeng_bfa58::DRIVER,
    &super::baofeng_uv82wp::DRIVER,
    &super::baofeng_gt3wp::DRIVER,
    &super::retevis_rt6::DRIVER,
    &super::baofeng_bfa58s::DRIVER,
    &super::baofeng_uvs9x3::DRIVER,
    &super::baofeng_5rx::DRIVER,
    &super::baofeng_uv9r::DRIVER,
    &super::baofeng_uv9g::DRIVER,
    &super::baofeng_uv17pro::DRIVER,
    &super::baofeng_uv21prov2::DRIVER,
    &super::baofeng_uv25::DRIVER,
    &super::baofeng_uv17rplus::DRIVER,
    &super::baofeng_5rm::DRIVER,
    &super::maxtalker_p15::DRIVER,
    &super::maxtalker_mt5rm::DRIVER,
    &super::baofeng_k5plus::DRIVER,
    &super::baofeng_uv5rh::DRIVER,
    &super::baofeng_uv5rmplus::DRIVER,
    &super::baofeng_uv17progps::DRIVER,
    &super::baofeng_uv21progps::DRIVER,
    &super::baofeng_uv28plus::DRIVER,
    &super::baofeng_uv32::DRIVER,
    &super::binteradio_bt9000::DRIVER,
    &super::tidradio_tdh3::DRIVER,
    &super::tidradio_tdh3plus::DRIVER,
    &super::tidradio_tdh8::DRIVER,
    &super::tidradio_tdh8ham::DRIVER,
    &super::tidradio_tdh8g3::DRIVER,
    &super::tidradio_tdh8g3ham::DRIVER,
    &super::radtel_rt730::DRIVER,
    &super::radtel_rt900::DRIVER,
    &super::radtel_rt900bt::DRIVER,
    &super::radtel_rt910::DRIVER,
    &super::radtel_rt910bt::DRIVER,
    &super::radtel_rt920::DRIVER,
    &super::radioddity_gs10b::DRIVER,
    &super::bajeton_bj7800::DRIVER,
    &super::btech_uv5x3::DRIVER,
    &super::mtc_uv5r3::DRIVER,
    &super::baofeng_uv6r::DRIVER,
    &super::btech_uv25x2::DRIVER,
    &super::btech_uv25x2g2::DRIVER,
    &super::btech_uv25x4::DRIVER,
    &super::btech_uv25x4g2::DRIVER,
    &super::btech_uv50x2::DRIVER,
    &super::btech_uv50x2g2::DRIVER,
    &super::qyt_kt7900d::DRIVER,
    &super::qyt_kt8900d::DRIVER,
    &super::qyt_kt8900::DRIVER,
    &super::waccom_mini8900::DRIVER,
    &super::radtel_rt470::DRIVER,
    &super::radtel_rt470l::DRIVER,
    &super::radtel_rt470x::DRIVER,
    &super::radtel_rt470xbt::DRIVER,
    &super::hiroyasu_hi8811::DRIVER,
    &super::radtel_rt630::DRIVER,
    &super::radtel_rt495::DRIVER,
    &super::anysecu_uva37::DRIVER,
    &super::abbree_ar730::DRIVER,
    &super::talkpod_a36plus::DRIVER,
    &super::talkpod_a36plus8w::DRIVER,
    &super::yaesu_ft817::DRIVER_FT817,
    &super::yaesu_ft817::DRIVER_FT817ND,
    &super::yaesu_ft817::DRIVER_FT818ND,
    &super::yaesu_ft60::DRIVER,
    &super::yaesu_ft70d::DRIVER,
    &super::yaesu_ft7800::DRIVER_FT7800,
    &super::yaesu_ft7800::DRIVER_FT7900,
    &super::yaesu_ft7800::DRIVER_FT8800,
    &super::yaesu_ft7800::DRIVER_FT8900,
    &super::icom_ic2730::DRIVER_A,
    &super::icom_ic2730::DRIVER_E,
    &super::anytone_atd890uv::DRIVER,
    &super::anytone_atd578uv::DRIVER,
    &super::anytone_atd868uv::DRIVER,
    &super::yaesu_ft5d::DRIVER,
    &super::yaesu_ft1d::DRIVER,
    &super::yaesu_ft2d::DRIVER,
    &super::yaesu_ft3d::DRIVER,
    &super::icom_id51::DRIVER,
    &super::icom_id52::DRIVER,
    &super::kenwood_thd75::DRIVER,
    &super::kenwood_thd75_opend74::DRIVER,
    &super::kenwood_thd72::DRIVER,
    &super::kenwood_tmd710::DRIVER,
    &super::kenwood_tmd710g::DRIVER,
    &super::kenwood_tmv71::DRIVER,
    &super::icom_id5100::DRIVER,
    &super::tyt_md380::DRIVER,
    &super::yaesu_ftm300::DRIVER,
    &super::yaesu_ftm400::DRIVER,
    &super::yaesu_ftm510::DRIVER,
    &super::yaesu_ft857d::DRIVER,
    &super::yaesu_ft891::DRIVER,
    &super::quansheng_uvk5::DRIVER,
    &super::quansheng_uvk5_egzumer::DRIVER,
];

pub(crate) fn all_drivers() -> &'static [&'static dyn RadioDriver] {
    &DRIVERS
}

/// Resolve a `driver_key` to its driver, or `None` if the key is unknown or no
/// driver has been compiled in for it yet.
pub(crate) fn driver_for_key(key: &str) -> Option<&'static dyn RadioDriver> {
    all_drivers().iter().copied().find(|d| d.key() == key)
}

/// Resolve a radio model to its live-USB driver. `None` for export-only models
/// (NULL `driver_key`) or any key without a compiled-in driver.
pub(crate) fn driver_for_model(model: &RadioModel) -> Option<&'static dyn RadioDriver> {
    driver_for_key(model.driver_key.as_deref()?)
}

/// Resolve a `radio_models.export_format` key to the exporter that handles it.
///
/// Deliberately keyed on the FORMAT, not on the model's driver: an export-only
/// model (NULL `driver_key`) has no driver to route through, but it still names
/// a format, and any driver's exporter that claims that format can write it.
/// `None` means no exporter claims the key — the caller falls back to the
/// shared CHIRP-style CSV.
pub(crate) fn exporter_for_format(format: &str) -> Option<&'static dyn CodeplugExporter> {
    all_drivers()
        .iter()
        .copied()
        .filter_map(|d| d.as_codeplug_exporter())
        .find(|e| e.export_format() == format)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The generic `identify_radio` / `download_image` commands (3.6c) resolve a
    /// `driver_key` string straight from the DB, so an unknown or renamed key is
    /// a user-visible failure rather than a compile error. Lock the keys.
    #[test]
    fn every_driver_key_resolves_and_is_unique() {
        for key in [
            "baofeng_uv5r",
            "binteradio_bt9000",
            "tidradio_tdh3",
            "tidradio_tdh3plus",
            "tidradio_tdh8",
            "tidradio_tdh8ham",
            "tidradio_tdh8g3",
            "tidradio_tdh8g3ham",
            "radtel_rt730",
            "btech_uv5x3",
            "mtc_uv5r3",
            "baofeng_uv6r",
            "btech_uv25x2",
            "btech_uv25x2g2",
            "btech_uv25x4",
            "btech_uv25x4g2",
            "btech_uv50x2",
            "btech_uv50x2g2",
            "qyt_kt7900d",
            "qyt_kt8900d",
            "qyt_kt8900",
            "waccom_mini8900",
            "radtel_rt470",
            "radtel_rt470l",
            "radtel_rt470x",
            "radtel_rt470xbt",
            "hiroyasu_hi8811",
            "radtel_rt630",
            "radtel_rt495",
            "anysecu_uva37",
            "abbree_ar730",
            "talkpod_a36plus",
            "talkpod_a36plus8w",
            "yaesu_ft817",
            "yaesu_ft817nd",
            "yaesu_ft818nd",
            "yaesu_ft60",
            "yaesu_ft70d",
            "yaesu_ft7800",
            "yaesu_ft7900",
            "yaesu_ft8800",
            "yaesu_ft8900",
            "icom_ic2730a",
            "icom_ic2730e",
            "anytone_atd890uv",
            "anytone_atd578uv",
            "anytone_atd868uv",
            "yaesu_ft5d",
            "yaesu_ft1d",
            "yaesu_ft2d",
            "yaesu_ft3d",
            "icom_id51",
            "icom_id52",
            "kenwood_thd75",
            "kenwood_thd75_opend74",
            "kenwood_thd72",
            "kenwood_tmd710",
            "kenwood_tmd710g",
            "kenwood_tmv71",
            "yaesu_ftm300",
            "yaesu_ftm400",
            "yaesu_ftm510",
            "yaesu_ft857d",
            "yaesu_ft891",
        ] {
            let d = driver_for_key(key).unwrap_or_else(|| panic!("no driver for '{key}'"));
            assert_eq!(d.key(), key);
        }
        assert!(driver_for_key("nonesuch").is_none());

        let mut keys: Vec<&str> = all_drivers().iter().map(|d| d.key()).collect();
        let before = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), before, "duplicate driver_key in the registry");
    }

    /// The generic settings commands (3.6d) dispatch on these two accessors, so
    /// the read/write split is what decides which radios each command accepts.
    /// The two traits stay separate because a radio can read settings without a
    /// standalone write (the card radios read theirs off a file). Every cable
    /// radio that can write settings now does so on its own as well — the
    /// UV-5R and ID-5100 gained it (s136) so the Program dialog's Profile
    /// option exists on all of them. The FT5D does
    /// neither: it is scaffolding until a modality is proven on the radio
    /// (issue #32), so it must not be offered a settings action at all.
    #[test]
    fn settings_capabilities_match_each_radios_reality() {
        for d in all_drivers() {
            let (expect_read, expect_write) = match d.key() {
                "baofeng_uv5r" => (true, true),
                // All three card radios: no cable, so no cable settings session.
                // The FT5D's settings ride in its microSD backup, the ID-52's in
                // its `.icf` and the TH-D75's in its `.d75`, none of which goes
                // through these traits.
                "yaesu_ft5d" | "icom_id52" | "kenwood_thd75" => (false, false),
                // The TH-D75 on OpenD74: out of and into the clone image, and only the
                // changed blocks in front of the memories are written.
                "kenwood_thd75_opend74" => (true, true),
                // FTM-300 (#48): the fourth card radio, same reason.
                "yaesu_ftm300" => (false, false),
                // FT-1D / FT2D / FT3D (#168): the FT5D's siblings, same card path.
                "yaesu_ft1d" | "yaesu_ft2d" | "yaesu_ft3d" => (false, false),
                // FTM-510 (#151): the FTM-300's sibling, programmed the same way.
                "yaesu_ftm510" => (false, false),
                // FTM-400 (#52): card radio, settings ride in its CLNFTM400D.dat.
                "yaesu_ftm400" => (false, false),
                // ID-51 Plus (#50): the ID-52's arrangement, settings in its `.icf`.
                "icom_id51" => (false, false),
                // TH-D72: reads and writes its 19 menu parameters over the
                // `MU` ASCII command — no clone session involved, which is why
                // it claims both halves where the card radios claim neither.
                "kenwood_thd72" => (true, true),
                // BT-9000: both. Like the TH-D72 it reads and writes its own
                // settings, but through a clone session rather than an ASCII
                // command — and the WRITE is narrowed to the one 256-byte
                // function segment, because the same transport could rewrite
                // all 960 channel records to change a squelch level.
                //
                // ⚠ The schema behind this is deliberately SHORT. It carries
                // only the fields whose encoding was settled on the radio's own
                // screen; the measurement sheet grades ~43 candidates and the
                // generator withholds the rest. A wrong encoding here is not
                // caught anywhere downstream — this radio stored 127 in fields
                // whose maxima are 9, 2, 3 and 1 (issue #43).
                "binteradio_bt9000" => (true, true),
                // TM-D710: reads and writes its 42 menu parameters over the
                // same `MU` ASCII command as the TH-D72 above, and for the same
                // reason — a live-mode radio has no image for settings to live
                // in. It claimed NEITHER half until Phase 4 (#113), because
                // "nothing has ever been written to this radio" was true and a
                // capability flag would have put a settings write in front of an
                // operator. Writing is now proven: `d710_menu_bounds` wrote and
                // restored every one of the 42 parameters on Tim's radio, and
                // every exposed range was measured there rather than read off
                // the published sheet that was wrong about five of them.
                "kenwood_tmd710" => (true, true),
                // TM-D710G / TM-V71 (#168): the same code, Experimental.
                "kenwood_tmd710g" | "kenwood_tmv71" => (true, true),
                // ID-5100 (#49): both. Settings live in the clone image and ride
                // out inside the codeplug program, AND write on their own (the
                // same clone and press-POWER restart) for the Profile option.
                "icom_id5100" => (true, true),
                // MD-380 (#42): both. Settings live in the codeplug image, and
                // a codeplug program carries the radio's own through untouched,
                // so the profile's are a separate write — the AnyTone's shape.
                "tyt_md380" => (true, true),
                // FT-857D/897 (#145): both, out of and into the clone image — a
                // read-patch-write-read-back of its own, like the BT-9000's.
                "yaesu_ft857d" => (true, true),
                // FT-891 (#53): both, over CAT `EX` — a read-back-verified write
                // of the menus that differ, separate from a codeplug program.
                "yaesu_ft891" => (true, true),
                // UV-K5 (#44): both, out of and into the EEPROM image; only the
                // changed block(s) of the settings page are written.
                "quansheng_uvk5" => (true, true),
                // UV-K5 egzumer: the same, through the egzumer settings table.
                "quansheng_uvk5_egzumer" => (true, true),
                _ => (true, true),
            };
            assert_eq!(
                d.as_settings_reader().is_some(),
                expect_read,
                "{} settings-read capability",
                d.key()
            );
            assert_eq!(
                d.as_settings_writer().is_some(),
                expect_write,
                "{} settings-write capability",
                d.key()
            );
        }
    }

    /// Only the AnyTone and the MD-380 (md380tools' user DB) carry an on-board
    /// call-sign DB, so `write_callsign_db` must reject the others by name
    /// rather than opening their port.
    #[test]
    fn only_the_anytones_and_md380_write_a_callsign_db() {
        for d in all_drivers() {
            assert_eq!(
                d.as_callsign_db_writer().is_some(),
                matches!(d.key(), "anytone_atd890uv" | "anytone_atd578uv" | "anytone_atd868uv" | "tyt_md380"),
                "{} call-sign DB capability",
                d.key()
            );
        }
    }

    /// Only the MD-380's codeplug contacts double as its caller-ID list, so
    /// only its program takes a fill of DMR users.
    #[test]
    fn only_the_md380_fills_codeplug_contacts_with_users() {
        for d in all_drivers() {
            assert_eq!(
                d.as_codeplug_programmer().and_then(|p| p.user_contact_capacity()),
                (d.key() == "tyt_md380").then_some(1000),
                "{} codeplug user contacts",
                d.key()
            );
        }
    }

    /// `generate_codeplug` (3.8) resolves an exporter from the model's
    /// `export_format` string, so a renamed key silently downgrades a DMR export
    /// to the CHIRP analog CSV instead of failing. Lock the key, and lock the
    /// fact that no exporter claims `chirp_csv` — that path is the fallback, not
    /// a driver's.
    #[test]
    fn export_formats_are_unique_and_chirp_stays_the_fallback() {
        let anytone = exporter_for_format("anytone_csv").expect("no exporter for 'anytone_csv'");
        assert_eq!(anytone.export_format(), "anytone_csv");
        assert!(exporter_for_format("chirp_csv").is_none());
        assert!(exporter_for_format("nonesuch").is_none());

        let mut formats: Vec<&str> = all_drivers()
            .iter()
            .copied()
            .filter_map(|d| d.as_codeplug_exporter())
            .map(|e| e.export_format())
            .collect();
        let before = formats.len();
        formats.sort_unstable();
        formats.dedup();
        assert_eq!(formats.len(), before, "two exporters claim one export_format");
    }

    /// `identify` lives on the base trait precisely so the AnyTone — which has no
    /// `ImageProgrammer` — is still reachable from the generic identify command.
    #[test]
    fn all_drivers_identify_but_only_clone_radios_download_images() {
        for d in all_drivers() {
            let expect_image = matches!(
                d.key(),
                "baofeng_uv5r"
                    | "baofeng_uv82"
                    | "baofeng_uv82hp"
                    | "radioddity_uv82x3"
                    | "baofeng_bff8hp"
                    | "baofeng_uv6"
                    | "baofeng_gt5r"
                    | "radioddity_uv5g"
                    | "baofeng_bfa58"
                    | "baofeng_uv82wp"
                    | "baofeng_gt3wp"
                    | "retevis_rt6"
                    | "baofeng_bfa58s"
                    | "baofeng_uvs9x3"
                    | "baofeng_5rx"
                    | "baofeng_uv9r"
                    | "baofeng_uv9g"
                    | "baofeng_uv17pro"
                    | "baofeng_uv21prov2"
                    | "baofeng_uv25"
                    | "baofeng_uv17rplus"
                    | "baofeng_5rm"
                    | "maxtalker_p15"
                    | "maxtalker_mt5rm"
                    | "baofeng_k5plus"
                    | "baofeng_uv5rh"
                    | "baofeng_uv5rmplus"
                    | "baofeng_uv17progps"
                    | "baofeng_uv21progps"
                    | "baofeng_uv28plus"
                    | "baofeng_uv32"
                    | "tidradio_tdh3"
                    | "tidradio_tdh3plus"
                    | "tidradio_tdh8"
                    | "tidradio_tdh8ham"
                    | "tidradio_tdh8g3"
                    | "tidradio_tdh8g3ham"
                    | "radtel_rt730"
                    | "radtel_rt900"
                    | "radtel_rt900bt"
                    | "radtel_rt910"
                    | "radtel_rt910bt"
                    | "radtel_rt920"
                    | "radioddity_gs10b"
                    | "bajeton_bj7800"
                    | "btech_uv5x3"
                    | "mtc_uv5r3"
                    | "baofeng_uv6r"
                    | "btech_uv25x2"
                    | "btech_uv25x2g2"
                    | "btech_uv25x4"
                    | "btech_uv25x4g2"
                    | "btech_uv50x2"
                    | "btech_uv50x2g2"
                    | "qyt_kt7900d"
                    | "qyt_kt8900d"
                    | "qyt_kt8900"
                    | "waccom_mini8900"
                    | "radtel_rt470"
                    | "radtel_rt470l"
                    | "radtel_rt470x"
                    | "radtel_rt470xbt"
                    | "hiroyasu_hi8811"
                    | "radtel_rt630"
                    | "radtel_rt495"
                    | "anysecu_uva37"
                    | "abbree_ar730"
                    | "talkpod_a36plus"
                    | "talkpod_a36plus8w"
                    | "yaesu_ft817"
                    | "yaesu_ft817nd"
                    | "yaesu_ft818nd"
                    | "yaesu_ft60"
                    | "yaesu_ft70d"
                    | "yaesu_ft7800"
                    | "yaesu_ft7900"
                    | "yaesu_ft8800"
                    | "yaesu_ft8900"
                    | "icom_ic2730a"
                    | "icom_ic2730e"
                    | "kenwood_thd72"
                    | "binteradio_bt9000"
                    | "icom_id5100"
                    | "yaesu_ft857d"
                    | "yaesu_ft891"
                    | "quansheng_uvk5"
                    | "quansheng_uvk5_egzumer"
            );
            assert_eq!(
                d.as_image_programmer().is_some(),
                expect_image,
                "{} image-programmer capability",
                d.key()
            );
            // Every image programmer downloads; the MD-380 downloads its image
            // for a backup but is programmed from the codeplug, not as one, and
            // so does the OpenD74 TH-D75.
            assert_eq!(
                d.as_image_reader().is_some(),
                expect_image || matches!(d.key(), "tyt_md380" | "kenwood_thd75_opend74"),
                "{} image-download capability",
                d.key()
            );
        }
    }
}
