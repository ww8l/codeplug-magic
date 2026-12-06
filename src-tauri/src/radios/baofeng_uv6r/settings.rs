//! Baofeng UV-6R non-channel settings: read out of, and written into, the
//! clone image.
//!
//! The table in `settings_table.rs` and the form schema come from one run of
//! `scripts/baofeng_uv6r/gen_settings.py` over CHIRP's own `get_settings()`,
//! corrected by Baofeng's programmer (UV6R.exe 1.10). The encoder follows
//! CHIRP's `set_settings` and its apply callbacks byte for byte (the oracle
//! proves it); where it departs, it says so:
//!
//! - a DTMF code (PTT-ID, ANI) is digits and `*` only, `*` stored as 0x0E as
//!   Baofeng's programmer both writes and reads it. CHIRP stores `*` as 0x0B
//!   (its `DTMF_CHARS`). For A-D and `#` the programmer disagrees with itself
//!   — it writes them 0x0A-0x0D and 0x0F, then reads those back as "10"-"13"
//!   and "15" — and with CHIRP (A = 0x0D, # = 0x0C); with no radio to settle
//!   it, they are not offered, and a stored code holding one reads blank;
//! - Tone Burst is the whole byte at 0x0E2A: the programmer writes 2100 Hz as
//!   4, which CHIRP's two-bit field cannot hold;
//! - the programmer's lists and ranges where they differ from CHIRP's (VOX,
//!   ABR, squelch, PTT-ID delay, DTMF speed, labels) — same bytes;
//! - BCL (VFO), the four VFO tones and the DTMF group code are the
//!   programmer's settings, not CHIRP's;
//! - a VFO frequency must lie inside the image's VHF or UHF limits (the
//!   programmer refuses anything else; CHIRP also lets anything below 99 MHz
//!   through), and it sets the VFO's band bit to that band — the programmer
//!   refuses a frequency outside the band its VFO is set to, so the two go
//!   together. A VFO offset is at most 69.990 MHz (the manual's menu 26);
//! - a blank text field (DTMF code, power-on message, frequency) leaves the
//!   radio's bytes alone. CHIRP clears them; a blank field here is "not set",
//!   not a value (the UV-5R family's rule);
//! - a value that reads back as what the image already holds is not rewritten,
//!   so a profile read off a radio re-encodes to that radio's own bytes;
//! - a stored value CHIRP replaces with a default on reading (a VOX of 11, an
//!   ABR over 5 …) is read as what is stored when the form can show it, and as
//!   blank when it cannot — never as CHIRP's default.
//!
//! The write is a patch: a key the profile does not carry stays as read.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::radios::baofeng_uv5r::UV5R_DTCS;
use crate::radios::driver::{SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter};

use super::settings_table::{Field, Kind, FIELDS};
use super::{backup_filename, check_model, download, ident_radio, open_port, write_changed, BaofengUv6r};

/// A DTMF cell's digit: 0-9 as themselves, `*` as 0x0E — what Baofeng's
/// programmer writes and reads back alike (measured: `80808` was written
/// `08 00 08 00 08`; `*` as 0x0E, and 0x0E read back as `*`).
fn dtmf_char(b: u8) -> Option<char> {
    match b {
        0..=9 => Some(char::from(b'0' + b)),
        0x0E => Some('*'),
        _ => None,
    }
}

fn dtmf_cell(c: char) -> Option<u8> {
    match c {
        '0'..='9' => Some(c as u8 - b'0'),
        '*' => Some(0x0E),
        _ => None,
    }
}
/// The manual's menu 26 (OFFSET): 00.000-69.990 MHz.
const MAX_OFFSET_HZ: u64 = 69_990_000;
/// Where each VFO's band bit sits (CHIRP's `vfo.band`, bit 0; measured: VHF 0,
/// UHF 1), by the key of its frequency.
const BAND_BIT: [(&str, usize); 2] = [("vfo.a.freq", 0x0F1A), ("vfo.b.freq", 0x0F3A)];

impl SettingsReader for BaofengUv6r {
    /// One session: the image read doubles as the backup.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p)?;
        let image = download(&mut *p, &ident)?;
        let settings = decode_settings_from_image(&image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for BaofengUv6r {
    /// The profile's settings alone, channels untouched: download and back up,
    /// apply, write the 0x10 blocks that changed, read back and compare.
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &std::path::Path,
    ) -> Result<SettingsWriteReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = backup_dir.join(backup_filename("presettings", "", &stamp));
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p)?;
        let base = download(&mut *p, &ident)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;
        check_model(&base, "radio")?;

        let mut image = base.clone();
        let settings_json =
            serde_json::to_string(settings).map_err(|e| format!("invalid profile settings: {e}"))?;
        let (fields_written, refused) = apply_profile_settings_noting(&mut image, schema_json, &settings_json)?;
        let restore_hint = |e: String| {
            crate::radios::driver::with_restore_hint(
                e,
                &backup_path,
                "Restore it with \"Restore backup…\" in the Program dialog and pick that file.",
            )
        };
        let (verified, note) = write_changed(&mut *p, &base, &image, restore_hint)?;
        let note = match (note, not_written(&refused)) {
            (Some(a), Some(b)) => Some(format!("{a} {b}")),
            (a, b) => a.or(b),
        };
        Ok(SettingsWriteReport {
            fields_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            expected_path: None,
            windows_written: Vec::new(),
        })
    }
}

/// The refusals as one sentence for a report; `None` when there are none.
pub(crate) fn not_written(refused: &[String]) -> Option<String> {
    (!refused.is_empty()).then(|| format!("Not written: {}.", refused.join("; ")))
}

fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

/// The schema's fields that are not section headers.
struct SchemaField {
    key: String,
    label: String,
    /// `select`, `boolean`, `integer` or `text`.
    ty: String,
    options: Vec<String>,
    min: Option<i64>,
    max: Option<i64>,
}

fn parse_schema(schema_json: &str) -> Result<Vec<SchemaField>, String> {
    let schema: Value =
        serde_json::from_str(schema_json).map_err(|e| format!("invalid settings schema: {e}"))?;
    let arr = schema.as_array().ok_or("settings schema is not a list")?;
    Ok(arr
        .iter()
        .filter(|f| f.get("type").and_then(Value::as_str) != Some("section"))
        .filter_map(|f| {
            let key = f.get("key")?.as_str()?.to_string();
            let ty = f.get("type")?.as_str()?.to_string();
            let label = f.get("label").and_then(Value::as_str).unwrap_or(&key).to_string();
            let options = f
                .get("options")
                .and_then(Value::as_array)
                .map(|o| o.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let min = f.get("min").and_then(Value::as_i64);
            let max = f.get("max").and_then(Value::as_i64);
            Some(SchemaField { key, label, ty, options, min, max })
        })
        .collect())
}

// ============================================================
// Decode
// ============================================================

/// Every schema field read out of an image. A stored value the form cannot
/// show comes back `null` (blank in the form), never a guess.
pub(crate) fn decode_settings_from_image(image: &[u8], schema_json: &str) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for sf in parse_schema(schema_json)? {
        let Some(f) = field(&sf.key) else { continue };
        out.insert(sf.key.clone(), read_value(image, f, &sf));
    }
    Ok(Value::Object(out))
}

fn read_value(image: &[u8], f: &Field, sf: &SchemaField) -> Value {
    let raw = &image[f.at..f.at + f.len];
    let number = |n: i64| -> Value {
        let in_range = sf.min.is_none_or(|lo| n >= lo) && sf.max.is_none_or(|hi| n <= hi);
        if in_range {
            json!(n)
        } else {
            Value::Null
        }
    };
    let typed = |n: usize| -> Value {
        match sf.ty.as_str() {
            "boolean" => json!(n != 0),
            "integer" => number(n as i64),
            _ => sf.options.get(n).map_or(Value::Null, |o| json!(o)),
        }
    };
    match f.kind {
        Kind::Index => typed(raw[0] as usize),
        Kind::IndexFrom { first } => raw[0].checked_sub(first).map_or(Value::Null, |n| typed(n as usize)),
        Kind::Bits { shift, width } => typed(((raw[0] >> shift) & mask(width)) as usize),
        Kind::VfoFreq => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 10))),
        Kind::VfoOffset => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 1000))),
        Kind::VfoTone => tone_label(u16::from_le_bytes([raw[0], raw[1]]))
            .filter(|t| sf.options.contains(t))
            .map_or(Value::Null, |t| json!(t)),
        Kind::Dtmf { max } => {
            // Every cell that is not 0xFF is a digit; a code holding anything
            // else is unreadable, not guessed.
            let mut code = String::new();
            for &b in raw.iter().filter(|&&b| b != 0xFF) {
                match dtmf_char(b) {
                    Some(c) => code.push(c),
                    None => return Value::Null,
                }
            }
            if code.chars().count() > max {
                Value::Null
            } else {
                json!(code)
            }
        }
        Kind::FmPreset => fm_preset_tenths(raw).map_or(Value::Null, |t| {
            json!(format!("{}.{}", t / 10, t % 10))
        }),
        Kind::Bbcd2 => bcd(raw).map_or(Value::Null, |n| number(n as i64)),
        Kind::Text => json!(raw
            .iter()
            .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' })
            .collect::<String>()
            .trim_end()
            .to_string()),
    }
}

fn mask(width: u8) -> u8 {
    ((1u16 << width) - 1) as u8
}

/// A VFO tone as the form names it: "Off", "88.5", "D023N", "D754I". `None`
/// for a value that is none of these (0xFFFF included: unset, not "Off").
fn tone_label(v: u16) -> Option<String> {
    let dcs = |i: u16| UV5R_DTCS.get(usize::from(i).checked_sub(1)?).copied();
    match v {
        0 => Some("Off".into()),
        0x258..=0xFFFE => Some(format!("{}.{}", v / 10, v % 10)),
        1..=0x69 => dcs(v).map(|c| format!("D{c:03}N")),
        0x6A..=0xD2 => dcs(v - 0x69).map(|c| format!("D{c:03}I")),
        _ => None,
    }
}

/// The stored value of a form tone label; `None` if it is not one.
fn tone_value(label: &str) -> Option<u16> {
    if label == "Off" {
        return Some(0);
    }
    if let Some(d) = label.strip_prefix('D') {
        let (code, inv) = match d.strip_suffix('N') {
            Some(c) => (c, false),
            None => (d.strip_suffix('I')?, true),
        };
        let code: u16 = code.parse().ok()?;
        let i = UV5R_DTCS.iter().position(|&c| c == code)? as u16 + 1;
        return Some(if inv { i + 0x69 } else { i });
    }
    let (whole, frac) = label.split_once('.')?;
    let t = whole.parse::<u16>().ok()? * 10 + frac.parse::<u16>().ok().filter(|&f| f < 10 && frac.len() == 1)?;
    (t >= 0x258).then_some(t)
}

/// Bytes holding one decimal digit each, as a number; `None` if one is not
/// (CHIRP's `bcd_decode_freq` raises there).
fn digits(raw: &[u8]) -> Option<u64> {
    raw.iter().try_fold(0u64, |n, &d| (d <= 9).then(|| n * 10 + u64::from(d)))
}

/// Big-endian packed BCD (CHIRP `bbcd`).
fn bcd(raw: &[u8]) -> Option<u32> {
    raw.iter().try_fold(0u32, |n, &b| {
        let (hi, lo) = (b >> 4, b & 0x0F);
        (hi <= 9 && lo <= 9).then(|| n * 100 + u32::from(hi) * 10 + u32::from(lo))
    })
}

/// The FM preset in tenths of a MHz. CHIRP: a stored value up to 430 is the
/// preset less 65 MHz, 650-1080 is the preset itself; anything else CHIRP
/// shows as 76.0, and here as blank.
fn fm_preset_tenths(raw: &[u8]) -> Option<u32> {
    let n = u32::from(u16::from_be_bytes([raw[0], raw[1]]));
    match n {
        0..=430 => Some(n + 650),
        650..=1080 => Some(n),
        _ => None,
    }
}

/// CHIRP's `format_freq`: MHz with six decimals.
fn format_hz(hz: u64) -> String {
    format!("{}.{:06}", hz / 1_000_000, hz % 1_000_000)
}

/// CHIRP's `parse_freq`: "146.52" or "146.520000" to Hz. Blank is `None`
/// here (CHIRP reads it as 0 Hz).
fn parse_hz(s: &str) -> Option<u64> {
    let s = s.trim().trim_end_matches(" MHz");
    if s.is_empty() {
        return None;
    }
    let (mhz, frac) = s.split_once('.').unwrap_or((s, ""));
    if frac.len() > 6 || !frac.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mhz: u64 = if mhz.is_empty() { 0 } else { mhz.parse().ok()? };
    let frac: u64 = if frac.is_empty() { 0 } else { format!("{frac:0<6}").parse().ok()? };
    Some(mhz * 1_000_000 + frac)
}

/// "101.1" (65-108 MHz, at most one decimal) as tenths of a MHz.
fn parse_tenths(s: &str) -> Option<u32> {
    let s = s.trim();
    let (whole, frac) = s.split_once('.').unwrap_or((s, ""));
    if frac.len() > 1 || !whole.chars().all(|c| c.is_ascii_digit()) || whole.is_empty() {
        return None;
    }
    let frac: u32 = if frac.is_empty() { 0 } else { frac.parse().ok()? };
    let t = whole.parse::<u32>().ok()? * 10 + frac;
    (650..=1080).contains(&t).then_some(t)
}

// ============================================================
// Encode
// ============================================================

/// The image's VHF and UHF limits in Hz, `[lower, upper)` each (CHIRP's
/// `my_validate`, and the programmer's "136-173.99750"); `None` if one is not
/// BCD.
fn image_bands(image: &[u8]) -> Option<[(u64, u64); 2]> {
    let band = |b: &str| -> Option<(u64, u64)> {
        let lo = field(&format!("limits.{b}.lower"))?;
        let hi = field(&format!("limits.{b}.upper"))?;
        let lo = bcd(&image[lo.at..lo.at + 2])?;
        let hi = bcd(&image[hi.at..hi.at + 2])?;
        Some((u64::from(lo) * 1_000_000, u64::from(hi) * 1_000_000))
    };
    Some([band("vhf")?, band("uhf")?])
}

/// Apply the profile's values to `image`. Returns how many of the profile's
/// fields this encoder placed (written, or already as asked).
#[cfg(test)]
pub(crate) fn apply_profile_settings(
    image: &mut [u8],
    schema_json: &str,
    settings_json: &str,
) -> Result<usize, String> {
    apply_profile_settings_noting(image, schema_json, settings_json).map(|(n, _)| n)
}

/// [`apply_profile_settings`], with one note per value it did not write, each
/// naming the field and why — for the report, so nothing is dropped silently.
///
/// Band limits go first, then everything else, VFO frequencies last, so a
/// frequency is judged against the limits the radio will hold. New limits are
/// kept only if each band's lower edge is below its upper and both VFOs'
/// frequencies (the profile's, else the radio's) still lie inside them;
/// otherwise the radio's own limits stay (Baofeng's programmer refuses a VFO
/// frequency outside its band).
pub(crate) fn apply_profile_settings_noting(
    image: &mut [u8],
    schema_json: &str,
    settings_json: &str,
) -> Result<(usize, Vec<String>), String> {
    let values: HashMap<String, Value> =
        serde_json::from_str(settings_json).map_err(|e| format!("invalid profile settings: {e}"))?;
    let fields: Vec<(SchemaField, &Field)> = parse_schema(schema_json)?
        .into_iter()
        .filter_map(|sf| field(&sf.key).map(|f| (sf, f)))
        .collect();
    let mut placed = 0;
    let mut notes = Vec::new();
    let place = |image: &mut [u8], sf: &SchemaField, f: &Field, placed: &mut usize, notes: &mut Vec<String>| {
        let Some(value) = values.get(&sf.key).filter(|v| !v.is_null()) else { return };
        if read_value(image, f, sf) == *value || put(image, f, sf, value) {
            *placed += 1;
        } else {
            notes.push(refusal(sf, f, value));
        }
    };

    // 1. Band limits, kept only if they make sense with the VFOs.
    let limits: Vec<_> = fields.iter().filter(|(_, f)| matches!(f.kind, Kind::Bbcd2)).collect();
    let before = image.to_vec();
    let placed_before = placed;
    let notes_before = notes.len();
    for (sf, f) in &limits {
        place(image, sf, f, &mut placed, &mut notes);
    }
    if let Some(why) = limits_problem(image, &values) {
        for (_, f) in &limits {
            image[f.at..f.at + f.len].copy_from_slice(&before[f.at..f.at + f.len]);
        }
        placed = placed_before;
        notes.truncate(notes_before);
        notes.push(format!("the band limits ({why}; the radio keeps its own)"));
    }

    // 2. Everything else, VFO frequencies last.
    let mut rest: Vec<_> = fields.iter().filter(|(_, f)| !matches!(f.kind, Kind::Bbcd2)).collect();
    rest.sort_by_key(|(_, f)| matches!(f.kind, Kind::VfoFreq));
    for (sf, f) in rest {
        place(image, sf, f, &mut placed, &mut notes);
    }
    Ok((placed, notes))
}

/// Why the limits now in `image` cannot stand, if they cannot: a band whose
/// lower edge is not below its upper, or a VFO frequency — the profile's if it
/// sets one, else the radio's — that no band holds.
fn limits_problem(image: &[u8], values: &HashMap<String, Value>) -> Option<String> {
    let Some(bands) = image_bands(image) else { return Some("not readable".into()) };
    for (name, (lo, hi)) in ["VHF", "UHF"].iter().zip(bands) {
        if lo >= hi {
            return Some(format!("{name} lower {} MHz is not below upper {} MHz", lo / 1_000_000, hi / 1_000_000));
        }
    }
    for (key, _) in BAND_BIT {
        let f = field(key)?;
        let hz = match values.get(key).and_then(Value::as_str).and_then(parse_hz) {
            Some(hz) => hz,
            None => match digits(&image[f.at..f.at + f.len]) {
                Some(n) => n * 10,
                None => continue,
            },
        };
        if !bands.iter().any(|&(lo, hi)| hz >= lo && hz < hi) {
            let vfo = if key.contains(".a.") { "VFO A" } else { "VFO B" };
            return Some(format!("{vfo}'s {} MHz would fall outside them", format_hz(hz)));
        }
    }
    None
}

/// One note for a value [`put`] would not write.
fn refusal(sf: &SchemaField, f: &Field, value: &Value) -> String {
    let shown = value.as_str().map_or_else(|| value.to_string(), |s| format!("\"{s}\""));
    let why = match f.kind {
        Kind::Dtmf { max } => format!("a code is 0-9 and * only, at most {max}"),
        Kind::VfoFreq => "not inside the radio's VHF or UHF limits".into(),
        Kind::VfoOffset => "at most 69.990 MHz".into(),
        Kind::FmPreset => "65.0-108.0 MHz".into(),
        Kind::Text => format!("at most {} plain characters", f.len),
        _ => "not a value this radio takes".into(),
    };
    format!("{} {shown} ({why})", sf.label)
}

fn put(image: &mut [u8], f: &Field, sf: &SchemaField, value: &Value) -> bool {
    let at = f.at;
    // A select's index, a boolean as 0/1, or an integer inside the schema's range.
    let number = || -> Option<u64> {
        match sf.ty.as_str() {
            "boolean" => value.as_bool().map(u64::from),
            "integer" => value
                .as_i64()
                .filter(|&n| sf.min.is_none_or(|lo| n >= lo) && sf.max.is_none_or(|hi| n <= hi))
                .and_then(|n| u64::try_from(n).ok()),
            _ => value
                .as_str()
                .and_then(|s| sf.options.iter().position(|o| o == s))
                .map(|i| i as u64),
        }
    };
    match f.kind {
        Kind::Index => match number() {
            Some(n) if n <= 0xFF => {
                image[at] = n as u8;
                true
            }
            _ => false,
        },
        Kind::IndexFrom { first } => match number() {
            Some(n) if n + u64::from(first) <= 0xFF => {
                image[at] = n as u8 + first;
                true
            }
            _ => false,
        },
        Kind::Bits { shift, width } => match number() {
            Some(n) if n <= u64::from(mask(width)) => {
                let m = mask(width) << shift;
                image[at] = (image[at] & !m) | (((n as u8) << shift) & m);
                true
            }
            _ => false,
        },
        Kind::VfoTone => {
            let Some(v) = value.as_str().filter(|s| sf.options.iter().any(|o| o == s)).and_then(tone_value)
            else {
                return false;
            };
            image[at..at + 2].copy_from_slice(&v.to_le_bytes());
            true
        }
        Kind::Bbcd2 => {
            let Some(n) = value.as_u64() else { return false };
            let (Some(lo), Some(hi)) = (sf.min, sf.max) else { return false };
            if (n as i64) < lo || (n as i64) > hi {
                return false;
            }
            let n = n as u32;
            image[at] = ((((n / 1000) % 10) << 4) | ((n / 100) % 10)) as u8;
            image[at + 1] = ((((n / 10) % 10) << 4) | (n % 10)) as u8;
            true
        }
        Kind::VfoFreq => {
            let Some(hz) = value.as_str().and_then(parse_hz) else { return false };
            let Some(bands) = image_bands(image) else { return false };
            let Some(band) = bands.iter().position(|&(lo, hi)| hz >= lo && hz < hi) else {
                return false;
            };
            let Some(&(_, bit_at)) = BAND_BIT.iter().find(|(k, _)| *k == f.key) else { return false };
            if !put_digits(&mut image[at..at + 8], hz / 10) {
                return false;
            }
            image[bit_at] = (image[bit_at] & !1) | band as u8;
            true
        }
        Kind::VfoOffset => {
            let Some(hz) = value.as_str().and_then(parse_hz) else { return false };
            if hz > MAX_OFFSET_HZ {
                return false;
            }
            put_digits(&mut image[at..at + 6], hz / 1000)
        }
        Kind::FmPreset => {
            let Some(t) = value.as_str().and_then(parse_tenths) else { return false };
            // CHIRP `_set_fm_preset`: keep the form the stored value uses.
            let current = u16::from_be_bytes([image[at], image[at + 1]]);
            let stored = if current <= 430 { t - 650 } else { t } as u16;
            image[at..at + 2].copy_from_slice(&stored.to_be_bytes());
            true
        }
        Kind::Dtmf { max } => {
            let Some(code) = value.as_str().filter(|s| !s.trim().is_empty()) else {
                return false;
            };
            if code.chars().count() > max {
                return false;
            }
            // CHIRP pads with 0xFF, and so do the radio's own codes.
            let mut out = vec![0xFFu8; f.len];
            for (i, c) in code.chars().enumerate() {
                match dtmf_cell(c) {
                    Some(d) => out[i] = d,
                    None => return false,
                }
            }
            image[at..at + f.len].copy_from_slice(&out);
            true
        }
        Kind::Text => {
            // CHIRP's `RadioSettingValueString` pads with spaces, and so do the
            // radio's image and Baofeng's programmer.
            let Some(text) = value.as_str().filter(|s| !s.trim().is_empty()) else {
                return false;
            };
            if text.chars().count() > f.len || !text.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                return false;
            }
            let mut out = vec![b' '; f.len];
            out[..text.len()].copy_from_slice(text.as_bytes());
            image[at..at + f.len].copy_from_slice(&out);
            true
        }
    }
}

/// `n` as one decimal digit per byte, most significant first. `false` (and
/// nothing written) if it does not fit.
fn put_digits(cells: &mut [u8], mut n: u64) -> bool {
    let mut out = vec![0u8; cells.len()];
    for d in out.iter_mut().rev() {
        *d = (n % 10) as u8;
        n /= 10;
    }
    if n != 0 {
        return false;
    }
    cells.copy_from_slice(&out);
    true
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::radios::baofeng_uv6r::IMAGE_LEN;

    fn schema() -> &'static str {
        crate::seed::BAOFENG_UV6R_SCHEMA
    }

    /// CHIRP's test image, as the radio wrote it (never edited since).
    pub(crate) fn real_image() -> Vec<u8> {
        include_bytes!("testdata/uv6r-radio.img").to_vec()
    }

    fn apply(image: &mut [u8], json: &str) -> usize {
        apply_profile_settings(image, schema(), json).unwrap()
    }

    fn decode(image: &[u8]) -> Value {
        decode_settings_from_image(image, schema()).unwrap()
    }

    #[test]
    fn every_schema_key_is_in_the_table_and_every_table_key_on_the_form() {
        let keys: std::collections::HashSet<_> =
            parse_schema(schema()).unwrap().into_iter().map(|sf| sf.key).collect();
        for k in &keys {
            assert!(field(k).is_some(), "{k} has no table entry");
        }
        for f in FIELDS {
            assert!(keys.contains(f.key), "{} is not on the form", f.key);
        }
    }

    #[test]
    fn withheld_settings_are_not_on_the_form() {
        for sf in parse_schema(schema()).unwrap() {
            for p in ["squelch.", "firmware_msg.", "sixpoweron_msg."] {
                assert!(!sf.key.starts_with(p), "{} is withheld", sf.key);
            }
        }
    }

    #[test]
    fn decode_then_encode_is_a_no_op_on_the_radio_image() {
        let image = real_image();
        assert_eq!(image.len(), IMAGE_LEN);
        let decoded = decode(&image);
        let mut again = image.clone();
        apply_profile_settings(&mut again, schema(), &decoded.to_string()).unwrap();
        assert!(again == image, "re-encoding its own settings changed the image");
    }

    #[test]
    fn the_radio_image_decodes_as_baofengs_programmer_shows_it() {
        // UV6R.exe 1.10 reading this image (pass p00): TOT 180, squelch 7,
        // VOX 10, ABR 4, Chinese voice, VFO A 145.50 VHF, CHT 100…
        let d = decode(&real_image());
        assert_eq!(d["limits.vhf.lower"], json!(136));
        assert_eq!(d["limits.vhf.upper"], json!(174));
        assert_eq!(d["limits.uhf.lower"], json!(400));
        assert_eq!(d["limits.uhf.upper"], json!(520));
        assert_eq!(d["poweron_msg.line1"], json!("WELCOME"));
        assert_eq!(d["vfo.a.rxtone"], json!("Off"));
        assert_eq!(d["ani.code"], json!("80808"));
        assert_eq!(d["pttid/0.code"], json!("20202"));
        assert_eq!(d["ani.groupcode"], json!("2"), "the programmer shows the image's group code as 2");
        for k in ["vfo.b.freq", "settings.squelch", "pttlt", "ani.dtmfon", "settings.tcall"] {
            assert!(!d[k].is_null(), "{k} did not decode");
        }
    }

    fn noting(image: &mut [u8], json: &str) -> (usize, Vec<String>) {
        apply_profile_settings_noting(image, schema(), json).unwrap()
    }

    #[test]
    fn a_value_not_written_is_named_in_the_notes() {
        let mut image = real_image();
        let before = image.clone();
        let (n, notes) = noting(&mut image, r#"{"pttid/0.code": "12A", "ani.code": "123"}"#);
        assert_eq!(n, 1);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("Signal Code 1") && notes[0].contains("\"12A\"") && notes[0].contains("0-9 and *"));
        assert_eq!(&image[0x0B00..0x0B05], &before[0x0B00..0x0B05], "the radio keeps its code");
        assert_eq!(not_written(&notes).unwrap(), format!("Not written: {}.", notes[0]));
        assert!(not_written(&[]).is_none());
    }

    #[test]
    fn inverted_band_limits_are_not_written() {
        let mut image = real_image();
        let before = image.clone();
        let (n, notes) = noting(&mut image, r#"{"limits.vhf.lower": 170, "limits.vhf.upper": 140}"#);
        assert_eq!(n, 0);
        assert_eq!(image, before);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("VHF lower 170 MHz is not below upper 140 MHz"), "{}", notes[0]);
    }

    #[test]
    fn limits_that_would_strand_the_radios_vfo_are_not_written() {
        // Put VFO A at 173.5 MHz, then narrow VHF to 148 MHz without moving it.
        let mut image = real_image();
        assert_eq!(apply(&mut image, r#"{"vfo.a.freq": "173.500000"}"#), 1);
        let before = image.clone();
        let (n, notes) = noting(&mut image, r#"{"limits.vhf.upper": 148}"#);
        assert_eq!(n, 0);
        assert_eq!(image, before);
        assert!(notes[0].contains("VFO A's 173.500000 MHz would fall outside them"), "{}", notes[0]);
        // Moving the VFO in the same profile lets the limits stand.
        let (n, notes) = noting(&mut image, r#"{"limits.vhf.upper": 148, "vfo.a.freq": "146.520000"}"#);
        assert_eq!((n, notes.len()), (2, 0), "{notes:?}");
        assert_eq!(&image[0x1FC3..0x1FC5], &[0x01, 0x48]);
        assert_eq!(decode(&image)["vfo.a.freq"], json!("146.520000"));
    }

    #[test]
    fn dtmf_codes_are_digits_and_star_as_the_vendor_writes_and_reads_them() {
        // Measured: the programmer writes `*` as 0x0E and reads 0x0E as `*`.
        let mut image = real_image();
        assert_eq!(apply(&mut image, r#"{"pttid/0.code": "1*90", "pttid/1.code": "7"}"#), 2);
        assert_eq!(&image[0x0B00..0x0B05], &[1, 0x0E, 9, 0, 0xFF]);
        assert_eq!(&image[0x0B10..0x0B15], &[7, 0xFF, 0xFF, 0xFF, 0xFF], "padded, not left behind");
        assert_eq!(decode(&image)["pttid/0.code"], json!("1*90"));
        let before = image.clone();
        assert_eq!(apply(&mut image, r#"{"pttid/2.code": "123456"}"#), 0, "five digits at most");
        // The programmer writes A-D and # as 0A-0D and 0F, then reads them
        // back as numbers; CHIRP codes them otherwise. Not offered.
        for code in ["12A", "1#", "D", "12E"] {
            let json = format!(r#"{{"ani.code": "{code}"}}"#);
            assert_eq!(apply(&mut image, &json), 0, "{code}");
        }
        assert_eq!(image, before);
        // And a stored code holding one reads blank and is left alone.
        image[0x0B20..0x0B25].copy_from_slice(&[0x0A, 0x0B, 0x0E, 0x0F, 0x0C]);
        let d = decode(&image);
        assert!(d["pttid/2.code"].is_null());
        let mut again = image.clone();
        apply_profile_settings(&mut again, schema(), &d.to_string()).unwrap();
        assert_eq!(again, image);
    }

    #[test]
    fn tone_burst_2100_takes_the_whole_byte() {
        // Measured (pass p13): 2100 Hz is stored as 4.
        let mut image = real_image();
        assert_eq!(apply(&mut image, r#"{"settings.tcall": "2100 Hz"}"#), 1);
        assert_eq!(image[0x0E2A], 4);
        assert_eq!(decode(&image)["settings.tcall"], json!("2100 Hz"));
    }

    #[test]
    fn the_vendors_lists_store_where_the_vendor_stores_them() {
        // Measured: VOX "0" is 1 (the list is Off, 0..10), DTMF speed 100 ms
        // is 5 and 130 ms is 8 (the vendor's list starts at 80 = 3), group
        // code # is 10 and D is 14, BCL is 0x0E37 bit 0.
        let mut image = real_image();
        let n = apply(
            &mut image,
            r##"{"settings.vox": "0", "ani.dtmfon": "100 ms", "ani.dtmfoff": "130 ms",
                "ani.groupcode": "#", "settings.bcl": true, "settings.abr": "5 s"}"##,
        );
        assert_eq!(n, 6);
        assert_eq!(image[0x0E24] & 0x0F, 1);
        assert_eq!((image[0x0CB2], image[0x0CB3]), (5, 8));
        assert_eq!(image[0x0C8A], 10);
        assert_eq!(image[0x0E37] & 1, 1);
        assert_eq!(image[0x0E26] & 0x0F, 5);
        assert_eq!(apply(&mut image, r#"{"ani.groupcode": "D"}"#), 1);
        assert_eq!(image[0x0C8A], 14);
    }

    #[test]
    fn out_of_list_values_the_programmer_cannot_show_read_blank() {
        let mut image = real_image();
        image[0x0E26] = 7; // ABR 7: the programmer shows blank, CHIRP "7"
        image[0x0CB2] = 2; // 70 ms: below the programmer's 80
        image[0x0E34] = 40; // PTT delay 40: over the manual's 30
        let d = decode(&image);
        assert!(d["settings.abr"].is_null());
        assert!(d["ani.dtmfon"].is_null());
        assert!(d["pttlt"].is_null());
        // And reading them blank leaves their bytes alone on the way back.
        let mut again = image.clone();
        apply_profile_settings(&mut again, schema(), &d.to_string()).unwrap();
        assert_eq!(again, image);
    }

    #[test]
    fn vfo_tones_encode_as_the_programmer_writes_them() {
        // Measured (pass p10): VFO A RX 88.5 -> 75 03, TX D023N -> 01 00;
        // VFO B RX and TX D645I -> C7 00.
        let mut image = real_image();
        let n = apply(
            &mut image,
            r#"{"vfo.a.rxtone": "88.5", "vfo.a.txtone": "D023N", "vfo.b.rxtone": "D645I", "vfo.b.txtone": "D645I"}"#,
        );
        assert_eq!(n, 4);
        assert_eq!(&image[0x0F16..0x0F1A], &[0x75, 0x03, 0x01, 0x00]);
        assert_eq!(&image[0x0F36..0x0F3A], &[0xC7, 0x00, 0xC7, 0x00]);
        let d = decode(&image);
        assert_eq!(d["vfo.a.rxtone"], json!("88.5"));
        assert_eq!(d["vfo.b.txtone"], json!("D645I"));
        assert_eq!(tone_label(0xFFFF), None, "unset is not Off");
        assert_eq!(tone_value("88.55"), None);
    }

    #[test]
    fn a_vfo_frequency_must_sit_in_a_band_and_sets_the_vfos_band() {
        let mut image = real_image();
        let before = image.clone();
        // CHIRP lets anything under 99 MHz through; the programmer does not.
        assert_eq!(apply(&mut image, r#"{"vfo.a.freq": "50.000000"}"#), 0);
        // Between the bands, and the VHF upper limit itself (the programmer:
        // 136-173.99750).
        assert_eq!(apply(&mut image, r#"{"vfo.a.freq": "300.0"}"#), 0);
        assert_eq!(apply(&mut image, r#"{"vfo.a.freq": "174.0"}"#), 0);
        assert_eq!(image, before);
        assert_eq!(apply(&mut image, r#"{"vfo.a.freq": "146.52"}"#), 1);
        assert_eq!(&image[0x0F08..0x0F10], &[1, 4, 6, 5, 2, 0, 0, 0]);
        assert_eq!(image[0x0F1A] & 1, 0, "VHF");
        // VFO A to UHF moves its band bit with it (the programmer refuses a
        // UHF frequency on a VFO set to VHF).
        assert_eq!(apply(&mut image, r#"{"vfo.a.freq": "446.125"}"#), 1);
        assert_eq!(image[0x0F1A] & 1, 1, "UHF");
        assert_eq!(&image[0x0F08..0x0F10], &[4, 4, 6, 1, 2, 5, 0, 0]);
        assert_eq!(apply(&mut image, r#"{"vfo.b.freq": "145.5"}"#), 1);
        assert_eq!(image[0x0F3A] & 1, 0);
    }

    #[test]
    fn a_vfo_offset_stops_at_the_manuals_69_99_mhz() {
        // Measured (pass p08): 00.150 MHz -> 0 0 0 1 5 0.
        let mut image = real_image();
        assert_eq!(apply(&mut image, r#"{"vfo.b.offset": "70.000000"}"#), 0);
        assert_eq!(apply(&mut image, r#"{"vfo.b.offset": "0.15"}"#), 1);
        assert_eq!(&image[0x0F30..0x0F36], &[0, 0, 0, 1, 5, 0]);
    }

    #[test]
    fn blank_fields_leave_the_image_alone() {
        let mut image = real_image();
        let before = image.clone();
        let n = apply(
            &mut image,
            r#"{"ani.code": "", "poweron_msg.line1": "  ", "vfo.a.freq": "", "settings.squelch": "Nope", "pttlt": null}"#,
        );
        assert_eq!(n, 0);
        assert_eq!(image, before);
    }

    #[test]
    fn band_limits_stay_in_chirps_ranges() {
        let mut image = real_image();
        assert_eq!(apply(&mut image, r#"{"limits.uhf.upper": 470}"#), 1);
        assert_eq!(&image[0x1FC8..0x1FCA], &[0x04, 0x70], "the programmer wrote 470 so");
        assert_eq!(apply(&mut image, r#"{"limits.uhf.upper": 530}"#), 0);
        assert_eq!(apply(&mut image, r#"{"limits.vhf.lower": 130}"#), 0);
        // The bytes beside them are left as the radio had them (the
        // programmer's own "Other" write puts stale buffer bytes there).
        assert_eq!(&image[0x1FCA..0x1FD0], &real_image()[0x1FCA..0x1FD0]);
    }

    #[test]
    fn the_power_on_message_pads_with_spaces() {
        // Measured: HELLO / ABC -> "HELLO  " "ABC    ".
        let mut image = real_image();
        assert_eq!(apply(&mut image, r#"{"poweron_msg.line1": "HELLO", "poweron_msg.line2": "ABC"}"#), 2);
        assert_eq!(&image[0x1FE0..0x1FEE], b"HELLO  ABC    ");
        assert_eq!(apply(&mut image, r#"{"poweron_msg.line1": "TOOLONG1"}"#), 0);
    }

    #[test]
    fn the_fm_preset_keeps_the_form_the_radio_stores() {
        let mut image = real_image();
        image[0x0F4E..0x0F50].copy_from_slice(&100u16.to_be_bytes()); // 75.0, less 65
        assert_eq!(apply(&mut image, r#"{"fm_presets": "101.1"}"#), 1);
        assert_eq!(u16::from_be_bytes([image[0x0F4E], image[0x0F4F]]), 361);
        image[0x0F4E..0x0F50].copy_from_slice(&900u16.to_be_bytes()); // 90.0, absolute
        assert_eq!(apply(&mut image, r#"{"fm_presets": "101.1"}"#), 1);
        assert_eq!(u16::from_be_bytes([image[0x0F4E], image[0x0F4F]]), 1011);
        assert_eq!(apply(&mut image, r#"{"fm_presets": "120.0"}"#), 0);
        assert_eq!(parse_tenths("101.15"), None);
    }
}
