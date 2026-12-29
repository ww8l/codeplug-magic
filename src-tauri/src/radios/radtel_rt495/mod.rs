//! Radtel RT-495 (`driver_key = "radtel_rt495"`) — Experimental (#168).
//!
//! CHIRP `RT495Radio` (`chirp/drivers/mml_jc8810.py`): the RT-630 in another case.
//!
//! Everything else is the RT-470 family's code in `radios/radtel_rt470`, ported
//! from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/radtel-rt470-family.md`.

use crate::radios::radtel_rt470::{RadtelRt470, Variant, IDENT_81, REGIONS_RT630};

pub(crate) static VARIANT: Variant = Variant {
    key: "radtel_rt495",
    display_name: "Radtel RT-495",
    short: "RT-495",
    ident: IDENT_81,
    fingerprints: &[
        [0x00, 0x00, 0x00, 0x24, 0x00, 0x20, 0xD0, 0x04],
        [0x00, 0x00, 0x00, 0x32, 0x00, 0x20, 0xD8, 0x04],
    ],
    channels: 256,
    image_len: 0xB740,
    chirp_len: 0xB740,
    regions: REGIONS_RT630,
    middle_power: true,
    bands: &[(18.0, 660.0), (840.0, 999.9999)],
    old_firmware_holds_less: false,
    chirp_models: &["RT-495"],
    file_prefix: "rt495",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt470 = RadtelRt470(&VARIANT);
