//! Radtel RT-920 (`driver_key = "radtel_rt920"`) — Experimental (#168).
//!
//! CHIRP `RT920` (`chirp/drivers/radtel_rt900.py`): 990 memories in 10 fixed zones of 99, with zone names, and an AM / SSB receiver.
//!
//! Everything else is the RT-900 family's code in `radios/radtel_rt900`, ported
//! from CHIRP (GPLv2-or-later, by Fred Trimble, Pavel Moravec, Jim Unroe and the
//! CHIRP contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/radtel-rt900-family.md`.

use crate::radios::radtel_rt900::{RadtelRt900, Variant, IDENT_BT11, REGIONS_RT920};

pub(crate) static VARIANT: Variant = Variant {
    key: "radtel_rt920",
    display_name: "Radtel RT-920",
    short: "RT-920",
    ident: IDENT_BT11,
    channels: 990,
    regions: REGIONS_RT920,
    zone_names: Some((0xC800, 10)),
    zone_mode_at: Some(0x9028),
    old_firmware_holds_less: false,
    chirp_models: &["RT-920"],
    file_prefix: "rt920",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt900 = RadtelRt900(&VARIANT);
