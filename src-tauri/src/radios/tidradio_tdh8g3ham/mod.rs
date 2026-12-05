//! TIDRADIO TD-H8 3rd Gen HAM (`driver_key = "tidradio_tdh8g3ham"`) — Experimental (#168).
//!
//! CHIRP `TDH8_3rd_Gen_HAM` (`chirp/drivers/tdh8.py`). The HAM-locked third-generation TD-H8: ident `P31185`, transmit on 144-149 and 420-451 MHz only (CHIRP adds 222-225 when the radio's TX-220 switch is on, which this app does not assume), receive 18-136 (AM in the air band), 150-420 and 451-600 MHz.
//!
//! Everything else is the TD-H8 family's session code in `radios/tidradio_tdh8`,
//! ported from CHIRP (GPLv2-or-later, by the CHIRP contributors). Nobody here
//! owns one: nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/tidradio-tdh8-family.md`.

use crate::radios::tidradio_tdh8::{
    TidradioTdh8, Variant, IDENT_HAM, LAYOUT_H3, MAGIC_H8_G3, POWER_LMH,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "tidradio_tdh8g3ham",
    display_name: "TIDRADIO TD-H8 3rd Gen HAM",
    short: "TD-H8 3rd Gen HAM",
    magic: MAGIC_H8_G3,
    ident: IDENT_HAM,
    layout: &LAYOUT_H3,
    power: POWER_LMH,
    am: true,
    chirp_models: &["TD-H8-HAM"],
    file_prefix: "tdh8g3ham",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: TidradioTdh8 = TidradioTdh8(&VARIANT);
