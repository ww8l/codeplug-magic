//! UV-K5 (stock) non-channel settings: decode out of the EEPROM image, patch a
//! profile into it, and the standalone Read / Write over the cable.
//!
//! All 30 global menus plus the programmer-only settings live in one page,
//! 0x0E40-0x0F1F, inside the write range. The field table is generated from
//! `docs/radios/quansheng-uvk5-settings.md`; see `uvk5_settings_table.rs`.
//!
//! ## A blank is not a value
//!
//! Stock reads an out-of-range byte as "use the default", and a RESET leaves the
//! whole page `FF` — so a field the radio has never saved decodes as `null`,
//! and a field the profile leaves blank is never written. A key the profile
//! does not carry stays exactly as the radio had it (this is a patch).
//!
//! ## The write is narrow without trying
//!
//! `protocol::upload` sends only the 0x80 blocks that changed, so a settings
//! write touches the one or two blocks that hold this page and nothing else —
//! the memories are never in the write path for a settings change.
//!
//! ## Deliberately NOT here
//!
//! The power-on password (0x0E98: can lock the operator out), the remote
//! kill/revive codes, the hidden band/TX unlocks at 0x0F40, CHIRP's
//! "language" at 0x0EA1 (the firmware never reads it), and radio-owned state
//! (key lock, TX VFO, the 0x0E80 screen-channel journal).

use std::path::Path;

use serde_json::{json, Value};

use super::protocol::{read_image, upload};
use super::uvk5_settings_table::FIELDS;
use super::{require_stock, verify_and_reboot, QuanshengUvk5};
use crate::radios::driver::{SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter};

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Charset {
    /// Printable ASCII (the power-on message).
    Ascii,
    /// DTMF digits: 0-9 A-D * # (the firmware's `DTMF_ValidateCodes`).
    Dtmf,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    /// 0 = OFF, 1 = ON.
    Bool,
    /// Stored byte is the index into the options, in stored order.
    Enum(&'static [&'static str]),
    /// Stored byte is the option's ASCII character (DTMF separator codes).
    Char(&'static [&'static str]),
    /// A number; `minus1` stores it less one (memory numbers 1-200 as 0-199).
    Int { lo: u8, hi: u8, minus1: bool },
    /// The VOX menu: OFF, or level 1-10 — switch at `addr`, level-1 at `addr+1`.
    Vox,
    /// NUL-padded text in a `len`-byte cell.
    Text {
        len: usize,
        max: usize,
        charset: Charset,
    },
    /// FM broadcast preset: LE16 in 100 kHz units, 760-1080.
    FmPreset,
}

pub(crate) struct SF {
    pub key: &'static str,
    pub label: &'static str,
    pub menu: &'static str,
    pub addr: usize,
    pub kind: Kind,
}

fn charset_ok(c: u8, cs: Charset) -> bool {
    match cs {
        Charset::Ascii => (0x20..=0x7E).contains(&c),
        Charset::Dtmf => c.is_ascii_digit() || b"ABCD*#".contains(&c),
    }
}

/// The value as the form carries it, or `null` for a byte the firmware would
/// treat as "use the default".
fn decode_field(f: &SF, img: &[u8]) -> Value {
    let b = img[f.addr];
    match f.kind {
        Kind::Bool => {
            if b < 2 {
                json!(b == 1)
            } else {
                Value::Null
            }
        }
        Kind::Enum(opts) => opts.get(b as usize).map_or(Value::Null, |o| json!(o)),
        Kind::Char(opts) => opts
            .iter()
            .find(|o| o.as_bytes() == [b])
            .map_or(Value::Null, |o| json!(o)),
        Kind::Int { lo, hi, minus1 } => {
            let n = i32::from(b) + i32::from(minus1);
            if (i32::from(lo)..=i32::from(hi)).contains(&n) {
                json!(n)
            } else {
                Value::Null
            }
        }
        Kind::Vox => match (b, img[f.addr + 1]) {
            (0, _) => json!("OFF"),
            (1, l) if l < 10 => json!((l + 1).to_string()),
            _ => Value::Null,
        },
        Kind::Text { len, charset, .. } => {
            let cell = &img[f.addr..f.addr + len];
            let end = cell
                .iter()
                .position(|&c| c == 0 || c == 0xFF)
                .unwrap_or(len);
            if cell[..end].iter().all(|&c| charset_ok(c, charset)) {
                json!(String::from_utf8_lossy(&cell[..end]))
            } else {
                Value::Null
            }
        }
        Kind::FmPreset => {
            let v = u16::from_le_bytes([b, img[f.addr + 1]]);
            if (760..=1080).contains(&v) {
                json!(format!("{:.1}", f64::from(v) / 10.0))
            } else {
                Value::Null
            }
        }
    }
}

pub(crate) fn decode_settings(image: &[u8]) -> Value {
    Value::Object(
        FIELDS
            .iter()
            .map(|f| (f.key.to_string(), decode_field(f, image)))
            .collect(),
    )
}

#[derive(Debug)]
enum Reject {
    /// A select label this app cannot name: left as the radio had it, with a note.
    Unnameable(String),
    /// Wrong shape or out of range: the write stops before anything is sent.
    Invalid(String),
}

/// Patch one field into the image.
fn encode_field(f: &SF, v: &Value, img: &mut [u8]) -> Result<(), Reject> {
    let bad = |why: String| Reject::Invalid(format!("{} [{}]: {why}", f.label, f.key));
    let label = || {
        v.as_str()
            .ok_or_else(|| bad(format!("expected one of its options, got {v}")))
    };
    match f.kind {
        Kind::Bool => {
            img[f.addr] = u8::from(
                v.as_bool()
                    .ok_or_else(|| bad(format!("expected true/false, got {v}")))?,
            )
        }
        Kind::Enum(opts) | Kind::Char(opts) => {
            let s = label()?;
            let i = opts.iter().position(|o| *o == s).ok_or_else(|| {
                Reject::Unnameable(format!(
                    "{} [{}] holds {s:?}, which this app cannot name; left as the radio had it",
                    f.label, f.menu
                ))
            })?;
            img[f.addr] = if matches!(f.kind, Kind::Char(_)) {
                opts[i].as_bytes()[0]
            } else {
                i as u8
            };
        }
        Kind::Int { lo, hi, minus1 } => {
            let n = v
                .as_i64()
                .ok_or_else(|| bad(format!("expected a number, got {v}")))?;
            if !(i64::from(lo)..=i64::from(hi)).contains(&n) {
                return Err(bad(format!("{n} is outside {lo}..={hi}")));
            }
            img[f.addr] = (n - i64::from(minus1)) as u8;
        }
        Kind::Vox => {
            let s = label()?;
            if s == "OFF" {
                img[f.addr] = 0; // the level byte stays as it was, as on the radio
            } else {
                let n: u8 = s
                    .parse()
                    .ok()
                    .filter(|n| (1..=10).contains(n))
                    .ok_or_else(|| bad(format!("{s:?} is not OFF or 1-10")))?;
                img[f.addr] = 1;
                img[f.addr + 1] = n - 1;
            }
        }
        Kind::Text { len, max, charset } => {
            let s = label()?;
            let s = if charset == Charset::Dtmf {
                s.to_ascii_uppercase()
            } else {
                s.to_string()
            };
            if s.len() > max || !s.bytes().all(|c| charset_ok(c, charset)) {
                return Err(bad(format!(
                    "{s:?} must be at most {max} {} characters",
                    match charset {
                        Charset::Ascii => "printable ASCII",
                        Charset::Dtmf => "DTMF (0-9, A-D, *, #)",
                    }
                )));
            }
            let cell = &mut img[f.addr..f.addr + len];
            cell.fill(0);
            cell[..s.len()].copy_from_slice(s.as_bytes());
        }
        Kind::FmPreset => {
            let s = label()?;
            let mhz: f64 = s
                .trim()
                .parse()
                .map_err(|_| bad(format!("{s:?} is not a frequency in MHz")))?;
            let v = (mhz * 10.0).round();
            if !(760.0..=1080.0).contains(&v) || ((mhz * 10.0) - v).abs() > 1e-6 {
                return Err(bad(format!("{s} MHz is not 76.0-108.0 in 0.1 MHz steps")));
            }
            img[f.addr..f.addr + 2].copy_from_slice(&(v as u16).to_le_bytes());
        }
    }
    Ok(())
}

/// Patch the profile's settings into `image`. Returns how many fields were
/// written and a note for each one deliberately left alone. Stops — with the
/// image untouched — on the first invalid value.
pub(crate) fn apply_profile_settings(
    image: &mut [u8],
    settings: &Value,
) -> Result<(usize, Vec<String>), String> {
    let obj = settings
        .as_object()
        .ok_or("profile settings are not a JSON object")?;
    let mut work = image.to_vec();
    let (mut written, mut notes) = (0, Vec::new());
    for f in &FIELDS {
        let Some(v) = obj.get(f.key) else { continue };
        if v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty()) {
            continue;
        }
        match encode_field(f, v, &mut work) {
            Ok(()) => written += 1,
            Err(Reject::Unnameable(n)) => notes.push(n),
            Err(Reject::Invalid(e)) => return Err(e),
        }
    }
    image.copy_from_slice(&work);
    Ok((written, notes))
}

impl SettingsReader for QuanshengUvk5 {
    /// Reads the whole image (it is also the session's backup) and decodes it.
    fn read_settings(&self, port: &str, _schema_json: &str) -> Result<SettingsCapture, String> {
        let mut p = super::protocol::open_port(port)?;
        let (id, image) = read_image(&mut *p, &mut |_, _| {})?;
        require_stock(&id)?;
        Ok(SettingsCapture {
            settings: decode_settings(&image),
            backup: image,
            backup_ext: "img",
        })
    }
}

impl SettingsWriter for QuanshengUvk5 {
    /// Read + back up, patch, write only the changed block(s), read back,
    /// reboot so the radio loads them.
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &Path,
    ) -> Result<SettingsWriteReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = backup_dir.join(format!("uvk5-presettings-{stamp}.img"));
        let mut p = super::protocol::open_port(port)?;
        let (id, base) = read_image(&mut *p, &mut |_, _| {})?;
        require_stock(&id)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let mut settings = settings.clone();
        let mut notes =
            crate::radios::settings_bounds::strip_out_of_range(schema_json, &mut settings);
        let mut image = base.clone();
        let (fields_written, skipped) = apply_profile_settings(&mut image, &settings)?;
        notes.extend(skipped);

        let blocks = upload(&mut *p, &image, Some(&base), &mut |_, _| {}).map_err(|e| {
            crate::radios::driver::with_restore_hint(
                e,
                &backup_path,
                "Keep that file. It is the radio as it was before this write, and Restore \
                 puts it back.",
            )
        })?;
        if blocks.is_empty() {
            notes.push("The radio already held these settings, so nothing was written.".into());
        }
        let verified = match verify_and_reboot(&mut *p, &image, &blocks) {
            Ok(None) => true,
            Ok(Some(e)) => {
                notes.push(e);
                false
            }
            Err(e) => {
                notes.push(format!(
                    "Written, but the read-back could not run ({e}). Use Read to confirm."
                ));
                false
            }
        };
        Ok(SettingsWriteReport {
            fields_written,
            verified: Some(verified),
            note: (!notes.is_empty()).then(|| notes.join(" ")),
            backup_path: backup_path.to_string_lossy().to_string(),
            expected_path: None,
            windows_written: blocks.iter().map(|a| format!("0x{a:04X}")).collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radios::quansheng_uvk5::protocol::WRITE_END;

    const SCHEMA: &str = include_str!("../../uvk5_settings_schema.json");

    fn blank() -> Vec<u8> {
        vec![0xFF; 0x2000]
    }

    #[test]
    fn table_and_schema_describe_the_same_fields() {
        let schema: Vec<Value> = serde_json::from_str(SCHEMA).unwrap();
        let fields: Vec<&Value> = schema.iter().filter(|e| e["type"] != "section").collect();
        assert_eq!(fields.len(), FIELDS.len());
        for (e, f) in fields.iter().zip(FIELDS.iter()) {
            assert_eq!(e["key"], f.key);
            let ty = match f.kind {
                Kind::Bool => "boolean",
                Kind::Enum(_) | Kind::Char(_) | Kind::Vox => "select",
                Kind::Int { .. } => "integer",
                Kind::Text { .. } | Kind::FmPreset => "text",
            };
            assert_eq!(e["type"], ty, "{}", f.key);
            if let Kind::Enum(o) | Kind::Char(o) = f.kind {
                let opts: Vec<&str> = e["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_str().unwrap())
                    .collect();
                assert_eq!(opts, o, "{}", f.key);
            }
            if let Kind::Int { lo, hi, .. } = f.kind {
                assert_eq!(
                    (e["min"].as_i64(), e["max"].as_i64()),
                    (Some(lo.into()), Some(hi.into())),
                    "{}",
                    f.key
                );
            }
        }
        for s in schema.iter().filter(|e| e["type"] == "section") {
            assert!(s["group"].is_string(), "section {} has no group", s["key"]);
        }
    }

    /// Every byte a field can write is in the settings page, below the write
    /// limit, and clear of what is deliberately not exposed.
    #[test]
    fn every_field_stays_in_the_settings_page() {
        for f in &FIELDS {
            let len = match f.kind {
                Kind::Vox | Kind::FmPreset => 2,
                Kind::Text { len, .. } => len,
                _ => 1,
            };
            let r = f.addr..f.addr + len;
            assert!(
                r.start >= 0x0E40 && r.end <= 0x0F20 && r.end <= WRITE_END,
                "{}",
                f.key
            );
            for (lo, hi, what) in [
                (0x0E80, 0x0E90, "screen journal"),
                (0x0E98, 0x0EA0, "password"),
                (0x0EA1, 0x0EA8, "language/unused"),
                (0x0F30, 0x0F48, "AES key / unlocks"),
            ] {
                assert!(
                    r.end <= lo || r.start >= hi,
                    "{} overlaps the {what}",
                    f.key
                );
            }
        }
    }

    /// The default vector stock 2.01.32 wrote (capture B), and the values Tim
    /// read off the screen for it.
    #[test]
    fn decodes_the_radios_own_defaults_as_the_screen_showed_them() {
        let mut img = blank();
        img[0x0E70..0x0E78].copy_from_slice(&[0x00, 0x07, 0x02, 0x01, 0x00, 0x00, 0x05, 0x02]);
        img[0x0E79..0x0E80].copy_from_slice(&[0x00, 0x00, 0x04, 0x01, 0x05, 0x01, 0x01]);
        img[0x0E90..0x0E98].copy_from_slice(&[0x01, 0x03, 0x08, 0x01, 0x06, 0x01, 0x00, 0x02]);
        img[0x0ED0..0x0EDB].copy_from_slice(&[
            0x01, 0x2A, 0x23, 0x00, 0x05, 0x1E, 0x0A, 0x0A, 0x0A, 0x0A, 0x00,
        ]);
        let s = decode_settings(&img);
        assert_eq!(s["squelch"], 7); // measured
        assert_eq!(s["tot"], "2 min"); // screen
        assert_eq!(s["battery-save"], "1:4"); // screen
        assert_eq!(s["backlight"], "5"); // screen
        assert_eq!(s["dual-watch"], "CHAN A"); // screen
        assert_eq!(s["channel-display"], "FREQ"); // measured
        assert_eq!(s["vox"], "OFF");
        assert_eq!(s["one-key-call"], 1);
        assert_eq!(s["side-key-1-short"], "Monitor");
        assert_eq!(s["dtmf-separator"], "*");
        assert_eq!(s["dtmf-preload"], 30);
        assert_eq!(
            s["voice"],
            Value::Null,
            "FF is the firmware's default, not a value"
        );
    }

    #[test]
    fn every_field_round_trips() {
        for f in &FIELDS {
            let v = match f.kind {
                Kind::Bool => json!(true),
                Kind::Enum(o) | Kind::Char(o) => json!(o[o.len() - 1]),
                Kind::Int { lo, hi, .. } => json!((u16::from(lo) + u16::from(hi)) / 2),
                Kind::Vox => json!("7"),
                Kind::Text {
                    max,
                    charset: Charset::Ascii,
                    ..
                } => json!("W".repeat(max)),
                Kind::Text {
                    max,
                    charset: Charset::Dtmf,
                    ..
                } => json!("1A#*".chars().cycle().take(max).collect::<String>()),
                Kind::FmPreset => json!("98.1"),
            };
            let mut img = blank();
            let (n, notes) =
                apply_profile_settings(&mut img, &json!({ f.key: v.clone() })).unwrap();
            assert_eq!((n, notes.len()), (1, 0), "{}", f.key);
            assert_eq!(decode_settings(&img)[f.key], v, "{}", f.key);
        }
    }

    #[test]
    fn blanks_and_missing_keys_leave_the_radio_alone() {
        let img0 = blank();
        let mut img = img0.clone();
        let (n, _) = apply_profile_settings(
            &mut img,
            &json!({"squelch": null, "power-on-message-1": "", "dtmf-id": "  "}),
        )
        .unwrap();
        assert_eq!(n, 0);
        assert_eq!(img, img0);
    }

    #[test]
    fn an_invalid_value_stops_the_whole_patch() {
        let img0 = blank();
        let mut img = img0.clone();
        for bad in [
            json!({"squelch": 3, "mic-gain": 9}),
            json!({"dtmf-id": "12X"}),
            json!({"fm-preset-1": "88.15"}),
            json!({"power-on-message-1": "THIRTEEN CHARS"}),
        ] {
            assert!(apply_profile_settings(&mut img, &bad).is_err(), "{bad}");
            assert_eq!(img, img0, "{bad}");
        }
    }

    #[test]
    fn vox_writes_both_bytes_and_off_keeps_the_level() {
        let mut img = blank();
        apply_profile_settings(&mut img, &json!({"vox": "4"})).unwrap();
        assert_eq!(&img[0x0E75..0x0E77], &[1, 3]);
        apply_profile_settings(&mut img, &json!({"vox": "OFF"})).unwrap();
        assert_eq!(&img[0x0E75..0x0E77], &[0, 3]);
    }

    #[test]
    fn an_unknown_label_is_left_alone_with_a_note() {
        let mut img = blank();
        let (n, notes) = apply_profile_settings(&mut img, &json!({"roger": "BEEP"})).unwrap();
        assert_eq!((n, notes.len()), (0, 1));
        assert_eq!(img[0x0EA9], 0xFF);
    }
}
