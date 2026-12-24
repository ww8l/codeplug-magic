//! IC-2730 settings: read out of, and written into, the clone image.
//!
//! The table (`settings_table.rs`) and the form schema come from one run of
//! `scripts/icom_ic2730/gen_settings.py`: CHIRP's offsets and option order,
//! the manual's names. What CHIRP and the manual disagree on is left out there,
//! not guessed here.
//!
//! - A stored value the form cannot show reads blank, never as a guess, and a
//!   blank leaves the radio's byte alone.
//! - A value that reads back as what the image already holds is not rewritten,
//!   so a profile read off a radio re-encodes to that radio's bytes.
//! - The write is a patch: a key the profile does not carry stays as read.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::layout::IMAGE_LEN;
use super::settings_table::{Field, Kind, FIELDS};
pub(crate) use crate::radios::yaesu_ft60::settings::{not_written, parse_schema, SchemaField};

const DTMF_LEN: usize = 24;
/// The second byte of each side's bank-link pair: banks I and J in bits 0-1.
/// The six bits above them are `FF`'s in the A image and clear in the E's (an
/// operator's radio), and CHIRP writes the pair whole with them clear; a write
/// to a side's links clears them too.
const BANK_LINK_HIGH: [usize; 2] = [0x5251, 0x5255];
const DTMF_CHARS: &[u8; 16] = b"0123456789ABCD*#";

/// Every field lands in the DTMF memories (0x4CC8-0x4E48), the settings block
/// (0x5000-0x5060), the weather channels or the bank links.
const fn inside(fields: &[Field]) -> bool {
    let mut i = 0;
    while i < fields.len() {
        let f = &fields[i];
        let ok = match f.kind {
            Kind::Dtmf => f.at >= 0x4CC8 && f.at + DTMF_LEN <= 0x4CC8 + 16 * DTMF_LEN,
            _ => (f.at >= 0x5000 && f.at < 0x5060) || f.at == 0x523E || f.at == 0x523F || (f.at >= 0x5250 && f.at < 0x5256),
        };
        if !ok || f.at >= IMAGE_LEN {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = assert!(inside(FIELDS));

fn mask(width: u8) -> u8 {
    ((1u16 << width) - 1) as u8
}

pub(crate) fn decode_settings(image: &[u8], schema_json: &str) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for sf in parse_schema(schema_json)? {
        if let Some(f) = FIELDS.iter().find(|f| f.key == sf.key) {
            out.insert(sf.key.clone(), read_value(image, f, &sf));
        }
    }
    Ok(Value::Object(out))
}

fn raw(image: &[u8], f: &Field) -> u8 {
    match f.kind {
        Kind::Bits { shift, width } => image[f.at] >> shift & mask(width),
        _ => image[f.at],
    }
}

fn read_value(image: &[u8], f: &Field, sf: &SchemaField) -> Value {
    match f.kind {
        Kind::Dtmf => {
            let cells: Option<String> = image[f.at..f.at + DTMF_LEN]
                .iter()
                .take_while(|&&c| c != 0xFF)
                .map(|&c| DTMF_CHARS.get(usize::from(c)).map(|&b| b as char))
                .collect();
            cells.map_or(Value::Null, |s| json!(s))
        }
        Kind::CivAddress => match image[f.at] {
            a @ 0x01..=0xDF => json!(format!("{a:02X}")),
            _ => Value::Null,
        },
        Kind::Map { values } => {
            let at = values.iter().position(|&v| v == image[f.at]);
            at.and_then(|i| sf.options.get(i)).map_or(Value::Null, |o| json!(o))
        }
        _ if sf.ty == "boolean" => match raw(image, f) {
            0 => json!(false),
            1 => json!(true),
            _ => Value::Null,
        },
        _ => sf.options.get(usize::from(raw(image, f))).map_or(Value::Null, |o| json!(o)),
    }
}

/// Apply the profile's values to `image`. Returns how many fields were placed
/// (written, or already as asked) and one note per value not written.
pub(crate) fn apply_settings(image: &mut [u8], schema_json: &str, settings: &Value) -> Result<(usize, Vec<String>), String> {
    let values: HashMap<&String, &Value> = match settings {
        Value::Object(m) => m.iter().collect(),
        Value::Null => HashMap::new(),
        _ => return Err("profile settings are not an object".into()),
    };
    let mut placed = 0;
    let mut notes = Vec::new();
    let mut links_written = [false; 2];
    for sf in parse_schema(schema_json)? {
        let Some(f) = FIELDS.iter().find(|f| f.key == sf.key) else { continue };
        // Blank is "not set": the radio keeps its own (#128).
        let Some(value) = values.get(&sf.key).filter(|v| !v.is_null() && !v.as_str().is_some_and(|s| s.trim().is_empty()))
        else {
            continue;
        };
        let unchanged = read_value(image, f, &sf) == **value;
        if unchanged || put(image, f, &sf, value) {
            placed += 1;
            // Only a link that actually changed rewrites the pair.
            if let (false, Some(side)) = (unchanged, BANK_LINK_HIGH.iter().position(|&h| f.at == h || f.at + 1 == h)) {
                links_written[side] = true;
            }
        } else {
            let shown = value.as_str().map_or_else(|| value.to_string(), |s| format!("\"{s}\""));
            let why = match (f.kind, sf.ty.as_str()) {
                (Kind::Dtmf, _) => "at most 24 of 0-9, A-D, * and #",
                (Kind::CivAddress, _) => "two hex digits, 01 to DF",
                (_, "boolean") => "not on or off",
                _ => "not one of this radio's options",
            };
            notes.push(format!("{} {shown} ({why})", sf.label));
        }
    }
    for (side, &at) in BANK_LINK_HIGH.iter().enumerate() {
        if links_written[side] {
            image[at] &= 0x03;
        }
    }
    Ok((placed, notes))
}

fn put(image: &mut [u8], f: &Field, sf: &SchemaField, value: &Value) -> bool {
    let n = match f.kind {
        Kind::Dtmf => {
            let text = value.as_str().unwrap_or_default().trim().to_ascii_uppercase();
            let Some(cells) = text.bytes().map(|b| DTMF_CHARS.iter().position(|&c| c == b)).collect::<Option<Vec<_>>>()
            else {
                return false;
            };
            if cells.is_empty() || cells.len() > DTMF_LEN {
                return false;
            }
            let out = &mut image[f.at..f.at + DTMF_LEN];
            out.fill(0xFF);
            out.iter_mut().zip(cells).for_each(|(o, c)| *o = c as u8);
            return true;
        }
        Kind::CivAddress => {
            let text = value.as_str().unwrap_or_default().trim();
            match u8::from_str_radix(text, 16) {
                Ok(a @ 0x01..=0xDF) if text.len() <= 2 => a,
                _ => return false,
            }
        }
        Kind::Map { values } => match value.as_str().and_then(|s| sf.options.iter().position(|o| o == s)) {
            Some(i) if i < values.len() => values[i],
            _ => return false,
        },
        _ if sf.ty == "boolean" => match value.as_bool() {
            Some(b) => u8::from(b),
            None => return false,
        },
        _ => match value.as_str().and_then(|s| sf.options.iter().position(|o| o == s)) {
            Some(i) => i as u8,
            None => return false,
        },
    };
    match f.kind {
        Kind::Bits { shift, width } => {
            if n > mask(width) {
                return false;
            }
            image[f.at] = image[f.at] & !(mask(width) << shift) | n << shift;
        }
        _ => image[f.at] = n,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::seed::ICOM_IC2730_SCHEMA;

    fn anchor() -> Vec<u8> {
        include_bytes!("testdata/chirp-ic2730a.img").to_vec()
    }

    /// Every field reads a value off the radio-written image (but the empty DTMF
    /// memories and an out-of-form contrast), and writing the whole read back
    /// changes nothing.
    #[test]
    fn a_profile_read_off_the_radio_writes_back_to_the_same_bytes() {
        let image = anchor();
        let values = decode_settings(&image, ICOM_IC2730_SCHEMA).unwrap();
        let blank: Vec<_> = values
            .as_object()
            .unwrap()
            .iter()
            .filter(|(_, v)| v.is_null() || *v == "")
            .map(|(k, _)| k)
            .collect();
        // The 16 DTMF memories are empty on this radio (""), and its contrast is
        // "6", past the 1-5 the form offers (read blank, left alone). Nothing
        // else may be blank.
        assert_eq!(blank.len(), 17, "{blank:?}");
        assert!(blank.iter().any(|k| *k == "cont"), "{blank:?}");
        assert!(blank.iter().all(|k| *k == "cont" || (k.starts_with("dtmf_") && *k != "dtmf_speed")), "{blank:?}");
        let mut out = image.clone();
        let (n, notes) = apply_settings(&mut out, ICOM_IC2730_SCHEMA, &values).unwrap();
        assert_eq!((n, notes.len()), (FIELDS.len() - blank.len(), 0), "{notes:?}");
        assert_eq!(out, image);
    }

    #[test]
    fn each_kind_lands_where_the_table_says() {
        let mut image = anchor();
        image[0x5014] |= 0x50; // CHIRP's unknown high nibble, to see it kept
        let v = json!({
            "tot": "10 min",
            "fan": "SLOW",
            "civadr": "7c",
            "b_link_r_J": false,
            "b_link_l_C": false,
            "dtmf_e": "*12#AD",
            "beeplv": "3",
            "name": true,
        });
        let (n, notes) = apply_settings(&mut image, ICOM_IC2730_SCHEMA, &v).unwrap();
        assert_eq!((n, notes.len()), (8, 0), "{notes:?}");
        assert_eq!(image[0x5008], 4);
        assert_eq!(image[0x5014], 0x50, "the other nibble is kept");
        assert_eq!(image[0x500F], 0x7C);
        assert_eq!(image[0x5255], 0x03 & !0x02, "the six unused bits clear, as CHIRP writes them");
        assert_eq!(image[0x5250], !0x04);
        assert_eq!(&image[0x4CC8 + 24 * 14..0x4CC8 + 24 * 14 + 7], &[0x0E, 1, 2, 0x0F, 0x0A, 0x0D, 0xFF]);
        assert_eq!(image[0x5034], 3);
        assert_eq!(image[0x502B], 1);
        let back = decode_settings(&image, ICOM_IC2730_SCHEMA).unwrap();
        assert_eq!(back["civadr"], "7C");
        assert_eq!(back["dtmf_e"], "*12#AD");
    }

    /// CS-2730 stores T-CALL as 25 on every key, DTMF DIRECT TX as 24 — the two
    /// CHIRP has swapped.
    #[test]
    fn mic_keys_store_cs_2730s_values() {
        let mut image = anchor();
        let v = json!({
            "udmic_rx_up": "T-CALL",
            "cust_rwd": "MUTE",
            "rmtmic_rx_f1": "DTMF DIRECT TX",
            "rmtmic_rx_f2": "Monitor",
            "apo": "90 min",
            "cont": "5",
            "rpt_hang": true,
        });
        let (n, notes) = apply_settings(&mut image, ICOM_IC2730_SCHEMA, &v).unwrap();
        assert_eq!((n, notes.len()), (7, 0), "{notes:?}");
        assert_eq!((image[0x5044], image[0x5048], image[0x5042], image[0x5043]), (25, 23, 24, 7));
        assert_eq!((image[0x5002], image[0x502C], image[0x505E] & 0x02), (3, 4, 0x02));
        let back = decode_settings(&image, ICOM_IC2730_SCHEMA).unwrap();
        assert_eq!(back["udmic_rx_up"], "T-CALL");
        // DTMF DIRECT TX is not on the Up key's list: refused, not written.
        let before = image.clone();
        let (_, notes) = apply_settings(&mut image, ICOM_IC2730_SCHEMA, &json!({"udmic_rx_up": "DTMF DIRECT TX"})).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(image, before);
        // A contrast above 5 (a white display's 6-10) reads blank, and stays.
        image[0x502C] = 7;
        assert_eq!(decode_settings(&image, ICOM_IC2730_SCHEMA).unwrap()["cont"], Value::Null);
    }

    #[test]
    fn values_the_radio_cannot_take_are_refused_by_name() {
        let mut image = anchor();
        let before = image.clone();
        let v = json!({ "civadr": "E0", "dtmf_0": "12X", "tot": "7 min", "dim_tm": "" });
        let (n, notes) = apply_settings(&mut image, ICOM_IC2730_SCHEMA, &v).unwrap();
        assert_eq!((n, notes.len()), (0, 3), "{notes:?}");
        assert_eq!(image, before);
    }
}
