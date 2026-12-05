//! BTECH UV-5X3 / MTC UV-5R-3 non-channel settings: read out of, and written
//! into, the clone image.
//!
//! The table in `settings_table.rs` and each model's form schema come from one
//! run of `scripts/btech_uv5x3/gen_settings.py` over CHIRP's own
//! `get_settings()`. The encoder follows CHIRP's `set_settings` and its apply
//! callbacks byte for byte (the oracle proves it); where it departs, it says so:
//!
//! - a blank text field (DTMF code, power-on message, frequency) leaves the
//!   radio's bytes alone. CHIRP clears them; a blank field here is "not set",
//!   not a value (the UV-5R family's rule);
//! - a value that reads back as what the image already holds is not rewritten,
//!   so a profile read off a radio re-encodes to that radio's own bytes;
//! - a PTT-ID code is at most 5 digits (the manual's menu 19); CHIRP takes 16;
//! - a band limit is held to the range CHIRP offers for the image's firmware,
//!   except that the MTC UV-5R-3 (5R31709) keeps its VHF range at 136-174 MHz,
//!   which CHIRP intends and its `== ("UVVG302" or "5R31709")` test misses;
//! - a VFO frequency must lie inside one of the image's band limits (CHIRP
//!   also lets anything below 99 MHz through), and a VFO offset is at most
//!   69.990 MHz (the manual's menu 26);
//! - a stored value CHIRP replaces with a default on reading (a PTT-ID delay
//!   over 30, a squelch over 9 …) is read as what is stored when the form can
//!   show it, and as blank when it cannot — never as CHIRP's default.
//!
//! The write is a patch: a key the profile does not carry stays as read.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::radios::driver::{SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter};

use super::settings_table::{Field, Kind, FIELDS};
use super::{
    backup_filename, check_firmware, download, ident_radio, open_port, write_changed, BtechUv5x3,
    Variant, FIRMWARE_AT,
};

/// CHIRP `uv5x3.DTMF_CHARS`: index 0 is a space.
const DTMF_CHARS: &[u8] = b" 1234567890*#ABCD";
/// CHIRP `LIST_DTMF_SPECIAL_VALUES`, in the order of its digits `* # A B C D`.
const DTMF_SPECIAL: [u8; 6] = [0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x00];
/// The manual's menu 26 (OFFSET): 0-69.990 MHz.
const MAX_OFFSET_HZ: u64 = 69_990_000;

impl SettingsReader for BtechUv5x3 {
    /// One session: the image read doubles as the backup.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p, self.0)?;
        let image = download(&mut *p, &ident)?;
        let settings = decode_settings_from_image(&image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for BtechUv5x3 {
    /// The profile's settings alone, channels untouched: download and back up,
    /// apply, write the 0x10 blocks that changed, read back and compare.
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &std::path::Path,
    ) -> Result<SettingsWriteReport, String> {
        let v = self.0;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = backup_dir.join(backup_filename(v, "presettings", "", &stamp));
        let mut p = open_port(port)?;
        let ident = ident_radio(&mut *p, v)?;
        let base = download(&mut *p, &ident)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;
        check_firmware(v, &base, "radio")?;

        let mut image = base.clone();
        let settings_json =
            serde_json::to_string(settings).map_err(|e| format!("invalid profile settings: {e}"))?;
        let fields_written = apply_profile_settings_for(v, &mut image, schema_json, &settings_json)?;
        let restore_hint = |e: String| {
            crate::radios::driver::with_restore_hint(
                e,
                &backup_path,
                "Restore it with \"Restore backup…\" in the Program dialog and pick that file.",
            )
        };
        let (verified, note) = write_changed(&mut *p, v, &base, &image, restore_hint)?;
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

fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

/// The schema's fields that are not section headers.
struct SchemaField {
    key: String,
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
            let options = f
                .get("options")
                .and_then(Value::as_array)
                .map(|o| o.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            let min = f.get("min").and_then(Value::as_i64);
            let max = f.get("max").and_then(Value::as_i64);
            Some(SchemaField { key, ty, options, min, max })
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
        Kind::Bits { shift, width } => typed(((raw[0] >> shift) & mask(width)) as usize),
        Kind::VfoFreq => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 10))),
        Kind::VfoOffset => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 1000))),
        Kind::Dtmf { max } => {
            // CHIRP shows the digits below 0x1F and stops at none; a cell it
            // could not show (17-0x1E) makes the code unreadable.
            let mut code = String::new();
            for &b in raw.iter().filter(|&&b| b < 0x1F) {
                match DTMF_CHARS.get(b as usize) {
                    Some(&c) => code.push(c as char),
                    None => return Value::Null,
                }
            }
            if code.chars().count() > max {
                Value::Null
            } else {
                json!(code)
            }
        }
        Kind::DtmfSpecial => {
            DTMF_SPECIAL.iter().position(|&s| s == raw[0]).map_or(Value::Null, typed)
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

/// The band-limit range, in MHz, CHIRP offers for an image's firmware (see the
/// module notes for the one departure). `None` for a key that is not a limit.
pub(crate) fn limit_range(image: &[u8], key: &str) -> Option<(u32, u32)> {
    let fw = &image[FIRMWARE_AT..FIRMWARE_AT + 7];
    let (g302, mtc) = (fw == b"UVVG302", fw == b"5R31709");
    let band = key.strip_prefix("limits.")?.split('.').next()?;
    Some(match band {
        "vhf" if g302 || mtc => (136, 174),
        "vhf" => (130, 179),
        "vhf2" if g302 => (200, 230),
        "vhf2" if mtc => (200, 260),
        "vhf2" => (220, 225),
        "uhf" if g302 => (400, 480),
        "uhf" => (400, 520),
        _ => return None,
    })
}

/// The image's own band limits in Hz, `[lower, upper + 1 MHz)` each (CHIRP's
/// `my_validate`); `None` if one is not BCD.
fn image_bands(image: &[u8]) -> Option<Vec<(u64, u64)>> {
    ["vhf", "vhf2", "uhf"]
        .iter()
        .map(|b| {
            let lo = field(&format!("limits.{b}.lower"))?;
            let hi = field(&format!("limits.{b}.upper"))?;
            let lo = bcd(&image[lo.at..lo.at + 2])?;
            let hi = bcd(&image[hi.at..hi.at + 2])?;
            Some((u64::from(lo) * 1_000_000, (u64::from(hi) + 1) * 1_000_000))
        })
        .collect()
}

/// Apply the profile's values to `image`. Returns how many of the profile's
/// fields this encoder placed (written, or already as asked).
///
/// Band limits go first and VFO frequencies last, so a frequency is judged
/// against the limits the radio will hold.
pub(crate) fn apply_profile_settings_for(
    _v: &Variant,
    image: &mut [u8],
    schema_json: &str,
    settings_json: &str,
) -> Result<usize, String> {
    let values: HashMap<String, Value> =
        serde_json::from_str(settings_json).map_err(|e| format!("invalid profile settings: {e}"))?;
    let mut fields: Vec<(SchemaField, &Field)> = parse_schema(schema_json)?
        .into_iter()
        .filter_map(|sf| field(&sf.key).map(|f| (sf, f)))
        .collect();
    let order = |f: &Field| match f.kind {
        Kind::Bbcd2 => 0,
        Kind::VfoFreq => 2,
        _ => 1,
    };
    fields.sort_by_key(|(_, f)| order(f));
    let mut placed = 0;
    for (sf, f) in &fields {
        let Some(value) = values.get(&sf.key) else { continue };
        if value.is_null() {
            continue;
        }
        if read_value(image, f, sf) == *value {
            placed += 1;
            continue;
        }
        if put(image, f, sf, value) {
            placed += 1;
        }
    }
    Ok(placed)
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
        Kind::Bits { shift, width } => match number() {
            Some(n) if n <= u64::from(mask(width)) => {
                let m = mask(width) << shift;
                image[at] = (image[at] & !m) | (((n as u8) << shift) & m);
                true
            }
            _ => false,
        },
        Kind::DtmfSpecial => match number() {
            Some(n) if (n as usize) < DTMF_SPECIAL.len() => {
                image[at] = DTMF_SPECIAL[n as usize];
                true
            }
            _ => false,
        },
        Kind::Bbcd2 => {
            let Some(n) = value.as_u64() else { return false };
            let Some((lo, hi)) = limit_range(image, f.key) else { return false };
            if n < u64::from(lo) || n > u64::from(hi) {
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
            if !bands.iter().any(|&(lo, hi)| hz >= lo && hz < hi) {
                return false;
            }
            put_digits(&mut image[at..at + 8], hz / 10)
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
            let mut out = vec![0xFFu8; f.len];
            for (i, c) in code.bytes().enumerate() {
                match DTMF_CHARS.iter().position(|&d| d == c.to_ascii_uppercase()) {
                    Some(d) => out[i] = d as u8,
                    None => return false,
                }
            }
            image[at..at + f.len].copy_from_slice(&out);
            true
        }
        Kind::Text => {
            // CHIRP's `RadioSettingValueString` pads with spaces, and the
            // radio-authored image holds spaces there too.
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
    use crate::radios::btech_uv5x3::{family, IMAGE_LEN, UV5X3};

    fn schema(key: &str) -> &'static str {
        crate::seed::btech_uv5x3_family_schema(key)
    }

    /// The radio-authored CHIRP test image, before CHIRP hand-edited it.
    pub(crate) fn real_image() -> Vec<u8> {
        include_bytes!("testdata/uv5x3-radio.img").to_vec()
    }

    #[test]
    fn every_schema_key_is_in_the_table_and_every_table_key_on_a_form() {
        let mut keys = std::collections::HashSet::new();
        for v in family() {
            for sf in parse_schema(schema(v.key)).unwrap() {
                assert!(field(&sf.key).is_some(), "{}: {} has no table entry", v.key, sf.key);
                keys.insert(sf.key);
            }
        }
        for f in FIELDS {
            assert!(keys.contains(f.key), "{} is on no model's form", f.key);
        }
    }

    #[test]
    fn withheld_settings_are_on_no_form() {
        for v in family() {
            for sf in parse_schema(schema(v.key)).unwrap() {
                for p in ["squelch.", "firmware_msg.", "sixpoweron_msg.", "subvfo"] {
                    assert!(!sf.key.starts_with(p), "{}: {} is withheld", v.key, sf.key);
                }
            }
        }
    }

    #[test]
    fn decode_then_encode_is_a_no_op_on_the_radio_image() {
        let image = real_image();
        assert_eq!(image.len(), IMAGE_LEN);
        for v in family() {
            let decoded = decode_settings_from_image(&image, schema(v.key)).unwrap();
            let mut again = image.clone();
            apply_profile_settings_for(v, &mut again, schema(v.key), &decoded.to_string()).unwrap();
            assert!(again == image, "{}: re-encoding its own settings changed the image", v.key);
        }
    }

    #[test]
    fn the_radio_image_decodes_sensibly() {
        let d = decode_settings_from_image(&real_image(), schema(UV5X3.key)).unwrap();
        assert_eq!(d["limits.vhf.lower"], json!(130));
        assert_eq!(d["limits.vhf.upper"], json!(179));
        assert_eq!(d["limits.uhf.upper"], json!(520));
        assert_eq!(d["vfo.a.freq"], json!("223.500000"));
        assert_eq!(d["poweron_msg.line1"], json!("WELCOME"));
        for k in ["vfo.b.freq", "settings.squelch", "pttlt", "ani.groupcode"] {
            assert!(!d[k].is_null(), "{k} did not decode");
        }
        // 0xFFFF: CHIRP shows it as 76.0, which the radio does not hold.
        assert!(d["fm_presets"].is_null());
    }

    fn apply(image: &mut [u8], json: &str) -> usize {
        apply_profile_settings_for(&UV5X3, image, schema(UV5X3.key), json).unwrap()
    }

    #[test]
    fn ptt_id_codes_stop_at_the_manuals_five_digits() {
        let mut image = real_image();
        let before = image.clone();
        assert_eq!(apply(&mut image, r#"{"pttid/0.code": "123456"}"#), 0);
        assert_eq!(image, before);
        assert_eq!(apply(&mut image, r#"{"pttid/0.code": "1*#AD"}"#), 1);
        assert_eq!(&image[0x0B00..0x0B06], &[1, 11, 12, 13, 16, 0xFF]);
        assert_eq!(&image[0x0B06..0x0B10], &[0xFF; 10]);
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
    fn band_limits_follow_the_firmware_and_the_mtc_vhf_range_is_136_to_174() {
        let mut image = real_image();
        image[FIRMWARE_AT..FIRMWARE_AT + 7].copy_from_slice(b"UVVG301");
        assert_eq!(limit_range(&image, "limits.vhf2.lower"), Some((220, 225)));
        assert_eq!(apply(&mut image, r#"{"limits.vhf2.lower": 210}"#), 0, "UVVG301 holds 220-225");
        image[FIRMWARE_AT..FIRMWARE_AT + 7].copy_from_slice(b"UVVG302");
        assert_eq!(limit_range(&image, "limits.uhf.upper"), Some((400, 480)));
        assert_eq!(apply(&mut image, r#"{"limits.vhf2.lower": 210}"#), 1);
        assert_eq!(&image[0x1FF6..0x1FF8], &[0x02, 0x10]);
        image[FIRMWARE_AT..FIRMWARE_AT + 7].copy_from_slice(b"5R31709");
        assert_eq!(limit_range(&image, "limits.vhf.lower"), Some((136, 174)));
        assert_eq!(limit_range(&image, "limits.vhf2.upper"), Some((200, 260)));
    }

    #[test]
    fn a_vfo_frequency_must_sit_inside_the_images_band_limits() {
        let mut image = real_image();
        let before = image.clone();
        // CHIRP's validator lets anything under 99 MHz through.
        assert_eq!(apply(&mut image, r#"{"vfo.a.freq": "50.000000"}"#), 0);
        assert_eq!(apply(&mut image, r#"{"vfo.a.freq": "190.000000"}"#), 0);
        assert_eq!(image, before);
        assert_eq!(apply(&mut image, r#"{"vfo.a.freq": "146.52"}"#), 1);
        assert_eq!(&image[0x0F08..0x0F10], &[1, 4, 6, 5, 2, 0, 0, 0]);
    }

    #[test]
    fn a_vfo_offset_stops_at_the_manuals_69_99_mhz() {
        let mut image = real_image();
        assert_eq!(apply(&mut image, r#"{"vfo.a.offset": "70.000000"}"#), 0);
        assert_eq!(apply(&mut image, r#"{"vfo.a.offset": "0.6"}"#), 1);
        assert_eq!(&image[0x0F10..0x0F16], &[0, 0, 0, 6, 0, 0]);
    }

    #[test]
    fn the_ptt_id_delay_reads_as_stored_up_to_50() {
        // CHIRP shows anything over 30 as 5.
        let mut image = real_image();
        image[0x0E34] = 42;
        let d = decode_settings_from_image(&image, schema(UV5X3.key)).unwrap();
        assert_eq!(d["pttlt"], json!(42));
        image[0x0E34] = 55;
        let d = decode_settings_from_image(&image, schema(UV5X3.key)).unwrap();
        assert!(d["pttlt"].is_null());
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

    #[test]
    fn group_and_space_codes_use_chirps_special_values() {
        let mut image = real_image();
        assert_eq!(apply(&mut image, r#"{"ani.groupcode": "D", "ani.spacecode": "A"}"#), 2);
        assert_eq!((image[0x0CD4], image[0x0CD5]), (0x00, 0x0D));
    }

    #[test]
    fn the_power_on_message_pads_with_spaces() {
        let mut image = real_image();
        assert_eq!(apply(&mut image, r#"{"poweron_msg.line1": "HI"}"#), 1);
        assert_eq!(&image[0x1FE0..0x1FE7], b"HI     ");
        assert_eq!(apply(&mut image, r#"{"poweron_msg.line1": "TOOLONG1"}"#), 0);
    }
}
