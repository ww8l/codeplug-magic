//! The CHIRP oracle for the FT-7800 family (#168).
//!
//! For each of CHIRP's three classes, on its radio-written test image:
//!
//! 1. `anchor.bin` / `anchor.json` — our decode of every memory in use, for
//!    CHIRP to decode the same bytes and compare field by field;
//! 2. `base.bin`, `matrix.json`, `ours.bin` — our program of a channel matrix
//!    and two banks onto the anchor with every memory blanked. CHIRP sets the
//!    same on the same base, and the whole image must match;
//! 3. `settings.json`, `settings_ours.bin` — every setting CHIRP also has, at a
//!    value the anchor does not hold; CHIRP sets the same stored values through
//!    its own field map, and the whole image must match.
//!
//! `scripts/yaesu_ft7800_family/chirp_oracle.py` does CHIRP's half and lists
//! the departures. It proves the PORT matches CHIRP — not that CHIRP's map is
//! right for the radio. `matrix.bin` files double as the images G4HFQ's
//! programmers were shown.
//!
//! ```sh
//! FT78_OUT=/tmp/ft78-oracle cargo test --lib yaesu_ft7800::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/yaesu_ft7800_family/chirp_oracle.py /tmp/ft78-oracle
//! ```

use serde_json::{json, Value};

use super::memory::{decode_channel, is_used, name_text, power_text, read_record, skips};
use super::real_images::{cases, fm};
use super::settings::{apply_settings, decode_settings, parse_schema};
use super::*;
use crate::commands::export::SlotBank;
use crate::models::Channel;

/// (name, channel, tuning step kHz)
fn matrix(v: &Variant) -> Vec<(&'static str, Channel, f64)> {
    let with = |rx: f64, tx: f64, f: &dyn Fn(&mut Channel)| {
        let mut c = fm(rx, tx);
        f(&mut c);
        c
    };
    let mut m = vec![
        ("CALL", fm(146.52, 146.52), 5.0),
        ("W8ABC", with(146.94, 146.34, &|c| {
            c.tone_mode = Some("Tone".into());
            c.ctcss_uplink = Some(100.0);
        }), 5.0),
        ("RPT-1", with(444.1, 449.1, &|c| {
            c.mode = Some("NFM".into());
            c.tone_mode = Some("TSQL".into());
            c.ctcss_uplink = Some(131.8);
            c.ctcss_downlink = Some(131.8);
            c.power = Some("Low".into());
        }), 5.0),
        ("DCS", with(443.5, 448.5, &|c| {
            c.tone_mode = Some("DTCS".into());
            c.dcs_code = Some("754".into());
            c.power = Some("Mid1".into());
        }), 5.0),
        ("SPLIT", with(446.0, 146.0, &|c| {
            c.duplex = Some("split".into());
            c.power = Some("Mid2".into());
        }), 5.0),
        ("AIR", with(121.5, 121.5, &|c| c.mode = Some("AM".into())), 5.0),
        ("12K5", fm(145.4125, 145.4125), 12.5),
        ("12K5HI", fm(462.5625, 462.5625), 12.5),
        ("5K", fm(146.555, 146.555), 5.0),
        ("*+,-/|", fm(851.0125, 851.0125), 12.5),
        ("[_]", fm(147.0, 147.0 + 7.6), 5.0),
    ];
    if v.short == "FT-8900" {
        m.push(("10M", fm(29.6, 29.5), 5.0));
        m.push(("6M", fm(52.525, 52.525), 5.0));
    }
    m
}

fn spec(l: &Layout, n: usize, name: &str, c: &Channel, step: f64) -> Value {
    let m = memory::encode_channel(l, c, &[0; 16]).unwrap();
    let d = decode_channel(l, &m);
    let hz = |x: f64| (x * 1e6).round() as u64;
    json!({
        "number": n, "name": name, "freq": hz(d.rx_freq), "mode": d.mode, "power": power_text(l, &m), "step": step,
        "duplex": d.duplex.clone().unwrap_or_default(),
        "offset": match d.duplex.as_deref() {
            Some("split") => hz(d.tx_freq.unwrap()),
            Some(_) => hz(d.offset.unwrap()),
            None => 0,
        },
        "tmode": d.tone_mode.clone().filter(|t| t != "off").unwrap_or_default(),
        "rtone": d.ctcss_uplink.unwrap_or(88.5),
        "dtcs": d.dcs_code.as_deref().map_or(23, |s| s.parse::<u32>().unwrap()),
    })
}

#[test]
#[ignore = "writes the oracle's inputs; set FT78_OUT"]
fn write_oracle_inputs() {
    let out = std::path::PathBuf::from(std::env::var("FT78_OUT").expect("set FT78_OUT"));
    for (v, anchor, schema) in cases().into_iter().filter(|c| c.0.short != "FT-7900") {
        let l = v.layout;
        let d = out.join(v.file_prefix);
        std::fs::create_dir_all(&d).unwrap();
        let write = |name: &str, bytes: &[u8]| std::fs::write(d.join(name), bytes).unwrap();
        write("anchor.bin", &anchor);

        // 1. Our decode of the anchor.
        let mut ours = Vec::new();
        for (i, side) in l.sides.iter().enumerate() {
            for slot in (0..l.slots).filter(|&s| is_used(&read_record(&anchor, side, s))) {
                let m = read_record(&anchor, side, slot);
                let mut j = spec(l, slot + 1, &name_text(l, &anchor, side, slot), &decode_channel(l, &m), 0.0);
                j["side"] = json!(i);
                j["skips"] = json!(skips(l, &anchor, side, slot));
                ours.push(j);
            }
        }
        write("anchor.json", serde_json::to_string_pretty(&ours).unwrap().as_bytes());

        // 2. The matrix. Every memory blanked first, as a record the radio
        // never used, so both encoders start from the same nothing.
        let mut base = anchor.clone();
        for side in l.sides {
            for slot in 0..l.slots {
                let at = side.memory + slot * layout::ENTRY_LEN;
                base[at..at + layout::ENTRY_LEN].fill(0);
                if l.names != 0 {
                    base[at + 10] = 0x0F;
                    base[l.names + slot * 8..l.names + slot * 8 + 8].fill(0);
                }
            }
            for t in side.skips {
                base[*t..*t + l.slots / 4].fill(0);
            }
        }
        fix_checksum(l, &mut base);
        write("base.bin", &base);
        let mut chans = Vec::new();
        let mut rows = Vec::new();
        for (i, (name, c, step)) in matrix(v).into_iter().enumerate() {
            let slot = i * 37;
            rows.push(spec(l, slot + 1, name, &c, step));
            chans.push(SlotChannel { slot, name: name.into(), channel: c });
        }
        let banks = [
            SlotBank { name: "A".into(), slots: vec![0, 37] },
            SlotBank { name: "B".into(), slots: vec![37, 74, 111] },
        ];
        let model = crate::seed::test_model(v.short);
        let built = program::build_image(v, &model, &chans, &banks, &base).unwrap();
        write("ours.bin", &built.image);
        let bank_json: Vec<Vec<usize>> = banks.iter().map(|b| b.slots.iter().map(|s| s + 1).collect()).collect();
        write("matrix.json", json!({"memories": rows, "banks": bank_json}).to_string().as_bytes());

        // 3. Every setting, to a value the anchor does not hold.
        let had = decode_settings(v.fields, &anchor, schema).unwrap();
        let mut want = serde_json::Map::new();
        for sf in parse_schema(schema).unwrap() {
            let cur = &had[&sf.key];
            let v = match sf.ty.as_str() {
                "boolean" => json!(!cur.as_bool().unwrap()),
                "text" if sf.key == "cwid" => json!("K1ABC"),
                "text" => json!(format!("{}A*#", sf.key.trim_start_matches("dtmf_"))),
                _ => json!(sf.options.iter().rev().find(|o| cur.as_str() != Some(o.as_str())).unwrap()),
            };
            want.insert(sf.key, v);
        }
        let mut image = anchor.clone();
        let (n, notes) = apply_settings(v.fields, &mut image, schema, &Value::Object(want.clone())).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        fix_checksum(l, &mut image);
        write("settings_ours.bin", &image);
        write("settings.json", Value::Object(want).to_string().as_bytes());
        println!("{}: {} anchor memories, {} matrix rows, {n} settings", v.short, ours.len(), chans.len());
    }
}
