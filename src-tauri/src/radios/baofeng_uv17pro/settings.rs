//! UV-17Pro family non-channel settings: read out of, and written into, the
//! clone image.
//!
//! The table in `settings_table.rs` and each model's form schema come from one
//! run of `scripts/baofeng_uv17pro_family/gen_settings.py` over CHIRP's own
//! `get_settings()`. The encoder follows CHIRP's `set_settings` and its apply
//! callbacks byte for byte (the oracle proves it); where it departs, it says so:
//!
//! - a blank text field (DTMF code, code name, bank name) leaves the radio's
//!   bytes alone. CHIRP clears them; a blank field here is "not set", not a
//!   value (the same rule as the UV-5R family);
//! - a VFO frequency outside the model's bands is left alone. CHIRP replaces it
//!   with the bottom of a band;
//! - a select label the schema does not list is left alone.
//!
//! The write is a patch: a key the profile does not carry stays as read.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::radios::driver::{SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter};

use super::settings_table::{Field, Kind, FIELDS};
use super::{
    backup_filename, changed_segments, download, handshake, handshake_with_retry, open_port,
    upload_segments, verify_after_write, BaofengUv17Pro, Variant, SETTLE,
};

/// CHIRP's `DTMF_CHARS`.
const DTMF_CHARS: &[u8] = b"0123456789ABCD*#";

impl SettingsReader for BaofengUv17Pro {
    /// One session: the image read doubles as the backup.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, self.0)?;
        let image = download(&mut *p, &hs)?;
        let settings = decode_settings_from_image(&image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for BaofengUv17Pro {
    /// The profile's settings alone, channels untouched: download and back up,
    /// apply, write the segments that changed (channels inside them go back as
    /// read), read back and compare.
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
        let hs = handshake(&mut *p, v)?;
        let base = download(&mut *p, &hs)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let mut image = base.clone();
        let settings_json =
            serde_json::to_string(settings).map_err(|e| format!("invalid profile settings: {e}"))?;
        let fields_written = apply_profile_settings_for(v, &mut image, schema_json, &settings_json)?;
        let report = |verified, note| SettingsWriteReport {
            fields_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            expected_path: None,
            windows_written: Vec::new(),
        };
        let segments = changed_segments(&base, &image);
        if segments.is_empty() {
            return Ok(report(
                true,
                Some("every setting already matched the radio — nothing was written".into()),
            ));
        }
        std::thread::sleep(SETTLE);
        let restore_hint = |e: String| {
            crate::radios::driver::with_restore_hint(
                e,
                &backup_path,
                "Restore it with \"Restore backup…\" in the Program dialog and pick that file.",
            )
        };
        let hs = handshake_with_retry(&mut *p, v).map_err(restore_hint)?;
        upload_segments(&mut *p, &hs, &image, &segments).map_err(restore_hint)?;
        std::thread::sleep(SETTLE);
        Ok(match verify_after_write(&mut *p, v, &image, &segments) {
            Ok((ok, note)) => report(ok, note),
            Err(e) => report(
                false,
                Some(format!(
                    "Settings written, but read-back verification could not run ({e}). \
                     Power-cycle the radio and use Read to confirm."
                )),
            ),
        })
    }
}

fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

/// The schema's fields that are not section headers, with their options.
pub(crate) struct SchemaField {
    pub key: String,
    pub options: Vec<String>,
}

pub(crate) fn parse_schema(schema_json: &str) -> Result<Vec<SchemaField>, String> {
    let schema: Value =
        serde_json::from_str(schema_json).map_err(|e| format!("invalid settings schema: {e}"))?;
    let arr = schema.as_array().ok_or("settings schema is not a list")?;
    Ok(arr
        .iter()
        .filter(|f| f.get("type").and_then(Value::as_str) != Some("section"))
        .filter_map(|f| {
            let key = f.get("key")?.as_str()?.to_string();
            let options = f
                .get("options")
                .and_then(Value::as_array)
                .map(|o| o.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                .unwrap_or_default();
            Some(SchemaField { key, options })
        })
        .collect())
}

// ============================================================
// Decode
// ============================================================

/// Every schema field read out of an image. A byte that is not one of the
/// field's values comes back `null` (blank in the form), never a guess.
pub(crate) fn decode_settings_from_image(image: &[u8], schema_json: &str) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for sf in parse_schema(schema_json)? {
        let Some(f) = field(&sf.key) else { continue };
        out.insert(sf.key.clone(), read_value(image, f, &sf.options));
    }
    Ok(Value::Object(out))
}

fn read_value(image: &[u8], f: &Field, options: &[String]) -> Value {
    let raw = &image[f.at..f.at + f.len];
    let pick = |i: usize| options.get(i).map_or(Value::Null, |o| json!(o));
    match f.kind {
        Kind::Index => pick(raw[0] as usize),
        Kind::Bits { shift, width } => pick(((raw[0] >> shift) & ((1u16 << width) - 1) as u8) as usize),
        Kind::Bool => json!(raw[0] != 0),
        Kind::VfoFreq => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 10))),
        Kind::VfoOffset => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 1000))),
        Kind::Dtmf => json!(raw
            .iter()
            .filter_map(|&b| DTMF_CHARS.get(b as usize).map(|&c| c as char))
            .collect::<String>()),
        Kind::Text => json!(raw
            .iter()
            .take_while(|&&b| b != 0x00 && b != 0xFF)
            .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' })
            .collect::<String>()
            .trim()
            .to_string()),
    }
}

/// Bytes holding one decimal digit each, as a number; `None` if one is not.
pub(crate) fn digits(raw: &[u8]) -> Option<u64> {
    raw.iter().try_fold(0u64, |n, &d| (d <= 9).then(|| n * 10 + u64::from(d)))
}

/// CHIRP's `format_freq`: MHz with six decimals.
pub(crate) fn format_hz(hz: u64) -> String {
    format!("{}.{:06}", hz / 1_000_000, hz % 1_000_000)
}

/// CHIRP's `parse_freq`: "146.52" or "146.520000" to Hz.
pub(crate) fn parse_hz(s: &str) -> Option<u64> {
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

// ============================================================
// Encode
// ============================================================

/// Apply the profile's values to `image`. Returns how many fields changed the
/// image or were already as asked (the profile's fields this encoder placed).
pub(crate) fn apply_profile_settings_for(
    v: &Variant,
    image: &mut [u8],
    schema_json: &str,
    settings_json: &str,
) -> Result<usize, String> {
    let values: HashMap<String, Value> =
        serde_json::from_str(settings_json).map_err(|e| format!("invalid profile settings: {e}"))?;
    let mut placed = 0;
    for sf in parse_schema(schema_json)? {
        let (Some(f), Some(value)) = (field(&sf.key), values.get(&sf.key)) else { continue };
        if put(v, image, f, &sf.options, value) {
            placed += 1;
        }
    }
    Ok(placed)
}

fn put(v: &Variant, image: &mut [u8], f: &Field, options: &[String], value: &Value) -> bool {
    let at = f.at;
    // Text the operator did not change keeps the radio's bytes: the form cannot
    // show all of them (the factory DTMF names start with Chinese characters),
    // and re-encoding what it shows would drop the rest.
    if matches!(f.kind, Kind::Dtmf | Kind::Text)
        && value.as_str().is_some_and(|s| !s.trim().is_empty())
        && read_value(image, f, options) == *value
    {
        return true;
    }
    let index = || value.as_str().and_then(|s| options.iter().position(|o| o == s));
    match f.kind {
        Kind::Index => match index() {
            Some(i) => {
                image[at] = i as u8;
                true
            }
            None => false,
        },
        Kind::Bits { shift, width } => match index() {
            Some(i) if i < (1usize << width) => {
                let mask = (((1u16 << width) - 1) as u8) << shift;
                image[at] = (image[at] & !mask) | (((i as u8) << shift) & mask);
                true
            }
            _ => false,
        },
        Kind::Bool => match value.as_bool() {
            Some(b) => {
                image[at] = u8::from(b);
                true
            }
            None => false,
        },
        Kind::VfoFreq => {
            let Some(hz) = value.as_str().and_then(parse_hz) else { return false };
            let in_band = v.bands.iter().any(|&(lo, hi)| hz >= lo && hz < hi);
            if !in_band {
                return false;
            }
            put_digits(&mut image[at..at + 8], hz / 10)
        }
        Kind::VfoOffset => {
            let Some(hz) = value.as_str().and_then(parse_hz) else { return false };
            put_digits(&mut image[at..at + 6], hz / 1000)
        }
        Kind::Dtmf => {
            let Some(code) = value.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                return false;
            };
            if code.len() > f.len {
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
            let Some(text) = value.as_str().filter(|s| !s.trim().is_empty()) else {
                return false;
            };
            if !text.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                return false;
            }
            let mut out = vec![0xFFu8; f.len];
            for (i, b) in text.bytes().take(f.len).enumerate() {
                out[i] = b;
            }
            image[at..at + f.len].copy_from_slice(&out);
            true
        }
    }
}

/// `n` as one decimal digit per byte, most significant first. `false` (and
/// nothing written) if it does not fit.
pub(crate) fn put_digits(cells: &mut [u8], mut n: u64) -> bool {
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
mod tests {
    use super::*;
    use crate::radios::baofeng_uv17pro::{family, UV17PRO};

    #[test]
    fn every_schema_key_is_in_the_table() {
        for v in family() {
            let schema = crate::seed::uv17pro_family_schema(v.key);
            for sf in parse_schema(schema).unwrap() {
                assert!(field(&sf.key).is_some(), "{}: {} has no table entry", v.key, sf.key);
            }
        }
    }

    #[test]
    fn every_table_key_is_on_some_model() {
        let mut keys = std::collections::HashSet::new();
        for v in family() {
            for sf in parse_schema(crate::seed::uv17pro_family_schema(v.key)).unwrap() {
                keys.insert(sf.key);
            }
        }
        for f in FIELDS {
            assert!(keys.contains(f.key), "{} is on no model's form", f.key);
        }
    }

    #[test]
    fn frequencies_round_trip() {
        let mut cells = [0u8; 8];
        assert!(put_digits(&mut cells, parse_hz("146.52").unwrap() / 10));
        assert_eq!(cells, [1, 4, 6, 5, 2, 0, 0, 0]);
        assert_eq!(format_hz(digits(&cells).unwrap() * 10), "146.520000");
        assert_eq!(parse_hz("0.6"), Some(600_000));
        assert_eq!(parse_hz("146.5200001"), None);
        assert_eq!(parse_hz(""), None);
    }

    #[test]
    fn blank_text_and_out_of_band_vfo_leave_the_image_alone() {
        let schema = crate::seed::uv17pro_family_schema(UV17PRO.key);
        let mut image = vec![0u8; super::super::IMAGE_LEN];
        image[0x8080..0x8085].copy_from_slice(&[1, 2, 3, 0xFF, 0xFF]);
        let before = image.clone();
        let n = apply_profile_settings_for(
            &UV17PRO,
            &mut image,
            schema,
            r#"{"ani.code": "", "vfo.a.freq": "30.000000", "settings.squelch": "Nope"}"#,
        )
        .unwrap();
        assert_eq!(n, 0);
        assert_eq!(image, before);
    }

    /// CHIRP's radio images hold "member 1" in GB2312, which the form shows as "1".
    #[test]
    fn a_name_the_form_cannot_show_whole_survives_until_it_is_edited() {
        let schema = crate::seed::uv17pro_family_schema(UV17PRO.key);
        let mut image = vec![0u8; super::super::IMAGE_LEN];
        let factory = b"\xB3\xC9\xD4\xB1\x31\xFF\xFF\xFF\xFF\xFF";
        image[0x80A5..0x80AF].copy_from_slice(factory);
        let shown = decode_settings_from_image(&image, schema).unwrap();
        assert_eq!(shown["pttid/0.name"], "1");
        let before = image.clone();
        apply_profile_settings_for(&UV17PRO, &mut image, schema, &shown.to_string()).unwrap();
        assert!(image == before, "an untouched profile changed the radio");
        let edited = r#"{"pttid/0.name": "Home"}"#;
        apply_profile_settings_for(&UV17PRO, &mut image, schema, edited).unwrap();
        assert_eq!(&image[0x80A5..0x80AF], b"Home\xFF\xFF\xFF\xFF\xFF\xFF");
    }

    /// On every radio-written image CHIRP has for the family, if this machine has
    /// a CHIRP checkout (`CHIRP_SRC`).
    #[test]
    fn decode_then_encode_is_a_no_op_on_real_images() {
        let Ok(chirp) = std::env::var("CHIRP_SRC") else { return };
        for name in ["UV-17Pro", "UV-17ProGPS", "5RM", "UV-5RM_Plus", "UV-28Plus"] {
            let path = format!("{chirp}/tests/images/Baofeng_{name}.img");
            let Ok(file) = std::fs::read(path) else { continue };
            let image = file[..super::super::IMAGE_LEN].to_vec();
            for v in family() {
                let schema = crate::seed::uv17pro_family_schema(v.key);
                let decoded = decode_settings_from_image(&image, schema).unwrap();
                let mut again = image.clone();
                apply_profile_settings_for(v, &mut again, schema, &decoded.to_string()).unwrap();
                assert!(again == image, "{} on {name}: re-encoding changed the image", v.key);
            }
        }
    }
}
