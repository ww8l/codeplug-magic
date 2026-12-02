//! Baofeng 5RX (`driver_key = "baofeng_5rx"`) — Experimental (#168).
//!
//! CHIRP `BF5RXRadio` (`chirp/drivers/baofeng_wp970i.py`): the UV-S9X3 magic, the UV-S9X3's map, and a wider receiver (108-136 and 350-390 MHz as well). High / Low stored as 0 / 2.
//!
//! The radio-address map is the UV-5R's, so everything else is the
//! hardware-proven UV-5R session in `radios/baofeng_uv5r` (identify, download,
//! back up, patch, upload, read back). The model's map and its differences are
//! ported from CHIRP's `baofeng_wp970i.py` and `baofeng_common.py`
//! (GPLv2-or-later, by Jim Unroe and the CHIRP contributors). Nobody here owns
//! one: nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_UVS9X3};

pub(crate) static BAOFENG_5RX: Variant = Variant {
    key: "baofeng_5rx",
    display_name: "Baofeng 5RX",
    short: "5RX",
    idents: &[MAGIC_UVS9X3],
    aux_block: true,
    power: Power::HighLowAt2,
    name_len: 7,
    chirp: Chirp::Wp970i,
    orig_by_firmware: false,
    chirp_models: &["5RX"],
    file_prefix: "5rx",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&BAOFENG_5RX);
