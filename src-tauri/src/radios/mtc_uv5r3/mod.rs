//! MTC UV-5R-3 (`driver_key = "mtc_uv5r3"`) — Experimental (#168).
//!
//! CHIRP `MTCUV5R3Radio` (`chirp/drivers/uv5x3.py`), a subclass of the BTECH
//! UV-5X3 with its own magic, its own firmware string (5R31709) and wider
//! bands (136-174, 200-260, 400-521 MHz). Everything else is the UV-5X3's
//! session and map in `radios/btech_uv5x3`. Ported from CHIRP (GPLv2-or-later,
//! by Jim Unroe and the CHIRP contributors). Nobody here owns one: nothing
//! about it has been confirmed on a radio, there is no CHIRP test image for
//! it and no manual was found, so it ships Experimental and the app warns
//! before every write. See `docs/radios/btech-uv5x3.md`.
//!
//! Not BTECH: on a radio whose aux memory matches the image, CHIRP's upload
//! writes 0x1E80-0x2000 instead of the UV-5X3's ranges, and so does this one.

use crate::radios::btech_uv5x3::{BtechUv5x3, Variant, MAGIC_UV5R3};

pub(crate) static VARIANT: Variant = Variant {
    key: "mtc_uv5r3",
    display_name: "MTC UV-5R-3",
    short: "UV-5R-3",
    magic: MAGIC_UV5R3,
    // CHIRP UV5R3_fp1.
    firmwares: &[b"5R31709"],
    btech: false,
    chirp_models: &["UV-5R-3"],
    file_prefix: "uv5r3",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BtechUv5x3 = BtechUv5x3(&VARIANT);
