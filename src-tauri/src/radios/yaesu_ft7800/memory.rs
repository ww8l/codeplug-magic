//! Memories of the FT-7800 family: three packings of one record.
//!
//! The FT-7800's (and FT-7900's) record **is the FT-60's**, bit for bit —
//! `yaesuconf`'s author found the same on a radio, and G4HFQ's FTB7800 reads
//! every field that way — so the FT-60's encoder builds it here, with one
//! difference: the power field has four levels, not three. CHIRP keeps the
//! shift in one byte of it and wraps above 12.75 MHz; the field is 16 bits.
//!
//! The FT-8800 and FT-8900 hold the same fields repacked ([`to_canon`] /
//! [`from_canon`]), bits high first:
//!
//! ```text
//!          FT-8800                                 FT-8900
//! byte  0  used:1 ?:1 narrow:1 am:1 ?:1 duplex:3   used:1 skip:2 right:1 ?:1 duplex:3
//! byte 1-3 freq                                    freq
//! byte  4  clock shift:1 step:3 power:2 tmode:2    mode:2 show name:1 ?:1 power:2 tmode:2
//! byte 5-7 split                                   split
//! byte  8  show name:1 ?:1 tone:6                  ?:2 tone:6
//! byte  9  name valid:1 dcs:7                      name valid:1 dcs:7
//! byte 10-15  six name cells of 6 bits; the shift (50 kHz units, 12 bits) sits
//!             in the cells' top two bits, highest first
//! ```
//!
//! CHIRP reads the shift from the last four cells only, which wraps it above
//! 12.75 MHz; FTB8800 and FTB8900 read all six (measured: a bit in cell 1 adds
//! 51.2 MHz, one in cell 2 adds 12.8).
//!
//! Their tone modes stop at DCS (no split tones, no reverse tone), so a channel
//! that sends a tone and listens for something else keeps its TX tone there, and
//! one that sends DCS without listening for the same code is left out.

use super::layout::{Layout, Record, Side, ENTRY_LEN, NAME_LEN};
use crate::commands::export;
use crate::models::Channel;
use crate::radios::yaesu_ft60::memory as ft60;

pub(crate) type Rec = [u8; ENTRY_LEN];

/// Cells the four radios share (CHIRP's `CHARSET`): the FT-60's index for
/// each of these characters is the same.
const NAME_CHARS: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ *+,-/|[]_";
const SPACE: u8 = 36;
/// `power`, in stored order (FT-7800R manual: 50 / 20 / 10 / 5 W on 144 MHz).
pub(crate) const POWER_LEVELS: [&str; 4] = ["High", "Mid1", "Mid2", "Low"];
/// The largest shift the radios' menus offer, 99.95 MHz, in 50 kHz units.
const SHIFT_MAX: f64 = 1999.0;

pub(crate) fn is_used(m: &Rec) -> bool {
    m[0] & 0x80 != 0
}

pub(crate) fn read_record(image: &[u8], side: &Side, slot: usize) -> Rec {
    let at = side.memory + slot * ENTRY_LEN;
    image[at..at + ENTRY_LEN].try_into().expect("16 bytes")
}

/// CHIRP's delete: the used bit goes, nothing else.
pub(crate) fn clear_slot(image: &mut [u8], side: &Side, slot: usize) {
    image[side.memory + slot * ENTRY_LEN] &= 0x7F;
}

fn packed_shift(m: &Rec) -> u16 {
    m[10..16].iter().fold(0, |v, b| v << 2 | u16::from(b >> 6))
}

/// A record as the FT-60's: the form its decoder and encoder work in.
pub(crate) fn to_canon(kind: Record, m: &Rec) -> Rec {
    if kind == Record::Ft7800 {
        return *m;
    }
    let mut c = [0u8; ENTRY_LEN];
    c[1..4].copy_from_slice(&m[1..4]);
    c[5..8].copy_from_slice(&m[5..8]);
    let tmode = [ft60::TMODE_OFF, ft60::TMODE_TONE, ft60::TMODE_TSQL, ft60::TMODE_DTCS][(m[4] & 3) as usize];
    c[8] = (m[4] >> 2 & 3) << 6 | (m[8] & 0x3F);
    c[9] = m[9] & 0x7F;
    c[10] = ft60::BYTE10;
    c[11..13].copy_from_slice(&packed_shift(m).to_be_bytes());
    if kind == Record::Ft8800 {
        c[0] = m[0] & 0xB7;
        c[4] = m[4] & 0xF0 | tmode;
    } else {
        let mode = [0x00, 0x20, 0x10, 0x00][(m[4] >> 6) as usize];
        c[0] = m[0] & 0x87 | mode;
        c[4] = tmode;
    }
    c
}

/// [`to_canon`]'s inverse, over `old`'s name cells and unnamed bits.
fn from_canon(kind: Record, c: &Rec, old: &Rec) -> Result<Rec, String> {
    if kind == Record::Ft7800 {
        return Ok(*c);
    }
    let mut m = *old;
    m[1..4].copy_from_slice(&c[1..4]);
    m[5..8].copy_from_slice(&c[5..8]);
    let tmode = match c[4] & 7 {
        ft60::TMODE_OFF => 0,
        // The TX half of a split tone: these radios have none.
        ft60::TMODE_TONE | ft60::TMODE_TONE_DTCS => 1,
        ft60::TMODE_TSQL => 2,
        ft60::TMODE_DTCS => 3,
        // Not the TX half here: the radio's DCS also mutes the receiver until
        // the code comes back, so the channel would send and hear nothing.
        ft60::TMODE_DTCS_ENC | ft60::TMODE_DTCS_TONE => {
            return Err("it sends DCS without listening for the same code, and this radio's DCS mutes the \
                        receiver until that code is heard"
                .into())
        }
        _ => return Err("reverse tone squelch has no form on this radio".into()),
    };
    let power = c[8] >> 6;
    if kind == Record::Ft8800 {
        m[0] = old[0] & 0x48 | c[0] & 0xB7;
        m[4] = c[4] & 0xF0 | power << 2 | tmode;
    } else {
        let mode = if c[0] & 0x10 != 0 { 2 } else { c[0] >> 5 & 1 };
        m[0] = old[0] & 0x68 | c[0] & 0x87;
        m[4] = mode << 6 | old[4] & 0x30 | power << 2 | tmode;
        // The memory shows on the right (sub) band only where that band can
        // tune it (CHIRP: 108-480 MHz).
        let hz = ft60::decode_freq(&c[1..4]);
        if (108_000_000..=480_000_000).contains(&hz) {
            m[0] |= 0x10;
        }
    }
    m[8] = old[8] & 0xC0 | c[8] & 0x3F;
    m[9] = old[9] & 0x80 | c[9] & 0x7F;
    let shift = u16::from_be_bytes([c[11], c[12]]) & 0x7FFF;
    for (i, b) in m[10..16].iter_mut().enumerate() {
        *b = *b & 0x3F | ((shift >> (10 - 2 * i) & 3) as u8) << 6;
    }
    Ok(m)
}

/// The record for `c`, over the one in the slot. The rules are the FT-60
/// encoder's: refused rather than guessed, and a slot already holding the
/// channel's frequency keeps its own step and clock shift.
///
/// `off` is not a value these radios have: such a channel is simplex here and
/// the caller says so. A shift above the menus' 99.95 MHz goes as a split.
pub(crate) fn encode_channel(l: &Layout, c: &Channel, old: &Rec) -> Result<Rec, String> {
    let mut c = c.clone();
    if c.duplex.as_deref() == Some("off") {
        c.duplex = None;
        c.offset = None;
        c.tx_freq = Some(c.rx_freq);
    }
    let shift = ((export::tx_frequency(&c) - c.rx_freq).abs() * 1e6 / 50_000.0).round();
    if shift > SHIFT_MAX {
        c.duplex = Some("split".into());
        c.tx_freq = Some(export::tx_frequency(&c));
    }
    let base = to_canon(l.record, old);
    let held = is_used(old).then_some(&base);
    let mut m = ft60::encode_channel(&c, held)?;
    // Above 700 MHz there is no 5 kHz step (FT-7900R manual, menu 43).
    let hz = ft60::decode_freq(&m[1..4]);
    if hz >= 700_000_000 && held.is_none_or(|b| b[1..4] != m[1..4]) {
        let step = if hz.is_multiple_of(12_500) { 2 } else { 1 };
        m[4] = m[4] & !0x70 | step << 4;
    }
    let power = match c.power.as_deref() {
        Some(p) if p.eq_ignore_ascii_case("Low") => 3,
        Some(p) if ["Mid2", "Mid-2", "Low2"].iter().any(|x| p.eq_ignore_ascii_case(x)) => 2,
        Some(p) if ["Mid", "Mid1", "Mid-1", "Med", "Medium", "Middle"].iter().any(|x| p.eq_ignore_ascii_case(x)) => 1,
        _ => 0,
    };
    m[8] = m[8] & 0x3F | power << 6;
    // The same channel written back keeps the bits nobody names; any other
    // starts clean.
    let same = is_used(old) && old[1..4] == m[1..4];
    let over = if same { *old } else { [0; ENTRY_LEN] };
    from_canon(l.record, &m, &over)
}

/// The channel a record describes. The two "simplex" values, 0 and 1, read
/// alike; anything above split is no value these radios have.
pub(crate) fn decode_channel(l: &Layout, m: &Rec) -> Channel {
    let mut canon = to_canon(l.record, m);
    if canon[0] & 7 > ft60::DUPLEX_SPLIT {
        canon[0] &= !7;
    }
    let mut c = ft60::decode_channel(&canon);
    if c.duplex.as_deref() == Some("off") {
        c.duplex = None;
    }
    c.power = Some(power_text(l, m).to_string());
    c
}

pub(crate) fn power_text(l: &Layout, m: &Rec) -> &'static str {
    let raw = if l.record == Record::Ft7800 { m[8] >> 6 } else { m[4] >> 2 & 3 };
    POWER_LEVELS[raw as usize]
}

// ============================================================
// Names
// ============================================================

/// What the radio can show: upper-cased, characters it lacks dropped, six.
pub(crate) fn filter_name(name: &str) -> String {
    name.to_uppercase().chars().filter(|c| c.is_ascii() && NAME_CHARS.contains(&(*c as u8))).take(NAME_LEN).collect()
}

/// (cells, shown, valid) of a slot's name.
fn name_cells(l: &Layout, image: &[u8], side: &Side, slot: usize) -> ([u8; NAME_LEN], bool, bool) {
    let m = read_record(image, side, slot);
    let mut cells = [0u8; NAME_LEN];
    match l.record {
        Record::Ft7800 => {
            let at = l.names + slot * 8;
            cells.copy_from_slice(&image[at..at + NAME_LEN]);
            return (cells, image[at + 6] & 0x80 != 0, image[at + 7] & 0x80 != 0);
        }
        _ => cells.iter_mut().zip(&m[10..16]).for_each(|(c, b)| *c = b & 0x3F),
    }
    let shown = if l.record == Record::Ft8800 { m[8] & 0x80 != 0 } else { m[4] & 0x20 != 0 };
    (cells, shown, m[9] & 0x80 != 0)
}

/// The memory's name, shown on the radio or not; empty when none was stored.
pub(crate) fn name_text(l: &Layout, image: &[u8], side: &Side, slot: usize) -> String {
    let (cells, _, valid) = name_cells(l, image, side, slot);
    if !valid {
        return String::new();
    }
    let text: String = cells
        .iter()
        .take_while(|&&b| b != 0xFF)
        .map(|&b| ft60::CHARSET.get(b as usize).filter(|c| NAME_CHARS.contains(c)).map_or(' ', |&c| c as char))
        .collect();
    text.trim_end().to_string()
}

fn put_name(l: &Layout, image: &mut [u8], side: &Side, slot: usize, name: &str) {
    let on = !name.trim().is_empty();
    let cell = |i: usize| {
        name.as_bytes().get(i).and_then(|c| ft60::CHARSET.iter().position(|x| x == c)).map_or(SPACE, |p| p as u8)
    };
    let set = |b: &mut u8, bit: u8| *b = if on { *b | bit } else { *b & !bit };
    let at = side.memory + slot * ENTRY_LEN;
    match l.record {
        Record::Ft7800 => {
            let at = l.names + slot * 8;
            for i in 0..NAME_LEN {
                image[at + i] = cell(i);
            }
            set(&mut image[at + 6], 0x80);
            set(&mut image[at + 7], 0x80);
        }
        kind => {
            for i in 0..NAME_LEN {
                image[at + 10 + i] = image[at + 10 + i] & 0xC0 | cell(i);
            }
            set(&mut image[at + if kind == Record::Ft8800 { 8 } else { 4 }], if kind == Record::Ft8800 { 0x80 } else { 0x20 });
            set(&mut image[at + 9], 0x80);
        }
    }
}

// ============================================================
// Skips and banks: first memory in the high bits
// ============================================================

/// The slot's scan skip in each of its tables (0 none, 1 SKIP, 2 only-scan).
#[cfg(test)]
pub(crate) fn skips(l: &Layout, image: &[u8], side: &Side, slot: usize) -> Vec<u8> {
    if l.record == Record::Ft8900 {
        return vec![read_record(image, side, slot)[0] >> 5 & 3];
    }
    side.skips.iter().map(|t| image[t + slot / 4] >> (6 - 2 * (slot % 4)) & 3).collect()
}

fn clear_skips(l: &Layout, image: &mut [u8], side: &Side, slot: usize) {
    if l.record == Record::Ft8900 {
        image[side.memory + slot * ENTRY_LEN] &= !0x60;
    }
    for t in side.skips {
        image[t + slot / 4] &= !(3 << (6 - 2 * (slot % 4)));
    }
}

#[cfg(test)]
pub(crate) fn in_bank(l: &Layout, image: &[u8], side: &Side, bank: usize, slot: usize) -> bool {
    side.banks.is_some_and(|b| image[b + bank * l.bank_bytes + slot / 8] & 0x80 >> (slot % 8) != 0)
}

pub(crate) fn set_in_bank(l: &Layout, image: &mut [u8], side: &Side, bank: usize, slot: usize, on: bool) {
    let Some(b) = side.banks else { return };
    let (at, bit) = (b + bank * l.bank_bytes + slot / 8, 0x80 >> (slot % 8));
    image[at] = if on { image[at] | bit } else { image[at] & !bit };
}

/// Write a record and its name. A slot that already held this frequency under
/// this name keeps its name cells, whether the radio shows the name, and its
/// scan skips — the same channel written back. Any other channel starts with
/// none of those.
pub(crate) fn store(l: &Layout, image: &mut [u8], side: &Side, slot: usize, record: &Rec, name: &str) {
    let old = read_record(image, side, slot);
    let same = is_used(&old) && old[1..4] == record[1..4];
    let name = filter_name(name);
    let keep_name = same && name_text(l, image, side, slot) == name.trim_end();
    let at = side.memory + slot * ENTRY_LEN;
    image[at..at + ENTRY_LEN].copy_from_slice(record);
    if !keep_name {
        put_name(l, image, side, slot, &name);
    }
    if !same {
        clear_skips(l, image, side, slot);
    }
}
