//! Yaesu FT-1D (`driver_key = "yaesu_ft1d"`) — Experimental (#168).
//!
//! CHIRP `FT1Radio` (`chirp/drivers/ft1d.py`, token `AH44M`), the family's
//! first model. Its card file is the FT2D's — 131072 bytes in two halves,
//! checksum at `0x1FF00`, no model token (Yaesu's ADMS-6, decompiled) — but its
//! names are in Yaesu's own character table rather than ASCII, and it has no
//! vibrator, so the APRS vibrate settings are not offered. The family code is
//! the FT5D's, in `radios/yaesu_ft5d` ([`YaesuFtFamily`]). Nobody here owns
//! one: nothing about this model has been confirmed on a radio. See
//! `docs/radios/yaesu-ft3d-family.md`.

use crate::radios::yaesu_ft5d::family::YaesuFtFamily;
use crate::radios::yaesu_ft5d::sd_image::{Charset, Container, Variant};
use crate::radios::yaesu_ft5d::settings::{SF, SK};

pub(crate) static VARIANT: Variant = Variant {
    key: "yaesu_ft1d",
    short: "FT-1D",
    display_name: "Yaesu FT-1D",
    export_format: "yaesu_ft1d_sd",
    folder: "FT1D",
    container: Container::Split,
    model_prefix: None,
    charset: Charset::Yaesu,
    settings_skip: &["aprs-vibrate-msg", "aprs-vibrate-grp", "aprs-vibrate-bln"],
    settings_override: &[
        // LCD CONTRAST is a whole byte, Level 1 = 17 on the FT-1D: ADMS-6
        // `SetForm` (`setModeLcdContrast - 17`) on SetMode+137 — two lower than
        // the FT2D's 19. CHIRP (and the FT5D table) read a 4-bit field instead.
        SF {
            key: "scan-settings-lcd-contrast",
            byte: 0x04C9,
            kind: SK::Enum { width: 1, labels: &[(17, "Level 1"), (18, "Level 2"), (19, "Level 3"), (20, "Level 4"), (21, "Level 5"), (22, "Level 6"), (23, "Level 7"), (24, "Level 8"), (25, "Level 9"), (26, "Level 10"), (27, "Level 11"), (28, "Level 12"), (29, "Level 13"), (30, "Level 14"), (31, "Level 15")] },
        },
        // AMS TX MODE keeps CHIRP's FT-1D list (1 = TX DIGITAL). The shared
        // table's 2 = TX FM / 3 = TX DN is ADMS-8's and ADMS-11's, for the FT2D
        // and FT3D; ADMS-6 never reads this byte (Digital+178), so nothing
        // says the FT-1D's firmware shares that list. CHIRP's FT-1D driver is
        // the only source there is.
        SF {
            key: "digital-settings-ams-tx-mode",
            byte: 0xCF72,
            kind: SK::EnumBits { shift: 0, bits: 2, labels: &[(0, "TX Auto"), (1, "TX DIGITAL"), (2, "TX FM")] },
        },
    ],
};

pub(crate) static DRIVER: YaesuFtFamily = YaesuFtFamily(&VARIANT);
