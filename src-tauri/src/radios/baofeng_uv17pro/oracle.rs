//! The CHIRP oracle for the UV-17Pro family (#168).
//!
//! For each model, onto a radio-authored base image with every memory slot
//! blanked: our image of a fixed channel matrix, and our image of a settings
//! pass that sets every field in the model's schema to a value the base does
//! not hold. `scripts/baofeng_uv17pro_family/chirp_oracle.py` makes CHIRP's
//! `baofeng_uv17Pro.py` do the same on the same base and diffs the bytes. It
//! proves the PORT matches CHIRP — not that CHIRP's map is right for any of
//! these radios; only the vendor CPS (or a radio) can say that.
//!
//! ```sh
//! UV17_BASE=$CHIRP_SRC/tests/images/Baofeng_UV-17Pro.img UV17_OUT=/tmp/uv17-oracle \
//!   cargo test --lib baofeng_uv17pro::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/baofeng_uv17pro_family/chirp_oracle.py /tmp/uv17-oracle
//! ```

use serde_json::{json, Value};

use super::*;

/// (seed model name, variant, CHIRP class name)
fn models() -> Vec<(&'static str, &'static Variant, &'static str)> {
    vec![
        ("UV-17Pro", &UV17PRO, "UV17Pro"),
        ("UV-21Pro V2", &crate::radios::baofeng_uv21prov2::VARIANT, "UV21ProV2"),
        ("UV-25", &crate::radios::baofeng_uv25::VARIANT, "UV25"),
        ("UV-17R Plus", &crate::radios::baofeng_uv17rplus::VARIANT, "UV17RPlus"),
        ("5RM", &crate::radios::baofeng_5rm::VARIANT, "BF5RM"),
        ("P15", &crate::radios::maxtalker_p15::VARIANT, "MaxTalkerP15"),
        ("MT-5RM", &crate::radios::maxtalker_mt5rm::VARIANT, "MaxTalkerMT5RM"),
        ("K5-Plus", &crate::radios::baofeng_k5plus::VARIANT, "BFK5Plus"),
        ("UV-5RH", &crate::radios::baofeng_uv5rh::VARIANT, "UV5RH"),
        ("UV-5RM Plus", &crate::radios::baofeng_uv5rmplus::VARIANT, "BaofengUV5RMPlus"),
        ("UV-17Pro GPS", &crate::radios::baofeng_uv17progps::VARIANT, "UV17ProGPS"),
        ("UV-21Pro GPS", &crate::radios::baofeng_uv21progps::VARIANT, "UV21ProGPS"),
        ("UV-28Plus", &crate::radios::baofeng_uv28plus::VARIANT, "UV28Plus"),
        ("UV-32", &crate::radios::baofeng_uv32::VARIANT, "UV32"),
    ]
}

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

fn matrix(v: &Variant) -> Vec<Row> {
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
    m.push(row("x-td lower", x, j));

    let mut x = c(446.0);
    x.tx_freq = Some(146.0);
    x.duplex = Some("split".into());
    m.push(row("SPLIT", x, mem(446.0, "split", 146.0)));

    m.push(row("WX1", c(162.55), mem(162.55, "", 0.0)));
    m.push(row("Twelve chars", c(440.0), mem(440.0, "", 0.0)));
    m.push(row("220", c(223.5), mem(223.5, "", 0.0)));

    if v.power.len() == 3 {
        let mut x = c(146.6);
        x.power = Some("Med".into());
        let mut j = mem(146.6, "", 0.0);
        j["power"] = json!("Medium");
        m.push(row("MID", x, j));
    }
    if v.am {
        let mut x = c(121.5);
        x.mode = Some("AM".into());
        let mut j = mem(121.5, "", 0.0);
        j["mode"] = json!("AM");
        m.push(row("AIR", x, j));
        m.push(row("UHF2", c(360.0), mem(360.0, "", 0.0)));
    }
    if std::ptr::eq(v.bands, BANDS_UV21) {
        m.push(row("UHF RX", c(500.0), mem(500.0, "", 0.0)));
    }
    m
}

/// A value for every schema field that is not what the base holds, so every
/// field the settings pass claims to write has to land.
fn settings_for(schema: &str, base: &[u8]) -> Value {
    let decoded = settings::decode_settings_from_image(base, schema).unwrap();
    let fields: Value = serde_json::from_str(schema).unwrap();
    let mut out = serde_json::Map::new();
    for f in fields.as_array().unwrap() {
        let key = f["key"].as_str().unwrap();
        let v = match f["type"].as_str().unwrap() {
            "section" => continue,
            "boolean" => json!(!decoded.get(key).and_then(Value::as_bool).unwrap_or(false)),
            "select" => {
                let opts = f["options"].as_array().unwrap();
                let cur = decoded.get(key).cloned().unwrap_or(Value::Null);
                let pick = if opts[1] != cur { &opts[1] } else { opts.last().unwrap() };
                pick.clone()
            }
            _ => match key {
                "vfo.a.freq" => json!("146.52"),
                "vfo.b.freq" => json!("446.125"),
                "vfo.a.offset" => json!("0.6"),
                "vfo.b.offset" => json!("5"),
                "ani.code" => json!("12345"),
                k if k.starts_with("pttid/") && k.ends_with(".code") => json!("1A*#"),
                k if k.starts_with("pttid/") && k.ends_with(".name") => json!("Call one"),
                k if k.starts_with("bank_name/") => json!("Zone name 16chr"),
                k => panic!("no oracle value for text field {k}"),
            },
        };
        out.insert(key.to_string(), v);
    }
    Value::Object(out)
}

#[test]
#[ignore]
fn oracle() {
    let raw = std::fs::read(std::env::var("UV17_BASE").expect("set UV17_BASE")).unwrap();
    let raw = raw[..IMAGE_LEN].to_vec(); // a CHIRP .img carries a trailer
    let out = std::path::PathBuf::from(std::env::var("UV17_OUT").expect("set UV17_OUT"));
    std::fs::create_dir_all(&out).unwrap();

    for (model, v, class) in models() {
        let mut base = raw.clone();
        // Blank every memory: CHIRP keeps nothing of a previous occupant, and
        // neither do we, but the comparison is of encoders, not of the base.
        base[..CHANNEL_COUNT * ENTRY_LEN].fill(0xFF);

        let seed = crate::seed::test_model(model);
        let rows = matrix(v);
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
                j["name"] = json!(r.name);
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
        let wanted = settings_for(&schema, &base);
        let mut set = base.clone();
        let n = settings::apply_profile_settings_for(v, &mut set, &schema, &wanted.to_string()).unwrap();

        let dir = out.join(v.key);
        std::fs::create_dir_all(&dir).unwrap();
        let anchor: Vec<Value> = decode_channels(v, &raw)
            .into_iter()
            .map(|d| json!({"n": d.index, "name": d.name, "freq": d.rx_mhz, "power": d.power,
                            "mode": d.mode, "tone": d.tone}))
            .collect();
        std::fs::write(dir.join("anchor.bin"), &raw).unwrap();
        std::fs::write(dir.join("anchor_ours.json"), serde_json::to_string_pretty(&anchor).unwrap()).unwrap();
        std::fs::write(dir.join("base.bin"), &base).unwrap();
        std::fs::write(dir.join("ours.bin"), &img).unwrap();
        std::fs::write(dir.join("settings_ours.bin"), &set).unwrap();
        std::fs::write(dir.join("matrix.json"), serde_json::to_string_pretty(&chirp).unwrap()).unwrap();
        std::fs::write(
            dir.join("settings.json"),
            serde_json::to_string_pretty(&json!({"class": class, "values": wanted})).unwrap(),
        )
        .unwrap();
        println!("{model:13} {} memories, {n} settings -> {}", chirp.len(), dir.display());
    }
}

/// The restore gate against real files: every `.img` in the directories named
/// by `UV17_GATE_DIRS` (`:`-separated), under every family model. Prints which
/// models would take each file; a person reads the table.
#[test]
#[ignore]
fn restore_gate_on_real_files() {
    let dirs = std::env::var("UV17_GATE_DIRS").expect("set UV17_GATE_DIRS");
    for dir in dirs.split(':') {
        let mut names: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        names.sort();
        for p in names.into_iter().filter(|p| p.extension().is_some_and(|e| e == "img")) {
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
            println!("{name:48} {:6} {}", file.len(), if takers.is_empty() { "-".into() } else { takers.join(",") });
        }
    }
}
