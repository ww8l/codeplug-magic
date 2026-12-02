//! Radioddity UV-5G (`driver_key = "radioddity_uv5g"`) — Experimental (#168).
//!
//! CHIRP `RadioddityUV5GRadio`: a UV-5R with a magic of its own. CHIRP's test
//! image (`Radioddity_UV-5G.img`, firmware `HN5RV011`) is the one radio-authored
//! anchor for any model in this family.
//!
//! Everything else is the hardware-proven UV-5R session in
//! `radios/baofeng_uv5r` (identify, download, back up, patch, upload, read
//! back), ported from CHIRP's `chirp/drivers/uv5r.py` (GPLv2-or-later, by Dan
//! Smith and the CHIRP contributors). Nobody here owns one: nothing about this
//! model has been confirmed on a radio, so it ships Experimental and the app
//! warns before every write. See `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_UV5G};

pub(crate) static RADIODDITY_UV5G: Variant = Variant {
    key: "radioddity_uv5g",
    display_name: "Radioddity UV-5G",
    short: "UV-5G",
    idents: &[MAGIC_UV5G],
    aux_block: true,
    power: Power::HighLow,
    name_len: 7,
    chirp: Chirp::Uv5r,
    orig_by_firmware: true,
    chirp_models: &["UV-5G"],
    file_prefix: "uv5g",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&RADIODDITY_UV5G);
