//! Baofeng UV-25 (`driver_key = "baofeng_uv25"`) — Experimental (#168).
//!
//! CHIRP `UV25` (`chirp/drivers/baofeng_uv17Pro.py`): the UV-17Pro under another name,
//! except power. CHIRP gives it High / Low; Baofeng's own T6UV programmer gives
//! "UV25" three levels and so does its manual (TXP High / Middle / Low), so it
//! is High / Medium / Low here, stored as the 5RM's (Tim, 2026-12-04).
//!
//! Everything else is the UV-17Pro family's session code in
//! `radios/baofeng_uv17pro`, ported from CHIRP (GPLv2-or-later, by Sander van
//! der Wel, Jim Unroe and the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv17pro-family.md`.

use crate::radios::baofeng_uv17pro::{
    BaofengUv17Pro, Variant, BANDS_UV17PRO, IDENT_NORMAL, POWER_HLM, SEND_ROW1,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "baofeng_uv25",
    display_name: "Baofeng UV-25",
    short: "UV-25",
    ident: IDENT_NORMAL,
    m_len: 15,
    send: SEND_ROW1,
    power: POWER_HLM,
    bands: BANDS_UV17PRO,
    am: false,
    chirp_models: &["UV-25"],
    file_prefix: "uv25",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv17Pro = BaofengUv17Pro(&VARIANT);
