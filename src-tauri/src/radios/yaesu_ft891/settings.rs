//! FT-891 menu settings over CAT `EX`.
//!
//! Every emitted menu ([`FIELDS`], generated) was written, accepted, read back
//! exactly and restored on Tim's radio (`scratchpad/yaesu_ft891/settings/
//! MEASURED.md`): 151 of the radio's 159 menus. The PTT/keying/ATAS/tuner
//! selects were measured into a dummy load at 5 W, with the radio's TX state
//! read after every write (it never keyed). The 8 withheld are the CAT link's
//! own settings (a change cuts the session that made it), the frequency
//! calibration, RESET, and the firmware versions.
//!
//! A set answer in the backup is byte-for-byte the command that restores it
//! (`EX0101` + P2 + `;`), so a settings write is just the menus that differ,
//! each read back.

use std::path::Path;

use serde_json::Value;
use serialport::SerialPort;

use super::cat::{query, set};
use super::ft891_settings_table::FIELDS;
use super::image::Ft891Image;
use crate::radios::driver::{
    with_restore_hint, SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter,
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    /// The radio's own number, inclusive bounds, in `step`s from `lo`. `signed`
    /// fields carry a `+`/`-` before their `digits`. `listed`: the form shows a
    /// dropdown of every value, so the profile holds the number as TEXT ("20");
    /// otherwise a number box and a JSON number.
    Int { lo: i32, hi: i32, step: i32, signed: bool, listed: bool },
    /// 0 = off/disable, 1 = on/enable.
    Bool,
    /// `(stored code, label)` — codes are the book's, labels in its order.
    Choice(&'static [(u16, &'static str)]),
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Field {
    /// The 4-digit menu number, `"0101"` = 01-01.
    pub menu: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    /// P2 digits, not counting a sign.
    pub digits: u8,
    pub kind: Kind,
}

fn p2_of<'a>(f: &Field, answer: &'a str) -> Option<&'a str> {
    answer.strip_prefix("EX")?.strip_prefix(f.menu)?.strip_suffix(';')
}

fn decode_field(f: &Field, answer: &str) -> Value {
    let Some(p2) = p2_of(f, answer) else { return Value::Null };
    let num = |s: &str| s.parse::<i32>().ok();
    match f.kind {
        Kind::Int { signed, listed, .. } => {
            let v = if signed {
                let (sign, rest) = p2.split_at(1.min(p2.len()));
                num(rest).map(|n| if sign == "-" { -n } else { n })
            } else {
                num(p2)
            };
            match v {
                Some(n) if listed => Value::from(n.to_string()),
                Some(n) => Value::from(n),
                None => Value::Null,
            }
        }
        Kind::Bool => match p2 {
            "0" => Value::Bool(false),
            "1" => Value::Bool(true),
            _ => Value::Null,
        },
        Kind::Choice(opts) => num(p2)
            .and_then(|c| opts.iter().find(|(code, _)| *code as i32 == c))
            .map(|(_, l)| Value::from(*l))
            .unwrap_or(Value::Null),
    }
}

/// The P2 a profile value encodes to, or why it cannot be written.
fn encode_field(f: &Field, v: &Value) -> Result<String, String> {
    let w = f.digits as usize;
    match f.kind {
        Kind::Int { lo, hi, step, signed, .. } => {
            // A dropdown hands back the value as text, a number box as a number.
            let n = v
                .as_i64()
                .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i64>().ok()))
                .ok_or_else(|| format!("{} is not a whole number", f.label))? as i32;
            if n < lo || n > hi {
                return Err(format!("{} is {n}, outside {lo}–{hi}", f.label));
            }
            if (n - lo) % step != 0 {
                return Err(format!("{} is {n}; the radio takes steps of {step} from {lo}", f.label));
            }
            Ok(if signed {
                format!("{}{:0w$}", if n < 0 { '-' } else { '+' }, n.abs())
            } else {
                format!("{n:0w$}")
            })
        }
        Kind::Bool => {
            let b = v.as_bool().ok_or_else(|| format!("{} is not on/off", f.label))?;
            Ok(if b { "1" } else { "0" }.to_string())
        }
        Kind::Choice(opts) => {
            let s = v.as_str().ok_or_else(|| format!("{} is not one of its options", f.label))?;
            let (code, _) = opts
                .iter()
                .find(|(_, l)| *l == s)
                .ok_or_else(|| format!("{} is {s:?}, which is not one of the radio's options", f.label))?;
            Ok(format!("{code:0w$}"))
        }
    }
}

/// The CW keyer memory texts (`KM1`-`KM5`) — not menus, but codeplug data a
/// contest or POTA operator keeps. Measured on memory 3 (`settings/km-probe.txt`):
/// 50 characters including the radio's `}` end-of-message marker (51 refused);
/// without the `}` the radio pads the text with spaces to 50, which the keyer
/// would send as silence. Lower case is stored as upper case.
pub(crate) const KEYER_LEN: usize = 49;
/// Every character the radio stored when asked to (km-probe.txt).
const KEYER_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 /?.,=+-()':@!&";

pub(crate) fn keyer_key(n: u8) -> String {
    format!("keyer-memory-{n}")
}

fn decode_keyer(n: u8, answer: &str) -> Value {
    let Some(body) = answer.strip_prefix(&format!("KM{n}")).and_then(|a| a.strip_suffix(';')) else {
        return Value::Null;
    };
    let text = body.split_once('}').map(|(t, _)| t).unwrap_or(body).trim_end();
    Value::from(text)
}

fn encode_keyer(n: u8, v: &Value) -> Result<String, String> {
    let label = format!("Keyer Memory {n}");
    let text = v.as_str().ok_or_else(|| format!("{label} is not text"))?.trim_end().to_ascii_uppercase();
    if text.chars().count() > KEYER_LEN {
        return Err(format!("{label} is {} characters; the radio holds {KEYER_LEN}", text.chars().count()));
    }
    if let Some(c) = text.chars().find(|c| !KEYER_CHARS.contains(*c)) {
        return Err(format!("{label} has {c:?}, which the keyer cannot send"));
    }
    Ok(format!("KM{n}{text}}};"))
}

/// Every emitted field, decoded out of a backup.
pub(crate) fn decode_settings(img: &Ft891Image) -> Value {
    let mut out: serde_json::Map<String, Value> = FIELDS
        .iter()
        .map(|f| {
            let v = img.menus.get(f.menu).map(|a| decode_field(f, a)).unwrap_or(Value::Null);
            (f.key.to_string(), v)
        })
        .collect();
    for (n, a) in &img.keyer {
        out.insert(keyer_key(*n), decode_keyer(*n, a));
    }
    Value::Object(out)
}

/// Patch the profile's settings into `img`'s menus. Returns how many fields the
/// profile set and a note for each it could not. Blank means "leave alone".
pub(crate) fn apply_profile_settings(
    img: &mut Ft891Image,
    settings: &Value,
) -> Result<(usize, Vec<String>), String> {
    let obj = settings.as_object().ok_or("profile settings are not a JSON object")?;
    let (mut set_count, mut notes) = (0, Vec::new());
    for f in &FIELDS {
        let Some(v) = obj.get(f.key) else { continue };
        if v.is_null() || v.as_str() == Some("") {
            continue;
        }
        match encode_field(f, v) {
            Ok(p2) => {
                img.menus.insert(f.menu.to_string(), format!("EX{}{p2};", f.menu));
                set_count += 1;
            }
            Err(e) => notes.push(format!("{e} — left as the radio had it")),
        }
    }
    for n in 1..=5u8 {
        let Some(v) = obj.get(&keyer_key(n)) else { continue };
        if v.is_null() || v.as_str() == Some("") {
            continue;
        }
        match encode_keyer(n, v) {
            Ok(cmd) => {
                img.keyer.insert(n, cmd);
                set_count += 1;
            }
            Err(e) => notes.push(format!("{e} — left as the radio had it")),
        }
    }
    Ok((set_count, notes))
}

/// Write the emitted menus and keyer texts that differ between `current` and
/// `target`, then read each back. Menus outside [`FIELDS`] are never written, whatever the
/// target holds — a backup carries CAT RATE and the calibration too.
pub(crate) fn write_menus(
    p: &mut dyn SerialPort,
    current: &Ft891Image,
    target: &Ft891Image,
) -> Result<(Vec<&'static str>, Vec<String>), String> {
    let mut written = Vec::new();
    for f in &FIELDS {
        let Some(want) = target.menus.get(f.menu) else { continue };
        if current.menus.get(f.menu) == Some(want) {
            continue;
        }
        if p2_of(f, want).is_none() {
            return Err(format!("menu {}: {want:?} is not a menu answer", f.menu));
        }
        set(p, want).map_err(|e| format!("{} (menu {}-{}): {e}", f.label, &f.menu[..2], &f.menu[2..]))?;
        written.push(f.menu);
    }
    let mut keyer = Vec::new();
    for (n, want) in &target.keyer {
        if current.keyer.get(n) == Some(want) {
            continue;
        }
        // A backup carries the radio's own answer, which need not be this
        // module's encoding: text written by other software is stored WITHOUT
        // the `}` marker, space-padded to 50 (km-probe.txt). Send any well-formed
        // line as-is (review finding: such a restore failed after the memories
        // were already written); a profile's text was encoded by encode_keyer.
        let body = want.strip_prefix(&format!("KM{n}")).and_then(|b| b.strip_suffix(';'));
        if !body.is_some_and(|b| b.chars().count() <= KEYER_LEN + 1 && !b.contains(';')) {
            return Err(format!("keyer memory {n}: {want:?} is not a keyer text this radio takes"));
        }
        set(p, want).map_err(|e| format!("keyer memory {n}: {e}"))?;
        keyer.push(*n);
    }
    let mut mismatched = Vec::new();
    for m in &written {
        let back = query(p, &format!("EX{m};"))?;
        let want = &target.menus[*m];
        if &back != want {
            mismatched.push(format!("menu {}-{}: wrote {want}, reads back {back}", &m[..2], &m[2..]));
        }
    }
    for n in &keyer {
        let back = query(p, &format!("KM{n};"))?;
        let want = &target.keyer[n];
        if &back != want {
            mismatched.push(format!("keyer memory {n}: wrote {want}, reads back {back}"));
        }
    }
    const KM: [&str; 6] = ["", "KM1", "KM2", "KM3", "KM4", "KM5"];
    written.extend(keyer.iter().map(|n| KM[*n as usize]));
    Ok((written, mismatched))
}

impl SettingsReader for super::YaesuFt891 {
    /// A full CAT read; the record is the session's backup.
    fn read_settings(&self, port: &str, _schema_json: &str) -> Result<SettingsCapture, String> {
        let (_p, img) = super::read_from_radio(port)?;
        Ok(SettingsCapture { settings: decode_settings(&img), backup: img.to_bytes(), backup_ext: "txt" })
    }
}

impl SettingsWriter for super::YaesuFt891 {
    /// Read and back up, patch, write the menus that differ, read each back —
    /// one CAT session. Memories are not touched.
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &Path,
    ) -> Result<SettingsWriteReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = backup_dir.join(format!("ft891-presettings-{stamp}.txt"));

        let (mut p, base) = super::read_from_radio(port)?;
        std::fs::write(&backup_path, base.to_bytes())
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let mut settings = settings.clone();
        let mut notes = crate::radios::settings_bounds::strip_out_of_range(schema_json, &mut settings);
        let mut target = base.clone();
        let (fields_written, skipped) = apply_profile_settings(&mut target, &settings)?;
        notes.extend(skipped);

        let (written, mismatched) = write_menus(&mut *p, &base, &target).map_err(|e| {
            with_restore_hint(
                e,
                &backup_path,
                "Keep that file — it is the radio as it was read, and \"Restore backup…\" \
                 sends it back over the same cable.",
            )
        })?;
        if written.is_empty() {
            notes.push("The radio already holds every value in the profile; nothing was written.".into());
        }
        notes.extend(mismatched.iter().cloned());

        Ok(SettingsWriteReport {
            fields_written,
            verified: Some(mismatched.is_empty()),
            note: (!notes.is_empty()).then(|| notes.join(" ")),
            backup_path: backup_path.to_string_lossy().to_string(),
            expected_path: None,
            windows_written: written
                .iter()
                .map(|m| if m.starts_with("KM") { m.to_string() } else { format!("{}-{}", &m[..2], &m[2..]) })
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    const DUMP: &str = include_str!("tim_dump_01.txt");

    #[test]
    fn the_table_and_the_schema_describe_the_same_fields() {
        let schema: Vec<Value> =
            serde_json::from_str(include_str!("../../ft891_settings_schema.json")).unwrap();
        let all: Vec<&Value> = schema.iter().filter(|f| f["type"] != "section").collect();
        assert_eq!(all.len(), FIELDS.len() + 5, "151 menus + 5 keyer texts");
        // Each keyer text sits directly under its 04-07…04-11 TEXT/MESSAGE menu:
        // a separate section at the bottom of the tab read as "no text at all".
        for n in 1..=5u8 {
            let at = all.iter().position(|f| f["key"] == format!("cw-memory-{n}").as_str()).unwrap();
            let k = all[at + 1];
            assert_eq!((k["key"].as_str(), k["type"].as_str()), (Some(keyer_key(n).as_str()), Some("text")));
            assert_eq!(k["max_length"].as_u64(), Some(KEYER_LEN as u64));
        }
        let fields: Vec<&Value> =
            all.into_iter().filter(|f| !f["key"].as_str().unwrap().starts_with("keyer-memory-")).collect();
        for (s, f) in fields.iter().zip(FIELDS.iter()) {
            assert_eq!(s["key"], f.key);
            match f.kind {
                Kind::Int { lo, hi, step, listed: true, .. } => {
                    let want: Vec<String> = (lo..=hi).step_by(step as usize).map(|v| v.to_string()).collect();
                    let got: Vec<&str> =
                        s["options"].as_array().unwrap().iter().map(|o| o.as_str().unwrap()).collect();
                    let want: Vec<&str> = want.iter().map(String::as_str).collect();
                    assert_eq!((s["type"].as_str(), got), (Some("select"), want), "{}", f.key);
                }
                Kind::Int { lo, hi, .. } => {
                    assert_eq!((s["type"].as_str(), s["min"].as_i64(), s["max"].as_i64()),
                        (Some("integer"), Some(lo as i64), Some(hi as i64)), "{}", f.key)
                }
                Kind::Bool => assert_eq!(s["type"], "boolean", "{}", f.key),
                Kind::Choice(opts) => {
                    let labels: Vec<&str> = opts.iter().map(|(_, l)| *l).collect();
                    let got: Vec<&str> =
                        s["options"].as_array().unwrap().iter().map(|o| o.as_str().unwrap()).collect();
                    assert_eq!(got, labels, "{}", f.key);
                }
            }
        }
        let keys: BTreeSet<&str> = FIELDS.iter().map(|f| f.key).collect();
        assert_eq!(keys.len(), FIELDS.len(), "duplicate key");
        // Every key in the schema, sections included, is unique — the form keys
        // its React children by them ("section-general-05" appeared twice).
        let all: BTreeSet<&str> = schema.iter().map(|f| f["key"].as_str().unwrap()).collect();
        assert_eq!(all.len(), schema.len(), "duplicate schema key");
    }

    #[test]
    fn the_links_own_menus_and_reset_are_never_fields() {
        for m in ["0506", "0507", "0508", "0517", "1701", "1801", "1802", "1803"] {
            assert!(!FIELDS.iter().any(|f| f.menu == m), "menu {m} must not be emitted");
        }
    }

    #[test]
    fn every_field_decodes_tims_radio_and_re_encodes_to_its_own_answer() {
        let img = Ft891Image::parse(DUMP.as_bytes()).unwrap();
        let s = decode_settings(&img);
        let mut back = img.clone();
        let (n, notes) = apply_profile_settings(&mut back, &s).unwrap();
        assert_eq!(n, FIELDS.len(), "{notes:?}");
        assert_eq!(back.menus, img.menus, "the radio's own values re-encode byte for byte");
        // Spot values from the read: 09-04 = 100 kHz, 09-05 = 1000 kHz, 05-06 untouched.
        assert_eq!(s["rpt-shift-28"], "100");
        assert_eq!(s["rpt-shift-50"], "1000");
        assert!(s["contest-number"].is_number(), "the one number box");
        assert!(s.get("cat-rate").is_none());
    }

    #[test]
    fn bad_values_are_named_and_left_alone_not_sent() {
        let img = Ft891Image::parse(DUMP.as_bytes()).unwrap();
        let mut t = img.clone();
        let v = serde_json::json!({
            "agc-fast-delay": 310, "quick-split-freq": -5, "keyer-type": "Straight", "zin-led": true,
            "contour-level": 21
        });
        let (n, notes) = apply_profile_settings(&mut t, &v).unwrap();
        assert_eq!(n, 2, "{notes:?}");
        assert_eq!(t.menus["0513"], "EX0513-05;");
        assert_eq!(t.menus["0206"], "EX02061;");
        assert_eq!(t.menus["0101"], img.menus["0101"], "310 is not a 20 ms step");
        assert!(notes.iter().any(|n| n.contains("steps of 20")), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("Straight")), "{notes:?}");
        assert!(notes.iter().any(|n| n.contains("outside -40–20")), "{notes:?}");
    }

    /// 04-04 as the radio's SCREEN reads it (screen check 2026-11-28): raw 241
    /// shows "270 sec", so 1-240 are seconds and 241-255 are 30 s steps to 690.
    #[test]
    fn the_beacon_interval_is_seconds_then_thirty_second_steps() {
        let f = FIELDS.iter().find(|f| f.menu == "0404").unwrap();
        assert_eq!(decode_field(f, "EX0404000;"), "Off");
        assert_eq!(decode_field(f, "EX0404240;"), "240 s");
        assert_eq!(decode_field(f, "EX0404241;"), "270 s");
        assert_eq!(decode_field(f, "EX0404255;"), "690 s");
        assert_eq!(encode_field(f, &Value::from("270 s")).unwrap(), "241");
        assert!(encode_field(f, &Value::from("300 s")).is_ok());
        assert!(encode_field(f, &Value::from("250 s")).is_err(), "not a value the radio has");
    }

    /// Review finding: a backup's keyer text stored WITHOUT `}` (written by other
    /// software) is the radio's own answer and must restore as-is.
    #[test]
    fn a_backup_keyer_text_without_the_marker_restores() {
        use crate::radios::fake_port::FakePort;
        use crate::radios::yaesu_ft891::cat::fake::FakeFt891;
        let mut answers = BTreeMap::new();
        answers.insert("ID;".to_string(), "ID0650;".to_string());
        let current = Ft891Image::default();
        let mut target = Ft891Image::default();
        let padded = format!("KM2{:<50};", "WW8L");
        target.keyer.insert(2, padded.clone());
        let mut p = FakePort::new(EchoEx(FakeFt891::new(answers)));
        let (written, mismatched) = write_menus(&mut p, &current, &target).unwrap();
        assert_eq!((written, mismatched.len()), (vec!["KM2"], 0));
        assert!(p.radio.0.log.contains(&padded));
        // Malformed is still refused, before anything is sent.
        target.keyer.insert(2, "KM2A;B};".into());
        assert!(write_menus(&mut p, &current, &target).is_err());
    }

    #[test]
    fn keyer_texts_round_trip_as_the_radio_stores_them() {
        // The radio's own answers from km-probe.txt and the dump's shape.
        assert_eq!(decode_keyer(4, "KM4DE FT-891 K};"), "DE FT-891 K");
        assert_eq!(decode_keyer(3, "KM3};"), "");
        assert_eq!(decode_keyer(3, "KM3TEST ONE                                          ;"), "TEST ONE");
        assert_eq!(encode_keyer(4, &Value::from("de ft-891 k")).unwrap(), "KM4DE FT-891 K};");
        assert!(encode_keyer(1, &Value::from("X".repeat(50))).unwrap_err().contains("49"));
        assert!(encode_keyer(1, &Value::from("CQ #1")).unwrap_err().contains("'#'"));
        assert_eq!(encode_keyer(2, &Value::from("A".repeat(49))).unwrap().len(), 3 + 49 + 2);
    }

    #[test]
    fn a_settings_write_sends_only_what_changed_and_never_the_link_menus() {
        use crate::radios::fake_port::FakePort;
        use crate::radios::yaesu_ft891::cat::fake::FakeFt891;
        let img = Ft891Image::parse(DUMP.as_bytes()).unwrap();
        let mut answers: BTreeMap<String, String> =
            img.menus.iter().map(|(m, a)| (format!("EX{m};"), a.clone())).collect();
        answers.insert("ID;".into(), "ID0650;".into());
        let mut target = img.clone();
        target.menus.insert("0504".into(), "EX0504050;".into());
        target.menus.insert("0506".into(), "EX05063;".into()); // a tampered backup: CAT RATE
        target.keyer.insert(5, "KM5R 5NN TU K};".into());
        let mut fake = FakeFt891::new(answers);
        // Sets of EX are stored as the read answer.
        fake.refuse.clear();
        let mut p = FakePort::new(EchoEx(fake));
        let (written, mismatched) = write_menus(&mut p, &img, &target).unwrap();
        assert_eq!(written, vec!["0504", "KM5"]);
        assert!(mismatched.is_empty(), "{mismatched:?}");
        assert!(!p.radio.0.log.iter().any(|c| c.starts_with("EX0506") && c.len() > 7));
    }

    /// The memory fake answers EX reads from its table; give it EX sets too.
    struct EchoEx(crate::radios::yaesu_ft891::cat::fake::FakeFt891);
    impl crate::radios::fake_port::FakeRadio for EchoEx {
        fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
            if let Some(end) = req.iter().position(|&b| b == b';') {
                let cmd = String::from_utf8_lossy(&req[..=end]).to_string();
                if cmd.starts_with("EX") && cmd.len() > 7 {
                    self.0.log.push(cmd.clone());
                    self.0.answers.insert(format!("EX{};", &cmd[2..6]), cmd);
                    return end + 1;
                }
                if cmd.starts_with("KM") && cmd.len() > 4 {
                    self.0.log.push(cmd.clone());
                    self.0.answers.insert(format!("KM{};", &cmd[2..3]), cmd);
                    return end + 1;
                }
            }
            self.0.step(req, out)
        }
    }
}
