//! BTECH UV-50X2 Gen 2 (`driver_key = "btech_uv50x2g2"`) — Experimental (#168).
//!
//! CHIRP `UV50X2_G2` (`chirp/drivers/btech.py`): the UV-50X2 with VOX and an earphone menu.
//!
//! ⚠ The first generation (`btech_uv50x2`) answers with the same fingerprint, so
//! neither CHIRP nor this app can tell which one is on the cable. The channels are
//! the same on both; a handful of settings are not.
//!
//! Everything else is the family's code in `radios/btech_uv25x2`, ported from
//! CHIRP (GPLv2-or-later, by Pavel Milanes, Jim Unroe and the CHIRP
//! contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/btech-uv25x2-family.md`.

use crate::radios::btech_uv25x2::{
    BtechUv25x2, Layout, Variant, BANDS_BTECH_2, MAGIC_UV25X2,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "btech_uv50x2g2",
    display_name: "BTECH UV-50X2 Gen 2",
    short: "UV-50X2 Gen 2",
    layout: Layout::Color,
    magic: MAGIC_UV25X2,
    fingerprints: &["UC2M12"],
    read_block: 0x40,
    bands: BANDS_BTECH_2,
    chirp_models: &["UV-50X2_G2"],
    file_prefix: "uv50x2g2",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BtechUv25x2 = BtechUv25x2(&VARIANT);
