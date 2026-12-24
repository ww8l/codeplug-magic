//! Where things are in an IC-2730 clone image, and what differs between the
//! IC-2730A and IC-2730E.
//!
//! Offsets are CHIRP's `ic2730.py` (`MEM_FORMAT`), checked against CHIRP's two
//! radio-written test images before a line of the encoder existed —
//! `scratchpad/icom_ic2730/PLAN.md`. The IC-2730E image (26 memories from a
//! user's radio, CHIRP issue #12481) decodes with every field plausible; the
//! IC-2730A image carries four. Nobody here has an IC-2730 to read.
//!
//! ## Map
//!
//! | offset | shape | what |
//! |---|---|---|
//! | `0x0000` | 1002 x 17 | records: 1000 memories, then the call channels C0, C1 |
//! | `0x42C0` | 125 bytes | "empty" bitmap, LSB-first — bit SET = slot empty |
//! | `0x433E` | 125 bytes | skip bitmap |
//! | `0x43BB` | 125 bytes | P-skip bitmap |
//! | `0x4440` | 1000 x 2 | `[bank byte][index in bank]` per memory |
//! | `0x4C40` | 16 chars | the ICF comment |
//! | `0x4C50` | 10 x 6 | bank names A-J, space padded |
//! | `0x4C8C` | 10 x 6 | program-scan link names |
//! | `0x4CC8` | 16 x 24 | DTMF memories |
//! | `0x4E80` | 25 x 14 | program-scan edges |
//! | `0x5000` | 0x60 | menu settings |
//! | `0x5280` | u16 | a write counter the radio keeps |
//! | `0x5310` | 16 chars | `IcomCloneFormat3` |

/// The whole clone image, both models.
pub(crate) const IMAGE_LEN: usize = 0x5340;
/// Model code in the clone ID reply and the clone frames — both models.
pub(crate) const MODEL: [u8; 4] = [0x35, 0x98, 0x00, 0x01];

pub(crate) const REC_LEN: usize = 17;
/// Programmable memories 000-999.
pub(crate) const CHANNEL_COUNT: usize = 1000;
/// Memories plus the call channels C0 and C1 at 1000-1001.
pub(crate) const RECORD_COUNT: usize = 1002;

pub(crate) const EMPTY_BITMAP: usize = 0x42C0;
pub(crate) const SKIP_BITMAP: usize = 0x433E;
pub(crate) const PSKIP_BITMAP: usize = 0x43BB;
pub(crate) const BITMAP_LEN: usize = 125;

pub(crate) const BANK_TABLE: usize = 0x4440;
pub(crate) const BANK_NAMES: usize = 0x4C50;
pub(crate) const BANK_NAME_LEN: usize = 6;
/// Banks A-J. The manual: "1000 Memory channels (100 channels in each of 10
/// memory banks, A ~ J)".
pub(crate) const BANK_COUNT: usize = 10;
pub(crate) const BANK_CAPACITY: usize = 100;
/// The bank number that means "in no bank" (CHIRP's `0x1F`, and what every
/// unbanked memory in both test images carries).
pub(crate) const NO_BANK: u8 = 0x1F;

pub(crate) const NAME_LEN: usize = 6;

/// End of the memory area: records, flag bitmaps, bank table, the ICF comment
/// and the bank names. The program-scan link names start here.
pub(crate) const MEMORY_END: usize = 0x4C8C;

/// The radio's own write counter. It changes on every clone-in, so a read-back
/// is not held to it.
pub(crate) const WRITE_COUNTER: usize = 0x5280;

/// The two models. The image is the same; the session is not.
///
/// The E column is CHIRP commit 1ff87630 (2026-05-05), from one IC-2730E
/// owner's report in CHIRP issue #12481 — a single source, and unproven here.
#[derive(Debug)]
pub(crate) struct Model {
    pub key: &'static str,
    pub display_name: &'static str,
    /// What errors call it ("IC-2730A").
    pub short: &'static str,
    /// The rate the radio answers its ID query on; the clone itself switches
    /// to 38400 either way.
    pub baud_initial: u32,
    /// The E wants its model code in the ID query; the A answers zeros.
    pub id_query_with_model: bool,
    /// What the radio sends in CLONE_END, and what a write has to finish with.
    pub endframe: &'static [u8],
    /// The models CHIRP writes in an `.img`'s metadata for this radio.
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`ic2730a-prewrite-….img`).
    pub file_prefix: &'static str,
    /// The receiver, in MHz (manual §12). See [`check_coverage`].
    pub rx: &'static [(f64, f64)],
}

pub(crate) static IC2730A: Model = Model {
    key: "icom_ic2730a",
    display_name: "Icom IC-2730A",
    short: "IC-2730A",
    baud_initial: 9600,
    id_query_with_model: false,
    endframe: b"Icom Inc.4E",
    chirp_models: &["IC-2730A"],
    file_prefix: "ic2730a",
    rx: &[(118.0, 174.0), (375.0, 550.0)],
};

pub(crate) static IC2730E: Model = Model {
    key: "icom_ic2730e",
    display_name: "Icom IC-2730E",
    short: "IC-2730E",
    baud_initial: 19200,
    id_query_with_model: true,
    endframe: b"Icom Inc.4D",
    chirp_models: &["IC-2730E"],
    file_prefix: "ic2730e",
    rx: &[(118.0, 174.0), (375.0, 550.0)],
};

/// Whether the receiver covers `mhz`.
///
/// ★★ A SAFETY limit, not a filter. The ID-5100 — same clone protocol, same
/// maker — refused a whole clone over one memory past these edges and came back
/// FACTORY RESET (measured 2026-10-01). Whether the IC-2730 does the same is
/// unknown; the build refuses rather than find out on someone's radio.
pub(crate) fn covers(m: &Model, mhz: f64) -> bool {
    m.rx.iter().any(|&(lo, hi)| mhz >= lo - 1e-6 && mhz <= hi + 1e-6)
}

pub(crate) const fn record_offset(slot: usize) -> usize {
    slot * REC_LEN
}

// The tables have to sit where CHIRP puts them and both images show them, with
// the record array ending before the first bitmap.
const _: () = assert!(RECORD_COUNT * REC_LEN <= EMPTY_BITMAP);
const _: () = assert!(EMPTY_BITMAP + BITMAP_LEN <= SKIP_BITMAP);
const _: () = assert!(SKIP_BITMAP + BITMAP_LEN == PSKIP_BITMAP);
const _: () = assert!(PSKIP_BITMAP + BITMAP_LEN <= BANK_TABLE);
const _: () = assert!(BANK_TABLE + CHANNEL_COUNT * 2 <= 0x4C40);
const _: () = assert!(BANK_NAMES + BANK_COUNT * BANK_NAME_LEN <= 0x4C8C);
const _: () = assert!(BITMAP_LEN * 8 >= CHANNEL_COUNT);
const _: () = assert!(BANK_NAMES + BANK_COUNT * BANK_NAME_LEN == MEMORY_END);
