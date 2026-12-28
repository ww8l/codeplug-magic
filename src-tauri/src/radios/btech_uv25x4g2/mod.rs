//! BTECH UV-25X4 Gen 2 (`driver_key = "btech_uv25x4g2"`) — Experimental (#168).
//!
//! CHIRP `UV25X4_G2` (`chirp/drivers/btech.py`): the UV-25X4 with VOX, an earphone menu and its own fingerprint.
//!
//! Everything else is the family's code in `radios/btech_uv25x2`, ported from
//! CHIRP (GPLv2-or-later, by Pavel Milanes, Jim Unroe and the CHIRP
//! contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/btech-uv25x2-family.md`.

use crate::radios::btech_uv25x2::{
    BtechUv25x2, Layout, Variant, BANDS_BTECH_4, MAGIC_UV25X4,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "btech_uv25x4g2",
    display_name: "BTECH UV-25X4 Gen 2",
    short: "UV-25X4 Gen 2",
    layout: Layout::Color,
    magic: MAGIC_UV25X4,
    fingerprints: &["UCB284"],
    read_block: 0x40,
    bands: BANDS_BTECH_4,
    chirp_models: &["UV-25X4_G2"],
    file_prefix: "uv25x4g2",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BtechUv25x2 = BtechUv25x2(&VARIANT);
