//! Baofeng UV-82 (`driver_key = "baofeng_uv82"`) — Experimental (#168).
//!
//! CHIRP `BaofengUV82Radio`: the UV-82 magic, two power levels, plus roger beep on receive, VFO/MR switching and single PTT.
//!
//! Everything else is the hardware-proven UV-5R session in
//! `radios/baofeng_uv5r` (identify, download, back up, patch, upload, read
//! back), ported from CHIRP's `chirp/drivers/uv5r.py` (GPLv2-or-later, by Dan
//! Smith and the CHIRP contributors). Nobody here owns one: nothing about this
//! model has been confirmed on a radio, so it ships Experimental and the app
//! warns before every write. See `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_UV82};

pub(crate) static BAOFENG_UV82: Variant = Variant {
    key: "baofeng_uv82",
    display_name: "Baofeng UV-82",
    short: "UV-82",
    idents: &[MAGIC_UV82],
    aux_block: true,
    power: Power::HighLow,
    name_len: 7,
    chirp: Chirp::Uv5r,
    orig_by_firmware: false,
    chirp_models: &["UV-82"],
    file_prefix: "uv82",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&BAOFENG_UV82);
