//! Baofeng UV-S9X3 (`driver_key = "baofeng_uvs9x3"`) — Experimental (#168).
//!
//! CHIRP `UVS9X3` (`chirp/drivers/baofeng_wp970i.py`): the UV-S9X3 magic (byte for byte the UV-5R's 291 magic), tri-band, High / Low stored as 0 / 2.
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

pub(crate) static BAOFENG_UVS9X3: Variant = Variant {
    key: "baofeng_uvs9x3",
    display_name: "Baofeng UV-S9X3",
    short: "UV-S9X3",
    idents: &[MAGIC_UVS9X3],
    aux_block: true,
    power: Power::HighLowAt2,
    name_len: 7,
    chirp: Chirp::Wp970i,
    orig_by_firmware: false,
    chirp_models: &["UV-S9X3"],
    file_prefix: "uvs9x3",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&BAOFENG_UVS9X3);
