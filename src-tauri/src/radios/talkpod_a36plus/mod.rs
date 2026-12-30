//! Talkpod A36plus (`driver_key = "talkpod_a36plus"`) — Experimental (#168).
//!
//! CHIRP `A36plusRadio` (`chirp/drivers/mml_jc8810.py`): 512 memories (256 before firmware
//! V1.22), 5 W / 1 W. The one member of the family whose USB traffic was recorded.
//!
//! Everything else is the RT-470 family's code in `radios/radtel_rt470`, ported
//! from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/radtel-rt470-family.md`.

use crate::radios::radtel_rt470::{RadtelRt470, Variant, IDENT_37, REGIONS_A36};

pub(crate) static VARIANT: Variant = Variant {
    key: "talkpod_a36plus",
    display_name: "Talkpod A36plus",
    short: "A36plus",
    ident: IDENT_37,
    fingerprints: &[
        [0x00, 0x00, 0x00, 0x42, 0x00, 0x20, 0xF0, 0x04],
        [0x00, 0x00, 0x00, 0x5A, 0x00, 0x20, 0x08, 0x05],
        [0x00, 0x00, 0x00, 0x9E, 0x00, 0x20, 0x0C, 0x05],
        [0x00, 0x00, 0x00, 0xFA, 0x00, 0x20, 0x40, 0x05],
        [0x00, 0x00, 0x00, 0x9C, 0x00, 0x20, 0x04, 0x05],
    ],
    channels: 512,
    image_len: 0xB440,
    chirp_len: 0xB440,
    regions: REGIONS_A36,
    middle_power: false,
    bands: &[(108.0, 180.0), (200.0, 260.0), (350.0, 520.0)],
    old_firmware_holds_less: true,
    chirp_models: &["A36plus"],
    file_prefix: "a36plus",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt470 = RadtelRt470(&VARIANT);
