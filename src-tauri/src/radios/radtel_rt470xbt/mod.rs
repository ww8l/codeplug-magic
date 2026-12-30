//! Radtel RT-470X BT (`driver_key = "radtel_rt470xbt"`) — Experimental (#168).
//!
//! CHIRP `RT470XPlusRadio` (`chirp/drivers/mml_jc8810.py`): the RT-470X Plus with Bluetooth.
//! No Radtel program for it could be had, so it rests on CHIRP and on the RT-470X.
//! Its `F` answer is the first half of an RT-900's.
//!
//! Everything else is the RT-470 family's code in `radios/radtel_rt470`, ported
//! from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/radtel-rt470-family.md`.

use crate::radios::radtel_rt470::{RadtelRt470, Variant, IDENT_81, REGIONS_RT470};

pub(crate) static VARIANT: Variant = Variant {
    key: "radtel_rt470xbt",
    display_name: "Radtel RT-470X BT",
    short: "RT-470X BT",
    ident: IDENT_81,
    fingerprints: &[
        [0x01, 0x36, 0x01, 0x80, 0x04, 0x00, 0x05, 0x20],
    ],
    channels: 256,
    image_len: 0xB300,
    chirp_len: 0xB300,
    regions: REGIONS_RT470,
    middle_power: true,
    bands: &[(18.0, 999.9999)],
    old_firmware_holds_less: false,
    chirp_models: &["RT-470X_BT"],
    file_prefix: "rt470xbt",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt470 = RadtelRt470(&VARIANT);
