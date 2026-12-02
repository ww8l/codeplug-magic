//! Baofeng UV-9G (`driver_key = "baofeng_uv9g"`) — Experimental (#168).
//!
//! CHIRP `UV9G` (`chirp/drivers/baofeng_wp970i.py`): its own magic, High / Med / Low (5 / 1 / 0.5 W). Sold for GMRS; CHIRP treats it as full-band (`_gmrs = False`). Power follows Baofeng's own programmer, not CHIRP: High / Low, stored 0 / 1, with VFO power in bit 7 (Tim, 2026-12-02; see the family doc).
//!
//! The radio-address map is the UV-5R's, so everything else is the
//! hardware-proven UV-5R session in `radios/baofeng_uv5r` (identify, download,
//! back up, patch, upload, read back). The model's map and its differences are
//! ported from CHIRP's `baofeng_wp970i.py` and `baofeng_common.py`
//! (GPLv2-or-later, by Jim Unroe and the CHIRP contributors). Nobody here owns
//! one: nothing about this model has been confirmed on a radio, so it ships
//! Experimental and the app warns before every write. See
//! `docs/radios/baofeng-uv5r-family.md`.

use crate::radios::baofeng_uv5r::{BaofengUv5r, Chirp, Power, Variant, MAGIC_UV9G};

pub(crate) static BAOFENG_UV9G: Variant = Variant {
    key: "baofeng_uv9g",
    display_name: "Baofeng UV-9G",
    short: "UV-9G",
    idents: &[MAGIC_UV9G],
    aux_block: true,
    power: Power::HighLow,
    name_len: 7,
    chirp: Chirp::Wp970i,
    orig_by_firmware: false,
    chirp_models: &["UV-9G"],
    file_prefix: "uv9g",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&BAOFENG_UV9G);
