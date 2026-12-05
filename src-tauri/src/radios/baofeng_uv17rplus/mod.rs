//! Baofeng UV-17R Plus (`driver_key = "baofeng_uv17rplus"`) — Experimental (#168).
//!
//! CHIRP `UV17RPlus` (`chirp/drivers/baofeng_uv17Pro.py`): the UV-17Pro with the air band, 350-390 MHz and AM.
//!
//! Everything else is the UV-17Pro family's session code in
//! `radios/baofeng_uv17pro`, ported from CHIRP (GPLv2-or-later, by Sander van
//! der Wel, Jim Unroe and the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv17pro-family.md`.

use crate::radios::baofeng_uv17pro::{
    BaofengUv17Pro, Variant, BANDS_FIVE, IDENT_NORMAL, POWER_HL, SEND_ROW1,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "baofeng_uv17rplus",
    display_name: "Baofeng UV-17R Plus",
    short: "UV-17R Plus",
    ident: IDENT_NORMAL,
    m_len: 15,
    send: SEND_ROW1,
    power: POWER_HL,
    bands: BANDS_FIVE,
    am: true,
    chirp_models: &["UV-17R-Plus"],
    file_prefix: "uv17rplus",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv17Pro = BaofengUv17Pro(&VARIANT);
