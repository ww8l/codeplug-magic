//! FT-60 memories: the 16-byte record, the name table, the skip bits, the
//! bank bitmaps and the channel encoder.
//!
//! The record is CHIRP's `struct mem` (`ft60.py`), bit fields high bit first:
//!
//! ```text
//! byte  0      used:1  unknown1:1  isnarrow:1  isam:1  duplex:4
//! byte  1..4   freq, 3 bytes of BCD in 10 kHz units; byte 1's top two bits
//!              are flags (0x80 = +5 kHz, 0x40 = a 12.5 kHz-step frequency)
//! byte  4      unknown2:1  step:3  unknown2_1:1  tmode:3
//! byte  5..8   tx_freq, as freq — the TX frequency of a split memory, else 0
//! byte  8      power:2  tone:6        (index into the 50 CTCSS tones)
//! byte  9      unknown4:1  dtcs:7     (index into the 104 DCS codes)
//! byte 10      unknown5
//! byte 11..13  unknown5_1:1  offset:15, big-endian, 50 kHz units
//! byte 13..16  unknown6
//! ```
//!
//! One tone and one DCS code serve both directions; the cross modes say which
//! is sent and which is listened for. DCS polarity is the radio's global
//! DCS.N/R menu (14), not a memory's.
//!
//! The encoder starts from the record already in the slot and changes only
//! what the channel says, the way CHIRP's `set_memory` does, so a memory
//! written back over itself is unchanged — the anchor test measures that on
//! every one of the 64 records CHIRP's radio-written image holds. A slot the
//! radio never used starts from CHIRP's fresh record (sixteen zero bytes and
//! its default tone) with byte 10 set to `0F`, as the radio and FT-60
//! Commander both hold it ([`fresh_record`]).
//!
//! Two more bits FT-60 Commander names: byte 4's top bit (`unknown2` to CHIRP)
//! is the memory's CLOCK SHIFT (menu 9), and its skip values SKIP / ONLY are
//! CHIRP's `S` / `P`. Neither has a channel field: a slot written back with the
//! frequency it already held keeps both, and any other channel gets neither.

use super::layout::{
    memory_offset, name_offset, BANKS_AT, BANK_BYTES, ENTRY_LEN, NAME_ENTRY, NAME_LEN,
    SKIPS_AT,
};
use crate::commands::export;
use crate::models::Channel;

/// CHIRP `chirp_common.TONES`, tenths of a hertz. The manual's TN FRQ table
/// (menu 50) is the same 50 tones in the same order.
pub(crate) const TONES_DHZ: [u16; 50] = [
    670, 693, 719, 744, 770, 797, 825, 854, 885, 915, 948, 974, 1000, 1035, 1072, 1109, 1148,
    1188, 1230, 1273, 1318, 1365, 1413, 1462, 1514, 1567, 1598, 1622, 1655, 1679, 1713, 1738,
    1773, 1799, 1835, 1862, 1899, 1928, 1966, 1995, 2035, 2065, 2107, 2181, 2257, 2291, 2336,
    2418, 2503, 2541,
];

/// CHIRP `chirp_common.DTCS_CODES`; the manual's DCS.COD table (menu 13) is
/// the same 104 codes in the same order.
pub(crate) const DTCS_CODES: [u16; 104] = [
    23, 25, 26, 31, 32, 36, 43, 47, 51, 53, 54, 65, 71, 72, 73, 74, 114, 115, 116, 122, 125, 131,
    132, 134, 143, 145, 152, 155, 156, 162, 165, 172, 174, 205, 212, 223, 225, 226, 243, 244, 245,
    246, 251, 252, 255, 261, 263, 265, 266, 271, 274, 306, 311, 315, 325, 331, 332, 343, 346, 351,
    356, 364, 365, 371, 411, 412, 413, 423, 431, 432, 445, 446, 452, 454, 455, 462, 464, 465, 466,
    503, 506, 516, 523, 526, 532, 546, 565, 606, 612, 624, 627, 631, 632, 654, 662, 664, 703, 712,
    723, 731, 732, 734, 743, 754,
];

/// The radio's character set, one index per cell (CHIRP `CHARSET`, corrected
/// to the radio's segment display in CHIRP #8189). CHIRP writes `o`, `u` and
/// a back-quote for three glyphs with no ASCII form; this encoder never sends
/// them, and two cells both read `/` (the first is what is written).
pub(crate) const CHARSET: &[u8; 64] =
    b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ !`o$%&'()*+,-./|;/=>?@[u]^_";
const SPACE: u8 = 36;

// `duplex` — CHIRP `DUPLEX = ["", "", "-", "+", "split", "off"]`.
pub(crate) const DUPLEX_MINUS: u8 = 2;
pub(crate) const DUPLEX_PLUS: u8 = 3;
pub(crate) const DUPLEX_SPLIT: u8 = 4;
pub(crate) const DUPLEX_OFF: u8 = 5;

// `tmode` — CHIRP `TMODES`. 3 is the manual's REV TN (reverse tone squelch).
pub(crate) const TMODE_OFF: u8 = 0;
pub(crate) const TMODE_TONE: u8 = 1;
pub(crate) const TMODE_TSQL: u8 = 2;
pub(crate) const TMODE_TSQL_R: u8 = 3;
pub(crate) const TMODE_DTCS: u8 = 4;
pub(crate) const TMODE_DTCS_ENC: u8 = 5;
pub(crate) const TMODE_TONE_DTCS: u8 = 6;
pub(crate) const TMODE_DTCS_TONE: u8 = 7;

/// `power`: CHIRP's levels in the order they are stored (manual: High 5 W,
/// Middle 2 W, Low 0.5 W).
pub(crate) const POWER_LEVELS: [&str; 3] = ["High", "Mid", "Low"];
/// `step` indexes CHIRP's `STEPS` (5, 10, 12.5, 15, 20, 25, 50, 100 kHz);
/// the encoder only ever picks the first or the third.
const STEP_5: u8 = 0;
/// Byte 4's top bit: the memory's CLOCK SHIFT (menu 9), as FT-60 Commander
/// writes it; `unknown2` to CHIRP.
const CLOCK_SHIFT: u8 = 0x80;
const STEP_12_5: u8 = 2;

/// The record CHIRP fills a never-used slot from (`set_raw("\x00" * 16)`).
pub(crate) const BLANK: [u8; ENTRY_LEN] = [0; ENTRY_LEN];

// ============================================================
// Frequencies
// ============================================================

/// CHIRP's `required_step`: the first step in its list that reaches `hz`.
fn required_step_is_12_5(hz: u64) -> bool {
    for step in [5000u64, 10000, 12500, 6250, 2500, 1000, 500] {
        if hz.is_multiple_of(step) {
            return step == 12500;
        }
    }
    false
}

/// CHIRP `_decode_freq`: the three bytes as BCD — the flag bits read as part
/// of the top digit — times 10 kHz, then the flags taken back out.
pub(crate) fn decode_freq(raw: &[u8]) -> u64 {
    let mut digits: u64 = 0;
    for &b in &raw[..3] {
        digits = digits * 100 + u64::from(b >> 4) * 10 + u64::from(b & 0x0F);
    }
    let mut freq = digits * 10_000;
    if freq > 8_000_000_000 {
        freq = freq - 8_000_000_000 + 5000;
    }
    if freq > 4_000_000_000 {
        freq -= 4_000_000_000;
        for _ in 0..3 {
            freq += 2500;
            if required_step_is_12_5(freq) {
                break;
            }
        }
    }
    freq
}

/// CHIRP `_encode_freq` + `freq[0].set_bits(flags)`. A frequency that would
/// not decode back to itself is refused: the radio cannot hold it.
pub(crate) fn encode_freq(hz: u64) -> Result<[u8; 3], String> {
    let tens = hz / 10_000;
    if tens > 99_999 {
        return Err(format!("{:.4} MHz is above what the radio can store", hz as f64 / 1e6));
    }
    let mut raw = [0u8; 3];
    let mut v = tens;
    for b in raw.iter_mut().rev() {
        let two = (v % 100) as u8;
        v /= 100;
        *b = (two / 10) << 4 | (two % 10);
    }
    if hz % 10_000 >= 5000 {
        raw[0] |= 0x80;
    }
    let fractional = !hz.is_multiple_of(5000) && (hz.is_multiple_of(12_500) || hz.is_multiple_of(6250));
    if fractional {
        raw[0] |= 0x40;
    }
    if decode_freq(&raw) != hz {
        return Err(format!(
            "{:.5} MHz is not on a step the radio can store (5 kHz or 12.5 kHz)",
            hz as f64 / 1e6
        ));
    }
    Ok(raw)
}

fn mhz_to_hz(mhz: f64) -> u64 {
    (mhz * 1e6).round() as u64
}

// ============================================================
// Record fields
// ============================================================

pub(crate) fn is_used(m: &[u8; ENTRY_LEN]) -> bool {
    m[0] & 0x80 != 0
}

pub(crate) fn duplex(m: &[u8; ENTRY_LEN]) -> u8 {
    m[0] & 0x0F
}

fn tmode(m: &[u8; ENTRY_LEN]) -> u8 {
    m[4] & 0x07
}

fn set_tmode(m: &mut [u8; ENTRY_LEN], t: u8) {
    m[4] = (m[4] & !0x07) | (t & 0x07);
}

fn set_tone(m: &mut [u8; ENTRY_LEN], idx: u8) {
    m[8] = (m[8] & 0xC0) | (idx & 0x3F);
}

fn set_dtcs(m: &mut [u8; ENTRY_LEN], idx: u8) {
    m[9] = (m[9] & 0x80) | (idx & 0x7F);
}

fn offset_50k(m: &[u8; ENTRY_LEN]) -> u16 {
    u16::from_be_bytes([m[11], m[12]]) & 0x7FFF
}

fn set_offset_50k(m: &mut [u8; ENTRY_LEN], v: u16) {
    let keep = u16::from_be_bytes([m[11], m[12]]) & 0x8000;
    m[11..13].copy_from_slice(&(keep | (v & 0x7FFF)).to_be_bytes());
}

pub(crate) fn mode_text(m: &[u8; ENTRY_LEN]) -> &'static str {
    // CHIRP: `isam and "AM" or isnarrow and "NFM" or "FM"`.
    if m[0] & 0x10 != 0 {
        "AM"
    } else if m[0] & 0x20 != 0 {
        "NFM"
    } else {
        "FM"
    }
}

pub(crate) fn power_text(m: &[u8; ENTRY_LEN]) -> &'static str {
    POWER_LEVELS.get((m[8] >> 6) as usize).copied().unwrap_or("?")
}

fn tone_hz(m: &[u8; ENTRY_LEN]) -> Option<f64> {
    TONES_DHZ.get((m[8] & 0x3F) as usize).map(|&t| f64::from(t) / 10.0)
}

fn dcs_text(m: &[u8; ENTRY_LEN]) -> Option<String> {
    DTCS_CODES.get((m[9] & 0x7F) as usize).map(|&d| format!("{d:03}"))
}

// ============================================================
// The image
// ============================================================

pub(crate) fn read_record(image: &[u8], slot: usize) -> [u8; ENTRY_LEN] {
    let at = memory_offset(slot);
    let mut m = [0u8; ENTRY_LEN];
    m.copy_from_slice(&image[at..at + ENTRY_LEN]);
    m
}

/// CHIRP `set_memory` with `mem.empty`: the used bit goes, nothing else.
pub(crate) fn clear_slot(image: &mut [u8], slot: usize) {
    image[memory_offset(slot)] &= 0x7F;
}

/// The 8-byte name entry.
pub(crate) fn read_name_entry(image: &[u8], slot: usize) -> [u8; NAME_ENTRY] {
    let at = name_offset(slot);
    let mut n = [0u8; NAME_ENTRY];
    n.copy_from_slice(&image[at..at + NAME_ENTRY]);
    n
}

/// The memory's tag, as CHIRP shows it: only when both `use_name` and
/// `valid` are set; cells up to the first `FF`, trailing spaces trimmed.
pub(crate) fn name_text(entry: &[u8; NAME_ENTRY]) -> String {
    if entry[6] & 0x80 == 0 || entry[7] & 0x80 == 0 {
        return String::new();
    }
    entry[..NAME_LEN]
        .iter()
        .take_while(|&&b| b != 0xFF)
        .map(|&b| CHARSET.get(b as usize).map_or('?', |&c| c as char))
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// What the radio can show of `name`: upper-cased, characters it has no cell
/// for dropped (CHIRP's `filter_name`), six at most.
pub(crate) fn filter_name(name: &str) -> String {
    name.to_uppercase()
        .chars()
        .filter(|c| c.is_ascii() && !matches!(c, '`' | 'o' | 'u') && CHARSET.contains(&(*c as u8)))
        .take(NAME_LEN)
        .collect()
}

/// CHIRP `_encode_name` + `use_name`/`valid`: six indices, space padded, both
/// flags set when the name is not blank. The flag bytes' low bits are kept.
pub(crate) fn encode_name(entry: &[u8; NAME_ENTRY], name: &str) -> [u8; NAME_ENTRY] {
    let name = filter_name(name);
    let mut out = *entry;
    for (i, cell) in out[..NAME_LEN].iter_mut().enumerate() {
        *cell = name
            .as_bytes()
            .get(i)
            .and_then(|c| CHARSET.iter().position(|x| x == c))
            .map_or(SPACE, |p| p as u8);
    }
    let on = !name.trim().is_empty();
    out[6] = (out[6] & 0x7F) | if on { 0x80 } else { 0 };
    out[7] = (out[7] & 0x7F) | if on { 0x80 } else { 0 };
    out
}

/// Scan skip (`""`, `S`, `P`), two bits per memory, memory 1 in the low bits.
#[cfg(test)]
pub(crate) fn skip(image: &[u8], slot: usize) -> u8 {
    (image[SKIPS_AT + slot / 4] >> (2 * (slot % 4))) & 0x03
}

pub(crate) fn set_skip(image: &mut [u8], slot: usize, v: u8) {
    let shift = 2 * (slot % 4);
    let b = &mut image[SKIPS_AT + slot / 4];
    *b = (*b & !(0x03 << shift)) | ((v & 0x03) << shift);
}

fn bank_bit(bank: usize, slot: usize) -> (usize, u8) {
    (BANKS_AT + bank * BANK_BYTES + slot / 8, 1 << (slot % 8))
}

#[cfg(test)]
pub(crate) fn in_bank(image: &[u8], bank: usize, slot: usize) -> bool {
    let (at, mask) = bank_bit(bank, slot);
    image[at] & mask != 0
}

pub(crate) fn set_in_bank(image: &mut [u8], bank: usize, slot: usize, on: bool) {
    let (at, mask) = bank_bit(bank, slot);
    if on {
        image[at] |= mask;
    } else {
        image[at] &= !mask;
    }
}

/// Write `record` and its name into `slot`. The slot's scan skip is kept only
/// when it already held this frequency — the same channel written back; any
/// other channel gets CHIRP's fresh skip (none), so it does not inherit a skip
/// set for whatever used the slot before.
pub(crate) fn store(image: &mut [u8], slot: usize, record: &[u8; ENTRY_LEN], name: &str) {
    let old = read_record(image, slot);
    let same = is_used(&old) && old[1..4] == record[1..4];
    let at = memory_offset(slot);
    image[at..at + ENTRY_LEN].copy_from_slice(record);
    let n = encode_name(&read_name_entry(image, slot), name);
    let at = name_offset(slot);
    image[at..at + NAME_ENTRY].copy_from_slice(&n);
    if !same {
        set_skip(image, slot, 0);
    }
}

// ============================================================
// Channel <-> record
// ============================================================

fn tone_index(hz: f64) -> Result<u8, String> {
    let dhz = (hz * 10.0).round() as u16;
    TONES_DHZ
        .iter()
        .position(|&t| t == dhz)
        .map(|i| i as u8)
        .ok_or_else(|| format!("{hz:.1} Hz is not one of the radio's 50 CTCSS tones"))
}

fn dcs_index(code: &str) -> Result<u8, String> {
    code.trim()
        .parse::<u16>()
        .ok()
        .and_then(|n| DTCS_CODES.iter().position(|&c| c == n))
        .map(|i| i as u8)
        .ok_or_else(|| format!("DCS {code} is not one of the radio's 104 codes"))
}

/// The record for `c` in a slot holding `base` (a used record) or nothing.
///
/// Refuses rather than guesses: a mode other than FM, NFM or AM, a frequency
/// off the radio's steps, a tone or code not in its tables, a tone squelch
/// whose two tones differ (one tone field). A shift that is not a multiple of
/// 50 kHz goes as a split, which the radio stores exactly.
pub(crate) fn encode_channel(c: &Channel, base: Option<&[u8; ENTRY_LEN]>) -> Result<[u8; ENTRY_LEN], String> {
    let mut m = base.copied().unwrap_or_else(fresh_record);
    m[0] |= 0x80;

    let rx = mhz_to_hz(c.rx_freq);
    let raw = encode_freq(rx)?;
    m[1..4].copy_from_slice(&raw);

    let want = c.mode.as_deref().unwrap_or("FM").to_ascii_uppercase();
    let (am, narrow) = match want.as_str() {
        "FM" => (false, false),
        "NFM" => (false, true),
        "AM" => (true, false),
        other => return Err(format!("mode {other} has no memory mode on this radio")),
    };
    m[0] = (m[0] & !0x30) | if narrow { 0x20 } else { 0 } | if am { 0x10 } else { 0 };

    // The memory's tuning step. A slot already holding this frequency keeps
    // its own: CHIRP's radio-written image has memories on 5 kHz frequencies
    // stored with a 12.5 kHz step. Otherwise the step that reaches the
    // frequency (every storable one is on 5 or 12.5 kHz).
    //
    // Clock shift (byte 4's top bit, menu 9) follows the same rule: a channel
    // that is not the one the slot held does not inherit it.
    if base.is_none_or(|b| decode_freq(&b[1..4]) != rx) {
        let s = if rx.is_multiple_of(5000) { STEP_5 } else { STEP_12_5 };
        m[4] = (m[4] & !0x70 & !CLOCK_SHIFT) | (s << 4);
    }

    // Duplex. CHIRP zeroes `tx_freq` unless split, and the offset field when
    // split or off; a simplex memory keeps whatever offset the slot held.
    let tx = mhz_to_hz(export::tx_frequency(c));
    let set_duplex = |m: &mut [u8; ENTRY_LEN], d: u8| m[0] = (m[0] & 0xF0) | d;
    let shift = tx.abs_diff(rx);
    if c.duplex.as_deref() == Some("off") {
        set_duplex(&mut m, DUPLEX_OFF);
        m[5..8].fill(0);
        set_offset_50k(&mut m, 0);
    } else if c.duplex.as_deref() == Some("split") || (tx != rx && (!shift.is_multiple_of(50_000) || shift / 50_000 > 0x7FFF)) {
        let raw = encode_freq(tx).map_err(|e| format!("TX {e}"))?;
        set_duplex(&mut m, DUPLEX_SPLIT);
        m[5..8].copy_from_slice(&raw);
        set_offset_50k(&mut m, 0);
    } else if tx != rx {
        set_duplex(&mut m, if tx > rx { DUPLEX_PLUS } else { DUPLEX_MINUS });
        m[5..8].fill(0);
        set_offset_50k(&mut m, (shift / 50_000) as u16);
    } else {
        // Simplex: 0 and 1 both read as simplex; a slot already simplex keeps
        // its own.
        if duplex(&m) > 1 {
            set_duplex(&mut m, 0);
        }
        m[5..8].fill(0);
    }

    encode_tone(c, &mut m)?;

    let power = match c.power.as_deref() {
        Some(p) if p.eq_ignore_ascii_case("Low") => 2,
        Some(p) if ["Mid", "Med", "Medium", "Middle"].iter().any(|x| p.eq_ignore_ascii_case(x)) => 1,
        _ => 0,
    };
    m[8] = (m[8] & 0x3F) | (power << 6);
    Ok(m)
}

/// What a channel's tone fields come to on a Yaesu with one CTCSS tone and one
/// DCS code per memory and split tone types: this radio's `tmode`, then the
/// tone's and the code's table index where the mode has one. The FT-70D stores
/// the same table under its own mode numbers.
pub(crate) fn tone_parts(c: &Channel) -> Result<(u8, Option<u8>, Option<u8>), String> {
    let need_tone = |hz: Option<f64>| hz.ok_or("a CTCSS tone mode with no tone".to_string()).and_then(tone_index);
    let need_dcs = |code: Option<&str>| code.ok_or("a DCS tone mode with no code".to_string()).and_then(dcs_index);

    let mode = c.tone_mode.as_deref().unwrap_or("off");
    Ok(if mode.eq_ignore_ascii_case("Tone") {
        (TMODE_TONE, Some(need_tone(c.ctcss_uplink.or(c.ctcss_downlink))?), None)
    } else if mode.eq_ignore_ascii_case("TSQL") {
        if let (Some(u), Some(d)) = (c.ctcss_uplink, c.ctcss_downlink) {
            if (u - d).abs() > 0.05 {
                return Err(format!(
                    "tone squelch with {u:.1} Hz up and {d:.1} Hz down — the radio has one tone for both"
                ));
            }
        }
        (TMODE_TSQL, Some(need_tone(c.ctcss_downlink.or(c.ctcss_uplink))?), None)
    } else if mode.eq_ignore_ascii_case("DTCS") {
        let code = need_dcs(c.dcs_code.as_deref())?;
        if let Some(rx) = c.dcs_rx_code.as_deref().filter(|s| !s.trim().is_empty()) {
            if dcs_index(rx)? != code {
                return Err(format!(
                    "DCS {} out and {rx} in — the radio has one code for both",
                    c.dcs_code.as_deref().unwrap_or("")
                ));
            }
        }
        (TMODE_DTCS, None, Some(code))
    } else if mode.eq_ignore_ascii_case("Cross") {
        let (txh, rxh) = c.cross_mode.split_once("->").unwrap_or((c.cross_mode.as_str(), ""));
        let same_tone = matches!((c.ctcss_uplink, c.ctcss_downlink), (Some(u), Some(d)) if (u - d).abs() <= 0.05);
        let same_code = match (c.dcs_code.as_deref(), c.dcs_rx_code.as_deref()) {
            (Some(t), Some(r)) => dcs_index(t).ok().is_some_and(|t| dcs_index(r).ok() == Some(t)),
            _ => false,
        };
        match (txh.trim(), rxh.trim()) {
            // The same tone or code both ways is what the radio's own TSQL and
            // DCS are: written as those, so the receive squelch is kept.
            ("Tone", "Tone") if same_tone => (TMODE_TSQL, Some(need_tone(c.ctcss_uplink)?), None),
            ("DTCS", "DTCS") if same_code => (TMODE_DTCS, None, Some(need_dcs(c.dcs_code.as_deref())?)),
            ("Tone", "DTCS") => (
                TMODE_TONE_DTCS,
                Some(need_tone(c.ctcss_uplink)?),
                Some(need_dcs(c.dcs_rx_code.as_deref().or(c.dcs_code.as_deref()))?),
            ),
            ("DTCS", "Tone") => (
                TMODE_DTCS_TONE,
                Some(need_tone(c.ctcss_downlink)?),
                Some(need_dcs(c.dcs_code.as_deref())?),
            ),
            // No receive half, or one the radio cannot pair with this TX
            // half: the TX half is kept (the project's rule for a cross mode a
            // radio lacks), so the repeater still opens.
            ("DTCS", _) => (TMODE_DTCS_ENC, None, Some(need_dcs(c.dcs_code.as_deref())?)),
            ("Tone", _) => (TMODE_TONE, Some(need_tone(c.ctcss_uplink)?), None),
            ("", _) => (TMODE_OFF, None, None),
            (other, _) => return Err(format!("cross mode {other:?} has no form on this radio")),
        }
    } else if mode.eq_ignore_ascii_case("off") || mode.eq_ignore_ascii_case("none") || mode.is_empty() {
        (TMODE_OFF, None, None)
    } else {
        return Err(format!("tone mode {mode} has no form on this radio"));
    })
}

fn encode_tone(c: &Channel, m: &mut [u8; ENTRY_LEN]) -> Result<(), String> {
    let (tmode, tone, dcs) = tone_parts(c)?;
    set_tmode(m, tmode);
    if let Some(t) = tone {
        set_tone(m, t);
    }
    if let Some(d) = dcs {
        set_dtcs(m, d);
    }
    Ok(())
}

/// A fresh record: CHIRP's — sixteen zero bytes, then the fields a channel
/// that sets no tone still writes, `rtone` 88.5 Hz and DCS 023 (index 0) —
/// with one departure, byte 10 = `0F`. Every one of the 1000 records in
/// CHIRP's radio-written image holds `0F` there, used or not, and so does
/// every new memory FT-60 Commander writes; CHIRP alone writes `00`. Nothing
/// names the byte.
pub(crate) const BYTE10: u8 = 0x0F;

pub(crate) fn fresh_record() -> [u8; ENTRY_LEN] {
    let mut m = BLANK;
    m[10] = BYTE10;
    set_tone(&mut m, tone_index(88.5).expect("88.5 Hz is a standard tone"));
    m
}

/// The channel a record describes, in the app's vocabulary.
pub(crate) fn decode_channel(m: &[u8; ENTRY_LEN]) -> Channel {
    let rx = decode_freq(&m[1..4]);
    let mut c = Channel {
        rx_freq: rx as f64 / 1e6,
        mode: Some(mode_text(m).to_string()),
        power: Some(power_text(m).to_string()),
        dcs_polarity: "NN".to_string(),
        cross_mode: "Tone->Tone".to_string(),
        ..Default::default()
    };
    let off = f64::from(offset_50k(m)) * 50_000.0 / 1e6;
    match duplex(m) {
        DUPLEX_PLUS => {
            c.duplex = Some("+".into());
            c.offset = Some(off);
            c.tx_freq = Some(c.rx_freq + off);
        }
        DUPLEX_MINUS => {
            c.duplex = Some("-".into());
            c.offset = Some(off);
            c.tx_freq = Some(c.rx_freq - off);
        }
        DUPLEX_SPLIT if decode_freq(&m[5..8]) != 0 => {
            c.duplex = Some("split".into());
            c.tx_freq = Some(decode_freq(&m[5..8]) as f64 / 1e6);
        }
        DUPLEX_SPLIT | DUPLEX_OFF => c.duplex = Some("off".into()),
        _ => {}
    }
    let (mode, cross) = match tmode(m) {
        TMODE_TONE => ("Tone", None),
        TMODE_TSQL => ("TSQL", None),
        TMODE_TSQL_R => ("TSQL-R", None),
        TMODE_DTCS => ("DTCS", None),
        TMODE_DTCS_ENC => ("Cross", Some("DTCS->")),
        TMODE_TONE_DTCS => ("Cross", Some("Tone->DTCS")),
        TMODE_DTCS_TONE => ("Cross", Some("DTCS->Tone")),
        _ => ("off", None),
    };
    c.tone_mode = Some(mode.into());
    if let Some(x) = cross {
        c.cross_mode = x.into();
    }
    match tmode(m) {
        TMODE_TONE | TMODE_TONE_DTCS => c.ctcss_uplink = tone_hz(m),
        TMODE_TSQL | TMODE_TSQL_R => {
            c.ctcss_uplink = tone_hz(m);
            c.ctcss_downlink = tone_hz(m);
        }
        TMODE_DTCS_TONE => c.ctcss_downlink = tone_hz(m),
        _ => {}
    }
    match tmode(m) {
        TMODE_DTCS => {
            c.dcs_code = dcs_text(m);
            c.dcs_rx_code = dcs_text(m);
        }
        TMODE_DTCS_ENC | TMODE_DTCS_TONE => c.dcs_code = dcs_text(m),
        TMODE_TONE_DTCS => c.dcs_rx_code = dcs_text(m),
        _ => {}
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Memory 1 of CHIRP's radio-written image: 145.430 MHz, − 600 kHz,
    /// tone 100.0 Hz (index 12), High, step 5 kHz, `unknown5` 0x0F.
    const REAL: [u8; ENTRY_LEN] =
        [0x82, 0x01, 0x45, 0x43, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x00, 0x0F, 0x00, 0x0C, 0x00, 0x00, 0x00];

    fn fm(rx: f64, tx: f64) -> Channel {
        Channel {
            rx_freq: rx,
            tx_freq: Some(tx),
            mode: Some("FM".into()),
            dcs_polarity: "NN".into(),
            cross_mode: "Tone->Tone".into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_real_record_decodes_and_goes_back_unchanged() {
        let c = decode_channel(&REAL);
        assert_eq!(c.rx_freq, 145.43);
        assert_eq!((c.duplex.as_deref(), c.offset), (Some("-"), Some(0.6)));
        assert_eq!(c.tone_mode.as_deref(), Some("off"));
        assert_eq!(c.power.as_deref(), Some("High"));
        assert_eq!(encode_channel(&c, Some(&REAL)).unwrap(), REAL);
    }

    /// What FT-60 Commander 1.0.0 writes for a new 146.520 MHz FM memory with
    /// no tone and no shift (its write into the VM's mock radio, 2026-12-20).
    #[test]
    fn a_fresh_record_is_what_ft60_commander_writes() {
        let m = encode_channel(&fm(146.52, 146.52), None).unwrap();
        assert_eq!(m, [0x80, 0x01, 0x46, 0x52, 0, 0, 0, 0, 0x08, 0, 0x0F, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn the_frequency_flags_are_chirps() {
        for (hz, raw) in [
            (146_520_000, [0x01, 0x46, 0x52]),
            (146_525_000, [0x81, 0x46, 0x52]),
            (145_437_500, [0xC1, 0x45, 0x43]),
            (145_412_500, [0x41, 0x45, 0x41]),
            (999_990_000, [0x09, 0x99, 0x99]),
        ] {
            assert_eq!(encode_freq(hz).unwrap(), raw, "{hz}");
            assert_eq!(decode_freq(&raw), hz);
        }
        // 6.25 and 2.5 kHz frequencies do not come back: refused.
        assert!(encode_freq(145_431_250).unwrap_err().contains("step"));
        assert!(encode_freq(145_432_500).is_err());
    }

    #[test]
    fn shifts_splits_and_off() {
        let m = encode_channel(&fm(442.1, 447.1), None).unwrap();
        assert_eq!((duplex(&m), offset_50k(&m)), (DUPLEX_PLUS, 100));
        // 1.235 MHz is not 50 kHz steps: a split.
        let m = encode_channel(&fm(146.0, 147.235), None).unwrap();
        assert_eq!(duplex(&m), DUPLEX_SPLIT);
        assert_eq!(decode_freq(&m[5..8]), 147_235_000);
        assert_eq!(offset_50k(&m), 0);
        let mut c = fm(162.55, 162.55);
        c.duplex = Some("off".into());
        let m = encode_channel(&c, None).unwrap();
        assert_eq!(duplex(&m), DUPLEX_OFF);
        assert_eq!(decode_channel(&m).duplex.as_deref(), Some("off"));
    }

    #[test]
    fn tones_and_cross_modes() {
        let mut c = fm(146.0, 146.6);
        c.tone_mode = Some("Cross".into());
        c.cross_mode = "Tone->DTCS".into();
        c.ctcss_uplink = Some(123.0);
        c.dcs_rx_code = Some("754".into());
        let m = encode_channel(&c, None).unwrap();
        assert_eq!((tmode(&m), m[8] & 0x3F, m[9]), (TMODE_TONE_DTCS, 18, 103));
        let back = decode_channel(&m);
        assert_eq!((back.cross_mode.as_str(), back.ctcss_uplink, back.dcs_rx_code.as_deref()), ("Tone->DTCS", Some(123.0), Some("754")));

        c.cross_mode = "DTCS->DTCS".into();
        c.dcs_code = Some("023".into());
        assert_eq!(tmode(&encode_channel(&c, None).unwrap()), TMODE_DTCS_ENC, "TX half kept");
        c.cross_mode = "Tone->Tone".into();
        c.ctcss_downlink = Some(88.5);
        assert_eq!(tmode(&encode_channel(&c, None).unwrap()), TMODE_TONE, "TX half kept");
        // The same tone or code both ways is the radio's TSQL / DCS.
        c.ctcss_downlink = Some(123.0);
        let m = encode_channel(&c, None).unwrap();
        assert_eq!((tmode(&m), m[8] & 0x3F), (TMODE_TSQL, 18));
        c.cross_mode = "DTCS->DTCS".into();
        c.dcs_code = Some("754".into());
        c.dcs_rx_code = Some("754".into());
        let m = encode_channel(&c, None).unwrap();
        assert_eq!((tmode(&m), m[9]), (TMODE_DTCS, 103));

        let mut c = fm(146.0, 146.0);
        c.tone_mode = Some("TSQL".into());
        c.ctcss_uplink = Some(100.0);
        c.ctcss_downlink = Some(123.0);
        assert!(encode_channel(&c, None).unwrap_err().contains("one tone"));
        c.tone_mode = Some("DTCS".into());
        c.dcs_code = Some("023".into());
        c.dcs_rx_code = Some("025".into());
        assert!(encode_channel(&c, None).unwrap_err().contains("one code"));
    }

    #[test]
    fn names_power_and_modes() {
        let entry = [0xFFu8; NAME_ENTRY];
        let n = encode_name(&entry, "w8abc~x");
        assert_eq!(&n[..6], &[32, 8, 10, 11, 12, 33]);
        assert_eq!((n[6], n[7]), (0xFF, 0xFF));
        assert_eq!(name_text(&n), "W8ABCX");
        let blank = encode_name(&entry, "  ");
        assert_eq!((blank[6], blank[7]), (0x7F, 0x7F));
        assert_eq!(name_text(&blank), "");

        let mut c = fm(446.0, 446.0);
        c.mode = Some("NFM".into());
        c.power = Some("Med".into());
        let m = encode_channel(&c, None).unwrap();
        assert_eq!((mode_text(&m), power_text(&m)), ("NFM", "Mid"));
        c.mode = Some("USB".into());
        assert!(encode_channel(&c, None).unwrap_err().contains("USB"));
    }

    #[test]
    fn a_different_channel_does_not_inherit_skip_or_clock_shift() {
        let mut image = vec![0u8; super::super::layout::IMAGE_LEN];
        let mut own = REAL;
        own[4] |= CLOCK_SHIFT;
        let at = memory_offset(3);
        image[at..at + ENTRY_LEN].copy_from_slice(&own);
        set_skip(&mut image, 3, 1);
        // The same channel back: both kept.
        let same = encode_channel(&decode_channel(&own), Some(&own)).unwrap();
        assert_eq!(same[4] & CLOCK_SHIFT, CLOCK_SHIFT);
        store(&mut image, 3, &same, "AA4RI");
        assert_eq!(skip(&image, 3), 1);
        // Another channel in that slot: neither.
        let other = encode_channel(&fm(146.52, 146.52), Some(&own)).unwrap();
        assert_eq!(other[4] & CLOCK_SHIFT, 0);
        store(&mut image, 3, &other, "CALL");
        assert_eq!(skip(&image, 3), 0);
    }

    #[test]
    fn skips_and_banks_are_lsb_first() {
        let mut image = vec![0u8; super::super::layout::IMAGE_LEN];
        set_skip(&mut image, 5, 2);
        assert_eq!(image[SKIPS_AT + 1], 0x08);
        assert_eq!(skip(&image, 5), 2);
        set_in_bank(&mut image, 3, 9, true);
        assert_eq!(image[BANKS_AT + 3 * BANK_BYTES + 1], 0x02);
        assert!(in_bank(&image, 3, 9));
    }
}
