//! Radtel RT-910 BT (`driver_key = "radtel_rt910bt"`) — Experimental (#168).
//!
//! CHIRP `RT910BT` (`chirp/drivers/radtel_rt900.py`): the RT-910 with Bluetooth and noise reduction.
//!
//! Everything else is the RT-900 family's code in `radios/radtel_rt900`, ported
//! from CHIRP (GPLv2-or-later, by Fred Trimble, Pavel Moravec, Jim Unroe and the
//! CHIRP contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/radtel-rt900-family.md`.

use crate::radios::radtel_rt900::{RadtelRt900, Variant, IDENT_BT80, REGIONS_RT910};

pub(crate) static VARIANT: Variant = Variant {
    key: "radtel_rt910bt",
    display_name: "Radtel RT-910 BT",
    short: "RT-910 BT",
    ident: IDENT_BT80,
    channels: 960,
    regions: REGIONS_RT910,
    zone_names: Some((0xA200, 15)),
    zone_mode_at: None,
    old_firmware_holds_less: false,
    chirp_models: &["RT-910_BT"],
    file_prefix: "rt910bt",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt900 = RadtelRt900(&VARIANT);
