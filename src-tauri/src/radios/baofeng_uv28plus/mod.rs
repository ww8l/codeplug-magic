//! Baofeng UV-28Plus (`driver_key = "baofeng_uv28plus"`) — Experimental (#168).
//!
//! CHIRP `UV28Plus` (`chirp/drivers/baofeng_uv17Pro.py`): the UV-17Pro GPS with the UV-21Pro V2's bands, High / Low / Medium (10 / 2 / 5 W) and Bluetooth.
//!
//! Everything else is the UV-17Pro family's session code in
//! `radios/baofeng_uv17pro`, ported from CHIRP (GPLv2-or-later, by Sander van
//! der Wel, Jim Unroe and the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv17pro-family.md`.

use crate::radios::baofeng_uv17pro::{
    BaofengUv17Pro, Variant, BANDS_UV21, IDENT_COLORPRO, POWER_HLM, SEND_ROW1,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "baofeng_uv28plus",
    display_name: "Baofeng UV-28Plus",
    short: "UV-28Plus",
    ident: IDENT_COLORPRO,
    m_len: 7,
    send: SEND_ROW1,
    power: POWER_HLM,
    bands: BANDS_UV21,
    am: true,
    chirp_models: &["UV-28Plus"],
    file_prefix: "uv28plus",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv17Pro = BaofengUv17Pro(&VARIANT);
