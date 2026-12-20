//! TD-H8 family non-channel settings: read out of, and written into, the
//! clone image.
//!
//! The tables in `settings_table.rs` and each model's form schema come from one
//! run of `scripts/tidradio_tdh8_family/gen_settings.py`, which measured what
//! CHIRP's `tdh8.py` writes for every option. The encoder writes exactly that
//! (the oracle proves it); where it departs, it says so:
//!
//! - a blank text field (power-on message, DTMF code) leaves the radio's bytes
//!   alone. CHIRP writes it as spaces / 0xFF; a blank field here is "not set",
//!   not a value (the same rule as the Baofeng families);
//! - a select label the schema does not list is left alone;
//! - a DTMF code read back with a gap in it (a digit after a 0xFF) decodes as
//!   blank, so it is never rewritten without the gap.
//!
//! The write is a patch: a key the profile does not carry stays as read.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::radios::driver::{SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter};
use crate::radios::tidradio_tdh3 as tdh3;

use super::settings_table::{Field, Kind};
use super::{backup_filename, download, ident, write_and_verify, TidradioTdh8, Variant};

/// The DTMF digits CHIRP's `dtmfcharsani` allows: stored as their value.
const DTMF_CHARS: &[u8] = b"0123456789ABCD";
/// The digits a [`Kind::DtmfLen`] code may hold.
const DTMF_LEN_CHARS: &[u8] = b"0123456789ABCD*#";

impl SettingsReader for TidradioTdh8 {
    /// One session: the image read doubles as the backup.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let mut p = tdh3::open_port(port)?;
        let id = ident(&mut *p, self.0)?;
        let image = download(&mut *p, self.0, &id)?;
        let settings = decode_settings_from_image(self.0, &image, schema_json)?;
        Ok(SettingsCapture { settings, backup: image, backup_ext: "img" })
    }
}

impl SettingsWriter for TidradioTdh8 {
    /// The profile's settings alone, channels untouched: download and back up,
    /// apply, write the range (channels inside it go back as read), read back
    /// and compare.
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
        let mut p = tdh3::open_port(port)?;
        let id = ident(&mut *p, v)?;
        let base = download(&mut *p, v, &id)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let mut image = base.clone();
        let settings_json =
            serde_json::to_string(settings).map_err(|e| format!("invalid profile settings: {e}"))?;
        let rejected = rejected_settings(schema_json, settings, |one| {
            apply_profile_settings_for(v, &mut base.clone(), schema_json, one)
        })?;
        let fields_written = apply_profile_settings_for(v, &mut image, schema_json, &settings_json)?;
        let report = |verified, note| SettingsWriteReport {
            fields_written,
            verified: Some(verified),
            note: with_rejected(note, &rejected),
            backup_path: backup_path.to_string_lossy().to_string(),
            expected_path: None,
            windows_written: Vec::new(),
        };
        if image == base {
            return Ok(report(
                true,
                Some(
                    if rejected.is_empty() {
                        "every setting already matched the radio — nothing was written"
                    } else {
                        "every other setting already matched the radio — nothing was written."
                    }
                    .into(),
                ),
            ));
        }
        let restore_hint = |e: String| {
            crate::radios::driver::with_restore_hint(
                e,
                &backup_path,
                "Restore it with \"Restore backup…\" in the Program dialog and pick that file.",
            )
        };
        let (ok, note) = write_and_verify(&mut *p, v, &image).map_err(restore_hint)?;
        Ok(report(ok, note))
    }
}

fn field(v: &Variant, key: &str) -> Option<&'static Field> {
    v.layout.fields.iter().find(|f| f.key == key)
}

/// The schema's fields that are not section headers, with their options.
struct SchemaField {
    key: String,
    options: Vec<String>,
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
pub(crate) fn decode_settings_from_image(
    v: &Variant,
    image: &[u8],
    schema_json: &str,
) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for sf in parse_schema(schema_json)? {
        let Some(f) = field(v, &sf.key) else { continue };
        out.insert(sf.key.clone(), read_value(image, f, &sf.options));
    }
    Ok(Value::Object(out))
}

pub(crate) fn read_value(image: &[u8], f: &Field, options: &[String]) -> Value {
    let raw = &image[f.at..f.at + f.len];
    match f.kind {
        Kind::Choice { mask, values } => {
            let Some(i) = values.iter().position(|&x| x == raw[0] & mask) else {
                return Value::Null;
            };
            if options.is_empty() {
                // A switch: options false, true.
                json!(i == 1)
            } else {
                options.get(i).map_or(Value::Null, |o| json!(o))
            }
        }
        Kind::Dtmf => {
            let used = raw.iter().position(|&b| b == 0xFF).unwrap_or(raw.len());
            if raw[used..].iter().any(|&b| b != 0xFF) {
                return Value::Null; // a gap: see the module notes
            }
            let digits: Option<String> = raw[..used]
                .iter()
                .map(|&b| DTMF_CHARS.get(b as usize).map(|&c| c as char))
                .collect();
            digits.map_or(Value::Null, |s| json!(s))
        }
        Kind::DtmfLen => {
            let (cells, used) = (&raw[..raw.len() - 1], raw[raw.len() - 1] as usize);
            if used == 0 || raw.iter().all(|&b| b == 0xFF) {
                return json!("");
            }
            if used > cells.len() {
                return Value::Null; // digits with no length: the radio has no code here
            }
            let digits: Option<String> = cells[..used]
                .iter()
                .map(|&b| DTMF_LEN_CHARS.get(b as usize).map(|&c| c as char))
                .collect();
            digits.map_or(Value::Null, |s| json!(s))
        }
        // Printable ASCII padded with spaces is the text, trailing spaces off
        // (writing it back pads it the same way). Nothing printable at all —
        // a factory 0x00 / 0xFF fill — is blank. Text mixed with other bytes
        // comes back null: shown, it could only be rewritten without them.
        Kind::Text => {
            let printable = |b: &u8| (0x20..0x7F).contains(b);
            // A TD-H3 or TD-H3 Plus may hold text padded with zeros instead.
            let end = raw.iter().rposition(|&b| b != 0x00).map_or(0, |i| i + 1);
            let raw = &raw[..end];
            if raw.iter().all(printable) {
                json!(String::from_utf8_lossy(raw).trim_end())
            } else if raw.iter().all(|b| *b == 0x20 || !printable(b)) {
                json!("")
            } else {
                Value::Null
            }
        }
    }
}

// ============================================================
// Encode
// ============================================================

/// Apply the profile's values to `image`. Returns how many of the profile's
/// fields this encoder placed (changed, or already as asked).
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
        let (Some(f), Some(value)) = (field(v, &sf.key), values.get(&sf.key)) else { continue };
        if put(image, f, &sf.options, value) {
            placed += 1;
        }
    }
    Ok(placed)
}

/// The profile's values the encoder will not place (a DTMF code with a dash in
/// it, text outside ASCII), each with its label, so a write can say which fields
/// stayed as the radio had them. `apply` runs the encoder on a copy of the image.
pub(crate) fn rejected_settings(
    schema_json: &str,
    settings: &Value,
    apply: impl Fn(&str) -> Result<usize, String>,
) -> Result<Vec<String>, String> {
    let schema: Value =
        serde_json::from_str(schema_json).map_err(|e| format!("invalid settings schema: {e}"))?;
    let mut out = Vec::new();
    for f in schema.as_array().into_iter().flatten() {
        let Some(key) = f.get("key").and_then(Value::as_str) else { continue };
        let Some(value) = settings.get(key) else { continue };
        // Blank is "leave the radio alone".
        if value.is_null() || value.as_str().is_some_and(|s| s.trim().is_empty()) {
            continue;
        }
        if apply(&json!({ key: value }).to_string())? == 0 {
            let label = f.get("label").and_then(Value::as_str).unwrap_or(key);
            out.push(format!("{label} ({value} cannot be stored on this radio)"));
        }
    }
    Ok(out)
}

/// A write's note with the rejected settings after it.
pub(crate) fn with_rejected(note: Option<String>, rejected: &[String]) -> Option<String> {
    match (note, crate::radios::settings_bounds::note_line_with(&[], rejected)) {
        (Some(n), Some(r)) => Some(format!("{n} {r}")),
        (n, r) => n.or(r),
    }
}

pub(crate) fn put(image: &mut [u8], f: &Field, options: &[String], value: &Value) -> bool {
    let at = f.at;
    match f.kind {
        Kind::Choice { mask, values } => {
            let i = if options.is_empty() {
                value.as_bool().map(usize::from)
            } else {
                value.as_str().and_then(|s| options.iter().position(|o| o == s))
            };
            match i.and_then(|i| values.get(i)) {
                Some(&x) => {
                    image[at] = (image[at] & !mask) | x;
                    true
                }
                None => false,
            }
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
        Kind::DtmfLen => {
            let Some(code) = value.as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                return false;
            };
            if code.len() > f.len - 1 {
                return false;
            }
            let mut out = vec![0xFFu8; f.len];
            out[f.len - 1] = code.len() as u8;
            for (i, c) in code.bytes().enumerate() {
                match DTMF_LEN_CHARS.iter().position(|&d| d == c.to_ascii_uppercase()) {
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
            if text.len() > f.len || !text.bytes().all(|b| (0x20..0x7F).contains(&b)) {
                return false;
            }
            // The same text, however it is padded, is left as the radio has it.
            if read_value(image, f, options).as_str() == Some(text.trim_end()) {
                return true;
            }
            let mut out = vec![b' '; f.len];
            out[..text.len()].copy_from_slice(text.as_bytes());
            image[at..at + f.len].copy_from_slice(&out);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radios::tidradio_tdh8::{family, LAYOUT_H3, TDH8};

    #[test]
    fn every_schema_key_is_in_its_layouts_table() {
        for v in family() {
            let schema = crate::seed::tdh8_family_schema(v.key);
            for sf in parse_schema(schema).unwrap() {
                assert!(field(v, &sf.key).is_some(), "{}: {} has no table entry", v.key, sf.key);
            }
        }
    }

    #[test]
    fn every_table_key_is_on_some_model() {
        for v in family() {
            let keys: Vec<String> = family()
                .into_iter()
                .filter(|w| std::ptr::eq(w.layout, v.layout))
                .flat_map(|w| parse_schema(crate::seed::tdh8_family_schema(w.key)).unwrap())
                .map(|sf| sf.key)
                .collect();
            for f in v.layout.fields {
                assert!(keys.iter().any(|k| k == f.key), "{}: {} is on no form", v.layout.name, f.key);
            }
        }
    }

    #[test]
    fn select_option_counts_match_the_measured_values() {
        for v in family() {
            for sf in parse_schema(crate::seed::tdh8_family_schema(v.key)).unwrap() {
                let f = field(v, &sf.key).unwrap();
                if let Kind::Choice { values, .. } = f.kind {
                    // A list may be longer on one model of a layout than on
                    // another (the TD-H8 HAM's step adds 50 kHz from TIDRADIO's
                    // programmer); the table carries the longest, and a shorter
                    // list is its prefix. Every option must have a value.
                    let n = if sf.options.is_empty() { 2 } else { sf.options.len() };
                    assert!(n <= values.len(), "{}: {}", v.key, sf.key);
                    // ...and some model on the layout offers every value.
                    let longest = family()
                        .into_iter()
                        .filter(|w| std::ptr::eq(w.layout, v.layout))
                        .flat_map(|w| parse_schema(crate::seed::tdh8_family_schema(w.key)).unwrap())
                        .filter(|o| o.key == sf.key)
                        .map(|o| if o.options.is_empty() { 2 } else { o.options.len() })
                        .max()
                        .unwrap();
                    assert_eq!(longest, values.len(), "{}: {}", v.layout.name, sf.key);
                }
            }
        }
    }

    /// The H3 layout is the TD-H3's, whose settings were checked against real
    /// TD-H3 backups (`tidradio_tdh3::settings`, hand-written from CHIRP). The
    /// keys both tables carry must name the same bits — a free cross-check of
    /// the measured table against the one radio of this family on a desk here.
    #[test]
    fn the_h3_table_agrees_with_the_td_h3_driver() {
        let image = vec![0u8; LAYOUT_H3.image_len()];
        let mut checked = 0;
        for key in ["squelch", "ligcon", "voxgain", "voxdelay", "scanmode", "ponmsg", "save",
                    "breathled", "mdfa", "mdfb", "btnvoice", "voiceprompt", "keyautolock", "dbrx"]
        {
            let f = LAYOUT_H3.fields.iter().find(|f| f.key == key).unwrap();
            let Kind::Choice { mask, values } = f.kind else { panic!("{key}") };
            for (i, &x) in values.iter().enumerate() {
                let mut ours = image.clone();
                ours[f.at] = x;
                let label = if key == "btnvoice" || key == "voiceprompt" || key == "keyautolock"
                    || key == "dbrx"
                {
                    json!(i == 1)
                } else {
                    json!(i)
                };
                let mut theirs = image.clone();
                let schema = format!(
                    r#"[{{"key": "{key}", "type": "{}"}}]"#,
                    if label.is_boolean() { "boolean" } else { "number" }
                );
                tdh3::settings::apply_profile_settings(
                    &mut theirs,
                    &schema,
                    &json!({ key: label }).to_string(),
                )
                .unwrap();
                assert_eq!(theirs[f.at] & mask, ours[f.at], "{key} option {i}");
                checked += 1;
            }
        }
        assert!(checked > 40);
    }

    #[test]
    fn blank_text_and_unknown_labels_leave_the_image_alone() {
        let schema = crate::seed::tdh8_family_schema(TDH8.key);
        let mut image = vec![0x5Au8; LAYOUT_H3.image_len().max(TDH8.layout.image_len())];
        let before = image.clone();
        let n = apply_profile_settings_for(
            &TDH8,
            &mut image,
            schema,
            r#"{"icode": "", "poweron_msg.msg1": "  ", "squelch": "Nope", "group1": "12*"}"#,
        )
        .unwrap();
        assert_eq!(n, 0);
        assert_eq!(image, before);
    }

    #[test]
    fn a_switch_and_an_inverted_switch_round_trip() {
        let schema = crate::seed::tdh8_family_schema(TDH8.key);
        let mut image = vec![0u8; TDH8.layout.image_len()];
        apply_profile_settings_for(&TDH8, &mut image, schema, r#"{"sync": true, "dbrx": true}"#)
            .unwrap();
        // CHIRP stores `sync` inverted: true is the bit CLEAR.
        assert_eq!(image[0x0CAA] & 0x40, 0x00);
        assert_eq!(image[0x0CAB] & 0x04, 0x04);
        let back = decode_settings_from_image(&TDH8, &image, schema).unwrap();
        assert_eq!(back["sync"], json!(true));
        assert_eq!(back["dbrx"], json!(true));
    }

    #[test]
    fn decode_then_encode_is_a_no_op_on_chirps_images() {
        let Ok(chirp) = std::env::var("CHIRP_SRC") else { return };
        let images = [
            ("tidradio_tdh8", "TIDRADIO_TD-H8.img"),
            ("tidradio_tdh8ham", "TIDRADIO_TD-H8-HAM.img"),
            ("tidradio_tdh8g3", "TIDRADIO_TD-H8-HAM_G3.img"),
            ("tidradio_tdh8g3ham", "TIDRADIO_TD-H8-HAM_G3.img"),
            ("radtel_rt730", "Radtel_RT-730.img"),
        ];
        for (key, file) in images {
            let v = family().into_iter().find(|v| v.key == key).unwrap();
            let path = std::path::Path::new(&chirp).join("tests/images").join(file);
            let Ok(bytes) = std::fs::read(path) else { continue };
            let image = bytes[..v.layout.image_len()].to_vec();
            let schema = crate::seed::tdh8_family_schema(key);
            let decoded = decode_settings_from_image(v, &image, schema).unwrap();
            let mut again = image.clone();
            apply_profile_settings_for(v, &mut again, schema, &decoded.to_string()).unwrap();
            assert!(again == image, "{key}: re-encoding its own settings changed the image");
        }
    }
}
