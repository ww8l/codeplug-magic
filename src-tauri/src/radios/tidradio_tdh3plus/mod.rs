//! TIDRADIO TD-H3 Plus (`driver_key = "tidradio_tdh3plus"`).
//!
//! The TD-H3's clone session and channel layout, plus an AM bit per channel, a
//! block of menu settings at 0x1F29-0x1F37 and more memory at 0x3000-0x313F.
//! The map is from the beta of CHIRP's `tdh8.py` in chirpmyradio.com issue 12216
//! (GPLv2-or-later, by Fred Trimble and the CHIRP contributors; firmware 1.0.50).
//! The session code is the TD-H8 family's (`radios/tidradio_tdh8`).
//!
//! Confirmed on a real one (firmware 1.0.53, 2026-12-19): the handshake, the
//! read of the whole 0x3140, that the channel records decode, and writes of one
//! power-on line and four channels (AM, Low, High, minus offset with a tone),
//! each read back and seen on its screen after a power cycle. A whole codeplug
//! with settings, and a restore, followed on 2026-12-20: Hardware verified, on
//! Tim's radio. What has not been checked is in
//! docs/radios/tidradio-tdh3plus.md.
//!
//! - It answers the TD-H3's magic with the TD-H3's ident. See
//!   `is_a_plain_td_h3` in the family module, and the TD-H3's restore.
//! - A write stops at 0x1F80. CHIRP's author found writes above 0x3000
//!   unreliable over a cable, so talkaround, call code, PTT delay, SMS and Morse
//!   are read into backups and are not on the form.

pub(crate) mod settings_table;

use crate::radios::tidradio_tdh8::{TidradioTdh8, Variant, IDENT_OPEN, LAYOUT_H3PLUS};

/// Low 0 and High 1, as CHIRP's beta has it and as the radio's screen shows
/// them (2026-12-19). A stored 2, which the TD-H3 driver leaves, also shows High.
/// On the TD-H3 1 is Mid and 2 is High. Output power was not measured on the Plus.
const POWER_LH: &[&str] = &["Low", "High"];

pub(crate) static VARIANT: Variant = Variant {
    key: "tidradio_tdh3plus",
    display_name: "TIDRADIO TD-H3 Plus",
    short: "TD-H3 Plus",
    magic: crate::radios::tidradio_tdh3::MAGIC,
    ident: IDENT_OPEN,
    layout: &LAYOUT_H3PLUS,
    power: POWER_LH,
    am: true,
    chirp_models: &["TD-H3-Plus"],
    file_prefix: "tdh3plus",
    hardware_verified: true,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: TidradioTdh8 = TidradioTdh8(&VARIANT);

#[cfg(test)]
mod hw_ladder;
#[cfg(test)]
mod tests;
