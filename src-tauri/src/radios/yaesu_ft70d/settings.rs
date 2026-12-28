//! FT-70D settings: read out of, and written into, the clone image.
//!
//! The table (`settings_table.rs`) and the form schema come from one run of
//! `scripts/yaesu_ft70d/gen_settings.py`, whose notes say where CHIRP and
//! Yaesu's ADMS-10 disagree and which was followed.
//!
//! - A stored value the form cannot show reads blank, never as a guess, and a
//!   blank leaves the radio's bytes alone.
//! - A value that reads back as what the image already holds is not rewritten,
//!   so a profile read off a radio re-encodes to that radio's bytes.
//! - The scan widths and the volume sit in the VFO A state block, which the
//!   radio keeps twice: both copies are written, and `layout::fix_checksums`
//!   redoes the blocks' own sums.
//! - Two combinations are refused, because the radio would not take them from
//!   its own menus: the same number twice in a pager code, and the power-on
//!   password switched on with no password stored.

use serde_json::{json, Value};

use super::layout::{has_weather_alert, HEADER_LEN};
use super::memory::{cells_text, NAME_CHARS};
use super::settings_table::{Field, Kind, Set, FIELDS};
pub(crate) use crate::radios::yaesu_ft60::settings::{not_written, parse_schema, SchemaField};

/// The settings sit in the system area below the bank tables, the DTMF
/// memories, the VFO A state and the digital block: nothing else.
const _: () = {
    let mut i = 0;
    while i < FIELDS.len() {
        let at = FIELDS[i].at;
        assert!(at > HEADER_LEN);
        assert!(
            (at >= 0x47F && at < 0x500)
                || (at >= 0x64A && at < 0x6C9)
                || (at >= 0x94A && at < 0x9EA)
                || (at >= 0xCECA && at < 0xD04A)
        );
        i += 1;
    }
};

/// ADMS-10 `tbl_Dtmf`: one index per cell.
const DTMF_CHARS: &[u8; 17] = b"0123456789ABCD*#-";
const DTMF_LEN: usize = 16;
const PASSWORD_LEN: usize = 4;

fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

fn mask(width: u8) -> u8 {
    ((1u16 << width) - 1) as u8
}

fn allowed(set: Set, c: u8) -> bool {
    match set {
        Set::Name => NAME_CHARS.contains(&c),
        Set::Call => c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'-' || c == b'/',
    }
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
    let option = |i: Option<usize>| i.and_then(|i| sf.options.get(i)).map_or(Value::Null, |o| json!(o));
    match f.kind {
        Kind::Bits { shift, width } => {
            let raw = (image[f.at] >> shift) & mask(width);
            if sf.ty == "boolean" {
                return json!(raw != 0);
            }
            option(raw.checked_sub(f.bias).map(usize::from))
        }
        Kind::Map { values } => option(values.iter().position(|&v| v == image[f.at])),
        Kind::Text { len, .. } => {
            let cells = &image[f.at..f.at + len];
            let shown = cells.iter().take_while(|&&b| b != 0xFF);
            if shown.clone().any(|&b| !(0x20..0x7F).contains(&b)) {
                return Value::Null;
            }
            json!(cells_text(cells))
        }
        Kind::Dtmf => cells(&image[f.at..f.at + DTMF_LEN], DTMF_CHARS),
        Kind::Password => cells(&image[f.at..f.at + PASSWORD_LEN], &DTMF_CHARS[..10]),
    }
}

/// Indices into `table` up to the first `FF`; blank when one is not in it.
fn cells(raw: &[u8], table: &[u8]) -> Value {
    raw.iter()
        .take_while(|&&c| c != 0xFF)
        .map(|&c| table.get(c as usize).map(|&b| b as char))
        .collect::<Option<String>>()
        .map_or(Value::Null, |s| json!(s))
}

// ============================================================
// Encode
// ============================================================

/// Apply the profile's values to `image`. Returns how many fields were placed
/// (written, or already as asked) and one note per value not written.
pub(crate) fn apply_settings(image: &mut [u8], schema_json: &str, settings: &Value) -> Result<(usize, Vec<String>), String> {
    let empty = serde_json::Map::new();
    let values = match settings {
        Value::Object(m) => m,
        Value::Null => &empty,
        _ => return Err("profile settings are not an object".into()),
    };
    let before = image.to_vec();
    let mut placed = 0;
    let mut notes = Vec::new();
    for sf in parse_schema(schema_json)? {
        let Some(f) = field(&sf.key) else { continue };
        // Blank is "not set": the radio keeps its own (#128). Clearing a text
        // or a DTMF memory is not offered.
        let Some(value) =
            values.get(&sf.key).filter(|v| !v.is_null() && !v.as_str().is_some_and(|s| s.trim().is_empty()))
        else {
            continue;
        };
        let unchanged = read_value(image, f, &sf) == *value;
        if !unchanged && !has_weather_alert(image) && (f.key == "wx_alt" || (matches!(f.key, "p1" | "p2") && *value == json!("WX ALERT"))) {
            notes.push(format!("{} (only the USA version has the weather alert)", sf.label));
            continue;
        }
        if unchanged || put(image, f, &sf, value) {
            placed += 1;
        } else {
            let shown = value.as_str().map_or_else(|| value.to_string(), |s| format!("\"{s}\""));
            let why = match (f.kind, sf.ty.as_str()) {
                (Kind::Dtmf, _) => "at most 16 of 0-9, A-D, *, # and -",
                (Kind::Password, _) => "exactly 4 digits",
                (Kind::Text { set: Set::Call, .. }, _) => "at most 10 of A-Z, 0-9, - and /, not starting with - or /",
                (Kind::Text { .. }, _) => "at most 6 characters the radio has",
                (_, "boolean") => "not on or off",
                _ => "not one of this radio's options",
            };
            notes.push(format!("{} {shown} ({why})", sf.label));
        }
    }
    check_pairs(image, &before, &mut placed, &mut notes);
    Ok((placed, notes))
}

/// The two refused combinations, judged on the finished image and put back to
/// what the radio held.
fn check_pairs(image: &mut [u8], before: &[u8], placed: &mut usize, notes: &mut Vec<String>) {
    let at = |key: &str| field(key).expect("a table key").at;
    for (first, name) in [("pag_cdr1", "Pager Receive Code"), ("pag_cdt1", "Pager Transmit Code")] {
        let a = at(first);
        if image[a..a + 2] != before[a..a + 2] && image[a] == image[a + 1] {
            *placed -= (0..2).filter(|i| image[a + i] != before[a + i]).count();
            image[a..a + 2].copy_from_slice(&before[a..a + 2]);
            notes.push(format!("{name} (its two numbers must differ)"));
        }
    }
    let on = at("passwd");
    let digits = &image[at("pswdwt")..at("pswdwt") + PASSWORD_LEN];
    if image[on] & 1 == 1 && before[on] & 1 == 0 && digits.iter().any(|&d| d > 9) {
        image[on] &= !1;
        *placed -= 1;
        notes.push("Password (menu 40) on (the radio has no 4-digit password stored, and the profile gives none)".into());
    }
}

fn put(image: &mut [u8], f: &Field, sf: &SchemaField, value: &Value) -> bool {
    let index = || value.as_str().and_then(|s| sf.options.iter().position(|o| o == s));
    match f.kind {
        Kind::Bits { shift, width } => {
            let n = if sf.ty == "boolean" {
                value.as_bool().map(u8::from)
            } else {
                index().and_then(|i| u8::try_from(i).ok()).and_then(|i| i.checked_add(f.bias))
            };
            let Some(n) = n.filter(|&n| n <= mask(width)) else { return false };
            for at in std::iter::once(f.at).chain(f.mirror) {
                image[at] = (image[at] & !(mask(width) << shift)) | (n << shift);
            }
            true
        }
        Kind::Map { values } => match index().and_then(|i| values.get(i)) {
            Some(&n) => {
                image[f.at] = n;
                true
            }
            None => false,
        },
        Kind::Text { len, cells, set } => {
            let Some(text) = value.as_str().map(|t| t.trim_end().to_uppercase()) else { return false };
            if text.len() > len || !text.bytes().all(|b| allowed(set, b)) {
                return false;
            }
            // The radio's call sign starts with a letter or a digit (CHIRP).
            if set == Set::Call && text.starts_with(['-', '/']) {
                return false;
            }
            if set == Set::Name {
                // The two bytes before the text say which cells are double
                // width; ASCII has none.
                image[f.at - 2..f.at].fill(0);
            }
            image[f.at..f.at + cells].fill(0xFF);
            image[f.at..f.at + text.len()].copy_from_slice(text.as_bytes());
            true
        }
        Kind::Dtmf => put_cells(&mut image[f.at..f.at + DTMF_LEN], DTMF_CHARS, value, 1),
        Kind::Password => {
            put_cells(&mut image[f.at..f.at + PASSWORD_LEN], &DTMF_CHARS[..10], value, PASSWORD_LEN)
        }
    }
}

fn put_cells(cells: &mut [u8], table: &[u8], value: &Value, least: usize) -> bool {
    let Some(text) = value.as_str().map(|t| t.trim().to_ascii_uppercase()) else { return false };
    let codes: Option<Vec<u8>> =
        text.bytes().map(|b| table.iter().position(|&c| c == b).map(|i| i as u8)).collect();
    match codes {
        Some(c) if (least..=cells.len()).contains(&c.len()) => {
            cells.fill(0xFF);
            cells[..c.len()].copy_from_slice(&c);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::radios::yaesu_ft70d::layout::{check_image, fix_checksums};

    pub(crate) fn schema() -> &'static str {
        crate::seed::YAESU_FT70D_SCHEMA
    }

    pub(crate) fn img() -> Vec<u8> {
        include_bytes!("testdata/chirp-ft70d.img").to_vec()
    }

    fn apply(image: &mut [u8], json: Value) -> (usize, Vec<String>) {
        apply_settings(image, schema(), &json).unwrap()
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
        assert_eq!(keys.len(), 72);
    }

    /// The radio's image against the Advance Manual's defaults, in bold in its
    /// Set Mode table: an offset or an option list out of place would not land
    /// on all of them.
    #[test]
    fn the_radio_image_decodes_to_the_manuals_defaults() {
        let d = decode_settings(&img(), schema()).unwrap();
        for (key, want) in [
            ("apo", json!("OFF")),
            ("bclo", json!(false)),
            ("beep", json!("KEY+SC")),
            ("bep_lvl", json!("LEVEL 4")),
            ("bep_edg", json!(false)),
            ("bep_stb", json!("ON")),
            ("bsy_led", json!(true)),
            ("dimmer", json!("LEVEL 6")),
            ("dig_pop", json!("10 s")),
            ("dig_vw", json!("OFF")),
            ("dt_dly", json!("450 ms")),
            ("dt_spd", json!("50 ms")),
            ("dw_int", json!("5.0 s")),
            ("dw_rsm", json!("HOLD")),
            ("dw_rvt", json!(false)),
            ("gm_rng", json!("IN RNG")),
            ("gm_int", json!("NORMAL")),
            ("hm_vfo", json!(true)),
            ("lock", json!("K+D")),
            ("mcgain", json!("LEVEL 5")),
            ("mw_mod", json!("NEXT")),
            ("pag_abk", json!(false)),
            ("pag_cdr1", json!("05")),
            ("pag_cdr2", json!("47")),
            ("pag_cdt1", json!("05")),
            ("pag_cdt2", json!("47")),
            ("passwd", json!(false)),
            ("ptt_dly", json!("OFF")),
            ("rpt_ars", json!(true)),
            ("rxsave", json!("0.2 s")),
            ("scm_wth", json!("ALL")),
            ("scn_lmp", json!(true)),
            ("scn_rsm", json!("5.0 s")),
            ("scn_str", json!("2.0 s")),
            ("p1", json!("DC VOLT")),
            ("p2", json!("RX MODE")),
            ("w_dgid", json!("AUTO")),
            ("opn_msg", json!("MSG")),
            ("sql_exp", json!(false)),
            ("ts_mut", json!(true)),
            ("ts_spd", json!("FAST")),
            ("wx_alt", json!(false)),
            ("lamp", json!("5 s")),
            // This image is an export radio's, whose factory settings are not
            // the table's on these five; Yaesu's own export factory image holds
            // the same, and its Japanese one the table's HOME, MONI, ALL, ALL,
            // OFF.
            ("hm_rv", json!("REV")),
            ("m_tcl", json!("T-CALL")),
            ("scv_wth", json!("BAND")),
            ("vfo_mod", json!("BAND")),
            ("tot", json!("3.0 min")),
        ] {
            assert_eq!(d[key], want, "{key}");
        }
    }

    #[test]
    fn a_profile_read_off_the_radio_changes_nothing() {
        let image = img();
        let d = decode_settings(&image, schema()).unwrap();
        let mut again = image.clone();
        let (_, notes) = apply(&mut again, d);
        assert!(notes.is_empty(), "{notes:?}");
        assert!(again == image);
        fix_checksums(&mut again);
        assert!(again == image, "the radio's own sums are these sums");
    }

    #[test]
    fn values_land_where_both_sources_put_them() {
        let mut image = img();
        let (n, notes) = apply(
            &mut image,
            json!({"scm_wth": "BAND", "volume": "LEVEL 20", "bell": "CONT", "dig_pop": "CONT", "ams_tx": "TX DIGITAL",
                   "mycall": "w8abc/p", "opn_text": "hello", "dtmf_0": "12a*#-", "p2": "MY CALLSIGN",
                   "passwd": true, "pswdwt": "0420", "gm_int": "OFF", "bep_stb": "OFF"}),
        );
        assert_eq!((n, notes.len()), (13, 0), "{notes:?}");
        assert_eq!((image[0x69B], image[0x71B]), (3, 3), "the block and its spare");
        assert_eq!((image[0x6B6], image[0x736]), (20, 20));
        assert_eq!((image[0x4BF], image[0xCF37], image[0xCF7C], image[0x4FC], image[0xCF7E]), (21, 18, 3, 78, 0));
        assert_eq!(&image[0xCED0..0xCEDA], b"W8ABC/P\xFF\xFF\xFF");
        assert_eq!(&image[0x482..0x492], b"HELLO\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF");
        assert_eq!(&image[0x9DA..0x9E1], &[1, 2, 10, 14, 15, 16, 0xFF], "CH0 is the tenth");
        assert_eq!((&image[0x496..0x49A], image[0x4EC] & 1), (&[0, 4, 2, 0][..], 1));
        assert_eq!(image[0x4EB] >> 4 & 3, 2);
        fix_checksums(&mut image);
        check_image(&image).unwrap();
        let d = decode_settings(&image, schema()).unwrap();
        assert_eq!((&d["mycall"], &d["dtmf_0"], &d["pswdwt"]), (&json!("W8ABC/P"), &json!("12A*#-"), &json!("0420")));
    }

    #[test]
    fn a_value_the_radio_cannot_take_is_refused_and_named() {
        let mut image = img();
        let before = image.clone();
        let (n, notes) = apply(
            &mut image,
            json!({"tot": "4 h", "dtmf_1": "12345678901234567", "mycall": "W8.ABC", "pswdwt": "12", "bclo": "yes",
                   "passwd": true, "pag_cdr1": "47", "opn_text": "TOOLONG"}),
        );
        assert_eq!(n, 0, "{notes:?}");
        assert_eq!(notes.len(), 8, "{notes:?}");
        assert!(image == before);
        assert_eq!(apply(&mut image, json!({"mycall": "/W8ABC"})).1.len(), 1);
        assert!(notes.join("|").contains("two numbers must differ"));
        assert!(notes.join("|").contains("no 4-digit password"));
    }

    #[test]
    fn only_a_usa_radio_takes_the_weather_alert() {
        let ask = json!({"wx_alt": true, "p1": "WX ALERT", "p2": "MY CALLSIGN"});
        // The anchor is an export radio: ADMS-10 hides both choices there.
        let mut image = img();
        let (n, notes) = apply(&mut image, ask.clone());
        assert_eq!((n, notes.len()), (1, 2), "{notes:?}");
        assert!(notes.iter().all(|t| t.contains("USA")), "{notes:?}");
        let got = decode_settings(&image, schema()).unwrap();
        assert_eq!((&got["wx_alt"], &got["p2"]), (&json!(false), &json!("MY CALLSIGN")));
        // What such a radio already holds is not complained about.
        assert_eq!(apply(&mut image, json!({"wx_alt": false})), (1, vec![]));

        let mut image = img();
        (image[5], image[7]) = (0, 1);
        assert_eq!(apply(&mut image, ask), (3, vec![]));
    }

    #[test]
    fn blank_fields_leave_the_image_alone() {
        let mut image = img();
        let before = image.clone();
        let (n, notes) = apply(&mut image, json!({"dtmf_1": "  ", "apo": null, "nope": 3}));
        assert_eq!((n, notes.len()), (0, 0));
        assert!(image == before);
        // Values nobody names read blank.
        image[0xCF7C] = 1;
        image[0x4BF] = 0;
        let d = decode_settings(&image, schema()).unwrap();
        assert!(d["ams_tx"].is_null() && d["bell"].is_null());
    }
}
