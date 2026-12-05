//! Yaesu FT2D (`driver_key = "yaesu_ft2d"`) — Experimental (#168).
//!
//! CHIRP `FT2D` / `FT2Dv2` (`chirp/drivers/ft2d.py`, tokens `AH60M` / `AH60G`
//! for the original and DG-ID firmware). Same memory map as the FT3D and FT5D,
//! ASCII names — but a different card file, read out of Yaesu's ADMS-8:
//! `FT2D/BACKUP/BACKUP.dat` is 131072 bytes in two 64 KiB halves, with its u32
//! checksum at `0x1FF00` and **no model token** (ADMS-8 loads any file whose
//! sum checks out). One model covers both firmwares, since the card file cannot
//! tell them apart. The family code is the FT5D's, in `radios/yaesu_ft5d`
//! ([`YaesuFtFamily`]). Nobody here owns one: nothing about this model has been
//! confirmed on a radio. See `docs/radios/yaesu-ft3d-family.md`.

use crate::radios::yaesu_ft5d::family::YaesuFtFamily;
use crate::radios::yaesu_ft5d::sd_image::{Charset, Container, Variant};
use crate::radios::yaesu_ft5d::settings::{SF, SK};

pub(crate) static VARIANT: Variant = Variant {
    key: "yaesu_ft2d",
    short: "FT2D",
    display_name: "Yaesu FT2D",
    export_format: "yaesu_ft2d_sd",
    folder: "FT2D",
    container: Container::Split,
    model_prefix: None,
    charset: Charset::Ascii,
    // No DIG VW item: the FT2D (DG-ID edition) manual has none, ADMS-8 has no
    // such setting, and the byte CHIRP puts it on is ADMS-8's DG-ID RX.
    settings_skip: &["digital-settings-vw-mode"],
    settings_override: &[
        // LCD CONTRAST is a whole byte on the FT2D, Level 1 = 19: ADMS-8
        // `SetForm` (`setModeLcdContrast - 19`) on SetMode+137. Every radio-
        // authored backup seen holds 25 there — Level 7, the manual's stated
        // default. CHIRP (and the FT5D table) read a 4-bit field instead.
        SF {
            key: "scan-settings-lcd-contrast",
            byte: 0x04C9,
            kind: SK::Enum { width: 1, labels: &[(19, "Level 1"), (20, "Level 2"), (21, "Level 3"), (22, "Level 4"), (23, "Level 5"), (24, "Level 6"), (25, "Level 7"), (26, "Level 8"), (27, "Level 9"), (28, "Level 10"), (29, "Level 11"), (30, "Level 12"), (31, "Level 13"), (32, "Level 14"), (33, "Level 15")] },
        },
        // DG-ID RX / TX are Digital+186 / +187 on the FT2D: ADMS-8's own
        // `MemoryDataBase` (`dgidRX = [num + 186]`, `dgidTX = [num + 187]`, both
        // ways). CHIRP — and ADMS-6, for the FT-1D — have them at +184 / +185.
        SF { key: "digital-settings-rx-dg-id", byte: 0xCF7A, kind: SK::Enum { width: 1, labels: DG_ID } },
        SF { key: "digital-settings-tx-dg-id", byte: 0xCF7B, kind: SK::Enum { width: 1, labels: DG_ID } },
    ],
};

const DG_ID: &[(u32, &str)] = &[(0, "0"), (1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5"), (6, "6"), (7, "7"), (8, "8"), (9, "9"), (10, "10"), (11, "11"), (12, "12"), (13, "13"), (14, "14"), (15, "15"), (16, "16"), (17, "17"), (18, "18"), (19, "19"), (20, "20"), (21, "21"), (22, "22"), (23, "23"), (24, "24"), (25, "25"), (26, "26"), (27, "27"), (28, "28"), (29, "29"), (30, "30"), (31, "31"), (32, "32"), (33, "33"), (34, "34"), (35, "35"), (36, "36"), (37, "37"), (38, "38"), (39, "39"), (40, "40"), (41, "41"), (42, "42"), (43, "43"), (44, "44"), (45, "45"), (46, "46"), (47, "47"), (48, "48"), (49, "49"), (50, "50"), (51, "51"), (52, "52"), (53, "53"), (54, "54"), (55, "55"), (56, "56"), (57, "57"), (58, "58"), (59, "59"), (60, "60"), (61, "61"), (62, "62"), (63, "63"), (64, "64"), (65, "65"), (66, "66"), (67, "67"), (68, "68"), (69, "69"), (70, "70"), (71, "71"), (72, "72"), (73, "73"), (74, "74"), (75, "75"), (76, "76"), (77, "77"), (78, "78"), (79, "79"), (80, "80"), (81, "81"), (82, "82"), (83, "83"), (84, "84"), (85, "85"), (86, "86"), (87, "87"), (88, "88"), (89, "89"), (90, "90"), (91, "91"), (92, "92"), (93, "93"), (94, "94"), (95, "95"), (96, "96"), (97, "97"), (98, "98"), (99, "99")];

pub(crate) static DRIVER: YaesuFtFamily = YaesuFtFamily(&VARIANT);
