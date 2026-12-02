//! Baofeng BF-F8HP (`driver_key = "baofeng_bff8hp"`) — Experimental (#168).
//!
//! CHIRP `BaofengBFF8HPRadio` (aliases include Radioddity GA-5S, Baofeng UV-5XP,
//! TIDRADIO TD-UV5R TriPower): the UV-5R's 291 magic or the A58 one, three power
//! levels. It answers the same magic as the UV-5R, so the app cannot tell the
//! two apart; the operator's choice of model is what decides the power levels.
//!
//! Everything else is the hardware-proven UV-5R session in
//! `radios/baofeng_uv5r` (identify, download, back up, patch, upload, read
//! back), ported from CHIRP's `chirp/drivers/uv5r.py` (GPLv2-or-later, by Dan
//! Smith and the CHIRP contributors). Nobody here owns one: nothing about this
//! model has been confirmed on a radio, so it ships Experimental and the app
//! warns before every write. See `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_291, MAGIC_A58};

pub(crate) static BAOFENG_BFF8HP: Variant = Variant {
    key: "baofeng_bff8hp",
    display_name: "Baofeng BF-F8HP",
    short: "BF-F8HP",
    idents: &[MAGIC_291, MAGIC_A58],
    aux_block: true,
    power: Power::HighMedLow,
    name_len: 7,
    chirp: Chirp::Uv5r,
    orig_by_firmware: false,
    chirp_models: &["BF-F8HP", "RT5(tri-power)", "GA-5S", "UV-5XP", "TI-F8+", "UV-5R Pro", "TS-T9+", "TD-UV5R TriPower"],
    file_prefix: "bff8hp",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&BAOFENG_BFF8HP);
