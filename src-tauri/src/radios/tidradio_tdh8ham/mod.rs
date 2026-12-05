//! TIDRADIO TD-H8 HAM (`driver_key = "tidradio_tdh8ham"`) — Experimental (#168).
//!
//! CHIRP `TDH8_HAM` (`chirp/drivers/tdh8.py`). The HAM-locked TD-H8 (1st / 2nd generation): ident `P31185`, transmit on 144-149 and 420-451 MHz only, the rest of 136-174 / 400-521 MHz received. Low / Mid / High (1 / 4 / 8 W).
//!
//! Everything else is the TD-H8 family's session code in `radios/tidradio_tdh8`,
//! ported from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here
//! owns one: nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/tidradio-tdh8-family.md`.

use crate::radios::tidradio_tdh8::{
    TidradioTdh8, Variant, IDENT_HAM, LAYOUT_H8, MAGIC_H8, POWER_LMH,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "tidradio_tdh8ham",
    display_name: "TIDRADIO TD-H8 HAM",
    short: "TD-H8 HAM",
    magic: MAGIC_H8,
    ident: IDENT_HAM,
    layout: &LAYOUT_H8,
    power: POWER_LMH,
    am: false,
    chirp_models: &["TD-H8-HAM"],
    file_prefix: "tdh8ham",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: TidradioTdh8 = TidradioTdh8(&VARIANT);
