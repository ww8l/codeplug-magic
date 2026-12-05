//! Baofeng 5RM (`driver_key = "baofeng_5rm"`) — Experimental (#168).
//!
//! CHIRP `BF5RM` (`chirp/drivers/baofeng_uv17Pro.py`): High / Low / Medium (8 / 1 / 5 W), 15 signal codes, squelch 0-9, a four-step battery saver, AM.
//!
//! Everything else is the UV-17Pro family's session code in
//! `radios/baofeng_uv17pro`, ported from CHIRP (GPLv2-or-later, by Sander van
//! der Wel, Jim Unroe and the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv17pro-family.md`.

use crate::radios::baofeng_uv17pro::{
    BaofengUv17Pro, Variant, BANDS_FIVE, IDENT_NORMAL, POWER_HLM, SEND_ROW1,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "baofeng_5rm",
    display_name: "Baofeng 5RM",
    short: "5RM",
    ident: IDENT_NORMAL,
    m_len: 15,
    send: SEND_ROW1,
    power: POWER_HLM,
    bands: BANDS_FIVE,
    am: true,
    chirp_models: &["5RM"],
    file_prefix: "5rm",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv17Pro = BaofengUv17Pro(&VARIANT);
