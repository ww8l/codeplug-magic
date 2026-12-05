//! Baofeng UV-17Pro GPS (`driver_key = "baofeng_uv17progps"`) — Experimental (#168).
//!
//! CHIRP `UV17ProGPS` (`chirp/drivers/baofeng_uv17Pro.py`): the GPS class: its own ident and a 7-byte `M` reply, GPS, VOX switch, pilot tone, send-ID delay, a side key and ten bank names.
//!
//! Everything else is the UV-17Pro family's session code in
//! `radios/baofeng_uv17pro`, ported from CHIRP (GPLv2-or-later, by Sander van
//! der Wel, Jim Unroe and the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv17pro-family.md`.

use crate::radios::baofeng_uv17pro::{
    BaofengUv17Pro, Variant, BANDS_FIVE, IDENT_COLORPRO, POWER_HL, SEND_ROW1,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "baofeng_uv17progps",
    display_name: "Baofeng UV-17Pro GPS",
    short: "UV-17Pro GPS",
    ident: IDENT_COLORPRO,
    m_len: 7,
    send: SEND_ROW1,
    power: POWER_HL,
    bands: BANDS_FIVE,
    am: true,
    chirp_models: &["UV-17ProGPS"],
    file_prefix: "uv17progps",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv17Pro = BaofengUv17Pro(&VARIANT);
