//! Baofeng UV-5RM Plus (`driver_key = "baofeng_uv5rmplus"`) — Experimental (#168).
//!
//! CHIRP `BaofengUV5RMPlus` (`chirp/drivers/baofeng_uv17Pro.py`): the 5RM with its own SEND frame (keystream row 13), pilot tone, send-ID delay and scramble.
//!
//! Everything else is the UV-17Pro family's session code in
//! `radios/baofeng_uv17pro`, ported from CHIRP (GPLv2-or-later, by Sander van
//! der Wel, Jim Unroe and the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv17pro-family.md`.

use crate::radios::baofeng_uv17pro::{
    BaofengUv17Pro, Variant, BANDS_FIVE, IDENT_NORMAL, POWER_HLM, SEND_ROW13,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "baofeng_uv5rmplus",
    display_name: "Baofeng UV-5RM Plus",
    short: "UV-5RM Plus",
    ident: IDENT_NORMAL,
    m_len: 15,
    send: SEND_ROW13,
    power: POWER_HLM,
    bands: BANDS_FIVE,
    am: true,
    chirp_models: &["UV-5RM Plus"],
    file_prefix: "uv5rmplus",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv17Pro = BaofengUv17Pro(&VARIANT);
