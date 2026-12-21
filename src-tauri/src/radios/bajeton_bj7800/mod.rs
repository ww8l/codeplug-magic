//! Bajeton BJ7800 (`driver_key = "bajeton_bj7800"`) — Experimental (#168).
//!
//! CHIRP `BJ7800` (`chirp/drivers/radtel_rt900.py`): the RT-920 with 960 memories in 15 fixed zones of 64.
//!
//! Everything else is the RT-900 family's code in `radios/radtel_rt900`, ported
//! from CHIRP (GPLv2-or-later, by Fred Trimble, Pavel Moravec, Jim Unroe and the
//! CHIRP contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/radtel-rt900-family.md`.

use crate::radios::radtel_rt900::{RadtelRt900, Variant, IDENT_BT11, REGIONS_BJ7800};

pub(crate) static VARIANT: Variant = Variant {
    key: "bajeton_bj7800",
    display_name: "Bajeton BJ7800",
    short: "BJ7800",
    ident: IDENT_BT11,
    channels: 960,
    regions: REGIONS_BJ7800,
    zone_names: Some((0xC800, 15)),
    zone_mode_at: None,
    old_firmware_holds_less: false,
    chirp_models: &["BJ7800"],
    file_prefix: "bj7800",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt900 = RadtelRt900(&VARIANT);
