//! Radtel RT-470L (`driver_key = "radtel_rt470l"`) — Experimental (#168).
//!
//! CHIRP `RT470LRadio` (`chirp/drivers/mml_jc8810.py`): a 5 W RT-470 on narrower bands.
//!
//! Everything else is the RT-470 family's code in `radios/radtel_rt470`, ported
//! from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/radtel-rt470-family.md`.

use crate::radios::radtel_rt470::{RadtelRt470, Variant, IDENT_81, REGIONS_RT470L};

pub(crate) static VARIANT: Variant = Variant {
    key: "radtel_rt470l",
    display_name: "Radtel RT-470L",
    short: "RT-470L",
    ident: IDENT_81,
    fingerprints: &[
        [0x00, 0x00, 0x00, 0xFE, 0x00, 0x20, 0xAC, 0x04],
        [0x00, 0x00, 0x00, 0x20, 0x00, 0x20, 0xCC, 0x04],
        [0x00, 0x00, 0x00, 0x20, 0x00, 0x20, 0x07, 0x00],
        // V2.00A, V2.02A-V2.12A and V2.13A-V2.17A, for the newer RT-470L board.
        // Not in CHIRP for this model; read from that firmware, run in an emulator.
        [0x00, 0x00, 0x00, 0x28, 0x00, 0x20, 0xD4, 0x04],
        [0x00, 0x00, 0x00, 0x2C, 0x00, 0x20, 0xD8, 0x04],
        [0x00, 0x00, 0x00, 0x36, 0x00, 0x20, 0xDC, 0x04],
    ],
    channels: 256,
    image_len: 0xB740,
    chirp_len: 0xB300,
    regions: REGIONS_RT470L,
    middle_power: true,
    bands: &[(108.0, 179.0), (220.0, 260.0), (330.0, 520.0)],
    old_firmware_holds_less: false,
    chirp_models: &["RT-470L"],
    file_prefix: "rt470l",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt470 = RadtelRt470(&VARIANT);
