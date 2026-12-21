//! Radtel RT-900 BT (`driver_key = "radtel_rt900bt"`) — Experimental (#168).
//!
//! CHIRP `RT900BT` (`chirp/drivers/radtel_rt900.py`): 999 memories and Bluetooth.
//!
//! Everything else is the RT-900 family's code in `radios/radtel_rt900`, ported
//! from CHIRP (GPLv2-or-later, by Fred Trimble, Pavel Moravec, Jim Unroe and the
//! CHIRP contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/radtel-rt900-family.md`.

use crate::radios::radtel_rt900::{RadtelRt900, Variant, IDENT_BT80, REGIONS_RT900};

pub(crate) static VARIANT: Variant = Variant {
    key: "radtel_rt900bt",
    display_name: "Radtel RT-900 BT",
    short: "RT-900 BT",
    ident: IDENT_BT80,
    channels: 999,
    regions: REGIONS_RT900,
    zone_names: None,
    zone_mode_at: None,
    old_firmware_holds_less: true,
    chirp_models: &["RT-900_BT"],
    file_prefix: "rt900bt",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt900 = RadtelRt900(&VARIANT);
