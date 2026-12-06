//! FT-817 / FT-817ND / FT-818ND memories: the 26-byte record, the two bitmaps,
//! and the channel encoder.
//!
//! The record is CHIRP's `mem_struct` (`ft817.py`; `ft818.py` repeats it
//! unchanged). Bit fields are listed high bit first, as CHIRP's bitwise syntax
//! reads them:
//!
//! ```text
//! byte  0      tag_on_off:1  tag_default:1  unknown1:3  mode:3
//! byte  1      duplex:2  is_duplex:1  is_cwdig_narrow:1  is_fm_narrow:1  freq_range:3
//! byte  2      skip:1  unknown2:1  ipo:1  att:1  unknown3:4
//! byte  3      ssb_step:2  am_step:3  fm_step:3
//! byte  4      unknown4:6  tmode:2
//! byte  5      unknown5:2  tx_mode:3  tx_freq_range:3
//! byte  6      unknown6:1  unknown_toneflag:1  tone:6     (index into TONES_DHZ)
//! byte  7      unknown7:1  dcs:7                         (index into DTCS_CODES)
//! byte  8..10  rit, u16 little-endian
//! byte 10..14  freq, u32 BIG-endian, units of 10 Hz
//! byte 14..18  offset, u32 big-endian, 10 Hz — the shift, or the TX frequency
//!              when duplex is split
//! byte 18..26  tag (name), ASCII, space padded
//! ```
//!
//! This is not the FT-857D's record (28 bytes, two tones, a cross-tone bit), and
//! nothing here is shared with that driver.
//!
//! ## What the radio-written images show
//!
//! CHIRP's FT-817, FT-817ND and FT-817ND US test images carry records the radio
//! wrote itself (their unknown bits are set in ways CHIRP's encoder never
//! produces). Three things the encoder is built around, all from those images:
//!
//! - **`is_duplex` is not what decides the shift.** Three of the FT-817ND's
//!   memories (42, 58, 84 — repeaters named "RU+4A", "RU+12A", "RU+25A", each
//!   with a CTCSS tone) hold `duplex = +` and a 1.6 MHz offset with `is_duplex`
//!   clear. CHIRP reads them as simplex; G4HFQ's FTBasicMMO, a clone
//!   programmer sold for these radios for twenty years, reads them as Plus 1.6
//!   (its CSV export of CHIRP's own image), and on writing sets `is_duplex` for
//!   +/− and clears it for split. The project's rule is to follow the
//!   programmer where it and CHIRP disagree, so the shift is decoded from the
//!   duplex bits alone. What is *written* is a record both programs read the
//!   same way: `is_duplex` set for +, − and split (CHIRP needs it; FTBasicMMO
//!   ignores it), both cleared for simplex — and a slot already holding the
//!   same shift keeps its own `is_duplex`, so the radio's records go back
//!   unchanged. Which reading the radio itself makes is not known.
//! - **Bit 7 of byte 4, and byte 5's `tx_mode`, are set on most memories** —
//!   101 of 102 on the FT-817ND. Nothing names them; they are never touched.
//! - **The step byte varies** (0x48, 0x4B, 0x63, 0x88). Channels carry no
//!   tuning step, so an existing record's is kept and a fresh one gets CHIRP's
//!   default for a 5 kHz step (0x88), which is what all 200 of the FT-818ND
//!   image's CHIRP-written memories hold.
//!
//! The rule that follows: [`encode_channel`] starts from the record already in
//! the slot and changes only what the channel says. A slot that never held a
//! record starts from CHIRP's fresh record ([`blank_memory`]).

use super::layout::{Layout, ENTRY_LEN, NAME_LEN, NAME_OFFSET};
use crate::commands::export;
use crate::models::Channel;

/// CTCSS tones in tenths of a hertz — CHIRP's `chirp_common.TONES`, the 50
/// standard tones. The order is CHIRP's and is the radio's by the FT-817ND
/// image: its memories' tone indices decode to tones in use in Italy (94.8,
/// 118.8, 123.0 Hz …) under this table.
pub(crate) const TONES_DHZ: [u16; 50] = [
    670, 693, 719, 744, 770, 797, 825, 854, 885, 915, 948, 974, 1000, 1035, 1072, 1109, 1148,
    1188, 1230, 1273, 1318, 1365, 1413, 1462, 1514, 1567, 1598, 1622, 1655, 1679, 1713, 1738,
    1773, 1799, 1835, 1862, 1899, 1928, 1966, 1995, 2035, 2065, 2107, 2181, 2257, 2291, 2336,
    2418, 2503, 2541,
];

/// DCS codes as the radio displays them (octal digits) — CHIRP's
/// `chirp_common.DTCS_CODES`, 104 of them. No image holds a DCS memory: the
/// order is CHIRP's alone.
pub(crate) const DTCS_CODES: [u16; 104] = [
    23, 25, 26, 31, 32, 36, 43, 47, 51, 53, 54, 65, 71, 72, 73, 74, 114, 115, 116, 122, 125, 131,
    132, 134, 143, 145, 152, 155, 156, 162, 165, 172, 174, 205, 212, 223, 225, 226, 243, 244, 245,
    246, 251, 252, 255, 261, 263, 265, 266, 271, 274, 306, 311, 315, 325, 331, 332, 343, 346, 351,
    356, 364, 365, 371, 411, 412, 413, 423, 431, 432, 445, 446, 452, 454, 455, 462, 464, 465, 466,
    503, 506, 516, 523, 526, 532, 546, 565, 606, 612, 624, 627, 631, 632, 654, 662, 664, 703, 712,
    723, 731, 732, 734, 743, 754,
];

// `mode` — CHIRP's MODES order. Narrow is a separate bit, not a mode.
pub(crate) const MODE_LSB: u8 = 0;
pub(crate) const MODE_USB: u8 = 1;
pub(crate) const MODE_CW: u8 = 2;
pub(crate) const MODE_CWR: u8 = 3;
pub(crate) const MODE_AM: u8 = 4;
pub(crate) const MODE_FM: u8 = 5;
pub(crate) const MODE_DIG: u8 = 6;
pub(crate) const MODE_PKT: u8 = 7;

pub(crate) const DUPLEX_NONE: u8 = 0;
pub(crate) const DUPLEX_MINUS: u8 = 1;
pub(crate) const DUPLEX_PLUS: u8 = 2;
pub(crate) const DUPLEX_SPLIT: u8 = 3;

// `tmode` — CHIRP's TMODES: "", Tone, TSQL, DTCS. The FT-817 has no cross-tone
// and one tone field for both Tone and TSQL.
pub(crate) const TMODE_OFF: u8 = 0;
pub(crate) const TMODE_TONE: u8 = 1;
pub(crate) const TMODE_TSQL: u8 = 2;
pub(crate) const TMODE_DTCS: u8 = 3;

/// The radio's `freq_range` code is an index into this list (Hz, `lo..hi`) —
/// CHIRP's `VALID_BANDS`, and the order is load-bearing: every one of the 312
/// visible memories in CHIRP's four images holds the index this gives. A
/// frequency in none of them is outside the receiver and cannot be stored.
///
/// ⚠ CHIRP tests `lo < f < hi`, so a frequency exactly on an edge (33, 56, 76,
/// 108, 137, 154, 420 or 470 MHz, or 100 kHz) falls through every range and
/// CHIRP writes code 6, which is no range. This encoder tests `lo <= f < hi`,
/// the code the radio itself writes for the band the frequency starts.
pub(crate) const FREQ_RANGES: [(u32, u32); 6] = [
    (100_000, 33_000_000),
    (33_000_000, 56_000_000),
    (76_000_000, 108_000_000),
    (108_000_000, 137_000_000),
    (137_000_000, 154_000_000),
    (420_000_000, 470_000_000),
];
/// Range 2 is broadcast FM: the radio receives it in WFM only (CHIRP:
/// "Only FM is supported in this band").
const BROADCAST_RANGE: u8 = 2;

/// The radio's `freq_range` code for `hz`, or `None` outside every range.
pub(crate) fn freq_range(hz: u32) -> Option<u8> {
    FREQ_RANGES.iter().position(|&(lo, hi)| hz >= lo && hz < hi).map(|i| i as u8)
}

/// One record, fully decoded. Every bit is carried, named or not, so
/// [`encode_memory`] is byte-identical by construction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ft817Memory {
    pub tag_on_off: bool,
    pub tag_default: bool,
    pub unknown1: u8,
    pub mode: u8,
    pub duplex: u8,
    pub is_duplex: bool,
    pub is_cwdig_narrow: bool,
    pub is_fm_narrow: bool,
    pub freq_range: u8,
    /// Byte 2 whole: skip, IPO, ATT and five unknown bits. The app has no
    /// channel field for any of them, so they are only ever preserved.
    pub flags2: u8,
    /// Byte 3 whole: the three per-mode tuning steps. Preserved, never computed.
    pub steps: u8,
    pub unknown4: u8,
    pub tmode: u8,
    pub unknown5: u8,
    pub tx_mode: u8,
    pub tx_freq_range: u8,
    /// Bytes 6 and 7 whole, flag bits and all.
    pub tone: u8,
    pub dcs: u8,
    pub rit: u16,
    pub freq_10hz: u32,
    pub offset_10hz: u32,
    pub name: [u8; NAME_LEN],
}

/// The low six bits of byte 6 are the tone index; bit 6 is CHIRP's
/// `unknown_toneflag`, which it forces to 0 because a set flag garbles the
/// tone menu (CHIRP bugs #88, #163). Bit 7 is kept.
const TONE_INDEX: u8 = 0x3F;
const TONE_KEEP: u8 = 0x80;
const DCS_INDEX: u8 = 0x7F;

/// Decode a 26-byte record. Total: never fails, never normalises.
pub(crate) fn decode_memory(m: &[u8; ENTRY_LEN]) -> Ft817Memory {
    let mut name = [0u8; NAME_LEN];
    name.copy_from_slice(&m[NAME_OFFSET..NAME_OFFSET + NAME_LEN]);
    Ft817Memory {
        tag_on_off: m[0] & 0x80 != 0,
        tag_default: m[0] & 0x40 != 0,
        unknown1: (m[0] >> 3) & 0x07,
        mode: m[0] & 0x07,
        duplex: m[1] >> 6,
        is_duplex: m[1] & 0x20 != 0,
        is_cwdig_narrow: m[1] & 0x10 != 0,
        is_fm_narrow: m[1] & 0x08 != 0,
        freq_range: m[1] & 0x07,
        flags2: m[2],
        steps: m[3],
        unknown4: m[4] >> 2,
        tmode: m[4] & 0x03,
        unknown5: m[5] >> 6,
        tx_mode: (m[5] >> 3) & 0x07,
        tx_freq_range: m[5] & 0x07,
        tone: m[6],
        dcs: m[7],
        rit: u16::from_le_bytes([m[8], m[9]]),
        freq_10hz: u32::from_be_bytes([m[10], m[11], m[12], m[13]]),
        offset_10hz: u32::from_be_bytes([m[14], m[15], m[16], m[17]]),
        name,
    }
}

/// Re-emit a decoded record. Byte-identical for anything [`decode_memory`]
/// produced.
pub(crate) fn encode_memory(d: &Ft817Memory) -> [u8; ENTRY_LEN] {
    let mut m = [0u8; ENTRY_LEN];
    m[0] = (d.tag_on_off as u8) << 7
        | (d.tag_default as u8) << 6
        | (d.unknown1 & 0x07) << 3
        | (d.mode & 0x07);
    m[1] = (d.duplex & 0x03) << 6
        | (d.is_duplex as u8) << 5
        | (d.is_cwdig_narrow as u8) << 4
        | (d.is_fm_narrow as u8) << 3
        | (d.freq_range & 0x07);
    m[2] = d.flags2;
    m[3] = d.steps;
    m[4] = (d.unknown4 & 0x3F) << 2 | (d.tmode & 0x03);
    m[5] = (d.unknown5 & 0x03) << 6 | (d.tx_mode & 0x07) << 3 | (d.tx_freq_range & 0x07);
    m[6] = d.tone;
    m[7] = d.dcs;
    m[8..10].copy_from_slice(&d.rit.to_le_bytes());
    m[10..14].copy_from_slice(&d.freq_10hz.to_be_bytes());
    m[14..18].copy_from_slice(&d.offset_10hz.to_be_bytes());
    m[NAME_OFFSET..NAME_OFFSET + NAME_LEN].copy_from_slice(&d.name);
    m
}

/// The record CHIRP builds in a slot that never held one: zeroed
/// (`_set_normal`), then its fields written from a `chirp_common.Memory` with
/// CHIRP's defaults where a channel says nothing — a 5 kHz tuning step (SSB 5.0,
/// AM 5.0, FM 5.0 kHz: `0x88`) and 88.5 Hz / DCS 023 in the tone fields.
pub(crate) fn blank_memory() -> Ft817Memory {
    let mut m = decode_memory(&[0u8; ENTRY_LEN]);
    m.steps = 0x88;
    m.tone = tone_index(88.5).expect("88.5 Hz is a standard tone");
    m.dcs = 0;
    m
}

// ============================================================
// Bitmaps
// ============================================================

fn bit(slot: usize) -> (usize, u8) {
    (slot / 8, 1u8 << (slot % 8))
}

/// Whether regular memory `slot` (0-based) is shown by the radio.
pub(crate) fn is_visible(l: &Layout, image: &[u8], slot: usize) -> bool {
    let (byte, mask) = bit(slot);
    image[l.visible + byte] & mask != 0
}

/// Whether regular memory `slot` (0-based) holds a record.
pub(crate) fn is_filled(l: &Layout, image: &[u8], slot: usize) -> bool {
    let (byte, mask) = bit(slot);
    image[l.filled + byte] & mask != 0
}

/// Read regular memory `slot` (0-based), whatever its bitmaps say.
pub(crate) fn read_memory(l: &Layout, image: &[u8], slot: usize) -> Ft817Memory {
    let at = l.memory_offset(slot);
    let mut raw = [0u8; ENTRY_LEN];
    raw.copy_from_slice(&image[at..at + ENTRY_LEN]);
    decode_memory(&raw)
}

/// The record already in `slot`, if the radio considers it one. A slot that was
/// never filled holds `FF` filler, which must not be used as a base.
pub(crate) fn existing_memory(l: &Layout, image: &[u8], slot: usize) -> Option<Ft817Memory> {
    is_filled(l, image, slot).then(|| read_memory(l, image, slot))
}

/// Write `m` into `slot` and mark it visible and filled.
pub(crate) fn store_memory(l: &Layout, image: &mut [u8], slot: usize, m: &Ft817Memory) {
    let at = l.memory_offset(slot);
    image[at..at + ENTRY_LEN].copy_from_slice(&encode_memory(m));
    let (byte, mask) = bit(slot);
    image[l.visible + byte] |= mask;
    image[l.filled + byte] |= mask;
}

/// Hide `slot`, the way the radio erases a memory and CHIRP's first delete
/// does: the record and its filled bit stay, only visible goes. CHIRP refuses
/// to erase memory 1 ("if you upload an empty image you can brick your
/// radio"), and so does this.
pub(crate) fn hide_memory(l: &Layout, image: &mut [u8], slot: usize) -> Result<(), String> {
    if slot == 0 {
        return Err("memory 1 cannot be left empty on this radio".to_string());
    }
    let (byte, mask) = bit(slot);
    image[l.visible + byte] &= !mask;
    Ok(())
}

// ============================================================
// Channel <-> record
// ============================================================

fn mhz_to_10hz(mhz: f64) -> u32 {
    (mhz * 100_000.0).round() as u32
}

pub(crate) fn tone_index(hz: f64) -> Option<u8> {
    let dhz = (hz * 10.0).round() as u16;
    TONES_DHZ.iter().position(|&t| t == dhz).map(|i| i as u8)
}

fn dtcs_index(code: &str) -> Option<u8> {
    let n: u16 = code.trim().parse().ok()?;
    DTCS_CODES.iter().position(|&c| c == n).map(|i| i as u8)
}

/// Encode a tag: printable ASCII except `\` (CHIRP's FT-817 charset), space
/// padded. CHIRP pads with spaces because some FT-8x7s misbehave on short
/// `FF`-padded tags (CHIRP bug #937), and every tag in the four images is space
/// padded.
pub(crate) fn name_bytes(name: &str) -> [u8; NAME_LEN] {
    let mut out = [b' '; NAME_LEN];
    for (i, ch) in name
        .chars()
        .filter(|c| (c.is_ascii_graphic() || *c == ' ') && *c != '\\')
        .take(NAME_LEN)
        .enumerate()
    {
        out[i] = ch as u8;
    }
    out
}

/// The record's tag as text, or empty when the tag is switched off. A byte
/// outside printable ASCII (the radio has a few graphic characters) reads `*`,
/// as CHIRP shows it.
pub(crate) fn tag_text(m: &Ft817Memory) -> String {
    if !m.tag_on_off {
        return String::new();
    }
    m.name
        .iter()
        .take_while(|&&b| b != 0xFF)
        .map(|&b| if (0x20..0x7F).contains(&b) && b != b'\\' { b as char } else { '*' })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// The app's mode string for a record. CWR, NCW, DIG and PKT have no
/// channel-library equivalent; they are named for display and refused by
/// [`encode_channel`].
pub(crate) fn mode_text(m: &Ft817Memory) -> &'static str {
    match m.mode {
        MODE_LSB => "LSB",
        MODE_USB => "USB",
        MODE_CW if m.is_cwdig_narrow => "NCW",
        MODE_CW => "CW",
        MODE_CWR if m.is_cwdig_narrow => "NCWR",
        MODE_CWR => "CWR",
        MODE_AM => "AM",
        MODE_FM if m.is_fm_narrow => "NFM",
        MODE_FM => "FM",
        MODE_DIG => "DIG",
        MODE_PKT => "PKT",
        _ => "?",
    }
}

/// Build the record for `c` in a slot that holds `base` (or nothing).
///
/// Starts from `base` and changes only what the channel determines, so a
/// channel written over the memory it came from leaves every byte alone — the
/// property the anchor tests measure on every radio-written record. Refuses
/// rather than guesses: a frequency outside the receiver, a mode the radio has
/// no slot for, a tone not in its table, a broadcast-band channel in anything
/// but FM.
///
/// Per-channel DCS polarity does not exist on this radio — it is the global
/// DCS INV menu — and nor does per-channel power (the TX power setting), so
/// neither is encoded.
pub(crate) fn encode_channel(
    c: &Channel,
    name: &str,
    base: Option<&Ft817Memory>,
) -> Result<Ft817Memory, String> {
    let mut m = base.cloned().unwrap_or_else(blank_memory);

    let rx = mhz_to_10hz(c.rx_freq);
    m.freq_10hz = rx;
    m.freq_range = freq_range(rx * 10).ok_or_else(|| {
        format!("{:.5} MHz is outside the radio's receive coverage", c.rx_freq)
    })?;

    let want = c.mode.as_deref().unwrap_or("FM").to_ascii_uppercase();
    let (mode, narrow) = match want.as_str() {
        "FM" => (MODE_FM, false),
        "NFM" => (MODE_FM, true),
        "AM" => (MODE_AM, false),
        "USB" => (MODE_USB, false),
        "LSB" => (MODE_LSB, false),
        "CW" => (MODE_CW, false),
        other => return Err(format!("mode {other} has no memory mode on this radio")),
    };
    if m.freq_range == BROADCAST_RANGE && mode != MODE_FM {
        return Err(format!(
            "{:.4} MHz is in the broadcast band, which the radio receives in FM (WFM) only",
            c.rx_freq
        ));
    }
    // A record already in this mode keeps its narrow bits exactly; otherwise
    // CHIRP's rule — both narrow bits together.
    if base.is_none_or(|b| mode_text(b) != want) {
        m.mode = mode;
        m.is_fm_narrow = narrow;
        m.is_cwdig_narrow = narrow;
    }

    let tx = mhz_to_10hz(export::tx_frequency(c));
    // `is_duplex`: kept when the slot already holds this shift (the radio's own
    // record goes back as it was), otherwise set — the form CHIRP and
    // FTBasicMMO both read as a shift. See the module notes.
    let set_shift = |m: &mut Ft817Memory, dir: u8| {
        if base.is_none_or(|b| b.duplex != dir) {
            m.is_duplex = true;
        }
        m.duplex = dir;
    };
    if c.duplex.as_deref() == Some("split") {
        set_shift(&mut m, DUPLEX_SPLIT);
        m.offset_10hz = tx;
        m.tx_mode = m.mode;
        m.tx_freq_range = freq_range(tx * 10).ok_or_else(|| {
            format!("split TX {:.5} MHz is outside the radio's coverage", tx as f64 / 100_000.0)
        })?;
    } else if tx != rx {
        let dir = if tx > rx { DUPLEX_PLUS } else { DUPLEX_MINUS };
        set_shift(&mut m, dir);
        m.offset_10hz = tx.abs_diff(rx);
    } else if let Some(dir) = match c.duplex.as_deref() {
        // A shift of zero is kept only where the slot already holds one (the
        // FT-817ND US image's memory 1 is "+" 0 MHz, and CHIRP keeps it). A
        // library channel saying "+" with no offset is simplex on the air, and
        // goes to the radio as simplex rather than as a "+" that shifts nothing.
        Some("+") => Some(DUPLEX_PLUS),
        Some("-") => Some(DUPLEX_MINUS),
        _ => None,
    }
    .filter(|&dir| base.is_some_and(|b| b.duplex == dir && b.offset_10hz == 0))
    {
        set_shift(&mut m, dir);
        m.offset_10hz = 0;
    } else {
        // Simplex: both cleared, which both programs read as simplex. The
        // offset field keeps whatever the slot held (the radio keeps it too).
        m.duplex = DUPLEX_NONE;
        m.is_duplex = false;
    }

    encode_tone(c, &mut m)?;

    m.tag_on_off = !name.trim().is_empty();
    // Never the radio's default "CH-nnn" label — CHIRP's rule.
    m.tag_default = false;
    m.name = name_bytes(name);
    // The clarifier offset is operating state, not codeplug; CHIRP zeroes it.
    m.rit = 0;
    Ok(m)
}

fn encode_tone(c: &Channel, m: &mut Ft817Memory) -> Result<(), String> {
    let tone = |hz: Option<f64>| -> Result<u8, String> {
        let hz = hz.ok_or("a CTCSS tone mode with no tone")?;
        tone_index(hz).ok_or_else(|| format!("{hz:.1} Hz is not one of the radio's 50 CTCSS tones"))
    };
    let dcs = |code: Option<&str>| -> Result<u8, String> {
        let code = code.ok_or("a DCS tone mode with no code")?;
        dtcs_index(code).ok_or_else(|| format!("DCS {code} is not one of the radio's 104 codes"))
    };
    // CHIRP writes the index and clears `unknown_toneflag`; bit 7 is kept.
    let set_tone = |m: &mut Ft817Memory, idx: u8| m.tone = (m.tone & TONE_KEEP) | (idx & TONE_INDEX);
    let set_dcs = |m: &mut Ft817Memory, idx: u8| m.dcs = (m.dcs & !DCS_INDEX) | (idx & DCS_INDEX);

    let mut want = c.tone_mode.as_deref().unwrap_or("off").to_string();
    // No cross-tone on this radio: keep the TX half, drop the RX half (the
    // project's rule for radios without Cross). A DTCS TX half becomes the
    // radio's DCS mode, which also squelches on the code — it has no
    // encode-only DCS.
    if want.eq_ignore_ascii_case("Cross") {
        want = match c.cross_mode.split("->").next().unwrap_or("").trim() {
            "Tone" => "Tone",
            "DTCS" => "DTCS",
            "" => "off",
            other => return Err(format!("cross mode {other:?} has no FT-817 form")),
        }
        .to_string();
    }

    if want.eq_ignore_ascii_case("Tone") {
        set_tone(m, tone(c.ctcss_uplink.or(c.ctcss_downlink))?);
        m.tmode = TMODE_TONE;
    } else if want.eq_ignore_ascii_case("TSQL") {
        // One tone field serves both directions. A TSQL channel whose two
        // tones differ is a cross-tone channel in disguise; the radio cannot
        // hold it.
        if let (Some(u), Some(d)) = (c.ctcss_uplink, c.ctcss_downlink) {
            if (u - d).abs() > 0.05 {
                return Err(format!(
                    "tone squelch with {u:.1} Hz up and {d:.1} Hz down — the radio has one \
                     tone for both"
                ));
            }
        }
        set_tone(m, tone(c.ctcss_downlink.or(c.ctcss_uplink))?);
        m.tmode = TMODE_TSQL;
    } else if want.eq_ignore_ascii_case("DTCS") {
        set_dcs(m, dcs(c.dcs_code.as_deref())?);
        m.tmode = TMODE_DTCS;
    } else if want.eq_ignore_ascii_case("off") || want.eq_ignore_ascii_case("none") || want.is_empty()
    {
        // Off. The tone values stay as they were — the radio keeps them too.
        m.tmode = TMODE_OFF;
    } else {
        return Err(format!("tone mode {want} has no FT-817 form"));
    }
    Ok(())
}

/// The channel a record describes, in the app's vocabulary — the inverse of
/// [`encode_channel`] for everything the channel model can say.
pub(crate) fn decode_channel(m: &Ft817Memory) -> Channel {
    let rx = m.freq_10hz as f64 / 100_000.0;
    let mut c = Channel {
        rx_freq: rx,
        mode: Some(mode_text(m).to_string()),
        dcs_polarity: "NN".to_string(),
        cross_mode: "Tone->Tone".to_string(),
        ..Default::default()
    };
    let off = m.offset_10hz as f64 / 100_000.0;
    // The duplex bits alone, as FTBasicMMO reads them; `is_duplex` is not
    // consulted (module notes).
    match m.duplex {
        DUPLEX_PLUS => {
            c.duplex = Some("+".into());
            c.offset = Some(off);
            c.tx_freq = Some(rx + off);
        }
        DUPLEX_MINUS => {
            c.duplex = Some("-".into());
            c.offset = Some(off);
            c.tx_freq = Some(rx - off);
        }
        DUPLEX_SPLIT => {
            c.duplex = Some("split".into());
            c.tx_freq = Some(off);
        }
        _ => {}
    }
    let tone_hz = TONES_DHZ.get((m.tone & TONE_INDEX) as usize).map(|&t| t as f64 / 10.0);
    match m.tmode {
        TMODE_TONE => {
            c.tone_mode = Some("Tone".into());
            c.ctcss_uplink = tone_hz;
        }
        TMODE_TSQL => {
            c.tone_mode = Some("TSQL".into());
            c.ctcss_uplink = tone_hz;
            c.ctcss_downlink = tone_hz;
        }
        TMODE_DTCS => {
            c.tone_mode = Some("DTCS".into());
            c.dcs_code =
                DTCS_CODES.get((m.dcs & DCS_INDEX) as usize).map(|&d| format!("{d:03}"));
        }
        _ => c.tone_mode = Some("off".into()),
    }
    c
}

#[cfg(test)]
mod tests {
    use super::super::layout::{BITMAP_LEN, FT817ND};
    use super::*;

    /// FT-817ND memory 1 exactly as the radio wrote it (CHIRP's
    /// `Yaesu_FT-817ND.img`): 433.2625 MHz FM, tag "ARI PD U", simplex with
    /// 100 kHz in the offset field, `unknown1` = 4, byte 4's top bit set.
    const REAL_UHF: [u8; ENTRY_LEN] = [
        0xA5, 0x05, 0x00, 0x48, 0x80, 0x00, 0x08, 0x00, 0x00, 0x00, 0x02, 0x95, 0x1B, 0x2A, 0x00,
        0x00, 0x27, 0x10, b'A', b'R', b'I', b' ', b'P', b'D', b' ', b'U',
    ];

    #[test]
    fn a_real_record_decodes_to_what_chirp_shows() {
        let m = decode_memory(&REAL_UHF);
        assert_eq!(m.freq_10hz * 10, 433_262_500);
        assert_eq!((mode_text(&m), m.freq_range, m.unknown1), ("FM", 5, 4));
        assert_eq!(tag_text(&m), "ARI PD U");
        assert_eq!(m.offset_10hz * 10, 100_000);
        assert_eq!(encode_memory(&m), REAL_UHF);
        let c = decode_channel(&m);
        assert_eq!(encode_memory(&encode_channel(&c, &tag_text(&m), Some(&m)).unwrap()), REAL_UHF);
    }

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
    fn a_fresh_repeater_record_is_chirps() {
        let mut c = fm(146.94, 146.34);
        c.tone_mode = Some("Tone".into());
        c.ctcss_uplink = Some(100.0);
        let m = encode_channel(&c, "W8ABC", None).unwrap();
        assert_eq!(m.freq_10hz, 14_694_000);
        assert_eq!(m.freq_range, 4, "2 m is range 4");
        assert_eq!((m.duplex, m.is_duplex, m.offset_10hz), (DUPLEX_MINUS, true, 60_000));
        assert_eq!((m.tmode, TONES_DHZ[m.tone as usize]), (TMODE_TONE, 1000));
        assert_eq!((m.steps, m.dcs), (0x88, 0));
        assert!(m.tag_on_off && !m.tag_default);
        assert_eq!(&m.name, b"W8ABC   ");
        let back = decode_channel(&m);
        assert_eq!(back.tx_freq.map(|f| (f * 1000.0).round()), Some(146_340.0));
        assert_eq!(back.ctcss_uplink, Some(100.0));
    }

    #[test]
    fn the_shift_is_the_duplex_bits_as_ftbasicmmo_reads_them() {
        // FT-817ND memory 42 ("RU+4A TN"): 430.1155 MHz, duplex + and 1.6 MHz
        // with is_duplex clear. FTBasicMMO shows Plus 1.6; CHIRP shows simplex.
        let mut m = decode_memory(&REAL_UHF);
        m.duplex = DUPLEX_PLUS;
        m.is_duplex = false;
        m.offset_10hz = 160_000;
        let c = decode_channel(&m);
        assert_eq!((c.duplex.as_deref(), c.offset), (Some("+"), Some(1.6)));
        // Written back over itself, the radio's record is unchanged …
        assert_eq!(encode_channel(&c, &tag_text(&m), Some(&m)).unwrap(), m);
        // … but a shift the slot did not hold gets is_duplex, which CHIRP needs.
        let minus = encode_channel(&fm(430.1155, 428.5155), "", Some(&m)).unwrap();
        assert_eq!((minus.duplex, minus.is_duplex), (DUPLEX_MINUS, true));
        // Simplex clears both: no program reads a shift into it.
        let simplex = encode_channel(&fm(430.1155, 430.1155), "", Some(&m)).unwrap();
        assert_eq!((simplex.duplex, simplex.is_duplex), (DUPLEX_NONE, false));
        assert_eq!(decode_channel(&simplex).duplex, None);
    }

    #[test]
    fn a_zero_shift_is_kept_only_where_the_slot_holds_one() {
        // FT-817ND US image, memory 1: duplex + and is_duplex set, offset 0.
        let mut c = fm(145.35, 145.35);
        c.tx_freq = None;
        c.duplex = Some("+".into());
        c.offset = Some(0.0);
        // Into a fresh slot, or one holding something else, it is simplex: a
        // "+" with no offset from the library says nothing the air can use.
        let fresh = encode_channel(&c, "", None).unwrap();
        assert_eq!((fresh.duplex, fresh.is_duplex), (DUPLEX_NONE, false));
        c.offset = None;
        assert_eq!(encode_channel(&c, "", None).unwrap().duplex, DUPLEX_NONE);
        // Over the radio's own "+" 0 record it goes back as it was.
        let mut own = fresh.clone();
        own.duplex = DUPLEX_PLUS;
        own.is_duplex = true;
        own.offset_10hz = 0;
        let m = encode_channel(&c, "", Some(&own)).unwrap();
        assert_eq!((m.duplex, m.is_duplex, m.offset_10hz), (DUPLEX_PLUS, true, 0));
        assert_eq!(decode_channel(&m).duplex.as_deref(), Some("+"));
        // A "-" over that "+" 0 slot is not the slot's own shift: simplex.
        c.duplex = Some("-".into());
        assert_eq!(encode_channel(&c, "", Some(&own)).unwrap().duplex, DUPLEX_NONE);
    }

    #[test]
    fn narrow_split_dcs_and_cross() {
        let mut c = fm(446.0, 446.0);
        c.mode = Some("NFM".into());
        c.tone_mode = Some("DTCS".into());
        c.dcs_code = Some("754".into());
        let m = encode_channel(&c, "", None).unwrap();
        assert!(m.is_fm_narrow && m.is_cwdig_narrow && m.mode == MODE_FM);
        assert_eq!((m.tmode, m.dcs), (TMODE_DTCS, 103));
        assert!(!m.tag_on_off);

        let mut c = fm(145.8, 435.9);
        c.duplex = Some("split".into());
        let m = encode_channel(&c, "ISS", None).unwrap();
        assert_eq!((m.duplex, m.offset_10hz, m.tx_freq_range, m.tx_mode), (DUPLEX_SPLIT, 43_590_000, 5, MODE_FM));

        let mut c = fm(147.0, 147.6);
        c.tone_mode = Some("Cross".into());
        c.cross_mode = "Tone->DTCS".into();
        c.ctcss_uplink = Some(123.0);
        c.dcs_rx_code = Some("023".into());
        let m = encode_channel(&c, "", None).unwrap();
        assert_eq!((m.tmode, TONES_DHZ[m.tone as usize]), (TMODE_TONE, 1230), "TX half kept");
    }

    #[test]
    fn refusals_name_the_problem() {
        let gap = encode_channel(&fm(222.0, 222.0), "", None).unwrap_err();
        assert!(gap.contains("222.00000 MHz"), "{gap}");
        let gap = encode_channel(&fm(160.0, 160.0), "", None).unwrap_err();
        assert!(gap.contains("outside"), "154-420 MHz is not received: {gap}");
        let mut c = fm(146.52, 146.52);
        c.mode = Some("DMR".into());
        assert!(encode_channel(&c, "", None).unwrap_err().contains("DMR"));
        c.mode = Some("FM".into());
        c.tone_mode = Some("Tone".into());
        c.ctcss_uplink = Some(150.0);
        assert!(encode_channel(&c, "", None).unwrap_err().contains("150.0"));
        c.tone_mode = Some("TSQL".into());
        c.ctcss_uplink = Some(100.0);
        c.ctcss_downlink = Some(123.0);
        assert!(encode_channel(&c, "", None).unwrap_err().contains("one tone"));
        let mut c = fm(98.1, 98.1);
        c.mode = Some("AM".into());
        assert!(encode_channel(&c, "", None).unwrap_err().contains("broadcast"));
    }

    #[test]
    fn edges_take_the_band_they_start() {
        assert_eq!(freq_range(33_000_000), Some(1));
        assert_eq!(freq_range(137_000_000), Some(4));
        assert_eq!(freq_range(154_000_000), None);
        assert_eq!(freq_range(100_000), Some(0));
        assert_eq!(freq_range(99_990), None);
    }

    #[test]
    fn bitmaps_are_lsb_first_and_memory_one_cannot_be_hidden() {
        let l = &FT817ND;
        let mut image = vec![0xFFu8; l.image_len];
        image[l.visible..l.visible + BITMAP_LEN].fill(0);
        image[l.filled..l.filled + BITMAP_LEN].fill(0);
        store_memory(l, &mut image, 16, &decode_memory(&REAL_UHF));
        assert_eq!(image[l.visible + 2], 0x01);
        assert_eq!(image[l.filled + 2], 0x01);
        hide_memory(l, &mut image, 16).unwrap();
        assert!(!is_visible(l, &image, 16) && is_filled(l, &image, 16));
        assert!(hide_memory(l, &mut image, 0).is_err());
    }
}
