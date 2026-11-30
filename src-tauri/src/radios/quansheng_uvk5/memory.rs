//! UV-K5 channel memory (#44), for stock firmware and — as [`Layout::Egzumer`] —
//! for egzumer v0.22, which keeps the same three tables and moves a few bits.
//!
//! Layout from CHIRP's `uvk5.py` (SQ5BPF), anchored on Tim's K5 under stock
//! 2.01.32 (docs/radios/quansheng-uvk5-findings.md): CHIRP's stock driver decodes
//! the radio's own factory memories correctly, and the front panel agreed.
//!
//! | Region | Size | What |
//! |---|---|---|
//! | 0x0000 | 200 × 16 | memories (then 14 VFO records to 0x0D60 — never touched here) |
//! | 0x0D60 | 200 × 1  | attributes: scan lists 1/2, compander, is_free, band ⚠ |
//! | 0x0F50 | 200 × 16 | names, 10 usable characters |
//!
//! ⚠ The band comes from the firmware's own table, NOT CHIRP's — see [`band_of`].
//!
//! Record bytes (CHIRP bit order is MSB first):
//!
//! | Byte | Field |
//! |---|---|
//! | 0-3 | RX frequency, LE32, 10 Hz units |
//! | 4-7 | offset, LE32, 10 Hz units (direction in byte 0x0B) |
//! | 8 / 9 | RX / TX code: CTCSS index or DTCS index |
//! | 0x0A | TX code type (high nibble), RX code type (low): 0 none, 1 CTCSS, 2 DCS N, 3 DCS R |
//! | 0x0B | bit4 AM, bit2 is_in_scanlist (unused by stock), bits1-0 shift: 1 = +, 2 = − |
//! | 0x0C | bit4 busy lockout, bits3-2 power (0 L, 1 M, 2 H), bit1 narrow, bit0 reverse |
//! | 0x0D | bits2-1 PTT-ID, bit0 DTMF decode |
//! | 0x0E | step index into [2.5, 5, 6.25, 10, 12.5, 25] kHz |
//! | 0x0F | scrambler (0 = off) |
//!
//! Nothing here writes at or above 0x0D60 except the attribute and name tables,
//! and nothing at all at or above [`PROG_END`] — calibration lives at 0x1E00.
//!
//! ## egzumer (v0.22)
//!
//! From egzumer's own source at tag `v0.22` (`radio.c` RADIO_ConfigureChannel,
//! `settings.c`, `misc.h`, `frequencies.c`) cross-checked with CHIRP's
//! `uvk5_egzumer.py`; hardware-proven on Tim's K5 under v0.22 (USB, NUL names,
//! the 137 MHz band boundary — ladder L2-L4, 2026-11-30). Where it differs:
//!
//! | What | Stock | egzumer |
//! |---|---|---|
//! | 0x0B | bit4 AM, bits1-0 shift | high nibble modulation (0 FM, 1 AM, 2 USB), low nibble shift |
//! | attribute | bit3 is_free, bits2-0 band | bits3-0 band; empty when band > 6 |
//! | band 1/2 boundary | 136.0 | 137.0 |
//! | name padding | spaces, then six 0x00 (CHIRP) | 0x00 (`SETTINGS_SaveChannelName`) |
//!
//! FM and AM records are byte-identical between the two (AM = 0x10 either way).

use crate::commands::export::{self, SlotChannel};
use crate::models::{Channel, RadioModel};
use crate::radios::driver::DecodedChannelSample;
use crate::radios::icom_id52::memory::{DTCS_CODES, TONES_DHZ};

pub(crate) const CHANNEL_COUNT: usize = 200;
pub(crate) const RECORD_LEN: usize = 16;
pub(crate) const ATTR_BASE: usize = 0x0D60;
pub(crate) const NAME_BASE: usize = 0x0F50;
pub(crate) const NAME_CELL: usize = 16;
pub(crate) const NAME_LEN: usize = 10;
/// CHIRP's `PROG_SIZE`: the top of what an upload may write. Calibration and
/// the factory band/power tables sit above it.
pub(crate) const PROG_END: usize = 0x1D00;

/// The step every programmed memory gets: 25 kHz, index 5 — what the radio's
/// own factory memories carry (capture C). The channel library has no step;
/// in memory mode it only matters if the operator tunes away from the memory.
const STEP_INDEX: u8 = 5;

/// The firmware's own band table (`frequencies.c` in DualTachyon's open
/// reimplementation of stock), in Hz: [lower, upper] per band byte 0-6.
///
/// ⚠⚠ NOT CHIRP's `BANDS`, which ends band 1 at 136.9999 and starts band 2 at
/// 137.0. Ladder 4 (2026-11-29) wrote 136.000 with CHIRP's band byte 1 and the
/// radio showed 118.025 for that memory: on load the firmware range-checks the
/// frequency against the BAND BYTE's limits and substitutes when it falls
/// outside. The attribute band must come from this table.
const BANDS_HZ: [(u64, u64); 7] = [
    (50_000_000, 76_000_000),
    (108_000_000, 135_999_900),
    (136_000_000, 173_999_900),
    (174_000_000, 349_999_900),
    (350_000_000, 399_999_900),
    (400_000_000, 469_999_900),
    (470_000_000, 600_000_000),
];

/// The attribute band for an RX frequency, or `None` outside every band (below
/// 50, 76-108 — the FM broadcast receiver, not a memory — and above 600 MHz).
pub(crate) fn band_of(hz: u64) -> Option<u8> {
    BANDS_HZ
        .iter()
        .position(|&(lo, hi)| (lo..=hi).contains(&hz))
        .map(|b| b as u8)
}

/// egzumer v0.22's band table (`frequencies.c`, the non-WIDE_RX build), in Hz.
/// The firmware picks the band as the highest one whose lower edge is at or
/// below the frequency, then clamps to that band's upper edge — so a frequency
/// above its band's upper edge (76-108, above 600) is not storable.
///
/// ⚠ A WIDE_RX build (BUILD_OPTIONS bit at 0x1FF1) widens band 0 to 18-108 and
/// band 6 to 1300 MHz. This model keeps the standard table: the export filter is
/// per model, and refusing a memory the radio could hold is the safe direction.
const EGZ_BANDS_HZ: [(u64, u64); 7] = [
    (50_000_000, 76_000_000),
    (108_000_000, 137_000_000),
    (137_000_000, 174_000_000),
    (174_000_000, 350_000_000),
    (350_000_000, 400_000_000),
    (400_000_000, 470_000_000),
    (470_000_000, 600_000_000),
];

/// Which firmware's memory layout an image follows. The hello string decides,
/// and each model's driver only ever writes its own.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Layout {
    Stock,
    Egzumer,
}

impl Layout {
    /// The attribute band for an RX frequency under this firmware, or `None`
    /// where it cannot store one.
    pub(crate) fn band_of(self, hz: u64) -> Option<u8> {
        match self {
            Layout::Stock => band_of(hz),
            Layout::Egzumer => {
                let b = EGZ_BANDS_HZ.iter().rposition(|&(lo, _)| lo <= hz)?;
                (hz <= EGZ_BANDS_HZ[b].1).then_some(b as u8)
            }
        }
    }

    /// The modes a memory can hold. egzumer adds USB (its SSB demodulator).
    pub(crate) fn modes(self) -> &'static [&'static str] {
        match self {
            Layout::Stock => &["FM", "NFM", "AM"],
            Layout::Egzumer => &["FM", "NFM", "AM", "USB"],
        }
    }
}

const TONE_NONE: u8 = 0;
const TONE_CTCSS: u8 = 1;
const TONE_DCS_N: u8 = 2;
const TONE_DCS_R: u8 = 3;

/// One side of a tone: (type, code index).
type Side = (u8, u8);

fn ctcss(t: Option<f64>) -> Side {
    let dhz = (t.unwrap_or(0.0) * 10.0).round() as u16;
    match TONES_DHZ.iter().position(|&v| v == dhz) {
        Some(i) => (TONE_CTCSS, i as u8),
        None => (TONE_NONE, 0),
    }
}

fn dcs(code: &Option<String>, reverse: bool) -> Side {
    let idx = code
        .as_deref()
        .and_then(|s| s.trim().trim_start_matches(['D', 'd']).parse::<u16>().ok())
        .and_then(|n| DTCS_CODES.iter().position(|&c| c == n));
    match idx {
        Some(i) => (if reverse { TONE_DCS_R } else { TONE_DCS_N }, i as u8),
        None => (TONE_NONE, 0),
    }
}

/// (tx, rx) tone sides, following the app's universal tone scheme exactly as
/// the UV-5R encoder does (CHIRP `split_tone_encode`):
///   Tone → TX CTCSS (uplink) only · TSQL → both sides the downlink tone ·
///   DTCS → both sides `dcs_code` · Cross → each side per `cross_mode`.
/// `dcs_polarity[0]` is TX, `[1]` is RX. A tone not in the radio's table is
/// written as none — the same fallback every encoder here uses.
fn encode_tones(c: &Channel) -> (Side, Side) {
    let pol = c.dcs_polarity.as_bytes();
    let tx_rev = pol.first() == Some(&b'R');
    let rx_rev = pol.get(1) == Some(&b'R');
    let mode = c.tone_mode.as_deref().unwrap_or("off");
    let none = (TONE_NONE, 0);
    if mode.eq_ignore_ascii_case("Tone") {
        (ctcss(c.ctcss_uplink), none)
    } else if mode.eq_ignore_ascii_case("TSQL") {
        let t = ctcss(c.ctcss_downlink);
        (t, t)
    } else if mode.eq_ignore_ascii_case("DTCS") {
        (dcs(&c.dcs_code, tx_rev), dcs(&c.dcs_code, rx_rev))
    } else if mode.eq_ignore_ascii_case("Cross") {
        let (txm, rxm) = c.cross_mode.split_once("->").unwrap_or(("", ""));
        let tx = if txm.eq_ignore_ascii_case("Tone") {
            ctcss(c.ctcss_uplink)
        } else if txm.eq_ignore_ascii_case("DTCS") {
            dcs(&c.dcs_code, tx_rev)
        } else {
            none
        };
        let rx = if rxm.eq_ignore_ascii_case("Tone") {
            ctcss(c.ctcss_downlink)
        } else if rxm.eq_ignore_ascii_case("DTCS") {
            dcs(&c.dcs_rx_code, rx_rev)
        } else {
            none
        };
        (tx, rx)
    } else {
        (none, none)
    }
}

/// 0 Low, 1 Med, 2 High. No power stated means High, as on every radio here.
fn power_bits(c: &Channel) -> u8 {
    match c.power.as_deref().map(str::to_ascii_lowercase).as_deref() {
        Some("low") => 0,
        Some("med" | "mid" | "medium") => 1,
        _ => 2,
    }
}

/// Encode one stock memory record. See [`encode_record_for`].
#[cfg(test)]
pub(crate) fn encode_record(c: &Channel, tx_enable: bool) -> [u8; RECORD_LEN] {
    encode_record_for(Layout::Stock, c, tx_enable)
}

/// Encode one memory record. `tx_enable == false` is CHIRP's receive-only form:
/// shift minus with offset == frequency, i.e. a TX frequency of 0 Hz.
/// ⚠ That form is CHIRP's, not yet seen refusing a PTT on this radio.
///
/// The mode must be one of `layout.modes()` — [`patch_image_for`] checks.
pub(crate) fn encode_record_for(layout: Layout, c: &Channel, tx_enable: bool) -> [u8; RECORD_LEN] {
    let mut m = [0u8; RECORD_LEN];
    let rx = (c.rx_freq * 100_000.0).round() as u32;
    let tx = (export::tx_frequency(c) * 100_000.0).round() as u32;
    m[0..4].copy_from_slice(&rx.to_le_bytes());

    let (shift, offset) = if !tx_enable {
        (2u8, rx)
    } else if tx > rx {
        (1, tx - rx)
    } else if tx < rx {
        (2, rx - tx)
    } else {
        (0, 0)
    };
    m[4..8].copy_from_slice(&offset.to_le_bytes());

    let ((txt, txc), (rxt, rxc)) = encode_tones(c);
    m[8] = rxc;
    m[9] = txc;
    m[0x0A] = (txt << 4) | rxt;

    let mode = c.mode.as_deref().unwrap_or("FM");
    let am = mode.eq_ignore_ascii_case("AM");
    let usb = layout == Layout::Egzumer && mode.eq_ignore_ascii_case("USB");
    // CHIRP's egzumer driver sets narrow on USB; the firmware filters it either way.
    let narrow = mode.eq_ignore_ascii_case("NFM") || usb;
    // Stock's AM bit (bit 4) is egzumer's modulation nibble = 1, so FM and AM
    // encode the same under both; only USB (modulation 2) is egzumer's own.
    let modulation: u8 = if usb { 2 } else { am as u8 };
    m[0x0B] = (modulation << 4) | shift;
    m[0x0C] = (power_bits(c) << 2) | ((narrow as u8) << 1);
    m[0x0E] = STEP_INDEX;
    m
}

/// The stock attribute byte for a programmed memory.
#[cfg(test)]
pub(crate) fn encode_attr(rx_hz: u64) -> Option<u8> {
    Some(SCAN_BOTH | band_of(rx_hz)?)
}

/// The attribute byte for a programmed memory is this plus the band: in scan
/// lists 1 AND 2 (as the radio's own factory memories are — a programmed memory
/// a scan skips is the surprising default), compander off, in use. Bits 7 and 6
/// are the scan lists under both firmwares (egzumer `misc.h`
/// ChannelAttributes_t), and stock's is_free bit 3 is clear for every band.
const SCAN_BOTH: u8 = 0b1100_0000;

/// A stock name cell. See [`encode_name_for`].
#[cfg(test)]
pub(crate) fn encode_name(name: &str) -> [u8; NAME_CELL] {
    encode_name_for(Layout::Stock, name)
}

/// A name cell. Stock, CHIRP's way: ASCII padded with spaces to 10, then six
/// 0x00 (⚠ what STOCK writes for a front-panel name is not yet observed).
/// egzumer, the firmware's own way (`SETTINGS_SaveChannelName`): NUL-padded.
/// Both firmwares stop a name at the first byte outside 0x20..0x7F and trim
/// trailing spaces, so either reads back the same.
pub(crate) fn encode_name_for(layout: Layout, name: &str) -> [u8; NAME_CELL] {
    let mut out = [0u8; NAME_CELL];
    if layout == Layout::Stock {
        out[..NAME_LEN].fill(b' ');
    }
    for (i, ch) in name.chars().take(NAME_LEN).enumerate() {
        out[i] = if ch.is_ascii_graphic() || ch == ' ' {
            ch as u8
        } else {
            b' '
        };
    }
    out
}

/// [`patch_image_for`] with the stock layout.
#[cfg(test)]
pub(crate) fn patch_image(
    image: &mut [u8],
    slots: &[SlotChannel],
    model: &RadioModel,
) -> Result<(), String> {
    patch_image_for(Layout::Stock, image, slots, model)
}

/// Write `slots` into the memory area of `image`, leaving every other byte as
/// read. Slots not in the codeplug become empty — the radio's own empty form,
/// all `FF` (what a RESET leaves), not CHIRP's `0x0F` attribute. Both
/// firmwares read an `FF` attribute as an empty memory.
///
/// Errors before touching the image if a slot is out of range, a frequency
/// has no band, or a mode is one this firmware cannot store, so a refused
/// codeplug never produces a half-patched image.
pub(crate) fn patch_image_for(
    layout: Layout,
    image: &mut [u8],
    slots: &[SlotChannel],
    model: &RadioModel,
) -> Result<(), String> {
    if image.len() < PROG_END {
        return Err(format!(
            "image is {} bytes; a UV-K5 image is 8192",
            image.len()
        ));
    }
    type Planned = ([u8; RECORD_LEN], u8, [u8; NAME_CELL]);
    let mut planned: Vec<Option<Planned>> = vec![None; CHANNEL_COUNT];
    for s in slots {
        if s.slot >= CHANNEL_COUNT {
            return Err(format!(
                "memory {} is past the K5's {CHANNEL_COUNT}",
                s.slot + 1
            ));
        }
        let rx_hz = (s.channel.rx_freq * 1e6).round() as u64;
        let attr = layout
            .band_of(rx_hz)
            .map(|b| SCAN_BOTH | b)
            .ok_or_else(|| {
                format!(
                    "{:.4} MHz is outside every UV-K5 band (50-76, 108-600 MHz)",
                    s.channel.rx_freq
                )
            })?;
        // `channel_fit` already excludes these; this keeps the encoder from
        // writing a USB memory as FM if anything reaches it another way. Other
        // mode strings fall through to FM as they always have.
        let mode = s.channel.mode.as_deref().unwrap_or("FM");
        let known = ["USB", "LSB", "CW"].iter().any(|m| m.eq_ignore_ascii_case(mode));
        if known && !layout.modes().iter().any(|m| m.eq_ignore_ascii_case(mode)) {
            return Err(format!(
                "memory {}: this firmware cannot store mode {mode}",
                s.slot + 1
            ));
        }
        let tx_enable = !matches!(
            export::channel_fit(&s.channel, model),
            export::ChannelFit::ReceiveOnly(_)
        );
        planned[s.slot] = Some((
            encode_record_for(layout, &s.channel, tx_enable),
            attr,
            encode_name_for(layout, &s.name),
        ));
    }
    for (i, p) in planned.into_iter().enumerate() {
        let (rec, attr, name) = p.unwrap_or(([0xFF; RECORD_LEN], 0xFF, [0xFF; NAME_CELL]));
        image[i * RECORD_LEN..(i + 1) * RECORD_LEN].copy_from_slice(&rec);
        image[ATTR_BASE + i] = attr;
        image[NAME_BASE + i * NAME_CELL..NAME_BASE + (i + 1) * NAME_CELL].copy_from_slice(&name);
    }
    Ok(())
}

/// Stock: CHIRP's test, frequency all-FF or zero, or the is_free bit.
/// egzumer: the firmware's own (`RADIO_CheckValidChannel`) — the attribute's
/// 4-bit band is above 6. That covers the radio's FF and CHIRP's 0x0F; egzumer
/// has no is_free bit, and a frequency of FF loads as the band's lower edge.
pub(crate) fn is_empty_for(layout: Layout, image: &[u8], slot: usize) -> bool {
    let attr = image[ATTR_BASE + slot];
    match layout {
        Layout::Stock => {
            let f = &image[slot * RECORD_LEN..slot * RECORD_LEN + 4];
            f == [0xFF; 4] || f == [0; 4] || attr & 0x08 != 0
        }
        Layout::Egzumer => attr & 0x0F > 6,
    }
}

fn tone_label(kind: u8, code: u8) -> String {
    match kind {
        TONE_CTCSS => TONES_DHZ
            .get(code as usize)
            .map(|t| format!("T {:.1}", *t as f64 / 10.0)),
        TONE_DCS_N => DTCS_CODES
            .get(code as usize)
            .map(|d| format!("DTCS {d:03} N")),
        TONE_DCS_R => DTCS_CODES
            .get(code as usize)
            .map(|d| format!("DTCS {d:03} R")),
        _ => None,
    }
    .unwrap_or_default()
}

/// Decode the programmed stock memories, for the download sample and for tests.
#[cfg(test)]
pub(crate) fn decode_sample(image: &[u8]) -> Vec<DecodedChannelSample> {
    decode_sample_for(Layout::Stock, image)
}

/// [`decode_sample`] for either firmware's layout.
pub(crate) fn decode_sample_for(layout: Layout, image: &[u8]) -> Vec<DecodedChannelSample> {
    let mut out = Vec::new();
    if image.len() < PROG_END {
        return out;
    }
    let shift_mask = match layout {
        Layout::Stock => 0x03,
        Layout::Egzumer => 0x0F,
    };
    for i in 0..CHANNEL_COUNT {
        if is_empty_for(layout, image, i) {
            continue;
        }
        let r = &image[i * RECORD_LEN..(i + 1) * RECORD_LEN];
        let rx = u32::from_le_bytes(r[0..4].try_into().unwrap());
        let off = u32::from_le_bytes(r[4..8].try_into().unwrap());
        let shift = match r[0x0B] & shift_mask {
            _ if off == 0 => String::new(),
            2 if off == rx => "RX-only".into(),
            1 => format!("+{:.3}", off as f64 / 100_000.0),
            2 => format!("−{:.3}", off as f64 / 100_000.0),
            _ => String::new(),
        };
        let tx = tone_label(r[0x0A] >> 4, r[9]);
        let rxt = tone_label(r[0x0A] & 0x0F, r[8]);
        let tone = match (tx.is_empty(), rxt.is_empty()) {
            (true, true) => "—".into(),
            (false, true) => tx,
            (true, false) => format!("→ {rxt}"),
            (false, false) if tx == rxt => tx,
            (false, false) => format!("{tx} / {rxt}"),
        };
        let power = ["Low", "Med", "High", "High"][((r[0x0C] >> 2) & 3) as usize].to_string();
        let narrow = r[0x0C] & 0x02 != 0;
        let modulation = match layout {
            Layout::Stock => (r[0x0B] >> 4) & 1,
            Layout::Egzumer => r[0x0B] >> 4,
        };
        let mode = match (modulation, narrow) {
            (1, true) => "NAM",
            (1, false) => "AM",
            (0, true) => "NFM",
            (0, false) => "FM",
            (2, _) => "USB",
            // egzumer's BYP / RAW demodulators: diagnostic modes, shown as is.
            (3, _) => "BYP",
            _ => "RAW",
        };
        let cell = &image[NAME_BASE + i * NAME_CELL..NAME_BASE + i * NAME_CELL + NAME_LEN];
        let end = cell
            .iter()
            .position(|&b| b == 0 || b == 0xFF)
            .unwrap_or(NAME_LEN);
        out.push(DecodedChannelSample {
            index: i + 1,
            name: String::from_utf8_lossy(&cell[..end]).trim_end().to_string(),
            rx_mhz: rx as f64 / 100_000.0,
            shift: Some(shift),
            tone,
            power,
            mode: Some(mode.into()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ch(rx: f64) -> Channel {
        Channel {
            rx_freq: rx,
            mode: Some("FM".into()),
            tone_mode: Some("off".into()),
            dcs_polarity: "NN".into(),
            cross_mode: String::new(),
            ..Default::default()
        }
    }

    fn hex(s: &str) -> Vec<u8> {
        let s: String = s.split_whitespace().collect();
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// The radio's own factory memory 1 (capture C), minus the 10 MHz offset
    /// residue it keeps on a simplex memory — CHIRP writes 0 there too.
    #[test]
    fn a_factory_memory_re_encodes_identically_but_for_the_offset_residue() {
        let rec = encode_record(&ch(145.025), true);
        assert_eq!(
            rec.to_vec(),
            hex("644add00 00000000 0000 00 00 08 00 05 00")
        );
        assert_eq!(encode_attr(145_025_000), Some(0xC2));
        assert_eq!(encode_attr(434_775_000), Some(0xC5));
    }

    #[test]
    fn bands_follow_chirp_stock_table() {
        assert_eq!(band_of(50_000_000), Some(0));
        assert_eq!(band_of(75_999_990), Some(0));
        assert_eq!(band_of(76_000_000), Some(0));
        assert_eq!(band_of(76_000_010), None);
        assert_eq!(band_of(88_500_000), None);
        assert_eq!(band_of(118_000_000), Some(1));
        assert_eq!(band_of(135_995_000), Some(1));
        // Ladder 4: CHIRP says band 1 here; the firmware says 2, and the radio
        // agreed with the firmware.
        assert_eq!(band_of(136_000_000), Some(2));
        assert_eq!(band_of(136_500_000), Some(2));
        assert_eq!(band_of(146_520_000), Some(2));
        assert_eq!(band_of(223_500_000), Some(3));
        assert_eq!(band_of(446_000_000), Some(5));
        assert_eq!(band_of(470_000_000), Some(6));
        assert_eq!(band_of(600_000_000), Some(6));
        assert_eq!(band_of(600_000_010), None);
        assert_eq!(band_of(49_999_990), None);
    }

    #[test]
    fn repeater_shift_tone_and_power() {
        let mut c = ch(147.180);
        c.tx_freq = Some(147.780);
        c.tone_mode = Some("Tone".into());
        c.ctcss_uplink = Some(100.0);
        c.power = Some("Low".into());
        c.mode = Some("NFM".into());
        let r = encode_record(&c, true);
        assert_eq!(u32::from_le_bytes(r[4..8].try_into().unwrap()), 60_000);
        assert_eq!(r[0x0B] & 3, 1, "plus shift");
        assert_eq!(r[0x0A], 0x10, "TX CTCSS, RX none");
        assert_eq!(r[9], 12, "100.0 Hz is index 12");
        assert_eq!(r[0x0C], 0b0000_0010, "Low power, narrow");

        c.tx_freq = Some(146.580);
        let r = encode_record(&c, true);
        assert_eq!(r[0x0B] & 3, 2, "minus shift");
    }

    #[test]
    fn dcs_and_cross() {
        let mut c = ch(446.0);
        c.tone_mode = Some("DTCS".into());
        c.dcs_code = Some("023".into());
        c.dcs_polarity = "RN".into();
        let r = encode_record(&c, true);
        assert_eq!(r[0x0A], (TONE_DCS_R << 4) | TONE_DCS_N);
        assert_eq!((r[8], r[9]), (0, 0));

        c.tone_mode = Some("Cross".into());
        c.cross_mode = "Tone->DTCS".into();
        c.ctcss_uplink = Some(67.0);
        c.dcs_rx_code = Some("754".into());
        c.dcs_polarity = "NN".into();
        let r = encode_record(&c, true);
        assert_eq!(r[0x0A], (TONE_CTCSS << 4) | TONE_DCS_N);
        assert_eq!((r[8], r[9]), (103, 0));
    }

    #[test]
    fn receive_only_is_chirps_zero_tx_form() {
        let r = encode_record(&ch(162.550), false);
        assert_eq!(r[0x0B] & 3, 2);
        assert_eq!(r[0..4], r[4..8]);
        let mut img = vec![0xFF; 0x2000];
        img[0..16].copy_from_slice(&r);
        img[ATTR_BASE] = encode_attr(162_550_000).unwrap();
        assert_eq!(decode_sample(&img)[0].shift.as_deref(), Some("RX-only"));
    }

    #[test]
    fn names_pad_like_chirp() {
        assert_eq!(
            encode_name("W0UPS").to_vec(),
            hex("5730555053 2020202020 000000000000")
        );
        assert_eq!(&encode_name("ABCDEFGHIJKL")[..10], b"ABCDEFGHIJ");
    }

    #[test]
    fn patch_touches_only_the_three_tables() {
        let base: Vec<u8> = (0..0x2000).map(|i| (i * 13 + 7) as u8).collect();
        let mut img = base.clone();
        let slots = vec![
            SlotChannel {
                slot: 0,
                name: "ONE".into(),
                channel: ch(146.52),
            },
            SlotChannel {
                slot: 7,
                name: "EIGHT".into(),
                channel: ch(446.0),
            },
        ];
        patch_image(&mut img, &slots, &RadioModel::default()).unwrap();
        for (i, (a, b)) in base.iter().zip(&img).enumerate() {
            let owned = i < CHANNEL_COUNT * RECORD_LEN
                || (ATTR_BASE..ATTR_BASE + CHANNEL_COUNT).contains(&i)
                || (NAME_BASE..NAME_BASE + CHANNEL_COUNT * NAME_CELL).contains(&i);
            if !owned {
                assert_eq!(a, b, "byte 0x{i:04X} outside the memory tables changed");
            }
        }
        // Unused slots are the radio's own empty form.
        assert_eq!(&img[16..32], &[0xFF; 16]);
        assert_eq!(img[ATTR_BASE + 1], 0xFF);
        let d = decode_sample(&img);
        assert_eq!(d.len(), 2);
        assert_eq!(
            (d[0].index, d[0].name.as_str(), d[0].rx_mhz),
            (1, "ONE", 146.52)
        );
        assert_eq!((d[1].index, d[1].name.as_str()), (8, "EIGHT"));
    }

    #[test]
    fn a_refused_codeplug_leaves_the_image_alone() {
        let base = vec![0x5A; 0x2000];
        let mut img = base.clone();
        let slots = vec![
            SlotChannel {
                slot: 0,
                name: "OK".into(),
                channel: ch(146.52),
            },
            SlotChannel {
                slot: 1,
                name: "FMBCAST".into(),
                channel: ch(98.1),
            },
        ];
        assert!(patch_image(&mut img, &slots, &RadioModel::default()).is_err());
        assert_eq!(img, base);
        let over = vec![SlotChannel {
            slot: 200,
            name: "X".into(),
            channel: ch(146.52),
        }];
        assert!(patch_image(&mut img, &over, &RadioModel::default()).is_err());
    }

    #[test]
    fn decodes_the_factory_memories() {
        let mut img = vec![0xFF; 0x2000];
        for (i, rec, attr) in [
            (0, "644add00 40420f00 0000 00 00 08 00 05 00", 0xC2),
            (2, "fc699702 40420f00 0000 00 00 08 00 05 00", 0xC5),
        ] {
            img[i * 16..i * 16 + 16].copy_from_slice(&hex(rec));
            img[ATTR_BASE + i] = attr;
        }
        let d = decode_sample(&img);
        assert_eq!(d.len(), 2);
        assert_eq!(
            (d[0].rx_mhz, d[0].shift.as_deref(), d[0].power.as_str()),
            (145.025, Some(""), "High")
        );
        assert_eq!(d[1].rx_mhz, 434.775);
        assert_eq!(d[0].name, "");
    }
}
