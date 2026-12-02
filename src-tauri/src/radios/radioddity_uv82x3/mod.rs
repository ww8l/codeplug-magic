//! Radioddity UV-82X3 (`driver_key = "radioddity_uv82x3"`) — Experimental (#168).
//!
//! CHIRP `Radioddity82X3Radio`, a UV-82 with a 1.25 m band: the UV-82 magic and
//! the UV-82's settings.
//!
//! Everything else is the hardware-proven UV-5R session in
//! `radios/baofeng_uv5r` (identify, download, back up, patch, upload, read
//! back), ported from CHIRP's `chirp/drivers/uv5r.py` (GPLv2-or-later, by Dan
//! Smith and the CHIRP contributors). Nobody here owns one: nothing about this
//! model has been confirmed on a radio, so it ships Experimental and the app
//! warns before every write. See `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_UV82};

pub(crate) static RADIODDITY_UV82X3: Variant = Variant {
    key: "radioddity_uv82x3",
    display_name: "Radioddity UV-82X3",
    short: "UV-82X3",
    idents: &[MAGIC_UV82],
    aux_block: true,
    power: Power::HighLow,
    name_len: 7,
    chirp: Chirp::Uv5r,
    orig_by_firmware: false,
    chirp_models: &["UV-82X3"],
    file_prefix: "uv82x3",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&RADIODDITY_UV82X3);
