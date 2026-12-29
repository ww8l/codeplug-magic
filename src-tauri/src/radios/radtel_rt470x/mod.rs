//! Radtel RT-470X (`driver_key = "radtel_rt470x"`) — Experimental (#168).
//!
//! CHIRP `RT470XRadio` (`chirp/drivers/mml_jc8810.py`): the RT-470L on wider bands. CHIRP
//! gives it the one band 18-1000 MHz.
//!
//! Everything else is the RT-470 family's code in `radios/radtel_rt470`, ported
//! from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/radtel-rt470-family.md`.

use crate::radios::radtel_rt470::{RadtelRt470, Variant, IDENT_81, REGIONS_RT470L};

pub(crate) static VARIANT: Variant = Variant {
    key: "radtel_rt470x",
    display_name: "Radtel RT-470X",
    short: "RT-470X",
    ident: IDENT_81,
    fingerprints: &[
        [0x00, 0x00, 0x00, 0x20, 0x00, 0x20, 0xCC, 0x04],
        [0x00, 0x00, 0x00, 0x2C, 0x00, 0x20, 0xD8, 0x04],
        [0x00, 0x00, 0x00, 0x36, 0x00, 0x20, 0xDC, 0x04],
    ],
    channels: 256,
    image_len: 0xB740,
    chirp_len: 0xB300,
    regions: REGIONS_RT470L,
    middle_power: true,
    bands: &[(18.0, 999.9999)],
    old_firmware_holds_less: false,
    chirp_models: &["RT-470X"],
    file_prefix: "rt470x",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt470 = RadtelRt470(&VARIANT);
