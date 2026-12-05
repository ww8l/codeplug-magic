//! Radtel RT-730 (`driver_key = "radtel_rt730"`) — Experimental (#168).
//!
//! CHIRP `RT730` (`chirp/drivers/tdh8.py`). Radtel's RT-730 on the TD-H8's protocol with a memory layout of its own: transmit 136-630 MHz, receive from 10 MHz (AM in the air band), Low / Mid / High as CHIRP lists it (inherited from the TD-H8; 1 / 4 / 8 W there). 199 channels, as CHIRP maps it.
//!
//! Everything else is the TD-H8 family's session code in `radios/tidradio_tdh8`,
//! ported from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here
//! owns one: nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/tidradio-tdh8-family.md`.

use crate::radios::tidradio_tdh8::{
    TidradioTdh8, Variant, IDENT_OPEN, LAYOUT_RT730, MAGIC_RT730, POWER_LMH,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "radtel_rt730",
    display_name: "Radtel RT-730",
    short: "RT-730",
    magic: MAGIC_RT730,
    ident: IDENT_OPEN,
    layout: &LAYOUT_RT730,
    power: POWER_LMH,
    am: true,
    chirp_models: &["RT-730"],
    file_prefix: "rt730",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: TidradioTdh8 = TidradioTdh8(&VARIANT);
