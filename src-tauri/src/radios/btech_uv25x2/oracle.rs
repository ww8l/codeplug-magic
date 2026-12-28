//! The CHIRP oracle for the UV-25X2 / KT8900 family (#168).
//!
//! For each model, onto CHIRP's own test image for it with every memory and
//! name blanked: our image of a fixed channel matrix, and our image of a
//! settings pass that sets every field in the model's schema to a value the
//! base does not hold. `scripts/btech_uv25x2_family/chirp_oracle.py` makes
//! CHIRP's `btech.py` do the same on the same base and diffs the bytes. It
//! proves the PORT matches CHIRP; what the makers' programmers say is in the
//! family doc.
//!
//! ```sh
//! export CHIRP_SRC=…
//! UV25X2_OUT=/tmp/uv25x2-oracle cargo test --lib btech_uv25x2::oracle -- --ignored --nocapture
//! python3.12 -I ../scripts/btech_uv25x2_family/chirp_oracle.py /tmp/uv25x2-oracle
//! ```

use serde_json::{json, Value};

use super::*;

/// (seed model name, driver key, CHIRP class, CHIRP test image). CHIRP has no
/// KT8900 image; the MINI-8900's is on the same map.
const MODELS: [(&str, &str, &str, &str); 10] = [
    ("UV-25X2", "btech_uv25x2", "UV25X2", "BTECH_UV-25X2"),
    ("UV-25X2 Gen 2", "btech_uv25x2g2", "UV25X2_G2", "BTECH_UV-25X2_G2"),
    ("UV-25X4", "btech_uv25x4", "UV25X4", "BTECH_UV-25X4"),
    ("UV-25X4 Gen 2", "btech_uv25x4g2", "UV25X4_G2", "BTECH_UV-25X4_G2"),
    ("UV-50X2", "btech_uv50x2", "UV50X2", "BTECH_UV-50X2"),
    ("UV-50X2 Gen 2", "btech_uv50x2g2", "UV50X2_G2", "BTECH_UV-50X2_G2"),
    ("KT7900D", "qyt_kt7900d", "KT7900D", "QYT_KT7900D"),
    ("KT8900D", "qyt_kt8900d", "KT8900D", "QYT_KT8900D"),
    ("KT8900", "qyt_kt8900", "KT9800", "WACCOM_MINI-8900"),
    ("MINI-8900", "waccom_mini8900", "MINI8900", "WACCOM_MINI-8900"),
];

struct Row {
    name: &'static str,
    ch: Channel,
    /// The same memory in CHIRP's terms (`chirp_common.Memory` fields).
    chirp: Value,
}

fn c(rx: f64) -> Channel {
    Channel { rx_freq: rx, mode: Some("FM".into()), dcs_polarity: "NN".into(), ..Default::default() }
}

fn mem(freq: f64, duplex: &str, offset: f64) -> Value {
    json!({"freq": (freq * 1e6).round() as u64, "duplex": duplex,
           "offset": (offset * 1e6).round() as u64, "tmode": "", "rtone": 88.5, "ctone": 88.5,
           "dtcs": 23, "rx_dtcs": 23, "dtcs_polarity": "NN", "cross_mode": "Tone->Tone",
           "mode": "FM", "power": "High"})
}

fn matrix() -> Vec<Row> {
    let row = |name, ch, chirp| Row { name, ch, chirp };
    let mut m = Vec::new();
    m.push(row("Simplex", c(146.52), mem(146.52, "", 0.0)));

    let mut x = c(146.94);
    x.duplex = Some("-".into());
    x.offset = Some(0.6);
    x.tone_mode = Some("Tone".into());
    x.ctcss_uplink = Some(100.0);
    let mut j = mem(146.94, "-", 0.6);
    j["tmode"] = json!("Tone");
    j["rtone"] = json!(100.0);
    m.push(row("RPT-", x, j));

    let mut x = c(147.3);
    x.duplex = Some("+".into());
    x.offset = Some(0.6);
    x.tone_mode = Some("TSQL".into());
    x.ctcss_downlink = Some(103.5);
    x.mode = Some("NFM".into());
    x.power = Some("Low".into());
    let mut j = mem(147.3, "+", 0.6);
    j["tmode"] = json!("TSQL");
    j["ctone"] = json!(103.5);
    j["mode"] = json!("NFM");
    j["power"] = json!("Low");
    m.push(row("TSQL NFM LOW", x, j));

    let mut x = c(444.0);
    x.duplex = Some("+".into());
    x.offset = Some(5.0);
    x.tone_mode = Some("DTCS".into());
    x.dcs_code = Some("023".into());
    let mut j = mem(444.0, "+", 5.0);
    j["tmode"] = json!("DTCS");
    m.push(row("DCS", x, j));

    let mut x = c(443.5);
    x.duplex = Some("+".into());
    x.offset = Some(5.0);
    x.tone_mode = Some("DTCS".into());
    x.dcs_code = Some("754".into());
    x.dcs_polarity = "RN".into();
    let mut j = mem(443.5, "+", 5.0);
    j["tmode"] = json!("DTCS");
    j["dtcs"] = json!(754);
    j["rx_dtcs"] = json!(754);
    j["dtcs_polarity"] = json!("RN");
    m.push(row("DCS-R", x, j));

    let mut x = c(145.2);
    x.tone_mode = Some("Cross".into());
    x.cross_mode = "DTCS->Tone".into();
    x.dcs_code = Some("645".into());
    x.ctcss_downlink = Some(88.5);
    let mut j = mem(145.2, "", 0.0);
    j["tmode"] = json!("Cross");
    j["cross_mode"] = json!("DTCS->Tone");
    j["dtcs"] = json!(645);
    m.push(row("X-DT 645", x, j));

    let mut x = c(146.0);
    x.tone_mode = Some("Cross".into());
    x.cross_mode = "Tone->DTCS".into();
    x.ctcss_uplink = Some(123.0);
    x.dcs_rx_code = Some("025".into());
    x.dcs_polarity = "NR".into();
    let mut j = mem(146.0, "", 0.0);
    j["tmode"] = json!("Cross");
    j["cross_mode"] = json!("Tone->DTCS");
    j["rtone"] = json!(123.0);
    j["rx_dtcs"] = json!(25);
    j["dtcs_polarity"] = json!("NR");
    m.push(row("x-td lo", x, j));

    let mut x = c(446.0);
    x.tx_freq = Some(146.0);
    x.duplex = Some("split".into());
    m.push(row("SPLIT", x, mem(446.0, "split", 146.0)));

    let mut x = c(447.1);
    x.tone_mode = Some("DTCS".into());
    x.dcs_code = Some("031".into());
    x.dcs_polarity = "RR".into();
    let mut j = mem(447.1, "", 0.0);
    j["tmode"] = json!("DTCS");
    j["dtcs"] = json!(31);
    j["rx_dtcs"] = json!(31);
    j["dtcs_polarity"] = json!("RR");
    m.push(row("DCS RR +", x, j));
    m.push(row("6.25 STEP", c(442.00625), mem(442.00625, "", 0.0)));
    m.push(row("350", c(355.0), mem(355.0, "", 0.0)));

    m.push(row("WX1", c(162.55), mem(162.55, "", 0.0)));
    m.push(row("Twelve chars", c(440.0), mem(440.0, "", 0.0)));
    m.push(row("220", c(223.5), mem(223.5, "", 0.0)));
    m.push(row("222 RPT", {
        let mut x = c(224.94);
        x.duplex = Some("-".into());
        x.offset = Some(1.6);
        x
    }, mem(224.94, "-", 1.6)));

    let mut x = c(146.6);
    x.power = Some("Med".into());
    let mut j = mem(146.6, "", 0.0);
    j["power"] = json!("Low");
    m.push(row("MID", x, j));
    m
}

/// A value for every schema field that is not what the base holds, so every
/// field the settings pass claims to write has to land.
fn settings_for(v: &Variant, schema: &str, base: &[u8]) -> Value {
    let decoded = settings::decode_settings_from_image(v, base, schema).unwrap();
    let fields: Value = serde_json::from_str(schema).unwrap();
    let mut out = serde_json::Map::new();
    for (i, f) in fields.as_array().unwrap().iter().enumerate() {
        let key = f["key"].as_str().unwrap();
        let value = match f["type"].as_str().unwrap() {
            "section" => continue,
            "boolean" => json!(!decoded[key].as_bool().unwrap_or(false)),
            "select" => {
                // A different option for each field, never the one it holds.
                let opts = f["options"].as_array().unwrap();
                let pick = i % opts.len();
                if opts[pick] == decoded[key] { opts[(pick + 1) % opts.len()].clone() } else { opts[pick].clone() }
            }
            "integer" => json!(if decoded[key] == json!(37) { 38 } else { 37 }),
            _ => match key {
                "vfo.a.freq" => json!("146.52"),
                "vfo.b.freq" => json!("446.125"),
                "vfo.c.freq" => json!("147.0125"),
                "vfo.d.freq" => json!("441.00625"),
                k if k.ends_with(".offset") => json!("7.6"),
                k if k.starts_with("fm_presets") && k.ends_with("_freq") => json!("101.1"),
                k if k.starts_with("fm_presets") => json!("WX +1"),
                k if k.starts_with("poweron_msg") => json!("CQ-73"),
                k if k.starts_with("dtmf") => json!("1A*#0"),
                k => panic!("no oracle value for text field {k}"),
            },
        };
        out.insert(key.to_string(), value);
    }
    Value::Object(out)
}

#[test]
#[ignore]
fn oracle() {
    let env = |k: &str| std::path::PathBuf::from(std::env::var(k).unwrap_or_else(|_| panic!("set {k}")));
    let (out, images) = (env("UV25X2_OUT"), env("CHIRP_SRC").join("tests/images"));

    for (model, key, class, image) in MODELS {
        let v = family().into_iter().find(|v| v.key == key).unwrap();
        let mut anchor = std::fs::read(images.join(format!("{image}.img"))).unwrap();
        anchor.truncate(IMAGE_LEN);
        let mut base = anchor.clone();
        // Blank every memory and name: CHIRP keeps nothing of a previous
        // occupant, and neither do we, but the comparison is of encoders.
        base[..CHANNEL_COUNT * ENTRY_LEN].fill(0xFF);
        base[NAME_BASE..NAME_BASE + CHANNEL_COUNT * ENTRY_LEN].fill(0xFF);

        let seed = crate::seed::test_model(model);
        assert_eq!(seed.driver_key.as_deref(), Some(key));
        let rows = matrix();
        let slots: Vec<SlotChannel> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| SlotChannel { slot: i, name: r.name.to_string(), channel: r.ch.clone() })
            .collect();
        let mut img = base.clone();
        patch_image(v, &seed, &mut img, &slots);

        let chirp: Vec<Value> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut j = r.chirp.clone();
                j["number"] = json!(i);
                // CHIRP is given the characters the app keeps.
                let name: String = r.name.chars().map(|c| display_char(c) as char).collect();
                j["name"] = json!(name.chars().take(v.layout.name_len()).collect::<String>());
                // Our encoder decided receive-only by the seed's bands; tell
                // CHIRP the same, as its duplex "off".
                let rec = i * ENTRY_LEN;
                if img[rec + 4..rec + 8] == [0xFF; 4] {
                    j["duplex"] = json!("off");
                    j["offset"] = json!(0);
                }
                j
            })
            .collect();

        let schema = seed.non_channel_settings_schema.clone().unwrap();
        let wanted = settings_for(v, &schema, &base);
        let mut set = base.clone();
        let n = settings::apply_profile_settings(v, &mut set, &schema, &wanted.to_string()).unwrap();
        assert_eq!(n, wanted.as_object().unwrap().len(), "{model}: every oracle value must be placed");
        assert_eq!(set[WRITE_END..], base[WRITE_END..], "{model}: nothing past the upload area");

        let dir = out.join(key);
        std::fs::create_dir_all(&dir).unwrap();
        let json_to = |name: &str, value: &Value| {
            std::fs::write(dir.join(name), serde_json::to_string_pretty(value).unwrap()).unwrap()
        };
        let anchor_ours: Vec<Value> = decode_channels(v, &anchor)
            .into_iter()
            .map(|d| json!({"n": d.index, "name": d.name, "freq": d.rx_mhz, "power": d.power,
                            "mode": d.mode, "shift": d.shift}))
            .collect();
        std::fs::write(dir.join("anchor.bin"), &anchor).unwrap();
        std::fs::write(dir.join("base.bin"), &base).unwrap();
        std::fs::write(dir.join("ours.bin"), &img).unwrap();
        std::fs::write(dir.join("settings_ours.bin"), &set).unwrap();
        json_to("anchor_ours.json", &json!(anchor_ours));
        json_to(
            "anchor_settings_ours.json",
            &settings::decode_settings_from_image(v, &anchor, &schema).unwrap(),
        );
        json_to("matrix.json", &json!(chirp));
        json_to("settings.json", &json!({"class": class, "values": wanted}));
        println!("{model:14} {} memories, {n} settings", chirp.len());
    }
}

/// Whole radios. `real_images.py make` lists memories (CHIRP's reading of real
/// radios' images, and random codeplugs of all 200) with the image they go
/// onto; this encodes them, and passes each image's settings through the
/// profile form unchanged. `real_images.py check` compares.
#[test]
#[ignore]
fn encode_files() {
    let dir = std::path::PathBuf::from(std::env::var("UV25X2_FILES").expect("set UV25X2_FILES"));
    let mut n = 0;
    for entry in std::fs::read_dir(dir).unwrap() {
        let at = entry.unwrap().path();
        if !at.join("in.json").exists() {
            continue;
        }
        let input: Value = serde_json::from_slice(&std::fs::read(at.join("in.json")).unwrap()).unwrap();
        let key = input["key"].as_str().unwrap();
        let (seed_name, ..) = MODELS.into_iter().find(|m| m.1 == key).unwrap();
        let v = family().into_iter().find(|v| v.key == key).unwrap();
        let mut seed = crate::seed::test_model(seed_name);
        if input["any_band"].as_bool() == Some(true) {
            // Judge the encoder, not the band plan: receive-only is the file's.
            seed.tx_bands = Some("[[100.0,600.0]]".into());
            seed.rx_bands = seed.tx_bands.clone();
        }
        let base = std::fs::read(at.join("base.bin")).unwrap();
        check_restore_image(v, &base).unwrap_or_else(|e| panic!("{at:?}: {e}"));
        let slots: Vec<SlotChannel> = input["memories"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| SlotChannel {
                slot: m["slot"].as_u64().unwrap() as usize,
                name: m["name"].as_str().unwrap().into(),
                channel: {
                    // The file gives only the fields a radio stores.
                    let mut c = serde_json::to_value(Channel::default()).unwrap();
                    c.as_object_mut().unwrap().extend(m["channel"].as_object().unwrap().clone());
                    serde_json::from_value(c).unwrap()
                },
            })
            .collect();
        let mut image = base.clone();
        patch_image(v, &seed, &mut image, &slots);
        std::fs::write(at.join("ours.bin"), &image).unwrap();

        let schema = seed.non_channel_settings_schema.clone().unwrap();
        let read = settings::decode_settings_from_image(v, &base, &schema).unwrap();
        let mut same = base.clone();
        settings::apply_profile_settings(v, &mut same, &schema, &read.to_string()).unwrap();
        std::fs::write(at.join("settings.bin"), &same).unwrap();
        std::fs::write(at.join("settings.json"), read.to_string()).unwrap();
        n += 1;
    }
    assert!(n > 0, "nothing to encode");
    println!("{n} images");
}
