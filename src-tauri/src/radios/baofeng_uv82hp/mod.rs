//! Baofeng UV-82HP (`driver_key = "baofeng_uv82hp"`) — Experimental (#168).
//!
//! CHIRP `BaofengUV82HPRadio` (alias Tenway UV-82 Pro): the UV-82 magic, three
//! power levels, plus VFO/MR switching, single PTT and the tone-burst frequency.
//!
//! Everything else is the hardware-proven UV-5R session in
//! `radios/baofeng_uv5r` (identify, download, back up, patch, upload, read
//! back), ported from CHIRP's `chirp/drivers/uv5r.py` (GPLv2-or-later, by Dan
//! Smith and the CHIRP contributors). Nobody here owns one: nothing about this
//! model has been confirmed on a radio, so it ships Experimental and the app
//! warns before every write. See `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_UV82};

pub(crate) static BAOFENG_UV82HP: Variant = Variant {
    key: "baofeng_uv82hp",
    display_name: "Baofeng UV-82HP",
    short: "UV-82HP",
    idents: &[MAGIC_UV82],
    aux_block: true,
    power: Power::HighMedLow,
    name_len: 7,
    chirp: Chirp::Uv5r,
    orig_by_firmware: false,
    chirp_models: &["UV-82HP", "UV-82 Pro"],
    file_prefix: "uv82hp",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&BAOFENG_UV82HP);
