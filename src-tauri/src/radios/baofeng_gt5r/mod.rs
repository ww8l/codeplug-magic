//! Baofeng GT-5R (`driver_key = "baofeng_gt5r"`) — Experimental (#168).
//!
//! CHIRP `RadioddityGT5RRadio`: a UV-5R that transmits only on 144-148 and
//! 420-450 MHz. Same magics as the UV-5R; a channel outside those bands is
//! programmed receive-only (CHIRP's duplex "off").
//!
//! Everything else is the hardware-proven UV-5R session in
//! `radios/baofeng_uv5r` (identify, download, back up, patch, upload, read
//! back), ported from CHIRP's `chirp/drivers/uv5r.py` (GPLv2-or-later, by Dan
//! Smith and the CHIRP contributors). Nobody here owns one: nothing about this
//! model has been confirmed on a radio, so it ships Experimental and the app
//! warns before every write. See `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_291, MAGIC_ORIG};

pub(crate) static BAOFENG_GT5R: Variant = Variant {
    key: "baofeng_gt5r",
    display_name: "Baofeng GT-5R",
    short: "GT-5R",
    idents: &[MAGIC_291, MAGIC_ORIG],
    aux_block: true,
    power: Power::HighLow,
    name_len: 7,
    chirp: Chirp::Uv5r,
    orig_by_firmware: true,
    chirp_models: &["GT-5R"],
    file_prefix: "gt5r",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&BAOFENG_GT5R);
