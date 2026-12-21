//! Settings of the FT-7800 family: read out of, and written into, the clone.
//!
//! The tables (`settings_table.rs`) and the form schemas come from one run of
//! `scripts/yaesu_ft7800_family/gen_settings.py`, whose rows were measured with
//! G4HFQ's programmers. CHIRP differs from them on the FT-7800's scan resume
//! (it reads one bit of two), its ARTS interval (reversed) and the FT-8800's
//! ARTS beep (three values in one bit); the factory saves agree with the
//! measurement (`docs/radios/yaesu-ft7800-family.md`).
//!
//! - A stored value the form cannot show reads blank, never as a guess, and a
//!   blank leaves the radio's bytes alone.
//! - A value that reads back as what the image already holds is not rewritten,
//!   so a profile read off a radio re-encodes to that radio's bytes.
//! - The write is a patch: a key the profile does not carry stays as read. The
//!   Hyper Memories keep their own copies of some of these, untouched.

use std::collections::HashMap;

use serde_json::{json, Value};

use super::layout::{self, Layout, CWID_LEN, DTMF_COUNT, DTMF_LEN, SETTINGS_BASE, SETTINGS_END};
use super::memory::filter_name;
use super::settings_table::{Field, Kind, FT7800, FT8800, FT8900};
use crate::radios::yaesu_ft60::memory::CHARSET;
pub(crate) use crate::radios::yaesu_ft60::settings::{not_written, parse_schema, SchemaField};

/// Every write lands in the settings block, the CW ID or the DTMF memories.
const fn inside(fields: &[Field], l: &Layout) -> bool {
    let mut i = 0;
    while i < fields.len() {
        let f = &fields[i];
        let ok = match f.kind {
            Kind::Cwid => f.at == l.cwid,
            Kind::Dtmf => f.at >= l.dtmf && f.at + DTMF_LEN <= l.dtmf + DTMF_COUNT * DTMF_LEN,
            _ => f.at >= SETTINGS_BASE && f.at <= SETTINGS_END,
        };
        if !ok {
            return false;
        }
        i += 1;
    }
    true
}
const _: () = {
    assert!(inside(FT7800, &layout::FT7800));
    assert!(inside(FT8800, &layout::FT8800));
    assert!(inside(FT8900, &layout::FT8900));
};

const DTMF_CHARS: &[u8; 16] = b"0123456789ABCD*#";
const BEEP_KEY: u8 = 0x20;
const BEEP_SCAN: u8 = 0x80;

fn mask(width: u8) -> u8 {
    ((1u16 << width) - 1) as u8
}

pub(crate) fn decode_settings(fields: &[Field], image: &[u8], schema_json: &str) -> Result<Value, String> {
    let mut out = serde_json::Map::new();
    for sf in parse_schema(schema_json)? {
        if let Some(f) = fields.iter().find(|f| f.key == sf.key) {
            out.insert(sf.key.clone(), read_value(image, f, &sf));
        }
    }
    Ok(Value::Object(out))
}

/// Cells up to the first `FF`, or `None` if one is not in `chars`.
fn cells(image: &[u8], chars: &[u8]) -> Option<String> {
    image.iter().take_while(|&&c| c != 0xFF).map(|&c| chars.get(c as usize).map(|&b| b as char)).collect()
}

fn read_value(image: &[u8], f: &Field, sf: &SchemaField) -> Value {
    let option = |i: Option<usize>| i.and_then(|i| sf.options.get(i)).map_or(Value::Null, |o| json!(o));
    match f.kind {
        Kind::Bits { shift, width } => {
            let raw = image[f.at] >> shift & mask(width);
            if sf.ty == "boolean" {
                return json!(raw != 0);
            }
            option(raw.checked_sub(f.bias).map(usize::from))
        }
        Kind::Map { shift, width, values } => {
            let raw = image[f.at] >> shift & mask(width);
            option(values.iter().position(|&v| v == raw))
        }
        // FTB7800 shows KEY+SC whenever the scan bit is set.
        Kind::Beep => option(Some(match image[f.at] {
            b if b & BEEP_SCAN != 0 => 2,
            b if b & BEEP_KEY != 0 => 1,
            _ => 0,
        })),
        Kind::Dtmf => cells(&image[f.at..f.at + DTMF_LEN], DTMF_CHARS).map_or(Value::Null, |s| json!(s)),
        Kind::Cwid => cells(&image[f.at..f.at + CWID_LEN], CHARSET).map_or(Value::Null, |s| json!(s.trim_end())),
    }
}

/// Apply the profile's values to `image`. Returns how many fields were placed
/// (written, or already as asked) and one note per value not written.
pub(crate) fn apply_settings(
    fields: &[Field],
    image: &mut [u8],
    schema_json: &str,
    settings: &Value,
) -> Result<(usize, Vec<String>), String> {
    let values: HashMap<&String, &Value> = match settings {
        Value::Object(m) => m.iter().collect(),
        Value::Null => HashMap::new(),
        _ => return Err("profile settings are not an object".into()),
    };
    let mut placed = 0;
    let mut notes = Vec::new();
    for sf in parse_schema(schema_json)? {
        let Some(f) = fields.iter().find(|f| f.key == sf.key) else { continue };
        // Blank is "not set": the radio keeps its own (#128).
        let Some(value) =
            values.get(&sf.key).filter(|v| !v.is_null() && !v.as_str().is_some_and(|s| s.trim().is_empty()))
        else {
            continue;
        };
        if read_value(image, f, &sf) == **value || put(image, f, &sf, value) {
            placed += 1;
        } else {
            let shown = value.as_str().map_or_else(|| value.to_string(), |s| format!("\"{s}\""));
            let why = match (f.kind, sf.ty.as_str()) {
                (Kind::Dtmf, _) => "at most 16 of 0-9, A-D, * and #",
                (Kind::Cwid, _) => "at most 6 letters and digits",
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
    let (shift, width, n) = match f.kind {
        Kind::Bits { shift, width } if sf.ty == "boolean" => (shift, width, value.as_bool().map(u8::from)),
        Kind::Bits { shift, width } => (shift, width, index().and_then(|i| u8::try_from(i).ok()).map(|i| i + f.bias)),
        Kind::Map { shift, width, values } => (shift, width, index().and_then(|i| values.get(i).copied())),
        Kind::Beep => {
            let Some(i) = index() else { return false };
            let bits = [0, BEEP_KEY, BEEP_KEY | BEEP_SCAN][i];
            image[f.at] = image[f.at] & !(BEEP_KEY | BEEP_SCAN) | bits;
            return true;
        }
        Kind::Dtmf => {
            let text = value.as_str().unwrap_or_default().trim_end().to_ascii_uppercase();
            return put_cells(&mut image[f.at..f.at + DTMF_LEN], &text, DTMF_CHARS);
        }
        Kind::Cwid => {
            let text = value.as_str().unwrap_or_default().trim().to_ascii_uppercase();
            // Only what a name may hold: the radio sends this in Morse.
            return filter_name(&text) == text && put_cells(&mut image[f.at..f.at + CWID_LEN], &text, CHARSET);
        }
    };
    match n {
        Some(n) if n <= mask(width) => {
            image[f.at] = image[f.at] & !(mask(width) << shift) | n << shift;
            true
        }
        _ => false,
    }
}

fn put_cells(out: &mut [u8], text: &str, chars: &[u8]) -> bool {
    let Some(idx) = text.bytes().map(|b| chars.iter().position(|&c| c == b)).collect::<Option<Vec<_>>>() else {
        return false;
    };
    if idx.is_empty() || idx.len() > out.len() {
        return false;
    }
    out.fill(0xFF);
    out.iter_mut().zip(idx).for_each(|(o, i)| *o = i as u8);
    true
}
