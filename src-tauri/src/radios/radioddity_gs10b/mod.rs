//! Radioddity GS-10B (`driver_key = "radioddity_gs10b"`) — Experimental (#168).
//!
//! CHIRP `RadioddityGS10B` (`chirp/drivers/radtel_rt900.py`): an RT-900 BT with 256 memories.
//!
//! Everything else is the RT-900 family's code in `radios/radtel_rt900`, ported
//! from CHIRP (GPLv2-or-later, by Fred Trimble, Pavel Moravec, Jim Unroe and the
//! CHIRP contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/radtel-rt900-family.md`.

use crate::radios::radtel_rt900::{RadtelRt900, Variant, IDENT_BT80, REGIONS_GS10B};

pub(crate) static VARIANT: Variant = Variant {
    key: "radioddity_gs10b",
    display_name: "Radioddity GS-10B",
    short: "GS-10B",
    ident: IDENT_BT80,
    channels: 256,
    regions: REGIONS_GS10B,
    zone_names: None,
    zone_mode_at: None,
    old_firmware_holds_less: false,
    chirp_models: &["GS-10B"],
    file_prefix: "gs10b",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: RadtelRt900 = RadtelRt900(&VARIANT);
