//! Abbree AR-730 (`driver_key = "abbree_ar730"`) — Experimental (#168).
//!
//! CHIRP `AR730Radio` (`chirp/drivers/mml_jc8810.py`): the UV-A37 with VHF up to 180 MHz.
//!
//! Everything else is the RT-470 family's code in `radios/radtel_rt470`, ported
//! from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here owns one:
//! nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/radtel-rt470-family.md`.

use crate::radios::radtel_rt470::{RadtelRt470, Variant, IDENT_37, REGIONS_UVA37};

pub(crate) static VARIANT: Variant = Variant {
    key: "abbree_ar730",
    display_name: "Abbree AR-730",
    short: "AR-730",
    ident: IDENT_37,
    fingerprints: &[
        [0x00, 0x00, 0x00, 0xE4, 0x00, 0x20, 0x94, 0x04],
        [0x00, 0x00, 0x00, 0xE8, 0x00, 0x20, 0x98, 0x04],
    ],
    channels: 256,
    image_len: 0xB440,
    chirp_len: 0xB440,
    regions: REGIONS_UVA37,
    middle_power: false,
    bands: &[(108.0, 180.0), (200.0, 260.0), (350.0, 390.0), (400.0, 520.0)],
    old_firmware_holds_less: false,
    chirp_models: &["AR-730"],
    file_prefix: "ar730",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt470 = RadtelRt470(&VARIANT);
