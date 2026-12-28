//! UV-25X2 / KT8900 family non-channel settings: read out of, and written
//! into, the clone image.
//!
//! The tables in `settings_table.rs` and each model's form schema come from one
//! run of `scripts/btech_uv25x2_family/gen_settings.py`, which measures CHIRP's
//! own `set_settings` and applies what the makers' programmers say differently.
//!
//! A write is a patch. A key the profile does not carry, a blank text field, a
//! label the schema does not list and a VFO frequency outside the radio's bands
//! all leave the radio's bytes as read.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::radios::baofeng_uv17pro::backup_name;
use crate::radios::baofeng_uv17pro::settings::{
    digits, format_hz, parse_hz, parse_schema, put_digits,
};
use crate::radios::driver::{SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter};

use super::settings_table::{Field, Kind, COLOR, MONO};
use super::{display_char, open_port, read_session, write_changed, BtechUv25x2, Layout, Open, Variant};

/// The character each stored DTMF value is, 0x00 first (CHIRP
/// `LIST_DTMF_VALUES`; the makers' programmers show the same).
const DTMF_CHARS: &[u8; 16] = b"D1234567890*#ABC";

/// CHIRP's DCS codes: the 104 standard ones and 645, in order. A stored tone of
/// 1-105 is one of these normal, 106-210 inverted.
const DCS_COUNT: u16 = 105;

/// The FM presets CHIRP accepts, in Hz.
const FM_BAND: std::ops::RangeInclusive<u64> = 87_500_000..=108_000_000;

impl SettingsReader for BtechUv25x2 {
    /// One session: the image read doubles as the backup.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let (_, image) = read_session(&mut || open_port(port), self.0)?;
        let settings = decode_settings_from_image(self.0, &image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for BtechUv25x2 {
    /// The profile's settings alone, channels untouched: download and back up,
    /// apply, write the blocks that changed, read back and compare.
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &std::path::Path,
    ) -> Result<SettingsWriteReport, String> {
        write_settings(self.0, &mut || open_port(port), settings, schema_json, backup_dir)
    }
}

pub(crate) fn write_settings(
    v: &Variant,
    open: Open,
    settings: &Value,
    schema_json: &str,
    backup_dir: &std::path::Path,
) -> Result<SettingsWriteReport, String> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup_path = backup_dir.join(backup_name(v.file_prefix, "presettings", "", &stamp));
    let (_, base) = read_session(open, v)?;
    std::fs::write(&backup_path, &base)
        .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

    let mut image = base.clone();
    let settings_json =
        serde_json::to_string(settings).map_err(|e| format!("invalid profile settings: {e}"))?;
    let fields_written = apply_profile_settings(v, &mut image, schema_json, &settings_json)?;
    let restore_hint = |e: String| {
        crate::radios::driver::with_restore_hint(
            e,
            &backup_path,
            "Restore it with \"Restore backup…\" in the Program dialog and pick that file.",
        )
    };
    let (verified, note) = write_changed(open, v, &base, &image, restore_hint)?;
    Ok(SettingsWriteReport {
        fields_written,
        verified: Some(verified),
        note,
        backup_path: backup_path.to_string_lossy().to_string(),
        expected_path: None,
        windows_written: Vec::new(),
    })
}

fn table(v: &Variant) -> &'static [Field] {
    match v.layout {
        Layout::Color => COLOR,
        Layout::Mono => MONO,
    }
}

fn field(v: &Variant, key: &str) -> Option<&'static Field> {
    table(v).iter().find(|f| f.key == key)
}

/// Every schema field read out of an image. A byte that is not one of the
/// field's values comes back `null` (blank in the form), never a guess.
pub(crate) fn decode_settings_from_image(
    v: &Variant,
    image: &[u8],
    schema_json: &str,
) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for sf in parse_schema(schema_json)? {
        if let Some(f) = field(v, &sf.key) {
            let raw = image.get(f.at..f.at + f.len).ok_or("the image is too short")?;
            out.insert(sf.key, decode(f, &sf.options, raw));
        }
    }
    Ok(Value::Object(out))
}

fn decode(f: &Field, options: &[String], raw: &[u8]) -> Value {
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
        Kind::Number { min, max } => {
            if (min..=max).contains(&raw[0]) { json!(raw[0]) } else { Value::Null }
        }
        Kind::VfoFreq => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 10))),
        Kind::VfoOffset => digits(raw).map_or(Value::Null, |n| json!(format_hz(n * 1000))),
        // An empty preset is a blank field, not a station on 0 MHz.
        Kind::FmFreq => match digits(raw) {
            Some(n) if n > 0 => json!(format!("{}.{}", n / 100_000, n % 100_000 / 10_000)),
            _ => json!(""),
        },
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
        Kind::Text => json!(text(raw)),
    }
}

/// The digits up to the first byte that is not one.
fn dtmf_text(raw: &[u8]) -> String {
    raw.iter().map_while(|&b| DTMF_CHARS.get(b as usize).map(|&c| c as char)).collect()
}

/// Characters with the padding, 0xFF or space, off the end.
fn text(raw: &[u8]) -> String {
    raw.iter()
        .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' })
        .collect::<String>()
        .trim_end()
        .to_string()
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

/// Apply the profile's values to `image`. Returns how many fields were placed.
pub(crate) fn apply_profile_settings(
    v: &Variant,
    image: &mut [u8],
    schema_json: &str,
    settings_json: &str,
) -> Result<usize, String> {
    let values: HashMap<String, Value> =
        serde_json::from_str(settings_json).map_err(|e| format!("invalid profile settings: {e}"))?;
    let mut placed = 0;
    for sf in parse_schema(schema_json)? {
        let (Some(f), Some(value)) = (field(v, &sf.key), values.get(&sf.key)) else { continue };
        if let Some(bytes) = encode(v, f, &sf.options, value, &image[f.at..f.at + f.len]) {
            image[f.at..f.at + f.len].copy_from_slice(&bytes);
            placed += 1;
        }
    }
    Ok(placed)
}

/// The field's bytes holding `value`, or `None` to leave the radio's alone.
fn encode(v: &Variant, f: &Field, options: &[String], value: &Value, now: &[u8]) -> Option<Vec<u8>> {
    let index = || value.as_str().and_then(|s| options.iter().position(|o| o == s));
    let masked = |mask: u8, x: u8| vec![(now[0] & !mask) | x];
    let mut out = vec![0u8; f.len];
    match f.kind {
        Kind::Choice { mask, values } => {
            let i = if options.is_empty() { usize::from(value.as_bool()?) } else { index()? };
            values.get(i).map(|&x| masked(mask, x))
        }
        Kind::Label { mask, values } => {
            let label = &options[index()?];
            values.iter().find(|(l, _)| l == label).map(|&(_, x)| masked(mask, x))
        }
        Kind::Number { min, max } => {
            let n = u8::try_from(value.as_u64()?).ok()?;
            (min..=max).contains(&n).then(|| vec![n])
        }
        Kind::VfoFreq => {
            let hz = parse_hz(value.as_str()?)?;
            let mhz = hz as f64 / 1e6;
            let tunes = v.bands.iter().any(|&(lo, hi)| (lo..hi).contains(&mhz));
            (tunes && put_digits(&mut out, hz / 10)).then_some(out)
        }
        Kind::VfoOffset => put_digits(&mut out, parse_hz(value.as_str()?)? / 1000).then_some(out),
        // "0" empties the preset, as in CHIRP; blank leaves it.
        Kind::FmFreq => {
            let hz = parse_hz(value.as_str()?)?;
            ((hz == 0 || FM_BAND.contains(&hz)) && put_digits(&mut out, hz / 10)).then_some(out)
        }
        Kind::Tone => {
            let i = index()?;
            tone_value(&options[i], i, options).map(|t| t.to_le_bytes().to_vec())
        }
        Kind::Dtmf => {
            let code = value.as_str()?.trim();
            if code.is_empty() || code.len() > f.len {
                return None;
            }
            // Whatever follows the terminator stays: the same code is no change.
            if dtmf_text(now).eq_ignore_ascii_case(code) {
                return Some(now.to_vec());
            }
            out.fill(0xFF);
            for (cell, c) in out.iter_mut().zip(code.bytes()) {
                *cell = DTMF_CHARS.iter().position(|&d| d == c.to_ascii_uppercase())? as u8;
            }
            Some(out)
        }
        Kind::Text => {
            let s = value.as_str()?.trim_end();
            if s.is_empty() || s.chars().count() > f.len {
                return None;
            }
            // Padding differs between tools (0xFF, space): the same text is no change.
            if text(now) == s {
                return Some(now.to_vec());
            }
            out.fill(b' ');
            for (cell, c) in out.iter_mut().zip(s.chars()) {
                *cell = display_char(c);
            }
            Some(out)
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::radios::btech_uv25x2::{family, IMAGE_LEN, WRITE_END};
    use crate::seed::btech_uv25x2_family_schema;

    #[test]
    fn schemas_and_tables_agree() {
        let mut keys = std::collections::HashSet::new();
        for v in family() {
            for sf in parse_schema(btech_uv25x2_family_schema(v.key)).unwrap() {
                let f = field(v, &sf.key).unwrap_or_else(|| panic!("{}: {}", v.key, sf.key));
                match f.kind {
                    Kind::Label { values, .. } => {
                        for o in &sf.options {
                            assert!(values.iter().any(|(l, _)| l == o), "{}: {} {o}", v.key, sf.key);
                        }
                    }
                    Kind::Choice { values, .. } => {
                        let n = if sf.options.is_empty() { 2 } else { sf.options.len() };
                        assert_eq!(values.len(), n, "{}: {}", v.key, sf.key);
                    }
                    _ => {}
                }
                // A setting outside what a write sends would be reported and never sent.
                assert!(f.at + f.len <= WRITE_END, "{}: {}", v.key, sf.key);
                keys.insert((v.layout, sf.key));
            }
        }
        for (layout, t) in [(Layout::Color, COLOR), (Layout::Mono, MONO)] {
            for f in t {
                assert!(keys.contains(&(layout, f.key.to_string())), "{} is on no form", f.key);
            }
        }
    }

    #[test]
    fn no_setting_reaches_a_memory_or_the_stun_state() {
        for t in [COLOR, MONO] {
            for f in t {
                assert!(f.at >= 0x0E00 && !(0x1000..0x1C80).contains(&f.at), "{}", f.key);
                // 0x2AF3 holds the stunned state, transmit and receive.
                assert!(!(f.at..f.at + f.len).contains(&0x2AF3), "{}", f.key);
            }
        }
    }

    #[test]
    fn values_the_radio_cannot_take_leave_it_alone() {
        for (key, set) in [
            (
                "btech_uv25x2",
                r#"{"dtmf_code_1_code": "", "dtmf_code_2_code": "12Z", "dtmf.ani": "123456", "vfo.a.freq": "222.0",
                    "settings.sql": "10", "settings.mgain": 128, "poweron_msg.line1": "", "poweron_msg.line2": "TOO LONG!"}"#,
            ),
            (
                "waccom_mini8900",
                r#"{"fm_presets_1_freq": "", "fm_presets_2_freq": "87.4", "vfo.b.freq": "481.0", "settings.prich": 200}"#,
            ),
        ] {
            let v = family().into_iter().find(|v| v.key == key).unwrap();
            let mut image = vec![0u8; IMAGE_LEN];
            let n = apply_profile_settings(v, &mut image, btech_uv25x2_family_schema(key), set).unwrap();
            assert_eq!(n, 0, "{key}");
            assert!(image.iter().all(|&b| b == 0), "{key}");
        }
    }

    #[test]
    fn text_tones_and_codes_go_in_as_the_radio_stores_them() {
        let v = family().into_iter().find(|v| v.key == "btech_uv25x4").unwrap();
        let schema = btech_uv25x2_family_schema(v.key);
        let mut image = vec![0xFFu8; IMAGE_LEN];
        let set = json!({"vfo.a.rxtone": "D023I", "vfo.a.txtone": "88.5Hz", "vfo.d.txtone": "D754N",
                         "dtmf_code_1_code": "1a0D*#", "poweron_msg.line1": "ww8l/m", "vfo.b.freq": "223.5",
                         "vfo.a.offset": "0.6"});
        assert_eq!(apply_profile_settings(v, &mut image, schema, &set.to_string()).unwrap(), 7);
        assert_eq!(&image[0x0F10..0x0F14], &[0x6A, 0, 0x75, 0x03], "receive tone first");
        assert_eq!(&image[0x0F72..0x0F74], &[0x69, 0]);
        assert_eq!(&image[0x2900..0x2907], &[1, 0x0D, 0x0A, 0, 0x0B, 0x0C, 0xFF]);
        assert_eq!(&image[0x0F80..0x0F88], b"WW8L M  ");
        assert_eq!(&image[0x0F20..0x0F28], &[2, 2, 3, 5, 0, 0, 0, 0]);
        assert_eq!(&image[0x0F08..0x0F0E], &[0, 0, 0, 6, 0, 0]);
        let back = decode_settings_from_image(v, &image, schema).unwrap();
        assert_eq!(back["dtmf_code_1_code"], "1A0D*#");
        assert_eq!(back["poweron_msg.line1"], "WW8L M");
        assert_eq!(back["vfo.d.txtone"], "D754N");
        assert_eq!(back["settings.sql"], Value::Null, "0xFF is not a squelch level");
    }

    #[test]
    fn the_multi_receive_list_is_the_models_own() {
        // The QYT list has no M+A+B+D, so its later entries sit one lower.
        for (key, setting, want) in
            [("btech_uv25x4", "settings.tmr", 15), ("qyt_kt7900d", "settings.tmr15", 14)]
        {
            let v = family().into_iter().find(|v| v.key == key).unwrap();
            let mut image = vec![0u8; IMAGE_LEN];
            let set = json!({ setting: "A+B+C+D" }).to_string();
            apply_profile_settings(v, &mut image, btech_uv25x2_family_schema(key), &set).unwrap();
            assert_eq!(image[0x0E00], want, "{key}");
        }
    }

    #[test]
    fn unchanged_text_and_codes_keep_their_padding() {
        let v = family().into_iter().find(|v| v.key == "qyt_kt8900").unwrap();
        let schema = btech_uv25x2_family_schema(v.key);
        let mut image = vec![0u8; IMAGE_LEN];
        image[0x0EC0..0x0EC6].copy_from_slice(b"HI\xFF\xFF\xFF\xFF");
        image[0x2900..0x2904].copy_from_slice(&[1, 2, 0xFF, 7]);
        let before = image.clone();
        let set = json!({"poweron_msg.line1": "HI", "dtmf_code_1_code": "12"}).to_string();
        assert_eq!(apply_profile_settings(v, &mut image, schema, &set).unwrap(), 2);
        assert_eq!(image, before);
    }
}
