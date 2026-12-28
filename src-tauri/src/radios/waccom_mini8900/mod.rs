//! WACCOM MINI-8900 (`driver_key = "waccom_mini8900"`) — Experimental (#168).
//!
//! CHIRP `MINI8900` (`chirp/drivers/btech.py`): also sold as the Juentai JT-6188 Plus.
//!
//! Everything else is the family's code in `radios/btech_uv25x2`, ported from
//! CHIRP (GPLv2-or-later, by Pavel Milanes, Jim Unroe and the CHIRP
//! contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/btech-uv25x2-family.md`.

use crate::radios::btech_uv25x2::{
    BtechUv25x2, Layout, Variant, BANDS_QYT_2, MAGIC_MINI8900,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "waccom_mini8900",
    display_name: "WACCOM MINI-8900",
    short: "MINI-8900",
    layout: Layout::Mono,
    magic: MAGIC_MINI8900,
    fingerprints: &["M28854"],
    read_block: 0x40,
    bands: BANDS_QYT_2,
    chirp_models: &["MINI-8900", "JT-6188 Plus"],
    file_prefix: "mini8900",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BtechUv25x2 = BtechUv25x2(&VARIANT);
