//! Memory records, flag bitmaps and banks inside an IC-2730 clone image.
//!
//! ## The record, 17 bytes
//!
//! | offset | bits | field |
//! |---|---|---|
//! | `+0x00` | 6·18 | multiplier flags, frequency in multiplier units (u24 BE) |
//! | `+0x03` | 16 | offset in multiplier units (u16 BE) |
//! | `+0x05` | 4·2·2 | tuning step, unknown, mode |
//! | `+0x06` | 2·6 | unknown, repeater tone index |
//! | `+0x07` | 2·6 | unknown, TSQL tone index |
//! | `+0x08` | 8 | unknown — see [`BYTE8_DEFAULT`] |
//! | `+0x09` | 8 | DTCS code index |
//! | `+0x0A` | 4·2·2 | tone mode, duplex, DTCS polarity |
//! | `+0x0B` | 6 chars | name, space padded |
//!
//! CHIRP's `MEM_FORMAT`, checked against both of CHIRP's radio-written test
//! images. The E image's 26 memories are a real operator's: 5 kHz and 6.25 kHz
//! repeaters, both duplex directions, TONE, FM and FM-N.
//!
//! ## Frequency multiplier — where this module follows Icom, not CHIRP
//!
//! The flag bits are `0x08` frequency in 6.25 kHz units, `0x10` in 8.33 kHz
//! units, `0x01` offset in 6.25 kHz units, `0x02` offset in 8.33 kHz units, and
//! bits 5 and 6 of the memory's bank byte repeat the 6.25 and 8.33 choice. Only
//! three shapes are written, each one Icom's own:
//!
//! | flags | bank bits | when | measured |
//! |---|---|---|---|
//! | `00` | — | frequency and offset both on the 5 kHz grid | E image, 20 memories |
//! | `09` | `0x20` | both on the 6.25 kHz grid, the frequency not on 5 kHz — or the offset needs it (E memory 25: 145.275 + 0.3625) | E image, 6 memories; CS-2730 |
//! | `12` | `0x40` | the AIR band, 118-137 MHz, every channel, 25 kHz ones too; offset 0 | CS-2730 |
//!
//! CHIRP's writer sets each offset flag on its own, writes airband in 5 kHz
//! units, sets the 8.33 kHz offset flag on any zero offset (`0 % 8333 == 0`),
//! and writes the bare bank number. CS-2730 Rev 1.10 re-encoded a 5 kHz
//! airband memory the app had written into the `12` shape on save.
//!
//! ## Tuning step
//!
//! CS-2730 shows the step nibble as `0` = 5k, `2` = 8.33k and `8` = 25k (it
//! also wrote `8` for a 121.5 MHz airband channel and `2` for 118.00833).
//! CHIRP's memory decode reads 8 as 50 kHz; its program-scan code agrees with
//! CS-2730. `8` is in the radio's empty-slot default record and in every one
//! of the E image's memories.

use crate::commands::export::ExpandedChannel;
#[cfg(test)]
use crate::models::Channel;
use crate::radios::icom_id52::memory::{ascii_field, dtcs_index, hz, tone_index, DTCS_CODES, TONES_DHZ};
use crate::radios::icom_id52::memory_csv::{duplex_and_offset, mode_of, tone_columns};

use super::layout::{
    record_offset, BANK_CAPACITY, BANK_COUNT, BANK_NAMES, BANK_NAME_LEN, BANK_TABLE, CHANNEL_COUNT, EMPTY_BITMAP,
    NAME_LEN, NO_BANK, PSKIP_BITMAP, REC_LEN, SKIP_BITMAP,
};

pub(crate) const FLAG_FREQ_6K25: u8 = 0x08;
pub(crate) const FLAG_FREQ_8K33: u8 = 0x10;
pub(crate) const FLAG_OFS_6K25: u8 = 0x01;
pub(crate) const FLAG_OFS_8K33: u8 = 0x02;

/// Tone mode (`+0x0A` high nibble). CHIRP's `MTMODES`, and the order the
/// manual's EXMENU > DUP.T > TONE list prints: OFF, TONE, TSQL(bell), TSQL,
/// DTCS(bell), DTCS, TSQL-R, DTCS-R, DTC.OFF, TON.DTC, DTC.TSQ, TON.TSQ. Two
/// sources agreeing on the order; only OFF (0) and TONE (1) appear in the
/// radio-written images. The pocket-beep (bell) modes are never written.
pub(crate) const TMODE_OFF: u8 = 0;
pub(crate) const TMODE_TONE: u8 = 1;
pub(crate) const TMODE_TSQL: u8 = 3;
pub(crate) const TMODE_DTCS: u8 = 5;
pub(crate) const TMODE_DTC_OFF: u8 = 8;
pub(crate) const TMODE_TON_DTC: u8 = 9;
pub(crate) const TMODE_DTC_TSQ: u8 = 10;
pub(crate) const TMODE_TON_TSQ: u8 = 11;

/// Mode (`+0x05` low 2 bits): CHIRP's `MMODES`, the manual's MODE list and
/// CS-2730 all agree — FM, FM-N, AM, AM-N. FM and FM-N are in the E image; CS-2730
/// wrote AM (2) for 121.5 and AM-N (3) for 118.00833.
pub(crate) const MODE_FM: u8 = 0;
pub(crate) const MODE_FM_N: u8 = 1;
pub(crate) const MODE_AM: u8 = 2;
pub(crate) const MODE_AM_N: u8 = 3;

/// Tuning-step nibble a new memory gets: `8` = 25 kHz (CS-2730), what the radio
/// holds in its empty-slot default record and in all 26 of the E image's
/// memories. The step only matters when the operator dials off the memory.
pub(crate) const STEP_DEFAULT: u8 = 8;
/// CS-2730's step for an airband channel only on the 8.33 kHz grid.
pub(crate) const STEP_8K33: u8 = 2;

/// The receiver's AIR band (manual: 118.000 ~ 136.99166 MHz). Every channel in
/// it is stored in 8.33 kHz units, in AM.
const AIR_LO_HZ: u32 = 118_000_000;
const AIR_HI_HZ: u32 = 137_000_000;

/// Byte `+0x08`. Unknown. `FF` in the radio's empty-slot default record, in
/// both call channels and in 24 of the E image's 26 memories; `00` in the other
/// two and in the A image's four (which CHIRP may have written — its writer
/// zeroes a new record). `FF` is written because that is what the radio stores.
pub(crate) const BYTE8_DEFAULT: u8 = 0xFF;

/// The largest offset the radio's OFFSET menu accepts: 0.000 ~ 59.995 MHz.
const MAX_OFFSET_HZ: u32 = 59_995_000;

/// One memory record, field by field and **lossless**: `encode(decode(b)) == b`
/// for any 17 bytes, unknown bits included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    pub flags: u8,
    pub freq_units: u32,
    pub offset_units: u16,
    pub step: u8,
    pub unknown5: u8,
    pub mode: u8,
    pub unknown6: u8,
    pub rtone: u8,
    pub unknown7: u8,
    pub ctone: u8,
    pub byte8: u8,
    pub dtcs: u8,
    pub tmode: u8,
    pub duplex: u8,
    pub polarity: u8,
    pub name: [u8; NAME_LEN],
}

fn mult_hz(flags: u8, freq: bool) -> f64 {
    let (six, eight) = if freq { (FLAG_FREQ_6K25, FLAG_FREQ_8K33) } else { (FLAG_OFS_6K25, FLAG_OFS_8K33) };
    // CHIRP's order: the 8.33 flag wins if both are ever set.
    if flags & eight != 0 {
        25_000.0 / 3.0
    } else if flags & six != 0 {
        6_250.0
    } else {
        5_000.0
    }
}

impl Record {
    pub(crate) fn decode(b: &[u8]) -> Record {
        assert_eq!(b.len(), REC_LEN, "an IC-2730 record is {REC_LEN} bytes");
        let u24 = u32::from_be_bytes([0, b[0], b[1], b[2]]);
        Record {
            flags: (u24 >> 18) as u8 & 0x3F,
            freq_units: u24 & 0x3_FFFF,
            offset_units: u16::from_be_bytes([b[3], b[4]]),
            step: b[5] >> 4,
            unknown5: (b[5] >> 2) & 0x03,
            mode: b[5] & 0x03,
            unknown6: b[6] >> 6,
            rtone: b[6] & 0x3F,
            unknown7: b[7] >> 6,
            ctone: b[7] & 0x3F,
            byte8: b[8],
            dtcs: b[9],
            tmode: b[10] >> 4,
            duplex: (b[10] >> 2) & 0x03,
            polarity: b[10] & 0x03,
            name: b[11..17].try_into().expect("6 bytes"),
        }
    }

    pub(crate) fn encode(&self) -> [u8; REC_LEN] {
        let mut b = [0u8; REC_LEN];
        let u24 = (u32::from(self.flags & 0x3F) << 18) | (self.freq_units & 0x3_FFFF);
        b[0..3].copy_from_slice(&u24.to_be_bytes()[1..]);
        b[3..5].copy_from_slice(&self.offset_units.to_be_bytes());
        b[5] = (self.step << 4) | ((self.unknown5 & 3) << 2) | (self.mode & 3);
        b[6] = (self.unknown6 << 6) | (self.rtone & 0x3F);
        b[7] = (self.unknown7 << 6) | (self.ctone & 0x3F);
        b[8] = self.byte8;
        b[9] = self.dtcs;
        b[10] = (self.tmode << 4) | ((self.duplex & 3) << 2) | (self.polarity & 3);
        b[11..17].copy_from_slice(&self.name);
        b
    }

    pub(crate) fn rx_hz(&self) -> f64 {
        (f64::from(self.freq_units) * mult_hz(self.flags, true)).round()
    }

    pub(crate) fn offset_hz(&self) -> f64 {
        (f64::from(self.offset_units) * mult_hz(self.flags, false)).round()
    }

    pub(crate) fn name(&self) -> String {
        String::from_utf8_lossy(&self.name).trim_end().to_string()
    }

    /// What bits 5-6 of this memory's bank byte have to say: `0x20` for 6.25 kHz
    /// units, `0x40` for 8.33 kHz units.
    pub(crate) fn bank_bits(&self) -> u8 {
        if self.flags & FLAG_FREQ_8K33 != 0 {
            0x40
        } else if self.flags & FLAG_FREQ_6K25 != 0 {
            0x20
        } else {
            0
        }
    }
}

/// `(flags bit, units)` for a frequency: 5 kHz when it is a multiple, else
/// 6.25 kHz, else `None`.
fn freq_units(freq_hz: u32) -> Option<(bool, u32)> {
    if freq_hz.is_multiple_of(5_000) {
        Some((false, freq_hz / 5_000))
    } else if freq_hz.is_multiple_of(6_250) {
        Some((true, freq_hz / 6_250))
    } else {
        None
    }
}

/// Build a record for an app channel.
///
/// Errors rather than approximates: a memory written at a frequency the
/// operator did not ask for is worse than a codeplug that refuses to build and
/// says why.
pub(crate) fn encode_channel(ec: &ExpandedChannel, name: &str) -> Result<Record, String> {
    let c = &ec.channel;
    let rx = hz(c.rx_freq);
    let mut name_bytes = [b' '; NAME_LEN];
    ascii_field(&mut name_bytes, name);
    if (AIR_LO_HZ..AIR_HI_HZ).contains(&rx) {
        return airband(c.rx_freq, rx, name_bytes);
    }
    freq_units(rx)
        .ok_or_else(|| format!("{:.5} MHz is not on the radio's 5 or 6.25 kHz channel grid", c.rx_freq))?;

    let (dup, offset_mhz) = duplex_and_offset(ec);
    let duplex = match dup {
        "DUP-" => 1,
        "DUP+" => 2,
        _ => 0,
    };
    let ofs = hz(offset_mhz);
    if duplex != 0 && ofs > MAX_OFFSET_HZ {
        return Err(format!(
            "a {offset_mhz:.4} MHz shift is more than the IC-2730's largest offset (59.995 MHz); it has no \
             separate transmit frequency, so a cross-band split cannot be stored"
        ));
    }
    // The radio keeps frequency and offset in the SAME units: all 26 of the E
    // image's memories are `00` (both 5 kHz) or `09` (both 6.25 kHz) — memory 25
    // stores 145.275, a 5 kHz multiple, in 6.25 kHz units because its 0.3625 MHz
    // shift needs them. Only those two shapes are written. A simplex memory's
    // offset is unused, so it never decides: off its frequency's grid it is 0.
    let both = |unit: u32| rx.is_multiple_of(unit) && (duplex == 0 || ofs.is_multiple_of(unit));
    let (flags, unit) = if both(5_000) {
        (0, 5_000)
    } else if both(6_250) {
        (FLAG_FREQ_6K25 | FLAG_OFS_6K25, 6_250)
    } else {
        return Err(format!(
            "{:.5} MHz with a {offset_mhz:.4} MHz shift cannot be stored: the radio keeps both on one grid, \
             5 kHz or 6.25 kHz, and these are not both on either",
            c.rx_freq
        ));
    };
    let units = rx / unit;
    if units >= 1 << 18 {
        return Err(format!("{:.5} MHz is past what the record can hold", c.rx_freq));
    }
    let offset_units = if ofs.is_multiple_of(unit) { ofs / unit } else { 0 };
    let offset_units = u16::try_from(offset_units).map_err(|_| format!("a {offset_mhz:.4} MHz offset is too large"))?;

    let mode = match mode_of(ec) {
        "FM-N" => MODE_FM_N,
        "AM" => MODE_AM,
        // WFM, DV and anything else this radio cannot store is FM.
        _ => MODE_FM,
    };

    let t = tone_columns(ec);
    let tmode = match t.tone {
        "TONE" => TMODE_TONE,
        "TSQL" => TMODE_TSQL,
        "DTCS" => TMODE_DTCS,
        "DTCS(T)" => TMODE_DTC_OFF,
        "TONE(T)/DTCS(R)" => TMODE_TON_DTC,
        "DTCS(T)/TSQL(R)" => TMODE_DTC_TSQ,
        "TONE(T)/TSQL(R)" => TMODE_TON_TSQ,
        _ => TMODE_OFF,
    };
    Ok(Record {
        flags,
        freq_units: units,
        offset_units,
        step: STEP_DEFAULT,
        unknown5: 0,
        mode,
        unknown6: 0,
        rtone: tone_index(t.rpt_hz),
        unknown7: 0,
        ctone: tone_index(t.tsql_hz),
        byte8: BYTE8_DEFAULT,
        dtcs: dtcs_index(t.dtcs.as_deref().or(c.dcs_code.as_deref())),
        tmode,
        duplex,
        polarity: polarity_index(&c.dcs_polarity),
        name: name_bytes,
    })
}

/// An AIR-band memory, as CS-2730 Rev 1.10 writes one (measured: it wrote
/// these bytes for 121.5 and 118.00833 typed into its grid, and re-encoded the
/// app's 5 kHz airband record this way on save): 8.33 kHz units for frequency
/// and offset (flags `12`), offset 0, no duplex, no tone. A 25 kHz channel is AM
/// with the 25k step; one only on the 8.33 kHz grid is AM-N with the 8.33k step.
/// The radio's AIR band receives AM only, so the channel's own mode is not used.
fn airband(mhz: f64, rx: u32, name: [u8; NAME_LEN]) -> Result<Record, String> {
    let units = (f64::from(rx) * 3.0 / 25_000.0).round();
    if (units * 25_000.0 / 3.0 - f64::from(rx)).abs() >= 2.0 {
        return Err(format!("{mhz:.5} MHz is not on the airband's 8.33 kHz channel grid"));
    }
    let wide = rx.is_multiple_of(25_000);
    Ok(Record {
        flags: FLAG_FREQ_8K33 | FLAG_OFS_8K33,
        freq_units: units as u32,
        offset_units: 0,
        step: if wide { STEP_DEFAULT } else { STEP_8K33 },
        unknown5: 0,
        mode: if wide { MODE_AM } else { MODE_AM_N },
        unknown6: 0,
        rtone: tone_index(88.5),
        unknown7: 0,
        ctone: tone_index(88.5),
        byte8: BYTE8_DEFAULT,
        dtcs: 0,
        tmode: TMODE_OFF,
        duplex: 0,
        polarity: 0,
        name,
    })
}

/// CHIRP's two-letter DTCS polarity, in CHIRP's order (NN, NR, RN, RR), which
/// is also the manual's DTCS-P order (BOTH N, TN-RR, TR-RN, BOTH R).
fn polarity_index(p: &str) -> u8 {
    match p.to_uppercase().as_str() {
        "NR" => 1,
        "RN" => 2,
        "RR" => 3,
        _ => 0,
    }
}

// ============================================================
// Image-level: flags and banks
// ============================================================

fn bit(image: &[u8], base: usize, slot: usize) -> bool {
    image[base + slot / 8] & (1 << (slot % 8)) != 0
}

fn set_bit(image: &mut [u8], base: usize, slot: usize, on: bool) {
    let mask = 1u8 << (slot % 8);
    if on {
        image[base + slot / 8] |= mask;
    } else {
        image[base + slot / 8] &= !mask;
    }
}

/// Whether memory `slot` holds a channel. The empty bitmap is authoritative:
/// an empty slot still carries a record (the radio's default, 440.000 or
/// 430.000 depending on the image).
pub(crate) fn is_used(image: &[u8], slot: usize) -> bool {
    !bit(image, EMPTY_BITMAP, slot)
}

pub(crate) fn read_record(image: &[u8], slot: usize) -> Record {
    let at = record_offset(slot);
    Record::decode(&image[at..at + REC_LEN])
}

/// Skip state: `S` (passed over by the memory scan) or `P` (by the program
/// scan too). S wins if both bits are ever set, as in CHIRP's `get_memory`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScanSkip {
    None,
    Memory,
    Program,
}

pub(crate) fn read_skip(image: &[u8], slot: usize) -> ScanSkip {
    if bit(image, SKIP_BITMAP, slot) {
        ScanSkip::Memory
    } else if bit(image, PSKIP_BITMAP, slot) {
        ScanSkip::Program
    } else {
        ScanSkip::None
    }
}

/// `(bank, index)` of a memory, or `None` when it is in no bank.
pub(crate) fn read_bank(image: &[u8], slot: usize) -> Option<(u8, u8)> {
    let at = BANK_TABLE + slot * 2;
    let bank = image[at] & 0x1F;
    (bank != NO_BANK && usize::from(bank) < BANK_COUNT).then_some((bank, image[at + 1]))
}

/// Store a channel in `slot`: record, empty/skip bits, and its bank entry.
///
/// The bank byte is `[bit 7][8.33 kHz: bit 6][6.25 kHz: bit 5][bank: bits 0-4]`
/// then the index in the bank, `00` for a memory in no bank. Bits 5 and 6 are
/// measured (the E image; CS-2730). Bit 7 is set, with index `FF`, in every
/// entry of the A image — the ID-5100's factory-reset shape — and CS-2730
/// rewrites every one of those entries to `1F 00` on save, so this writes
/// CS-2730's form.
pub(crate) fn store(image: &mut [u8], slot: usize, rec: &Record, bank: Option<(u8, u8)>) {
    assert!(slot < CHANNEL_COUNT);
    let at = record_offset(slot);
    image[at..at + REC_LEN].copy_from_slice(&rec.encode());
    set_bit(image, EMPTY_BITMAP, slot, false);
    set_bit(image, SKIP_BITMAP, slot, false);
    set_bit(image, PSKIP_BITMAP, slot, false);
    let (b, idx) = match bank {
        Some((b, idx)) => {
            assert!(usize::from(b) < BANK_COUNT && usize::from(idx) < BANK_CAPACITY);
            (b, idx)
        }
        None => (NO_BANK, 0),
    };
    let entry = BANK_TABLE + slot * 2;
    image[entry] = rec.bank_bits() | b;
    image[entry + 1] = idx;
}

/// Empty `slot` as CS-2730 holds an empty one: its empty bit set, skips clear,
/// `1F 00` in its bank entry. The record bytes are left alone; the empty bit is
/// what the radio reads.
pub(crate) fn clear(image: &mut [u8], slot: usize) {
    set_bit(image, EMPTY_BITMAP, slot, true);
    set_bit(image, SKIP_BITMAP, slot, false);
    set_bit(image, PSKIP_BITMAP, slot, false);
    let entry = BANK_TABLE + slot * 2;
    image[entry] = NO_BANK;
    image[entry + 1] = 0;
}

// Read back only by tests and the oracle: the download sample shows a
// memory's bank letter, and has no column for a bank's name.
#[cfg(test)]
pub(crate) fn bank_name(image: &[u8], bank: usize) -> String {
    let at = BANK_NAMES + bank * BANK_NAME_LEN;
    String::from_utf8_lossy(&image[at..at + BANK_NAME_LEN]).trim_end().to_string()
}

pub(crate) fn set_bank_name(image: &mut [u8], bank: usize, name: &str) {
    let at = BANK_NAMES + bank * BANK_NAME_LEN;
    ascii_field(&mut image[at..at + BANK_NAME_LEN], name);
}

// ============================================================
// Decode, for the download sample and the oracle
// ============================================================

pub(crate) fn tone_hz(idx: u8) -> Option<f64> {
    TONES_DHZ.get(usize::from(idx)).map(|t| f64::from(*t) / 10.0)
}

pub(crate) fn dtcs_code(idx: u8) -> Option<u16> {
    DTCS_CODES.get(usize::from(idx)).copied()
}

pub(crate) fn mode_text(mode: u8) -> &'static str {
    ["FM", "NFM", "AM", "NAM"][usize::from(mode & 3)]
}

/// The record as an app channel, for the rebuild gate and the oracle.
#[cfg(test)]
pub(crate) fn decode_channel(rec: &Record) -> Channel {
    let rx = rec.rx_hz() / 1e6;
    let ofs = rec.offset_hz() / 1e6;
    let mut c = Channel {
        rx_freq: rx,
        mode: Some(mode_text(rec.mode).into()),
        dcs_polarity: ["NN", "NR", "RN", "RR"][usize::from(rec.polarity & 3)].into(),
        ..Default::default()
    };
    match rec.duplex {
        1 => {
            c.duplex = Some("-".into());
            c.offset = Some(ofs);
            c.tx_freq = Some(rx - ofs);
        }
        2 => {
            c.duplex = Some("+".into());
            c.offset = Some(ofs);
            c.tx_freq = Some(rx + ofs);
        }
        _ => c.tx_freq = Some(rx),
    }
    let rt = tone_hz(rec.rtone);
    let ct = tone_hz(rec.ctone);
    let code = dtcs_code(rec.dtcs).map(|c| format!("{c:03}"));
    let cross = |m: &str| -> (Option<String>, String) { (Some("Cross".into()), m.into()) };
    let (tm, cm) = match rec.tmode {
        TMODE_TONE => (Some("Tone".into()), String::new()),
        TMODE_TSQL => (Some("TSQL".into()), String::new()),
        TMODE_DTCS => (Some("DTCS".into()), String::new()),
        TMODE_DTC_OFF => cross("DTCS->"),
        TMODE_TON_DTC => cross("Tone->DTCS"),
        TMODE_DTC_TSQ => cross("DTCS->Tone"),
        TMODE_TON_TSQ => cross("Tone->Tone"),
        _ => (None, String::new()),
    };
    match (tm.as_deref(), cm.as_str()) {
        (Some("Tone"), _) => c.ctcss_uplink = rt,
        (Some("TSQL"), _) => {
            c.ctcss_uplink = ct;
            c.ctcss_downlink = ct;
        }
        (Some("DTCS"), _) | (_, "DTCS->") => c.dcs_code = code,
        (_, "Tone->DTCS") => {
            c.ctcss_uplink = rt;
            c.dcs_rx_code = code;
        }
        (_, "DTCS->Tone") => {
            c.dcs_code = code;
            c.ctcss_downlink = ct;
        }
        (_, "Tone->Tone") => {
            c.ctcss_uplink = rt;
            c.ctcss_downlink = ct;
        }
        _ => {}
    }
    c.tone_mode = tm;
    c.cross_mode = cm;
    c
}

pub(crate) struct DecodedMemory {
    pub slot: usize,
    pub name: String,
    pub rx_mhz: f64,
    pub shift: String,
    pub tone: String,
    pub mode: String,
    pub bank: Option<(char, u8)>,
    pub skip: ScanSkip,
}

pub(crate) fn describe(rec: &Record) -> (String, String) {
    let shift = match rec.duplex {
        1 => format!("−{:.3}", rec.offset_hz() / 1e6),
        2 => format!("+{:.3}", rec.offset_hz() / 1e6),
        _ => String::new(),
    };
    let t = |i: u8| tone_hz(i).map(|h| format!("{h:.1}")).unwrap_or_else(|| format!("#{i}"));
    let d = |i: u8| {
        let pol = ["N", "NR", "RN", "R"][usize::from(rec.polarity & 3)];
        format!("{:03} {pol}", dtcs_code(i).unwrap_or(0))
    };
    let tone = match rec.tmode {
        TMODE_OFF => "—".to_string(),
        TMODE_TONE => format!("T {}", t(rec.rtone)),
        TMODE_TSQL => format!("TSQL {}", t(rec.ctone)),
        TMODE_DTCS => format!("DTCS {}", d(rec.dtcs)),
        TMODE_DTC_OFF => format!("DTCS {} / open", d(rec.dtcs)),
        TMODE_TON_DTC => format!("T {} / DTCS {}", t(rec.rtone), d(rec.dtcs)),
        TMODE_DTC_TSQ => format!("DTCS {} / TSQL {}", d(rec.dtcs), t(rec.ctone)),
        TMODE_TON_TSQ => format!("T {} / TSQL {}", t(rec.rtone), t(rec.ctone)),
        other => format!("tone mode {other}"),
    };
    (shift, tone)
}

pub(crate) fn decode_memories(image: &[u8]) -> Vec<DecodedMemory> {
    (0..CHANNEL_COUNT)
        .filter(|&s| is_used(image, s))
        .map(|s| {
            let rec = read_record(image, s);
            let (shift, tone) = describe(&rec);
            DecodedMemory {
                slot: s,
                name: rec.name(),
                rx_mhz: rec.rx_hz() / 1e6,
                shift,
                tone,
                mode: mode_text(rec.mode).to_string(),
                bank: read_bank(image, s).map(|(b, i)| ((b'A' + b) as char, i)),
                skip: read_skip(image, s),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    pub(super) fn ec(c: Channel) -> ExpandedChannel {
        ExpandedChannel {
            channel: c,
            tg_label: None,
            timeslot: None,
            tg_number: None,
            tg_call_type: None,
            tg_inline: false,
        }
    }

    fn channel(rx: f64) -> Channel {
        Channel { rx_freq: rx, dcs_polarity: "NN".into(), ..Default::default() }
    }

    /// Records copied verbatim from CHIRP's radio-written IC-2730E image
    /// (`testdata/chirp-ic2730e.img`), memories 4 and 2.
    ///
    /// 145.675 FM, DUP− 1.000, TONE 114.8, 5 kHz units.
    const REAL_E4: &str = "0071cf00c88010 10ff0014 413632524b20";
    /// 145.7875 FM, DUP− 1.000, no tone, 6.25 kHz units for both.
    const REAL_E2: &str = "245b1e00a08008 08ff0004 413632412020";

    #[test]
    fn decode_encode_is_lossless_for_any_bytes() {
        for fill in 0..=255u8 {
            let mut b = [0u8; REC_LEN];
            for (i, x) in b.iter_mut().enumerate() {
                *x = fill.wrapping_add((i as u8).wrapping_mul(37));
            }
            assert_eq!(Record::decode(&b).encode(), b, "fill {fill:#04x}");
        }
    }

    #[test]
    fn a_tone_repeater_encodes_like_the_radios_own_record() {
        let mut c = channel(145.675);
        c.duplex = Some("-".into());
        c.offset = Some(1.0);
        c.tone_mode = Some("Tone".into());
        c.ctcss_uplink = Some(114.8);
        let rec = encode_channel(&ec(c), "A62RK").unwrap();
        // The radio left its TSQL tone on 114.8 too; the encoder writes 88.5
        // into the unused one.
        let want = Record { ctone: rec.ctone, ..Record::decode(&hex(REAL_E4)) };
        assert_eq!(rec, want);
    }

    /// The departure from CHIRP: offset in 6.25 kHz units beside a 6.25 kHz
    /// frequency, as the radio itself stored it.
    #[test]
    fn a_6k25_repeater_keeps_its_offset_in_the_same_units_as_the_radio() {
        let mut c = channel(145.7875);
        c.duplex = Some("-".into());
        c.offset = Some(1.0);
        let rec = encode_channel(&ec(c), "A62A").unwrap();
        assert_eq!(rec, Record::decode(&hex(REAL_E2)));
        assert_eq!(rec.flags, FLAG_FREQ_6K25 | FLAG_OFS_6K25);
    }

    /// E image memory 25: 145.275 (a 5 kHz multiple) + 0.3625 MHz, stored in
    /// 6.25 kHz units because the shift needs them.
    #[test]
    fn a_shift_on_the_6k25_grid_takes_the_frequency_with_it() {
        let mut c = channel(145.275);
        c.duplex = Some("+".into());
        c.offset = Some(0.3625);
        c.tone_mode = Some("Tone".into());
        c.ctcss_uplink = Some(110.9);
        let rec = encode_channel(&ec(c), "VU2ZO").unwrap();
        let want = Record { ctone: rec.ctone, ..Record::decode(&hex("245acc003a800f0fff0018 5655325a4f20")) };
        assert_eq!(rec, want);
        // A shift on neither grid with its frequency is refused, not mixed.
        let mut c = channel(145.7875);
        c.duplex = Some("-".into());
        c.offset = Some(0.605);
        assert!(encode_channel(&ec(c), "X").unwrap_err().contains("one grid"));
    }

    #[test]
    fn store_writes_icoms_bank_form() {
        // The A image's factory form, `9F FF`, everywhere.
        let mut image = vec![0u8; super::super::layout::IMAGE_LEN];
        for s in 0..CHANNEL_COUNT {
            image[BANK_TABLE + 2 * s..BANK_TABLE + 2 * s + 2].copy_from_slice(&[0x9F, 0xFF]);
        }
        let six = Record::decode(&hex(REAL_E2));
        let five = Record::decode(&hex(REAL_E4));
        let air = Record::decode(&hex(CS_AIR_121_5));
        // What the E image and CS-2730 hold: 3F / 1F / 5F, index 00.
        store(&mut image, 2, &six, None);
        store(&mut image, 4, &five, None);
        store(&mut image, 8, &air, None);
        assert_eq!(&image[BANK_TABLE + 4..BANK_TABLE + 6], &[0x3F, 0x00]);
        assert_eq!(&image[BANK_TABLE + 8..BANK_TABLE + 10], &[0x1F, 0x00]);
        assert_eq!(&image[BANK_TABLE + 16..BANK_TABLE + 18], &[0x5F, 0x00]);
        store(&mut image, 2, &six, Some((3, 7)));
        assert_eq!(&image[BANK_TABLE + 4..BANK_TABLE + 6], &[0x23, 0x07]);
        assert_eq!(read_bank(&image, 2), Some((3, 7)));
        clear(&mut image, 2);
        assert!(!is_used(&image, 2));
        assert_eq!(&image[BANK_TABLE + 4..BANK_TABLE + 6], &[NO_BANK, 0x00]);
    }

    /// CS-2730 Rev 1.10's own records, typed into its memory grid and saved
    /// (`scratchpad/icom_ic2730/vm`, 2026-12-21): 121.5 (AM) and 118.00833 (AM-N).
    const CS_AIR_121_5: &str = "4838f4000082 0808ff0000 202020202020";
    const CS_AIR_118_00833: &str = "483751000023 0808ff0000 202020202020";

    #[test]
    fn airband_is_written_as_cs_2730_writes_it() {
        for (f, want) in [(121.5, CS_AIR_121_5), (118.008333, CS_AIR_118_00833)] {
            let mut c = channel(f);
            c.mode = Some("AM".into());
            let rec = encode_channel(&ec(c), "").unwrap();
            assert_eq!(rec.encode().to_vec(), hex(want), "{f}");
            assert_eq!(rec.rx_hz(), (f * 1e6).round(), "{f}");
        }
        // 8.33 kHz units for a 25 kHz channel too, not 5 kHz.
        let rec = Record::decode(&hex(CS_AIR_121_5));
        assert_eq!((rec.flags, rec.freq_units), (FLAG_FREQ_8K33 | FLAG_OFS_8K33, 14_580));
        // Off every grid is still refused, airband or not.
        let e = encode_channel(&ec(channel(118.004)), "X").unwrap_err();
        assert!(e.contains("8.33 kHz"), "{e}");
        let e = encode_channel(&ec(channel(146.521)), "ODD").unwrap_err();
        assert!(e.contains("146.52100"), "{e}");
    }

    #[test]
    fn a_cross_band_split_is_refused() {
        let mut c = channel(446.0);
        c.tx_freq = Some(146.0);
        c.duplex = Some("split".into());
        let e = encode_channel(&ec(c), "XB").unwrap_err();
        assert!(e.contains("59.995"), "{e}");
    }

    #[test]
    fn every_tone_shape_round_trips_through_decode() {
        type Case = (&'static str, &'static str, Box<dyn Fn(&mut Channel)>, u8);
        let cases: Vec<Case> = vec![
            ("Tone", "", Box::new(|c| c.ctcss_uplink = Some(100.0)), TMODE_TONE),
            ("TSQL", "", Box::new(|c| {
                c.ctcss_uplink = Some(131.8);
                c.ctcss_downlink = Some(131.8);
            }), TMODE_TSQL),
            ("DTCS", "", Box::new(|c| c.dcs_code = Some("754".into())), TMODE_DTCS),
            ("Cross", "DTCS->", Box::new(|c| c.dcs_code = Some("023".into())), TMODE_DTC_OFF),
            ("Cross", "Tone->DTCS", Box::new(|c| {
                c.ctcss_uplink = Some(77.0);
                c.dcs_rx_code = Some("116".into());
            }), TMODE_TON_DTC),
            ("Cross", "DTCS->Tone", Box::new(|c| {
                c.dcs_code = Some("245".into());
                c.ctcss_downlink = Some(162.2);
            }), TMODE_DTC_TSQ),
            ("Cross", "Tone->Tone", Box::new(|c| {
                c.ctcss_uplink = Some(67.0);
                c.ctcss_downlink = Some(254.1);
            }), TMODE_TON_TSQ),
        ];
        for (tm, cm, set, want) in cases {
            let mut c = channel(146.52);
            c.tone_mode = Some(tm.into());
            c.cross_mode = cm.into();
            set(&mut c);
            let rec = encode_channel(&ec(c.clone()), "T").unwrap();
            assert_eq!(rec.tmode, want, "{tm} {cm}");
            let d = decode_channel(&rec);
            assert_eq!((d.tone_mode.as_deref(), d.cross_mode.as_str()), (Some(tm), cm));
            assert_eq!(
                (d.ctcss_uplink, d.ctcss_downlink, d.dcs_code.clone(), d.dcs_rx_code.clone()),
                (c.ctcss_uplink, c.ctcss_downlink, c.dcs_code.clone(), c.dcs_rx_code.clone()),
                "{tm} {cm}"
            );
        }
    }
}
