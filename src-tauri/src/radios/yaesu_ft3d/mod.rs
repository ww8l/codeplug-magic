//! Yaesu FT3D (`driver_key = "yaesu_ft3d"`) — Experimental (#168).
//!
//! CHIRP `FT3D` (`chirp/drivers/ft2d.py`, model token `AH72M`). The FT5D's
//! predecessor and the closest sibling: the same 130496-byte
//! `FT3D/BACKUP/BACKUP.dat`, the same u32 checksum in its last four bytes and
//! the token at `0x220` — all three read out of Yaesu's ADMS-11, which checks
//! the token when it loads a file. The family code is the FT5D's, in
//! `radios/yaesu_ft5d` ([`YaesuFtFamily`]). Nobody here owns one: nothing about
//! this model has been confirmed on a radio. See `docs/radios/yaesu-ft3d-family.md`.

use crate::radios::yaesu_ft5d::family::YaesuFtFamily;
use crate::radios::yaesu_ft5d::sd_image::{Charset, Container, Variant};
use crate::radios::yaesu_ft5d::settings::{SF, SK};

pub(crate) static VARIANT: Variant = Variant {
    key: "yaesu_ft3d",
    short: "FT3D",
    display_name: "Yaesu FT3D",
    export_format: "yaesu_ft3d_sd",
    folder: "FT3D",
    container: Container::Linear,
    model_prefix: Some(b"AH72"),
    charset: Charset::Ascii,
    // No LCD CONTRAST: Yaesu's ADMS-11 has no such setting for the FT3D's
    // colour screen, and never touches the byte CHIRP reads it from.
    //
    // No global DG-ID either: on the FT3D it is per memory and per band
    // (ADMS-11 `BandMemory.RxDgid/TxDgid`), and ADMS-11 never reads the pair of
    // bytes CHIRP calls RX/TX DG-ID.
    settings_skip: &[
        "scan-settings-lcd-contrast",
        "digital-settings-rx-dg-id",
        "digital-settings-tx-dg-id",
    ],
    settings_override: &[
        // DIG VW is Digital+188 on the FT3D, a whole byte, 0 = ON: ADMS-11
        // `Database` (`Digital_VwMode = dat[aDDR + 188] == 0 ? 1 : 0`, ON = 1 in
        // its list; it writes 1 for OFF). CHIRP reads bit 0 of +186.
        SF {
            key: "digital-settings-vw-mode",
            byte: 0xCF7C,
            kind: SK::Enum { width: 1, labels: &[(0, "On"), (1, "Off")] },
        },
        // OPENING MESSAGE is OFF / DC / MESSAGE only: ADMS-11's list for the
        // FT3D has no CALLSIGN (3), which the FT2D's has.
        SF {
            key: "opening-message-flag",
            byte: 0x0475,
            kind: SK::Enum { width: 1, labels: &[(0, "Off"), (1, "DC"), (2, "Message")] },
        },
    ],
};

pub(crate) static DRIVER: YaesuFtFamily = YaesuFtFamily(&VARIANT);
