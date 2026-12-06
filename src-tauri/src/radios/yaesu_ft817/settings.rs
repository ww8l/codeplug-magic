//! FT-817 / FT-817ND / FT-818ND settings: read out of, and written into, the
//! clone image.
//!
//! The table (`settings_table.rs`) and the two form schemas come from one run
//! of `scripts/yaesu_ft817_family/gen_settings.py` over CHIRP's own
//! `get_settings()`, with the corrections and withholdings the second sources
//! settled (KA7OEI's and FT817COMM's EEPROM maps, the operating manuals, and
//! the nine radio-written images' settings blocks against the manuals'
//! defaults). The encoder writes what CHIRP's `set_settings` writes, byte for
//! byte (the oracle proves it); where it departs, it says so:
//!
//! - VOX GAIN is 1-100 (menu 51 in both manuals, and KA7OEI); CHIRP takes 0;
//! - the call sign is upper-cased before it is checked against CHIRP's
//!   alphabet (0-9, A-Z, space); CHIRP raises on a lower-case letter;
//! - EMERGENCY (menu 28) is a US radio's setting — CHIRP offers it only on its
//!   "(US)" models, and the manuals describe it for US radios alone. The radio
//!   says which kind it is (a US radio sends the 60 m block), so on an export
//!   radio's image the field reads blank and a value for it is refused and
//!   named;
//! - a value that reads back as what the image already holds is not rewritten,
//!   so a profile read off a radio re-encodes to that radio's own bytes;
//! - a stored value the form cannot show (a contrast of 0, a call-sign cell
//!   past the alphabet) reads blank — never as a guess — and a blank leaves
//!   the radio's bytes alone.
//!
//! The write is a patch: a key the profile does not carry stays as read.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::layout::{Layout, CALLSIGN_LEN, SETTINGS_BASE, VFO_BASE};
use super::settings_table::{Field, Kind, FIELDS};

// Every field but the call sign sits in the settings block, which is at the
// same addresses in all three layouts — checked at compile time.
const _: () = {
    let mut i = 0;
    while i < FIELDS.len() {
        let f = &FIELDS[i];
        if !matches!(f.kind, Kind::Callsign) {
            assert!(f.at >= SETTINGS_BASE && f.at < VFO_BASE);
        }
        i += 1;
    }
};

/// CHIRP `_CALLSIGN_CHARSET`: one index per cell, space padding.
pub(crate) const CALLSIGN_CHARSET: &[u8; 37] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ ";
const CALLSIGN_SPACE: u8 = 36;

/// The refusals as one sentence for a report; `None` when there are none.
pub(crate) fn not_written(refused: &[String]) -> Option<String> {
    (!refused.is_empty()).then(|| format!("Not written: {}.", refused.join("; ")))
}

fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

/// The schema's fields that are not section headers.
pub(crate) struct SchemaField {
    pub key: String,
    pub label: String,
    /// `select`, `boolean`, `integer` or `text`.
    pub ty: String,
    pub options: Vec<String>,
    pub min: Option<i64>,
    pub max: Option<i64>,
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

fn mask(width: u8) -> u8 {
    ((1u16 << width) - 1) as u8
}

/// A field that exists on this image: EMERGENCY only on a US radio's.
fn applies(layout: &Layout, image: &[u8], f: &Field) -> bool {
    f.key != "emergency" || layout.is_us(image)
}

// ============================================================
// Decode
// ============================================================

/// Every schema field read out of an image. A stored value the form cannot
/// show comes back `null` (blank in the form), never a guess.
pub(crate) fn decode_settings(layout: &Layout, image: &[u8], schema_json: &str) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for sf in parse_schema(schema_json)? {
        let Some(f) = field(&sf.key) else { continue };
        out.insert(sf.key.clone(), read_value(layout, image, f, &sf));
    }
    Ok(Value::Object(out))
}

fn in_range(sf: &SchemaField, n: i64) -> bool {
    sf.min.is_none_or(|lo| n >= lo) && sf.max.is_none_or(|hi| n <= hi)
}

fn read_value(layout: &Layout, image: &[u8], f: &Field, sf: &SchemaField) -> Value {
    if !applies(layout, image, f) {
        return Value::Null;
    }
    match f.kind {
        Kind::Bits { shift, width } => {
            let raw = (image[f.at] >> shift) & mask(width);
            match sf.ty.as_str() {
                "boolean" => json!(raw != 0),
                "integer" => raw
                    .checked_sub(f.bias)
                    .map(i64::from)
                    .filter(|&n| in_range(sf, n))
                    .map_or(Value::Null, |n| json!(n)),
                _ => sf.options.get(raw as usize).map_or(Value::Null, |o| json!(o)),
            }
        }
        Kind::Signed => {
            let n = i64::from(image[f.at] as i8);
            if in_range(sf, n) {
                json!(n)
            } else {
                Value::Null
            }
        }
        Kind::Callsign => {
            let cells = &image[layout.callsign..layout.callsign + CALLSIGN_LEN];
            let mut s = String::with_capacity(CALLSIGN_LEN);
            for &c in cells {
                match CALLSIGN_CHARSET.get(c as usize) {
                    Some(&ch) => s.push(ch as char),
                    None => return Value::Null,
                }
            }
            json!(s.trim_end())
        }
    }
}

// ============================================================
// Encode
// ============================================================

/// Apply the profile's values to `image` (an image just read off the radio).
/// Returns how many of the profile's fields this encoder placed (written, or
/// already as asked) and one note per value it did not write, naming the field
/// and why — for the report, so nothing is dropped silently.
pub(crate) fn apply_settings(
    layout: &Layout,
    image: &mut [u8],
    schema_json: &str,
    settings: &Value,
) -> Result<(usize, Vec<String>), String> {
    let values: HashMap<String, Value> = match settings {
        Value::Object(m) => m.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        Value::Null => HashMap::new(),
        _ => return Err("profile settings are not an object".into()),
    };
    let mut placed = 0;
    let mut notes = Vec::new();
    for sf in parse_schema(schema_json)? {
        let Some(f) = field(&sf.key) else { continue };
        // Blank is "not set": the radio keeps its own (#128).
        let Some(value) =
            values.get(&sf.key).filter(|v| !v.is_null() && !v.as_str().is_some_and(|s| s.trim().is_empty()))
        else {
            continue;
        };
        if !applies(layout, image, f) {
            // An export radio: nothing to write, and `false` asks for nothing.
            if value.as_bool() != Some(false) {
                notes.push(format!(
                    "{} (a US radio's setting; this radio sent no 60 m block, so it is not a US \
                     model)",
                    sf.label
                ));
            }
            continue;
        }
        if read_value(layout, image, f, &sf) == *value || put(layout, image, f, &sf, value) {
            placed += 1;
        } else {
            notes.push(refusal(&sf, f, value));
        }
    }
    Ok((placed, notes))
}

/// One note for a value [`put`] would not write.
fn refusal(sf: &SchemaField, f: &Field, value: &Value) -> String {
    let shown = value.as_str().map_or_else(|| value.to_string(), |s| format!("\"{s}\""));
    let why = match (f.kind, sf.ty.as_str()) {
        (Kind::Callsign, _) => format!("at most {CALLSIGN_LEN} of 0-9, A-Z and space"),
        (_, "integer") => match (sf.min, sf.max) {
            (Some(lo), Some(hi)) => format!("a whole number {lo}-{hi}"),
            _ => "not a number this radio takes".into(),
        },
        (_, "boolean") => "not on or off".into(),
        _ => "not one of this radio's options".into(),
    };
    format!("{} {shown} ({why})", sf.label)
}

/// A whole number, however the JSON spells it: `50` and `50.0` are the same
/// value, and only a real fraction is refused.
fn whole(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        value
            .as_f64()
            .filter(|f| f.fract() == 0.0 && (i64::MIN as f64..=i64::MAX as f64).contains(f))
            .map(|f| f as i64)
    })
}

fn put(layout: &Layout, image: &mut [u8], f: &Field, sf: &SchemaField, value: &Value) -> bool {
    match f.kind {
        Kind::Bits { shift, width } => {
            let n: Option<u64> = match sf.ty.as_str() {
                "boolean" => value.as_bool().map(u64::from),
                "integer" => whole(value)
                    .filter(|&n| in_range(sf, n))
                    .and_then(|n| u64::try_from(n + i64::from(f.bias)).ok()),
                _ => value
                    .as_str()
                    .and_then(|s| sf.options.iter().position(|o| o == s))
                    .map(|i| i as u64),
            };
            match n {
                Some(n) if n <= u64::from(mask(width)) => {
                    let m = mask(width) << shift;
                    image[f.at] = (image[f.at] & !m) | (((n as u8) << shift) & m);
                    true
                }
                _ => false,
            }
        }
        Kind::Signed => match whole(value).filter(|&n| in_range(sf, n)) {
            Some(n) if (-128..=127).contains(&n) => {
                image[f.at] = n as i8 as u8;
                true
            }
            _ => false,
        },
        Kind::Callsign => {
            let Some(text) = value.as_str().filter(|s| !s.trim().is_empty()) else {
                return false;
            };
            let text = text.trim_end().to_ascii_uppercase();
            if text.chars().count() > CALLSIGN_LEN {
                return false;
            }
            // CHIRP's `RadioSettingValueString` pads to 7 with spaces.
            let mut cells = [CALLSIGN_SPACE; CALLSIGN_LEN];
            for (i, ch) in text.bytes().enumerate() {
                match CALLSIGN_CHARSET.iter().position(|&c| c == ch) {
                    Some(n) => cells[i] = n as u8,
                    None => return false,
                }
            }
            image[layout.callsign..layout.callsign + CALLSIGN_LEN].copy_from_slice(&cells);
            true
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::radios::yaesu_ft817::layout::{FT817, FT817ND, FT818};

    pub(crate) fn nd_schema() -> &'static str {
        crate::seed::YAESU_FT817ND_SCHEMA
    }

    pub(crate) fn ft817_schema() -> &'static str {
        crate::seed::YAESU_FT817_SCHEMA
    }

    pub(crate) fn img(name: &str) -> Vec<u8> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("src/radios/yaesu_ft817/testdata")
            .join(name);
        std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    fn apply(layout: &Layout, image: &mut [u8], schema: &str, json: &str) -> (usize, Vec<String>) {
        apply_settings(layout, image, schema, &serde_json::from_str(json).unwrap()).unwrap()
    }

    #[test]
    fn every_schema_key_is_in_the_table_and_every_table_key_on_a_form() {
        let nd: std::collections::HashSet<_> =
            parse_schema(nd_schema()).unwrap().into_iter().map(|sf| sf.key).collect();
        let ft817: std::collections::HashSet<_> =
            parse_schema(ft817_schema()).unwrap().into_iter().map(|sf| sf.key).collect();
        for k in nd.iter().chain(&ft817) {
            assert!(field(k).is_some(), "{k} has no table entry");
        }
        for f in FIELDS {
            assert!(nd.contains(f.key), "{} is not on the ND/818 form", f.key);
        }
        // The original FT-817: everything but EMERGENCY, two colours.
        let only_nd: Vec<_> = nd.difference(&ft817).collect();
        assert_eq!(only_nd, vec!["emergency"]);
        let color = parse_schema(ft817_schema()).unwrap().into_iter().find(|f| f.key == "color").unwrap();
        assert_eq!(color.options, ["Blue", "Amber"]);
    }

    #[test]
    fn withheld_settings_are_not_on_either_form() {
        for schema in [nd_schema(), ft817_schema()] {
            for sf in parse_schema(schema).unwrap() {
                assert!(
                    !["dig_shift", "dig_disp", "pri", "dw", "scn_mode", "spl", "fst", "lock"]
                        .contains(&sf.key.as_str()),
                    "{} is withheld",
                    sf.key
                );
            }
        }
    }

    /// An FT-818ND (US) image: nobody has published one a radio wrote, so it
    /// is the FT-818ND's with the FT-817ND (US)'s 60 m block after it — the
    /// block is the same 5 records in both (CHIRP `ft818.py` reuses the
    /// struct).
    pub(crate) fn ft818_us() -> Vec<u8> {
        let mut v = img("chirp-ft818nd.img");
        let us = img("chirp-ft817nd-us.img");
        v.extend_from_slice(&us[FT817ND.image_len..]);
        v
    }

    /// Every radio-written image decodes and re-encodes its own settings to
    /// its own bytes.
    #[test]
    fn decode_then_encode_is_a_no_op_on_every_radio_image() {
        for (name, layout, schema, image) in [
            ("chirp-ft817.img", &FT817, ft817_schema(), img("chirp-ft817.img")),
            ("chirp-ft817nd.img", &FT817ND, nd_schema(), img("chirp-ft817nd.img")),
            ("chirp-ft817nd-us.img", &FT817ND, nd_schema(), img("chirp-ft817nd-us.img")),
            ("chirp-ft818nd.img", &FT818, nd_schema(), img("chirp-ft818nd.img")),
            ("ft818 US", &FT818, nd_schema(), ft818_us()),
        ] {
            let d = decode_settings(layout, &image, schema).unwrap();
            let mut again = image.clone();
            let (_, notes) = apply_settings(layout, &mut again, schema, &d).unwrap();
            assert!(notes.is_empty(), "{name}: {notes:?}");
            assert!(again == image, "{name}: re-encoding its own settings changed the image");
        }
    }

    #[test]
    fn the_radio_images_decode_as_chirp_shows_them() {
        // CHIRP b63b38d1 reading Yaesu_FT-817ND_US.img; the FT-817ND manual's
        // defaults where the radio still had them (contrast 5, stored 6;
        // pitch 700 Hz; 12 wpm; VOX gain 50; VOX delay 500 ms; APO off).
        let d = decode_settings(&FT817ND, &img("chirp-ft817nd-us.img"), nd_schema()).unwrap();
        assert_eq!(d["contrast"], json!(5));
        assert_eq!(d["cw_pitch"], json!("700 Hz"));
        assert_eq!(d["cw_speed"], json!("12 wpm"));
        assert_eq!(d["vox_gain"], json!(50));
        assert_eq!(d["vox_delay"], json!(5));
        assert_eq!(d["apo_time"], json!("OFF"));
        assert_eq!(d["cw_delay"], json!(25));
        assert_eq!(d["callsign"], json!("YAESU"));
        assert_eq!(d["emergency"], json!(false));
        // Export radio: EMERGENCY does not exist on it.
        let d = decode_settings(&FT817ND, &img("chirp-ft817nd.img"), nd_schema()).unwrap();
        assert!(d["emergency"].is_null());
        assert_eq!(d["cw_pitch"], json!("600 Hz"));
        let d = decode_settings(&FT817, &img("chirp-ft817.img"), ft817_schema()).unwrap();
        assert_eq!((d["cw_speed"].clone(), d["cw_delay"].clone()), (json!("18 wpm"), json!(70)));
        let d = decode_settings(&FT818, &img("chirp-ft818nd.img"), nd_schema()).unwrap();
        assert!(d["callsign"].as_str().is_some_and(|c| c.len() == 6), "a real call sign");
    }

    #[test]
    fn bits_land_where_chirp_puts_them() {
        let mut image = img("chirp-ft817nd.img");
        let (n, notes) = apply(
            &FT817ND,
            &mut image,
            nd_schema(),
            r#"{"contrast": 12, "color": "Violet", "cw_delay": 250, "vox_gain": 100,
                "r_lsb_car": -30, "t_usb_car": 7, "tx_power": "L1", "uhf_antenna": "Rear",
                "callsign": "w1aw", "extended_menu": true}"#,
        );
        assert_eq!((n, notes.len()), (10, 0), "{notes:?}");
        assert_eq!(image[0x08] & 0x0F, 13, "contrast is stored as shown + 1");
        assert_eq!((image[0x08] >> 4) & 3, 2);
        assert_eq!(image[0x0D], 250);
        assert_eq!(image[0x10] & 0x7F, 100);
        assert_eq!(image[0x1E], 0xE2, "-30 is two's complement");
        assert_eq!(image[0x21], 7);
        assert_eq!(image[0x26] & 3, 3);
        assert_eq!((image[0x27] >> 5) & 1, 1);
        assert_eq!(image[0x18] >> 7, 1);
        // W=32 1=1 A=10 W=32, then spaces (36).
        assert_eq!(&image[FT817ND.callsign..FT817ND.callsign + 7], &[32, 1, 10, 32, 36, 36, 36]);
        let d = decode_settings(&FT817ND, &image, nd_schema()).unwrap();
        assert_eq!(d["callsign"], json!("W1AW"));
        assert_eq!(d["r_lsb_car"], json!(-30));
    }

    #[test]
    fn the_ft818_call_sign_sits_0x34_later() {
        let mut image = img("chirp-ft818nd.img");
        let (n, _) = apply(&FT818, &mut image, nd_schema(), r#"{"callsign": "K8ABC"}"#);
        assert_eq!(n, 1);
        assert_eq!(&image[0x1903..0x190A], &[20, 8, 10, 11, 12, 36, 36]);
    }

    #[test]
    fn a_value_the_radio_cannot_take_is_refused_and_named() {
        let mut image = img("chirp-ft817nd.img");
        let before = image.clone();
        let (n, notes) = apply(
            &FT817ND,
            &mut image,
            nd_schema(),
            r#"{"vox_gain": 0, "contrast": 13, "r_usb_car": 31, "color": "Green",
                "callsign": "W1AW/P", "beep_volume": 2.5, "cw_delay": 0}"#,
        );
        assert_eq!(n, 0);
        assert_eq!(image, before, "nothing refused reaches the image");
        assert_eq!(notes.len(), 7, "{notes:?}");
        let all = notes.join(" | ");
        for want in [
            "VOX Gain (menu 51) 0 (a whole number 1-100)",
            "Contrast (menu 16) 13 (a whole number 1-12)",
            "RX USB Carrier (x10 Hz) (menu 55) 31 (a whole number -30-30)",
            "Display Colour (menu 15) \"Green\" (not one of this radio's options)",
            "CW ID Call Sign (menu 31) \"W1AW/P\" (at most 7 of 0-9, A-Z and space)",
            "CW Delay (x10 ms) (menu 17) 0 (a whole number 1-250)",
        ] {
            assert!(all.contains(want), "missing {want:?} in {all}");
        }
        assert!(not_written(&notes).unwrap().starts_with("Not written: "));
    }

    #[test]
    fn a_whole_number_spelled_as_a_float_is_written() {
        let mut image = img("chirp-ft817nd.img");
        let (n, notes) = apply(
            &FT817ND,
            &mut image,
            nd_schema(),
            r#"{"vox_gain": 42.0, "r_usb_car": -7.0}"#,
        );
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(n, 2);
        let d = decode_settings(&FT817ND, &image, nd_schema()).unwrap();
        assert_eq!((d["vox_gain"].clone(), d["r_usb_car"].clone()), (json!(42), json!(-7)));
    }

    #[test]
    fn violet_is_refused_on_the_original_ft817() {
        let mut image = img("chirp-ft817.img");
        let (n, notes) = apply(&FT817, &mut image, ft817_schema(), r#"{"color": "Violet"}"#);
        assert_eq!(n, 0);
        assert!(notes[0].contains("Display Colour"), "{notes:?}");
    }

    #[test]
    fn emergency_is_refused_on_an_export_radio_and_written_on_a_us_one() {
        let mut image = img("chirp-ft817nd.img");
        let before = image.clone();
        let (n, notes) = apply(&FT817ND, &mut image, nd_schema(), r#"{"emergency": true}"#);
        assert_eq!(n, 0);
        assert_eq!(image, before);
        assert!(notes[0].contains("Emergency") && notes[0].contains("not a US model"), "{notes:?}");
        // `false` asks for nothing an export radio lacks.
        let (n, notes) = apply(&FT817ND, &mut image, nd_schema(), r#"{"emergency": false}"#);
        assert_eq!((n, notes.len()), (0, 0));

        let mut us = img("chirp-ft817nd-us.img");
        let (n, notes) = apply(&FT817ND, &mut us, nd_schema(), r#"{"emergency": true}"#);
        assert_eq!((n, notes.len()), (1, 0), "{notes:?}");
        assert_eq!((us[0x11] >> 5) & 1, 1);
    }

    #[test]
    fn unreadable_stored_values_read_blank_and_are_left_alone() {
        let mut image = img("chirp-ft817nd.img");
        image[0x08] &= 0xF0; // contrast stored 0: below the shown 1
        image[0x10] &= 0x80; // VOX gain 0: below the manual's 1
        image[FT817ND.callsign] = 40; // past the alphabet
        image[0x1F] = 0x40; // carrier +64
        let d = decode_settings(&FT817ND, &image, nd_schema()).unwrap();
        for k in ["contrast", "vox_gain", "callsign", "r_usb_car"] {
            assert!(d[k].is_null(), "{k} should read blank");
        }
        let mut again = image.clone();
        let (_, notes) = apply_settings(&FT817ND, &mut again, nd_schema(), &d).unwrap();
        assert!(notes.is_empty());
        assert_eq!(again, image);
    }

    #[test]
    fn blank_fields_leave_the_image_alone() {
        let mut image = img("chirp-ft817nd.img");
        let before = image.clone();
        let (n, notes) =
            apply(&FT817ND, &mut image, nd_schema(), r#"{"callsign": "", "contrast": null, "nope": 3}"#);
        assert_eq!((n, notes.len()), (0, 0));
        assert_eq!(image, before);
        let (n, _) = apply(&FT817ND, &mut image, nd_schema(), r#"{"callsign": "   "}"#);
        assert_eq!(n, 0);
        assert_eq!(image, before);
    }
}
