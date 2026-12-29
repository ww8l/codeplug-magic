use sqlx::SqlitePool;

/// One row in the built-in radio model library.
struct ModelSeed {
    manufacturer: &'static str,
    model: &'static str,
    display_name: &'static str,
    analog_capable: bool,
    dmr_capable: bool,
    dstar_capable: bool,
    ysf_capable: bool,
    nxdn_capable: bool,
    p25_capable: bool,
    m17_capable: bool,
    aprs_capable: bool,
    covers_hf: bool,
    covers_vhf: bool,
    covers_uhf: bool,
    covers_220: bool,
    covers_900: bool,
    freq_min: f64,
    freq_max: f64,
    /// JSON `[[min_mhz, max_mhz], …]` — the bands the radio transmits on, for
    /// radios whose TX coverage is not one contiguous span (migration 0016).
    /// None leaves freq_min/freq_max + the covers_* flags in charge.
    tx_bands: Option<&'static str>,
    /// JSON `[[min_mhz, max_mhz], …]` — the bands the radio *receives* on.
    /// None means "same as transmit". Channels inside this but outside the TX
    /// bands are programmed receive-only rather than dropped.
    rx_bands: Option<&'static str>,
    memory_channels: i64,
    zones_supported: bool,
    max_zones: Option<i64>,
    channels_per_zone: Option<i64>,
    scan_lists_supported: bool,
    max_scan_lists: Option<i64>,
    banks_supported: bool,
    max_name_length: i64,
    export_format: &'static str,
    connection_type: &'static str,
    non_channel_settings_schema: &'static str,
    /// Live-USB driver key (`radios/<driver_key>/`); None for export-only models.
    driver_key: Option<&'static str>,
    /// Frontend "Program radio" dialog key; None for no live-programming UI.
    programming_ui: Option<&'static str>,
}

/// Seed (and refresh) the built-in radio model library. Keyed on
/// (manufacturer, model): on conflict it UPDATES the spec/capabilities/schema
/// from the bundled definitions, so changes here (e.g. a new settings schema)
/// propagate to existing databases on the next startup. The row id is preserved,
/// so user-created profiles keep their references intact. Built-in models are
/// reference data; users edit profiles, not models.
pub async fn seed_radio_models(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    for m in models() {
        sqlx::query(
            r#"
            INSERT INTO radio_models (
                manufacturer, model, display_name,
                analog_capable, dmr_capable, dstar_capable, ysf_capable,
                nxdn_capable, p25_capable, m17_capable, aprs_capable,
                covers_hf, covers_vhf, covers_uhf, covers_220, covers_900,
                freq_min, freq_max, tx_bands, rx_bands, memory_channels,
                zones_supported, max_zones, channels_per_zone,
                scan_lists_supported, max_scan_lists, banks_supported,
                max_name_length, export_format, connection_type,
                non_channel_settings_schema, driver_key, programming_ui
            ) VALUES (
                ?1, ?2, ?3,
                ?4, ?5, ?6, ?7,
                ?8, ?9, ?10, ?11,
                ?12, ?13, ?14, ?15, ?16,
                ?17, ?18, ?19, ?20, ?21,
                ?22, ?23, ?24,
                ?25, ?26, ?27,
                ?28, ?29, ?30,
                ?31, ?32, ?33
            )
            ON CONFLICT(manufacturer, model) DO UPDATE SET
                display_name = excluded.display_name,
                analog_capable = excluded.analog_capable,
                dmr_capable = excluded.dmr_capable,
                dstar_capable = excluded.dstar_capable,
                ysf_capable = excluded.ysf_capable,
                nxdn_capable = excluded.nxdn_capable,
                p25_capable = excluded.p25_capable,
                m17_capable = excluded.m17_capable,
                aprs_capable = excluded.aprs_capable,
                covers_hf = excluded.covers_hf,
                covers_vhf = excluded.covers_vhf,
                covers_uhf = excluded.covers_uhf,
                covers_220 = excluded.covers_220,
                covers_900 = excluded.covers_900,
                freq_min = excluded.freq_min,
                freq_max = excluded.freq_max,
                tx_bands = excluded.tx_bands,
                rx_bands = excluded.rx_bands,
                memory_channels = excluded.memory_channels,
                zones_supported = excluded.zones_supported,
                max_zones = excluded.max_zones,
                channels_per_zone = excluded.channels_per_zone,
                scan_lists_supported = excluded.scan_lists_supported,
                max_scan_lists = excluded.max_scan_lists,
                banks_supported = excluded.banks_supported,
                max_name_length = excluded.max_name_length,
                export_format = excluded.export_format,
                connection_type = excluded.connection_type,
                non_channel_settings_schema = excluded.non_channel_settings_schema,
                driver_key = excluded.driver_key,
                programming_ui = excluded.programming_ui
            "#,
        )
        .bind(m.manufacturer)
        .bind(m.model)
        .bind(m.display_name)
        .bind(m.analog_capable)
        .bind(m.dmr_capable)
        .bind(m.dstar_capable)
        .bind(m.ysf_capable)
        .bind(m.nxdn_capable)
        .bind(m.p25_capable)
        .bind(m.m17_capable)
        .bind(m.aprs_capable)
        .bind(m.covers_hf)
        .bind(m.covers_vhf)
        .bind(m.covers_uhf)
        .bind(m.covers_220)
        .bind(m.covers_900)
        .bind(m.freq_min)
        .bind(m.freq_max)
        .bind(m.tx_bands)
        .bind(m.rx_bands)
        .bind(m.memory_channels)
        .bind(m.zones_supported)
        .bind(m.max_zones)
        .bind(m.channels_per_zone)
        .bind(m.scan_lists_supported)
        .bind(m.max_scan_lists)
        .bind(m.banks_supported)
        .bind(m.max_name_length)
        .bind(m.export_format)
        .bind(m.connection_type)
        .bind(m.non_channel_settings_schema)
        .bind(m.driver_key)
        .bind(m.programming_ui)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// The FT5D profile-settings schema, GENERATED alongside the Rust decode table
/// by `scratchpad/ft5d/gen_ft5d_settings.py` from CHIRP's `ft1d.py`. Exposed so
/// the settings module can assert the two halves still describe the same fields.
pub const FT5D_SETTINGS_SCHEMA: &str = include_str!("ft5d_settings_schema.json");

/// The FT-1D's: the FT5D schema less the three APRS vibrate fields, which CHIRP
/// (`_has_vibrate = False`) and Yaesu's ADMS-6 both say the FT-1D does not have.
/// The decode table is shared by the family, filtered per model by
/// `Variant::settings_skip` and re-encoded by `Variant::settings_override`.
pub const FT1D_SETTINGS_SCHEMA: &str = include_str!("ft1d_settings_schema.json");

/// The FT2D's: the FT5D schema less DIG VW, which neither the FT2D's manual nor
/// ADMS-8 has (ADMS-8 keeps DG-ID RX on the byte CHIRP calls VW).
pub const FT2D_SETTINGS_SCHEMA: &str = include_str!("ft2d_settings_schema.json");

/// The FT3D's: the FT5D schema less LCD contrast, which ADMS-11 has no setting
/// for on the FT3D's colour screen, and less the global RX/TX DG-ID pair — on the
/// FT3D DG-ID is per memory and per band (ADMS-11).
pub const FT3D_SETTINGS_SCHEMA: &str = include_str!("ft3d_settings_schema.json");

/// The ID-52 profile-settings schema, GENERATED alongside the Rust decode table
/// by `scratchpad/id52/gen_id52_table.py` from the measurement sheet. Exposed
/// for the same reason as the FT5D's: the settings module asserts the two halves
/// still describe the same fields.
pub const ID52_SETTINGS_SCHEMA: &str = include_str!("id52_settings_schema.json");

/// The TH-D75 profile-settings schema, GENERATED alongside the Rust decode
/// table by `scratchpad/thd75/gen_thd75_table.py` from `rts/MEASURED.md`.
/// Exposed for the same reason as the other two: the settings module asserts
/// the two halves still describe the same fields.
pub const THD75_SETTINGS_SCHEMA: &str = include_str!("thd75_settings_schema.json");

/// The TH-D72 profile-settings schema, GENERATED alongside the Rust field table
/// by `scratchpad/kenwood_thd72/gen_thd72_settings.py` from
/// `scratchpad/kenwood_thd72/MEASURED.md`. One parse emits both, so a field
/// cannot exist in the form and not in the encoder.
///
/// These are the 19 parameters of the radio's own `MU` menu command, not offsets
/// into the clone image — see `radios/kenwood_thd72/settings.rs` for why, and
/// for the six-of-six cross-check that showed the two carry the same values.
pub const THD72_SETTINGS_SCHEMA: &str = include_str!("thd72_settings_schema.json");

/// The BT-9000 profile-settings schema, GENERATED alongside the Rust field
/// table by `scratchpad/binteradio_bt9000/gen_bt9000_settings.py` from that
/// folder's `MEASURED.md`. `radios/binteradio_bt9000/settings.rs` asserts the
/// two halves still describe the same fields.
///
/// ⚠ It is SHORT on purpose. The sheet grades ~43 candidate fields and this
/// carries only the ones whose encoding was settled on the radio's own screen.
/// This radio validates nothing — it stored 127 in fields whose maxima are 9,
/// 2, 3 and 1 — so an unsettled encoding would be stored rather than refused,
/// and the schema is where that decision is enforced.
pub const BT9000_SETTINGS_SCHEMA: &str =
    include_str!("bt9000_settings_schema.json");

/// The TM-D710 profile-settings schema, GENERATED alongside the Rust field
/// table by `scratchpad/kenwood_tmd710/gen_tmd710_settings.py` from
/// `scratchpad/kenwood_tmd710/MEASURED.md`. One parse emits both, and a test in
/// `radios/kenwood_tmd710/settings.rs` asserts they still agree.
///
/// 35 of the radio's 42 `MU` menu parameters. The other seven — the six PF-key
/// assignments and p25, which no source names — have MEASURED ranges and
/// undetermined meanings, so they are deliberately absent rather than guessed.
pub const TMD710_SETTINGS_SCHEMA: &str = include_str!("tmd710_settings_schema.json");

/// The TM-D710G's and TM-V71's profile settings (#168, Experimental), GENERATED
/// with their Rust tables by `scripts/kenwood_tmd710_family/gen_settings.py`.
pub const TMD710G_SETTINGS_SCHEMA: &str = include_str!("tmd710g_settings_schema.json");
pub const TMV71_SETTINGS_SCHEMA: &str = include_str!("tmv71_settings_schema.json");

/// GENERATED with the Rust field table (`radios/icom_id5100/id5100_settings_table.rs`)
/// by `scratchpad/id5100/vm/gen_table.py`, from CS-5100 measurements: every
/// address moved by one control at a time, every option cycled and its label
/// read off the grid. `radios/icom_id5100/settings.rs` asserts the two agree.
pub const ID5100_SETTINGS_SCHEMA: &str = include_str!("id5100_settings_schema.json");

/// GENERATED with the Rust field table (`radios/icom_id51/id51_settings_table.rs`)
/// by `scratchpad/icom_id51/gen_table.py`, from CS-51PLUS measurements: every
/// address moved by one control in CS-51PLUS and diffed, every label read off
/// its dropdown. `radios/icom_id51/settings.rs` asserts the two agree.
pub const ID51_SETTINGS_SCHEMA: &str = include_str!("id51_settings_schema.json");

/// GENERATED with the Rust field table (`radios/tyt_md380/md380_settings_table.rs`)
/// by `scratchpad/tyt_md380/gen_md380_settings.py` from that folder's
/// `MEASURED.md`. `radios/tyt_md380/settings.rs` asserts the two agree.
pub const MD380_SETTINGS_SCHEMA: &str = include_str!("md380_settings_schema.json");

/// Settings schemas for the UV-5R family's Experimental models (#168),
/// GENERATED by `scripts/baofeng_uv5r_family/gen_schemas.py` from the UV-5R's
/// own schema below and the differences CHIRP's `uv5r.py` makes per model.
/// Every key is one `radios/baofeng_uv5r/settings.rs` can locate (a test holds
/// that).
pub const UV82_SETTINGS_SCHEMA: &str = include_str!("uv82_settings_schema.json");
pub const UV82HP_SETTINGS_SCHEMA: &str = include_str!("uv82hp_settings_schema.json");
pub const UV82X3_SETTINGS_SCHEMA: &str = include_str!("uv82x3_settings_schema.json");
pub const BFF8HP_SETTINGS_SCHEMA: &str = include_str!("bff8hp_settings_schema.json");
pub const UV6_SETTINGS_SCHEMA: &str = include_str!("uv6_settings_schema.json");
pub const GT5R_SETTINGS_SCHEMA: &str = include_str!("gt5r_settings_schema.json");
pub const UV5G_SETTINGS_SCHEMA: &str = include_str!("uv5g_settings_schema.json");
/// The WP970I class (#168): the same generator, `baofeng_wp970i.py`'s differences.
pub const BFA58_SETTINGS_SCHEMA: &str = include_str!("bfa58_settings_schema.json");
pub const UV82WP_SETTINGS_SCHEMA: &str = include_str!("uv82wp_settings_schema.json");
pub const GT3WP_SETTINGS_SCHEMA: &str = include_str!("gt3wp_settings_schema.json");
pub const RT6_SETTINGS_SCHEMA: &str = include_str!("rt6_settings_schema.json");
pub const BFA58S_SETTINGS_SCHEMA: &str = include_str!("bfa58s_settings_schema.json");
pub const UVS9X3_SETTINGS_SCHEMA: &str = include_str!("uvs9x3_settings_schema.json");
pub const BF5RX_SETTINGS_SCHEMA: &str = include_str!("5rx_settings_schema.json");
pub const UV9R_SETTINGS_SCHEMA: &str = include_str!("uv9r_settings_schema.json");
pub const UV9G_SETTINGS_SCHEMA: &str = include_str!("uv9g_settings_schema.json");

// UV-17Pro family (#168): one schema per distinct settings set, generated by
// scripts/baofeng_uv17pro_family/gen_settings.py from CHIRP's own get_settings().
pub const UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA: &str = include_str!("uv17pro_family/baofeng_5rm.json");
pub const UV17PRO_FAMILY_BAOFENG_UV17PRO_SCHEMA: &str = include_str!("uv17pro_family/baofeng_uv17pro.json");
pub const UV17PRO_FAMILY_BAOFENG_UV25_SCHEMA: &str = include_str!("uv17pro_family/baofeng_uv25.json");
pub const UV17PRO_FAMILY_BAOFENG_UV17PROGPS_SCHEMA: &str = include_str!("uv17pro_family/baofeng_uv17progps.json");
pub const UV17PRO_FAMILY_BAOFENG_UV28PLUS_SCHEMA: &str = include_str!("uv17pro_family/baofeng_uv28plus.json");
pub const UV17PRO_FAMILY_BAOFENG_UV32_SCHEMA: &str = include_str!("uv17pro_family/baofeng_uv32.json");
pub const UV17PRO_FAMILY_BAOFENG_UV5RMPLUS_SCHEMA: &str = include_str!("uv17pro_family/baofeng_uv5rmplus.json");

/// A UV-17Pro family model's settings schema, by driver key.
#[cfg(test)]
pub(crate) fn uv17pro_family_schema(key: &str) -> &'static str {
    match key {
        "baofeng_uv17pro" => UV17PRO_FAMILY_BAOFENG_UV17PRO_SCHEMA,
        "baofeng_uv21prov2" => UV17PRO_FAMILY_BAOFENG_UV17PRO_SCHEMA,
        "baofeng_uv25" => UV17PRO_FAMILY_BAOFENG_UV25_SCHEMA,
        "baofeng_uv17rplus" => UV17PRO_FAMILY_BAOFENG_UV17PRO_SCHEMA,
        "baofeng_5rm" => UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        "maxtalker_p15" => UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        "maxtalker_mt5rm" => UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        "baofeng_k5plus" => UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        "baofeng_uv5rh" => UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        "baofeng_uv5rmplus" => UV17PRO_FAMILY_BAOFENG_UV5RMPLUS_SCHEMA,
        "baofeng_uv17progps" => UV17PRO_FAMILY_BAOFENG_UV17PROGPS_SCHEMA,
        "baofeng_uv21progps" => UV17PRO_FAMILY_BAOFENG_UV17PROGPS_SCHEMA,
        "baofeng_uv28plus" => UV17PRO_FAMILY_BAOFENG_UV28PLUS_SCHEMA,
        "baofeng_uv32" => UV17PRO_FAMILY_BAOFENG_UV32_SCHEMA,
        other => panic!("{other} is not a UV-17Pro family model"),
    }
}

// RT-900 family (#168): one schema per model, generated by
// scripts/radtel_rt900_family/gen_settings.py from what CHIRP's radtel_rt900.py
// writes, corrected from Radtel's own programmers.
pub const RADTEL_RT900_SCHEMA: &str = include_str!("rt900_family/radtel_rt900.json");
pub const RADTEL_RT900BT_SCHEMA: &str = include_str!("rt900_family/radtel_rt900bt.json");
pub const RADTEL_RT910_SCHEMA: &str = include_str!("rt900_family/radtel_rt910.json");
pub const RADTEL_RT910BT_SCHEMA: &str = include_str!("rt900_family/radtel_rt910bt.json");
pub const RADTEL_RT920_SCHEMA: &str = include_str!("rt900_family/radtel_rt920.json");
pub const RADIODDITY_GS10B_SCHEMA: &str = include_str!("rt900_family/radioddity_gs10b.json");
pub const BAJETON_BJ7800_SCHEMA: &str = include_str!("rt900_family/bajeton_bj7800.json");

/// An RT-900 family model's settings schema, by driver key.
#[cfg(test)]
pub(crate) fn rt900_family_schema(key: &str) -> &'static str {
    match key {
        "radtel_rt900" => RADTEL_RT900_SCHEMA,
        "radtel_rt900bt" => RADTEL_RT900BT_SCHEMA,
        "radtel_rt910" => RADTEL_RT910_SCHEMA,
        "radtel_rt910bt" => RADTEL_RT910BT_SCHEMA,
        "radtel_rt920" => RADTEL_RT920_SCHEMA,
        "radioddity_gs10b" => RADIODDITY_GS10B_SCHEMA,
        "bajeton_bj7800" => BAJETON_BJ7800_SCHEMA,
        other => panic!("{other} is not an RT-900 family model"),
    }
}

// TD-H8 family (#168): one schema per distinct settings set, generated by
// scripts/tidradio_tdh8_family/gen_settings.py from what CHIRP's tdh8.py writes.
pub const TDH8_FAMILY_TIDRADIO_TDH8_SCHEMA: &str = include_str!("tdh8_family/tidradio_tdh8.json");
pub const TDH8_FAMILY_TIDRADIO_TDH8HAM_SCHEMA: &str = include_str!("tdh8_family/tidradio_tdh8ham.json");
pub const TDH8_FAMILY_RADTEL_RT730_SCHEMA: &str = include_str!("tdh8_family/radtel_rt730.json");

/// The TD-H3 Plus's settings form, generated by scripts/tidradio_tdh3_family/gen_settings.py.
pub const TIDRADIO_TDH3PLUS_SCHEMA: &str = include_str!("tdh3plus/tidradio_tdh3plus.json");

/// A TD-H8 family model's settings schema, by driver key.
#[cfg(test)]
pub(crate) fn tdh8_family_schema(key: &str) -> &'static str {
    match key {
        "tidradio_tdh8" | "tidradio_tdh8g3" | "tidradio_tdh8g3ham" => TDH8_FAMILY_TIDRADIO_TDH8_SCHEMA,
        "tidradio_tdh8ham" => TDH8_FAMILY_TIDRADIO_TDH8HAM_SCHEMA,
        "radtel_rt730" => TDH8_FAMILY_RADTEL_RT730_SCHEMA,
        "tidradio_tdh3plus" => TIDRADIO_TDH3PLUS_SCHEMA,
        other => panic!("{other} is not a TD-H8 family model"),
    }
}

// BTECH UV-5X3 family (#168): one schema per model, generated by
// scripts/btech_uv5x3/gen_settings.py from CHIRP's own get_settings().
pub const BTECH_UV5X3_SCHEMA: &str = include_str!("btech_uv5x3/btech_uv5x3.json");
pub const MTC_UV5R3_SCHEMA: &str = include_str!("btech_uv5x3/mtc_uv5r3.json");

/// A UV-5X3 family model's settings schema, by driver key.
#[cfg(test)]
pub(crate) fn btech_uv5x3_family_schema(key: &str) -> &'static str {
    match key {
        "btech_uv5x3" => BTECH_UV5X3_SCHEMA,
        "mtc_uv5r3" => MTC_UV5R3_SCHEMA,
        other => panic!("{other} is not a UV-5X3 family model"),
    }
}

// Baofeng UV-6R (#168), generated by scripts/baofeng_uv6r/gen_settings.py from
// CHIRP's own get_settings(), corrected by Baofeng's programmer.
pub const BAOFENG_UV6R_SCHEMA: &str = include_str!("baofeng_uv6r/baofeng_uv6r.json");

// UV-25X2 / KT8900 family (#168), generated by
// scripts/btech_uv25x2_family/gen_settings.py from what CHIRP's btech.py writes,
// corrected from the makers' own programmers.
pub const BTECH_GEN1_SCHEMA: &str = include_str!("btech_uv25x2/btech_uv25x2.json");
pub const BTECH_GEN2_SCHEMA: &str = include_str!("btech_uv25x2/btech_uv25x2g2.json");
pub const QYT_COLOR_SCHEMA: &str = include_str!("btech_uv25x2/qyt_kt7900d.json");
pub const QYT_KT8900_SCHEMA: &str = include_str!("btech_uv25x2/qyt_kt8900.json");
pub const WACCOM_MINI8900_SCHEMA: &str = include_str!("btech_uv25x2/waccom_mini8900.json");

/// A UV-25X2 / KT8900 family model's settings schema, by driver key.
#[cfg(test)]
pub(crate) fn btech_uv25x2_family_schema(key: &str) -> &'static str {
    match key {
        "btech_uv25x2" | "btech_uv25x4" | "btech_uv50x2" => BTECH_GEN1_SCHEMA,
        "btech_uv25x2g2" | "btech_uv25x4g2" | "btech_uv50x2g2" => BTECH_GEN2_SCHEMA,
        "qyt_kt7900d" | "qyt_kt8900d" => QYT_COLOR_SCHEMA,
        "qyt_kt8900" => QYT_KT8900_SCHEMA,
        "waccom_mini8900" => WACCOM_MINI8900_SCHEMA,
        other => panic!("{other} is not a UV-25X2 / KT8900 family model"),
    }
}

// RT-470 family (#168), generated by scripts/radtel_rt470_family/gen_settings.py
// from what CHIRP's mml_jc8810.py writes, corrected and completed from the
// makers' own programmers.
pub const RADTEL_RT470_SCHEMA: &str = include_str!("rt470_family/radtel_rt470.json");
pub const RADTEL_RT470XBT_SCHEMA: &str = include_str!("rt470_family/radtel_rt470xbt.json");
pub const RADTEL_RT630_SCHEMA: &str = include_str!("rt470_family/radtel_rt630.json");
pub const ANYSECU_UVA37_SCHEMA: &str = include_str!("rt470_family/anysecu_uva37.json");
pub const TALKPOD_A36PLUS_SCHEMA: &str = include_str!("rt470_family/talkpod_a36plus.json");
pub const TALKPOD_A36PLUS8W_SCHEMA: &str = include_str!("rt470_family/talkpod_a36plus8w.json");

/// An RT-470 family model's settings schema, by driver key.
#[cfg(test)]
pub(crate) fn rt470_family_schema(key: &str) -> &'static str {
    match key {
        "radtel_rt470" | "radtel_rt470l" | "radtel_rt470x" | "hiroyasu_hi8811" => RADTEL_RT470_SCHEMA,
        "radtel_rt470xbt" => RADTEL_RT470XBT_SCHEMA,
        "radtel_rt630" | "radtel_rt495" => RADTEL_RT630_SCHEMA,
        "anysecu_uva37" | "abbree_ar730" => ANYSECU_UVA37_SCHEMA,
        "talkpod_a36plus" => TALKPOD_A36PLUS_SCHEMA,
        "talkpod_a36plus8w" => TALKPOD_A36PLUS8W_SCHEMA,
        other => panic!("{other} is not an RT-470 family model"),
    }
}

// Yaesu FT-817 / FT-817ND / FT-818ND (#168), generated by
// scripts/yaesu_ft817_family/gen_settings.py from CHIRP's own get_settings(),
// corrected by KA7OEI's and FT817COMM's EEPROM maps and the manuals. The
// original FT-817 has two display colours and no EMERGENCY menu.
pub const YAESU_FT817_SCHEMA: &str = include_str!("yaesu_ft817/ft817.json");
pub const YAESU_FT817ND_SCHEMA: &str = include_str!("yaesu_ft817/ft817nd.json");
pub const YAESU_FT60_SCHEMA: &str = include_str!("yaesu_ft60/ft60.json");
pub const YAESU_FT70D_SCHEMA: &str = include_str!("yaesu_ft70d/ft70d.json");
pub const ICOM_IC2730_SCHEMA: &str = include_str!("icom_ic2730/ic2730.json");
// The FT-7800 family's forms, GENERATED by
// scripts/yaesu_ft7800_family/gen_settings.py; the FT-7900 uses the FT-7800's.
pub const YAESU_FT7800_SCHEMA: &str = include_str!("yaesu_ft7800/ft7800.json");
pub const YAESU_FT8800_SCHEMA: &str = include_str!("yaesu_ft7800/ft8800.json");
pub const YAESU_FT8900_SCHEMA: &str = include_str!("yaesu_ft7800/ft8900.json");


#[cfg(test)]
pub(crate) fn model_rx_bands(model: &str) -> Option<&'static str> {
    models().into_iter().find(|m| m.model == model)?.rx_bands
}

/// Every seeded model's short name ("FTM-400", "FT-891"), for the README gate.
#[cfg(test)]
pub(crate) fn model_names() -> Vec<&'static str> {
    models().into_iter().map(|m| m.model).collect()
}

#[cfg(test)]
pub(crate) fn model_capability_rows() -> Vec<(&'static str, bool, &'static str)> {
    models()
        .into_iter()
        .map(|m| (m.display_name, m.aprs_capable, m.non_channel_settings_schema))
        .collect()
}

/// What the RT-470 family's models differ in: 256 memories (512 on the A36plus),
/// analog, no zones, banks or named scan lists on any of them. The receive bands
/// are CHIRP's; the transmit bands are the same less FM broadcast (65-108 MHz) and
/// the air band (108-136 MHz), which the radios only receive. An edge at 999.9999
/// is there because 1000 MHz does not fit the record.
fn rt470_seed(
    manufacturer: &'static str,
    model: &'static str,
    display_name: &'static str,
    driver_key: &'static str,
    tx_bands: &'static str,
    rx_bands: &'static str,
    schema: &'static str,
) -> ModelSeed {
    let wide = rx_bands.contains("999.9999");
    ModelSeed {
        manufacturer,
        model,
        driver_key: Some(driver_key),
        programming_ui: Some("generic"),
        display_name,
        analog_capable: true,
        dmr_capable: false,
        dstar_capable: false,
        ysf_capable: false,
        nxdn_capable: false,
        p25_capable: false,
        m17_capable: false,
        aprs_capable: false,
        covers_hf: wide,
        covers_vhf: true,
        covers_uhf: true,
        covers_220: true,
        covers_900: wide,
        freq_min: if model == "RT-470" {
            16.0
        } else if wide {
            18.0
        } else {
            108.0
        },
        freq_max: if wide { 1000.0 } else { 520.0 },
        tx_bands: Some(tx_bands),
        rx_bands: Some(rx_bands),
        memory_channels: if model.starts_with("A36plus") { 512 } else { 256 },
        zones_supported: false,
        max_zones: None,
        channels_per_zone: None,
        scan_lists_supported: false,
        max_scan_lists: None,
        banks_supported: false,
        max_name_length: 12,
        export_format: "chirp_csv",
        connection_type: "Kenwood K1 (2-pin)",
        non_channel_settings_schema: schema,
    }
}

/// What the UV-25X2 / KT8900 family's models differ in: 200 memories, analog,
/// no zones, banks or named scan lists on any of them.
#[allow(clippy::too_many_arguments)]
fn btech_mobile_seed(
    manufacturer: &'static str,
    model: &'static str,
    display_name: &'static str,
    driver_key: &'static str,
    tx_bands: &'static str,
    rx_bands: &'static str,
    max_name_length: i64,
    schema: &'static str,
) -> ModelSeed {
    let btech = manufacturer == "BTECH";
    ModelSeed {
        manufacturer,
        model,
        driver_key: Some(driver_key),
        programming_ui: Some("generic"),
        display_name,
        analog_capable: true,
        dmr_capable: false,
        dstar_capable: false,
        ysf_capable: false,
        nxdn_capable: false,
        p25_capable: false,
        m17_capable: false,
        aprs_capable: false,
        covers_hf: false,
        covers_vhf: true,
        covers_uhf: true,
        covers_220: rx_bands.contains("200.0"),
        covers_900: false,
        freq_min: if btech { 130.0 } else { 136.0 },
        freq_max: if btech { 521.0 } else { 481.0 },
        tx_bands: Some(tx_bands),
        rx_bands: Some(rx_bands),
        memory_channels: 200,
        zones_supported: false,
        max_zones: None,
        channels_per_zone: None,
        scan_lists_supported: false,
        max_scan_lists: None,
        banks_supported: false,
        max_name_length,
        export_format: "chirp_csv",
        connection_type: if btech {
            "Programming cable (PC-04 type) to the DATA jack"
        } else {
            "Programming cable to the DATA jack"
        },
        non_channel_settings_schema: schema,
    }
}

/// The IC-2730A and IC-2730E: one image, one schema; the manual's §12 gives
/// the TX bands (USA and EUR) and the same receiver for both.
fn ic2730_seed(
    model: &'static str,
    display_name: &'static str,
    driver_key: &'static str,
    tx_bands: &'static str,
) -> ModelSeed {
    ModelSeed {
        manufacturer: "Icom",
        model,
        driver_key: Some(driver_key),
        programming_ui: Some("generic"),
        display_name,
        analog_capable: true,
        dmr_capable: false,
        dstar_capable: false,
        ysf_capable: false,
        nxdn_capable: false,
        p25_capable: false,
        m17_capable: false,
        aprs_capable: false,
        covers_hf: false,
        covers_vhf: true,
        covers_uhf: true,
        covers_220: false,
        covers_900: false,
        freq_min: 118.0,
        freq_max: 550.0,
        tx_bands: Some(tx_bands),
        // Manual §12: RX 118-174 and 375-550 MHz on both. Out-of-coverage is a
        // safety limit (`icom_ic2730::layout::covers`), held to this row by
        // `program::tests::the_guard_and_the_seed_agree_on_coverage`.
        rx_bands: Some("[[118.0,174.0],[375.0,550.0]]"),
        memory_channels: 1000,
        zones_supported: false,
        max_zones: None,
        channels_per_zone: None,
        scan_lists_supported: false,
        max_scan_lists: None,
        banks_supported: true,
        max_name_length: 6,
        export_format: "chirp_csv",
        connection_type: "Clone cable (OPC-478UC or equivalent) to the SP2 jack",
        // GENERATED by scripts/icom_ic2730/gen_settings.py (the same run
        // writes radios/icom_ic2730/settings_table.rs).
        non_channel_settings_schema: ICOM_IC2730_SCHEMA,
    }
}

fn models() -> Vec<ModelSeed> {
    vec![
        // --------------------------------------------------------
        // 1. Baofeng UV-5R — analog only, 128 ch, no zones, 7 char
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-5R",
            driver_key: Some("baofeng_uv5r"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-5R",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            // Updated with the measured bands: `tx_bands` now reaches 18-64 MHz
            // (27.500 and 50.125 both keyed, so part of it is HF) and 200-260
            // (223.500 keyed, which is 1.25 m). These flags are display only —
            // `tx_capable` reads `tx_bands` — but they are what the band chips
            // in the codeplug and profile screens show, and therefore what an
            // operator picks a radio by.
            covers_hf: true,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 18.0,
            freq_max: 520.0,
            tx_bands: None,
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            // Global (non-channel) settings derived from the CHIRP uv5r.py
            // driver: the full Basic, Advanced, Work Mode (VFO A/B), DTMF, and
            // Other (power-on message + band TX limits) setting groups (74
            // fields). Read-only firmware/6+power-on messages and the Service
            // calibration group are intentionally omitted. Keys match CHIRP's
            // RadioSetting names so a future CHIRP-.img exporter can map directly.
            non_channel_settings_schema: r#"[
                {"key": "section-general", "label": "General", "type": "section", "group": "General"},
                {"key": "save", "label": "Battery Saver", "type": "select", "options": ["Off", "1:1", "1:2", "1:3", "1:4"]},
                {"key": "autolk", "label": "Automatic Key Lock", "type": "boolean"},
                {"key": "keylock", "label": "Keypad Lock", "type": "boolean"},
                {"key": "almod", "label": "Alarm Mode", "type": "select", "options": ["Site", "Tone", "Code"]},
                {"key": "fmradio", "label": "Broadcast FM Radio", "type": "boolean"},
                {"key": "reset", "label": "RESET Menu Enabled", "type": "boolean"},
                {"key": "menu", "label": "All Menus Enabled", "type": "boolean"},
                {"key": "section-display", "label": "Display", "type": "section", "group": "Display"},
                {"key": "abr", "label": "Backlight Timeout (s)", "type": "integer", "min": 0, "max": 24},
                {"key": "mdfa", "label": "Display Mode (A)", "type": "select", "options": ["Channel", "Name", "Frequency"]},
                {"key": "mdfb", "label": "Display Mode (B)", "type": "select", "options": ["Channel", "Name", "Frequency"]},
                {"key": "displayab", "label": "Display Side", "type": "select", "options": ["A", "B"]},
                {"key": "wtled", "label": "Standby LED Color", "type": "select", "options": ["Off", "Blue", "Orange", "Purple"]},
                {"key": "rxled", "label": "RX LED Color", "type": "select", "options": ["Off", "Blue", "Orange", "Purple"]},
                {"key": "txled", "label": "TX LED Color", "type": "select", "options": ["Off", "Blue", "Orange", "Purple"]},
                {"key": "poweron_msg.line1", "label": "Power-On Message Line 1", "type": "text", "max_length": 7},
                {"key": "poweron_msg.line2", "label": "Power-On Message Line 2", "type": "text", "max_length": 7},
                {"key": "section-sounds", "label": "Sounds", "type": "section", "group": "Sounds"},
                {"key": "beep", "label": "Key Beep", "type": "boolean"},
                {"key": "roger", "label": "Roger Beep", "type": "boolean"},
                {"key": "voice", "label": "Voice Prompt", "type": "select", "options": ["Off", "English", "Chinese"]},
                {"key": "section-transmit-and-receive", "label": "Transmit & Receive", "type": "section", "group": "Transmit & Receive"},
                {"key": "squelch", "label": "Carrier Squelch Level", "type": "integer", "min": 0, "max": 9},
                {"key": "timeout", "label": "Timeout Timer", "type": "select", "options": ["15 sec", "30 sec", "45 sec", "60 sec", "75 sec", "90 sec", "105 sec", "120 sec", "135 sec", "150 sec", "165 sec", "180 sec", "195 sec", "210 sec", "225 sec", "240 sec", "255 sec", "270 sec", "285 sec", "300 sec", "315 sec", "330 sec", "345 sec", "360 sec", "375 sec", "390 sec", "405 sec", "420 sec", "435 sec", "450 sec", "465 sec", "480 sec", "495 sec", "510 sec", "525 sec", "540 sec", "555 sec", "570 sec", "585 sec", "600 sec", "Off (if supported by radio)"]},
                {"key": "vox", "label": "VOX Sensitivity", "type": "select", "options": ["OFF", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]},
                {"key": "tdr", "label": "Dual Watch", "type": "boolean"},
                {"key": "tdrab", "label": "Dual Watch TX Priority", "type": "select", "options": ["Off", "A", "B"]},
                {"key": "bcl", "label": "Busy Channel Lockout", "type": "boolean"},
                {"key": "ste", "label": "Squelch Tail Eliminate (HT to HT)", "type": "boolean"},
                {"key": "rpste", "label": "Squelch Tail Eliminate (repeater)", "type": "select", "options": ["OFF", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]},
                {"key": "rptrl", "label": "STE Repeater Delay", "type": "select", "options": ["OFF", "100 ms", "200 ms", "300 ms", "400 ms", "500 ms", "600 ms", "700 ms", "800 ms", "900 ms", "1000 ms"]},
                {"key": "section-band-limits", "label": "Band Limits", "type": "section", "group": "Transmit & Receive"},
                {"key": "limits.vhf.lower", "label": "VHF Lower Limit (MHz)", "type": "integer", "min": 1, "max": 1000},
                {"key": "limits.vhf.upper", "label": "VHF Upper Limit (MHz)", "type": "integer", "min": 1, "max": 1000},
                {"key": "limits.vhf.enable", "label": "VHF TX Enabled", "type": "boolean"},
                {"key": "limits.uhf.lower", "label": "UHF Lower Limit (MHz)", "type": "integer", "min": 1, "max": 1000},
                {"key": "limits.uhf.upper", "label": "UHF Upper Limit (MHz)", "type": "integer", "min": 1, "max": 1000},
                {"key": "limits.uhf.enable", "label": "UHF TX Enabled", "type": "boolean"},
                {"key": "section-memory-and-vfo", "label": "Memory & VFO", "type": "section", "group": "Memory & VFO"},
                {"key": "workmode", "label": "VFO/MR Mode", "type": "select", "options": ["Frequency", "Channel"]},
                {"key": "wmchannel.mrcha", "label": "MR A Channel", "type": "integer", "min": 0, "max": 127},
                {"key": "wmchannel.mrchb", "label": "MR B Channel", "type": "integer", "min": 0, "max": 127},
                {"key": "section-vfo", "label": "VFO A / B", "type": "section", "group": "Memory & VFO"},
                {"key": "vfoa.freq", "label": "VFO A Frequency (MHz)", "type": "text", "max_length": 10},
                {"key": "vfob.freq", "label": "VFO B Frequency (MHz)", "type": "text", "max_length": 10},
                {"key": "vfoa.sftd", "label": "VFO A Shift", "type": "select", "options": ["Off", "+", "-"]},
                {"key": "vfob.sftd", "label": "VFO B Shift", "type": "select", "options": ["Off", "+", "-"]},
                {"key": "vfoa.offset", "label": "VFO A Offset (0.0-999.999)", "type": "text", "max_length": 10},
                {"key": "vfob.offset", "label": "VFO B Offset (0.0-999.999)", "type": "text", "max_length": 10},
                {"key": "vfoa.txpower", "label": "VFO A Power", "type": "select", "options": ["High", "Low"]},
                {"key": "vfob.txpower", "label": "VFO B Power", "type": "select", "options": ["High", "Low"]},
                {"key": "vfoa.widenarr", "label": "VFO A Bandwidth", "type": "select", "options": ["Wide", "Narrow"]},
                {"key": "vfob.widenarr", "label": "VFO B Bandwidth", "type": "select", "options": ["Wide", "Narrow"]},
                {"key": "vfoa.scode", "label": "VFO A PTT-ID", "type": "select", "options": ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"]},
                {"key": "vfob.scode", "label": "VFO B PTT-ID", "type": "select", "options": ["1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15"]},
                {"key": "vfoa.step", "label": "VFO A Tuning Step", "type": "select", "options": ["2.5", "5.0", "6.25", "10.0", "12.5", "25.0"]},
                {"key": "vfob.step", "label": "VFO B Tuning Step", "type": "select", "options": ["2.5", "5.0", "6.25", "10.0", "12.5", "25.0"]},
                {"key": "section-scan", "label": "Scan", "type": "section", "group": "Scan"},
                {"key": "screv", "label": "Scan Resume", "type": "select", "options": ["TO", "CO", "SE"]},
                {"key": "section-dtmf", "label": "DTMF & ANI", "type": "section", "group": "DTMF & Signaling"},
                {"key": "dtmfst", "label": "DTMF Sidetone", "type": "select", "options": ["OFF", "DT-ST", "ANI-ST", "DT+ANI"]},
                {"key": "ani.dtmfon", "label": "DTMF Speed (on)", "type": "select", "options": ["50 ms", "60 ms", "70 ms", "80 ms", "90 ms", "100 ms", "110 ms", "120 ms", "130 ms", "140 ms", "150 ms", "160 ms", "170 ms", "180 ms", "190 ms", "200 ms", "210 ms", "220 ms", "230 ms", "240 ms", "250 ms", "260 ms", "270 ms", "280 ms", "290 ms", "300 ms", "310 ms", "320 ms", "330 ms", "340 ms", "350 ms", "360 ms", "370 ms", "380 ms", "390 ms", "400 ms", "410 ms", "420 ms", "430 ms", "440 ms", "450 ms", "460 ms", "470 ms", "480 ms", "490 ms", "500 ms", "510 ms", "520 ms", "530 ms", "540 ms", "550 ms", "560 ms", "570 ms", "580 ms", "590 ms", "600 ms", "610 ms", "620 ms", "630 ms", "640 ms", "650 ms", "660 ms", "670 ms", "680 ms", "690 ms", "700 ms", "710 ms", "720 ms", "730 ms", "740 ms", "750 ms", "760 ms", "770 ms", "780 ms", "790 ms", "800 ms", "810 ms", "820 ms", "830 ms", "840 ms", "850 ms", "860 ms", "870 ms", "880 ms", "890 ms", "900 ms", "910 ms", "920 ms", "930 ms", "940 ms", "950 ms", "960 ms", "970 ms", "980 ms", "990 ms", "1000 ms", "1010 ms", "1020 ms", "1030 ms", "1040 ms", "1050 ms", "1060 ms", "1070 ms", "1080 ms", "1090 ms", "1100 ms", "1110 ms", "1120 ms", "1130 ms", "1140 ms", "1150 ms", "1160 ms", "1170 ms", "1180 ms", "1190 ms", "1200 ms", "1210 ms", "1220 ms", "1230 ms", "1240 ms", "1250 ms", "1260 ms", "1270 ms", "1280 ms", "1290 ms", "1300 ms", "1310 ms", "1320 ms", "1330 ms", "1340 ms", "1350 ms", "1360 ms", "1370 ms", "1380 ms", "1390 ms", "1400 ms", "1410 ms", "1420 ms", "1430 ms", "1440 ms", "1450 ms", "1460 ms", "1470 ms", "1480 ms", "1490 ms", "1500 ms", "1510 ms", "1520 ms", "1530 ms", "1540 ms", "1550 ms", "1560 ms", "1570 ms", "1580 ms", "1590 ms", "1600 ms", "1610 ms", "1620 ms", "1630 ms", "1640 ms", "1650 ms", "1660 ms", "1670 ms", "1680 ms", "1690 ms", "1700 ms", "1710 ms", "1720 ms", "1730 ms", "1740 ms", "1750 ms", "1760 ms", "1770 ms", "1780 ms", "1790 ms", "1800 ms", "1810 ms", "1820 ms", "1830 ms", "1840 ms", "1850 ms", "1860 ms", "1870 ms", "1880 ms", "1890 ms", "1900 ms", "1910 ms", "1920 ms", "1930 ms", "1940 ms", "1950 ms", "1960 ms", "1970 ms", "1980 ms", "1990 ms", "2000 ms"]},
                {"key": "ani.dtmfoff", "label": "DTMF Speed (off)", "type": "select", "options": ["50 ms", "60 ms", "70 ms", "80 ms", "90 ms", "100 ms", "110 ms", "120 ms", "130 ms", "140 ms", "150 ms", "160 ms", "170 ms", "180 ms", "190 ms", "200 ms", "210 ms", "220 ms", "230 ms", "240 ms", "250 ms", "260 ms", "270 ms", "280 ms", "290 ms", "300 ms", "310 ms", "320 ms", "330 ms", "340 ms", "350 ms", "360 ms", "370 ms", "380 ms", "390 ms", "400 ms", "410 ms", "420 ms", "430 ms", "440 ms", "450 ms", "460 ms", "470 ms", "480 ms", "490 ms", "500 ms", "510 ms", "520 ms", "530 ms", "540 ms", "550 ms", "560 ms", "570 ms", "580 ms", "590 ms", "600 ms", "610 ms", "620 ms", "630 ms", "640 ms", "650 ms", "660 ms", "670 ms", "680 ms", "690 ms", "700 ms", "710 ms", "720 ms", "730 ms", "740 ms", "750 ms", "760 ms", "770 ms", "780 ms", "790 ms", "800 ms", "810 ms", "820 ms", "830 ms", "840 ms", "850 ms", "860 ms", "870 ms", "880 ms", "890 ms", "900 ms", "910 ms", "920 ms", "930 ms", "940 ms", "950 ms", "960 ms", "970 ms", "980 ms", "990 ms", "1000 ms", "1010 ms", "1020 ms", "1030 ms", "1040 ms", "1050 ms", "1060 ms", "1070 ms", "1080 ms", "1090 ms", "1100 ms", "1110 ms", "1120 ms", "1130 ms", "1140 ms", "1150 ms", "1160 ms", "1170 ms", "1180 ms", "1190 ms", "1200 ms", "1210 ms", "1220 ms", "1230 ms", "1240 ms", "1250 ms", "1260 ms", "1270 ms", "1280 ms", "1290 ms", "1300 ms", "1310 ms", "1320 ms", "1330 ms", "1340 ms", "1350 ms", "1360 ms", "1370 ms", "1380 ms", "1390 ms", "1400 ms", "1410 ms", "1420 ms", "1430 ms", "1440 ms", "1450 ms", "1460 ms", "1470 ms", "1480 ms", "1490 ms", "1500 ms", "1510 ms", "1520 ms", "1530 ms", "1540 ms", "1550 ms", "1560 ms", "1570 ms", "1580 ms", "1590 ms", "1600 ms", "1610 ms", "1620 ms", "1630 ms", "1640 ms", "1650 ms", "1660 ms", "1670 ms", "1680 ms", "1690 ms", "1700 ms", "1710 ms", "1720 ms", "1730 ms", "1740 ms", "1750 ms", "1760 ms", "1770 ms", "1780 ms", "1790 ms", "1800 ms", "1810 ms", "1820 ms", "1830 ms", "1840 ms", "1850 ms", "1860 ms", "1870 ms", "1880 ms", "1890 ms", "1900 ms", "1910 ms", "1920 ms", "1930 ms", "1940 ms", "1950 ms", "1960 ms", "1970 ms", "1980 ms", "1990 ms", "2000 ms"]},
                {"key": "pttlt", "label": "PTT ID Delay", "type": "integer", "min": 0, "max": 50},
                {"key": "ani.code", "label": "ANI Code", "type": "text", "max_length": 5},
                {"key": "ani.aniid", "label": "ANI ID", "type": "select", "options": ["Off", "BOT", "EOT", "Both"]},
                {"key": "ani.alarmcode", "label": "Alarm Code", "type": "text", "max_length": 3},
                {"key": "section-ptt-id-codes", "label": "PTT ID Codes", "type": "section", "group": "DTMF & Signaling"},
                {"key": "pttid/0.code", "label": "PTT ID Code 1", "type": "text", "max_length": 5},
                {"key": "pttid/1.code", "label": "PTT ID Code 2", "type": "text", "max_length": 5},
                {"key": "pttid/2.code", "label": "PTT ID Code 3", "type": "text", "max_length": 5},
                {"key": "pttid/3.code", "label": "PTT ID Code 4", "type": "text", "max_length": 5},
                {"key": "pttid/4.code", "label": "PTT ID Code 5", "type": "text", "max_length": 5},
                {"key": "pttid/5.code", "label": "PTT ID Code 6", "type": "text", "max_length": 5},
                {"key": "pttid/6.code", "label": "PTT ID Code 7", "type": "text", "max_length": 5},
                {"key": "pttid/7.code", "label": "PTT ID Code 8", "type": "text", "max_length": 5},
                {"key": "pttid/8.code", "label": "PTT ID Code 9", "type": "text", "max_length": 5},
                {"key": "pttid/9.code", "label": "PTT ID Code 10", "type": "text", "max_length": 5},
                {"key": "pttid/10.code", "label": "PTT ID Code 11", "type": "text", "max_length": 5},
                {"key": "pttid/11.code", "label": "PTT ID Code 12", "type": "text", "max_length": 5},
                {"key": "pttid/12.code", "label": "PTT ID Code 13", "type": "text", "max_length": 5},
                {"key": "pttid/13.code", "label": "PTT ID Code 14", "type": "text", "max_length": 5},
                {"key": "pttid/14.code", "label": "PTT ID Code 15", "type": "text", "max_length": 5}
            ]"#,
        },
        // --------------------------------------------------------
        // Baofeng UV-82 — Experimental (#168), on the UV-5R's driver code.
        //    CHIRP `BaofengUV82Radio`: valid_bands 130-176 / 400-521. CHIRP's
        //    bands, not the manufacturer's spec sheet, and unconfirmed on a radio.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-82",
            driver_key: Some("baofeng_uv82"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-82",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,176.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV82_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-82HP — Experimental (#168), on the UV-5R's driver code.
        //    CHIRP `BaofengUV82HPRadio`: 136-175 / 400-521, three power levels.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-82HP",
            driver_key: Some("baofeng_uv82hp"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-82HP",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 136.0,
            freq_max: 521.0,
            tx_bands: Some("[[136.0,175.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV82HP_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Radioddity UV-82X3 — Experimental (#168), on the UV-5R's driver code.
        //    CHIRP `Radioddity82X3Radio`: 130-176 / 200-260 / 400-521.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Radioddity",
            model: "UV-82X3",
            driver_key: Some("radioddity_uv82x3"),
            programming_ui: Some("generic"),
            display_name: "Radioddity UV-82X3",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,176.0],[200.0,260.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV82X3_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng BF-F8HP — Experimental (#168), on the UV-5R's driver code.
        //    CHIRP `BaofengBFF8HPRadio`: 130-180 / 400-521, three power levels.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "BF-F8HP",
            driver_key: Some("baofeng_bff8hp"),
            programming_ui: Some("generic"),
            display_name: "Baofeng BF-F8HP",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,180.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: BFF8HP_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-6 — Experimental (#168), on the UV-5R's driver code.
        //    CHIRP `BaofengUV6Radio`: the UV-5R's 130-176 / 400-520, no aux block.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-6",
            driver_key: Some("baofeng_uv6"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-6",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 520.0,
            tx_bands: Some("[[130.0,176.0],[400.0,520.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV6_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng GT-5R — Experimental (#168), on the UV-5R's driver code.
        //    CHIRP `RadioddityGT5RRadio`: receives the UV-5R's 130-176 / 400-520 but
        //    transmits only on 144-148 / 420-450 (its `vhftx` / `uhftx`), so a
        //    channel outside those is programmed receive-only.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "GT-5R",
            driver_key: Some("baofeng_gt5r"),
            programming_ui: Some("generic"),
            display_name: "Baofeng GT-5R",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 520.0,
            tx_bands: Some("[[144.0,148.0],[420.0,450.0]]"),
            rx_bands: Some("[[130.0,176.0],[400.0,520.0]]"),
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: GT5R_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Radioddity UV-5G — Experimental (#168), on the UV-5R's driver code.
        //    CHIRP `RadioddityUV5GRadio`: the UV-5R's 130-176 / 400-520. CHIRP sets no
        //    transmit limit; the radio is sold for GMRS and may refuse the PTT
        //    outside it on its own. Unconfirmed either way.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Radioddity",
            model: "UV-5G",
            driver_key: Some("radioddity_uv5g"),
            programming_ui: Some("generic"),
            display_name: "Radioddity UV-5G",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 520.0,
            tx_bands: Some("[[130.0,176.0],[400.0,520.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV5G_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng BF-A58 — Experimental (#168), on the UV-5R's driver code with
        //    CHIRP `baofeng_wp970i.py`'s map. CHIRP `BFA58`: valid_bands 130-180 / 400-521, High / Med / Low.
        //    Power: High / Low (0 / 1) as Baofeng's programmer stores it, not CHIRP's three levels.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "BF-A58",
            driver_key: Some("baofeng_bfa58"),
            programming_ui: Some("generic"),
            display_name: "Baofeng BF-A58",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,180.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: BFA58_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-82WP — Experimental (#168), on the UV-5R's driver code with
        //    CHIRP `baofeng_wp970i.py`'s map. CHIRP `UV82WP`: 130-180 / 400-521, High / Med / Low, six-character names.
        //    Power: High / Low (0 / 1) as Baofeng's programmer stores it, not CHIRP's three levels.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-82WP",
            driver_key: Some("baofeng_uv82wp"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-82WP",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,180.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 6,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV82WP_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng GT-3WP — Experimental (#168), on the UV-5R's driver code with
        //    CHIRP `baofeng_wp970i.py`'s map. CHIRP `GT3WP`: 130-180 / 400-521, High / Med / Low.
        //    Power: High / Low (0 / 1) as Baofeng's programmer stores it, not CHIRP's three levels.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "GT-3WP",
            driver_key: Some("baofeng_gt3wp"),
            programming_ui: Some("generic"),
            display_name: "Baofeng GT-3WP",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,180.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: GT3WP_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Retevis RT6 — Experimental (#168), on the UV-5R's driver code with
        //    CHIRP `baofeng_wp970i.py`'s map. CHIRP `RT6`: 130-180 / 400-521, High / Med / Low, six-character names.
        //    Power: High / Low (0 / 1) as Baofeng's programmer stores it, not CHIRP's three levels.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Retevis",
            model: "RT6",
            driver_key: Some("retevis_rt6"),
            programming_ui: Some("generic"),
            display_name: "Retevis RT6",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,180.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 6,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: RT6_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng BF-A58S — Experimental (#168), on the UV-5R's driver code with
        //    CHIRP `baofeng_wp970i.py`'s map. CHIRP `BFA58S`: 130-180 / 200-260 / 400-521, High / Low.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "BF-A58S",
            driver_key: Some("baofeng_bfa58s"),
            programming_ui: Some("generic"),
            display_name: "Baofeng BF-A58S",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,180.0],[200.0,260.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: BFA58S_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-S9X3 — Experimental (#168), on the UV-5R's driver code with
        //    CHIRP `baofeng_wp970i.py`'s map. CHIRP `UVS9X3`: 130-180 / 200-260 / 400-521, High / Low.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-S9X3",
            driver_key: Some("baofeng_uvs9x3"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-S9X3",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,180.0],[200.0,260.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UVS9X3_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng 5RX — Experimental (#168), on the UV-5R's driver code with
        //    CHIRP `baofeng_wp970i.py`'s map. CHIRP `BF5RXRadio`: valid_bands 108-136 / 136-174 / 200-260 / 350-390 /
        //    400-520, High / Low. CHIRP does not say which of those transmit; the
        //    air band and 350-390 are taken as receive-only here, so a channel there
        //    is written with no TX frequency rather than able to key up.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "5RX",
            driver_key: Some("baofeng_5rx"),
            programming_ui: Some("generic"),
            display_name: "Baofeng 5RX",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: BF5RX_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-9R — Experimental (#168), on the UV-5R's driver code with
        //    CHIRP `baofeng_wp970i.py`'s map. CHIRP `UV9R`: 130-180 / 400-521, High / Med / Low.
        //    Power: High / Low (0 / 1) as Baofeng's programmer stores it, not CHIRP's three levels.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-9R",
            driver_key: Some("baofeng_uv9r"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-9R",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,180.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV9R_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-9G — Experimental (#168), on the UV-5R's driver code with
        //    CHIRP `baofeng_wp970i.py`'s map. CHIRP `UV9G`: 130-180 / 400-521, High / Med / Low (5 / 1 / 0.5 W). Sold for GMRS;
        //    CHIRP treats it as full band (`_gmrs = False`).
        //    Power: High / Low (0 / 1) as Baofeng's programmer stores it, not CHIRP's three levels.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-9G",
            driver_key: Some("baofeng_uv9g"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-9G",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[130.0,180.0],[400.0,521.0]]"),
            rx_bands: None,
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV9G_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-17Pro — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `UV17Pro`: 136-174 / 200-260 / 400-520, High / Low (5 / 1 W). CHIRP does not say which bands transmit; all three are taken as TX, as CHIRP allows.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-17Pro",
            driver_key: Some("baofeng_uv17pro"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-17Pro",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 136.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: None,
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_UV17PRO_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-21Pro V2 — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `UV21ProV2`: its own receive-only ranges named in CHIRP (108-136, 350-390, 480-520), TX 136-174 / 220-260 / 400-480, High / Low, AM on the air band.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-21Pro V2",
            driver_key: Some("baofeng_uv21prov2"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-21Pro V2",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[220.0,260.0],[400.0,479.9999]]"),
            rx_bands: Some("[[108.0,174.0],[220.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_UV17PRO_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-25 — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `UV25`: the UV-17Pro's bands; High / Medium / Low, from Baofeng's T6UV programmer and the
        //    manual, where CHIRP has High / Low (Tim, 2026-12-04).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-25",
            driver_key: Some("baofeng_uv25"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-25",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 136.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: None,
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_UV25_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-17R Plus — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `UV17RPlus`: 108-136 / 136-174 / 200-260 / 350-390 / 400-520, High / Low, AM. The air band and 350-390 are taken as receive-only.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-17R Plus",
            driver_key: Some("baofeng_uv17rplus"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-17R Plus",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_UV17PRO_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng 5RM — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `BF5RM`: the five-band list, High / Low / Medium (8 / 1 / 5 W), AM. The air band and 350-390 are taken as receive-only.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "5RM",
            driver_key: Some("baofeng_5rm"),
            programming_ui: Some("generic"),
            display_name: "Baofeng 5RM",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        },
        // --------------------------------------------------------
        // MaxTalker P15 — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `MaxTalkerP15`: the 5RM under MaxTalker's name.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "MaxTalker",
            model: "P15",
            driver_key: Some("maxtalker_p15"),
            programming_ui: Some("generic"),
            display_name: "MaxTalker P15",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        },
        // --------------------------------------------------------
        // MaxTalker MT-5RM — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `MaxTalkerMT5RM`: the 5RM under MaxTalker's name.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "MaxTalker",
            model: "MT-5RM",
            driver_key: Some("maxtalker_mt5rm"),
            programming_ui: Some("generic"),
            display_name: "MaxTalker MT-5RM",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng K5-Plus — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `BFK5Plus`: the 5RM under another name.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "K5-Plus",
            driver_key: Some("baofeng_k5plus"),
            programming_ui: Some("generic"),
            display_name: "Baofeng K5-Plus",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-5RH — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `UV5RH`: the five-band list, High / Low / Medium (10 / 2 / 5 W), AM.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-5RH",
            driver_key: Some("baofeng_uv5rh"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-5RH",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_5RM_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-5RM Plus — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `BaofengUV5RMPlus`: the 5RM with its own keystream row, pilot tone, send-ID delay and scramble.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-5RM Plus",
            driver_key: Some("baofeng_uv5rmplus"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-5RM Plus",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_UV5RMPLUS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-17Pro GPS — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `UV17ProGPS`: the five-band list, High / Low, AM; GPS. CHIRP gives it ten banks of 100 (not modelled as zones yet).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-17Pro GPS",
            driver_key: Some("baofeng_uv17progps"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-17Pro GPS",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_UV17PROGPS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-21Pro GPS — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `UV21ProGPS`: the UV-17Pro GPS with the UV-21Pro V2's bands.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-21Pro GPS",
            driver_key: Some("baofeng_uv21progps"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-21Pro GPS",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[220.0,260.0],[400.0,479.9999]]"),
            rx_bands: Some("[[108.0,174.0],[220.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_UV17PROGPS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-28Plus — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `UV28Plus`: the UV-21Pro V2's bands, High / Low / Medium (10 / 2 / 5 W), GPS and Bluetooth.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-28Plus",
            driver_key: Some("baofeng_uv28plus"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-28Plus",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[220.0,260.0],[400.0,479.9999]]"),
            rx_bands: Some("[[108.0,174.0],[220.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_UV28PLUS_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-32 — Experimental (#168), on the UV-17Pro family driver
        //    (`radios/baofeng_uv17pro`). CHIRP `UV32`: the UV-17Pro GPS with High / Low / Medium (10 / 2 / 5 W).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-32",
            driver_key: Some("baofeng_uv32"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-32",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            rx_bands: Some("[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: UV17PRO_FAMILY_BAOFENG_UV32_SCHEMA,
        },
        // --------------------------------------------------------
        // 9. Binteradio BT-9000 (issue #43) — analog FM/NFM/AM clone-mode HT.
        //    One badge on an OEM platform also sold as the Radtel RT-950 Pro,
        //    Bajeton BJ-9000 and Tenway TP-900 Pro; the radio reports its model
        //    as "RT-950" whatever the case says.
        //
        //    960 channels in FIXED zones of 99: nine full ones and a tenth
        //    holding 69. Zones carry no names in the radio — membership is
        //    index/99 and the vendor CPS keeps labels only in its own file.
        //
        //    ⚠⚠ NOT the manual's "15 zones ... 64 channels per zone", and not
        //    the RT-950 Pro reference driver's `index // 64` either. Both are
        //    wrong, and this app shipped a codeplug on them: the second channel
        //    list went to memory 64, which the radio calls zone 1 CHANNEL 65,
        //    so the operator got one zone. Eleven memories were written and
        //    read back off the radio's own screen to settle it — three of them
        //    as predictions. See `CHANNELS_PER_ZONE` in the driver.
        //
        //    ⚠ `zones_supported` was false for that reason, on the argument
        //    that this app would be offering a name the radio cannot store.
        //    That confused the LABEL with the ZONE. The radio has ten of them
        //    and the operator switches between them; declaring otherwise did
        //    not withhold a name, it dumped every channel list into one
        //    undifferentiated run of memories. The flag now says what is true,
        //    and `commands/export.rs` (`fixed_zone_layout`) reads these three
        //    columns to lay one channel list into each zone. The names stay
        //    ours: the Program dialog shows the zone map, because the radio
        //    cannot.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Binteradio",
            model: "BT-9000",
            driver_key: Some("binteradio_bt9000"),
            programming_ui: Some("generic"),
            display_name: "Binteradio BT-9000",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            // The radio HAS APRS and GPS, and its APRS block decodes correctly.
            // The flag stays false because the block cannot be WRITTEN: 0x55
            // answers 0x06 and never commits (issue #43, measured four times).
            // Claiming the capability would put an APRS form in front of the
            // operator that silently does nothing.
            aprs_capable: false,
            // Updated with the measured bands: `tx_bands` now reaches 18-64 MHz
            // (27.500 and 50.125 both keyed, so part of it is HF) and 200-260
            // (223.500 keyed, which is 1.25 m). These flags are display only —
            // `tx_capable` reads `tx_bands` — but they are what the band chips
            // in the codeplug and profile screens show, and therefore what an
            // operator picks a radio by.
            covers_hf: true,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 18.0,
            freq_max: 520.0,
            // MEASURED on the radio (s128), one channel per band edge and the
            // PTT pressed on each. The image could not answer this — it stores
            // every frequency it is given — so each of these was keyed.
            //
            // | probe | keys? |
            // |---|---|
            // | 27.500, 50.125 | yes (27.5 needs the 18-64 Work Band selected) |
            // | 108.000 | **NO** — receives AM, refuses to transmit |
            // | 136.000, 145.100, 174.000 | yes |
            // | 200.000, 223.500, 260.000 | yes — the `F` blob's third pair is REAL |
            // | 400.000, 431.100, 520.000 | yes |
            // | 580.000 | not settable on the VFO at all |
            //
            // So the radio DOES gate transmit — 108 refusing is what proves the
            // other twelve "yes" answers mean something — and 220 MHz is real,
            // which the manual never mentions.
            //
            // ⚠ The spans between tested points are NOT measured: 64-108,
            // 108-136, 174-200, 260-400 and 520-580 are excluded because
            // nothing was keyed there, not because anything refused. The three
            // narrow spans take both of their own edges from a successful key;
            // 18-64 takes the range the radio's own Work Band menu declares,
            // with 27.5 and 50.125 confirmed inside it.
            tx_bands: Some("[[18.0,64.0],[136.0,174.0],[200.0,260.0],[400.0,520.0]]"),
            // The receiver is wider than the transmitter, which is why these now
            // differ. A channel that lands here but not in `tx_bands` is
            // programmed receive-only — byte 15 bit 1 clear — which is measured,
            // not assumed: such a channel refuses the PTT while its neighbour
            // keys normally.
            //
            // ⚠ CAPPED AT 520, not at the 999 the Work Band menu advertises.
            // The highest frequency anything was confirmed at is 520.000, and
            // the next probe up — 580.000 — could not be dialled on the VFO at
            // all. Claiming 999 on the strength of a menu label would make a 902
            // MHz repeater (RepeaterBook carries them) `ReceiveOnly` instead of
            // `Excluded`: it would take a memory slot and be reported as
            // written, on a radio that cannot tune it. That is the
            // silently-empty-slot failure this project already recorded once on
            // the ID-52, and the old conservative seed did not have it.
            rx_bands: Some("[[18.0,520.0]]"),
            memory_channels: 960,
            zones_supported: true,
            max_zones: Some(10),
            channels_per_zone: Some(99),
            // Per-channel scan-add flag (byte 15 bit 2), not named scan lists.
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            // Generated from scratchpad/binteradio_bt9000/MEASURED.md, and
            // carrying only the fields whose encoding was settled on the
            // radio's own screen. The sheet names ~43 candidates; the rest are
            // measured but not settled, and are listed by the generator on
            // stderr rather than emitted. SCREEN-CHECK.md is the runbook that
            // closes the gap.
            non_channel_settings_schema: BT9000_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // 2. TIDRADIO TD-H3 — analog FM/NFM/AM, 200 ch, no zones, 8 char.
        //    Wide-RX (18-600) dual/tri-band HT; TX 136-600 on the unlocked
        //    variant (220 MHz behind the TX-220 toggle). Export only (CHIRP
        //    CSV); no direct serial codec yet, so the Program/Download-settings
        //    buttons stay hidden (those gate on model == "UV-5R").
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "TIDRADIO",
            model: "TD-H3",
            driver_key: Some("tidradio_tdh3"),
            programming_ui: Some("generic"),
            display_name: "TIDRADIO TD-H3",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            // TX span of the unlocked TD-H3 (CHIRP _txbands 136-600). It RX
            // down to 18 MHz, but channels we program are TX-capable repeaters,
            // so the export band filter uses the TX range.
            freq_min: 136.0,
            freq_max: 600.0,
            tx_bands: None,
            rx_bands: None,
            // The radio's channel numbers are 1..=199 (`MAX_CHANNEL`); the array's
            // record 0 is unused.
            memory_channels: 199,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            // Per-channel scan-add (skip) flag, not named scan lists — flat
            // memory pool, same as the UV-5R.
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            // Global (non-channel) settings sourced from the CHIRP tdh8.py
            // driver's H3 branch (Basic, A/B VFO, FM broadcast, DTMF groups).
            // Keys match CHIRP's RadioSetting names so a future TD-H3 .img
            // exporter can map directly. The 25 FM-broadcast memory presets are
            // omitted (channel-like data, not a global setting). Defaults are
            // sensible factory-ish values (CHIRP reads them from the radio).
            non_channel_settings_schema: r##"[
                {"key": "section-general", "label": "General", "type": "section", "group": "General"},
                {"key": "save", "label": "Power Save", "type": "select", "options": ["Off", "1:1", "1:2", "1:3", "1:4", "1:8"]},
                {"key": "keyautolock", "label": "Auto Keypad Lock", "type": "boolean"},
                {"key": "onlychmode", "label": "Channel Mode Only", "type": "boolean"},
                {"key": "alarm", "label": "Alarm Mode", "type": "select", "options": ["On site", "Alarm"]},
                {"key": "section-fm-radio", "label": "FM Radio", "type": "section", "group": "General"},
                {"key": "fmroad", "label": "FM Radio Channel", "type": "select", "options": ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25"]},
                {"key": "section-display", "label": "Display", "type": "section", "group": "Display"},
                {"key": "ligcon", "label": "Backlight Timeout", "type": "select", "options": ["CONT", "5s", "10s", "15s", "30s"]},
                {"key": "brightness", "label": "Brightness", "type": "select", "options": ["1", "2", "3", "4", "5"]},
                {"key": "mdfa", "label": "Display Mode (A)", "type": "select", "options": ["Frequency", "Name"]},
                {"key": "mdfb", "label": "Display Mode (B)", "type": "select", "options": ["Frequency", "Name"]},
                {"key": "txled", "label": "Display LCD (TX)", "type": "boolean"},
                {"key": "rxled", "label": "Display LCD (RX)", "type": "boolean"},
                {"key": "breathled", "label": "Breathing LED", "type": "select", "options": ["Off", "5S", "10S", "15S", "30S"]},
                {"key": "lang", "label": "Language", "type": "select", "options": ["Chinese", "English"]},
                {"key": "ponmsg", "label": "Power-On Display", "type": "select", "options": ["Off", "Msg", "Icon"]},
                {"key": "poweron_msg.msg1", "label": "Power-On Message 1", "type": "text", "max_length": 16},
                {"key": "poweron_msg.msg2", "label": "Power-On Message 2", "type": "text", "max_length": 16},
                {"key": "poweron_msg.msg3", "label": "Power-On Message 3", "type": "text", "max_length": 16},
                {"key": "section-sounds", "label": "Sounds", "type": "section", "group": "Sounds"},
                {"key": "voiceprompt", "label": "Voice Prompt", "type": "boolean"},
                {"key": "btnvoice", "label": "Key Beep", "type": "boolean"},
                {"key": "rogerprompt", "label": "Roger Beep", "type": "select", "options": ["Off", "TONE1", "TONE2"]},
                {"key": "section-transmit-and-receive", "label": "Transmit & Receive", "type": "section", "group": "Transmit & Receive"},
                {"key": "squelch", "label": "Squelch Level", "type": "select", "options": ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]},
                {"key": "tot", "label": "Time-Out Timer", "type": "select", "options": ["Off", "30S", "60S", "90S", "120S", "150S", "180S", "210S"]},
                {"key": "dbrx", "label": "Dual Receive", "type": "boolean"},
                {"key": "pritx", "label": "Priority TX", "type": "select", "options": ["Edit", "Busy"]},
                {"key": "tonevoice", "label": "Repeater Tone Burst", "type": "select", "options": ["1000 Hz", "1450 Hz", "1750 Hz", "2100 Hz"]},
                {"key": "tailclean", "label": "QT/DQT Tail Elimination", "type": "boolean"},
                {"key": "micgain", "label": "Mic Gain", "type": "select", "options": ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]},
                {"key": "voxgain", "label": "VOX Gain", "type": "select", "options": ["Off", "1", "2", "3", "4", "5"]},
                {"key": "voxdelay", "label": "VOX Delay", "type": "select", "options": ["1.05s", "2.0s", "3.0s"]},
                {"key": "section-band-enables", "label": "Band Enables", "type": "section", "group": "Transmit & Receive"},
                {"key": "amband", "label": "AM Band Enable", "type": "boolean"},
                {"key": "tx220", "label": "TX 220 MHz Enable", "type": "boolean"},
                {"key": "tx350", "label": "TX 350 MHz Enable", "type": "boolean"},
                {"key": "tx500", "label": "TX 500 MHz Enable", "type": "boolean"},
                {"key": "section-memory-and-vfo", "label": "Memory & VFO", "type": "section", "group": "Memory & VFO"},
                {"key": "sync", "label": "A/B Sync", "type": "boolean"},
                {"key": "astep", "label": "Tuning Step (A)", "type": "select", "options": ["2.5", "5.0", "6.25", "10.0", "12.5", "25.0"]},
                {"key": "bstep", "label": "Tuning Step (B)", "type": "select", "options": ["2.5", "5.0", "6.25", "10.0", "12.5", "25.0"]},
                {"key": "section-vfo", "label": "VFO A / B", "type": "section", "group": "Memory & VFO"},
                {"key": "lowpower", "label": "VFO A Power", "type": "select", "options": ["Low", "Med", "High"]},
                {"key": "lowpowerb", "label": "VFO B Power", "type": "select", "options": ["Low", "Med", "High"]},
                {"key": "wide", "label": "VFO A Bandwidth", "type": "select", "options": ["Wide", "Narrow"]},
                {"key": "wideb", "label": "VFO B Bandwidth", "type": "select", "options": ["Wide", "Narrow"]},
                {"key": "bcl", "label": "VFO A Busy Lockout", "type": "boolean"},
                {"key": "bclb", "label": "VFO B Busy Lockout", "type": "boolean"},
                {"key": "specialqta", "label": "VFO A Special QT/DQT", "type": "boolean"},
                {"key": "specialqtb", "label": "VFO B Special QT/DQT", "type": "boolean"},
                {"key": "aworkmode", "label": "VFO A Work Mode", "type": "select", "options": ["VFO", "VFO+CH", "CH Mode"]},
                {"key": "bworkmode", "label": "VFO B Work Mode", "type": "select", "options": ["VFO", "VFO+CH", "CH Mode"]},
                {"key": "section-scan", "label": "Scan", "type": "section", "group": "Scan"},
                {"key": "scanmode", "label": "Scan Resume", "type": "select", "options": ["TO", "CO", "SE"]},
                {"key": "scanband", "label": "Scan Band", "type": "select", "options": ["All", "0.5M", "1.0M", "1.5M", "2.0M", "2.5M", "3.0M", "3.5M", "4.0M", "4.5M", "5.0M"]},
                {"key": "section-keys", "label": "Side Keys", "type": "section", "group": "Keys"},
                {"key": "ssidekey1", "label": "Lamp Key, Bottom Side Button (Short Press)", "type": "select", "options": ["None", "FM Radio", "Lamp", "Monitor", "TONE", "Alarm", "Weather"]},
                {"key": "lsidekey3", "label": "Lamp Key, Bottom Side Button (Long Press)", "type": "select", "options": ["None", "FM Radio", "Lamp", "Monitor", "TONE", "Alarm", "Weather"]},
                {"key": "section-dtmf", "label": "DTMF", "type": "section", "group": "DTMF & Signaling"},
                {"key": "dtmfst", "label": "DTMF Side Tone", "type": "boolean"},
                {"key": "dtmfdecode", "label": "DTMF Decode Enable", "type": "boolean"},
                {"key": "dtmfspeed", "label": "DTMF Speed", "type": "select", "options": ["80ms", "90ms", "100ms", "110ms", "120ms", "130ms", "140ms", "150ms"]},
                {"key": "dtmfautorst", "label": "DTMF Auto Reset Time", "type": "select", "options": ["Off", "5S", "10S", "15S"]},
                {"key": "dtmfdecoderesp", "label": "DTMF Decode Response", "type": "select", "options": ["NULL", "RING", "REPLY", "BOTH"]},
                {"key": "gcode", "label": "DTMF Group Code", "type": "select", "options": ["Off", "*", "#", "A", "B", "C", "D"]},
                {"key": "icode", "label": "DTMF ID Code", "type": "text", "max_length": 3},
                {"key": "scode", "label": "PTT ID Start Code (BOT)", "type": "text", "max_length": 15},
                {"key": "ecode", "label": "PTT ID End Code (EOT)", "type": "text", "max_length": 15},
                {"key": "section-dtmf-groups", "label": "DTMF Groups", "type": "section", "group": "DTMF & Signaling"},
                {"key": "group1", "label": "DTMF Group 1", "type": "text", "max_length": 15},
                {"key": "group2", "label": "DTMF Group 2", "type": "text", "max_length": 15},
                {"key": "group3", "label": "DTMF Group 3", "type": "text", "max_length": 15},
                {"key": "group4", "label": "DTMF Group 4", "type": "text", "max_length": 15},
                {"key": "group5", "label": "DTMF Group 5", "type": "text", "max_length": 15},
                {"key": "group6", "label": "DTMF Group 6", "type": "text", "max_length": 15},
                {"key": "group7", "label": "DTMF Group 7", "type": "text", "max_length": 15},
                {"key": "group8", "label": "DTMF Group 8", "type": "text", "max_length": 15},
                {"key": "section-remote-stun-kill", "label": "Remote Stun / Kill Codes", "type": "section", "group": "DTMF & Signaling"},
                {"key": "stuncode", "label": "Stun Code", "type": "text", "max_length": 15},
                {"key": "killcode", "label": "Kill Code", "type": "text", "max_length": 15}
            ]"##,
        },
        // --------------------------------------------------------
        // TIDRADIO TD-H3 Plus — on the TD-H8 family driver
        //    (`radios/tidradio_tdh3plus`). Bands are CHIRP's beta: transmit 136-174 and
        //    200-600 MHz (the radio's own TX 200/350/500 switches still apply), receive
        //    from 18 MHz with nothing at 174-200.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "TIDRADIO",
            model: "TD-H3 Plus",
            driver_key: Some("tidradio_tdh3plus"),
            programming_ui: Some("generic"),
            display_name: "TIDRADIO TD-H3 Plus",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 18.0,
            freq_max: 600.0,
            tx_bands: Some("[[136.0,174.0],[200.0,600.0]]"),
            rx_bands: Some("[[18.0,174.0],[200.0,600.0]]"),
            memory_channels: 199,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "chirp_csv",
            connection_type: "USB-C or Kenwood K1 (2-pin)",
            non_channel_settings_schema: TIDRADIO_TDH3PLUS_SCHEMA,
        },
        // --------------------------------------------------------
        // TIDRADIO TD-H8 — Experimental (#168), on the TD-H8 family driver
        //    (`radios/tidradio_tdh8`). CHIRP `TDH8`: 1st / 2nd generation, unrestricted (ident P31183). Transmits on all of its coverage; no air band.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "TIDRADIO",
            model: "TD-H8",
            driver_key: Some("tidradio_tdh8"),
            programming_ui: Some("generic"),
            display_name: "TIDRADIO TD-H8",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 136.0,
            freq_max: 521.0,
            tx_bands: Some("[[136.0,175.0],[400.0,521.0]]"),
            rx_bands: Some("[[136.0,175.0],[400.0,521.0]]"),
            memory_channels: 199,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: TDH8_FAMILY_TIDRADIO_TDH8_SCHEMA,
        },
        // --------------------------------------------------------
        // TIDRADIO TD-H8 HAM — Experimental (#168), on the TD-H8 family driver
        //    (`radios/tidradio_tdh8`). CHIRP `TDH8_HAM`: the HAM-locked 1st / 2nd generation (ident P31185). Transmits 144-149 / 420-451 MHz only; the rest of 136-174 / 400-521 is receive-only.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "TIDRADIO",
            model: "TD-H8 HAM",
            driver_key: Some("tidradio_tdh8ham"),
            programming_ui: Some("generic"),
            display_name: "TIDRADIO TD-H8 HAM",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 136.0,
            freq_max: 521.0,
            tx_bands: Some("[[144.0,149.0],[420.0,451.0]]"),
            rx_bands: Some("[[136.0,174.0],[400.0,521.0]]"),
            memory_channels: 199,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: TDH8_FAMILY_TIDRADIO_TDH8HAM_SCHEMA,
        },
        // --------------------------------------------------------
        // TIDRADIO TD-H8 3rd Gen — Experimental (#168), on the TD-H8 family driver
        //    (`radios/tidradio_tdh8`). CHIRP `TDH8_3rd_Gen`: the TD-H3's layout, unrestricted. Transmits 136-600 MHz; 18-136 MHz receive-only (air band AM).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "TIDRADIO",
            model: "TD-H8 3rd Gen",
            driver_key: Some("tidradio_tdh8g3"),
            programming_ui: Some("generic"),
            display_name: "TIDRADIO TD-H8 3rd Gen",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 18.0,
            freq_max: 600.0,
            tx_bands: Some("[[136.0,600.0]]"),
            rx_bands: Some("[[18.0,600.0]]"),
            memory_channels: 199,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: TDH8_FAMILY_TIDRADIO_TDH8_SCHEMA,
        },
        // --------------------------------------------------------
        // TIDRADIO TD-H8 3rd Gen HAM — Experimental (#168), on the TD-H8 family driver
        //    (`radios/tidradio_tdh8`). CHIRP `TDH8_3rd_Gen_HAM`: HAM-locked (ident P31185). Transmits 144-149 / 420-451 MHz; receives 18-136, 149.99-419.99 and 451-600 too. CHIRP leaves 136-144 out of the receiver, so it is out here.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "TIDRADIO",
            model: "TD-H8 3rd Gen HAM",
            driver_key: Some("tidradio_tdh8g3ham"),
            programming_ui: Some("generic"),
            display_name: "TIDRADIO TD-H8 3rd Gen HAM",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 18.0,
            freq_max: 600.0,
            tx_bands: Some("[[144.0,149.0],[420.0,451.0]]"),
            rx_bands: Some("[[18.0,136.0],[144.0,149.0],[149.99,419.99],[420.0,600.0]]"),
            memory_channels: 199,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: TDH8_FAMILY_TIDRADIO_TDH8_SCHEMA,
        },
        // --------------------------------------------------------
        // Radtel RT-730 — Experimental (#168), on the TD-H8 family driver
        //    (`radios/tidradio_tdh8`). CHIRP `RT730`: its own layout on the TD-H8 protocol. CHIRP transmits 136-630 MHz and receives from 10 MHz (retailers list a 144-148 / 420-450 TX build; not modelled).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Radtel",
            model: "RT-730",
            driver_key: Some("radtel_rt730"),
            programming_ui: Some("generic"),
            display_name: "Radtel RT-730",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 10.0,
            freq_max: 630.0,
            tx_bands: Some("[[136.0,630.0]]"),
            rx_bands: Some("[[10.0,630.0]]"),
            memory_channels: 199,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: TDH8_FAMILY_RADTEL_RT730_SCHEMA,
        },
        // --------------------------------------------------------
        // Radtel RT-900 — Experimental (#168), on the RT-900 family driver
        //    (`radios/radtel_rt900`): 999 memories, no zones.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Radtel",
            model: "RT-900",
            driver_key: Some("radtel_rt900"),
            programming_ui: Some("generic"),
            display_name: "Radtel RT-900",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: true,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: true,
            freq_min: 18.0,
            freq_max: 1000.0,
            // CHIRP's one 18-1000 MHz band, which Radtel's programmers accept too
            // (Tim, 2026-12-21), less FM broadcast (65-108) and the air band
            // (108-137): Radtel lists both as receive only, so a channel there is
            // programmed with no transmit frequency. The edges stop short because
            // a band includes its ends, and 1000 MHz does not fit the record.
            // Radtel's own band text is narrower (136-174, 200-260, 350-470).
            tx_bands: Some("[[18.0,64.9999],[137.0,999.9999]]"),
            rx_bands: Some("[[18.0,999.9999]]"),
            memory_channels: 999,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: RADTEL_RT900_SCHEMA,
        },
        // --------------------------------------------------------
        // Radtel RT-900 BT — Experimental (#168), on the RT-900 family driver
        //    (`radios/radtel_rt900`): 999 memories, no zones, Bluetooth.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Radtel",
            model: "RT-900 BT",
            driver_key: Some("radtel_rt900bt"),
            programming_ui: Some("generic"),
            display_name: "Radtel RT-900 BT",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: true,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: true,
            freq_min: 18.0,
            freq_max: 1000.0,
            tx_bands: Some("[[18.0,64.9999],[137.0,999.9999]]"),
            rx_bands: Some("[[18.0,999.9999]]"),
            memory_channels: 999,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: RADTEL_RT900BT_SCHEMA,
        },
        // --------------------------------------------------------
        // Radtel RT-910 — Experimental (#168), on the RT-900 family driver
        //    (`radios/radtel_rt900`): 960 memories in 15 zones of 64.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Radtel",
            model: "RT-910",
            driver_key: Some("radtel_rt910"),
            programming_ui: Some("generic"),
            display_name: "Radtel RT-910",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: true,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: true,
            freq_min: 18.0,
            freq_max: 1000.0,
            tx_bands: Some("[[18.0,64.9999],[137.0,999.9999]]"),
            rx_bands: Some("[[18.0,999.9999]]"),
            memory_channels: 960,
            zones_supported: true,
            max_zones: Some(15),
            channels_per_zone: Some(64),
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: RADTEL_RT910_SCHEMA,
        },
        // --------------------------------------------------------
        // Radtel RT-910 BT — Experimental (#168), on the RT-900 family driver
        //    (`radios/radtel_rt900`): 960 memories in 15 zones of 64, Bluetooth.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Radtel",
            model: "RT-910 BT",
            driver_key: Some("radtel_rt910bt"),
            programming_ui: Some("generic"),
            display_name: "Radtel RT-910 BT",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: true,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: true,
            freq_min: 18.0,
            freq_max: 1000.0,
            tx_bands: Some("[[18.0,64.9999],[137.0,999.9999]]"),
            rx_bands: Some("[[18.0,999.9999]]"),
            memory_channels: 960,
            zones_supported: true,
            max_zones: Some(15),
            channels_per_zone: Some(64),
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: RADTEL_RT910BT_SCHEMA,
        },
        // --------------------------------------------------------
        // Radtel RT-920 — Experimental (#168), on the RT-900 family driver
        //    (`radios/radtel_rt900`): 990 memories in 10 zones of 99, plus an AM / SSB receiver.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Radtel",
            model: "RT-920",
            driver_key: Some("radtel_rt920"),
            programming_ui: Some("generic"),
            display_name: "Radtel RT-920",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: true,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: true,
            freq_min: 18.0,
            freq_max: 1000.0,
            tx_bands: Some("[[18.0,64.9999],[137.0,999.9999]]"),
            rx_bands: Some("[[18.0,999.9999]]"),
            memory_channels: 990,
            zones_supported: true,
            max_zones: Some(10),
            channels_per_zone: Some(99),
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: RADTEL_RT920_SCHEMA,
        },
        // --------------------------------------------------------
        // Radioddity GS-10B — Experimental (#168), on the RT-900 family driver
        //    (`radios/radtel_rt900`): an RT-900 BT with 256 memories.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Radioddity",
            model: "GS-10B",
            driver_key: Some("radioddity_gs10b"),
            programming_ui: Some("generic"),
            display_name: "Radioddity GS-10B",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: true,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: true,
            freq_min: 18.0,
            freq_max: 1000.0,
            tx_bands: Some("[[18.0,64.9999],[137.0,999.9999]]"),
            rx_bands: Some("[[18.0,999.9999]]"),
            memory_channels: 256,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: RADIODDITY_GS10B_SCHEMA,
        },
        // --------------------------------------------------------
        // Bajeton BJ7800 — Experimental (#168), on the RT-900 family driver
        //    (`radios/radtel_rt900`): 960 memories in 15 zones of 64, plus an AM / SSB receiver.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Bajeton",
            model: "BJ7800",
            driver_key: Some("bajeton_bj7800"),
            programming_ui: Some("generic"),
            display_name: "Bajeton BJ7800",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: true,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: true,
            freq_min: 18.0,
            freq_max: 1000.0,
            tx_bands: Some("[[18.0,64.9999],[137.0,999.9999]]"),
            rx_bands: Some("[[18.0,999.9999]]"),
            memory_channels: 960,
            zones_supported: true,
            max_zones: Some(15),
            channels_per_zone: Some(64),
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            non_channel_settings_schema: BAJETON_BJ7800_SCHEMA,
        },
        // --------------------------------------------------------
        // 3. AnyTone AT-D890UV — DMR Tier I/II + analog FM dual-band
        //    HT, 4000 channels in up to 250 zones (160 ch/zone), 250
        //    scan lists, 16-char alpha tags. APRS (analog + DMR) TX/RX,
        //    GPS, Bluetooth, Air-band AM RX, USB-C. This is the FIRST
        //    real model to use the DMR-native `anytone_csv` exporter
        //    (already built + tested in commands/export.rs): it emits an
        //    Anytone CPS Channel CSV plus a Digital Contacts/TalkGroups
        //    CSV, so per-talkgroup color-code/timeslot/contact data
        //    survives the round-trip (unlike the analog chirp_csv path).
        //    NOTES/FOLLOW-UPS: (a) zones_supported is on, so channel
        //    lists map to zones (the list→zone foundation), but the
        //    anytone exporter does not yet emit a Zone column — channels
        //    still export, just not zone-segregated; a Zone CSV is the
        //    follow-up. (b) nxdn_capable is left false: retailers market
        //    it as "DMR/NXDN" but NXDN may require a firmware update and
        //    isn't part of the export pipeline — flip it on if wanted.
        //    (c) freq_max uses the US TX ceiling (480); non-US units TX
        //    to 520 and a 220-225 RX band exists on band 14.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "AnyTone",
            model: "AT-D890UV",
            driver_key: Some("anytone_atd890uv"),
            programming_ui: Some("anytone"),
            display_name: "AnyTone AT-D890UV",
            analog_capable: true,
            dmr_capable: true,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            // US TX span: 2 m (136-174) + 70 cm (400-480). RX is wider
            // (FM bcast 87.5-108, air 108-136); channels we program are
            // TX-capable, so the export band filter uses the TX range.
            freq_min: 136.0,
            freq_max: 480.0,
            tx_bands: None,
            rx_bands: None,
            memory_channels: 4000,
            zones_supported: true,
            max_zones: Some(250),
            // Manual: a zone holds max 160 analog and/or digital channels
            // (the 0x200 zone-list stride in the memory map is a fixed
            // allocation, only ~160×2 bytes of it are used).
            channels_per_zone: Some(160),
            scan_lists_supported: true,
            max_scan_lists: Some(250),
            banks_supported: false,
            max_name_length: 16,
            export_format: "anytone_csv",
            connection_type: "USB-C (CPS cable)",
            // Full General Settings block (0x03500000, 204 fields), GENERATED
            // from the dmr-tools d890uv v1.05 definition by
            // scratchpad/gen_anytone_settings.py — same source as the Rust
            // decode table (commands/anytone_settings_table.rs) so UI + decoder
            // can't drift. Read via the generic `read_radio_settings` command.
            non_channel_settings_schema: include_str!("anytone_settings_schema.json"),
        },
        // --------------------------------------------------------
        // 3b. AnyTone AT-D578UV — DMR Tier I/II + analog FM tri-band
        //     MOBILE (issue #47). Same clone protocol as the D890UV over
        //     its USB port, but the D868/D878-family memory map with D578
        //     overrides — see radios/anytone_atd578uv/. 4000 channels,
        //     250 zones of up to 250 channels, 250 scan lists of 50,
        //     16-char ASCII names, 10,000 contacts. APRS (FM + DMR), GPS,
        //     Bluetooth, cross-band repeat, air-band AM receive (a separate
        //     100-channel memory, not channel slots).
        //     Bands: the anchor radio's band byte is 0x0E, which qdmr maps to
        //     TX and RX on 136-174, 220-225 and 400-520 (an unlocked unit; a
        //     US-locked 0x12 unit transmits on less, and refuses the rest on
        //     its own). The 174-220 and 225-400 gaps are real, so a channel
        //     there is not programmable. UNVERIFIED until the step-7 band probe.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "AnyTone",
            model: "AT-D578UV",
            driver_key: Some("anytone_atd578uv"),
            programming_ui: Some("anytone"),
            display_name: "AnyTone AT-D578UV",
            analog_capable: true,
            dmr_capable: true,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 136.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[220.0,225.0],[400.0,520.0]]"),
            // 108-136 is the air band: AM receive only, in its own memory (the
            // PLUS model; others ignore it). Listed so the codeplug screens call
            // an air channel receive-only rather than out of range; the D578
            // planner routes AM there and skips anything else in that span.
            rx_bands: Some("[[108.0,136.0],[136.0,174.0],[220.0,225.0],[400.0,520.0]]"),
            memory_channels: 4000,
            zones_supported: true,
            max_zones: Some(250),
            channels_per_zone: Some(250),
            scan_lists_supported: true,
            max_scan_lists: Some(250),
            banks_supported: false,
            max_name_length: 16,
            export_format: "anytone_csv",
            connection_type: "USB (CPS cable)",
            // 264 of the 323 fields in the general, boot, APRS and extension
            // blocks, GENERATED with the Rust table from the dmr-tools d578uv
            // v1.21 descriptor (scratchpad/anytone_atd578uv/gen_d578_settings.py),
            // plus the radio's own DMR ID and name. The 59 withheld are melodies,
            // raw channel indices and one field the two sources disagree on.
            non_channel_settings_schema: include_str!("anytone_d578_settings_schema.json"),
        },
        // --------------------------------------------------------
        // 3c. AnyTone AT-D868UV — DMR Tier I/II + analog FM dual-band HT
        //     (issue #51). The D578's memory map — the D868 is the base of
        //     that family — so the D578's encoders and programmer serve it
        //     (radios/anytone_atd868uv/). 4000 channels, 250 zones of up to
        //     250, 250 scan lists of 50, 16-char ASCII names, 10,000
        //     contacts. No air band, no Bluetooth, no 220.
        //     Bands: the anchor radio's ident carries band code 0x00, which
        //     qdmr maps to TX and RX on 136-174 and 400-480 MHz (the CPS and
        //     the radio's own VFO scan limits agree: 136/174, 400/480). Other
        //     units ship with narrower codes (qdmr's 0x01-0x0C) and refuse
        //     the rest themselves. UNVERIFIED until the step-7 band probe.
        //     aprs_capable: DMR APRS — position reports over DMR to a DMR ID,
        //     no analog APRS and no TNC — the same call as the ID-52's D-PRS.
        //     Its block at 0x02501000 is in the schema (qdmr and dmr-tools
        //     agree, and the radio's data fills exactly its 34 bytes).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "AnyTone",
            model: "AT-D868UV",
            driver_key: Some("anytone_atd868uv"),
            programming_ui: Some("anytone"),
            display_name: "AnyTone AT-D868UV",
            analog_capable: true,
            dmr_capable: true,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 136.0,
            freq_max: 480.0,
            tx_bands: Some("[[136.0,174.0],[400.0,480.0]]"),
            rx_bands: Some("[[136.0,174.0],[400.0,480.0]]"),
            memory_channels: 4000,
            zones_supported: true,
            max_zones: Some(250),
            channels_per_zone: Some(250),
            scan_lists_supported: true,
            max_scan_lists: Some(250),
            banks_supported: false,
            max_name_length: 16,
            export_format: "anytone_csv",
            connection_type: "USB (CPS cable)",
            // 156 fields for 152 of the 197 controls the OEM CPS shows (DMR APRS
            // latitude/longitude are three bytes each), GENERATED with the Rust
            // table from the measurement sheet (scratchpad/anytone_atd868uv/
            // gen_d868_settings.py), plus the radio's own DMR ID and name. The
            // 45 withheld are listed in the table's header. The radio's Radio
            // Set menu has 45 items (fw 2.x; the 2017 manual's ~33 are fw 1.x).
            non_channel_settings_schema: include_str!("anytone_d868_settings_schema.json"),
        },
        // --------------------------------------------------------
        // 4. Yaesu FT5D — C4FM (System Fusion) + analog FM dual-band
        //    HT, 900 memories in 24 banks, 16-char alpha tags, 5 W.
        //    Covers the FT5DR (US/Asia/AU) and FT5DE (EU) variants;
        //    "FT5D" unhyphenated follows Yaesu's own documents and
        //    CHIRP's naming for the family (FT1D/FT2D/FT3D).
        //    Programmed via the microSD card (issue #32):
        //    `yaesu_ft5d_sd` patches the radio's own
        //    FT5D/BACKUP/BACKUP.dat in place, so this "export" writes
        //    a codeplug the radio restores directly — no cable. The
        //    settings come out of and go back into that same file, so
        //    the profile is populated too; see radios/yaesu_ft5d/.
        //    `programming_ui` is 'generic' because the generic dialog
        //    is what carries the "Write to SD card…" action: it drops
        //    the port picker and the cable buttons on its own once the
        //    driver reports no cable capability, and picks the media
        //    path up from `export_format` (lib/radioProgramming.ts).
        //    NOTES: (a) banks_supported is on (24 banks), so channel
        //    lists map to banks once a programming path exists; the
        //    FT5D has no zones and no scan lists. (b) tx_bands says
        //    what freq_min/freq_max cannot: the FT5D's two disjoint
        //    US TX bands, so a 155 MHz or 462 MHz channel is no
        //    longer mistaken for one the radio can talk on.
        //    freq_min/freq_max stay as the enclosing span for the UI
        //    and for anything that has not learned about tx_bands.
        //    (c) rx_bands is the receiver, which is enormous by
        //    comparison — GMRS, marine, NOAA, air, 220 and 900 all
        //    land inside it, so those channels are programmed
        //    receive-only instead of being dropped (issue #32).
        //    covers_220/900 stay false: they describe transmit.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FT5D",
            driver_key: Some("yaesu_ft5d"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FT5D",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: true,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[0.5,999.995]]"),
            memory_channels: 900,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 16,
            export_format: "yaesu_ft5d_sd",
            connection_type: "microSD or USB (SCU-19/39/57)",
            // 67 settings in 9 groups, GENERATED from CHIRP's ft1d.py by
            // scratchpad/ft5d/gen_ft5d_settings.py — the same parse that emits
            // the Rust decode table (radios/yaesu_ft5d/ft5d_settings_table.rs),
            // so the form and the decoder cannot drift. Read out of and written
            // back into the microSD backup, not over a cable.
            non_channel_settings_schema: FT5D_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // 4a. Yaesu FT-1D / FT2D / FT3D — the FT5D's siblings, Experimental
        //    (#168): built from CHIRP's ft1d.py / ft2d.py and Yaesu's own
        //    ADMS-6 / ADMS-8 / ADMS-11 programmers, decompiled; nobody here
        //    owns one. Programmed exactly as the FT5D is — patch the radio's
        //    own <MODEL>/BACKUP/BACKUP.dat on its microSD card — so the same
        //    900 memories, 24 banks and 16-character names. Only microSD:
        //    the cable clone (SCU-19) is not implemented for any of them.
        //    rx_bands are the US manuals' A-band receiver (FT2DR EH060M203,
        //    FT1DR EH044M204 specifications): 0.5–774 MHz and 803–999 MHz,
        //    cellular blocked. tx_bands the US 2 m / 70 cm.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FT-1D",
            driver_key: Some("yaesu_ft1d"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FT-1D",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: true,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[0.51,773.995],[803.0,823.995],[850.0,868.995],[895.0,914.995],[944.0,959.995],[989.0,999.995]]"),
            memory_channels: 900,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 16,
            export_format: "yaesu_ft1d_sd",
            connection_type: "microSD",
            // 64 settings: the FT5D's 67 less the APRS vibrate trio.
            non_channel_settings_schema: FT1D_SETTINGS_SCHEMA,
        },
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FT2D",
            driver_key: Some("yaesu_ft2d"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FT2D",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: true,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[0.51,773.995],[803.0,823.995],[850.0,868.995],[895.0,914.995],[944.0,959.995],[989.0,999.995]]"),
            memory_channels: 900,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 16,
            export_format: "yaesu_ft2d_sd",
            connection_type: "microSD",
            // The FT5D's 67 settings — CHIRP's FT2D settings code is the same.
            non_channel_settings_schema: FT2D_SETTINGS_SCHEMA,
        },
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FT3D",
            driver_key: Some("yaesu_ft3d"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FT3D",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: true,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[0.51,773.995],[803.0,823.995],[850.0,868.995],[895.0,914.995],[944.0,959.995],[989.0,999.995]]"),
            memory_channels: 900,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 16,
            export_format: "yaesu_ft3d_sd",
            connection_type: "microSD",
            // The FT5D's 67 settings less LCD contrast, which the FT3D lacks.
            non_channel_settings_schema: FT3D_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // 5. Icom ID-52 — D-STAR + analog FM dual-band HT, 1000
        //    memories in 100 groups, 16-char names, 5 W.
        //    Covers the ID-52A (US) and ID-52E (EU); the TX bands
        //    below are the A's.
        //    Programmed from its own microSD card (issue #38):
        //    `icom_id52_icf` patches the `.icf` the radio writes with
        //    SET > SD Card > Save Setting, and the radio reads that
        //    same file back with Load Setting > ALL — which restores
        //    memories AND every MENU setting in one operation, so the
        //    codeplug and the radio profile travel together in one
        //    file. Picking a `.csv` instead writes the Memory CH
        //    export (memories only); see radios/icom_id52/.
        //    NOTES: (a) the ID-52's "groups" are banks, not zones:
        //    exactly one per memory, stored in the memory itself, so
        //    a channel in two lists lands in the first. (b) tx_bands
        //    carries the two ham bands; rx_bands is the A band's real
        //    coverage from Icom's own specification — 108–174 and
        //    225–479 MHz — so air band, marine, NOAA and GMRS are
        //    programmed receive-only, and anything outside is
        //    excluded. ⚠ THE GAPS ARE NOT COSMETIC. This started as
        //    one span, 0.495–1310.995, on the reasoning that an
        //    unusable receive-only memory was harmless. It is not:
        //    Tim's radio was programmed with three 220 MHz repeaters
        //    and showed those three memories as EMPTY SLOTS, having
        //    silently refused frequencies it cannot tune, while the
        //    app reported them as written. A frequency this radio
        //    does not cover has to be excluded here, where the
        //    operator is told why. (c) covers_220 / covers_900 stay
        //    false, and now they are true of the receiver too: the
        //    ID-52A has no 220 and no 800–1300 coverage at all.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Icom",
            model: "ID-52",
            driver_key: Some("icom_id52"),
            programming_ui: Some("generic"),
            display_name: "Icom ID-52",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: true,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[108.0,174.0],[225.0,479.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 16,
            export_format: "icom_id52_icf",
            connection_type: "microSD or USB (SD Card Mode)",
            // 160 settings in 12 sections, GENERATED from the measurement sheet
            // by scratchpad/id52/gen_id52_table.py — the same parse that emits
            // the Rust decode table (radios/icom_id52/id52_settings_table.rs),
            // so the form and the decoder cannot drift. Every offset in it was
            // measured by diffing two real `.icf` saves; none is inferred from
            // another radio's driver.
            non_channel_settings_schema: ID52_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Icom ID-51 Plus (and 50th Anniversary) — D-STAR + analog
        //    FM dual-band HT, 500 memories in 26 named banks, 16-char
        //    names, 5 W. Issue #50. Programmed from its own microSD
        //    card, the ID-52's arrangement: `icom_id51_icf` builds a
        //    new `.icf` from the newest one the radio saved with
        //    MENU > SD Card > Save Setting, and the radio loads it with
        //    Load Setting > ALL — memories, banks and every MENU
        //    setting in one operation. See radios/icom_id51/.
        //    NOTES: (a) tx_bands are the USA version's (Advanced
        //    Manual p. 19-1: TX 144-148 / 430-450); rx_bands the A/B
        //    bands' coverage, 108-174 and 380-479 — the BC radio is a
        //    separate receiver with its own memories, not a memory
        //    band. Anything outside is excluded here and refused by
        //    the build. (b) banks, one per memory, A-Z, 100 each.
        //    (c) aprs_capable: D-PRS position beaconing; all 8 D-PRS
        //    menu items are in the schema.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Icom",
            model: "ID-51 Plus",
            driver_key: Some("icom_id51"),
            programming_ui: Some("generic"),
            display_name: "Icom ID-51 Plus",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: true,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[108.0,174.0],[380.0,479.0]]"),
            memory_channels: 500,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 16,
            export_format: "icom_id51_icf",
            connection_type: "microSD",
            // 241 settings + the manual position, GENERATED with the Rust table
            // by scratchpad/icom_id51/gen_table.py from CS-51PLUS measurements.
            non_channel_settings_schema: ID51_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // 6. Kenwood TH-D75 — D-STAR + analog FM TRI-band HT, 1000
        //    memories in 30 groups, 16-char names, 5 W. The A model
        //    (US); the E's TX bands differ.
        //    Programmed from its own microSD card (issue #40):
        //    `kenwood_thd75_sd` patches the `.d75` the radio writes
        //    with Menu > Configuration > SD Card > Save Setting, and
        //    the radio reads it back with Load Setting. The card
        //    mounts over USB-C, so it never has to come out. See
        //    radios/kenwood_thd75/.
        //    NOTES: (a) covers_220 is TRUE, a first for this app —
        //    the 224 MHz repeaters that came back as EMPTY SLOTS on
        //    the ID-52 are a band this radio genuinely TRANSMITS on,
        //    and tx_bands carries all three. (b) rx_bands is Band B's
        //    continuous 0.1-524 MHz from Kenwood's own TH-D75A
        //    specification, so HF, FM broadcast, air, marine, NOAA
        //    and GMRS are all programmed receive-only. Band A is
        //    narrower (136-174 / 216-260 / 410-470), but that
        //    asymmetry is carried in the memory itself: the driver
        //    writes the band code the radio uses to file a memory as
        //    Band-A-or-Band-B, so an out-of-Band-A frequency is a
        //    memory the radio tunes on B rather than one it silently
        //    drops. ⚠ That mechanism is measured off the radio's own
        //    saves but NOT yet confirmed by loading a file into a
        //    radio — Phase 4 of scratchpad/thd75/PLAN.md programs a
        //    boundary channel deliberately, and if the radio drops
        //    it, rx_bands narrows to Band A's ranges.
        //    (c) the D75's "groups" are banks, not zones: exactly one
        //    per memory, stored in the memory itself, so a channel in
        //    two lists lands in the first. It has program-scan L/U
        //    limit pairs rather than named scan lists.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Kenwood",
            model: "TH-D75",
            driver_key: Some("kenwood_thd75"),
            programming_ui: Some("generic"),
            display_name: "Kenwood TH-D75",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: true,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[222.0,225.0],[430.0,450.0]]"),
            rx_bands: Some("[[0.1,524.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 16,
            export_format: "kenwood_thd75_sd",
            connection_type: "microSD or USB-C (SD card mode)",
            // Filled in Phase 3. The MENU offsets are the one genuinely
            // unpublished part of this format (CHIRP's D74 driver has no
            // settings support at all), so all 185 were measured through the
            // RT Systems bridge and generated into `thd75_settings_schema.json`
            // alongside the Rust decode table, the way the FT5D's and the
            // ID-52's are.
            non_channel_settings_schema: THD75_SETTINGS_SCHEMA,
        },
        // 6a. The same radio running OpenD74 — EXPERIMENTAL. The stock row
        //     with DMR and Fusion on. NXDN and P25 stay off: the channel
        //     library has no talkgroup for them, so they are programmed as
        //     D-STAR channels with the target in Your Callsign. See
        //     radios/kenwood_thd75_opend74/.
        ModelSeed {
            manufacturer: "Kenwood",
            model: "TH-D75 (OpenD74)",
            driver_key: Some("kenwood_thd75_opend74"),
            programming_ui: Some("generic"),
            display_name: "Kenwood TH-D75 (OpenD74)",
            analog_capable: true,
            dmr_capable: true,
            dstar_capable: true,
            ysf_capable: true,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[222.0,225.0],[430.0,450.0]]"),
            rx_bands: Some("[[0.1,524.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 16,
            export_format: "kenwood_thd75_opend74_sd",
            connection_type: "USB-C or microSD",
            non_channel_settings_schema: THD75_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // 7. Kenwood TH-D72 — analog FM dual-band HT with APRS and a
        //    built-in GPS and TNC, 1000 memories in 10 groups,
        //    8-char names, 5 W. A 2010 radio: no D-STAR, no DMR, no
        //    C4FM. The A model (US); the E and K differ, and a radio
        //    whose TX has been hardware-extended differs again.
        //    Programmed over a CABLE (issue #55) — the built-in
        //    mini-USB port, cloning a flat 64 KiB image, which is the
        //    UV-5R/TD-H3 modality rather than the microSD patching
        //    the TH-D75 above uses. See radios/kenwood_thd72/.
        //    NOTES:
        //    (a) rx_bands has a REAL GAP and it matters. 118-174 and
        //    320-524, with nothing between: this radio cannot hear
        //    220 MHz at all, where the TH-D75 directly above it
        //    TRANSMITS there. Three sources agree — CHIRP's
        //    valid_bands, the union of the radio's own programmable-
        //    VFO table read out of a factory-reset image, and the
        //    manual naming the 118/144/300/430-440 bands. A 224 MHz
        //    repeater must be excluded here, not handed to the
        //    encoder: see the test below.
        //    (b) the D72's "groups" are POSITIONAL, not a flag —
        //    group n is memories n*100..n*100+99 and only the ten
        //    group NAMES are stored. So banks_supported is true, but
        //    a channel list of more than 100 channels cannot be one
        //    group, and a channel in two lists lands in the first.
        //    (c) program-scan L/U limit pairs, not named scan lists,
        //    so scan_lists_supported is false — same as the D75.
        //    (d) ★ tx_bands is MEASURED, not assumed. Phase 1 asked
        //    the radio itself on 2026-08-26: `TY` answered A,M,B,1 —
        //    a stock TH-D72A whose TX is NOT hardware-extended — so
        //    144-148 / 430-450 is this radio's own allocation. `FV 0`
        //    reports firmware 1.08. An E/K or a TX-modified radio
        //    answers TY differently and would need its own row; such
        //    a radio is under-served by this one, which is the safe
        //    direction.
        //    (e) settings are the radio's own 19 MU menu parameters,
        //    read and written over the ASCII command rather than
        //    through the clone image: MU covers all 19 where CHIRP
        //    names offsets for only 6, and the two agree on all six
        //    they share. p2 contrast is deliberately NOT in the
        //    schema — the manual, CHIRP and LA3QMA give three
        //    different ranges for it and the radio has not settled
        //    which. See radios/kenwood_thd72/settings.rs.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Kenwood",
            model: "TH-D72",
            driver_key: Some("kenwood_thd72"),
            programming_ui: Some("generic"),
            display_name: "Kenwood TH-D72",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[118.0,174.0],[320.0,524.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 8,
            // chirp_csv, like the UV-5R and TD-H3 above: an analog radio
            // programmed over a cable, with no file workflow of its own. The
            // .mc4 the container can write is a measuring convenience, not a
            // format any user is asked to hand around.
            export_format: "chirp_csv",
            connection_type: "USB cable (built-in mini-USB)",
            non_channel_settings_schema: THD72_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // 8. Kenwood TM-D710A — analog FM dual-band MOBILE with APRS
        //    and a built-in TNC, 1000 memories, 8-char names, 50 W.
        //    The non-G A model; the G and the E differ. Programmed in
        //    LIVE MODE (issue #113) — one ASCII `ME` command per
        //    memory over the operation panel's COM port, which is a
        //    fourth modality here: no clone image, no card file, and
        //    a write that is NOT atomic. See radios/kenwood_tmd710/.
        //    NOTES:
        //    (a) ★ rx_bands is MEASURED, not read out of a manual.
        //    The radio refuses an `ME` line it cannot hold, so
        //    coverage is an accept/refuse question: `d710_rx_band_sweep`
        //    wrote 1350 frequencies at 1 MHz and bisected both edges
        //    to 5 kHz. The answer is ONE contiguous span,
        //    118.000-523.995, with no interior gap at 1 MHz
        //    resolution. That matters twice over — the manual on hand
        //    covers the D710**G** and lists an 800-1300 MHz group
        //    this radio does not accept at all, and a band table
        //    copied from it would have promised memories that cannot
        //    exist.
        //    (b) ⚠ tx_bands is NOT measured and must not be: the only
        //    way to ask this radio what it will transmit on is to key
        //    it. 144-148 / 430-450 is the K-type allocation, and `TY`
        //    answered `K,0,3,1,0` on Tim's. A TX-modified radio is
        //    under-served by this row, which is the safe direction.
        //    (c) covers_220 is TRUE where the TH-D72 above is false.
        //    This radio genuinely hears 220 — Tim's own memory 005 is
        //    a 224.840 repeater — so a 220 channel must land as
        //    RECEIVE-ONLY rather than be dropped. See the test below.
        //    (d) banks_supported is FALSE. The radio has ten memory
        //    groups (Menu 203, Memory Group Link) and they are almost
        //    certainly the D72's positional hundreds, but "almost
        //    certainly" is an inference from a sibling radio and this
        //    project has a rule about those. A flat 1000-slot pool is
        //    what the encoder actually writes today.
        //    (e) max_name_length 8 is measured on the wire, not read
        //    off Menu 200: a ninth character comes back SILENTLY
        //    TRUNCATED rather than refused.
        //    (f) ★ settings are the radio's own 42 `MU` menu
        //    parameters, and every RANGE in them was measured on the
        //    radio rather than read off a sheet: the TM-D710 answers
        //    an out-of-range menu value with `?`, so a sweep gives the
        //    exact size of each enum. That caught five errors in the
        //    published table, two of which would have shipped wrong
        //    values — the beep and voice volumes are 7 levels, not 8,
        //    so the display is the stored value PLUS ONE. 35 of the 42
        //    are exposed; the six PF-key assignments and p25 have
        //    measured ranges and undetermined meanings and are left
        //    out rather than guessed.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Kenwood",
            model: "TM-D710",
            driver_key: Some("kenwood_tmd710"),
            programming_ui: Some("generic"),
            display_name: "Kenwood TM-D710",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[118.0,523.995]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "chirp_csv",
            connection_type: "Serial cable (COM port, rear of the operation panel)",
            non_channel_settings_schema: TMD710_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // 8a. Kenwood TM-D710G and TM-V71 — EXPERIMENTAL (#168), the
        //    TM-D710's siblings over the same live commands. Nobody
        //    here owns either. tx_bands is the K type's allocation.
        //    rx_bands is the TM-D710's measured span: both manuals add
        //    800-1300 MHz on band B, which the `ME` command cannot
        //    select, so a memory there would be refused. The V71 has
        //    no APRS and keeps six uppercase characters of a name.
        //    See docs/radios/kenwood-tmd710g-tmv71.md.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Kenwood",
            model: "TM-D710G",
            driver_key: Some("kenwood_tmd710g"),
            programming_ui: Some("generic"),
            display_name: "Kenwood TM-D710G",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[118.0,523.995]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "chirp_csv",
            connection_type: "Serial cable (PC port, rear of the TX/RX unit)",
            non_channel_settings_schema: TMD710G_SETTINGS_SCHEMA,
        },
        ModelSeed {
            manufacturer: "Kenwood",
            model: "TM-V71",
            driver_key: Some("kenwood_tmv71"),
            programming_ui: Some("generic"),
            display_name: "Kenwood TM-V71",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[118.0,523.995]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 6,
            export_format: "chirp_csv",
            connection_type: "Serial cable (PC port, rear of the radio)",
            non_channel_settings_schema: TMV71_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // 9. Icom ID-5100 — D-STAR + analog FM dual-band MOBILE, 1000
        //    memories in 26 named banks (A-Z), 16-char names, 50 W,
        //    built-in GPS and D-PRS. The A model (USA). Programmed over
        //    the data cable by Icom's clone protocol (issue #49): the
        //    whole image is read, patched, and written back. See
        //    radios/icom_id5100/.
        //    NOTES:
        //    (a) tx_bands / rx_bands are the manual's USA specification
        //    (TX 144-148 / 430-450, RX 118-174 / 375-550). NOT yet
        //    measured — the hardware ladder's band probe does that. The
        //    174-375 gap is real: the receiver has no coverage there,
        //    and a channel inside it would be a silently empty memory.
        //    (b) aprs_capable is TRUE for D-PRS, the radio's APRS over
        //    D-STAR, and the schema carries the D-PRS menus (Position,
        //    Object, Item, Weather) — which
        //    `an_aprs_radio_offers_at_least_one_aprs_setting` requires.
        //    (c) banks are named and a memory is in at most one, so a
        //    channel in two lists lands in the first list's bank.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Icom",
            model: "ID-5100",
            driver_key: Some("icom_id5100"),
            programming_ui: Some("generic"),
            display_name: "Icom ID-5100",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: true,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[118.0,174.0],[375.0,550.0]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: true,
            max_name_length: 16,
            export_format: "chirp_csv",
            connection_type: "Data cable (OPC-2218LU or equivalent)",
            non_channel_settings_schema: ID5100_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // 10. TYT MD-380 — DMR Tier II + analog FM UHF handheld, 1000
        //     channels in up to 250 zones of 16, 1000 contacts, 250 scan
        //     lists of 31, 16-char names. No serial port: the radio itself
        //     enumerates as an STM32 DFU device and the 256 KiB codeplug
        //     moves over USB (issue #42). See radios/tyt_md380/.
        //     NOTES:
        //     (a) UHF only. The model is sold in four bands (136-174,
        //     350-400, 400-480, 450-520) with one memory layout; this row is
        //     the 400-480 unit Tim owns, and the radio REPORTS its band in
        //     its ident (measured s136), which the driver checks.
        //     (b) tx_bands = rx_bands = 400-480 from the ident. Band probe
        //     (s136): 400.000 and 480.000 display and select, 446.000
        //     transmits — and 399.990, 480.010 and 146.520 ALSO display, and
        //     PTT lights the TX LED even at 146.520: the radio validates
        //     nothing, so this filter is the only guard. A 2 m test channel
        //     (145.115/144.515, T100) did NOT bring up the repeater, so 2 m
        //     channels are dropped for this model, not programmed RX-only.
        //     (c) 59 settings — General Settings, the four side-key slots and
        //     the menu switches — from editcp's field map; the passwords are
        //     left out on purpose (see radios/tyt_md380/settings.rs).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "TYT",
            model: "MD-380",
            driver_key: Some("tyt_md380"),
            programming_ui: Some("generic"),
            display_name: "TYT MD-380",
            analog_capable: true,
            dmr_capable: true,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: false,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 400.0,
            freq_max: 480.0,
            tx_bands: Some("[[400.0,480.0]]"),
            rx_bands: Some("[[400.0,480.0]]"),
            memory_channels: 1000,
            zones_supported: true,
            max_zones: Some(250),
            channels_per_zone: Some(16),
            scan_lists_supported: true,
            max_scan_lists: Some(250),
            banks_supported: false,
            max_name_length: 16,
            export_format: "chirp_csv",
            connection_type: "USB programming cable (no driver needed on macOS)",
            non_channel_settings_schema: MD380_SETTINGS_SCHEMA,
        },
        // --------------------------------------------------------
        // Yaesu FTM-300DR (#48) — C4FM + analog FM dual-band mobile,
        //    999 memories (plus 50 PMS pairs and 5 Home channels the
        //    writer leaves alone), 16-character tags, 50 W.
        //    Programmed from its own microSD card, like the FT5D:
        //    `yaesu_ftm300_sd` patches the radio's own
        //    FTM300D/BACKUP/CLNFTM300D.dat in place, and READ FROM SD
        //    → ALL loads it back; see radios/yaesu_ftm300/.
        //    NOTES: (a) no banks and no scan lists, so channel lists flatten.
        //    Its one user group, M-GRP, is a per-memory flag chosen channel by
        //    channel on the codeplug page (codeplug_memory_group, 0020). (b) tx_bands is
        //    the DR's US 144–148 / 430–450; the DE is 144–146 /
        //    430–440. (c) rx_bands is the manual's coverage with the US
        //    cellular blocks (824–849, 869–894 MHz) cut out — CHIRP's
        //    edges, unverified until the ladder's band probe; a
        //    frequency outside it would be an empty slot on the radio.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FTM-300DR",
            driver_key: Some("yaesu_ftm300"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FTM-300DR",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: true,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[108.0,824.0],[849.0,869.0],[894.0,999.99]]"),
            memory_channels: 999,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 16,
            export_format: "yaesu_ftm300_sd",
            connection_type: "microSD",
            // GENERATED by scratchpad/ftm300/rts/gen_settings.py — the same spec
            // emits radios/yaesu_ftm300/ftm300_settings_table.rs, so the form and
            // the decoder cannot drift. Read out of and written back into the
            // microSD backup, not over a cable.
            non_channel_settings_schema: include_str!("ftm300_settings_schema.json"),
        },
        // --------------------------------------------------------
        // Yaesu FTM-510DR (#151) — the FTM-300's successor family (FTM-500/510):
        //    C4FM + analog FM dual-band mobile, 999 memories (plus 50 PMS
        //    pairs and the VFO / Home records the writer leaves alone),
        //    16-character tags, 55 W on 2 m / 50 W on 70 cm.
        //    Programmed from its own microSD card: `yaesu_ftm510_sd` patches
        //    FTM510D/BACKUP/CLNFTM510D.dat (magic AH089$, the FTM-300's layout)
        //    in place, and Setup Menu 107 BACKUP → READ FROM SD → ALL loads it
        //    back; see radios/yaesu_ftm510/.
        //    NOTES: (a) no banks or scan lists, so channel lists flatten; its one
        //    user group, M-GRP (#158), is a per-memory flag chosen channel by
        //    channel on the codeplug page, as on the FTM-300 (PMG is a different,
        //    radio-side 5-channel monitor and is left alone). (b)
        //    tx_bands is the DR's US 144–148 / 430–450; the DE is 144–146 /
        //    430–440. (c) rx_bands is the Operating Manual's continuous
        //    108–550 MHz — hardware-proven: the ladder's band probe landed all
        //    11 edges and boundaries (2026-11-03).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FTM-510DR",
            driver_key: Some("yaesu_ftm510"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FTM-510DR",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: true,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[108.0,550.0]]"),
            memory_channels: 999,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 16,
            export_format: "yaesu_ftm510_sd",
            connection_type: "microSD",
            // GENERATED by scratchpad/yaesu_ftm510/adms/gen_settings.py — the same
            // spec emits radios/yaesu_ftm510/ftm510_settings_table.rs, so the form
            // and the decoder cannot drift. Read out of and written back into the
            // microSD backup, not over a cable.
            non_channel_settings_schema: include_str!("ftm510_settings_schema.json"),
        },
        // --------------------------------------------------------
        // Yaesu FTM-400DR / FTM-400XDR (#52) — C4FM + analog FM dual-band
        //    mobile, 500 memories per band (Band A and Band B, plus 9 PMS
        //    pairs each), 8-character tags, 50/20/5 W.
        //    Programmed from its own microSD card: `yaesu_ftm400_sd` patches
        //    FTM400D/BACKUP/CLONE/CLNFTM400D.dat (magic AH034$; ADMS-7's own
        //    layout, not the FTM-300's) in place, and SD CARD → BACKUP → Read
        //    from SD → ALL loads it back; see radios/yaesu_ftm400/.
        //    NOTES: (a) the same channel list is written to both bands — what
        //    Tim's own backup holds — so memory_channels is one band's 500. No
        //    banks, zones or scan lists. (b) tx_bands is the US 144–148 /
        //    430–450 (the file's market pattern 11). (c) rx_bands is the
        //    manual's 108–999.99 MHz with the US cellular blocks cut out, as
        //    for the FTM-300 — hardware-proven: all 19 band-probe points landed on
        //    both bands, cellular-gap edges included (2026-11-20). A band at RX
        //    COVERAGE NORMAL shows only 137–480 MHz, so the writer sets WIDE when
        //    needed. (d)
        //    260 set-up menu settings, every option the bytes Yaesu's ADMS-7
        //    1.0.0.2 wrote for it (radios/yaesu_ftm400/settings.rs).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FTM-400",
            driver_key: Some("yaesu_ftm400"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FTM-400DR / XDR",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: true,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: true,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 144.0,
            freq_max: 450.0,
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[108.0,824.0],[849.0,869.0],[894.0,999.99]]"),
            memory_channels: 500,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 8,
            export_format: "yaesu_ftm400_sd",
            connection_type: "microSD",
            // GENERATED by scratchpad/yaesu_ftm400/adms/gen_settings.py from ADMS-7's own
            // encoder run headless — the same spec emits radios/yaesu_ftm400/
            // ftm400_settings_table.rs, so the form and the decoder cannot drift.
            non_channel_settings_schema: include_str!("ftm400_settings_schema.json"),
        },
        // --------------------------------------------------------
        // Yaesu FT-857D and FT-897 (#145) — HF/50/144/430 all-mode mobiles,
        //    200 memories, 8-char tags. One driver for both: CHIRP drives them
        //    from a single class, and the FT-897's own clone images matched it.
        //    NOTES: (a) the clone is started from the radio's front panel ([C]
        //    SEND / [A] RCV); the dialog walks the operator through it. (b)
        //    rx_bands is the Operating Manual's spec, gaps and all: 0.1-56,
        //    76-108, 118-164, 420-470 (CHIRP's table starts the air band at
        //    108). (c) tx_bands are the US amateur allocations the manual's
        //    "amateur bands only" means. 60 m is left out: the US radio
        //    transmits there on its five fixed channels, which the app does not
        //    write. 70 cm is 430-450, the band Yaesu's US spec names. (d) No
        //    per-memory power — RF POWER SET is per band, a setting. (e) MEM
        //    GROUP divides the 200 memories by position only, so channel lists
        //    flatten. (f) ⚠ The FT-857D on hand has a dead CAT TXD, so every
        //    measurement behind this came off the FT-897.
        // --------------------------------------------------------
        ft8x7_seed("FT-857D", "Yaesu FT-857D"),
        ft8x7_seed("FT-897D", "Yaesu FT-897 / FT-897D"),
        // --------------------------------------------------------
        // Yaesu FT-891 (#53) — HF/50 MHz all-mode, programmed over live CAT
        //    through the radio's own USB port (no clone mode, no card). NOTES:
        //    (a) 99 regular memories; PMS edges and the 60 m channels are not
        //    channels. (b) RX is general coverage 0.03-56 MHz — the CAT book's FA
        //    range — one honest span. (c) tx_bands are the US amateur bands; 60 m
        //    is left out (fixed channels the app does not write). (d) Tags are 12
        //    characters. (e) No per-memory power — 16-01…16-06 are per band and
        //    mode. (f) One repeater offset per band (09-04 / 09-05).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FT-891",
            driver_key: Some("yaesu_ft891"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FT-891",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: true,
            // 6 m: the app's band flags call 30-174 MHz "VHF", so `false` here
            // dropped every 50 MHz channel (caught by real_dump.rs).
            covers_vhf: true,
            covers_uhf: false,
            covers_220: false,
            covers_900: false,
            freq_min: 1.8,
            freq_max: 54.0,
            tx_bands: Some(
                "[[1.8,2.0],[3.5,4.0],[7.0,7.3],[10.1,10.15],[14.0,14.35],[18.068,18.168],\
                 [21.0,21.45],[24.89,24.99],[28.0,29.7],[50.0,54.0]]",
            ),
            rx_bands: Some("[[0.03,56.0]]"),
            memory_channels: 99,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 12,
            export_format: "chirp_csv",
            connection_type: "USB cable to the radio's rear USB jack (Enhanced COM port)",
            // GENERATED by scratchpad/yaesu_ft891/settings/gen_settings.py — the
            // same run writes radios/yaesu_ft891/ft891_settings_table.rs. 151 of
            // 159 menus, each set, read back and restored on the radio.
            non_channel_settings_schema: include_str!("ft891_settings_schema.json"),
        },
        // --------------------------------------------------------
        // 11. Quansheng UV-K5 (#44) — analog FM/NFM/AM dual-band HT, cable
        //     clone of an 8 KB EEPROM. STOCK firmware only (2.01.x): the
        //     driver refuses to back up or write egzumer or other custom
        //     builds, whose memory layout differs. Map from CHIRP's uvk5.py,
        //     anchored on Tim's radio (docs/radios/quansheng-uvk5-findings.md).
        //
        //     Bands (ladder 4, 2026-11-29):
        //     - RX 50-76 + 108-600: a memory at 50.000, 75.995, 108.000 AM,
        //       136.000, 173.995, 223.500, 350.000, 400.000, 469.995 and
        //       599.995 each loaded exactly as written. 76-108 is the FM
        //       broadcast receiver, not a memory — refused, not stored empty.
        //     - TX 136-174 / 400-470 is the stock SPEC: the edges were not
        //       keyed (not ham frequencies). A receive-only 223.500 memory
        //       refused the PTT while a 146.520 control keyed.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Quansheng",
            model: "UV-K5",
            driver_key: Some("quansheng_uvk5"),
            programming_ui: Some("generic"),
            display_name: "Quansheng UV-K5",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 50.0,
            freq_max: 600.0,
            tx_bands: Some("[[136.0,174.0],[400.0,470.0]]"),
            rx_bands: Some("[[50.0,76.0],[108.0,600.0]]"),
            memory_channels: 200,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            // Two fixed scan lists, chosen per memory by two attribute bits —
            // not named lists of arbitrary length. The encoder puts every
            // programmed memory in both, as the radio's factory memories are.
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 10,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            // GENERATED by scripts/quansheng_uvk5/gen_settings.py from
            // docs/radios/quansheng-uvk5-settings.md (the same run writes
            // uvk5_settings_table.rs): all 30
            // global menus + programmer-only settings + 20 FM presets.
            non_channel_settings_schema: include_str!("uvk5_settings_schema.json"),
        },
        // --------------------------------------------------------
        // 12. Quansheng UV-K5 running egzumer custom firmware v0.22 — the
        //     same radio, cable and protocol as the stock row above, a model
        //     of its own (Tim, 2026-11-30) because the memory and settings
        //     layouts differ. Built from egzumer's own v0.22 source and
        //     CHIRP's uvk5_egzumer.py; hardware verified on Tim's K5 under
        //     v0.22 (ladder L1-L5, 2026-11-30), band probe included.
        //
        //     Bands from egzumer's frequencies.c (standard, not WIDE_RX):
        //     - RX 50-76 + 108-600: 76-108 clamps to 76 on load, so it is
        //       refused, as on stock. A WIDE_RX build hears 18-1300; this row
        //       keeps the standard table, refusing what the radio might hold.
        //     - TX 137-174 / 400-470 is egzumer's default F-LOCK; its band 2
        //       starts at 137 (stock's at 136).
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Quansheng",
            model: "UV-K5 (egzumer)",
            driver_key: Some("quansheng_uvk5_egzumer"),
            programming_ui: Some("generic"),
            display_name: "Quansheng UV-K5 (egzumer)",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 50.0,
            freq_max: 600.0,
            tx_bands: Some("[[137.0,174.0],[400.0,470.0]]"),
            rx_bands: Some("[[50.0,76.0],[108.0,600.0]]"),
            memory_channels: 200,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            // The two fixed scan lists of stock, chosen by the same two
            // attribute bits; every programmed memory goes in both.
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 10,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            // GENERATED by scripts/quansheng_uvk5_egzumer/gen_settings.py (the
            // same run writes uvk5_egzumer_settings_table.rs): 39 of the
            // release build's 45 settings menus — all but the six TX-unlock
            // hidden menus — + programmer-only settings + 20 FM presets. NOAA,
            // voice and alarm are compiled out of the release build, so their
            // menus are not offered (Tim, 2026-11-30).
            non_channel_settings_schema: include_str!("uvk5_egzumer_settings_schema.json"),
        },
        // --------------------------------------------------------
        // BTECH UV-5X3 — Experimental (#168), its own driver (`radios/btech_uv5x3`),
        //    ported from CHIRP `UV5X3` (uv5x3.py on baofeng_common). Tri-band. TX bands
        //    are the BTECH manual's US spec (144-148, 222-225, 420-450 MHz); RX bands
        //    are CHIRP's VALID_BANDS. The 65-108 MHz broadcast receiver is not a
        //    memory band.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "BTECH",
            model: "UV-5X3",
            driver_key: Some("btech_uv5x3"),
            programming_ui: Some("generic"),
            display_name: "BTECH UV-5X3",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 130.0,
            freq_max: 521.0,
            tx_bands: Some("[[144.0,148.0],[222.0,225.0],[420.0,450.0]]"),
            rx_bands: Some("[[130.0,180.0],[220.0,226.0],[400.0,521.0]]"),
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            // GENERATED by scripts/btech_uv5x3/gen_settings.py (the same run
            // writes radios/btech_uv5x3/settings_table.rs): 34 of the manual's 38 settings menus (the four
            // VFO tone menus are not in CHIRP) plus CHIRP's programmer-only
            // settings; service calibration, read-only text and the saved VFOs
            // are withheld (docs/radios/btech-uv5x3.md).
            non_channel_settings_schema: BTECH_UV5X3_SCHEMA,
        },
        // --------------------------------------------------------
        // MTC UV-5R-3 — Experimental (#168), on the UV-5X3 driver. CHIRP
        //    `MTCUV5R3Radio`: its own magic and firmware (5R31709) and wider bands.
        //    No manual or spec sheet was found, so TX and RX are CHIRP's VALID_BANDS.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "MTC",
            model: "UV-5R-3",
            driver_key: Some("mtc_uv5r3"),
            programming_ui: Some("generic"),
            display_name: "MTC UV-5R-3",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: true,
            covers_900: false,
            freq_min: 136.0,
            freq_max: 521.0,
            tx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,521.0]]"),
            rx_bands: Some("[[136.0,174.0],[200.0,260.0],[400.0,521.0]]"),
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            // GENERATED by scripts/btech_uv5x3/gen_settings.py (the same run
            // writes radios/btech_uv5x3/settings_table.rs): the UV-5X3's settings, with the band-limit
            // ranges CHIRP gives firmware 5R31709.
            non_channel_settings_schema: MTC_UV5R3_SCHEMA,
        },
        // --------------------------------------------------------
        // Baofeng UV-6R — Experimental (#168), its own driver (`radios/baofeng_uv6r`),
        //    ported from CHIRP `UV6R` (uv6r.py on baofeng_common) and checked against
        //    Baofeng's UV6R.exe 1.10. TX and RX bands are the manual's spec (§17.2:
        //    VHF 136-174, UHF 400-520 MHz), which are also CHIRP's VALID_BANDS and the
        //    radio's ident. The 65-108 MHz broadcast receiver is not a memory band.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Baofeng",
            model: "UV-6R",
            driver_key: Some("baofeng_uv6r"),
            programming_ui: Some("generic"),
            display_name: "Baofeng UV-6R",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 136.0,
            freq_max: 520.0,
            tx_bands: Some("[[136.0,174.0],[400.0,520.0]]"),
            rx_bands: Some("[[136.0,174.0],[400.0,520.0]]"),
            memory_channels: 128,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            banks_supported: false,
            max_name_length: 7,
            export_format: "chirp_csv",
            connection_type: "Kenwood K1 (2-pin)",
            // GENERATED by scripts/baofeng_uv6r/gen_settings.py (the same run
            // writes radios/baofeng_uv6r/settings_table.rs): all 38 of the
            // manual's settings menus (the VFO tones, VFO BCL and band from
            // Baofeng's programmer, which CHIRP does not offer) plus the
            // programmer-only settings; service calibration and read-only text
            // are withheld (docs/radios/baofeng-uv6r.md).
            non_channel_settings_schema: BAOFENG_UV6R_SCHEMA,
        },
        // --------------------------------------------------------
        // Yaesu FT-817 / FT-817ND / FT-818ND — Experimental (#168), one driver
        //    module (`radios/yaesu_ft817`), ported from CHIRP `ft817.py` /
        //    `ft818.py` and checked against G4HFQ's FTBasicMMO. A US radio is
        //    the same row: it says so by sending its 60 m block.
        // --------------------------------------------------------
        ft817_seed("FT-817", "Yaesu FT-817", "yaesu_ft817", YAESU_FT817_SCHEMA),
        ft817_seed("FT-817ND", "Yaesu FT-817ND", "yaesu_ft817nd", YAESU_FT817ND_SCHEMA),
        ft817_seed("FT-818ND", "Yaesu FT-818ND", "yaesu_ft818nd", YAESU_FT817ND_SCHEMA),
        // --------------------------------------------------------
        // Yaesu FT-60 — Experimental (#168), `radios/yaesu_ft60`, ported from
        //    CHIRP `ft60.py` and checked against the FT-60R manual.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FT-60",
            driver_key: Some("yaesu_ft60"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FT-60",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: false,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 999.99,
            // The FT-60R manual's specifications: TX 144-148 and 430-450 MHz;
            // RX 108-520 and 700-999.99 MHz with the US cellular blocks
            // (824-849, 869-894 MHz) left out, which the FT-60R cannot tune.
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[108.0,520.0],[700.0,824.0],[849.0,869.0],[894.0,999.99]]"),
            memory_channels: 1000,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            // Ten banks of any memories: each list becomes one (a channel in
            // two lists goes in the first one's, `export::banks_for_slots`).
            banks_supported: true,
            max_name_length: 6,
            export_format: "chirp_csv",
            connection_type: "Programming cable (CT-27 type) to the MIC/SP jack",
            // GENERATED by scripts/yaesu_ft60/gen_settings.py (the same run
            // writes radios/yaesu_ft60/settings_table.rs): 32 of the manual's
            // 56 Set Mode menus, the nine DTMF memories and the ten banks'
            // link-scan switches; BCLO is withheld (docs/radios/yaesu-ft60.md).
            non_channel_settings_schema: YAESU_FT60_SCHEMA,
        },
        // --------------------------------------------------------
        // Yaesu FT-70D — Experimental (#168), `radios/yaesu_ft70d`: CHIRP
        //    `ft70.py` held against Yaesu's own ADMS-10. C4FM and analog FM,
        //    one USB cable, the clone started from the radio's keys.
        // --------------------------------------------------------
        ModelSeed {
            manufacturer: "Yaesu",
            model: "FT-70D",
            driver_key: Some("yaesu_ft70d"),
            programming_ui: Some("generic"),
            display_name: "Yaesu FT-70D",
            analog_capable: true,
            dmr_capable: false,
            dstar_capable: false,
            ysf_capable: true,
            nxdn_capable: false,
            p25_capable: false,
            m17_capable: false,
            aprs_capable: false,
            covers_hf: false,
            covers_vhf: true,
            covers_uhf: true,
            covers_220: false,
            covers_900: false,
            freq_min: 108.0,
            freq_max: 579.995,
            // The manual's specifications: TX 144-148 and 430-450 MHz (the
            // export radio's 144-146 and 430-440 are inside); one unbroken
            // receiver, 108-579.995 MHz.
            tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some("[[108.0,579.995]]"),
            memory_channels: 900,
            zones_supported: false,
            max_zones: None,
            channels_per_zone: None,
            scan_lists_supported: false,
            max_scan_lists: None,
            // 24 named banks of up to 100 memories.
            banks_supported: true,
            max_name_length: 6,
            export_format: "chirp_csv",
            connection_type: "USB cable to the DATA jack",
            // GENERATED by scripts/yaesu_ft70d/gen_settings.py (the same run
            // writes radios/yaesu_ft70d/settings_table.rs); the menu census is
            // in docs/radios/yaesu-ft70d.md.
            non_channel_settings_schema: YAESU_FT70D_SCHEMA,
        },
        // --------------------------------------------------------
        // Icom IC-2730A / IC-2730E — Experimental (#168), one module
        //    (`radios/icom_ic2730`), ported from CHIRP `ic2730.py` and checked
        //    against the IC-2730A/E manual. One image; the E answers its
        //    clone at 19200 baud and ends it differently, so it is its own
        //    model. Banks A-J are named, and a memory is in at most one.
        // --------------------------------------------------------
        ic2730_seed("IC-2730A", "Icom IC-2730A", "icom_ic2730a", "[[144.0,148.0],[430.0,450.0]]"),
        ic2730_seed("IC-2730E", "Icom IC-2730E", "icom_ic2730e", "[[144.0,146.0],[430.0,440.0]]"),
        // --------------------------------------------------------
        // Yaesu FT-7800 / 7900 / 8800 / 8900 — Experimental (#168), one
        //    module (`radios/yaesu_ft7800`), ported from CHIRP `ft7800.py`
        //    and measured with G4HFQ's programmers.
        // --------------------------------------------------------
        ft7800_seed("FT-7800", "Yaesu FT-7800", "yaesu_ft7800", 999, YAESU_FT7800_SCHEMA),
        ft7800_seed("FT-7900", "Yaesu FT-7900", "yaesu_ft7900", 999, YAESU_FT7800_SCHEMA),
        // 512 a side: the same codeplug goes to the left and right memories.
        ft7800_seed("FT-8800", "Yaesu FT-8800", "yaesu_ft8800", 512, YAESU_FT8800_SCHEMA),
        ModelSeed {
            covers_hf: true,
            freq_min: 28.0,
            freq_max: 985.0,
            // FT-8900R manual: the 10 m and 6 m bands too, and a receiver with
            // gaps at 54-108, 180-320 and 480-700 MHz.
            tx_bands: Some("[[28.0,29.7],[50.0,54.0],[144.0,148.0],[430.0,450.0]]"),
            rx_bands: Some(
                "[[28.0,29.7],[50.0,54.0],[108.0,180.0],[320.0,480.0],[700.0,824.0],[849.0,869.0],[894.0,985.0]]",
            ),
            // No banks on this one.
            banks_supported: false,
            ..ft7800_seed("FT-8900", "Yaesu FT-8900", "yaesu_ft8900", 799, YAESU_FT8900_SCHEMA)
        },
        // --------------------------------------------------------
        // BTECH UV-25X2 / QYT KT8900 family — Experimental (#168), one module
        //    (`radios/btech_uv25x2`), ported from CHIRP `btech.py` and checked
        //    against the makers' programmers. RX bands are the limits each
        //    radio's own memory states; TX bands are the manuals'.
        // --------------------------------------------------------
        btech_mobile_seed(
            "BTECH", "UV-25X2", "BTECH UV-25X2", "btech_uv25x2",
            "[[144.0,148.0],[420.0,450.0]]", "[[130.0,180.0],[400.0,521.0]]",
            8, BTECH_GEN1_SCHEMA,
        ),
        btech_mobile_seed(
            "BTECH", "UV-25X2 Gen 2", "BTECH UV-25X2 Gen 2", "btech_uv25x2g2",
            "[[144.0,148.0],[420.0,450.0]]", "[[130.0,180.0],[400.0,521.0]]",
            8, BTECH_GEN2_SCHEMA,
        ),
        btech_mobile_seed(
            "BTECH", "UV-25X4", "BTECH UV-25X4", "btech_uv25x4",
            "[[144.0,148.0],[222.0,225.0],[420.0,450.0]]",
            "[[130.0,180.0],[200.0,271.0],[350.0,391.0],[400.0,521.0]]",
            8, BTECH_GEN1_SCHEMA,
        ),
        btech_mobile_seed(
            "BTECH", "UV-25X4 Gen 2", "BTECH UV-25X4 Gen 2", "btech_uv25x4g2",
            "[[144.0,148.0],[222.0,225.0],[420.0,450.0]]",
            "[[130.0,180.0],[200.0,271.0],[350.0,391.0],[400.0,521.0]]",
            8, BTECH_GEN2_SCHEMA,
        ),
        btech_mobile_seed(
            "BTECH", "UV-50X2", "BTECH UV-50X2", "btech_uv50x2",
            "[[144.0,148.0],[420.0,450.0]]", "[[130.0,180.0],[400.0,521.0]]",
            8, BTECH_GEN1_SCHEMA,
        ),
        btech_mobile_seed(
            "BTECH", "UV-50X2 Gen 2", "BTECH UV-50X2 Gen 2", "btech_uv50x2g2",
            "[[144.0,148.0],[420.0,450.0]]", "[[130.0,180.0],[400.0,521.0]]",
            8, BTECH_GEN2_SCHEMA,
        ),
        btech_mobile_seed(
            "QYT", "KT7900D", "QYT KT7900D", "qyt_kt7900d",
            "[[136.0,174.0],[220.0,260.0],[350.0,390.0],[400.0,480.0]]",
            "[[136.0,175.0],[200.0,271.0],[350.0,391.0],[400.0,481.0]]",
            8, QYT_COLOR_SCHEMA,
        ),
        btech_mobile_seed(
            "QYT", "KT8900D", "QYT KT8900D", "qyt_kt8900d",
            "[[136.0,174.0],[400.0,480.0]]", "[[136.0,175.0],[400.0,481.0]]",
            8, QYT_COLOR_SCHEMA,
        ),
        btech_mobile_seed(
            "QYT", "KT8900", "QYT KT8900", "qyt_kt8900",
            "[[136.0,174.0],[400.0,480.0]]", "[[136.0,175.0],[400.0,481.0]]",
            6, QYT_KT8900_SCHEMA,
        ),
        btech_mobile_seed(
            "WACCOM", "MINI-8900", "WACCOM MINI-8900", "waccom_mini8900",
            "[[136.0,174.0],[400.0,480.0]]", "[[136.0,175.0],[400.0,481.0]]",
            6, WACCOM_MINI8900_SCHEMA,
        ),
        // --------------------------------------------------------
        // The RT-470 family — Experimental (#168), all on `radios/radtel_rt470`.
        // --------------------------------------------------------
        rt470_seed(
            "Radtel", "RT-470", "Radtel RT-470", "radtel_rt470",
            "[[16.0,64.9999],[136.0,560.0],[740.0,999.9999]]",
            "[[16.0,560.0],[740.0,999.9999]]",
            RADTEL_RT470_SCHEMA,
        ),
        rt470_seed(
            "Radtel", "RT-470L", "Radtel RT-470L", "radtel_rt470l",
            "[[136.0,179.0],[220.0,260.0],[330.0,520.0]]",
            "[[108.0,179.0],[220.0,260.0],[330.0,520.0]]",
            RADTEL_RT470_SCHEMA,
        ),
        rt470_seed(
            "Radtel", "RT-470X", "Radtel RT-470X", "radtel_rt470x",
            "[[18.0,64.9999],[136.0,999.9999]]",
            "[[18.0,999.9999]]",
            RADTEL_RT470_SCHEMA,
        ),
        rt470_seed(
            "Radtel", "RT-470X BT", "Radtel RT-470X BT", "radtel_rt470xbt",
            "[[18.0,64.9999],[136.0,999.9999]]",
            "[[18.0,999.9999]]",
            RADTEL_RT470XBT_SCHEMA,
        ),
        rt470_seed(
            "Hiroyasu", "HI-8811", "Hiroyasu HI-8811", "hiroyasu_hi8811",
            "[[136.0,179.0],[220.0,260.0],[330.0,520.0]]",
            "[[108.0,179.0],[220.0,260.0],[330.0,520.0]]",
            RADTEL_RT470_SCHEMA,
        ),
        rt470_seed(
            "Radtel", "RT-630", "Radtel RT-630", "radtel_rt630",
            "[[18.0,64.9999],[136.0,660.0],[840.0,999.9999]]",
            "[[18.0,660.0],[840.0,999.9999]]",
            RADTEL_RT630_SCHEMA,
        ),
        rt470_seed(
            "Radtel", "RT-495", "Radtel RT-495", "radtel_rt495",
            "[[18.0,64.9999],[136.0,660.0],[840.0,999.9999]]",
            "[[18.0,660.0],[840.0,999.9999]]",
            RADTEL_RT630_SCHEMA,
        ),
        rt470_seed(
            "Anysecu", "UV-A37", "Anysecu UV-A37", "anysecu_uva37",
            "[[136.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]",
            "[[108.0,174.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]",
            ANYSECU_UVA37_SCHEMA,
        ),
        rt470_seed(
            "Abbree", "AR-730", "Abbree AR-730", "abbree_ar730",
            "[[136.0,180.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]",
            "[[108.0,180.0],[200.0,260.0],[350.0,390.0],[400.0,520.0]]",
            ANYSECU_UVA37_SCHEMA,
        ),
        rt470_seed(
            "Talkpod", "A36plus", "Talkpod A36plus", "talkpod_a36plus",
            "[[136.0,180.0],[200.0,260.0],[350.0,520.0]]",
            "[[108.0,180.0],[200.0,260.0],[350.0,520.0]]",
            TALKPOD_A36PLUS_SCHEMA,
        ),
        rt470_seed(
            "Talkpod", "A36plus 8W", "Talkpod A36plus 8W", "talkpod_a36plus8w",
            "[[136.0,180.0],[200.0,260.0],[350.0,520.0]]",
            "[[108.0,180.0],[200.0,260.0],[350.0,520.0]]",
            TALKPOD_A36PLUS8W_SCHEMA,
        ),
    ]
}

/// A row of the FT-7800 family. The bands are the FT-7800R, FT-7900R and
/// FT-8800R manuals' specifications for a US radio (TX 144-148 and 430-450 MHz;
/// RX 108-520 and 700-999.99 MHz), less the US cellular blocks.
fn ft7800_seed(
    model: &'static str,
    display_name: &'static str,
    driver_key: &'static str,
    memory_channels: i64,
    schema: &'static str,
) -> ModelSeed {
    ModelSeed {
        manufacturer: "Yaesu",
        model,
        driver_key: Some(driver_key),
        programming_ui: Some("generic"),
        display_name,
        analog_capable: true,
        dmr_capable: false,
        dstar_capable: false,
        ysf_capable: false,
        nxdn_capable: false,
        p25_capable: false,
        m17_capable: false,
        aprs_capable: false,
        covers_hf: false,
        covers_vhf: true,
        covers_uhf: true,
        covers_220: false,
        covers_900: false,
        freq_min: 108.0,
        freq_max: 999.99,
        tx_bands: Some("[[144.0,148.0],[430.0,450.0]]"),
        rx_bands: Some("[[108.0,520.0],[700.0,824.0],[849.0,869.0],[894.0,999.99]]"),
        memory_channels,
        zones_supported: false,
        max_zones: None,
        channels_per_zone: None,
        scan_lists_supported: false,
        max_scan_lists: None,
        // Twenty banks (FT-7800, FT-7900) or ten a side (FT-8800): each list
        // becomes one.
        banks_supported: true,
        max_name_length: 6,
        export_format: "chirp_csv",
        connection_type: "Programming cable (CT-39A type) to the DATA jack",
        // GENERATED by scripts/yaesu_ft7800_family/gen_settings.py (the same
        // run writes radios/yaesu_ft7800/settings_table.rs).
        non_channel_settings_schema: schema,
    }
}

/// The FT-817, FT-817ND and FT-818ND differ in this table only in name and
/// form. TX bands are the manuals' amateur bands, 160 m-70 cm. The US radios'
/// five fixed 60 m channels are not memories and are not listed. RX is the
/// receiver's real coverage, which is also the radio's own `freq_range` table
/// (CHIRP `VALID_BANDS`): 0.1-56, 76-154 and 420-470 MHz, with the gaps
/// between them unstorable.
fn ft817_seed(
    model: &'static str,
    display_name: &'static str,
    driver_key: &'static str,
    schema: &'static str,
) -> ModelSeed {
    ModelSeed {
        manufacturer: "Yaesu",
        model,
        driver_key: Some(driver_key),
        programming_ui: Some("generic"),
        display_name,
        analog_capable: true,
        dmr_capable: false,
        dstar_capable: false,
        ysf_capable: false,
        nxdn_capable: false,
        p25_capable: false,
        m17_capable: false,
        aprs_capable: false,
        covers_hf: true,
        covers_vhf: true,
        covers_uhf: true,
        covers_220: false,
        covers_900: false,
        freq_min: 0.1,
        freq_max: 470.0,
        tx_bands: Some(
            "[[1.8,2.0],[3.5,4.0],[7.0,7.3],[10.1,10.15],[14.0,14.35],[18.068,18.168],\
             [21.0,21.45],[24.89,24.99],[28.0,29.7],[50.0,54.0],[144.0,148.0],[430.0,450.0]]",
        ),
        rx_bands: Some("[[0.1,56.0],[76.0,154.0],[420.0,470.0]]"),
        memory_channels: 200,
        zones_supported: false,
        max_zones: None,
        channels_per_zone: None,
        scan_lists_supported: false,
        max_scan_lists: None,
        banks_supported: false,
        max_name_length: 8,
        export_format: "chirp_csv",
        connection_type: "CAT cable (CT-62 type) to the ACC jack",
        // GENERATED by scripts/yaesu_ft817_family/gen_settings.py (the same run
        // writes radios/yaesu_ft817/settings_table.rs): 48 of the manual's 57
        // menus, the six antenna selections, TX power and seven panel
        // functions; the per-VFO menus, memory tags and the two disputed DIG
        // menus are withheld (docs/radios/yaesu-ft817-family.md).
        non_channel_settings_schema: schema,
    }
}

/// The FT-857D and FT-897 differ in this table only in name.
fn ft8x7_seed(model: &'static str, display_name: &'static str) -> ModelSeed {
    ModelSeed {
        manufacturer: "Yaesu",
        model,
        driver_key: Some("yaesu_ft857d"),
        programming_ui: Some("generic"),
        display_name,
        analog_capable: true,
        dmr_capable: false,
        dstar_capable: false,
        ysf_capable: false,
        nxdn_capable: false,
        p25_capable: false,
        m17_capable: false,
        aprs_capable: false,
        covers_hf: true,
        covers_vhf: true,
        covers_uhf: true,
        covers_220: false,
        covers_900: false,
        freq_min: 1.8,
        freq_max: 450.0,
        tx_bands: Some(
            "[[1.8,2.0],[3.5,4.0],[7.0,7.3],[10.1,10.15],[14.0,14.35],[18.068,18.168],\
             [21.0,21.45],[24.89,24.99],[28.0,29.7],[50.0,54.0],[144.0,148.0],[430.0,450.0]]",
        ),
        rx_bands: Some("[[0.1,56.0],[76.0,108.0],[118.0,164.0],[420.0,470.0]]"),
        memory_channels: 200,
        zones_supported: false,
        max_zones: None,
        channels_per_zone: None,
        scan_lists_supported: false,
        max_scan_lists: None,
        banks_supported: false,
        max_name_length: 8,
        export_format: "chirp_csv",
        connection_type: "CAT cable (CT-62 type) to the CAT/LINEAR jack",
        // GENERATED by scratchpad/yaesu_ft857d/settings/gen_settings.py — the
        // same run writes radios/yaesu_ft857d/ft857_settings_table.rs. Only the
        // fields MEASURED.md grades as settled; the rest await the screen check.
        non_channel_settings_schema: include_str!("ft857_settings_schema.json"),
    }
}

/// A seeded model as the database would hand it back, for driver tests that
/// need a real row without a pool.
#[cfg(test)]
pub(crate) fn test_model(model: &str) -> crate::models::RadioModel {
    let m = models().into_iter().find(|m| m.model == model).expect("seeded model");
    crate::models::RadioModel {
        manufacturer: m.manufacturer.into(),
        model: m.model.into(),
        display_name: m.display_name.into(),
        analog_capable: m.analog_capable,
        dmr_capable: m.dmr_capable,
        dstar_capable: m.dstar_capable,
        ysf_capable: m.ysf_capable,
        nxdn_capable: m.nxdn_capable,
        p25_capable: m.p25_capable,
        m17_capable: m.m17_capable,
        aprs_capable: m.aprs_capable,
        covers_hf: m.covers_hf,
        covers_vhf: m.covers_vhf,
        covers_uhf: m.covers_uhf,
        covers_220: m.covers_220,
        covers_900: m.covers_900,
        freq_min: Some(m.freq_min),
        freq_max: Some(m.freq_max),
        tx_bands: m.tx_bands.map(Into::into),
        rx_bands: m.rx_bands.map(Into::into),
        memory_channels: Some(m.memory_channels),
        zones_supported: m.zones_supported,
        max_zones: m.max_zones,
        channels_per_zone: m.channels_per_zone,
        scan_lists_supported: m.scan_lists_supported,
        max_scan_lists: m.max_scan_lists,
        banks_supported: m.banks_supported,
        max_name_length: Some(m.max_name_length),
        export_format: Some(m.export_format.into()),
        connection_type: Some(m.connection_type.into()),
        driver_key: m.driver_key.map(Into::into),
        programming_ui: m.programming_ui.map(Into::into),
        non_channel_settings_schema: Some(m.non_channel_settings_schema.into()),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radios::registry;

    /// The two registry columns must agree with each other and with what is
    /// actually compiled in. A typo here fails SILENTLY at runtime — a bad
    /// `driver_key` only surfaces when the user plugs a radio in, and a bad
    /// `programming_ui` just falls back to the generic dialog (Chunk 3.7).
    ///
    /// ⚠️ `UIS` mirrors the keys of `PROGRAM_DIALOGS` in
    /// `src/components/codeplugs/programDialogs.ts`; adding a bespoke dialog
    /// means adding its key in both places.
    /// The tripwire this replaces has done its job.
    ///
    /// It fired if the BT-9000's `rx_bands` and `tx_bands` ever diverged, because
    /// the encoder set the per-channel TX-enable bit unconditionally and a
    /// receive-only channel would therefore have been programmed able to
    /// transmit — on a radio that validates nothing and keys wherever it is
    /// told. The bit it was waiting on (byte 15 bit 1) was measured on the radio
    /// in s128: a channel written with it clear refuses the PTT while its
    /// neighbour with it set keys normally.
    ///
    /// So the bands now legitimately differ, and what needs guarding is the
    /// other half: that the encoder actually honours the distinction.
    #[test]
    fn bt9000_receive_only_channels_are_possible_and_handled() {
        let bt = models()
            .into_iter()
            .find(|m| m.driver_key == Some("binteradio_bt9000"))
            .expect("the BT-9000 is seeded");
        assert_ne!(
            bt.rx_bands, bt.tx_bands,
            "the BT-9000 receives wider than it transmits — 108 MHz takes AM and \
             refuses the PTT — so these are expected to differ"
        );
        // The encoder's own test proves the bit; this proves the schema still
        // asks it to be used.
        let rx: Vec<[f64; 2]> = serde_json::from_str(bt.rx_bands.unwrap()).unwrap();
        let tx: Vec<[f64; 2]> = serde_json::from_str(bt.tx_bands.unwrap()).unwrap();
        // ⚠ "Some rx band is not fully covered by the UNION of the tx bands."
        //
        // The first version of this asserted `t != r` among its disjuncts, which
        // made it true for any bands that merely differ — so `rx = [[137,173]]`
        // strictly INSIDE `tx = [[136,174]]` would have passed while receive-only
        // was dead code, which is the exact thing it claims to rule out. A guard
        // that cannot fail proves nothing.
        let uncovered = rx.iter().any(|r| {
            // Walk the rx span, swallowing any tx span that overlaps it. If a gap
            // survives, the receiver reaches somewhere the transmitter does not.
            let mut lo = r[0];
            let mut spans: Vec<[f64; 2]> = tx.iter().copied().filter(|t| t[1] > r[0] && t[0] < r[1]).collect();
            spans.sort_by(|a, b| a[0].partial_cmp(&b[0]).unwrap());
            for t in spans {
                if t[0] > lo {
                    return true;
                }
                lo = lo.max(t[1]);
            }
            lo < r[1]
        });
        assert!(
            uncovered,
            "rx_bands must cover ground tx_bands does not, or receive-only is dead code"
        );
    }

    #[test]
    fn every_seeded_driver_key_resolves_and_pairs_with_a_known_ui() {
        const UIS: [&str; 2] = ["generic", "anytone"];
        for m in models() {
            match (m.driver_key, m.programming_ui) {
                (Some(key), Some(ui)) => {
                    assert!(
                        registry::driver_for_key(key).is_some(),
                        "{}: no compiled-in driver for '{key}'",
                        m.model
                    );
                    assert!(UIS.contains(&ui), "{}: unknown programming_ui '{ui}'", m.model);
                }
                // Export-only models carry neither; one without the other is a
                // half-migrated row.
                (None, None) => {}
                _ => panic!(
                    "{}: driver_key and programming_ui must be set together",
                    m.model
                ),
            }
        }
    }

    /// Every seeded `export_format` must be one the export command can act on:
    /// either a registered exporter's key, or `chirp_csv`, the shared analog
    /// fallback. A typo also fails silently — the model just exports CHIRP CSV
    /// instead of its native format (Chunk 3.8).
    #[test]
    fn every_seeded_export_format_resolves_or_is_the_chirp_fallback() {
        for m in models() {
            assert!(
                m.export_format == "chirp_csv"
                    || registry::exporter_for_format(m.export_format).is_some(),
                "{}: unknown export_format '{}'",
                m.model,
                m.export_format
            );
        }
    }

    /// The TH-D72 is the counter-example that sits directly under the TH-D75 in
    /// `models()`, and getting the two confused would put a channel on a radio
    /// that cannot hear it.
    ///
    /// The D75 TRANSMITS on 220 MHz. The D72 does not receive there at all —
    /// its coverage is 118-174 and 320-524 with a real hole between, agreed on
    /// by CHIRP's `valid_bands`, by the union of the radio's own
    /// programmable-VFO table read out of a factory-reset image, and by the
    /// manual naming the 118/144/300/430-440 bands. A 224 MHz repeater has to
    /// be excluded here rather than reaching the encoder.
    ///
    /// It also hears far more than it can key: the air band at 118-136 is AM
    /// receive-only, and so is the whole 320-430 stretch.
    #[test]
    fn the_thd72_cannot_hear_220_and_hears_two_disjoint_spans() {
        let d72 = models()
            .into_iter()
            .find(|m| m.model == "TH-D72")
            .expect("the TH-D72 is seeded");

        let bands = |json: &str| -> Vec<Vec<f64>> { serde_json::from_str(json).unwrap() };
        let tx = bands(d72.tx_bands.expect("TH-D72 has tx_bands"));
        let rx = bands(d72.rx_bands.expect("TH-D72 has rx_bands"));
        let covers = |bs: &[Vec<f64>], mhz: f64| bs.iter().any(|b| mhz >= b[0] && mhz <= b[1]);

        assert!(!d72.covers_220, "the TH-D72 has no 220 MHz coverage of any kind");

        // The failure the ID-52 shipped: a repeater in a band the radio cannot
        // tune, reported as written.
        assert!(!covers(&rx, 224.5), "224.5 MHz must not be receivable");
        assert!(!covers(&tx, 224.5), "224.5 MHz must not be transmittable");

        // The gap is a gap, not a rounding artefact.
        assert!(covers(&rx, 174.0) || covers(&rx, 173.9));
        assert!(!covers(&rx, 200.0), "nothing between 174 and 320 MHz is receivable");
        assert!(covers(&rx, 320.0));

        // Heard but not keyed.
        assert!(covers(&rx, 121.5) && !covers(&tx, 121.5), "air band is receive-only");
        assert!(covers(&rx, 350.0) && !covers(&tx, 350.0), "300 MHz band is receive-only");
        assert!(covers(&rx, 462.6) && !covers(&tx, 462.6), "GMRS is receive-only");

        // The two ham bands it does key on.
        assert!(covers(&tx, 146.52) && covers(&tx, 446.0));
    }

    /// ★★★ The BT-9000's zone geometry, seeded from what the RADIO says.
    ///
    /// These three columns are what `commands/export.rs::fixed_zone_layout`
    /// reads, so they alone decide which memory each channel lands in — the
    /// driver writes by slot and never thinks in zones at all.
    ///
    /// They read 15 and 64 until s130, matching the manual and the RT-950 Pro
    /// reference driver, and the driver's own constants agreed with them. Being
    /// wrong TOGETHER is why nothing caught it: a codeplug's second channel
    /// list went to memory 64, the radio calls that memory zone 1 channel 65,
    /// and the operator got one zone. Eleven memories were then written and
    /// read back off the radio's screen — three of them as predictions — and
    /// they give 99 and 10.
    #[test]
    fn the_bt9000_zone_geometry_is_the_radios_own() {
        let m = models().into_iter().find(|m| m.model == "BT-9000").unwrap();
        assert!(m.zones_supported);
        assert_eq!(m.channels_per_zone, Some(99), "zones are 99 wide, NOT the manual's 64");
        assert_eq!(m.max_zones, Some(10), "ten zones, NOT the manual's 15");
        assert_eq!(m.memory_channels, 960);
        // ⚠ 99 does not divide 960. Nine full zones and a tenth of 69 — which
        // is the radio's own answer for its last memory, 959: zone 10 ch 69.
        let per = m.channels_per_zone.unwrap();
        let last = m.memory_channels - (m.max_zones.unwrap() - 1) * per;
        assert_eq!(last, 69, "the last zone is short, and anything that multiplies loses it");
        assert_eq!(
            crate::radios::binteradio_bt9000::CHANNELS_PER_ZONE as i64, per,
            "the driver decodes a memory's zone with this too; the two must not drift"
        );
    }

    /// A gap in a seeded receiver is not a detail — it decides whether a channel
    /// is programmed or refused, and the radio does NOT refuse it politely.
    ///
    /// Tim's ID-52 was programmed with three 220 MHz repeaters inside a group of
    /// 31. The app reported 31 channels written; the radio showed positions 4, 7
    /// and 21 as EMPTY, having silently dropped the frequencies it cannot tune.
    /// That is the worst possible failure — the operator is told the channel is
    /// on the radio and it is not — and it happened because `rx_bands` was
    /// written as one span from 0.495 to 1310.995 MHz on the assumption that an
    /// unusable receive-only memory would be harmless.
    ///
    /// So: every seeded receiver must exclude what its radio genuinely cannot
    /// hear. The ID-52A's coverage is Icom's published A band, 108–174 and
    /// 225–479 MHz.
    #[test]
    fn a_seeded_receiver_excludes_what_the_radio_cannot_tune() {
        let id52 = models()
            .into_iter()
            .find(|m| m.model == "ID-52")
            .expect("the ID-52 is seeded");
        let rx: Vec<Vec<f64>> =
            serde_json::from_str(id52.rx_bands.expect("ID-52 has rx_bands")).unwrap();
        let hears = |f: f64| rx.iter().any(|b| f >= b[0] && f <= b[1]);

        // The three frequencies the radio itself rejected.
        for f in [224.320, 224.520, 224.600] {
            assert!(!hears(f), "{f} MHz: the radio showed this as an empty memory");
        }
        // ...and the rest of the 220 band with them, plus the regions this
        // radio has no receiver for at all.
        for f in [222.0, 225.0_f64 - 0.001, 0.5, 76.0, 107.9, 800.0, 900.0, 1296.0] {
            assert!(!hears(f), "{f} MHz is outside the ID-52A's coverage");
        }
        // What it genuinely does hear has to survive: air band, 2 m, marine,
        // NOAA, GMRS and 70 cm.
        for f in [118.4, 146.94, 156.8, 162.55, 462.5625, 467.7125, 446.8125] {
            assert!(hears(f), "{f} MHz is inside the ID-52A's coverage");
        }
    }

    /// The ID-5100's receiver stops at 174 and resumes at 375 (manual, USA
    /// specification). A 220 MHz repeater or a 300 MHz milair channel in a
    /// codeplug must be excluded here, or it becomes a memory the radio
    /// cannot tune — which the ID-52 showed is silently empty, not an error.
    #[test]
    fn the_id5100_receiver_gap_is_modelled() {
        let m = models()
            .into_iter()
            .find(|m| m.model == "ID-5100")
            .expect("the ID-5100 is seeded");
        let rx: Vec<Vec<f64>> =
            serde_json::from_str(m.rx_bands.expect("ID-5100 has rx_bands")).unwrap();
        let hears = |f: f64| rx.iter().any(|b| f >= b[0] && f <= b[1]);
        for f in [224.94, 250.0, 300.0, 374.99, 108.0, 117.99, 550.01, 902.0] {
            assert!(!hears(f), "{f} MHz is outside the ID-5100A's coverage");
        }
        for f in [118.4, 146.94, 162.55, 380.0, 446.8125, 462.5625, 549.99] {
            assert!(hears(f), "{f} MHz is inside the ID-5100A's coverage");
        }
    }

    /// The TH-D75 is the other half of that lesson: the same 220 MHz repeaters
    /// the ID-52 threw away are a band this radio TRANSMITS on, so seeding it
    /// too conservatively would drop channels the operator can legally work.
    ///
    /// The numbers are Kenwood's own TH-D75A specification — TX 144–148 /
    /// 222–225 / 430–450, Band-B RX 0.1–524 — not CHIRP's and not RT Systems'.
    #[test]
    fn the_thd75_transmits_on_220_and_hears_the_whole_of_band_b() {
        let d75 = models()
            .into_iter()
            .find(|m| m.model == "TH-D75")
            .expect("the TH-D75 is seeded");
        let bands = |json: &str| -> Vec<Vec<f64>> { serde_json::from_str(json).unwrap() };
        let tx = bands(d75.tx_bands.expect("TH-D75 has tx_bands"));
        let rx = bands(d75.rx_bands.expect("TH-D75 has rx_bands"));
        let within = |bs: &[Vec<f64>], f: f64| bs.iter().any(|b| f >= b[0] && f <= b[1]);

        assert!(d75.covers_220, "the TH-D75 is a tri-band radio");
        // The three the ID-52 showed as empty slots — transmit-capable here.
        for f in [224.320, 224.520, 224.600] {
            assert!(within(&tx, f), "{f} MHz: the TH-D75 transmits on 220");
        }
        for f in [146.94, 446.8125] {
            assert!(within(&tx, f), "{f} MHz is a TH-D75 transmit band");
        }
        // Receive-only, all inside Band B: HF, FM broadcast, air, marine, NOAA,
        // GMRS. Each is a memory the radio tunes rather than one it drops.
        for f in [3.573, 14.074, 88.5, 118.4, 156.8, 162.55, 462.5625] {
            assert!(within(&rx, f), "{f} MHz is inside Band B");
            assert!(!within(&tx, f), "{f} MHz is receive-only on a TH-D75");
        }
        // Band B stops at 524 MHz; there is no 800/900 or 23 cm receiver.
        for f in [524.001, 800.0, 900.0, 1296.0] {
            assert!(!within(&rx, f), "{f} MHz is outside the TH-D75's coverage");
        }
    }

    /// ★ The TM-D710's coverage, checked against the sweep that measured it.
    ///
    /// `d710_rx_band_sweep` wrote 1350 frequencies into a spare memory slot and
    /// bisected both edges: the radio holds **one contiguous span,
    /// 118.000-523.995**, and nothing outside it. These assertions are that
    /// result, so a band table later "corrected" from the D710**G** manual —
    /// which lists an 800-1300 MHz group this radio refuses outright — fails
    /// here instead of on the radio.
    ///
    /// The 220 MHz case is the one that matters most. Unlike the TH-D72 above,
    /// this radio really does hear 220: Tim's own memory 005 is a 224.840
    /// repeater. It must therefore land as RECEIVE-ONLY, never be dropped.
    #[test]
    fn the_tmd710_hears_one_span_and_keys_only_two_ham_bands() {
        let d710 = models()
            .into_iter()
            .find(|m| m.model == "TM-D710")
            .expect("the TM-D710 is seeded");

        let bands = |json: &str| -> Vec<Vec<f64>> { serde_json::from_str(json).unwrap() };
        let tx = bands(d710.tx_bands.expect("TM-D710 has tx_bands"));
        let rx = bands(d710.rx_bands.expect("TM-D710 has rx_bands"));
        let covers = |bs: &[Vec<f64>], mhz: f64| bs.iter().any(|b| mhz >= b[0] && mhz <= b[1]);

        // Heard, and only heard — the receive-only case, not the excluded one.
        assert!(d710.covers_220, "the TM-D710 receives the 220 MHz band");
        assert!(
            covers(&rx, 224.840) && !covers(&tx, 224.840),
            "224.840 is a real memory on Tim's radio and must land receive-only"
        );
        assert!(covers(&rx, 118.400) && !covers(&tx, 118.400), "air band is receive-only");
        assert!(covers(&rx, 462.6) && !covers(&tx, 462.6), "GMRS is receive-only");

        // Both measured edges, and one step past each.
        assert!(covers(&rx, 118.0), "118.000 was accepted");
        assert!(!covers(&rx, 117.995), "117.995 was refused");
        assert!(covers(&rx, 523.995), "523.995 was accepted");
        assert!(!covers(&rx, 524.0), "524.000 was refused");

        // The span the G's manual lists and this radio will not hold. If a
        // future edit re-adds it, a 1.2 GHz channel would be reported written
        // into a memory that cannot exist.
        assert!(!covers(&rx, 800.0), "800 MHz was refused by the radio");
        assert!(!covers(&rx, 1290.0), "1290 MHz was refused by the radio");

        // No interior gap: the sweep found every megahertz between the edges
        // acceptable, which is why this is one span and not five.
        for mhz in [136.0, 174.0, 200.0, 250.0, 300.0, 350.0, 400.0] {
            assert!(covers(&rx, mhz), "{mhz} MHz is inside the measured span");
        }

        // The two it keys on. Not measured — measuring would mean transmitting.
        assert!(covers(&tx, 146.52) && covers(&tx, 446.0));
    }

    /// ★ **The Phase 3 gate: the seeded row, through the app's own decision.**
    ///
    /// Everything above tests the band *lists*. This seeds a real database and
    /// runs the four channel shapes through `channel_fit` — the same function
    /// the export preview and every program dialog call — so a row that is
    /// well-formed but wrong in the pipeline fails here.
    ///
    /// The verdicts are the point. `ReceiveOnly` and `Excluded` are different
    /// answers: one programs the memory and says so, the other drops the
    /// channel. Getting 224.840 into the second bucket would silently lose a
    /// repeater Tim actually has in his radio.
    #[tokio::test]
    async fn the_seeded_tmd710_gives_the_right_verdict_on_real_channels() {
        use crate::commands::export::{channel_fit, ChannelFit};
        use crate::models::{Channel, RadioModel};

        let dir = std::env::temp_dir().join(format!("cpm_seed_{}", std::process::id()));
        let db_path = dir.join("d710.sqlite3");
        let _ = std::fs::remove_file(&db_path);
        let pool = crate::db::init_pool(&db_path).await.expect("init_pool");

        let model: RadioModel = sqlx::query_as(
            "SELECT id, manufacturer, model, display_name, analog_capable, dmr_capable, \
             dstar_capable, ysf_capable, nxdn_capable, p25_capable, m17_capable, aprs_capable, \
             covers_hf, covers_vhf, covers_uhf, covers_220, covers_900, freq_min, freq_max, \
             tx_bands, rx_bands, memory_channels, zones_supported, max_zones, channels_per_zone, \
             scan_lists_supported, max_scan_lists, banks_supported, max_name_length, \
             export_format, connection_type, non_channel_settings_schema, driver_key, \
             programming_ui FROM radio_models WHERE model = 'TM-D710'",
        )
        .fetch_one(&pool)
        .await
        .expect("the TM-D710 reached the database");

        let fit = |rx: f64, mode: &str| {
            channel_fit(
                &Channel {
                    rx_freq: rx,
                    mode: Some(mode.into()),
                    ..Default::default()
                },
                &model,
            )
        };

        // Both ham bands: programmed outright.
        assert!(matches!(fit(146.520, "FM"), ChannelFit::Included));
        assert!(matches!(fit(446.000, "FM"), ChannelFit::Included));

        // ★ Heard but not keyed — programmed WITH a reason, never dropped.
        for (mhz, what) in [(224.840, "220 MHz"), (118.400, "air band"), (462.6, "GMRS")] {
            assert!(
                matches!(fit(mhz, "FM"), ChannelFit::ReceiveOnly(_)),
                "{mhz} MHz ({what}) must be receive-only, not excluded: {:?}",
                fit(mhz, "FM")
            );
        }

        // Outside the measured span: genuinely no use on this radio.
        for mhz in [117.995, 524.0, 800.0, 1290.0] {
            assert!(
                matches!(fit(mhz, "FM"), ChannelFit::Excluded(_)),
                "{mhz} MHz was refused by the radio and must be excluded"
            );
        }

        // Analog-only: a DMR repeater is a hard exclusion, not receive-only.
        assert!(matches!(fit(446.000, "DMR"), ChannelFit::Excluded(_)));

        let _ = std::fs::remove_file(&db_path);
    }

    /// `tx_bands`/`rx_bands` are hand-written JSON that the exporter parses
    /// leniently — a typo would not fail loudly, it would quietly fall back to
    /// the old contiguous-span rules and drop channels again. Check the shape
    /// here, where it is cheap.
    #[test]
    fn seeded_band_lists_are_well_formed() {
        let parse = |json: &str| -> Vec<Vec<f64>> {
            serde_json::from_str(json).unwrap_or_else(|e| panic!("bad band JSON {json}: {e}"))
        };
        for m in models() {
            for (label, json) in [("tx_bands", m.tx_bands), ("rx_bands", m.rx_bands)] {
                let Some(json) = json else { continue };
                let bands = parse(json);
                assert!(!bands.is_empty(), "{}: empty {label}", m.model);
                for b in &bands {
                    assert_eq!(b.len(), 2, "{}: {label} entry is not a pair: {b:?}", m.model);
                    assert!(b[0] < b[1], "{}: {label} span is inverted: {b:?}", m.model);
                }
            }
            // A radio that hears less than it transmits on would be news; catch
            // a swapped pair of columns.
            if let (Some(tx), Some(rx)) = (m.tx_bands, m.rx_bands) {
                let (tx, rx) = (parse(tx), parse(rx));
                for t in &tx {
                    assert!(
                        rx.iter().any(|r| r[0] <= t[0] && r[1] >= t[1]),
                        "{}: transmit band {t:?} is outside every receive band",
                        m.model
                    );
                }
            }
        }
    }
}
