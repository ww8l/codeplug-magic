//! QYT KT8900D (`driver_key = "qyt_kt8900d"`) — Experimental (#168).
//!
//! CHIRP `KT8900D` (`chirp/drivers/btech.py`): the two-band color QYT. It is read 16 bytes at a time: CHIRP issue 11851 is a
//! radio that drops data from larger blocks.
//!
//! Everything else is the family's code in `radios/btech_uv25x2`, ported from
//! CHIRP (GPLv2-or-later, by Pavel Milanes, Jim Unroe and the CHIRP
//! contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/btech-uv25x2-family.md`.

use crate::radios::btech_uv25x2::{
    BtechUv25x2, Layout, Variant, BANDS_QYT_2, MAGIC_KT8900D,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "qyt_kt8900d",
    display_name: "QYT KT8900D",
    short: "KT8900D",
    layout: Layout::Color,
    magic: MAGIC_KT8900D,
    fingerprints: &["VC2002", "VC8632", "VC3402", "VC7062", "VC3062", "VC8192"],
    read_block: 0x10,
    bands: BANDS_QYT_2,
    chirp_models: &["KT8900D", "OTG Radio v1"],
    file_prefix: "kt8900d",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BtechUv25x2 = BtechUv25x2(&VARIANT);
