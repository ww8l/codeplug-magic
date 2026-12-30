//! Talkpod A36plus 8W (`driver_key = "talkpod_a36plus8w"`) — Experimental (#168).
//!
//! CHIRP `A36plus8wRadio` (`chirp/drivers/mml_jc8810.py`): the A36plus at 8 W / 1 W, with a few
//! more menus. Talkpod gives it 999 memories; this writes the 512 CHIRP does.
//!
//! Everything else is the RT-470 family's code in `radios/radtel_rt470`, ported
//! from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/radtel-rt470-family.md`.

use crate::radios::radtel_rt470::{RadtelRt470, Variant, IDENT_37, REGIONS_A36};

pub(crate) static VARIANT: Variant = Variant {
    key: "talkpod_a36plus8w",
    display_name: "Talkpod A36plus 8W",
    short: "A36plus 8W",
    ident: IDENT_37,
    fingerprints: &[
        [0x00, 0x00, 0x00, 0xFA, 0x00, 0x20, 0x40, 0x05],
        [0x00, 0x00, 0x00, 0xD8, 0x00, 0x20, 0x58, 0x05],
    ],
    channels: 512,
    image_len: 0xB440,
    chirp_len: 0xB440,
    regions: REGIONS_A36,
    middle_power: true,
    bands: &[(108.0, 180.0), (200.0, 260.0), (350.0, 520.0)],
    old_firmware_holds_less: false,
    chirp_models: &["A36plus_8w"],
    file_prefix: "a36plus8w",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt470 = RadtelRt470(&VARIANT);
