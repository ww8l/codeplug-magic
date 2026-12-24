//! One FT-891 memory as CAT carries it, and the channel library's view of it.
//!
//! The radio has no memory image. A memory is the `MT` answer (frequency,
//! clarifier, mode, tone MODE, shift direction, 12-character tag) plus the tone
//! VALUE, which `MT` does not carry at all: it is read with `CN` after `MC`
//! selects the channel (measured on Tim's radio, `scratchpad/yaesu_ft891/
//! FINDINGS.md` — memory 029's 146.2 Hz came back as `CN00023`, and RepeaterBook
//! lists that repeater on 146.2). The offset AMOUNT is not per memory either:
//! it is one menu per band, 09-04 (28 MHz) and 09-05 (50 MHz).
//!
//! Layouts are the CAT Operation Reference Book's, every field position checked
//! against 68 real answers (41 characters each, exactly the book's count).

use super::options::MemOptions;
use crate::commands::export;
use crate::models::Channel;

/// CTCSS tones in `CN` index order — the CAT book's Table 1. 50 tones.
pub(crate) const CTCSS: [f64; 50] = [
    67.0, 69.3, 71.9, 74.4, 77.0, 79.7, 82.5, 85.4, 88.5, 91.5, 94.8, 97.4, 100.0, 103.5, 107.2,
    110.9, 114.8, 118.8, 123.0, 127.3, 131.8, 136.5, 141.3, 146.2, 151.4, 156.7, 159.8, 162.2,
    165.5, 167.9, 171.3, 173.8, 177.3, 179.9, 183.5, 186.2, 189.9, 192.8, 196.6, 199.5, 203.5,
    206.5, 210.7, 218.1, 225.7, 229.1, 233.6, 241.8, 250.3, 254.1,
];

/// DCS codes in `CN` index order — the CAT book's Table 2. 104 codes.
pub(crate) const DCS: [u16; 104] = [
    23, 25, 26, 31, 32, 36, 43, 47, 51, 53, 54, 65, 71, 72, 73, 74, 114, 115, 116, 122, 125, 131,
    132, 134, 143, 145, 152, 155, 156, 162, 165, 172, 174, 205, 212, 223, 225, 226, 243, 244, 245,
    246, 251, 252, 255, 261, 263, 265, 266, 271, 274, 306, 311, 315, 325, 331, 332, 343, 346, 351,
    356, 364, 365, 371, 411, 412, 413, 423, 431, 432, 445, 446, 452, 454, 455, 462, 464, 465, 466,
    503, 506, 516, 523, 526, 532, 546, 565, 606, 612, 624, 627, 631, 632, 654, 662, 664, 703, 712,
    723, 731, 732, 734, 743, 754,
];

/// Regular memories 001-099. The PMS edges (P1L-P9U) are scan limits, not
/// channels, and the 60 m channels 501-510 are read-only (`MR` only).
pub(crate) const CHANNEL_COUNT: usize = 99;
/// The tag field is exactly this wide, space-padded.
pub(crate) const TAG_LEN: usize = 12;

/// The `MT` record, field for field. Characters are kept as the radio sent them
/// so an unchanged memory re-encodes to exactly what was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ft891Memory {
    pub freq_hz: u32,
    /// `+` or `-`.
    pub clar_dir: char,
    pub clar_hz: u16,
    pub clar_on: bool,
    /// The book's MODE code: 1 LSB, 2 USB, 3 CW, 4 FM, 5 AM, 6 RTTY-LSB, 7 CW-R,
    /// 8 DATA-LSB, 9 RTTY-USB, B FM-N, C DATA-USB, D AM-N.
    pub mode: char,
    /// P8: 0 off, 1 CTCSS ENC/DEC (tone squelch), 2 CTCSS ENC (tone), and — not
    /// in the book, measured — 3 DCS. Reflects the committed `CT`; see [`mt_set`].
    pub tone_mode: char,
    /// P10: 0 simplex, 1 plus, 2 minus.
    pub shift: char,
    /// P11 — whether the radio DISPLAYS the tag, not whether it has one.
    /// Tim's 001-025 all carry tags with this off.
    pub tag_on: bool,
    pub tag: String,
    /// The tone value the radio holds for this memory (`CT`/`CN` after `MC`).
    pub tone: ToneValue,
    /// Narrow, noise blanker, IPO, attenuator, AGC — not in `MT` either; see `options.rs`.
    pub opts: MemOptions,
}

impl Ft891Memory {
    /// Whether this memory is on `freq_hz` in the library mode `mode`.
    pub(crate) fn holds(&self, freq_hz: u32, mode: &str) -> bool {
        self.freq_hz == freq_hz && decode_channel(self, None).mode.as_deref() == Some(mode)
    }
}

/// What `CT0;` / `CN00;` / `CN01;` answered with the memory selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ToneValue {
    /// CT P2: 0 off, 1 ENC/DEC, 2 ENC, 3 DCS.
    pub ct: char,
    pub ctcss_idx: u8,
    pub dcs_idx: u8,
}

impl ToneValue {
    pub(crate) const NONE: ToneValue = ToneValue { ct: '0', ctcss_idx: 0, dcs_idx: 0 };
}

fn digits(s: &str, what: &str) -> Result<u32, String> {
    if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("{what} is not a number: {s:?}"));
    }
    s.parse().map_err(|_| format!("{what} is not a number: {s:?}"))
}

/// Parse an `MT` answer (`MT` + 38 characters + `;`). The 3-digit channel the
/// radio echoes is ignored: it echoes the SELECTED channel, not the one asked
/// for (measured), so the caller keys the record by what it asked.
pub(crate) fn parse_mt(answer: &str) -> Result<Ft891Memory, String> {
    let a = answer.as_bytes();
    if a.len() != 41 || !answer.starts_with("MT") || a[40] != b';' {
        return Err(format!("not an MT answer: {answer:?}"));
    }
    let b = &answer[2..40];
    let ch = |i: usize| b.as_bytes()[i] as char;
    if !matches!(ch(12), '+' | '-') {
        return Err(format!("MT clarifier direction is {:?}: {answer:?}", ch(12)));
    }
    Ok(Ft891Memory {
        freq_hz: digits(&b[3..12], "MT frequency")?,
        clar_dir: ch(12),
        clar_hz: digits(&b[13..17], "MT clarifier offset")? as u16,
        clar_on: ch(17) == '1',
        mode: ch(19),
        tone_mode: ch(21),
        shift: ch(24),
        tag_on: ch(25) == '1',
        tag: b[26..38].to_string(),
        tone: ToneValue::NONE,
        opts: MemOptions::default(),
    })
}

/// The `MT` SET command for `slot` (0-based). P5, P7 and P9 are written as the
/// book's fixed zeros. P7 READS back as the radio's current state (1 memory,
/// 2 memory-tune), not as anything stored — measured, ladder rung A.
///
/// ⚠ P8 (tone mode) is IGNORED by the radio on write, and an `MT` write WIPES
/// the slot's tone: the stored tone comes only from `CT`/`CN` on the selected
/// memory, committed when the radio leaves it (ladder rungs D1-D3, 2026-11-28).
/// A DCS memory reads back P8 = `3`, which the book does not list and which an
/// `MT` write REFUSES whole, so DCS goes out as `0` and arrives through `CT03`.
pub(crate) fn mt_set(slot: usize, m: &Ft891Memory) -> String {
    format!(
        "MT{:03}{:09}{}{:04}{}0{}0{}00{}{}{};",
        slot + 1,
        m.freq_hz,
        m.clar_dir,
        m.clar_hz,
        if m.clar_on { '1' } else { '0' },
        m.mode,
        if m.tone_mode == '3' { '0' } else { m.tone_mode },
        m.shift,
        if m.tag_on { '1' } else { '0' },
        pad_tag(&m.tag),
    )
}

/// The tag as the radio stores it. Measured on memory 099 (`ladder/h-tag-charset.txt`):
/// lower case and punctuation (`abc Def/.-+#`, `K2QH_10M*=@`) are taken and read
/// back exactly — unlike the keyer memories, which store upper case. Only the
/// `;` terminator cannot appear inside a command.
pub(crate) fn pad_tag(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { '?' })
        .filter(|&c| c != ';')
        .take(TAG_LEN)
        .collect();
    format!("{clean:<TAG_LEN$}")
}

pub(crate) fn mode_text(mode: char) -> &'static str {
    match mode {
        '1' => "LSB",
        '2' => "USB",
        '3' => "CW",
        '4' => "FM",
        '5' => "AM",
        '6' => "RTTY-LSB",
        '7' => "CW-R",
        '8' => "DATA-LSB",
        '9' => "RTTY-USB",
        'B' => "NFM",
        'C' => "DATA-USB",
        'D' => "AM-N",
        _ => "?",
    }
}

/// The radio's memory as a library channel — what a backup shows and what an
/// unchanged slot re-encodes from. Modes the library has no name for (RTTY,
/// DATA, CW-R, AM-N) come back as their nearest library mode; an unchanged slot
/// keeps the radio's own code through [`encode_channel`]'s base.
pub(crate) fn decode_channel(m: &Ft891Memory, band_offset_mhz: Option<f64>) -> Channel {
    let rx = m.freq_hz as f64 / 1e6;
    let mode = match m.mode {
        '1' | '6' | '8' => "LSB",
        '2' | '9' | 'C' => "USB",
        '3' | '7' => "CW",
        '4' => "FM",
        'B' => "NFM",
        _ => "AM",
    };
    let off = band_offset_mhz.unwrap_or(0.0);
    let (duplex, tx) = match m.shift {
        '1' => (Some("+".to_string()), rx + off),
        '2' => (Some("-".to_string()), rx - off),
        _ => (None, rx),
    };
    let tone_hz = CTCSS.get(m.tone.ctcss_idx as usize).copied();
    let (tone_mode, up, down, dcs) = match (m.tone_mode, m.tone.ct) {
        (_, '3') => (
            Some("DTCS"),
            None,
            None,
            DCS.get(m.tone.dcs_idx as usize).map(|c| format!("{c:03}")),
        ),
        ('2', _) => (Some("Tone"), tone_hz, None, None),
        ('1', _) => (Some("TSQL"), tone_hz, tone_hz, None),
        _ => (None, None, None, None),
    };
    Channel {
        rx_freq: rx,
        tx_freq: Some(tx),
        offset: duplex.as_ref().map(|_| off),
        duplex,
        mode: Some(mode.into()),
        tone_mode: tone_mode.map(Into::into),
        ctcss_uplink: up,
        ctcss_downlink: down,
        dcs_code: dcs,
        dcs_polarity: "NN".into(),
        cross_mode: "Tone->Tone".into(),
        ..Default::default()
    }
}

fn ctcss_index(hz: f64) -> Option<u8> {
    CTCSS.iter().position(|t| (t - hz).abs() < 0.05).map(|i| i as u8)
}

fn dcs_index(code: &str) -> Option<u8> {
    let n: u16 = code
        .trim()
        .trim_start_matches(['D', 'd'])
        .trim_end_matches(['N', 'n', 'I', 'i'])
        .parse()
        .ok()?;
    DCS.iter().position(|&c| c == n).map(|i| i as u8)
}

/// Which per-band offset menu governs `rx_hz`, as (menu, label).
pub(crate) fn offset_menu(rx_hz: u32) -> Option<(&'static str, &'static str)> {
    match rx_hz {
        28_000_000..=29_999_999 => Some(("0904", "09-04 RPT SHIFT 28MHz")),
        50_000_000..=54_999_999 => Some(("0905", "09-05 RPT SHIFT 50MHz")),
        _ => None,
    }
}

/// The radio-wide menus a memory depends on, from the backup it is built on.
/// The FT-891 holds ONE repeater offset per band (09-04 / 09-05, in kHz) and ONE
/// DCS polarity (09-06) for every memory, so a channel is checked against them.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RadioMenus {
    pub offset_28_mhz: Option<f64>,
    pub offset_50_mhz: Option<f64>,
    /// 09-06: 0 Tn-Rn, 1 Tn-Riv, 2 Tiv-Rn, 3 Tiv-Riv.
    pub dcs_polarity: Option<char>,
}

impl RadioMenus {
    pub(crate) fn band_offset_mhz(&self, rx_hz: u32) -> Option<f64> {
        match offset_menu(rx_hz)?.0 {
            "0904" => self.offset_28_mhz,
            _ => self.offset_50_mhz,
        }
    }
}

/// The library's `dcs_polarity` ("NN", "NR", "RN", "RR" — TX then RX) as the
/// radio's 09-06 code.
fn polarity_code(p: &str) -> Option<char> {
    match p.trim().to_ascii_uppercase().as_str() {
        "" | "NN" => Some('0'),
        "NR" => Some('1'),
        "RN" => Some('2'),
        "RR" => Some('3'),
        _ => None,
    }
}

fn polarity_name(code: char) -> &'static str {
    match code {
        '0' => "Tn-Rn",
        '1' => "Tn-Riv",
        '2' => "Tiv-Rn",
        _ => "Tiv-Riv",
    }
}

/// A DCS tone value for `code`, checked against the radio's single polarity.
fn dcs_tone(c: &Channel, code: &str, menus: &RadioMenus, base: ToneValue) -> Result<ToneValue, String> {
    let i = dcs_index(code).ok_or_else(|| format!("DCS {code} is not one of the radio's 104 codes"))?;
    let want = polarity_code(&c.dcs_polarity)
        .ok_or_else(|| format!("DCS polarity {:?} is not one this radio has", c.dcs_polarity))?;
    match menus.dcs_polarity {
        Some(have) if have == want => {}
        Some(have) => {
            return Err(format!(
                "needs DCS polarity {}, but the radio has one polarity for every memory \
                 (09-06 DCS POLARITY = {})",
                polarity_name(want),
                polarity_name(have)
            ))
        }
        None if want == '0' => {}
        None => return Err("needs a reversed DCS polarity, and the backup did not carry 09-06".into()),
    }
    Ok(ToneValue { ct: '3', dcs_idx: i, ..base })
}

/// Encode a library channel into a memory.
///
/// `base` is what the slot held: fields the library cannot express (clarifier,
/// the radio's own mode code when the library mode still agrees with it, tag
/// display) are kept from it, so a channel read off the radio writes back
/// unchanged. `menus` are the radio-wide 09-04/09-05/09-06 from the same
/// backup: a channel whose offset or DCS polarity differs from the radio's one
/// setting cannot be held, and is refused (the caller skips it) rather than
/// written with the wrong one.
pub(crate) fn encode_channel(
    c: &Channel,
    name: &str,
    base: Option<&Ft891Memory>,
    menus: &RadioMenus,
) -> Result<Ft891Memory, String> {
    let rx_hz = (c.rx_freq * 1e6).round();
    if !(30_000.0..=56_000_000.0).contains(&rx_hz) {
        return Err(format!("{:.5} MHz is outside the radio's 0.03-56 MHz coverage", c.rx_freq));
    }
    let rx_hz = rx_hz as u32;

    let want = c.mode.as_deref().unwrap_or("FM").to_ascii_uppercase();
    let mode = match want.as_str() {
        "LSB" => '1',
        "USB" => '2',
        "CW" => '3',
        "FM" => '4',
        "AM" => '5',
        "NFM" => 'B',
        other => return Err(format!("mode {other} has no memory mode on this radio")),
    };
    // Keep the radio's own variant (CW-R, RTTY, DATA, AM-N) when the library
    // mode is still what it decodes to — the library simply has no name for it.
    // Only for this same channel: another one's DATA is not this one's.
    let own = base.filter(|b| b.holds(rx_hz, &want));
    let mode = own.map_or(mode, |b| b.mode);

    let tx_hz = (export::tx_frequency(c) * 1e6).round() as i64;
    let dir = match c.duplex.as_deref() {
        Some("split") => {
            return Err("split TX has no place in an FT-891 memory (MT carries one frequency)".into())
        }
        Some("+") => Some('1'),
        Some("-") => Some('2'),
        _ if tx_hz > rx_hz as i64 => Some('1'),
        _ if tx_hz < rx_hz as i64 => Some('2'),
        _ => None,
    };
    let shift = match (dir, offset_menu(rx_hz)) {
        (None, _) => '0',
        // A shift on a band with no offset menu: only the radio itself can have
        // set one (from its front panel). Keep it when the slot already held this
        // channel with that shift — a read-back channel decodes with no offset
        // there, and writing it as simplex would quietly drop the shift.
        (Some(d), None) => match base {
            Some(b) if b.shift == d && b.freq_hz == rx_hz => d,
            _ => {
                return Err(format!(
                    "a repeater shift at {:.4} MHz has no offset menu on this radio (only 10 m and \
                     6 m do)",
                    c.rx_freq
                ))
            }
        },
        (Some(d), Some((_, label))) => {
            let need = (tx_hz - rx_hz as i64).unsigned_abs() as f64 / 1e6;
            match menus.band_offset_mhz(rx_hz) {
                // "+" with no offset at all is not a repeater channel: simplex.
                _ if need == 0.0 => '0',
                Some(have) if (have - need).abs() < 0.0005 => d,
                Some(have) => {
                    return Err(format!(
                        "needs a {need:.3} MHz offset, but the radio has one offset for the whole \
                         band ({label} = {have:.3} MHz)"
                    ))
                }
                None => return Err(format!("needs {label}, which the backup did not carry")),
            }
        }
    };

    let base_tone = base.map(|b| b.tone).unwrap_or(ToneValue::NONE);
    let (tone_mode, tone) = match c.tone_mode.as_deref() {
        None | Some("") | Some("off") | Some("None") => ('0', ToneValue { ct: '0', ..base_tone }),
        Some("Tone") => {
            let hz = c.ctcss_uplink.ok_or("Tone mode with no uplink tone")?;
            let i = ctcss_index(hz).ok_or_else(|| format!("{hz:.1} Hz is not one of the radio's 50 tones"))?;
            ('2', ToneValue { ct: '2', ctcss_idx: i, ..base_tone })
        }
        Some("Cross") => {
            // No cross mode on this radio: keep the TX half, drop the RX half
            // (the project's rule for radios without Cross). `cross_mode` is
            // "<tx>-><rx>", each Tone, DTCS or empty.
            let tx_half = c.cross_mode.split("->").next().unwrap_or("").trim();
            match tx_half {
                "Tone" => {
                    let hz = c.ctcss_uplink.ok_or("Cross mode with a Tone TX half but no uplink tone")?;
                    let i = ctcss_index(hz)
                        .ok_or_else(|| format!("{hz:.1} Hz is not one of the radio's 50 tones"))?;
                    ('2', ToneValue { ct: '2', ctcss_idx: i, ..base_tone })
                }
                "DTCS" => {
                    let code = c.dcs_code.as_deref().ok_or("Cross mode with a DTCS TX half but no code")?;
                    ('3', dcs_tone(c, code, menus, base_tone)?)
                }
                "" => ('0', ToneValue { ct: '0', ..base_tone }),
                other => return Err(format!("cross mode {other:?} has no FT-891 form")),
            }
        }
        Some("TSQL") => {
            let hz = c.ctcss_downlink.or(c.ctcss_uplink).ok_or("TSQL with no tone")?;
            let i = ctcss_index(hz).ok_or_else(|| format!("{hz:.1} Hz is not one of the radio's 50 tones"))?;
            ('1', ToneValue { ct: '1', ctcss_idx: i, ..base_tone })
        }
        Some("DTCS") => {
            let code = c.dcs_code.as_deref().ok_or("DTCS with no code")?;
            // A memory holds DCS: it reads back P8 = 3 (ladder rung D3).
            ('3', dcs_tone(c, code, menus, base_tone)?)
        }
        Some(other) => return Err(format!("tone mode {other} has no FT-891 form")),
    };

    let tag = pad_tag(name);
    let tag_on = if name.trim().is_empty() {
        false
    } else {
        // The operator's choice of tag-or-frequency display survives a rewrite.
        own.map(|b| b.tag_on).unwrap_or(true)
    };

    // The slot's own options stay with it while it holds this same channel. A
    // different channel gets none: the MT write resets them to the radio's
    // defaults, rather than handing it the last tenant's attenuator.
    let opts = own.map(|b| b.opts.for_mode(mode)).unwrap_or_default();

    Ok(Ft891Memory {
        freq_hz: rx_hz,
        clar_dir: own.map(|b| b.clar_dir).unwrap_or('+'),
        clar_hz: own.map(|b| b.clar_hz).unwrap_or(0),
        clar_on: own.map(|b| b.clar_on).unwrap_or(false),
        mode,
        tone_mode,
        shift,
        tag_on,
        tag,
        tone,
        opts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_book_tables_have_the_books_lengths_and_endpoints() {
        assert_eq!((CTCSS[0], CTCSS[23], CTCSS[49]), (67.0, 146.2, 254.1));
        assert_eq!((DCS[0], DCS[103]), (23, 754));
        let mut d = DCS.to_vec();
        d.sort_unstable();
        d.dedup();
        assert_eq!(d.len(), 104, "a duplicated DCS code");
    }

    #[test]
    fn an_mt_answer_parses_field_for_field_and_rewrites_as_a_set() {
        // Tim's memory 029, as the radio answered with 016 selected.
        let a = "MT016029620000+0000004220021K2QH 10M    ;";
        let m = parse_mt(a).unwrap();
        assert_eq!(m.freq_hz, 29_620_000);
        assert_eq!((m.mode, m.tone_mode, m.shift, m.tag_on), ('4', '2', '2', true));
        assert_eq!(m.tag, "K2QH 10M    ");
        // The set form: the asked-for channel, the book's fixed P7 = 0.
        assert_eq!(mt_set(28, &m), "MT029029620000+0000004020021K2QH 10M    ;");
    }

    #[test]
    fn a_tone_channel_round_trips_through_the_library() {
        let mut m = parse_mt("MT016029620000+0000004220021K2QH 10M    ;").unwrap();
        m.tone = ToneValue { ct: '2', ctcss_idx: 23, dcs_idx: 0 };
        let c = decode_channel(&m, Some(0.1));
        assert_eq!((c.tone_mode.as_deref(), c.ctcss_uplink), (Some("Tone"), Some(146.2)));
        assert!((c.tx_freq.unwrap() - 29.52).abs() < 1e-9);
        let menus = RadioMenus { offset_28_mhz: Some(0.1), ..Default::default() };
        let back = encode_channel(&c, m.tag.trim_end(), Some(&m), &menus).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn an_offset_the_band_menu_cannot_hold_is_refused() {
        let c = Channel {
            rx_freq: 29.62,
            tx_freq: Some(29.12),
            duplex: Some("-".into()),
            mode: Some("FM".into()),
            ..Default::default()
        };
        let menus = RadioMenus { offset_28_mhz: Some(0.1), ..Default::default() };
        let e = encode_channel(&c, "X", None, &menus).unwrap_err();
        assert!(e.contains("09-04") && e.contains("0.500"), "{e}");
        let c40 = Channel { rx_freq: 7.2, tx_freq: Some(7.3), duplex: Some("+".into()), ..c.clone() };
        assert!(encode_channel(&c40, "X", None, &menus).unwrap_err().contains("only 10 m and 6 m"));
        let c2m = Channel { rx_freq: 146.52, tx_freq: Some(146.52), duplex: None, ..c };
        let none = RadioMenus::default();
        assert!(encode_channel(&c2m, "X", None, &none).unwrap_err().contains("0.03-56"));
    }

    fn fm(rx: f64) -> Channel {
        Channel {
            rx_freq: rx,
            tx_freq: Some(rx),
            mode: Some("FM".into()),
            dcs_polarity: "NN".into(),
            cross_mode: "Tone->Tone".into(),
            ..Default::default()
        }
    }

    /// Review finding: Cross was read as Tone, so a DTCS TX half refused the
    /// whole codeplug. Now the TX half decides; the RX half is dropped.
    #[test]
    fn cross_keeps_its_tx_half() {
        let menus = RadioMenus { dcs_polarity: Some('0'), ..Default::default() };
        let dcs_up = Channel {
            tone_mode: Some("Cross".into()),
            cross_mode: "DTCS->Tone".into(),
            dcs_code: Some("023".into()),
            ctcss_downlink: Some(100.0),
            ..fm(29.6)
        };
        let m = encode_channel(&dcs_up, "X", None, &menus).unwrap();
        assert_eq!((m.tone_mode, m.tone.ct, m.tone.dcs_idx), ('3', '3', 0));
        let tone_up = Channel {
            tone_mode: Some("Cross".into()),
            cross_mode: "Tone->DTCS".into(),
            ctcss_uplink: Some(146.2),
            ..fm(29.6)
        };
        let m = encode_channel(&tone_up, "X", None, &menus).unwrap();
        assert_eq!((m.tone_mode, m.tone.ctcss_idx), ('2', 23));
        let rx_only = Channel { tone_mode: Some("Cross".into()), cross_mode: "->Tone".into(), ..fm(29.6) };
        assert_eq!(encode_channel(&rx_only, "X", None, &menus).unwrap().tone.ct, '0');
    }

    /// Review finding: the channel's DCS polarity was ignored; the radio has one.
    #[test]
    fn a_dcs_polarity_the_radio_is_not_set_to_is_refused() {
        let ch = |pol: &str| Channel {
            tone_mode: Some("DTCS".into()),
            dcs_code: Some("023".into()),
            dcs_polarity: pol.into(),
            ..fm(29.6)
        };
        let normal = RadioMenus { dcs_polarity: Some('0'), ..Default::default() };
        assert!(encode_channel(&ch("NN"), "X", None, &normal).is_ok());
        let e = encode_channel(&ch("NR"), "X", None, &normal).unwrap_err();
        assert!(e.contains("Tn-Riv") && e.contains("09-06"), "{e}");
        let rev = RadioMenus { dcs_polarity: Some('1'), ..Default::default() };
        assert!(encode_channel(&ch("NR"), "X", None, &rev).is_ok());
    }

    /// Review finding: a front-panel shift on a band with no offset menu was
    /// rewritten as simplex when the radio's own channel went back unchanged.
    #[test]
    fn a_shift_set_on_the_radio_survives_a_write_back() {
        let mut m = parse_mt("MT016014300000+0000004000020FM SHIFT    ;").unwrap();
        m.tone = ToneValue::NONE;
        let none = RadioMenus::default();
        let c = decode_channel(&m, none.band_offset_mhz(m.freq_hz));
        assert_eq!(encode_channel(&c, m.tag.trim_end(), Some(&m), &none).unwrap(), m);
        // A NEW channel asking for that shift still cannot be held.
        assert!(encode_channel(&c, "NEW", None, &none).unwrap_err().contains("only 10 m and 6 m"));
    }

    #[test]
    fn a_tag_is_twelve_characters_and_never_carries_the_terminator() {
        assert_eq!(pad_tag("ABC;DEF"), "ABCDEF      ");
        assert_eq!(pad_tag("A VERY LONG NAME"), "A VERY LONG ");
    }
}
