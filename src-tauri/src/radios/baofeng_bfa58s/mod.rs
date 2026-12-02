//! Baofeng BF-A58S (`driver_key = "baofeng_bfa58s"`) — Experimental (#168).
//!
//! CHIRP `BFA58S` (`chirp/drivers/baofeng_wp970i.py`): the WP970I magic, tri-band (the 220 band and its limits), High / Low stored as 0 / 2. CHIRP's alias: Baofeng UV-82III.
//!
//! The radio-address map is the UV-5R's, so everything else is the
//! hardware-proven UV-5R session in `radios/baofeng_uv5r` (identify, download,
//! back up, patch, upload, read back). The model's map and its differences are
//! ported from CHIRP's `baofeng_wp970i.py` and `baofeng_common.py`
//! (GPLv2-or-later, by Jim Unroe and the CHIRP contributors). Nobody here owns
//! one: nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_WP970I};

pub(crate) static BAOFENG_BFA58S: Variant = Variant {
    key: "baofeng_bfa58s",
    display_name: "Baofeng BF-A58S",
    short: "BF-A58S",
    idents: &[MAGIC_WP970I],
    aux_block: true,
    power: Power::HighLowAt2,
    name_len: 7,
    chirp: Chirp::Wp970i,
    orig_by_firmware: false,
    chirp_models: &["BF-A58S", "UV-82III"],
    file_prefix: "bfa58s",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&BAOFENG_BFA58S);
