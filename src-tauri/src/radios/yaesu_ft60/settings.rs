//! FT-60 settings: read out of, and written into, the clone image.
//!
//! The table (`settings_table.rs`) and the form schema come from one run of
//! `scripts/yaesu_ft60/gen_settings.py`: CHIRP's bit positions, the manual's
//! menu names. The encoder writes what CHIRP's `set_settings` writes, byte for
//! byte (the oracle proves it), except where KC8UNJ's FT-60 Commander and a
//! second source both disagree with CHIRP — RF SQL's nine values, I.NET's
//! OFF = 0 — and BCLO, which the two put on different bits, is withheld (the
//! generator's notes and `docs/radios/yaesu-ft60.md`). Beyond that:
//!
//! - a stored value the form cannot show (I.NET stored 1, LOCK stored 0, an
//!   RF SQL of 9, BEEP's SC-without-KEY pairing, a DTMF cell past `#`) reads blank —
//!   never as a guess — and a blank leaves the radio's bytes alone;
//! - a value that reads back as what the image already holds is not
//!   rewritten, so a profile read off a radio re-encodes to that radio's bytes.
//!
//! The write is a patch: a key the profile does not carry stays as read.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::layout::{DTMF_AT, DTMF_COUNT, DTMF_LEN, MBS_AT, SETTINGS_BASE, SETTINGS_END};
use super::settings_table::{Field, Kind, FIELDS};

/// The settings block, the bank-link word and the DTMF memories: nothing
/// else. Checked at compile time.
const _: () = {
    let mut i = 0;
    while i < FIELDS.len() {
        let f = &FIELDS[i];
        assert!(
            (f.at >= SETTINGS_BASE && f.at <= SETTINGS_END)
                || f.at == MBS_AT
                || f.at == MBS_AT + 1
                || (f.at >= DTMF_AT && f.at < DTMF_AT + DTMF_COUNT * DTMF_LEN)
        );
        i += 1;
    }
};

/// CHIRP `DTMF_CHARS`: one index per cell.
const DTMF_CHARS: &[u8; 16] = b"0123456789ABCD*#";
const BEEP_AT: usize = 0x3A;
const BEEP_KEY: u8 = 0x08;
const BEEP_SC: u8 = 0x20;

pub(crate) fn not_written(refused: &[String]) -> Option<String> {
    (!refused.is_empty()).then(|| format!("Not written: {}.", refused.join("; ")))
}

fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

pub(crate) struct SchemaField {
    pub key: String,
    pub label: String,
    pub ty: String,
    pub options: Vec<String>,
}

pub(crate) fn parse_schema(schema_json: &str) -> Result<Vec<SchemaField>, String> {
    let schema: Value = serde_json::from_str(schema_json).map_err(|e| format!("invalid settings schema: {e}"))?;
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
            Some(SchemaField { key, label, ty, options })
        })
        .collect())
}

fn mask(width: u8) -> u8 {
    ((1u16 << width) - 1) as u8
}

// ============================================================
// Decode
// ============================================================

pub(crate) fn decode_settings(image: &[u8], schema_json: &str) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for sf in parse_schema(schema_json)? {
        let Some(f) = field(&sf.key) else { continue };
        out.insert(sf.key.clone(), read_value(image, f, &sf));
    }
    Ok(Value::Object(out))
}

fn read_value(image: &[u8], f: &Field, sf: &SchemaField) -> Value {
    match f.kind {
        Kind::Bits { shift, width } => {
            let raw = (image[f.at] >> shift) & mask(width);
            if sf.ty == "boolean" {
                return json!(raw != 0);
            }
            raw.checked_sub(f.bias)
                .and_then(|i| sf.options.get(i as usize))
                .map_or(Value::Null, |o| json!(o))
        }
        Kind::Map { shift, width, values } => {
            let raw = (image[f.at] >> shift) & mask(width);
            values
                .iter()
                .position(|&v| v == raw)
                .and_then(|i| sf.options.get(i))
                .map_or(Value::Null, |o| json!(o))
        }
        Kind::Beep => {
            let b = image[BEEP_AT];
            let idx = match (b & BEEP_KEY != 0, b & BEEP_SC != 0) {
                (false, false) => 0,
                (true, false) => 1,
                (true, true) => 2,
                (false, true) => return Value::Null,
            };
            sf.options.get(idx).map_or(Value::Null, |o| json!(o))
        }
        Kind::Dtmf => {
            let mut s = String::new();
            for &c in &image[f.at..f.at + DTMF_LEN] {
                if c == 0xFF {
                    break;
                }
                match DTMF_CHARS.get(c as usize) {
                    Some(&ch) => s.push(ch as char),
                    None => return Value::Null,
                }
            }
            json!(s)
        }
    }
}

// ============================================================
// Encode
// ============================================================

/// Apply the profile's values to `image`. Returns how many fields were placed
/// (written, or already as asked) and one note per value not written.
pub(crate) fn apply_settings(image: &mut [u8], schema_json: &str, settings: &Value) -> Result<(usize, Vec<String>), String> {
    let values: HashMap<String, Value> = match settings {
        Value::Object(m) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Value::Null => HashMap::new(),
        _ => return Err("profile settings are not an object".into()),
    };
    let mut placed = 0;
    let mut notes = Vec::new();
    for sf in parse_schema(schema_json)? {
        let Some(f) = field(&sf.key) else { continue };
        // Blank is "not set": the radio keeps its own (#128). An empty DTMF
        // memory is blank too — clearing one is not offered.
        let Some(value) =
            values.get(&sf.key).filter(|v| !v.is_null() && !v.as_str().is_some_and(|s| s.trim().is_empty()))
        else {
            continue;
        };
        if read_value(image, f, &sf) == *value || put(image, f, &sf, value) {
            placed += 1;
        } else {
            let shown = value.as_str().map_or_else(|| value.to_string(), |s| format!("\"{s}\""));
            let why = match (f.kind, sf.ty.as_str()) {
                (Kind::Dtmf, _) => "at most 16 of 0-9, A-D, * and #",
                (_, "boolean") => "not on or off",
                _ => "not one of this radio's options",
            };
            notes.push(format!("{} {shown} ({why})", sf.label));
        }
    }
    Ok((placed, notes))
}

fn put(image: &mut [u8], f: &Field, sf: &SchemaField, value: &Value) -> bool {
    let index = || value.as_str().and_then(|s| sf.options.iter().position(|o| o == s));
    match f.kind {
        Kind::Bits { shift, width } => {
            let n = if sf.ty == "boolean" {
                value.as_bool().map(u8::from)
            } else {
                index().and_then(|i| u8::try_from(i).ok()).map(|i| i + f.bias)
            };
            match n {
                Some(n) if n <= mask(width) => {
                    let m = mask(width) << shift;
                    image[f.at] = (image[f.at] & !m) | ((n << shift) & m);
                    true
                }
                _ => false,
            }
        }
        Kind::Map { shift, width, values } => match index().and_then(|i| values.get(i)) {
            Some(&n) if n <= mask(width) => {
                let m = mask(width) << shift;
                image[f.at] = (image[f.at] & !m) | ((n << shift) & m);
                true
            }
            _ => false,
        },
        Kind::Beep => match index() {
            // CHIRP `apply_beep`: key = bit 0 or bit 1, sc = bit 1.
            Some(i) if i < 3 => {
                let key = i & 1 != 0 || i & 2 != 0;
                let sc = i & 2 != 0;
                let b = &mut image[BEEP_AT];
                *b = (*b & !(BEEP_KEY | BEEP_SC)) | if key { BEEP_KEY } else { 0 } | if sc { BEEP_SC } else { 0 };
                true
            }
            _ => false,
        },
        Kind::Dtmf => {
            // CHIRP `apply_dtmf`: upper case, trailing space dropped, FF fill.
            let Some(text) = value.as_str() else { return false };
            let text = text.trim_end().to_ascii_uppercase();
            if text.len() > DTMF_LEN {
                return false;
            }
            let mut cells = [0xFFu8; DTMF_LEN];
            for (i, ch) in text.bytes().enumerate() {
                match DTMF_CHARS.iter().position(|&c| c == ch) {
                    Some(n) => cells[i] = n as u8,
                    None => return false,
                }
            }
            image[f.at..f.at + DTMF_LEN].copy_from_slice(&cells);
            true
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::radios::yaesu_ft60::layout::fix_checksum;

    pub(crate) fn schema() -> &'static str {
        crate::seed::YAESU_FT60_SCHEMA
    }

    pub(crate) fn img(name: &str) -> Vec<u8> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/radios/yaesu_ft60/testdata").join(name);
        std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    fn apply(image: &mut [u8], json: &str) -> (usize, Vec<String>) {
        apply_settings(image, schema(), &serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn every_schema_key_is_in_the_table_and_every_table_key_on_the_form() {
        let keys: std::collections::HashSet<_> = parse_schema(schema()).unwrap().into_iter().map(|sf| sf.key).collect();
        for k in &keys {
            assert!(field(k).is_some(), "{k} has no table entry");
        }
        for f in FIELDS {
            assert!(keys.contains(f.key), "{} is not on the form", f.key);
        }
        assert_eq!(keys.len(), 50);
        assert!(!keys.contains("bclo"), "BCLO is withheld: CHIRP and FT-60 Commander disagree on its bit");
    }

    #[test]
    fn the_radio_image_decodes_and_re_encodes_to_itself() {
        let image = img("chirp-ft60.img");
        let d = decode_settings(&image, schema()).unwrap();
        // CHIRP b63b38d1 reading the same image; the manual's defaults where
        // the owner left them (TOT 6 min, INT CD 1, DT DLY 450 ms, ARS on,
        // RESUME BUSY, RX SAVE 200 ms, SCN LMP on).
        assert_eq!(d["tot"], json!("6 min"));
        assert_eq!(d["int_cd"], json!("CODE 1"));
        assert_eq!(d["dt_dly"], json!("450 ms"));
        assert_eq!(d["ars"], json!(true));
        assert_eq!(d["resume"], json!("BUSY"));
        assert_eq!(d["rxsave"], json!("200 ms"));
        assert_eq!(d["scn_lmp"], json!(true));
        assert_eq!(d["beep"], json!("KEY"));
        assert_eq!(d["lock"], json!("LK K+D"));
        assert_eq!(d["dtmf_0"], json!(""));
        // I.NET stored 0 is OFF: FT-60 Commander reads the anchor so, and the
        // manual's default is INT.OFF. (CHIRP shows MEM, its index -1.)
        assert_eq!(d["inet"], json!("OFF"));
        assert_eq!(d["rf_sql"], json!("OFF"));
        let mut again = image.clone();
        let (_, notes) = apply_settings(&mut again, schema(), &d).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        assert!(again == image);
    }

    #[test]
    fn bits_land_where_chirp_puts_them() {
        let mut image = img("chirp-ft60.img");
        let (n, notes) = apply(
            &mut image,
            r#"{"apo": "12.0 h", "inet": "MEM", "lock": "LK ALL", "beep": "KEY+SC", "mbs9": true,
                "dtmf_8": "123a*#", "tx_led": "OFF", "wx_alt": false}"#,
        );
        assert_eq!((n, notes.len()), (8, 0), "{notes:?}");
        assert_eq!(image[0x24], 24);
        assert_eq!((image[0x3A] >> 1) & 3, 3, "MEM is stored 3");
        assert_eq!(image[0x2B] & 7, 7);
        assert_eq!(image[0x3A] & 0x28, 0x28);
        assert_eq!(image[0x9F] & 0x02, 0x02, "bank 10 is bit 1 of the second byte");
        assert_eq!(&image[0xC8 + 128..0xC8 + 136], &[1, 2, 3, 10, 14, 15, 0xFF, 0xFF]);
        assert_eq!(image[0x3D] & 0x04, 0x04);
        assert_eq!(image[0x38] & 0x80, 0);
        fix_checksum(&mut image);
        let d = decode_settings(&image, schema()).unwrap();
        assert_eq!(d["dtmf_8"], json!("123A*#"));
        assert_eq!(d["beep"], json!("KEY+SC"));
    }

    #[test]
    fn a_value_the_radio_cannot_take_is_refused_and_named() {
        let mut image = img("chirp-ft60.img");
        let before = image.clone();
        let (n, notes) = apply(&mut image, r#"{"rf_sql": "S-8", "dtmf_0": "12345678901234567", "beep": "LOUD", "ars": "yes"}"#);
        assert_eq!(n, 0);
        assert_eq!(image, before);
        assert_eq!(notes.len(), 4, "{notes:?}");
        assert!(notes.join("|").contains("RF Squelch (menu 37) \"S-8\""));
        assert!(not_written(&notes).unwrap().starts_with("Not written: "));
    }

    /// What FT-60 Commander 1.0.0 wrote and read in the VM (2026-12-20).
    #[test]
    fn rf_sql_and_inet_are_stored_as_ft60_commander_stores_them() {
        let mut image = img("chirp-ft60.img");
        let (n, notes) = apply(&mut image, r#"{"rf_sql": "S-FULL", "inet": "COD", "int_cd": "CODE E"}"#);
        assert_eq!((n, notes.len()), (3, 0), "{notes:?}");
        assert_eq!(image[0x28] & 0x0F, 8, "S-FULL is stored 8");
        assert_eq!((image[0x3A] >> 1) & 3, 2, "COD is stored 2");
        assert_eq!(image[0x29] & 0x0F, 14);
        let (_, notes) = apply(&mut image, r#"{"inet": "OFF"}"#);
        assert!(notes.is_empty());
        assert_eq!((image[0x3A] >> 1) & 3, 0, "OFF is stored 0, not CHIRP's 1");
        // Values nobody names read blank.
        image[0x28] = (image[0x28] & 0xF0) | 9;
        image[0x3A] = (image[0x3A] & !0x06) | 0x02;
        let d = decode_settings(&image, schema()).unwrap();
        assert!(d["rf_sql"].is_null() && d["inet"].is_null());
    }

    #[test]
    fn blank_fields_leave_the_image_alone() {
        let mut image = img("chirp-ft60.img");
        let before = image.clone();
        let (n, notes) = apply(&mut image, r#"{"dtmf_1": "  ", "apo": null, "nope": 3}"#);
        assert_eq!((n, notes.len()), (0, 0));
        assert_eq!(image, before);
    }
}
