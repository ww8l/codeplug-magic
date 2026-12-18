//! Kenwood TM-V71 (`driver_key = "kenwood_tmv71"`) — Experimental (#168).
//!
//! The TM-D710 without the APRS panel: the same `ME`/`MN`/`MU` commands and the
//! same 16-bit program mode, so everything but this description is in
//! `radios/kenwood_tmd710`. What differs is the name it answers to `ID`, six
//! uppercase characters per memory name, and a PC port that ships at 9600.
//!
//! CHIRP registers it as a subclass of its live-mode TM-D710
//! (`chirp/drivers/kenwood_live.py`, GPLv3, by Dan Smith). Nobody here owns
//! one: nothing about it has been confirmed on a radio, and the app warns
//! before every write. See `docs/radios/kenwood-tmd710g-tmv71.md`.

use crate::radios::kenwood_tmd710::{
    image::Wire,
    image_settings::{TMV71_IMAGE_FIELDS, W},
    settings::TMV71_SETTINGS_FIELDS,
    KenwoodTmD710, Variant,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "kenwood_tmv71",
    display_name: "Kenwood TM-V71",
    model: "TM-V71",
    name_len: 6,
    uppercase_names: true,
    // Menu 519: 9600 from the factory. 57600 first, since a speed the operator
    // chose is usually that one.
    bauds: &[57_600, 9_600, 19_200, 38_400],
    port_help: "The cable goes in the PC port on the rear of the radio. Menu 519 (PC.SPD) sets \
                its speed; any of the four works.",
    menu_fields: TMV71_SETTINGS_FIELDS,
    image_fields: TMV71_IMAGE_FIELDS,
    windows: &[W::Common, W::Config],
    wire: Wire::Word,
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: KenwoodTmD710 = KenwoodTmD710(&VARIANT);
