//! Baofeng UV-6 (`driver_key = "baofeng_uv6"`) — Experimental (#168).
//!
//! CHIRP `BaofengUV6Radio` (UV-6 / UV-7): no aux block, so a 0x1808-byte image,
//! no power-on message or band limits, and a settings list of its own.
//!
//! Everything else is the hardware-proven UV-5R session in
//! `radios/baofeng_uv5r` (identify, download, back up, patch, upload, read
//! back), ported from CHIRP's `chirp/drivers/uv5r.py` (GPLv2-or-later, by Dan
//! Smith and the CHIRP contributors). Nobody here owns one: nothing about this
//! model has been confirmed on a radio, so it ships Experimental and the app
//! warns before every write. See `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_UV6, MAGIC_UV6_ORIG};

pub(crate) static BAOFENG_UV6: Variant = Variant {
    key: "baofeng_uv6",
    display_name: "Baofeng UV-6",
    short: "UV-6",
    idents: &[MAGIC_UV6, MAGIC_UV6_ORIG],
    aux_block: false,
    power: Power::HighLow,
    name_len: 7,
    chirp: Chirp::Uv5r,
    orig_by_firmware: false,
    chirp_models: &["UV-6"],
    file_prefix: "uv6",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&BAOFENG_UV6);
