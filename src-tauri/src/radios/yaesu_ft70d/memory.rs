//! FT-70D memories: the 32-byte record, its flag byte and the channel encoder.
//!
//! The record, as CHIRP's `ft70.py` and Yaesu's ADMS-10 (`Database.Memory`)
//! both read it, high bit first:
//!
//! ```text
//! byte  0      show_name:1  step_by_hand:1  narrow:1  clock_shift:1  ref_freq:4
//! byte  1      mode:2 (0 FM, 1 AM)  duplex:2 (0 off, 1 -, 2 +, 3 split)  step:4
//! byte  2..5   receive frequency, BCD, whole kHz
//! byte  5      power:2 (3 High, 2 Mid, 1 Low)  digital:2  squelch_type:4
//! byte  6..8   character-set bits, 0 for ASCII
//! byte  8..24  name, 16 cells, FF after the last; the radio shows six
//! byte 24..27  shift, or the TX frequency of a split, BCD, whole kHz
//! byte 27      CTCSS tone, index into the 50
//! byte 28      DCS code, index into the 104
//! byte 29      dcs_inversion:3  pr_freq:5
//! byte 30      ams_mode:2 (0 DN, 1 VW, 2 FM, 3 AM)  unknown:2  rf_squelch:4
//! byte 31      unknown:2  att:1  auto_step:1  auto_mode:1  bell:3
//! ```
//!
//! `digital` is 0 analog, 1 AMS (the current mode is then in `ams_mode`), 2 DN,
//! 3 VW.
//!
//! **The step carries the frequency's sub-kHz digits.** The record holds whole
//! kHz, truncated, and ADMS-10 (`add_StepFreq`) rounds it up onto the grid of
//! the record's own step: 462.5625 MHz is 462562 with a 12.5 kHz step. So a new
//! memory gets the step its frequency needs, as on the FT5D.
//!
//! **`ref_freq` follows the step.** ADMS-10 (`get_RefFreq`) writes 0 for the 5,
//! 10, 15 and 20 kHz steps and 5 for the others the encoder uses but 8.33 kHz
//! (F), and the records of Yaesu's two factory images fit that. CHIRP writes 5
//! in every new record; that nibble is where this encoder departs from it.
//!
//! The encoder starts from the record in the slot only when that memory is in
//! use on the SAME frequency, and changes what the channel says; what the
//! channel library has no field for (scan skip, clock shift, attenuator, RF
//! squelch, bell, AMS) stays then. Any other channel starts from a fresh record,
//! so it does not inherit them from whatever used the slot before.

use std::collections::BTreeMap;

use super::layout::{memory_offset, ENTRY_LEN, FLAGS_AT, NAME_CELLS, NAME_LEN};
use crate::commands::export;
use crate::models::Channel;
use crate::radios::driver::{MemoryOption, MemoryOptionChoice};
use crate::radios::yaesu_ft60::memory::{self as ft60, tone_parts, DTCS_CODES, TONES_DHZ};

pub(crate) type Record = [u8; ENTRY_LEN];
/// One channel's memory options, key → value.
pub(crate) type Choices = BTreeMap<String, String>;

/// The characters of ADMS-10's memory-name table (`tbl_MemoryNameHankaku`),
/// which are the ones Yaesu lets into a name. CHIRP offers a few more
/// (`.`, `#`, `&`, `(`…); nothing but a radio can say how those show on its
/// segment display, so they are not sent.
pub(crate) const NAME_CHARS: &[u8] = b" $%*+,-/0123456789:<=>@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]_";

pub(crate) const DUPLEX_MINUS: u8 = 1;
pub(crate) const DUPLEX_PLUS: u8 = 2;
pub(crate) const DUPLEX_SPLIT: u8 = 3;

// Squelch types. 4 REV TN, 5 a user tone, 6 PR FRQ and 7 PAGER have no form in
// the channel library; 9-11 are what SQL.EXP (menu 54) opens on the radio.
pub(crate) const SQL_OFF: u8 = 0;
pub(crate) const SQL_TONE: u8 = 1;
pub(crate) const SQL_TSQL: u8 = 2;
pub(crate) const SQL_DCS: u8 = 3;
pub(crate) const SQL_DCS_ENC: u8 = 9;
pub(crate) const SQL_TONE_DCS: u8 = 10;
pub(crate) const SQL_DCS_TONE: u8 = 11;

const DIG_ANALOG: u8 = 0;
const DIG_AMS: u8 = 1;
const DIG_DN: u8 = 2;
const DIG_VW: u8 = 3;

const STEP_5: u8 = 0;
const STEP_6_25: u8 = 1;
const STEP_8_33: u8 = 2;
const STEP_12_5: u8 = 4;

const SHOW_NAME: u8 = 0x80;
const STEP_BY_HAND: u8 = 0x40;
const NARROW: u8 = 0x20;
const CLOCK_SHIFT: u8 = 0x10;
const AUTO_MODE: u8 = 0x08;
const ATT: u8 = 0x20;
/// `pr_freq` of a new memory, 1600 Hz: every factory record holds it.
const PR_FREQ_DEFAULT: u8 = 13;

/// The 8.33 kHz raster exists only in the air band (ADMS-10 offers the step
/// nowhere else).
const AIR_TOP: u64 = 137_000_000;

/// The 144 and 430 MHz bands as the radio cuts them (Operating Manual, p. 15).
/// Only they have C4FM and AMS (p. 16): ADMS-10 locks both columns off on every
/// other frequency, and turns such a memory into an analog one.
const DIGITAL_BANDS: [std::ops::Range<u64>; 2] = [137_000_000..174_000_000, 420_000_000..470_000_000];

pub(crate) fn has_digital(hz: u64) -> bool {
    DIGITAL_BANDS.iter().any(|b| b.contains(&hz))
}

/// Where the radio transmits (the seed's `tx_bands`), ends included.
const TX_BANDS: [std::ops::RangeInclusive<u64>; 2] = [144_000_000..=148_000_000, 430_000_000..=450_000_000];

/// The widest shift menu 46 RPT.FRQ sets.
const MAX_SHIFT: u64 = 150_000_000;

// ============================================================
// Frequencies
// ============================================================

/// The kHz fraction a truncated kHz value stands for. Within 100 kHz each last
/// pair of digits off the 5 kHz grid belongs to one frequency of the 6.25,
/// 12.5 or 8.33 kHz rasters and to no other, so the step is not needed to read
/// it (ADMS-10 uses it; the encoder writes the step that agrees).
fn decode_khz(khz: u64) -> u64 {
    let (quarter, r) = (khz % 100 / 25 * 25_000, khz % 25);
    let rest = match r {
        6 => 6250,
        12 => 12_500,
        18 => 18_750,
        8 => 8333,
        16 => 16_667,
        r => r * 1000,
    };
    khz / 100 * 100_000 + quarter + rest
}

fn bcd(b: &[u8]) -> u64 {
    b.iter().fold(0, |v, &x| v * 100 + u64::from(x >> 4) * 10 + u64::from(x & 0x0F))
}

fn to_bcd(mut khz: u64) -> [u8; 3] {
    let mut out = [0u8; 3];
    for b in out.iter_mut().rev() {
        let two = (khz % 100) as u8;
        khz /= 100;
        *b = (two / 10) << 4 | (two % 10);
    }
    out
}

/// The three bytes for `hz`, refused when they would not read back as it.
fn encode_freq(hz: u64) -> Result<[u8; 3], String> {
    let khz = hz / 1000;
    // Air-band channels are written with four or five decimals (118.0083).
    if khz > 999_999 || decode_khz(khz).abs_diff(hz) > 50 {
        return Err(format!(
            "{:.5} MHz is not on a step the radio can store (5, 6.25 or 12.5 kHz, or 8.33 kHz in the air band)",
            hz as f64 / 1e6
        ));
    }
    Ok(to_bcd(khz))
}

/// The tuning step that brings `hz` back from its whole kHz.
fn step_for(hz: u64) -> Option<u8> {
    if hz.is_multiple_of(5000) {
        Some(STEP_5)
    } else if hz.is_multiple_of(12_500) {
        Some(STEP_12_5)
    } else if hz.is_multiple_of(6250) {
        Some(STEP_6_25)
    } else if hz < AIR_TOP && encode_freq(hz).is_ok() {
        Some(STEP_8_33)
    } else {
        None
    }
}

/// Why no record can hold `hz` as its receive frequency.
pub(crate) fn unstorable(hz: u64) -> Option<String> {
    step_for(hz).is_none().then(|| {
        "is not on a step the radio's memory holds (5, 6.25 or 12.5 kHz, or 8.33 kHz in the air band)".to_string()
    })
}

/// ADMS-10 `get_RefFreq`, for the steps the encoder writes; stored twice in the
/// nibble.
fn ref_freq(step: u8) -> u8 {
    match step {
        STEP_5 => 0,
        STEP_8_33 => 0x0F,
        _ => 0x05,
    }
}

fn mhz_to_hz(mhz: f64) -> u64 {
    (mhz * 1e6).round().max(0.0) as u64
}

// ============================================================
// Record fields
// ============================================================

pub(crate) fn rx_hz(m: &Record) -> u64 {
    decode_khz(bcd(&m[2..5]))
}

pub(crate) fn duplex(m: &Record) -> u8 {
    (m[1] >> 4) & 3
}

pub(crate) fn squelch_type(m: &Record) -> u8 {
    m[5] & 0x0F
}

fn digital(m: &Record) -> u8 {
    (m[5] >> 4) & 3
}

fn put(byte: &mut u8, shift: u8, mask: u8, v: u8) {
    *byte = (*byte & !(mask << shift)) | ((v & mask) << shift);
}

/// The memory's mode in the channel library's names, whether AMS is on or not.
pub(crate) fn mode_text(m: &Record) -> &'static str {
    let current = match digital(m) {
        DIG_DN => 0,
        DIG_VW => 1,
        DIG_AMS if m[30] >> 6 < 2 => m[30] >> 6,
        // Analog, or AMS sitting in an analog mode: RX MOD says which.
        _ => 2,
    };
    match current {
        0 => "YSF",
        1 => "YSF-VW",
        _ if m[1] >> 6 == 1 => "AM",
        _ if m[0] & NARROW != 0 => "NFM",
        _ => "FM",
    }
}

pub(crate) fn power_text(m: &Record) -> &'static str {
    ["?", "Low", "Mid", "High"][(m[5] >> 6) as usize]
}

/// The six cells the radio shows.
pub(crate) fn name_text(m: &Record) -> String {
    cells_text(&m[8..8 + NAME_LEN])
}

pub(crate) fn cells_text(cells: &[u8]) -> String {
    cells
        .iter()
        .take_while(|&&b| b != 0xFF)
        .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { '?' })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// What the radio can show of `name`: upper-cased, characters outside
/// [`NAME_CHARS`] dropped, six at most.
pub(crate) fn filter_name(name: &str) -> String {
    name.to_uppercase()
        .chars()
        .filter(|c| c.is_ascii() && NAME_CHARS.contains(&(*c as u8)))
        .take(NAME_LEN)
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// `name` as 16 cells.
pub(crate) fn name_cells(name: &str) -> [u8; NAME_CELLS] {
    let mut out = [0xFFu8; NAME_CELLS];
    for (cell, b) in out.iter_mut().zip(filter_name(name).bytes()) {
        *cell = b;
    }
    out
}

// ============================================================
// The image
// ============================================================

pub(crate) fn read_record(image: &[u8], slot: usize) -> Record {
    let at = memory_offset(slot);
    let mut m = [0u8; ENTRY_LEN];
    m.copy_from_slice(&image[at..at + ENTRY_LEN]);
    m
}

/// In use: valid and used both (a memory deleted on the radio keeps `valid`).
pub(crate) fn is_used(image: &[u8], slot: usize) -> bool {
    image[FLAGS_AT + slot] & 3 == 3
}

/// CHIRP `set_memory` with `mem.empty`: valid and used go, and with them the
/// radio's own "restore" of a deleted memory; the record stays.
pub(crate) fn clear_slot(image: &mut [u8], slot: usize) {
    image[FLAGS_AT + slot] = 0;
}

/// Write `record` into `slot`. The flag byte's scan skip is kept only for the
/// same channel written back.
pub(crate) fn store(image: &mut [u8], slot: usize, record: &Record) {
    let same = is_used(image, slot) && rx_hz(&read_record(image, slot)) == rx_hz(record);
    let at = memory_offset(slot);
    image[at..at + ENTRY_LEN].copy_from_slice(record);
    let flag = &mut image[FLAGS_AT + slot];
    *flag = if same { *flag | 3 } else { 3 };
}

// ============================================================
// Memory options
// ============================================================

const fn choice(value: &'static str, label: &'static str) -> MemoryOptionChoice {
    MemoryOptionChoice { value, label, modes: &[] }
}

const OFF_ON: &[MemoryOptionChoice] = &[choice("off", "Off"), choice("on", "On")];

/// The Set Mode items the radio keeps in each memory and the channel library
/// has no field for. Both CHIRP and ADMS-10 read them out of the record.
pub(crate) const OPTIONS: &[MemoryOption] = &[
    MemoryOption {
        key: "display",
        label: "Display",
        modes: &[],
        choices: &[choice("name", "Name"), choice("frequency", "Frequency")],
    },
    MemoryOption { key: "ams", label: "AMS (automatic mode select)", modes: &[], choices: OFF_ON },
    MemoryOption { key: "att", label: "Attenuator", modes: &[], choices: OFF_ON },
    MemoryOption {
        key: "rf_squelch",
        label: "RF squelch",
        modes: &[],
        choices: &[
            choice("off", "Off"),
            choice("s1", "S1"),
            choice("s2", "S2"),
            choice("s3", "S3"),
            choice("s4", "S4"),
            choice("s5", "S5"),
            choice("s6", "S6"),
            choice("s7", "S7"),
            choice("s8", "S8"),
            choice("s9", "S9"),
        ],
    },
    MemoryOption { key: "bell", label: "Bell", modes: &[], choices: OFF_ON },
    MemoryOption {
        key: "clock_shift",
        label: "Clock shift",
        modes: &[],
        choices: &[choice("off", "A (off)"), choice("on", "B (on)")],
    },
];

/// A value no option offers changes nothing.
fn apply_options(m: &mut Record, choices: &Choices) {
    let flag = |b: &mut u8, mask: u8, on: bool| *b = if on { *b | mask } else { *b & !mask };
    for (key, value) in choices {
        let on = match value.as_str() {
            "on" | "name" => Some(true),
            "off" | "frequency" => Some(false),
            _ => None,
        };
        match (key.as_str(), on) {
            ("display", Some(on)) => flag(&mut m[0], SHOW_NAME, on),
            ("clock_shift", Some(on)) => flag(&mut m[0], CLOCK_SHIFT, on),
            ("att", Some(on)) => flag(&mut m[31], ATT, on),
            ("bell", Some(on)) => put(&mut m[31], 0, 7, u8::from(on)),
            ("ams", Some(on)) => set_ams(m, on),
            ("rf_squelch", Some(false)) => put(&mut m[30], 0, 0x0F, 0),
            ("rf_squelch", _) => {
                if let Some(s) = value.strip_prefix('s').and_then(|n| n.parse().ok()).filter(|n| (1..=9).contains(n)) {
                    put(&mut m[30], 0, 0x0F, s);
                }
            }
            _ => {}
        }
    }
}

/// `digital` and `ams_mode` for the mode the record is in (CHIRP `_set_mode`,
/// ADMS-10 `GetDigiatMode`). Without AMS an analog mode leaves `ams_mode`.
fn set_ams(m: &mut Record, on: bool) {
    let (dig, current) = match mode_text(m) {
        "YSF" => (DIG_DN, 0),
        "YSF-VW" => (DIG_VW, 1),
        "AM" => (DIG_ANALOG, 3),
        _ => (DIG_ANALOG, 2),
    };
    if on || dig != DIG_ANALOG {
        put(&mut m[30], 6, 3, current);
    }
    put(&mut m[5], 4, 3, if on { DIG_AMS } else { dig });
}

// ============================================================
// Channel <-> record
// ============================================================

/// A never-used record: CHIRP's `_wipe_memory` (zeros, `pr_freq` 13) with the
/// name shown and 88.5 Hz, the manual's default tone.
pub(crate) fn fresh_record() -> Record {
    let mut m = [0u8; ENTRY_LEN];
    m[0] = SHOW_NAME;
    m[8..8 + NAME_CELLS].fill(0xFF);
    m[27] = TONES_DHZ.iter().position(|&t| t == 885).expect("88.5 Hz is a standard tone") as u8;
    m[29] = PR_FREQ_DEFAULT;
    m
}

fn set_mode(m: &mut Record, want: &str) -> Result<(), String> {
    let had = mode_text(m);
    if want == had {
        return Ok(());
    }
    match want {
        // Only the deviation moves; RX MOD AUTO and AMS stay as they were.
        "FM" | "NFM" if matches!(had, "FM" | "NFM") => {}
        "FM" | "NFM" | "AM" | "YSF" | "YSF-VW" => {
            // The mode is the channel's own, not RX MOD AUTO's.
            m[31] &= !AUTO_MODE;
            put(&mut m[1], 6, 3, u8::from(want == "AM"));
            let (dig, ams) = match want {
                "YSF" => (DIG_DN, Some(0)),
                "YSF-VW" => (DIG_VW, Some(1)),
                _ => (DIG_ANALOG, None),
            };
            put(&mut m[5], 4, 3, dig);
            if let Some(a) = ams {
                put(&mut m[30], 6, 3, a);
            }
        }
        other => return Err(format!("mode {other} has no memory mode on this radio")),
    }
    m[0] = (m[0] & !NARROW) | if want == "NFM" { NARROW } else { 0 };
    Ok(())
}

/// The record for `c` in a slot whose memory in use is `held`, if any.
///
/// Refuses rather than guesses: a mode or tone pairing the radio lacks, a
/// frequency off its steps. There is no transmit inhibit in the record, so a
/// receive-only channel is an ordinary simplex memory, as on the FT5D.
pub(crate) fn encode_channel(
    c: &Channel,
    name: &str,
    held: Option<&Record>,
    choices: Option<&Choices>,
) -> Result<Record, String> {
    let rx = mhz_to_hz(c.rx_freq);
    let raw = encode_freq(rx)?;
    let step = step_for(rx).ok_or_else(|| format!("{:.5} MHz {}", c.rx_freq, unstorable(rx).unwrap_or_default()))?;
    let mut m = match held.filter(|h| h[2..5] == raw) {
        Some(h) => *h,
        None => {
            let mut m = fresh_record();
            m[1] = 0xF; // no step yet
            m[2..5].copy_from_slice(&raw);
            m
        }
    };
    // A memory written back keeps its own step when that reaches the frequency.
    let has = m[1] & 0x0F;
    if has == 0x0F || !(step == STEP_5 || has == step || (step == STEP_12_5 && has == STEP_6_25)) {
        put(&mut m[1], 0, 0x0F, step);
        put(&mut m[0], 0, 0x0F, ref_freq(step));
        m[0] |= if step == STEP_5 { 0 } else { STEP_BY_HAND };
    }

    let mode = c.mode.as_deref().unwrap_or("FM").to_ascii_uppercase();
    if mode.starts_with("YSF") && !has_digital(rx) {
        return Err("C4FM is only on 137-174 and 420-470 MHz on this radio".to_string());
    }
    set_mode(&mut m, &mode)?;

    let tx = if c.duplex.as_deref() == Some("off") { rx } else { mhz_to_hz(export::tx_frequency(c)) };
    // An uplink the radio neither transmits on nor can store (1267 MHz to a
    // satellite) costs it nothing it had: the channel is receive-only here, and
    // `channel_fit` says so. Inside the transmit bands it is refused below.
    let tx = if encode_freq(tx).is_err() && !TX_BANDS.iter().any(|b| b.contains(&tx)) { rx } else { tx };
    let shift = tx.abs_diff(rx);
    let (dup, field) = if tx == rx {
        // A simplex memory keeps whatever shift it stored.
        let keep = (duplex(&m) == 0).then(|| [m[24], m[25], m[26]]);
        (0, keep.unwrap_or([0; 3]))
    } else if c.duplex.as_deref() == Some("split") || !shift.is_multiple_of(50_000) || shift > MAX_SHIFT {
        (DUPLEX_SPLIT, encode_freq(tx).map_err(|e| format!("TX {e}"))?)
    } else {
        (if tx > rx { DUPLEX_PLUS } else { DUPLEX_MINUS }, to_bcd(shift / 1000))
    };
    put(&mut m[1], 4, 3, dup);
    m[24..27].copy_from_slice(&field);

    let (tmode, tone, dcs) = tone_parts(c)?;
    let sql = match tmode {
        ft60::TMODE_TONE => SQL_TONE,
        ft60::TMODE_TSQL => SQL_TSQL,
        ft60::TMODE_DTCS => SQL_DCS,
        ft60::TMODE_DTCS_ENC => SQL_DCS_ENC,
        ft60::TMODE_TONE_DTCS => SQL_TONE_DCS,
        ft60::TMODE_DTCS_TONE => SQL_DCS_TONE,
        _ => SQL_OFF,
    };
    put(&mut m[5], 0, 0x0F, sql);
    if let Some(t) = tone {
        m[27] = t;
    }
    if let Some(d) = dcs {
        m[28] = d;
        set_polarity(&mut m, &c.dcs_polarity);
    }

    let power = match c.power.as_deref() {
        Some(p) if p.eq_ignore_ascii_case("Low") => 1,
        Some(p) if ["Mid", "Med", "Medium", "Middle"].iter().any(|x| p.eq_ignore_ascii_case(x)) => 2,
        _ => 3,
    };
    put(&mut m[5], 6, 3, power);

    // The same name back keeps its 16 cells and character-set bits.
    if filter_name(&name_text(&m)) != filter_name(name) {
        m[6..8].fill(0);
        m[8..8 + NAME_CELLS].copy_from_slice(&name_cells(name));
    }
    if let Some(ch) = choices {
        apply_options(&mut m, ch);
    }
    if !has_digital(rx) {
        set_ams(&mut m, false);
    }
    // Nothing to show: ADMS-10 clears the flag too.
    if name_text(&m).is_empty() {
        m[0] &= !SHOW_NAME;
    }
    Ok(m)
}

/// DCS.INV (menu 13): receive N, R or both, plus 3 when transmit is reversed.
/// The library's polarity is transmit then receive.
fn set_polarity(m: &mut Record, polarity: &str) {
    if polarity_text(m) != polarity {
        let b = polarity.as_bytes();
        let r = |i: usize| u8::from(b.get(i).is_some_and(|c| c.eq_ignore_ascii_case(&b'R')));
        put(&mut m[29], 5, 7, r(0) * 3 + r(1));
    }
}

/// "Both on receive" reads as normal, which it includes.
fn polarity_text(m: &Record) -> &'static str {
    match m[29] >> 5 {
        1 => "NR",
        3 | 5 => "RN",
        4 => "RR",
        _ => "NN",
    }
}

/// The channel a record describes, in the app's vocabulary.
pub(crate) fn decode_channel(m: &Record) -> Channel {
    let rx = rx_hz(m);
    let field = bcd(&m[24..27]);
    let mut c = Channel {
        rx_freq: rx as f64 / 1e6,
        mode: Some(mode_text(m).to_string()),
        power: Some(power_text(m).to_string()),
        dcs_polarity: polarity_text(m).to_string(),
        cross_mode: "Tone->Tone".to_string(),
        ..Default::default()
    };
    let mut shifted = |sign: &str, tx: u64| {
        c.duplex = Some(sign.into());
        c.offset = Some(field as f64 / 1e3);
        c.tx_freq = Some(tx as f64 / 1e6);
    };
    match duplex(m) {
        DUPLEX_PLUS => shifted("+", rx + field * 1000),
        DUPLEX_MINUS => shifted("-", rx.saturating_sub(field * 1000)),
        DUPLEX_SPLIT => {
            c.duplex = Some("split".into());
            c.tx_freq = Some(decode_khz(field) as f64 / 1e6);
        }
        _ => {}
    }
    let tone = TONES_DHZ.get(m[27] as usize).map(|&t| f64::from(t) / 10.0);
    let code = DTCS_CODES.get(m[28] as usize).map(|&d| format!("{d:03}"));
    let (mode, cross) = match squelch_type(m) {
        SQL_TONE => ("Tone", None),
        SQL_TSQL => ("TSQL", None),
        SQL_DCS => ("DTCS", None),
        SQL_DCS_ENC => ("Cross", Some("DTCS->")),
        SQL_TONE_DCS => ("Cross", Some("Tone->DTCS")),
        SQL_DCS_TONE => ("Cross", Some("DTCS->Tone")),
        _ => ("off", None),
    };
    c.tone_mode = Some(mode.into());
    if let Some(x) = cross {
        c.cross_mode = x.into();
    }
    match squelch_type(m) {
        SQL_TONE => c.ctcss_uplink = tone,
        SQL_TSQL => (c.ctcss_uplink, c.ctcss_downlink) = (tone, tone),
        SQL_DCS => (c.dcs_code, c.dcs_rx_code) = (code.clone(), code),
        SQL_DCS_ENC => c.dcs_code = code,
        SQL_TONE_DCS => (c.ctcss_uplink, c.dcs_rx_code) = (tone, code),
        SQL_DCS_TONE => (c.dcs_code, c.ctcss_downlink) = (code, tone),
        _ => {}
    }
    c
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Memory 1 as Yaesu's USA/export factory image and CHIRP's radio-written
    /// one both hold it: 145.000 MHz, 12.5 kHz step.
    pub(crate) const REAL: Record = [
        0x05, 0x04, 0x14, 0x50, 0x00, 0xD0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x06, 0x00, 0x0C, 0x00, 0x0D, 0x80, 0x18,
    ];

    pub(crate) fn chan(rx: f64, tx: f64, mode: &str) -> Channel {
        Channel {
            rx_freq: rx,
            tx_freq: Some(tx),
            mode: Some(mode.into()),
            dcs_polarity: "NN".into(),
            cross_mode: "Tone->Tone".into(),
            ..Default::default()
        }
    }

    fn enc(c: &Channel) -> Record {
        encode_channel(c, "X", None, None).unwrap()
    }

    #[test]
    fn whole_khz_stand_for_one_frequency_each() {
        for hz in (0..100_000u64).step_by(6250).chain((0..100_000).step_by(5000)) {
            assert_eq!(decode_khz(462_500 + hz / 1000), 462_500_000 + hz, "{hz}");
        }
        for (i, khz) in [0, 8, 16, 25, 33, 41, 50, 58, 66, 75, 83, 91].into_iter().enumerate() {
            let want = 118_000_000 + (i as f64 * 25_000.0 / 3.0).round() as u64;
            assert!(decode_khz(118_000 + khz).abs_diff(want) <= 1, "{khz}");
        }
    }

    #[test]
    fn the_step_carries_the_sub_khz_digits() {
        for (rx, step, low) in [
            (146.52, STEP_5, 0x00),
            (462.5625, STEP_12_5, 0x05),
            (446.00625, STEP_6_25, 0x05),
            (118.0083, STEP_8_33, 0x0F),
            (118.01667, STEP_8_33, 0x0F),
        ] {
            let m = enc(&chan(rx, rx, "FM"));
            assert_eq!((m[1] & 0x0F, m[0] & 0x0F), (step, low), "{rx}");
            assert!((rx_hz(&m) as f64 / 1e6 - rx).abs() < 0.00005, "{rx}");
            assert_eq!(m[0] & STEP_BY_HAND != 0, step != STEP_5);
        }
        // 8.33 kHz outside the air band, and 2.5 kHz: refused.
        for rx in [146.0083, 145.0025] {
            assert!(unstorable((rx * 1e6_f64).round() as u64).is_some(), "{rx}");
            assert!(encode_channel(&chan(rx, rx, "FM"), "", None, None).is_err());
        }
        assert!(unstorable(462_562_500).is_none());
    }

    #[test]
    fn the_factory_record_goes_back_unchanged_and_its_state_stays_with_it() {
        let c = decode_channel(&REAL);
        assert_eq!((c.rx_freq, c.mode.as_deref(), c.power.as_deref()), (145.0, Some("FM"), Some("High")));
        assert_eq!(encode_channel(&c, "", Some(&REAL), None).unwrap(), REAL);

        let mut own = REAL;
        own[0] |= CLOCK_SHIFT;
        own[31] |= ATT;
        assert_eq!(encode_channel(&c, "", Some(&own), None).unwrap(), own);
        let other = encode_channel(&chan(146.52, 146.52, "FM"), "", Some(&own), None).unwrap();
        assert_eq!((other[0] & CLOCK_SHIFT, other[31]), (0, 0), "another channel inherits nothing");
    }

    #[test]
    fn modes_digital_and_ams() {
        for (mode, b5, ams, narrow) in
            [("FM", 0, 0, 0), ("NFM", 0, 0, NARROW), ("AM", 0, 0, 0), ("YSF", 2, 0, 0), ("YSF-VW", 3, 1, 0)]
        {
            let m = enc(&chan(146.0, 146.0, mode));
            assert_eq!((digital(&m), m[30] >> 6, m[0] & NARROW), (b5, ams, narrow), "{mode}");
            assert_eq!(mode_text(&m), mode);
        }
        assert!(encode_channel(&chan(146.0, 146.0, "DMR"), "", None, None).unwrap_err().contains("DMR"));
        for (mhz, fits) in [(136.975, false), (137.0, true), (173.995, true), (174.0, false), (222.0, false), (419.995, false), (420.0, true), (469.995, true), (470.0, false)] {
            assert_eq!(encode_channel(&chan(mhz, mhz, "YSF"), "", None, None).is_ok(), fits, "{mhz}");
        }

        let on: Choices = [("ams".to_string(), "on".to_string())].into();
        for (mode, ams) in [("YSF", 0), ("YSF-VW", 1), ("FM", 2), ("AM", 3)] {
            let m = encode_channel(&chan(146.0, 146.0, mode), "", None, Some(&on)).unwrap();
            assert_eq!((digital(&m), m[30] >> 6), (DIG_AMS, ams), "{mode}");
            assert_eq!(mode_text(&m), mode);
            // The same channel again, nothing chosen: AMS stays on.
            assert_eq!(encode_channel(&chan(146.0, 146.0, mode), "", Some(&m), None).unwrap(), m);
        }
    }

    #[test]
    fn shifts_splits_and_receive_only() {
        let m = enc(&chan(146.94, 146.34, "FM"));
        assert_eq!((duplex(&m), &m[24..27]), (DUPLEX_MINUS, &[0x00, 0x06, 0x00][..]));
        let m = enc(&chan(442.1, 447.1, "FM"));
        assert_eq!((duplex(&m), &m[24..27]), (DUPLEX_PLUS, &[0x00, 0x50, 0x00][..]));
        let m = enc(&chan(462.5625, 467.5625, "FM"));
        assert_eq!(decode_channel(&m).tx_freq, Some(467.5625));
        let m = enc(&chan(146.0, 446.0125, "FM"));
        assert_eq!((duplex(&m), &m[24..27]), (DUPLEX_SPLIT, &[0x44, 0x60, 0x12][..]));
        assert_eq!(decode_channel(&m).tx_freq, Some(446.0125));
        let mut c = chan(162.55, 0.0, "FM");
        c.tx_freq = None;
        c.duplex = Some("off".into());
        assert_eq!(duplex(&enc(&c)), 0);
    }

    #[test]
    fn an_uplink_the_radio_cannot_store_leaves_the_channel_receive_only() {
        use crate::commands::export::{channel_fit, ChannelFit};
        let model = crate::seed::test_model("FT-70D");
        let mhz = |b: &std::ops::RangeInclusive<u64>| [*b.start() as f64 / 1e6, *b.end() as f64 / 1e6];
        let seeded: Vec<[f64; 2]> = serde_json::from_str(model.tx_bands.as_deref().unwrap()).unwrap();
        assert_eq!(TX_BANDS.iter().map(mhz).collect::<Vec<_>>(), seeded);

        // Over 1 GHz, and off every step on a band it only hears.
        for tx in [1267.35, 223.3412] {
            let c = chan(435.35, tx, "FM");
            let m = enc(&c);
            assert_eq!((rx_hz(&m), duplex(&m)), (435_350_000, 0), "{tx}");
            let fit = channel_fit(&c, &model);
            assert!(matches!(&fit, ChannelFit::ReceiveOnly(why) if why.contains("transmit range")), "{fit:?}");
        }
        // Where it does transmit, a frequency it cannot store is still refused.
        let c = chan(435.35, 145.0025, "FM");
        assert!(encode_channel(&c, "", None, None).unwrap_err().contains("TX 145.00250"));
        assert!(matches!(channel_fit(&c, &model), ChannelFit::Excluded(_)));
    }

    #[test]
    fn tones_polarity_and_cross_modes() {
        let mut c = chan(146.0, 146.0, "FM");
        c.tone_mode = Some("DTCS".into());
        c.dcs_code = Some("754".into());
        for (pol, inv) in [("NN", 0), ("NR", 1), ("RN", 3), ("RR", 4)] {
            c.dcs_polarity = pol.into();
            let m = enc(&c);
            assert_eq!((squelch_type(&m), m[28], m[29]), (SQL_DCS, 103, inv << 5 | PR_FREQ_DEFAULT), "{pol}");
            assert_eq!(decode_channel(&m).dcs_polarity, pol);
        }
        c.dcs_polarity = "NN".into();
        c.tone_mode = Some("Cross".into());
        for (x, t) in [("DTCS->", SQL_DCS_ENC), ("Tone->DTCS", SQL_TONE_DCS), ("DTCS->Tone", SQL_DCS_TONE)] {
            c.cross_mode = x.into();
            (c.ctcss_uplink, c.ctcss_downlink) = (Some(100.0), Some(100.0));
            let m = enc(&c);
            assert_eq!(squelch_type(&m), t, "{x}");
            assert_eq!(decode_channel(&m).cross_mode, x);
        }
        c.tone_mode = Some("TSQL".into());
        c.ctcss_downlink = Some(123.0);
        assert!(encode_channel(&c, "", None, None).unwrap_err().contains("one tone"));
    }

    #[test]
    fn names_and_options() {
        let m = encode_channel(&chan(146.0, 146.0, "FM"), "w8.abc-1", None, None).unwrap();
        assert_eq!(&m[8..16], b"W8ABC-\xFF\xFF");
        assert_eq!(m[0] & SHOW_NAME, SHOW_NAME);
        let ch: Choices = [("display", "frequency"), ("att", "on"), ("rf_squelch", "s9"), ("bell", "on"), ("clock_shift", "on")]
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .into();
        let m = encode_channel(&chan(146.0, 146.0, "FM"), "A", None, Some(&ch)).unwrap();
        assert_eq!((m[0] & 0x90, m[30] & 0x0F, m[31]), (CLOCK_SHIFT, 9, ATT | 1));
        let off: Choices = [("rf_squelch".to_string(), "off".to_string())].into();
        let m = encode_channel(&chan(146.0, 146.0, "FM"), "A", Some(&m), Some(&off)).unwrap();
        assert_eq!((m[30] & 0x0F, m[31]), (0, ATT | 1), "the others stay");
        // Every choice offered does something defined.
        for o in OPTIONS {
            for c in o.choices {
                let one: Choices = [(o.key.to_string(), c.value.to_string())].into();
                let mut m = REAL;
                m[30] |= 0x0F;
                let before = m;
                apply_options(&mut m, &one);
                let mut n = m;
                apply_options(&mut n, &one);
                assert_eq!(m, n);
                assert!(o.key != "rf_squelch" || m != before, "{} {}", o.key, c.value);
            }
        }
    }

    #[test]
    fn scan_skip_stays_only_with_its_own_channel() {
        let mut image = vec![0u8; super::super::layout::IMAGE_LEN];
        store(&mut image, 4, &REAL);
        image[FLAGS_AT + 4] |= 0x04;
        store(&mut image, 4, &REAL);
        assert_eq!(image[FLAGS_AT + 4], 0x07);
        store(&mut image, 4, &enc(&chan(146.52, 146.52, "FM")));
        assert_eq!(image[FLAGS_AT + 4], 0x03);
        clear_slot(&mut image, 4);
        assert!(!is_used(&image, 4));
    }
}
