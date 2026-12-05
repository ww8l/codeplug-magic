//! FT5D microSD codeplug writer: patch memories, flags and banks into the
//! radio's own `FT5D/BACKUP/BACKUP.dat`.
//!
//! ## Why patch instead of generate
//!
//! `BACKUP.dat` is 130496 bytes and we understand maybe 40 KB of it. The rest is
//! APRS beacons, GPS logs, DTMF strings, the opening message, WIRES-X settings —
//! everything the operator has configured on the radio itself. Generating a file
//! from scratch would mean silently reverting all of it, so this takes the
//! user's own backup as the template and overwrites exactly four regions:
//!
//! | region | address | what |
//! |---|---|---|
//! | `bank_info[24].name` | `0xEF4` | 16-char ASCII bank labels |
//! | `bank_members[24]` | `0x1540` | 100 × u16-BE per bank, value = channel − 1 |
//! | `flag[900]` | `0x2800` | one byte per slot: valid / used / skip / nosubvfo |
//! | `memory[900]` | `0x2D40` | 32-byte records |
//!
//! Every other byte is copied verbatim — except the scattered individual bytes
//! of any non-channel settings the codeplug's radio profile carries, which
//! [`super::settings`] applies on top. The workflow is the radio's own: back up
//! to the SD card, patch the file here, then Restore from the same card — no
//! cable, and no third-party software in the loop.
//!
//! ## Addresses are clone-image coordinates minus 10
//!
//! CHIRP's `ft1d.py` MEM_FORMAT addresses the *clone image*, which carries a
//! 10-byte ident header the SD file does not (`BACKUP.dat` is the clone image
//! minus that header and a trailing checksum byte). So CHIRP's `0x2D4A` for
//! `memory[]` is `0x2D40` here, `0x154A` is `0x1540`, `0x0EFE` is `0x0EF4`.
//! Every constant below is in *SD-file* coordinates.
//!
//! ## Provenance
//!
//! The layout was measured against a real SD backup paired with an RT Systems
//! export of the same codeplug (exact known plaintext), then cross-checked
//! field-for-field against CHIRP's `ft1d.py` struct: a decoder written from the
//! constants below reproduces all 53 CSV columns for all 200 channels with zero
//! mismatches. See `scratchpad/ft5d/FINDINGS.md` for the byte tables.
//!
//! ## Where this encoder differs from RT Systems, and why
//!
//! Re-encoding those same 200 real channels and diffing against the bytes the
//! radio actually holds (`scratchpad/ft5d/encode_check.py`) leaves only these,
//! all understood and all inert:
//!
//! - **`0x1B`/`0x1C`/`0x1D` on channels whose tone mode does not use them.** RT
//!   leaves a stale CTCSS/DCS/user-tone index sitting in the record; we write 0.
//!   The tone mode nibble is what the radio reads, so both behave identically.
//! - **The offset field on simplex channels.** RT keeps the band's default
//!   shift; we write 0. `duplex = 0` means the radio never looks at it.
//! - **`0x01`'s tune_step on 12 channels** where RT chose 25 or 12.5 kHz. We
//!   store 5 kHz on the 5 kHz grid, which only matters when dialling off a
//!   memory. Off that grid the step is NOT inert: Yaesu's decoder rebuilds the
//!   sub-kHz digits from it, so we store 12.5 or 6.25 kHz there — as the radio
//!   itself did for the dump's one off-grid channel, 927.7875 at 12.5 kHz
//!   (see `tune_step_index`).
//! - **The `skip` flag bit** — the channel database has no per-channel skip, so
//!   the 3 skipped channels come back unskipped.
//! - **Split (`duplex = 3`) is never emitted.** An odd split is encoded as a
//!   plus/minus shift with the real difference as the offset, which the radio
//!   treats the same. Only the 900 MHz pair in the dump used true Split.
//!
//! ## Receive-only channels
//!
//! The FT5D hears far more than it can transmit on, so GMRS, marine, NOAA,
//! airband and the rest arrive here as ordinary channels flagged receive-only
//! by the model's `rx_bands`/`tx_bands` (issue #32). There is nothing in the
//! `memslot` struct to mark them with — the radio enforces its own TX bands —
//! so they are encoded exactly like any other memory, TX frequency and all.
//! That is deliberate: a stock radio refuses to key up on them, and a radio
//! whose TX range has been opened up transmits on precisely the frequency the
//! channel says. The warning that a channel is listen-only belongs in the
//! program dialog, not in a byte the radio ignores.

use std::collections::HashMap;

use crate::commands::export::{expanded_names, tx_frequency, CodeplugGroup, ExpandedChannel};
use crate::models::RadioModel;
use crate::radios::driver::{CardSettingsWriter, CodeplugExporter, ExportRequest};

use super::YaesuFt5d;

// ---------------------------------------------------------------------------
// The family: FT-1D, FT2D, FT3D and FT5D (#168)
// ---------------------------------------------------------------------------
//
// All four keep the same memory map — CHIRP's `ft1d.py` MEM_FORMAT, which
// `ft2d.py` subclasses for the FT2D, FT3D and FT5D — and every address below is
// in that shared *body* coordinate system (the clone image minus its 10-byte
// ident header). What differs is how the body sits in the card file and how
// text is encoded. Both were read out of Yaesu's own programmers, decompiled
// (ADMS-6 for the FT-1D, ADMS-8 for the FT2D, ADMS-11 for the FT3D;
// `scratchpad/yaesu_ft3d/cps/decomp/`), not inferred from the FT5D.

/// How a model's `BACKUP.dat` holds the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Container {
    /// FT3D / FT5D: the file IS the body, 130496 bytes, with a u32 big-endian
    /// sum of the first 0x1FDBC bytes in its last four (ADMS-11
    /// `calc_chkSum` / `setChkSum`; the FT5D's measured on its radio).
    Linear,
    /// FT2D / FT-1D: a 131072-byte file in two 64 KiB halves. Body
    /// `0..0xFEC0` is file `0..0xFEC0`, body `0xFEC0..0x1FDC0` is file
    /// `0x10000..0x1FF00`; the gaps between are not data. The checksum is a u32
    /// big-endian sum of those two data runs, stored at file `0x1FF00` (ADMS-6
    /// and ADMS-8 `ReadSdData` / `WriteSdData` / `calc_chkSum`, identical).
    Split,
}

/// How names are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Charset {
    /// FT2D, FT3D, FT5D: plain ASCII, `0xFF`-padded.
    Ascii,
    /// FT-1D: Yaesu's own 7-bit table — `0-9` = 0..9, `A-Z` = 10..35, space =
    /// 36, `a-z` = 37..62, then `.,:;*#_-/&()@!?^` — `0xFF`-padded. ADMS-6
    /// `mojiConvert.tbl_HalfCode`, which CHIRP's `ft1d.CHARSET` agrees with.
    Yaesu,
}

/// One model of the family.
pub(crate) struct Variant {
    /// Driver key, which is also the prefix of backups the app saves.
    pub key: &'static str,
    /// The model as Yaesu writes it, for messages ("FT3D").
    pub short: &'static str,
    pub display_name: &'static str,
    /// `export_format`, keyed on by the card finder and the UI's card steps.
    pub export_format: &'static str,
    /// The radio's folder at the root of its card: `<folder>/BACKUP/BACKUP.dat`.
    pub folder: &'static str,
    pub container: Container,
    /// The model token at body `0x220`, family prefix only (`AH72` for the
    /// FT3D). `None` for the FT2D and FT-1D, whose card file carries no model
    /// at all — ADMS-6 and ADMS-8 load any file whose sum checks out.
    pub model_prefix: Option<&'static [u8]>,
    pub charset: Charset,
    /// Settings keys this model does not have (the FT-1D has no vibrator).
    pub settings_skip: &'static [&'static str],
    /// Shared-table fields this model stores differently, matched by key: the
    /// form is the same, the bytes are the model's own.
    pub settings_override: &'static [super::settings::SF],
}

/// The FT5D. Hardware-verified; every constant here is what its writer used
/// before the family existed.
pub(crate) static FT5D: Variant = Variant {
    key: "yaesu_ft5d",
    short: "FT5D",
    display_name: "Yaesu FT5D",
    export_format: "yaesu_ft5d_sd",
    folder: "FT5D",
    container: Container::Linear,
    model_prefix: Some(b"AH82"),
    charset: Charset::Ascii,
    settings_skip: &[],
    settings_override: &[],
};

/// Exact size of `FT5D/BACKUP/BACKUP.dat` (and of the FT3D's). The FT3D clone
/// image is 130507 = this + a 10-byte ident header + 1 checksum byte.
const IMAGE_LEN: usize = 130496;

/// The FT2D's and FT-1D's file: two 64 KiB halves.
const SPLIT_LEN: usize = 131072;
/// Data bytes in the low half; the body's high part starts at file 0x10000.
const SPLIT_LOW: usize = 0xFEC0;
const SPLIT_HIGH_AT: usize = 0x10000;
const SPLIT_HIGH_LEN: usize = 0xFF00;
const SPLIT_CKSUM_AT: usize = 0x1FF00;

/// Model token, e.g. `AH82M` for the FT5DR. Only the family prefix is checked:
/// the FT2D's second firmware revision ships `AH60G` where the first ships
/// `AH60M`, so an FT5D variant may well differ in that last byte.
const MODEL_OFF: usize = 0x220;
#[cfg(test)]
const MODEL_PREFIX: &[u8] = b"AH82";

/// `struct memslot memory[900]`, 32 bytes each.
const MEM_BASE: usize = 0x2D40;
const MEM_STRIDE: usize = 32;
/// 900 regular memories. The 99 skip-search slots and 100 PMS pairs that follow
/// in the image are deliberately left alone — they are separate arrays with
/// their own flags, not extra channel space.
const MEM_SLOTS: usize = 900;

/// `struct flagslot flag[900]`, one byte per memory. **This is what makes a
/// channel exist**: a slot whose record holds a perfectly good frequency but
/// whose flag says unused simply is not there. The real dump had exactly one
/// such stale record, which is why the writer clears flags and records
/// together rather than trusting `0xFF` fill.
const FLAG_BASE: usize = 0x2800;

/// `struct { u16 channel[100]; } bank_members[24]` — a membership *list*, not a
/// bitmap: each entry is a big-endian channel number − 1, terminated by
/// `0xFFFF`.
const BANK_BASE: usize = 0x1540;
const BANK_STRIDE: usize = 200;
const BANK_SLOTS: usize = 100;
const BANK_COUNT: usize = 24;

/// `struct { u16 in_use; } bank_used[24]` — `0x0000` for a bank with members,
/// `0xFFFF` for one without. Yaesu's ADMS-11 resets all 24 to `0xFFFF` and then
/// clears the word of every bank it puts a memory in (`Database.cs`, the bank
/// converter); Tim's FT5D wrote `0x0000` for the one bank it used. CHIRP's bank
/// model reads no members at all from a bank marked `0xFFFF`.
const BANK_USED_BASE: usize = 0x540;

/// `struct { u8 unknown[2]; u8 name[16]; } bank_info[24]`. Names are plain
/// ASCII (the FT1D's packed charset does not apply from the FT2D on),
/// `0xFF`-padded.
const BANK_INFO_BASE: usize = 0xEF4;
const BANK_INFO_STRIDE: usize = 18;
const BANK_NAME_OFF: usize = 2;
const NAME_LEN: usize = 16;

/// Standard 50-entry CTCSS table; the record stores an index into it.
const TONES: [f64; 50] = [
    67.0, 69.3, 71.9, 74.4, 77.0, 79.7, 82.5, 85.4, 88.5, 91.5, 94.8, 97.4, 100.0, 103.5, 107.2,
    110.9, 114.8, 118.8, 123.0, 127.3, 131.8, 136.5, 141.3, 146.2, 151.4, 156.7, 159.8, 162.2,
    165.5, 167.9, 171.3, 173.8, 177.3, 179.9, 183.5, 186.2, 189.9, 192.8, 196.6, 199.5, 203.5,
    206.5, 210.7, 218.1, 225.7, 229.1, 233.6, 241.8, 250.3, 254.1,
];

/// `chirp_common.DTCS_CODES` — the standard 104-code DCS table, indexed by the
/// record's 7-bit `dcs` field. (Note this is the UV-5R's table *without* 645,
/// which that radio adds on its own.)
const DTCS: [u16; 104] = [
    23, 25, 26, 31, 32, 36, 43, 47, 51, 53, 54, 65, 71, 72, 73, 74, 114, 115, 116, 122, 125, 131,
    132, 134, 143, 145, 152, 155, 156, 162, 165, 172, 174, 205, 212, 223, 225, 226, 243, 244, 245,
    246, 251, 252, 255, 261, 263, 265, 266, 271, 274, 306, 311, 315, 325, 331, 332, 343, 346, 351,
    356, 364, 365, 371, 411, 412, 413, 423, 431, 432, 445, 446, 452, 454, 455, 462, 464, 465, 466,
    503, 506, 516, 523, 526, 532, 546, 565, 606, 612, 624, 627, 631, 632, 654, 662, 664, 703, 712,
    723, 731, 732, 734, 743, 754,
];

/// Reject anything that is not an FT5D SD backup before we overwrite it.
pub(crate) fn validate_backup(image: &[u8]) -> Result<(), String> {
    validate_backup_v(&FT5D, image)
}

/// Reject anything that is not this model's SD backup before we overwrite it.
pub(crate) fn validate_backup_v(v: &Variant, image: &[u8]) -> Result<(), String> {
    let want_len = file_len(v);
    if image.len() != want_len {
        let other = match v.container {
            Container::Linear if image.len() == SPLIT_LEN => {
                " That size is an FT2D or FT-1D backup."
            }
            Container::Split if image.len() == IMAGE_LEN => {
                " That size is an FT3D or FT5D backup."
            }
            _ => "",
        };
        return Err(format!(
            "This is not an {short} backup: expected {want_len} bytes, got {}.{other} \
             Select {folder}/BACKUP/BACKUP.dat from the radio's microSD card.",
            image.len(),
            short = v.short,
            folder = v.folder,
        ));
    }
    // Reject an image whose checksum already disagrees with its contents. The
    // radio would refuse it and reset itself, and patching it would only bake
    // our channels into a file that was never going to load — better to say so
    // while the operator can still take a fresh backup.
    let want = file_sum(v, image);
    let got = stored_checksum_v(v, image);
    if want != got {
        return Err(format!(
            "This backup is corrupt: its checksum is {got:08X} but its contents \
             sum to {want:08X}. Take a fresh backup on the radio (SD CARD menu \
             → Backup → Memory → SD card) and pick that."
        ));
    }
    if let Some(prefix) = v.model_prefix {
        let token = &image[MODEL_OFF..MODEL_OFF + prefix.len()];
        if token != prefix {
            return Err(format!(
                "This backup is from a different radio (model token {}, expected {}). \
                 The {short} writer only patches {short} backups.",
                String::from_utf8_lossy(token),
                String::from_utf8_lossy(prefix),
                short = v.short,
            ));
        }
    }
    Ok(())
}

/// The exact size of this model's `BACKUP.dat`.
pub(crate) fn file_len(v: &Variant) -> usize {
    match v.container {
        Container::Linear => IMAGE_LEN,
        Container::Split => SPLIT_LEN,
    }
}

/// The body (CHIRP clone coordinates − 10) out of a card file.
pub(crate) fn body_of(v: &Variant, file: &[u8]) -> Vec<u8> {
    match v.container {
        Container::Linear => file.to_vec(),
        Container::Split => {
            let mut b = Vec::with_capacity(IMAGE_LEN);
            b.extend_from_slice(&file[..SPLIT_LOW]);
            b.extend_from_slice(&file[SPLIT_HIGH_AT..SPLIT_HIGH_AT + SPLIT_HIGH_LEN]);
            b
        }
    }
}

/// Put a (patched) body back into the card file it came out of. The gaps of
/// a split file are the template's, untouched.
fn file_of(v: &Variant, template: &[u8], body: &[u8]) -> Vec<u8> {
    match v.container {
        Container::Linear => body.to_vec(),
        Container::Split => {
            let mut f = template.to_vec();
            f[..SPLIT_LOW].copy_from_slice(&body[..SPLIT_LOW]);
            f[SPLIT_HIGH_AT..SPLIT_HIGH_AT + SPLIT_HIGH_LEN].copy_from_slice(&body[SPLIT_LOW..]);
            f
        }
    }
}

/// Six BCD digits, big-endian — the frequency/offset encoding, in kHz.
fn bcd3(v: u32) -> [u8; 3] {
    let mut out = [0u8; 3];
    let mut v = v % 1_000_000;
    for b in out.iter_mut().rev() {
        *b = (((v / 10 % 10) as u8) << 4) | ((v % 10) as u8);
        v /= 100;
    }
    out
}

/// Hz → the stored kHz value. Yaesu truncates rather than rounds, so a
/// 12.5 kHz-spaced 145.0125 MHz stores 145012 and the missing 500 Hz comes back
/// from the record's step ([`tune_step_index`]). Rounding here would put the
/// channel 500 Hz high.
fn khz(hz: i64) -> u32 {
    (hz / 1000).max(0) as u32
}

/// The `tune_step` nibble a frequency needs so that Yaesu's own decoder gets
/// the sub-kHz part back. ADMS-8/-6/-11 (`add_StepFreq`) read the stored kHz
/// and round it UP to the record's step grid: with the 5 kHz step (index 0),
/// 462.5625 stored as 462562 comes back 462.565. CHIRP's `fix_rounded_step`
/// guesses instead, so CHIRP agreeing with us proved nothing here. Index 4 is
/// 12.5 kHz, 1 is 6.25 kHz (ADMS `tbl_StepDec`). A frequency already on the
/// 5 kHz grid keeps index 0 — the FT5D's measured bytes are unchanged.
///
/// Index 2 is 8.33 kHz, for airband channels on the 25/3 kHz raster
/// (118.00833, 118.01667 …). ADMS-11 restores every such slot exactly from the
/// truncated kHz (`DataForm.tbl_Add833KHz`); ADMS-6/-8 get only the first of
/// each pair right (`srF % 0.025` plus 8.33). Under the 5 kHz step every one of
/// them came back wrong. The radio's own decoder is unverified.
fn tune_step_index(hz: i64) -> u8 {
    if hz % 5_000 == 0 {
        0
    } else if hz % 12_500 == 0 {
        4
    } else if hz % 6_250 == 0 {
        1
    } else if on_833_raster(hz) {
        2
    } else {
        0
    }
}

/// On the 8.33 kHz (25/3 kHz) channel raster, allowing for the database's
/// MHz-with-decimals rounding (118.0083 is 118.008333…).
fn on_833_raster(hz: i64) -> bool {
    let r = (hz * 3).rem_euclid(25_000);
    r <= 300 || r >= 25_000 - 300
}

/// MHz as the database stores it → Hz, the integer domain everything else uses.
fn hz(mhz: f64) -> i64 {
    (mhz * 1_000_000.0).round() as i64
}

/// Nearest entry in the CTCSS table. An exact match is the norm; the fallback
/// keeps an oddball tone from silently becoming 67.0 Hz.
fn tone_index(hz: f64) -> u8 {
    let mut best = 0usize;
    for (i, t) in TONES.iter().enumerate() {
        if (t - hz).abs() < (TONES[best] - hz).abs() {
            best = i;
        }
    }
    best as u8
}

fn dcs_index(code: Option<&str>) -> Option<u8> {
    let n: u16 = code?.trim().parse().ok()?;
    DTCS.iter().position(|&c| c == n).map(|i| i as u8)
}

/// Byte `0x00`'s low nibble, which RT Systems fills with a band code. Measured:
/// 1 on the two airband channels, 2 across all 83 2 m channels, 3 across all
/// 104 70 cm ones, 7 on 220 MHz *and* 900 MHz alike. CHIRP leaves this field
/// alone entirely, so it is very likely cosmetic — but matching RT Systems
/// costs nothing and keeps our output byte-comparable with theirs.
fn band_code(mhz: f64) -> u8 {
    match mhz {
        f if (108.0..137.0).contains(&f) => 1,
        f if (137.0..174.0).contains(&f) => 2,
        f if (400.0..480.0).contains(&f) => 3,
        _ => 7,
    }
}

/// `flagslot`: `nosubvfo:1, unknown:3, pskip:1, skip:1, used:1, valid:1` from
/// the high bit down. `nosubvfo` masks the channel from VFO B and follows
/// CHIRP's rule exactly — the sub-band receiver cannot reach these ranges.
fn flag_byte(mhz: f64) -> u8 {
    let nosubvfo = mhz < 30.0 || (88.0..108.0).contains(&mhz) || mhz > 580.0;
    let mut f = 0b0000_0011; // valid + used
    if nosubvfo {
        f |= 0b1000_0000;
    }
    f
}

/// Encode one channel into its 32-byte `memslot`.
fn encode_record(ec: &ExpandedChannel, name: &str, charset: Charset) -> [u8; MEM_STRIDE] {
    let c = &ec.channel;
    let mut r = [0u8; MEM_STRIDE];

    let rx_hz = hz(c.rx_freq);
    let tx_hz = hz(tx_frequency(c));
    let (duplex, offset_hz) = match tx_hz - rx_hz {
        0 => (0u8, 0i64),
        d if d > 0 => (2, d),
        d => (1, -d),
    };

    // 0x00: band code in the low nibble; clock_shift (bit 4) stays off.
    r[0] = band_code(c.rx_freq);

    // 0x01: mode:2 | duplex:2 | tune_step:4. Mode 1 is AM (the FT5D's own
    // airband setting); everything else we program is FM or C4FM, which both
    // ride on mode 0. tune_step carries the sub-kHz digits the stored kHz
    // drops ([`tune_step_index`]): Yaesu's decoders round the kHz up onto
    // the record's step grid, so it matters even with autostep set.
    let am = c.mode.as_deref().map(|m| m.eq_ignore_ascii_case("AM")) == Some(true);
    let mode_bits: u8 = if am { 1 } else { 0 };
    r[1] = (mode_bits << 6) | (duplex << 4) | tune_step_index(rx_hz);

    r[2..5].copy_from_slice(&bcd3(khz(rx_hz)));

    // 0x05: power:2 | digmode:2 | tone_mode:4.
    let power = match c.power.as_deref() {
        Some(p) if p.eq_ignore_ascii_case("Low") => 0,   // L1
        Some(p) if p.eq_ignore_ascii_case("Med") => 2,   // L3, 2.5 W
        Some(p) if p.eq_ignore_ascii_case("Medium") => 2,
        _ => 3,                                          // High, 5 W
    };
    // 0 Analog / 1 AMS / 2 DN / 3 VW. A YSF channel is programmed as DN
    // (the C4FM mode the FT5D uses for repeaters), YSF-VW as VW; analog stays
    // 0. VW = 3 is CHIRP's ft1d map: none of the backups holds a VW channel.
    let is = |m: &str| c.mode.as_deref().map(|v| v.eq_ignore_ascii_case(m)) == Some(true);
    let digmode: u8 = if is("YSF") {
        2
    } else if is("YSF-VW") {
        3
    } else {
        0
    };
    let (tone_mode, tone, dcs) = encode_tone(c);
    r[5] = (power << 6) | (digmode << 4) | tone_mode;

    // 0x06-0x07 charsetbits: one bit per character marking a double-width
    // (kanji) one — zero, since every character we write is single-width, on
    // the FT-1D's table and ASCII alike (ADMS-6 `cnvDisplayToMemory`).
    // 0x08-0x17 label, 0xFF-padded.
    r[8..8 + NAME_LEN].copy_from_slice(&label_field(charset, name));

    // 0x18-0x1A: the repeater offset, same BCD-kHz encoding as the frequency.
    r[0x18..0x1B].copy_from_slice(&bcd3(khz(offset_hz)));

    r[0x1B] = tone;
    r[0x1C] = dcs;
    // 0x1D user CTCSS (300 Hz + n*100); 0x1E unused.
    r[0x1D] = 0;

    // 0x1F: att:1 (bit 5) | autostep:1 (bit 4) | automode:1 (bit 3).
    //
    // The channel database has no tuning-step column, so autostep follows the
    // rule the real codeplug turned out to use: a repeater channel gets the
    // explicit 5 kHz step left in `0x01`, a simplex one gets Auto and lets the
    // radio pick per band. Measured, that reproduces 194 of 200 real channels;
    // a blanket Auto reproduced 22. automode is the AMS auto-detect: on for
    // analog, off where we have pinned DN — exactly the split the dump showed.
    let autostep = if duplex == 0 { 0b0001_0000 } else { 0 };
    r[0x1F] = autostep | if digmode == 0 { 0b0000_1000 } else { 0 };

    r
}

/// (tone_mode nibble, CTCSS index, DCS index) from the project's universal
/// tone scheme. The FT5D has no cross-tone mode, so per
/// `cross-tone-unsupported-fallback` a Cross channel keeps its TX tone and
/// drops the RX side.
fn encode_tone(c: &crate::models::Channel) -> (u8, u8, u8) {
    let mode = c.tone_mode.as_deref().unwrap_or("off");
    let ct = |t: Option<f64>| t.map(tone_index).unwrap_or(0);

    if mode.eq_ignore_ascii_case("Tone") {
        (1, ct(c.ctcss_uplink), 0)
    } else if mode.eq_ignore_ascii_case("TSQL") {
        (2, ct(c.ctcss_downlink), 0)
    } else if mode.eq_ignore_ascii_case("DTCS") {
        (3, 0, dcs_index(c.dcs_code.as_deref()).unwrap_or(0))
    } else if mode.eq_ignore_ascii_case("Cross") {
        let (txmode, _) = c.cross_mode.split_once("->").unwrap_or(("", ""));
        if txmode.eq_ignore_ascii_case("DTCS") {
            (3, 0, dcs_index(c.dcs_code.as_deref()).unwrap_or(0))
        } else if txmode.eq_ignore_ascii_case("Tone") {
            (1, ct(c.ctcss_uplink), 0)
        } else {
            (0, 0, 0)
        }
    } else {
        (0, 0, 0)
    }
}

/// Patch `template` with `channels` (memory slot order) and `groups` (banks).
///
/// Overflowing any of the radio's three limits is an error rather than a silent
/// truncation: the operator's codeplug does not fit, and dropping the tail
/// quietly would hand back a radio that looks programmed but is missing
/// channels they asked for.
pub(crate) fn patch_backup(
    template: &[u8],
    channels: &[&ExpandedChannel],
    groups: &[CodeplugGroup],
    model: &RadioModel,
    profile_settings: Option<&str>,
) -> Result<Vec<u8>, String> {
    patch_backup_v(&FT5D, template, channels, groups, model, profile_settings)
}

/// [`patch_backup`] for any model of the family. The patching happens on the
/// body; the card file's own layout and checksum are this model's.
pub(crate) fn patch_backup_v(
    v: &Variant,
    template: &[u8],
    channels: &[&ExpandedChannel],
    groups: &[CodeplugGroup],
    model: &RadioModel,
    profile_settings: Option<&str>,
) -> Result<Vec<u8>, String> {
    validate_backup_v(v, template)?;
    let short = v.short;
    if channels.len() > MEM_SLOTS {
        return Err(format!(
            "This codeplug has {} channels; the {short} holds {MEM_SLOTS}. \
             Remove {} before exporting.",
            channels.len(),
            channels.len() - MEM_SLOTS
        ));
    }
    if groups.len() > BANK_COUNT {
        return Err(format!(
            "This codeplug has {} channel lists; the {short} has {BANK_COUNT} banks. \
             Remove {} before exporting.",
            groups.len(),
            groups.len() - BANK_COUNT
        ));
    }

    let mut img = body_of(v, template);

    // Wipe every regular memory and its flag first. Clearing the flag is the
    // part that matters — a leftover record with a live flag would show up as a
    // channel the user never programmed.
    for slot in 0..MEM_SLOTS {
        img[FLAG_BASE + slot] = 0;
        let at = MEM_BASE + slot * MEM_STRIDE;
        img[at..at + MEM_STRIDE].fill(0xFF);
    }

    let names = expanded_names(channels.iter().copied(), model);
    // Channel id -> 1-based memory slot, for turning channel lists into banks.
    let mut slot_of: HashMap<i64, usize> = HashMap::new();
    for (i, ec) in channels.iter().enumerate() {
        let at = MEM_BASE + i * MEM_STRIDE;
        img[at..at + MEM_STRIDE].copy_from_slice(&encode_record(ec, &names[i], v.charset));
        img[FLAG_BASE + i] = flag_byte(ec.channel.rx_freq);
        slot_of.entry(ec.channel.id).or_insert(i + 1);
    }

    // Banks: one channel list each, in codeplug assignment order. Every bank
    // starts empty and marked unused; a bank that gets a member is marked used
    // below, ADMS-11's rule.
    for b in 0..BANK_COUNT {
        let at = BANK_BASE + b * BANK_STRIDE;
        img[at..at + BANK_STRIDE].fill(0xFF);
        img[BANK_USED_BASE + b * 2..BANK_USED_BASE + b * 2 + 2].fill(0xFF);
    }
    for (b, g) in groups.iter().enumerate() {
        // A list can name a channel the codeplug excluded (wrong band for this
        // radio, say); those simply have no slot to point at.
        let members: Vec<usize> = g
            .channels
            .iter()
            .filter_map(|c| slot_of.get(&c.id).copied())
            .collect();
        if members.len() > BANK_SLOTS {
            return Err(format!(
                "Channel list \"{}\" has {} channels; an {short} bank holds {BANK_SLOTS}.",
                g.list_name,
                members.len()
            ));
        }
        let at = BANK_BASE + b * BANK_STRIDE;
        for (i, slot) in members.iter().enumerate() {
            let entry = (slot - 1) as u16;
            img[at + i * 2] = (entry >> 8) as u8;
            img[at + i * 2 + 1] = entry as u8;
        }
        if !members.is_empty() {
            img[BANK_USED_BASE + b * 2..BANK_USED_BASE + b * 2 + 2].fill(0x00);
        }

        // Name the bank after its list; banks we do not fill go back to the
        // radio's factory "BANK n" so a stale label never outlives its contents.
        write_bank_name(&mut img, b, &g.list_name, v.charset);
    }
    // Right-aligned to match the radio's own factory labels exactly: the dump
    // reads "BANK 1".."BANK 9" then "BANK10".."BANK24".
    for b in groups.len()..BANK_COUNT {
        write_bank_name(&mut img, b, &format!("BANK{:>2}", b + 1), v.charset);
    }

    // Non-channel settings from the codeplug's radio profile. A codeplug with
    // no profile leaves every one of them exactly as the operator's backup had
    // it, which is the same promise the rest of the image gets.
    if let Some(json) = profile_settings {
        let parsed: serde_json::Value = serde_json::from_str(json)
            .map_err(|e| format!("This profile's settings are not valid JSON: {e}"))?;
        if let Some(map) = parsed.as_object() {
            super::settings::apply_settings_v(v, &mut img, map);
        }
    }

    let mut out = file_of(v, template, &img);
    write_checksum_v(v, &mut out);
    Ok(out)
}

/// The image checksum: a **32-bit** big-endian sum of every preceding byte,
/// occupying the last four bytes of the file.
///
/// ## Why this is not optional
///
/// The radio validates it. An image whose contents do not match the stored sum
/// is rejected and the radio **factory-resets itself** — it comes up at the
/// first-boot callsign prompt with no memories. Patching memories without
/// recomputing this is worse than not patching at all.
///
/// ## Why 32 bits, learned the hard way
///
/// It first looked like a 16-bit sum at `0x1FDBE` with `01 C3` in front as a
/// fixed trailer, because the two images available at the time both happened to
/// hold `01 C3` in the high half. Writing only those low 16 bits produced three
/// separate failures on real hardware — and the tell was that every rejected
/// image was wrong *only* above bit 16.
///
/// A one-name edit (5 bytes) was accepted, because so small a delta never
/// carried past bit 16 and the stale high half stayed accidentally right. Any
/// bulk edit failed, and wiping records to `0xFF` failed hardest: emptying a
/// slot *raises* the sum by ~8k, so clearing a few hundred moves it by millions.
///
/// What settled it was a third image — RT Systems writing the same codeplug with
/// most channels deleted (`scratchpad/ft5d/diag/06_rt_fewer.dat`). Its high half
/// read `01 CF`, not `01 C3`, proving those bytes vary with content. Across
/// seven images — four the radio accepted, three it rejected — the 32-bit
/// reading matches every acceptance and fails every rejection.
const CKSUM_AT: usize = 0x1FDBC;
const CKSUM_LEN: usize = 4;

#[cfg(test)]
fn image_sum(img: &[u8]) -> u32 {
    file_sum(&FT5D, img)
}

#[cfg(test)]
fn stored_checksum(img: &[u8]) -> u32 {
    stored_checksum_v(&FT5D, img)
}

#[cfg(test)]
fn write_checksum(img: &mut [u8]) {
    write_checksum_v(&FT5D, img)
}

/// The sum the file's checksum must hold, by this model's container rule.
fn file_sum(v: &Variant, file: &[u8]) -> u32 {
    let add = |r: &[u8]| r.iter().fold(0u32, |acc, &b| acc.wrapping_add(b as u32));
    match v.container {
        Container::Linear => add(&file[..CKSUM_AT]),
        Container::Split => add(&file[..SPLIT_LOW])
            .wrapping_add(add(&file[SPLIT_HIGH_AT..SPLIT_HIGH_AT + SPLIT_HIGH_LEN])),
    }
}

fn cksum_at(v: &Variant) -> usize {
    match v.container {
        Container::Linear => CKSUM_AT,
        Container::Split => SPLIT_CKSUM_AT,
    }
}

fn stored_checksum_v(v: &Variant, file: &[u8]) -> u32 {
    let at = cksum_at(v);
    u32::from_be_bytes([file[at], file[at + 1], file[at + 2], file[at + 3]])
}

/// ★ Never optional, on any model: a wrong sum makes the FT5D factory-reset
/// itself, and ADMS refuses the file outright.
fn write_checksum_v(v: &Variant, file: &mut [u8]) {
    let sum = file_sum(v, file).to_be_bytes();
    let at = cksum_at(v);
    file[at..at + CKSUM_LEN].copy_from_slice(&sum);
}

/// ADMS-6's half-width table (`mojiConvert.tbl_HalfCode`, first 79 entries;
/// 79 is a block glyph with no ASCII twin, and 80+ are katakana).
const YAESU_CHARS: &str =
    "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ abcdefghijklmnopqrstuvwxyz.,:;*#_-/&()@!?^";

/// One character in the FT-1D's table, or `None` if it has no code there.
pub(crate) fn yaesu_code(c: char) -> Option<u8> {
    YAESU_CHARS.chars().position(|x| x == c).map(|i| i as u8)
}

/// The character a code stands for, the reverse of [`yaesu_code`].
pub(crate) fn yaesu_char(code: u8) -> Option<char> {
    YAESU_CHARS.chars().nth(code as usize)
}

/// 16 bytes of label, `0xFF`-padded — the encoding shared by memory names and
/// bank names. A character the model's table lacks is dropped rather than
/// replaced, the way the ASCII path always has.
fn label_field(charset: Charset, name: &str) -> [u8; NAME_LEN] {
    let mut buf = [0xFFu8; NAME_LEN];
    let codes = name.chars().filter_map(|c| match charset {
        Charset::Ascii => (c.is_ascii_graphic() || c == ' ').then_some(c as u8),
        Charset::Yaesu => yaesu_code(c),
    });
    for (i, b) in codes.take(NAME_LEN).enumerate() {
        buf[i] = b;
    }
    buf
}

fn write_bank_name(img: &mut [u8], bank: usize, name: &str, charset: Charset) {
    let base = BANK_INFO_BASE + bank * BANK_INFO_STRIDE;
    if charset == Charset::Yaesu {
        // `bank_info.unknown[2]` is ADMS-6's `bankNameWidth`: one bit per
        // character marking a double-width one. Every character we write is
        // single-width, so a stale bit would misread our name. (The FT5D's
        // bytes are left as they are — that is what its radio accepted.)
        img[base..base + BANK_NAME_OFF].fill(0);
    }
    let at = base + BANK_NAME_OFF;
    img[at..at + NAME_LEN].copy_from_slice(&label_field(charset, name));
}

impl CodeplugExporter for YaesuFt5d {
    fn export_format(&self) -> &'static str {
        "yaesu_ft5d_sd"
    }

    /// The radio's microSD `BACKUP.dat`.
    fn target_extensions(&self) -> &'static [&'static str] {
        &["dat"]
    }

    /// `path` is the operator's existing `FT5D/BACKUP/BACKUP.dat` — the file is
    /// read as the template and written back in place, because that exact path
    /// is what the radio's Restore menu reads. The untouched original is kept
    /// beside it as `BACKUP.dat.orig`, written once and never overwritten, so a
    /// second export cannot clobber the only pristine copy.
    fn export(&self, path: &str, req: &ExportRequest) -> Result<usize, String> {
        patch_in_place(path, |template| {
            let image = patch_backup(
                template,
                req.channels,
                req.groups,
                req.model,
                req.profile_settings,
            )?;
            Ok((image, req.channels.len()))
        })
    }

    fn as_card_settings_writer(&self) -> Option<&dyn CardSettingsWriter> {
        Some(self)
    }
}

impl CardSettingsWriter for YaesuFt5d {
    /// The same file and rules as the export — in place, `.orig` kept once —
    /// with only the settings applied and the checksum recomputed.
    fn export_settings(
        &self,
        path: &str,
        settings: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<usize, String> {
        patch_in_place(path, |template| patch_settings(template, settings))
    }
}

/// The FT5D's card file rule ([`crate::radios::card_file::patch_in_place`]),
/// with the FT5D's own hint for a missing file.
fn patch_in_place(
    path: &str,
    patch: impl FnOnce(&[u8]) -> Result<(Vec<u8>, usize), String>,
) -> Result<usize, String> {
    crate::radios::card_file::patch_in_place(
        path,
        "Pick FT5D/BACKUP/BACKUP.dat on the radio's microSD card — back the radio up \
         first if it is not there.",
        patch,
    )
}

/// The settings half of [`patch_backup`] on its own: validate, apply the
/// profile's settings, recompute the checksum. Every memory, flag and bank is
/// the template's. Returns the image and the fields applied.
pub(crate) fn patch_settings(
    template: &[u8],
    settings: &serde_json::Map<String, serde_json::Value>,
) -> Result<(Vec<u8>, usize), String> {
    patch_settings_v(&FT5D, template, settings)
}

/// [`patch_settings`] for any model of the family.
pub(crate) fn patch_settings_v(
    v: &Variant,
    template: &[u8],
    settings: &serde_json::Map<String, serde_json::Value>,
) -> Result<(Vec<u8>, usize), String> {
    validate_backup_v(v, template)?;
    let mut body = body_of(v, template);
    let n = super::settings::apply_settings_v(v, &mut body, settings);
    let mut out = file_of(v, template, &body);
    // ★ Never optional: a wrong sum makes the radio factory-reset itself.
    write_checksum_v(v, &mut out);
    Ok((out, n))
}

/// A structurally valid card file for `v` — right size, its model token if it
/// has one, a matching checksum — for tests outside this module.
#[cfg(test)]
pub(crate) fn test_backup(v: &Variant, fill: u8) -> Vec<u8> {
    let mut f = vec![fill; file_len(v)];
    if let Some(prefix) = v.model_prefix {
        f[MODEL_OFF..MODEL_OFF + prefix.len()].copy_from_slice(prefix);
    }
    write_checksum_v(v, &mut f);
    f
}

/// A card file for `v` holding `body` (CHIRP clone coordinates − 10), its gaps
/// zero and its checksum made to match — how the CHIRP oracle turns CHIRP's
/// clone images into the file each radio would have written.
#[cfg(test)]
pub(crate) fn test_file_from_body(v: &Variant, body: &[u8]) -> Vec<u8> {
    let mut f = file_of(v, &vec![0u8; file_len(v)], body);
    write_checksum_v(v, &mut f);
    f
}

/// The memory-slot record's label bytes, out of a card file, for tests.
#[cfg(test)]
pub(crate) fn test_label(v: &Variant, file: &[u8], slot: usize) -> Vec<u8> {
    let at = MEM_BASE + slot * MEM_STRIDE + 8;
    body_of(v, file)[at..at + NAME_LEN].to_vec()
}

/// Decode a model's settings out of its card file (validated first).
pub(crate) fn read_settings_v(v: &Variant, file: &[u8]) -> Result<serde_json::Value, String> {
    validate_backup_v(v, file)?;
    Ok(super::settings::decode_settings_v(v, &body_of(v, file)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Channel;

    /// A template that is structurally an FT5D backup: right size, right model
    /// token, and every region we patch pre-filled with a byte pattern we can
    /// assert got replaced (or preserved).
    fn template() -> Vec<u8> {
        let mut t = vec![0xAAu8; IMAGE_LEN];
        t[MODEL_OFF..MODEL_OFF + 5].copy_from_slice(b"AH82M");
        // A real backup always carries a checksum matching its contents, and
        // `validate_backup` now insists on it, so the fixture must too.
        write_checksum(&mut t);
        t
    }

    fn chan(id: i64, name: &str, rx: f64) -> Channel {
        Channel {
            id,
            name_short: Some(name.into()),
            rx_freq: rx,
            source: "test".into(),
            dcs_polarity: "NN".into(),
            cross_mode: "Tone->Tone".into(),
            ..Default::default()
        }
    }

    fn expanded(c: Channel) -> ExpandedChannel {
        ExpandedChannel {
            channel: c,
            tg_label: None,
            timeslot: None,
            tg_number: None,
            tg_call_type: None,
            tg_inline: false,
        }
    }

    fn model() -> RadioModel {
        RadioModel {
            display_name: "Yaesu FT5D".into(),
            max_name_length: Some(16),
            ..Default::default()
        }
    }

    /// The whole premise of patching: everything outside the three regions we
    /// own survives byte-for-byte. If this ever fails, an operator's APRS and
    /// WIRES-X settings are being silently reverted.
    #[test]
    fn patch_preserves_every_byte_outside_the_patched_regions() {
        let t = template();
        let ec = expanded(chan(1, "W0UPS", 147.0));
        let img = patch_backup(&t, &[&ec], &[], &model(), None).expect("patch");

        assert_eq!(img.len(), t.len());
        for (i, (a, b)) in t.iter().zip(img.iter()).enumerate() {
            let patched = (BANK_INFO_BASE..BANK_INFO_BASE + BANK_COUNT * BANK_INFO_STRIDE)
                .contains(&i)
                || (BANK_BASE..BANK_BASE + BANK_COUNT * BANK_STRIDE).contains(&i)
                || (BANK_USED_BASE..BANK_USED_BASE + BANK_COUNT * 2).contains(&i)
                || (FLAG_BASE..FLAG_BASE + MEM_SLOTS).contains(&i)
                || (MEM_BASE..MEM_BASE + MEM_SLOTS * MEM_STRIDE).contains(&i)
                // The checksum describes the patched contents, so it is ours to
                // rewrite by definition — it is the one byte pair that MUST
                // change when anything else does.
                || (CKSUM_AT..CKSUM_AT + CKSUM_LEN).contains(&i);
            if !patched {
                assert_eq!(a, b, "byte 0x{i:X} outside the patched regions changed");
            }
        }
    }

    /// Frequency, name, duplex and offset round-trip through the record exactly
    /// as the decoder read them off the real radio.
    #[test]
    fn encodes_a_repeater_channel() {
        let mut c = chan(1, "W0UPS", 447.275);
        c.duplex = Some("-".into());
        c.offset = Some(5.0);
        c.tone_mode = Some("TSQL".into());
        c.ctcss_downlink = Some(100.0);
        let ec = expanded(c);
        let img = patch_backup(&template(), &[&ec], &[], &model(), None).expect("patch");

        let r = &img[MEM_BASE..MEM_BASE + MEM_STRIDE];
        assert_eq!(&r[2..5], &[0x44, 0x72, 0x75], "447.275 MHz as BCD kHz");
        assert_eq!((r[1] >> 4) & 3, 1, "minus duplex");
        assert_eq!(&r[0x18..0x1B], &[0x00, 0x50, 0x00], "5 MHz offset");
        assert_eq!(r[0] & 0x0F, 3, "70 cm band code");
        assert_eq!(r[5] & 0x0F, 2, "T Sql");
        assert_eq!(r[0x1B], 12, "100.0 Hz is index 12");
        assert_eq!(&r[8..13], b"W0UPS");
        assert_eq!(r[13], 0xFF, "name is 0xFF-padded");
        assert_eq!(img[FLAG_BASE], 0b0000_0011, "valid + used, sub-VFO allowed");
    }

    /// DN and VW pin the digital mode, so both turn AMS auto-detect off;
    /// analog keeps it on. (#141)
    #[test]
    fn encodes_the_fusion_modes() {
        let digmode_and_automode = |mode: &str| {
            let mut c = chan(1, "C4FM", 438.55);
            c.mode = Some(mode.into());
            let r = encode_record(&expanded(c), "C4FM", Charset::Ascii);
            ((r[5] >> 4) & 3, r[0x1F] & 0x08)
        };
        assert_eq!(digmode_and_automode("FM"), (0, 0x08));
        assert_eq!(digmode_and_automode("YSF"), (2, 0));
        assert_eq!(digmode_and_automode("YSF-VW"), (3, 0));
    }

    /// Issue #32: channels the FT5D can only listen on now reach the encoder,
    /// and they are ordinary memories — the radio polices its own TX bands, and
    /// a radio modified to transmit out of band needs the real TX frequency to
    /// be there. The frequencies themselves are the point: GMRS repeater pairs,
    /// marine, weather and 900 MHz all encode without wrapping the BCD field.
    #[test]
    fn receive_only_channels_encode_as_ordinary_memories() {
        let mut gmrs = chan(1, "GMRS 16", 462.5750);
        gmrs.duplex = Some("+".into());
        gmrs.offset = Some(5.0);
        let noaa = chan(2, "WX1", 162.5500);
        let nine = chan(3, "900", 927.0125);
        let ecs: Vec<_> = [gmrs, noaa, nine].into_iter().map(expanded).collect();
        let refs: Vec<_> = ecs.iter().collect();
        let img = patch_backup(&template(), &refs, &[], &model(), None).expect("patch");

        let r = &img[MEM_BASE..MEM_BASE + MEM_STRIDE];
        assert_eq!(&r[2..5], &[0x46, 0x25, 0x75], "462.575 MHz as BCD kHz");
        assert_eq!((r[1] >> 4) & 3, 2, "plus duplex — the 467 MHz input is kept");
        assert_eq!(&r[0x18..0x1B], &[0x00, 0x50, 0x00], "5 MHz offset");
        assert_eq!(img[FLAG_BASE], 0b0000_0011, "valid + used");

        let wx = &img[MEM_BASE + MEM_STRIDE..MEM_BASE + 2 * MEM_STRIDE];
        assert_eq!(&wx[2..5], &[0x16, 0x25, 0x50], "162.550 MHz");

        let nine_hundred = &img[MEM_BASE + 2 * MEM_STRIDE..MEM_BASE + 3 * MEM_STRIDE];
        assert_eq!(&nine_hundred[2..5], &[0x92, 0x70, 0x12], "927.0125 truncates");
        assert_eq!(
            img[FLAG_BASE + 2] & 0x80,
            0x80,
            "above 580 MHz the sub-band receiver cannot reach it"
        );
    }

    /// Yaesu truncates the frequency to whole kHz and the record's step brings
    /// the missing 500 Hz back. Rounding instead would program the channel
    /// 500 Hz high.
    #[test]
    fn twelve_and_a_half_khz_spacing_truncates_rather_than_rounds() {
        let ec = expanded(chan(1, "ODD", 145.0125));
        let img = patch_backup(&template(), &[&ec], &[], &model(), None).expect("patch");
        assert_eq!(&img[MEM_BASE + 2..MEM_BASE + 5], &[0x14, 0x50, 0x12]);
        assert_eq!(img[MEM_BASE + 1] & 0x0F, 4, "12.5 kHz step");
    }

    /// ADMS's own `add_StepFreq`, transcribed: the stored kHz rounded up onto
    /// the step grid from the band's base. Every off-grid frequency must come
    /// back exact through it, and an on-grid one must keep the 5 kHz step the
    /// FT5D's measured bytes carry.
    #[test]
    fn the_step_gives_yaesus_decoder_the_exact_frequency() {
        const STEP_HZ: [i64; 5] = [5_000, 6_250, 8_330, 10_000, 12_500];
        for hz in [462_562_500i64, 145_012_500, 446_006_250, 446_018_750, 146_520_000, 927_012_500] {
            let i = tune_step_index(hz) as usize;
            let stored = (hz / 1000) * 1000;
            let step = STEP_HZ[i];
            let base = 420_000_000 * (hz >= 420_000_000) as i64 + 144_000_000 * (hz < 420_000_000) as i64;
            let rem = (stored - base) % step;
            let back = if rem == 0 { stored } else { stored + step - rem };
            assert_eq!(back, hz, "{hz} with step index {i}");
        }
        assert_eq!(tune_step_index(146_520_000), 0);
        assert_eq!(tune_step_index(462_562_500), 4);
        assert_eq!(tune_step_index(446_006_250), 1);

        // 8.33 kHz air: ADMS-11's `tbl_Add833KHz` decode gets every slot back
        // to the Hz; the 5 kHz step got none of them.
        const ADD_833: [i64; 12] =
            [0, 8_333, 16_666, 25_000, 33_333, 41_666, 50_000, 58_333, 66_666, 75_000, 83_333, 91_666];
        for hz in [118_008_333i64, 118_016_667, 121_033_300, 132_091_667, 136_983_333] {
            assert_eq!(tune_step_index(hz), 2, "{hz}");
            let stored = (hz / 1000) * 1000;
            let back = ADD_833
                .iter()
                .find_map(|&a| {
                    let t = (a / 1000) * 1000;
                    ((stored - t).rem_euclid(100_000) == 0).then_some(stored + a - t)
                })
                .unwrap_or(stored);
            // 121.0333 (the database's four decimals) comes back as the true
            // channel, 121.03333: within 50 Hz either way.
            assert!((back - hz).abs() < 50, "{hz} came back {back}");
        }
        assert_eq!(tune_step_index(118_025_000), 0, "a 25 kHz air channel is on the 5 kHz grid");
    }

    /// A 900 MHz channel is out of the sub-band receiver's reach, so it must be
    /// masked from VFO B or the radio shows it where it cannot tune.
    #[test]
    fn sets_nosubvfo_above_580_mhz() {
        let ec = expanded(chan(1, "NINE", 927.9));
        let img = patch_backup(&template(), &[&ec], &[], &model(), None).expect("patch");
        assert_eq!(img[FLAG_BASE] & 0x80, 0x80);
    }

    /// Channel lists become banks: membership is a list of (slot − 1) as u16-BE,
    /// terminated by 0xFFFF, and the bank takes the list's name.
    #[test]
    fn channel_lists_become_banks() {
        let a = expanded(chan(10, "A", 146.52));
        let b = expanded(chan(20, "B", 147.0));
        let group = CodeplugGroup {
            list_id: 1,
            list_name: "Denver".into(),
            channels: vec![b.channel.clone()],
        };
        let img =
            patch_backup(&template(), &[&a, &b], &[group], &model(), None).expect("patch");

        // Channel "B" landed in memory slot 2, so the bank entry is 1.
        assert_eq!(&img[BANK_BASE..BANK_BASE + 4], &[0x00, 0x01, 0xFF, 0xFF]);
        let name = &img[BANK_INFO_BASE + 2..BANK_INFO_BASE + 8];
        assert_eq!(name, b"Denver");
        // Bank 2 was not used, so it keeps the factory label and no members.
        assert_eq!(&img[BANK_BASE + BANK_STRIDE..BANK_BASE + BANK_STRIDE + 2], &[0xFF, 0xFF]);
    }

    /// A bank with members is marked in use (`0x0000`), every other bank
    /// unused (`0xFFFF`) — ADMS-11's rule. Before this, only a bank the radio
    /// had already marked could show its members: the second list of a
    /// two-list codeplug landed in a bank CHIRP reads as empty.
    #[test]
    fn banks_with_members_are_marked_in_use() {
        let mut t = template();
        t[BANK_USED_BASE..BANK_USED_BASE + 2].fill(0x00); // the radio's bank 1, in use
        write_checksum(&mut t);
        let a = expanded(chan(10, "A", 146.52));
        let b = expanded(chan(20, "B", 147.0));
        let list = |id, name: &str, c: &ExpandedChannel| CodeplugGroup {
            list_id: id,
            list_name: name.into(),
            channels: vec![c.channel.clone()],
        };
        let groups = [list(1, "One", &a), CodeplugGroup { channels: vec![], ..list(2, "Empty", &a) }, list(3, "Three", &b)];
        let img = patch_backup(&t, &[&a, &b], &groups, &model(), None).expect("patch");
        let used = |b: usize| [img[BANK_USED_BASE + b * 2], img[BANK_USED_BASE + b * 2 + 1]];
        assert_eq!(used(0), [0x00, 0x00]);
        assert_eq!(used(1), [0xFF, 0xFF], "a list with no channels on this radio");
        assert_eq!(used(2), [0x00, 0x00], "a bank the radio had never used");
        for b in 3..BANK_COUNT {
            assert_eq!(used(b), [0xFF, 0xFF], "bank {}", b + 1);
        }
        // No lists at all: every bank unused, the radio's own bank 1 included.
        let img = patch_backup(&t, &[&a], &[], &model(), None).expect("patch");
        assert!(img[BANK_USED_BASE..BANK_USED_BASE + 48].iter().all(|&x| x == 0xFF));
    }

    /// The stale-record trap: a slot the new codeplug does not fill must come
    /// back with its flag cleared, or the radio keeps showing whatever the
    /// operator had there before.
    #[test]
    fn clears_flags_for_slots_the_codeplug_does_not_fill() {
        let mut t = template();
        t[FLAG_BASE + 5] = 0x03; // a channel from the operator's previous codeplug
        write_checksum(&mut t); // the radio's backup would agree with itself
        let ec = expanded(chan(1, "ONE", 146.52));
        let img = patch_backup(&t, &[&ec], &[], &model(), None).expect("patch");

        assert_eq!(img[FLAG_BASE], 0x03, "slot 1 is the channel we programmed");
        assert_eq!(img[FLAG_BASE + 5], 0x00, "slot 6 must no longer exist");
        let at = MEM_BASE + 5 * MEM_STRIDE;
        assert!(img[at..at + MEM_STRIDE].iter().all(|&b| b == 0xFF));
    }

    /// Patch a REAL `BACKUP.dat` and leave the result where a decoder can check
    /// it. Ignored by default and skipped when the file is absent: the input is
    /// a dump of a personal radio, so it lives in the gitignored scratchpad and
    /// can never be part of CI.
    ///
    /// ```text
    /// cargo test --lib patches_the_real_backup -- --ignored --nocapture
    /// python3 scratchpad/ft5d/verify_patched.py
    /// ```
    /// The seven images whose fate on a real FT5D is known, recorded as the only
    /// three numbers that matter about each one.
    ///
    /// `image_sum` is a plain byte sum, so the CONTENT of these dumps is
    /// irrelevant to the rule — only their sums are. Recording
    /// `(computed_sum, stored_checksum, radio_verdict)` keeps the hardware fact
    /// while leaving the personal dumps in the gitignored scratchpad where they
    /// belong, which is what lets the test below run in CI. (#89)
    ///
    /// Measured 2026-08-19 from `scratchpad/ft5d/diag/`; regenerate with the
    /// `#[ignore]`d test below if the dumps ever change.
    const CHECKSUM_FACTS: &[(&str, u32, u32, bool)] = &[
        ("01_radio_original.dat", 0x01C3_8C04, 0x01C3_8C04, true),
        ("04_rt_good.dat", 0x01C3_C5EB, 0x01C3_C5EB, true),
        ("06_rt_fewer.dat", 0x01CF_06CE, 0x01CF_06CE, true),
        ("T1_rt_plus_one_name.dat", 0x01C3_C561, 0x01C3_C561, true),
        ("05_ours_cksum.dat", 0x01CE_E8EE, 0x01C3_E8EE, false),
        ("H1_ours_memory_and_flags.dat", 0x01CF_025A, 0x01C3_025A, false),
        ("H4_wipe_only.dat", 0x01CF_9452, 0x01C3_9452, false),
    ];

    /// A valid-shaped FT5D image whose contents sum to exactly `target` and
    /// whose stored checksum field holds exactly `stored`.
    fn image_with_sum(target: u32, stored: u32) -> Vec<u8> {
        let mut img = vec![0u8; IMAGE_LEN];
        img[MODEL_OFF..MODEL_OFF + MODEL_PREFIX.len()].copy_from_slice(MODEL_PREFIX);
        let mut need = target - image_sum(&img);
        let mut i = CKSUM_AT;
        while need > 0 && i > MODEL_OFF + MODEL_PREFIX.len() {
            i -= 1;
            let add = need.min(0xFF) as u8;
            img[i] = add;
            need -= add as u32;
        }
        assert_eq!(need, 0, "a sum of {target:#010X} does not fit in this image");
        img[CKSUM_AT..CKSUM_AT + CKSUM_LEN].copy_from_slice(&stored.to_be_bytes());
        assert_eq!(image_sum(&img), target);
        img
    }

    /// ★ The rule that a real radio factory-reset itself to teach us, now
    /// runnable without the dumps.
    ///
    /// A 16-bit reading of the checksum fitted every image the radio ACCEPTED,
    /// which is why it shipped. The rejections are what disprove it — and the
    /// numbers say something sharper than "16 bits is wrong": all three
    /// rejected images agree with their stored checksum in the low 16 bits, so
    /// a 16-bit check separates NOTHING. It would have called every one of the
    /// seven good.
    ///
    /// That second assertion is the one with teeth. Any future rule that cannot
    /// tell these two groups apart is the bug we already shipped, and a rule
    /// that only looks at the acceptances cannot tell.
    #[test]
    fn the_checksum_rule_separates_accepted_from_reset_and_a_16_bit_one_cannot() {
        let mut agreed_in_low_word = 0;

        for &(name, sum, stored, accepted) in CHECKSUM_FACTS {
            assert_eq!(
                sum == stored,
                accepted,
                "{name}: the radio {} it, but 32-bit agreement says {}",
                if accepted { "accepted" } else { "reset on" },
                sum == stored
            );

            // Wire the recorded numbers to the real code path.
            let img = image_with_sum(sum, stored);
            assert_eq!(stored_checksum(&img), stored, "{name}");
            assert_eq!(
                validate_backup(&img).is_ok(),
                accepted,
                "{name}: validate_backup disagrees with the radio"
            );

            if sum & 0xFFFF == stored & 0xFFFF {
                agreed_in_low_word += 1;
            }
        }

        assert_eq!(
            agreed_in_low_word,
            CHECKSUM_FACTS.len(),
            "the low 16 bits agree on every one of these images — if that has \
             stopped being true, this test's whole point has moved and the \
             comment above needs rewriting, not the assertion"
        );
    }

    /// The checksum rule, checked against every image whose fate on real
    /// hardware we know. The rejected ones matter as much as the accepted ones:
    /// a 16-bit reading also matched all four acceptances, and only the
    /// rejections show it is 32 bits. Any rule that cannot tell these two
    /// groups apart is the bug we already shipped.
    #[test]
    #[ignore = "needs scratchpad/ft5d/diag/, dumps of a personal radio"]
    fn checksum_separates_images_the_radio_accepted_from_the_ones_it_reset_on() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../scratchpad/ft5d/diag");
        for &(name, sum, stored, accepted) in CHECKSUM_FACTS {
            let img = std::fs::read(format!("{dir}/{name}")).expect(name);
            // Keep CHECKSUM_FACTS honest: it is what the CI test runs on, so a
            // dump that changed must move the numbers, not be silently ignored.
            assert_eq!(image_sum(&img), sum, "{name}: recorded sum is stale");
            assert_eq!(stored_checksum(&img), stored, "{name}: recorded checksum is stale");
            let agrees = stored_checksum(&img) == image_sum(&img);
            assert_eq!(
                agrees, accepted,
                "{name}: radio {} it, but checksum agreement says {agrees}",
                if accepted { "accepted" } else { "reset on" }
            );
            assert_eq!(validate_backup(&img).is_ok(), accepted, "{name}: validate");
            if accepted {
                // Our writer must reproduce it byte for byte, not merely agree.
                let mut ours = img.clone();
                write_checksum(&mut ours);
                assert_eq!(ours, img, "{name}: recomputing changed the image");
            }
        }
    }

    /// The specific trap: a change small enough to leave the low 16 bits of the
    /// sum looking right must still rewrite the high half.
    #[test]
    fn checksum_covers_the_high_half_not_just_the_low_word() {
        let mut a = template();
        // Push the sum past a 16-bit boundary the way emptying a slot does.
        a[MEM_BASE] = 0xFF;
        write_checksum(&mut a);
        assert_eq!(stored_checksum(&a), image_sum(&a));
        assert!(
            image_sum(&a) > 0xFFFF,
            "a real image sums well past 16 bits, so the high half carries meaning"
        );
    }

    /// A patched image must carry a checksum matching its own new contents —
    /// the failure that factory-reset a real FT5D was carrying the template's.
    #[test]
    fn patching_rewrites_the_checksum() {
        let t = template();
        let ec = expanded(chan(1, "W0UPS", 146.520));
        let img = patch_backup(&t, &[&ec], &[], &model(), None).expect("patch");
        let stored = stored_checksum(&img);
        let want = image_sum(&img);
        assert_eq!(stored, want, "checksum must describe the patched contents");
        assert_ne!(
            stored,
            stored_checksum(&t),
            "and must not still be the template's"
        );
    }

    #[test]
    #[ignore = "needs scratchpad/ft5d/ft5d_01_real.dat, a dump of a personal radio"]
    fn patches_the_real_backup() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../scratchpad/ft5d");
        let src = format!("{dir}/ft5d_01_real.dat");
        let template = std::fs::read(&src).unwrap_or_else(|e| {
            panic!("this test needs {src} ({e}). It is #[ignore]d because scratchpad/ is \
                    gitignored — running it without the file must FAIL, not quietly pass \
                    having asserted nothing. (#89)")
        });

        let mut repeater = chan(1, "W0UPS", 447.275);
        repeater.duplex = Some("-".into());
        repeater.offset = Some(5.0);
        repeater.tone_mode = Some("TSQL".into());
        repeater.ctcss_downlink = Some(100.0);
        let mut simplex = chan(2, "146.520", 146.52);
        simplex.power = Some("Low".into());
        let mut fusion = chan(3, "PI.C4FM", 438.55);
        fusion.mode = Some("YSF".into());

        let rows = [expanded(repeater), expanded(simplex), expanded(fusion)];
        let refs: Vec<&ExpandedChannel> = rows.iter().collect();
        let group = CodeplugGroup {
            list_id: 1,
            list_name: "Front Range".into(),
            channels: rows.iter().map(|ec| ec.channel.clone()).collect(),
        };
        // A profile's worth of settings rides along, so the dump exercises the
        // settings writer against real neighbouring bytes rather than zeros.
        let settings = r#"{
            "squelch-vfo-a": 4,
            "mycall-callsign": "WW8L",
            "opening-message-flag": "Message",
            "opening-message-message-padded-yaesu": "CODEPLUG MAGIC",
            "aprs-aprs-units-temperature-f": "C"
        }"#;
        let img = patch_backup(&template, &refs, &[group], &model(), Some(settings))
            .expect("patch");

        assert_eq!(img.len(), template.len());
        std::fs::write(format!("{dir}/ft5d_patched.dat"), &img).expect("write");
        eprintln!("wrote {dir}/ft5d_patched.dat");
    }

    /// Refuse to patch anything that is not an FT5D backup — the file is
    /// overwritten in place, so a wrong guess costs the operator their data.
    #[test]
    fn rejects_files_that_are_not_ft5d_backups() {
        assert!(validate_backup(&[0u8; 128]).is_err(), "wrong size");
        let mut wrong = template();
        wrong[MODEL_OFF..MODEL_OFF + 5].copy_from_slice(b"AH72M"); // an FT3D
        assert!(validate_backup(&wrong).is_err(), "wrong model token");
        assert!(validate_backup(&template()).is_ok());
    }

    // ---- The FT5D's siblings (#168) ----

    /// A split-container card file (FT2D / FT-1D) whose gaps carry a pattern
    /// nothing should touch, with a valid checksum.
    fn split_template() -> Vec<u8> {
        let mut t = vec![0xAAu8; SPLIT_LEN];
        t[SPLIT_LOW..SPLIT_HIGH_AT].fill(0x5C);
        t[SPLIT_CKSUM_AT + CKSUM_LEN..].fill(0x5C);
        write_checksum_v(&crate::radios::yaesu_ft2d::VARIANT, &mut t);
        t
    }

    /// ADMS-8 and ADMS-6 read the 131072-byte file as two runs, the second
    /// starting at 0x10000, and sum exactly those runs into 0x1FF00. A body
    /// offset past 0xFEC0 must therefore land 0x140 further on in the file.
    #[test]
    fn split_container_maps_the_body_around_its_gap() {
        let v = &crate::radios::yaesu_ft2d::VARIANT;
        let t = split_template();
        assert!(validate_backup_v(v, &t).is_ok());
        let mut body = body_of(v, &t);
        assert_eq!(body.len(), IMAGE_LEN, "the body is the FT3D/FT5D file's length");
        body[0x10] = 0x01; // low run
        body[MEM_BASE] = 0x02; // still low: 0x2D40
        body[0xBEC0] = 0x03; // APRS, low
        body[SPLIT_LOW] = 0x04; // first byte of the high run
        body[0x12000] = 0x05; // well inside the high run
        let f = file_of(v, &t, &body);
        assert_eq!(f.len(), SPLIT_LEN);
        assert_eq!(f[0x10], 0x01);
        assert_eq!(f[MEM_BASE], 0x02);
        assert_eq!(f[0xBEC0], 0x03);
        assert_eq!(f[SPLIT_HIGH_AT], 0x04);
        assert_eq!(f[0x12000 - SPLIT_LOW + SPLIT_HIGH_AT], 0x05);
        // The gaps are the template's, untouched.
        assert!(f[SPLIT_LOW..SPLIT_HIGH_AT].iter().all(|&b| b == 0x5C));
        assert!(f[SPLIT_CKSUM_AT + CKSUM_LEN..].iter().all(|&b| b == 0x5C));
        assert_eq!(body_of(v, &f), body, "round trip");
    }

    /// The gap bytes are outside the sum: changing one must not change it,
    /// and a byte in the high run must.
    #[test]
    fn split_checksum_sums_only_the_two_runs() {
        let v = &crate::radios::yaesu_ft2d::VARIANT;
        let t = split_template();
        let base = file_sum(v, &t);
        let mut gap = t.clone();
        gap[SPLIT_LOW + 3] ^= 0xFF;
        assert_eq!(file_sum(v, &gap), base, "gap byte outside the sum");
        assert!(validate_backup_v(v, &gap).is_ok());
        let mut hi = t.clone();
        hi[SPLIT_HIGH_AT + 0x100] = hi[SPLIT_HIGH_AT + 0x100].wrapping_add(1);
        assert_eq!(file_sum(v, &hi), base.wrapping_add(1));
        assert!(validate_backup_v(v, &hi).is_err(), "stale checksum refused");
        // Stored big-endian at 0x1FF00.
        assert_eq!(&t[SPLIT_CKSUM_AT..SPLIT_CKSUM_AT + 4], &base.to_be_bytes());
    }

    /// Each container refuses the other's size, and says which radio it is.
    #[test]
    fn a_backup_of_the_other_container_is_refused_by_size() {
        let ft2d = &crate::radios::yaesu_ft2d::VARIANT;
        let ft3d = &crate::radios::yaesu_ft3d::VARIANT;
        let e = validate_backup_v(ft2d, &template()).unwrap_err();
        assert!(e.contains("FT3D or FT5D"), "{e}");
        let e = validate_backup_v(ft3d, &split_template()).unwrap_err();
        assert!(e.contains("FT2D or FT-1D"), "{e}");
    }

    /// The FT3D's file is the FT5D's container with its own token; each
    /// refuses the other's.
    #[test]
    fn ft3d_and_ft5d_refuse_each_others_backups() {
        let ft3d = &crate::radios::yaesu_ft3d::VARIANT;
        let mut t = vec![0xAAu8; IMAGE_LEN];
        t[MODEL_OFF..MODEL_OFF + 5].copy_from_slice(b"AH72M");
        write_checksum_v(ft3d, &mut t);
        assert!(validate_backup_v(ft3d, &t).is_ok());
        assert!(validate_backup(&t).is_err(), "the FT5D refuses an FT3D backup");
        let e = validate_backup_v(ft3d, &template()).unwrap_err();
        assert!(e.contains("AH82") && e.contains("AH72"), "{e}");
    }

    /// The FT-1D's names are in its own table (CHIRP `ft1d.CHARSET`, ADMS-6
    /// `tbl_HalfCode` — they agree on all 79 codes), 0xFF-padded; a character
    /// the table lacks is dropped. The FT2D-class names are ASCII.
    #[test]
    fn ft1d_names_use_the_radios_character_table() {
        assert_eq!(
            &label_field(Charset::Yaesu, "W1aw-2 /?")[..9],
            &[32, 1, 37, 59, 70, 2, 36, 71, 77]
        );
        assert_eq!(label_field(Charset::Yaesu, "W1aw-2 /?")[9], 0xFF);
        assert_eq!(&label_field(Charset::Yaesu, "A~B")[..3], &[10, 11, 0xFF]);
        assert_eq!(&label_field(Charset::Ascii, "W1aw")[..5], b"W1aw\xFF");
        for (i, c) in YAESU_CHARS.chars().enumerate() {
            assert_eq!(yaesu_code(c), Some(i as u8));
            assert_eq!(yaesu_char(i as u8), Some(c));
        }
        assert_eq!(YAESU_CHARS.chars().count(), 79);
    }

    /// A whole FT-1D export through the split container: memory name in the
    /// radio's table, bank name too with its width bytes cleared, the checksum
    /// rewritten at 0x1FF00, and nothing outside the patched regions moved.
    #[test]
    fn ft1d_export_patches_names_banks_and_checksum_through_the_split_file() {
        let v = &crate::radios::yaesu_ft1d::VARIANT;
        let t = split_template();
        let a = expanded(chan(10, "Rpt 1", 146.94));
        let group = CodeplugGroup {
            list_id: 1,
            list_name: "Home".into(),
            channels: vec![a.channel.clone()],
        };
        let f = patch_backup_v(v, &t, &[&a], &[group], &model(), None).expect("patch");
        assert_eq!(f.len(), SPLIT_LEN);
        assert!(validate_backup_v(v, &f).is_ok(), "checksum rewritten");
        let body = body_of(v, &f);
        let name = &body[MEM_BASE + 8..MEM_BASE + 8 + 6];
        assert_eq!(name, &[27, 52, 56, 36, 1, 0xFF], "Rpt 1 in the FT-1D table");
        let bi = BANK_INFO_BASE;
        assert_eq!(&body[bi..bi + 2], &[0, 0], "bank-name width bits cleared");
        assert_eq!(&body[bi + 2..bi + 7], &[17, 51, 49, 41, 0xFF], "Home");
        // The gap is the template's.
        assert!(f[SPLIT_LOW..SPLIT_HIGH_AT].iter().all(|&b| b == 0x5C));
        assert!(f[SPLIT_CKSUM_AT + CKSUM_LEN..].iter().all(|&b| b == 0x5C));
    }

    /// The FT2D: same split file, ASCII names.
    #[test]
    fn ft2d_export_writes_ascii_names() {
        let v = &crate::radios::yaesu_ft2d::VARIANT;
        let a = expanded(chan(10, "Rpt 1", 146.94));
        let f = patch_backup_v(v, &split_template(), &[&a], &[], &model(), None).expect("patch");
        let body = body_of(v, &f);
        assert_eq!(&body[MEM_BASE + 8..MEM_BASE + 14], b"Rpt 1\xFF");
        assert!(validate_backup_v(v, &f).is_ok());
    }
}
