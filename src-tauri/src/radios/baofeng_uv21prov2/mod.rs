//! Baofeng UV-21Pro V2 (`driver_key = "baofeng_uv21prov2"`) — Experimental (#168).
//!
//! CHIRP `UV21ProV2` (`chirp/drivers/baofeng_uv17Pro.py`): the UV-17Pro with AM and CHIRP's receive-only ranges named (108-136, 350-390, 480-520 MHz).
//!
//! Everything else is the UV-17Pro family's session code in
//! `radios/baofeng_uv17pro`, ported from CHIRP (GPLv2-or-later, by Sander van
//! der Wel, Jim Unroe and the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv17pro-family.md`.

use crate::radios::baofeng_uv17pro::{
    BaofengUv17Pro, Variant, BANDS_UV21, IDENT_NORMAL, POWER_HL, SEND_ROW1,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "baofeng_uv21prov2",
    display_name: "Baofeng UV-21Pro V2",
    short: "UV-21Pro V2",
    ident: IDENT_NORMAL,
    m_len: 15,
    send: SEND_ROW1,
    power: POWER_HL,
    bands: BANDS_UV21,
    am: true,
    chirp_models: &["UV-21ProV2"],
    file_prefix: "uv21prov2",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv17Pro = BaofengUv17Pro(&VARIANT);
