//! Kenwood TM-D710G (`driver_key = "kenwood_tmd710g"`) — Experimental (#168).
//!
//! The TM-D710 with a GPS receiver, menus renumbered (5xx is GPS, 9xx is what
//! the A keeps in 5xx) and a larger image with 24-bit addresses. Memories and
//! the 42 `MU` parameters go over the same live commands as the A, in
//! `radios/kenwood_tmd710`; the image has its own map.
//!
//! CHIRP has two drivers for it: the live-mode one in `kenwood_live.py` (Dan
//! Smith) and the clone-mode one in `tmd710.py` (Dan Smith, Rick DeWitt), both
//! GPLv3. Nobody here owns one: nothing about it has been confirmed on a radio,
//! and the app warns before every write. See
//! `docs/radios/kenwood-tmd710g-tmv71.md`.

use crate::radios::kenwood_tmd710::{
    image::Wire,
    image_settings::{TMD710G_IMAGE_FIELDS, W},
    settings::TMD710G_SETTINGS_FIELDS,
    KenwoodTmD710, Variant,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "kenwood_tmd710g",
    display_name: "Kenwood TM-D710G",
    model: "TM-D710G",
    name_len: 8,
    uppercase_names: false,
    bauds: &[57_600, 9_600, 19_200, 38_400],
    port_help: "The cable goes in the PC port on the rear of the TX/RX unit, not the COM port on \
                the operation panel. Menu 920 (PC PORT BAUDRATE) sets its speed; any of the four \
                works.",
    menu_fields: TMD710G_SETTINGS_FIELDS,
    image_fields: TMD710G_IMAGE_FIELDS,
    windows: &[W::Common, W::Config, W::AprsG],
    wire: Wire::Long,
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: KenwoodTmD710 = KenwoodTmD710(&VARIANT);
