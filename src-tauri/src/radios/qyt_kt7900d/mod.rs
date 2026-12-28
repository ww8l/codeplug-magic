//! QYT KT7900D (`driver_key = "qyt_kt7900d"`) — Experimental (#168).
//!
//! CHIRP `KT7900D` (`chirp/drivers/btech.py`): the four-band QYT, also sold as the Radioddity QB25 and Surecom S-KT8900D.
//!
//! Everything else is the family's code in `radios/btech_uv25x2`, ported from
//! CHIRP (GPLv2-or-later, by Pavel Milanes, Jim Unroe and the CHIRP
//! contributors). Nobody here owns one: nothing about this model has been
//! confirmed on a radio, so it ships Experimental and the app warns before every
//! write. See `docs/radios/btech-uv25x2-family.md`.

use crate::radios::btech_uv25x2::{
    BtechUv25x2, Layout, Variant, BANDS_QYT_4, MAGIC_KT8900D,
};

pub(crate) static VARIANT: Variant = Variant {
    key: "qyt_kt7900d",
    display_name: "QYT KT7900D",
    short: "KT7900D",
    layout: Layout::Color,
    magic: MAGIC_KT8900D,
    fingerprints: &[
        "VC4004", "VC4284", "VC4264", "VC4114", "VC4104", "VC4254", "VC5264", "VC9204",
        "VC9214", "VC5302", "VC5254", "QB-25",
    ],
    read_block: 0x40,
    bands: BANDS_QYT_4,
    chirp_models: &["KT7900D", "QB25", "S-KT8900D"],
    file_prefix: "kt7900d",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BtechUv25x2 = BtechUv25x2(&VARIANT);
