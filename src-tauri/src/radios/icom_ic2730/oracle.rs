//! The CHIRP oracle for the IC-2730 (#168).
//!
//! For each model, on CHIRP's radio-written test image for it:
//!
//! 1. `anchor.bin` / `anchor.json` — our decode of every memory in use, for
//!    CHIRP to decode the same bytes and compare field by field;
//! 2. `base.bin`, `matrix.json`, `ours.bin` — our program of a channel matrix
//!    and two banks onto the anchor with every memory emptied. CHIRP sets the
//!    same on the same base, and the whole image must match except the
//!    departures `chirp_oracle.py` names (the radio's own encodings where
//!    CHIRP's writer differs from what the radio stored);
//! 3. `settings.json`, `settings_ours.bin` — every setting CHIRP also has, at a
//!    value the anchor does not hold; CHIRP sets the same through its own
//!    `set_settings()`, and the whole image must match. The fields only CS-2730
//!    has (Auto Power OFF, One-Touch PTT, contrast) are measured there, not here.
//!
//! It proves the PORT matches CHIRP — not that CHIRP's map is right for the
//! radio.
//!
//! ```sh
//! IC2730_OUT=/tmp/ic2730-oracle cargo test --lib icom_ic2730::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/icom_ic2730/chirp_oracle.py /tmp/ic2730-oracle
//! ```

use serde_json::{json, Value};

use super::memory::{decode_channel, is_used, read_record, read_skip, ScanSkip};
use super::real_images::{chirp_a, chirp_e};
use super::settings::{apply_settings, decode_settings, parse_schema};
use super::settings_table::{Kind, FIELDS};
use super::*;
use crate::commands::export::{SlotBank, SlotChannel};
use crate::models::Channel;
use crate::seed::ICOM_IC2730_SCHEMA;

fn fm(rx: f64) -> Channel {
    Channel { rx_freq: rx, dcs_polarity: "NN".into(), ..Default::default() }
}

/// (name, channel)
fn matrix() -> Vec<(&'static str, Channel)> {
    let with = |rx: f64, f: &dyn Fn(&mut Channel)| {
        let mut c = fm(rx);
        f(&mut c);
        c
    };
    vec![
        ("CALL", fm(146.52)),
        ("W8ABC", with(146.94, &|c| {
            c.duplex = Some("-".into());
            c.offset = Some(0.6);
            c.tone_mode = Some("Tone".into());
            c.ctcss_uplink = Some(100.0);
        })),
        ("RPT-1", with(444.1, &|c| {
            c.duplex = Some("+".into());
            c.offset = Some(5.0);
            c.mode = Some("NFM".into());
            c.tone_mode = Some("TSQL".into());
            c.ctcss_uplink = Some(131.8);
            c.ctcss_downlink = Some(131.8);
        })),
        ("DCS", with(443.5, &|c| {
            c.duplex = Some("+".into());
            c.offset = Some(5.0);
            c.tone_mode = Some("DTCS".into());
            c.dcs_code = Some("754".into());
            c.dcs_polarity = "NR".into();
        })),
        ("X-TT", with(147.0, &|c| {
            c.duplex = Some("+".into());
            c.offset = Some(0.6);
            c.tone_mode = Some("Cross".into());
            c.cross_mode = "Tone->Tone".into();
            c.ctcss_uplink = Some(67.0);
            c.ctcss_downlink = Some(254.1);
        })),
        ("X-TD", with(147.06, &|c| {
            c.tone_mode = Some("Cross".into());
            c.cross_mode = "Tone->DTCS".into();
            c.ctcss_uplink = Some(77.0);
            c.dcs_rx_code = Some("116".into());
        })),
        ("X-DT", with(147.12, &|c| {
            c.tone_mode = Some("Cross".into());
            c.cross_mode = "DTCS->Tone".into();
            c.dcs_code = Some("245".into());
            c.ctcss_downlink = Some(162.2);
        })),
        ("X-D", with(147.18, &|c| {
            c.tone_mode = Some("Cross".into());
            c.cross_mode = "DTCS->".into();
            c.dcs_code = Some("023".into());
            c.dcs_polarity = "RR".into();
        })),
        ("AIR", with(121.5, &|c| c.mode = Some("AM".into()))),
        ("6K25", fm(145.3875)),
        ("6K25-R", with(446.8125, &|c| {
            c.duplex = Some("-".into());
            c.offset = Some(5.0);
        })),
        ("NOAA", fm(162.55)),
        ("*+,-/|", fm(549.995)),
        ("[_]", fm(375.0)),
    ]
}

fn hz(x: f64) -> u64 {
    (x * 1e6).round() as u64
}

/// CHIRP's terms for one channel.
fn spec(n: usize, name: &str, c: &Channel) -> Value {
    let (dup, ofs) = match c.duplex.as_deref() {
        Some("-") => ("-", c.offset.unwrap_or(0.0)),
        Some("+") => ("+", c.offset.unwrap_or(0.0)),
        _ => ("", 0.0),
    };
    let (tmode, cross) = match (c.tone_mode.as_deref(), c.cross_mode.as_str()) {
        (Some("Cross"), x) => ("Cross", x),
        (Some(t), _) => (t, "Tone->Tone"),
        (None, _) => ("", "Tone->Tone"),
    };
    let rec = memory::encode_channel(
        &crate::commands::export::ExpandedChannel {
            channel: c.clone(),
            tg_label: None,
            timeslot: None,
            tg_number: None,
            tg_call_type: None,
            tg_inline: false,
        },
        name,
    )
    .unwrap();
    json!({
        "number": n,
        "name": name,
        "freq": hz(c.rx_freq),
        "duplex": dup,
        "offset": if dup.is_empty() { (rec.offset_hz()) as u64 } else { hz(ofs) },
        "mode": c.mode.clone().unwrap_or_else(|| "FM".into()),
        "tmode": tmode,
        "cross_mode": cross,
        "rtone": memory::tone_hz(rec.rtone),
        "ctone": memory::tone_hz(rec.ctone),
        "dtcs": memory::dtcs_code(rec.dtcs),
        "dtcs_polarity": c.dcs_polarity,
    })
}

fn anchor_json(image: &[u8]) -> Value {
    let mems: Vec<Value> = (0..1000)
        .filter(|&s| is_used(image, s))
        .map(|s| {
            let rec = read_record(image, s);
            let c = decode_channel(&rec);
            let mut v = spec(s, &rec.name(), &c);
            // The anchor's own bytes, not a re-encode.
            v["offset"] = json!(rec.offset_hz() as u64);
            v["rtone"] = json!(memory::tone_hz(rec.rtone));
            v["ctone"] = json!(memory::tone_hz(rec.ctone));
            v["dtcs"] = json!(memory::dtcs_code(rec.dtcs));
            v["skip"] = json!(match read_skip(image, s) {
                ScanSkip::None => "",
                ScanSkip::Memory => "S",
                ScanSkip::Program => "P",
            });
            v
        })
        .collect();
    json!(mems)
}

/// A value for every field that differs from what `image` holds.
fn other_values(image: &[u8]) -> Value {
    let read = decode_settings(image, ICOM_IC2730_SCHEMA).unwrap();
    let mut out = serde_json::Map::new();
    for sf in parse_schema(ICOM_IC2730_SCHEMA).unwrap() {
        let Some(f) = FIELDS.iter().find(|f| f.key == sf.key) else { continue };
        // CS-2730-only fields: CHIRP has nothing to set them through.
        if f.chirp.is_empty() {
            continue;
        }
        let now = &read[&sf.key];
        let v = match f.kind {
            Kind::Dtmf => json!(format!("{}*#AD", sf.key.len())),
            Kind::CivAddress => json!(if now == "7C" { "5A" } else { "7C" }),
            _ if sf.ty == "boolean" => json!(!now.as_bool().unwrap_or(false)),
            _ => {
                let i = sf.options.iter().position(|o| json!(o) == *now).unwrap_or(0);
                json!(sf.options[(i + 1) % sf.options.len()])
            }
        };
        out.insert(sf.key.clone(), v);
    }
    Value::Object(out)
}

#[test]
#[ignore = "writes the CHIRP oracle's inputs; set IC2730_OUT"]
fn write_oracle_inputs() {
    let out = std::path::PathBuf::from(std::env::var("IC2730_OUT").expect("set IC2730_OUT"));
    for (m, file) in [(&IC2730A, chirp_a()), (&IC2730E, chirp_e())] {
        let d = out.join(m.key);
        std::fs::create_dir_all(&d).unwrap();
        let anchor = restore_image(m, &file).unwrap().to_vec();
        std::fs::write(d.join("anchor.bin"), &anchor).unwrap();
        std::fs::write(d.join("anchor.json"), serde_json::to_string_pretty(&anchor_json(&anchor)).unwrap()).unwrap();

        let model = RadioModel { memory_channels: Some(1000), ..Default::default() };
        let base = program::build_codeplug(m, &model, &[], &[], &anchor).unwrap().image;
        let mx = matrix();
        let slots: Vec<SlotChannel> =
            mx.iter().enumerate().map(|(i, (n, c))| SlotChannel { slot: i * 7, name: n.to_string(), channel: c.clone() }).collect();
        let banks = vec![
            SlotBank { name: "LOCAL".into(), slots: vec![0, 7, 63] },
            SlotBank { name: "UHF".into(), slots: vec![14, 21, 70] },
        ];
        let built = program::build_codeplug(m, &model, &slots, &banks, &base).unwrap();
        let specs: Vec<Value> = slots
            .iter()
            .map(|s| {
                let mut v = spec(s.slot, &s.name, &s.channel);
                v["bank"] = json!(memory::read_bank(&built.image, s.slot).map(|(b, i)| [b, i]));
                v
            })
            .collect();
        std::fs::write(d.join("base.bin"), &base).unwrap();
        std::fs::write(d.join("matrix.json"), serde_json::to_string_pretty(&json!({
            "memories": specs,
            "bank_names": ["LOCAL", "UHF"],
        })).unwrap()).unwrap();
        std::fs::write(d.join("ours.bin"), &built.image).unwrap();

        let values = other_values(&anchor);
        let mut set = anchor.clone();
        let (n, notes) = apply_settings(&mut set, ICOM_IC2730_SCHEMA, &values).unwrap();
        let shared = FIELDS.iter().filter(|f| !f.chirp.is_empty()).count();
        assert_eq!((n, notes.len()), (shared, 0), "{notes:?}");
        let chirp_names: serde_json::Map<String, Value> =
            FIELDS.iter().map(|f| (f.key.to_string(), json!(f.chirp))).collect();
        std::fs::write(d.join("settings.json"), serde_json::to_string_pretty(&json!({
            "values": values,
            "chirp": chirp_names,
            "schema": serde_json::from_str::<Value>(ICOM_IC2730_SCHEMA).unwrap(),
        })).unwrap()).unwrap();
        std::fs::write(d.join("settings_ours.bin"), &set).unwrap();
        println!("{}: {} memories, {} settings -> {}", m.short, slots.len(), n, d.display());
    }
}
