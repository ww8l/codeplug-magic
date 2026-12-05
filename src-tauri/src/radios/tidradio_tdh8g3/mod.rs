//! TIDRADIO TD-H8 3rd Gen (`driver_key = "tidradio_tdh8g3"`) — Experimental (#168).
//!
//! CHIRP `TDH8_3rd_Gen` (`chirp/drivers/tdh8.py`). The third-generation TD-H8, on the TD-H3's memory layout: transmit 136-600 MHz, receive from 18 MHz (AM in the air band), Low / Mid / High (2 / 6 / 10 W). CHIRP saves it as a "TD-H8" with variant "G3"; its image is the TD-H3's length, not the earlier TD-H8's.
//!
//! Everything else is the TD-H8 family's session code in `radios/tidradio_tdh8`,
//! ported from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here
//! owns one: nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/tidradio-tdh8-family.md`.

use crate::radios::tidradio_tdh8::{
    TidradioTdh8, Variant, IDENT_OPEN, LAYOUT_H3, MAGIC_H8_G3, POWER_LMH,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "tidradio_tdh8g3",
    display_name: "TIDRADIO TD-H8 3rd Gen",
    short: "TD-H8 3rd Gen",
    magic: MAGIC_H8_G3,
    ident: IDENT_OPEN,
    layout: &LAYOUT_H3,
    power: POWER_LMH,
    am: true,
    chirp_models: &["TD-H8"],
    file_prefix: "tdh8g3",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: TidradioTdh8 = TidradioTdh8(&VARIANT);
