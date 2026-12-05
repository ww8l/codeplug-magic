//! Baofeng UV-21Pro GPS (`driver_key = "baofeng_uv21progps"`) — Experimental (#168).
//!
//! CHIRP `UV21ProGPS` (`chirp/drivers/baofeng_uv17Pro.py`): the UV-17Pro GPS with the UV-21Pro V2's bands.
//!
//! Everything else is the UV-17Pro family's session code in
//! `radios/baofeng_uv17pro`, ported from CHIRP (GPLv2-or-later, by Sander van
//! der Wel, Jim Unroe and the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv17pro-family.md`.

use crate::radios::baofeng_uv17pro::{
    BaofengUv17Pro, Variant, BANDS_UV21, IDENT_COLORPRO, POWER_HL, SEND_ROW1,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "baofeng_uv21progps",
    display_name: "Baofeng UV-21Pro GPS",
    short: "UV-21Pro GPS",
    ident: IDENT_COLORPRO,
    m_len: 7,
    send: SEND_ROW1,
    power: POWER_HL,
    bands: BANDS_UV21,
    am: true,
    chirp_models: &["UV-21ProGPS"],
    file_prefix: "uv21progps",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv17Pro = BaofengUv17Pro(&VARIANT);
