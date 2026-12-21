//! The CHIRP oracle for the RT-900 family (#168).
//!
//! For each model, on CHIRP's own test image for it: our decode of every
//! memory; our image of a fixed channel matrix; and our image with every form
//! field set to a value the base does not hold.
//! `scripts/radtel_rt900_family/chirp_oracle.py` makes CHIRP's
//! `radtel_rt900.py` do the same on the same bytes and compares the whole
//! image. It proves the PORT matches CHIRP, not that CHIRP is right.
//!
//! ```sh
//! CHIRP_SRC=… RT900_OUT=/tmp/rt900-oracle \
//!   cargo test --lib radtel_rt900::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/radtel_rt900_family/chirp_oracle.py /tmp/rt900-oracle
//! ```

use serde_json::{json, Value};

use super::*;
use crate::seed::rt900_family_schema;

/// (variant, CHIRP class, CHIRP test image)
fn models() -> Vec<(&'static Variant, &'static str, &'static str)> {
    let class = ["RT900", "RT900BT", "RT910", "RT910BT", "RT920", "RadioddityGS10B", "BJ7800"];
    let image = [
        "Radtel_RT-900",
        "Radtel_RT-900_BT",
        "Radtel_RT-910",
        "Radtel_RT-910_BT",
        "Radtel_RT-920",
        "Radioddity_GS-10B",
        "Bajeton_BJ7800",
    ];
    family().into_iter().zip(class).zip(image).map(|((v, c), i)| (v, c, i)).collect()
}

fn base(image: &str) -> Vec<u8> {
    let chirp = std::env::var("CHIRP_SRC").expect("set CHIRP_SRC");
    let path = std::path::Path::new(&chirp).join(format!("tests/images/{image}.img"));
    std::fs::read(path).unwrap()[..IMAGE_LEN].to_vec()
}

/// A channel and the same memory in CHIRP's terms.
fn matrix() -> Vec<(&'static str, Channel, Value)> {
    let c = |rx: f64, set: &dyn Fn(&mut Channel)| {
        let mut c = Channel {
            rx_freq: rx,
            mode: Some("FM".into()),
            dcs_polarity: "NN".into(),
            ..Default::default()
        };
        set(&mut c);
        c
    };
    let m = |freq: f64, over: Value| {
        let mut j = json!({"freq": (freq * 1e6).round() as u64, "duplex": "", "offset": 0,
            "tmode": "", "rtone": 88.5, "ctone": 88.5, "dtcs": 23, "rx_dtcs": 23,
            "dtcs_polarity": "NN", "cross_mode": "Tone->Tone", "mode": "FM", "power": 0});
        for (k, v) in over.as_object().unwrap() {
            j[k] = v.clone();
        }
        j
    };
    let shift = |c: &mut Channel, d: &str, o: f64| {
        c.duplex = Some(d.into());
        c.offset = Some(o);
    };
    vec![
        ("Simplex", c(146.52, &|_| {}), m(146.52, json!({}))),
        (
            "RPT-",
            c(146.94, &|c| {
                shift(c, "-", 0.6);
                c.tone_mode = Some("Tone".into());
                c.ctcss_uplink = Some(100.0);
            }),
            m(146.94, json!({"duplex": "-", "offset": 600_000, "tmode": "Tone", "rtone": 100.0})),
        ),
        (
            "TSQL NFM LOW",
            c(147.3, &|c| {
                shift(c, "+", 0.6);
                c.tone_mode = Some("TSQL".into());
                c.ctcss_downlink = Some(103.5);
                c.mode = Some("NFM".into());
                c.power = Some("Low".into());
            }),
            m(147.3, json!({"duplex": "+", "offset": 600_000, "tmode": "TSQL", "ctone": 103.5,
                "mode": "NFM", "power": 2})),
        ),
        (
            "DCS-R",
            c(443.5, &|c| {
                shift(c, "+", 5.0);
                c.tone_mode = Some("DTCS".into());
                c.dcs_code = Some("754".into());
                c.dcs_polarity = "RN".into();
                c.power = Some("Medium".into());
            }),
            m(443.5, json!({"duplex": "+", "offset": 5_000_000, "tmode": "DTCS", "dtcs": 754,
                "rx_dtcs": 754, "dtcs_polarity": "RN", "power": 1})),
        ),
        (
            "X-DT 645",
            c(145.2, &|c| {
                c.tone_mode = Some("Cross".into());
                c.cross_mode = "DTCS->Tone".into();
                c.dcs_code = Some("645".into());
                c.ctcss_downlink = Some(88.5);
            }),
            m(145.2, json!({"tmode": "Cross", "cross_mode": "DTCS->Tone", "dtcs": 645})),
        ),
        (
            "x-td lower",
            c(146.0, &|c| {
                c.tone_mode = Some("Cross".into());
                c.cross_mode = "Tone->DTCS".into();
                c.ctcss_uplink = Some(123.0);
                c.dcs_rx_code = Some("025".into());
                c.dcs_polarity = "NR".into();
            }),
            m(146.0, json!({"tmode": "Cross", "cross_mode": "Tone->DTCS", "rtone": 123.0,
                "rx_dtcs": 25, "dtcs_polarity": "NR"})),
        ),
        (
            "SPLIT",
            c(446.0, &|c| {
                c.tx_freq = Some(146.0);
                c.duplex = Some("split".into());
            }),
            m(446.0, json!({"duplex": "split", "offset": 146_000_000})),
        ),
        ("Twelve chars", c(440.0, &|_| {}), m(440.0, json!({}))),
        ("220", c(223.5, &|_| {}), m(223.5, json!({}))),
        ("6m", c(52.525, &|_| {}), m(52.525, json!({}))),
        ("10m", c(29.6, &|_| {}), m(29.6, json!({}))),
        ("33cm", c(927.5, &|_| {}), m(927.5, json!({}))),
        ("350 AM", c(360.0, &|c| c.mode = Some("AM".into())), m(360.0, json!({"mode": "AM", "duplex": "off"}))),
        (
            "AIR",
            c(121.5, &|c| c.mode = Some("AM".into())),
            m(121.5, json!({"mode": "AM", "duplex": "off"})),
        ),
    ]
}

/// A value for every form field that is not what the base holds.
fn settings_for(schema: &str, base: &[u8]) -> Value {
    let now = settings::decode_settings_from_image(base, schema).unwrap();
    let fields: Value = serde_json::from_str(schema).unwrap();
    let mut out = serde_json::Map::new();
    for f in fields.as_array().unwrap() {
        let key = f["key"].as_str().unwrap();
        let v = match f["type"].as_str().unwrap() {
            "section" => continue,
            "boolean" => json!(!now[key].as_bool().unwrap_or(false)),
            "select" => {
                // The last option, which also proves the list is the right length.
                let opts = f["options"].as_array().unwrap();
                let last = opts.last().unwrap();
                if *last != now[key] { last.clone() } else { opts[0].clone() }
            }
            _ if key.ends_with(".freq") => json!(if key.contains(".a.") { "146.52" } else { "446.125" }),
            _ if key.ends_with(".offset") => json!(if key.contains(".a.") { "0.6" } else { "5" }),
            _ => json!("12345"),
        };
        out.insert(key.to_string(), v);
    }
    Value::Object(out)
}

#[test]
#[ignore]
fn oracle() {
    let out = std::path::PathBuf::from(std::env::var("RT900_OUT").expect("set RT900_OUT"));
    for (v, class, image) in models() {
        let raw = base(image);
        let dir = out.join(v.key);
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, data: &[u8]| std::fs::write(dir.join(name), data).unwrap();

        let rows = matrix();
        let slots: Vec<SlotChannel> = rows
            .iter()
            .enumerate()
            .map(|(i, (n, c, _))| SlotChannel { slot: i, name: n.to_string(), channel: c.clone() })
            .collect();
        let mut img = raw.clone();
        patch_image(v, &crate::seed::test_model(v.short), &mut img, &slots, &[]);

        let schema = rt900_family_schema(v.key);
        let wanted = settings_for(schema, &raw);
        let mut set = raw.clone();
        let n = settings::apply_profile_settings(&mut set, schema, &wanted.to_string()).unwrap();
        assert_eq!(n, wanted.as_object().unwrap().len(), "{}: a value was not placed", v.key);
        assert_eq!(
            settings::decode_settings_from_image(&set, schema).unwrap()["settings_sql"],
            wanted["settings_sql"]
        );

        let anchor: Vec<Value> = decode_channels(v, &raw)
            .into_iter()
            .map(|d| json!({"n": d.index, "name": d.name, "hz": (d.rx_mhz * 1e6).round() as u64,
                "power": d.power, "mode": d.mode}))
            .collect();
        let chirp: Vec<Value> = rows
            .iter()
            .enumerate()
            .map(|(i, (name, _, j))| {
                let mut j = j.clone();
                j["number"] = json!(i + 1);
                j["name"] = json!(name);
                j
            })
            .collect();
        write("base.bin", &raw);
        write("ours.bin", &img);
        write("settings_ours.bin", &set);
        let spec = json!({"key": v.key, "class": class, "channels": v.channels, "anchor": anchor,
            "matrix": chirp, "settings": wanted});
        write("spec.json", serde_json::to_string_pretty(&spec).unwrap().as_bytes());
        println!("{:16} {} memories, {n} settings", v.key, rows.len());
    }
}

/// Reading a radio's settings into a profile and writing that profile back must
/// change nothing, on every image CHIRP has.
#[test]
#[ignore]
fn re_encoding_a_radios_own_settings_changes_nothing() {
    for (v, _, image) in models() {
        let raw = base(image);
        let schema = rt900_family_schema(v.key);
        let decoded = settings::decode_settings_from_image(&raw, schema).unwrap();
        let blank: Vec<_> =
            decoded.as_object().unwrap().iter().filter(|(_, x)| x.is_null()).map(|(k, _)| k).collect();
        let mut again = raw.clone();
        settings::apply_profile_settings(&mut again, schema, &decoded.to_string()).unwrap();
        let diff: Vec<String> = (0..IMAGE_LEN)
            .filter(|&i| again[i] != raw[i])
            .map(|i| format!("0x{i:04X} {:02X}>{:02X}", raw[i], again[i]))
            .collect();
        println!("{:16} blank {blank:?} changed {diff:?}", v.key);
        assert!(diff.is_empty(), "{}", v.key);
    }
}

/// The restore gate against real files: every `.img` in the directories named by
/// `RT900_GATE_DIRS` (`:`-separated), under every family model.
#[test]
#[ignore]
fn restore_gate_on_real_files() {
    let dirs = std::env::var("RT900_GATE_DIRS").expect("set RT900_GATE_DIRS");
    for dir in dirs.split(':') {
        let mut paths: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths.into_iter().filter(|p| p.extension().is_some_and(|e| e == "img")) {
            let file = std::fs::read(&p).unwrap();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let takers: Vec<&str> = family()
                .iter()
                .filter(|v| {
                    restore_image_for(v, &file).is_ok_and(|i| check_restore_image_for(v, &i).is_ok())
                        && check_restore_file_name_for(v, &name).is_ok()
                })
                .map(|v| v.key)
                .collect();
            if !takers.is_empty() {
                println!("{name:48} {:6} {}", file.len(), takers.join(","));
            }
        }
    }
}
