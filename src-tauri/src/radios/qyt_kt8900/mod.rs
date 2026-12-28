//! QYT KT8900 (`driver_key = "qyt_kt8900"`) — Experimental (#168).
//!
//! CHIRP `KT9800` (`chirp/drivers/btech.py`): the first two-band QYT, also sold as the Juentai JT-6188 Mini and Sainsonic
//! GT-890.
//!
//! Everything else is the family's code in `radios/btech_uv25x2`, ported from
//! CHIRP (GPLv2-or-later, by Pavel Milanes, Jim Unroe and the CHIRP
//! contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/btech-uv25x2-family.md`.

use crate::radios::btech_uv25x2::{
    BtechUv25x2, Layout, Variant, BANDS_QYT_2, MAGIC_KT8900,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "qyt_kt8900",
    display_name: "QYT KT8900",
    short: "KT8900",
    layout: Layout::Mono,
    magic: MAGIC_KT8900,
    fingerprints: &[
        "M29154", "M2C234", "M2G1F4", "M2G2F4", "M2G304", "M2G314", "M2G424", "M27184",
        "M2C194",
    ],
    read_block: 0x40,
    bands: BANDS_QYT_2,
    chirp_models: &["KT8900", "JT-6188 Mini", "GT-890"],
    file_prefix: "kt8900",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BtechUv25x2 = BtechUv25x2(&VARIANT);
