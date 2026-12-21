//! RT-900 family non-channel settings: read out of, and written into, the clone
//! image.
//!
//! The table in `settings_table.rs` and each model's form schema come from one
//! run of `scripts/radtel_rt900_family/gen_settings.py`, which measures CHIRP's
//! own `set_settings` and applies what Radtel's programmers say differently.
//!
//! A write is a patch. A key the profile does not carry, a blank text field, a
//! label the schema does not list and a VFO frequency outside the radio's range
//! ([`vfo_range`]) all leave the radio's bytes as read.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::radios::baofeng_uv17pro::backup_name;
use crate::radios::baofeng_uv17pro::settings::{
    digits, format_hz, parse_hz, parse_schema, put_digits,
};
use crate::radios::driver::{SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter};

use super::settings_table::{Field, Kind, FIELDS};
use super::{
    changed_regions, download, handshake, handshake_with_retry, open_port, upload_regions,
    verify_after_write, RadtelRt900, SETTLE,
};

/// The table in all three of Radtel's programmers. CHIRP's driver has the
/// letters and symbols elsewhere (`0123456789 *#ABCD`); the digits agree.
const DTMF_CHARS: &[u8] = b"0123456789ABCD*#";

/// Digits of a DTMF code that count. Radtel's firmware source reads five bytes per
/// code and its programmers show five; CHIRP offers a sixth the radio never sends.
/// The rest of the field is padding.
const DTMF_DIGITS: usize = 5;

/// CHIRP's DCS codes: the 104 standard ones and 645, in order. A stored tone of
/// 1-105 is one of these normal, 106-210 inverted.
const DCS_COUNT: u16 = 105;

impl SettingsReader for RadtelRt900 {
    /// One session: the image read doubles as the backup.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, self.0)?;
        let image = download(&mut *p, &hs)?;
        let settings = decode_settings_from_image(&image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for RadtelRt900 {
    /// The profile's settings alone, channels untouched: download and back up,
    /// apply, write the regions that changed, read back and compare.
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &std::path::Path,
    ) -> Result<SettingsWriteReport, String> {
        let v = self.0;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = backup_dir.join(backup_name(v.file_prefix, "presettings", "", &stamp));
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, v)?;
        let base = download(&mut *p, &hs)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let mut image = base.clone();
        let settings_json =
            serde_json::to_string(settings).map_err(|e| format!("invalid profile settings: {e}"))?;
        let fields_written = apply_profile_settings(&mut image, schema_json, &settings_json)?;
        let report = |verified, note| SettingsWriteReport {
            fields_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            expected_path: None,
            windows_written: Vec::new(),
        };
        let regions = changed_regions(v, &base, &image);
        if regions.is_empty() {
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
        upload_regions(&mut *p, &hs, &image, &regions).map_err(restore_hint)?;
        std::thread::sleep(SETTLE);
        Ok(match verify_after_write(&mut *p, v, &image, &regions) {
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
    match f.kind {
        Kind::Choice { mask, values } => {
            let Some(i) = values.iter().position(|&x| x == raw[0] & mask) else { return Value::Null };
            if options.is_empty() {
                json!(i == 1)
            } else {
                options.get(i).map_or(Value::Null, |o| json!(o))
            }
        }
        // Two models may word one value differently, so only this form's own
        // options are looked at.
        Kind::Label { mask, values } => options
            .iter()
            .find(|o| values.iter().any(|(l, x)| l == o && *x == raw[0] & mask))
            .map_or(Value::Null, |o| json!(o)),
        Kind::VfoFreq => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 10))),
        Kind::VfoOffset => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 1000))),
        Kind::Tone => {
            let stored = u16::from_le_bytes([raw[0], raw[1]]);
            let stored = if stored == 0xFFFF { 0 } else { stored };
            options
                .iter()
                .enumerate()
                .find(|(i, o)| tone_value(o, *i, options) == Some(stored))
                .map_or(Value::Null, |(_, o)| json!(o))
        }
        Kind::Dtmf => json!(dtmf_text(raw)),
    }
}

fn dtmf_text(raw: &[u8]) -> String {
    raw.iter().take(DTMF_DIGITS).map_while(|&b| DTMF_CHARS.get(b as usize).map(|&c| c as char)).collect()
}

/// What the radio stores for option `i` of the tone list: `Off`, `67.0Hz`,
/// `D023N`, `D023I`. The DCS options are in stored order, normal then inverted.
fn tone_value(option: &str, i: usize, options: &[String]) -> Option<u16> {
    if option == "Off" {
        return Some(0);
    }
    if let Some(hz) = option.strip_suffix("Hz") {
        return Some((hz.parse::<f64>().ok()? * 10.0).round() as u16);
    }
    let first = options.iter().position(|o| o.starts_with('D'))?;
    let n = (i - first) as u16 + 1;
    (n <= 2 * DCS_COUNT).then_some(n)
}

/// Where the image says its hidden operating mode is. Read, never written.
const RADIO_MODE_AT: usize = 0xD000;

/// The VFO frequencies CHIRP lets each operating mode hold, in Hz.
fn vfo_range(image: &[u8]) -> std::ops::Range<u64> {
    match image[RADIO_MODE_AT] {
        0x00 | 0x56 => 18_000_000..1_000_000_000, // Factory, Super
        0xFF => 18_000_000..520_000_000,          // Default
        _ => 108_000_000..520_000_000,
    }
}

/// Apply the profile's values to `image`. Returns how many fields were placed.
pub(crate) fn apply_profile_settings(
    image: &mut [u8],
    schema_json: &str,
    settings_json: &str,
) -> Result<usize, String> {
    let values: HashMap<String, Value> =
        serde_json::from_str(settings_json).map_err(|e| format!("invalid profile settings: {e}"))?;
    let vfo = vfo_range(image);
    let mut placed = 0;
    for sf in parse_schema(schema_json)? {
        let (Some(f), Some(value)) = (field(&sf.key), values.get(&sf.key)) else { continue };
        if let Some(bytes) = encode(f, &sf.options, value, &image[f.at..f.at + f.len], &vfo) {
            image[f.at..f.at + f.len].copy_from_slice(&bytes);
            placed += 1;
        }
    }
    Ok(placed)
}

/// The field's bytes holding `value`, or `None` to leave the radio's alone.
fn encode(
    f: &Field,
    options: &[String],
    value: &Value,
    now: &[u8],
    vfo: &std::ops::Range<u64>,
) -> Option<Vec<u8>> {
    let index = || value.as_str().and_then(|s| options.iter().position(|o| o == s));
    let masked = |mask: u8, x: u8| vec![(now[0] & !mask) | x];
    match f.kind {
        Kind::Choice { mask, values } => {
            let i = if options.is_empty() { usize::from(value.as_bool()?) } else { index()? };
            values.get(i).map(|&x| masked(mask, x))
        }
        Kind::Label { mask, values } => {
            let label = &options[index()?];
            values.iter().find(|(l, _)| l == label).map(|&(_, x)| masked(mask, x))
        }
        Kind::VfoFreq => {
            let hz = parse_hz(value.as_str()?)?;
            let mut out = vec![0u8; f.len];
            (vfo.contains(&hz) && put_digits(&mut out, hz / 10)).then_some(out)
        }
        Kind::VfoOffset => {
            let mut out = vec![0u8; f.len];
            put_digits(&mut out, parse_hz(value.as_str()?)? / 1000).then_some(out)
        }
        Kind::Tone => {
            let i = index()?;
            tone_value(&options[i], i, options).map(|t| t.to_le_bytes().to_vec())
        }
        Kind::Dtmf => {
            let code = value.as_str()?.trim();
            if code.is_empty() || code.len() > DTMF_DIGITS {
                return None;
            }
            // Radios leave old digits after the terminator: the same code is no change.
            if dtmf_text(now).eq_ignore_ascii_case(code) {
                return Some(now.to_vec());
            }
            let mut out = vec![0xFFu8; f.len];
            for (cell, c) in out.iter_mut().zip(code.bytes()) {
                *cell = DTMF_CHARS.iter().position(|&d| d == c.to_ascii_uppercase())? as u8;
            }
            Some(out)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radios::radtel_rt900::{family, IMAGE_LEN};
    use crate::seed::rt900_family_schema;

    #[test]
    fn schemas_and_table_agree() {
        let mut keys = std::collections::HashSet::new();
        for v in family() {
            for sf in parse_schema(rt900_family_schema(v.key)).unwrap() {
                let f = field(&sf.key).unwrap_or_else(|| panic!("{}: {}", v.key, sf.key));
                if let Kind::Label { values, .. } = f.kind {
                    for o in &sf.options {
                        assert!(values.iter().any(|(l, _)| l == o), "{}: {} {o}", v.key, sf.key);
                    }
                }
                keys.insert(sf.key);
            }
        }
        for f in FIELDS {
            assert!(keys.contains(f.key), "{} is on no model's form", f.key);
        }
    }

    /// A setting outside what its model writes would be reported and never sent.
    #[test]
    fn every_setting_lands_in_a_region_its_model_writes() {
        for v in family() {
            for sf in parse_schema(rt900_family_schema(v.key)).unwrap() {
                let f = field(&sf.key).unwrap();
                assert!(
                    v.regions.iter().flat_map(|r| r.iter()).any(|&(a, b)| a <= f.at && f.at + f.len <= b),
                    "{}: {} at 0x{:04X} is never written",
                    v.key,
                    sf.key,
                    f.at
                );
            }
        }
    }

    #[test]
    fn values_the_radio_cannot_take_leave_it_alone() {
        let schema = rt900_family_schema("radtel_rt900");
        let mut image = vec![0u8; IMAGE_LEN];
        image[RADIO_MODE_AT] = 0xFF;
        let n = apply_profile_settings(
            &mut image,
            schema,
            r#"{"pttid/0.code": "", "pttid/1.code": "12Z", "pttid/2.code": "123456", "vfo.a.freq": "600.0",
                "settings_sql": "12", "settings_tot": "90 seconds"}"#,
        )
        .unwrap();
        assert_eq!(n, 0);
        image[RADIO_MODE_AT] = 0;
        assert!(image.iter().all(|&b| b == 0));
        // Super mode tunes to 1000 MHz.
        image[RADIO_MODE_AT] = 0x56;
        let set = r#"{"vfo.a.freq": "927.5"}"#;
        assert_eq!(apply_profile_settings(&mut image, schema, set).unwrap(), 1);
        assert_eq!(&image[0x8000..0x8008], &[9, 2, 7, 5, 0, 0, 0, 0]);
    }

    #[test]
    fn the_time_out_list_is_the_models_own() {
        for (model, label) in [("radtel_rt900", "60 seconds"), ("radtel_rt910", "30 seconds")] {
            let mut image = vec![0u8; IMAGE_LEN];
            let set = json!({ "settings_tot": label }).to_string();
            apply_profile_settings(&mut image, rt900_family_schema(model), &set).unwrap();
            assert_eq!(image[0x9005], 2, "{model}");
        }
    }

    #[test]
    fn tones_dtmf_and_the_inverted_switch_store_what_the_radio_reads() {
        let schema = rt900_family_schema("radtel_rt900bt");
        let mut image = vec![0u8; IMAGE_LEN];
        let set = json!({"vfo.a.rxtone": "D023I", "vfo.a.txtone": "88.5Hz", "vfo.b.rxtone": "D754N",
                         "pttid/0.code": "1A*#", "settings_fmradio": true, "vfo.a.offset": "0.6"});
        assert_eq!(apply_profile_settings(&mut image, schema, &set.to_string()).unwrap(), 6);
        assert_eq!(&image[0x8008..0x800C], &[0x6A, 0, 0x75, 0x03]);
        assert_eq!(&image[0x8028..0x802A], &[0x69, 0]);
        assert_eq!(&image[0xA020..0xA026], &[1, 10, 14, 15, 0xFF, 0xFF]);
        assert_eq!(image[0x9019], 0, "0 lets the FM radio run");
        assert_eq!(&image[0x8014..0x801A], &[0, 0, 0, 6, 0, 0]);
        let back = decode_settings_from_image(&image, schema).unwrap();
        for (k, v) in set.as_object().unwrap() {
            let want = if k == "vfo.a.offset" { json!("0.600000") } else { v.clone() };
            assert_eq!(back[k], want, "{k}");
        }
    }
}
