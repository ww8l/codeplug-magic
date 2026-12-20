//! The CHIRP oracle for the TD-H8 family (#168).
//!
//! For each model, on CHIRP's radio-authored image for that class: our image
//! of a fixed channel matrix laid over all 199 channels (the rest emptied), and
//! our image of a settings pass that sets every field in the model's schema to
//! a value the base does not hold. `scripts/tidradio_tdh8_family/chirp_oracle.py`
//! makes CHIRP's `tdh8.py` do the same on the same base and diffs the WHOLE
//! image. It proves the PORT matches CHIRP — not that CHIRP's map is right for
//! any of these radios; only a radio can say that.
//!
//! ```sh
//! CHIRP_SRC=… TDH8_OUT=/tmp/tdh8-oracle \
//!   cargo test --lib tidradio_tdh8::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/tidradio_tdh8_family/chirp_oracle.py /tmp/tdh8-oracle
//! ```

use serde_json::{json, Value};

use super::*;

/// (seed model name, variant, CHIRP class name, CHIRP test image)
fn models() -> Vec<(&'static str, &'static Variant, &'static str, &'static str)> {
    vec![
        ("TD-H8", &TDH8, "TDH8", "TIDRADIO_TD-H8.img"),
        ("TD-H8 HAM", &crate::radios::tidradio_tdh8ham::VARIANT, "TDH8_HAM", "TIDRADIO_TD-H8-HAM.img"),
        ("TD-H8 3rd Gen", &crate::radios::tidradio_tdh8g3::VARIANT, "TDH8_3rd_Gen", "TIDRADIO_TD-H8-HAM_G3.img"),
        (
            "TD-H8 3rd Gen HAM",
            &crate::radios::tidradio_tdh8g3ham::VARIANT,
            "TDH8_3rd_Gen_HAM",
            "TIDRADIO_TD-H8-HAM_G3.img",
        ),
        ("RT-730", &crate::radios::radtel_rt730::VARIANT, "RT730", "Radtel_RT-730.img"),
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
    m.push(row("TSQL", x, j));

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
    m.push(row("x-td low", x, j));

    let mut x = c(446.0);
    x.tx_freq = Some(146.0);
    x.duplex = Some("split".into());
    m.push(row("SPLIT", x, mem(446.0, "split", 146.0)));

    let mut x = c(146.6);
    x.power = Some("Med".into());
    let mut j = mem(146.6, "", 0.0);
    j["power"] = json!("Mid");
    m.push(row("MID", x, j));

    m.push(row("WX1", c(162.55), mem(162.55, "", 0.0)));
    m.push(row("Long name here", c(440.0), mem(440.0, "", 0.0)));
    m.push(row("UHF500", c(500.0), mem(500.0, "", 0.0)));
    m.push(row("220", c(223.5), mem(223.5, "", 0.0)));
    m.push(row("GMRS", c(462.5625), mem(462.5625, "", 0.0)));

    let mut x = c(121.5);
    x.mode = Some("AM".into());
    let mut j = mem(121.5, "", 0.0);
    j["mode"] = json!("AM");
    m.push(row("AIR", x, j));
    m.push(row("UHF350", c(360.0), mem(360.0, "", 0.0)));
    m.push(row("HF", c(29.6), mem(29.6, "", 0.0)));
    m
}

/// A value for every schema field that is not what the base holds, so every
/// field the settings pass claims to write has to land.
fn settings_for(v: &Variant, schema: &str, base: &[u8]) -> Value {
    let decoded = settings::decode_settings_from_image(v, base, schema).unwrap();
    let fields: Value = serde_json::from_str(schema).unwrap();
    let mut out = serde_json::Map::new();
    for f in fields.as_array().unwrap() {
        let key = f["key"].as_str().unwrap();
        let val = match f["type"].as_str().unwrap() {
            "section" => continue,
            "boolean" => json!(!decoded.get(key).and_then(Value::as_bool).unwrap_or(false)),
            "select" => {
                let opts = f["options"].as_array().unwrap();
                let cur = decoded.get(key).cloned().unwrap_or(Value::Null);
                let pick = if opts[1] != cur { &opts[1] } else { opts.last().unwrap() };
                pick.clone()
            }
            _ => match key {
                k if k.starts_with("poweron_msg.") => json!("Hello CPM"),
                "icode" => json!("1A3"),
                k if k.starts_with("group") => json!("12AB"),
                "scode" => json!("7D0"),
                "ecode" => json!("90C1234"),
                k => panic!("no oracle value for text field {k}"),
            },
        };
        out.insert(key.to_string(), val);
    }
    Value::Object(out)
}

#[test]
#[ignore]
fn oracle() {
    let chirp = std::env::var("CHIRP_SRC").expect("set CHIRP_SRC");
    let out = std::path::PathBuf::from(std::env::var("TDH8_OUT").expect("set TDH8_OUT"));
    std::fs::create_dir_all(&out).unwrap();

    for (model, v, class, file) in models() {
        let raw = std::fs::read(std::path::Path::new(&chirp).join("tests/images").join(file)).unwrap();
        let base = raw[..v.layout.image_len()].to_vec(); // a CHIRP .img carries a trailer

        let seed = crate::seed::test_model(model);
        // Only rows the model can hold at all: an excluded channel never
        // reaches the encoder in the app.
        let rows: Vec<Row> = matrix()
            .into_iter()
            .filter(|r| !matches!(export::channel_fit(&r.ch, &seed), export::ChannelFit::Excluded(_)))
            .collect();
        let slots: Vec<SlotChannel> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| SlotChannel { slot: i, name: r.name.to_string(), channel: r.ch.clone() })
            .collect();
        let mut img = base.clone();
        patch_image(v, &seed, &mut img, &slots);

        let chirp_rows: Vec<Value> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut j = r.chirp.clone();
                j["number"] = json!(i + 1);
                j["name"] = json!(r.name);
                // Our encoder decided receive-only by the seed's bands; tell
                // CHIRP the same, as its duplex "off".
                let rec = CHANNEL_BASE + (i + 1) * ENTRY_LEN;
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
        let n = settings::apply_profile_settings_for(v, &mut set, &schema, &wanted.to_string()).unwrap();

        let dir = out.join(v.key);
        std::fs::create_dir_all(&dir).unwrap();
        let anchor: Vec<Value> = decode_channels(v, &base)
            .into_iter()
            .map(|d| json!({"n": d.index, "name": d.name, "freq": d.rx_mhz, "tx": d.tx_mhz,
                            "power": d.power, "mode": d.mode, "tone": d.tone}))
            .collect();
        std::fs::write(dir.join("base.bin"), &base).unwrap();
        std::fs::write(dir.join("anchor_ours.json"), serde_json::to_string_pretty(&anchor).unwrap()).unwrap();
        std::fs::write(dir.join("ours.bin"), &img).unwrap();
        std::fs::write(dir.join("settings_ours.bin"), &set).unwrap();
        std::fs::write(dir.join("matrix.json"), serde_json::to_string_pretty(&chirp_rows).unwrap()).unwrap();
        std::fs::write(
            dir.join("settings.json"),
            serde_json::to_string_pretty(&json!({"class": class, "values": wanted})).unwrap(),
        )
        .unwrap();
        println!("{model:18} {} memories, {n} settings -> {}", chirp_rows.len(), dir.display());
    }
}

/// The TD-H3 Plus's channels on a real Plus image (`TDH3PLUS_IMG`), for
/// `scripts/tidradio_tdh3_family/chirp_oracle.py` to repeat through CHIRP's beta.
/// Its settings table is measured from that beta, so only channels are compared.
#[test]
#[ignore]
fn plus_channels() {
    let v = &crate::radios::tidradio_tdh3plus::VARIANT;
    let base = std::fs::read(std::env::var("TDH3PLUS_IMG").expect("set TDH3PLUS_IMG")).unwrap();
    let dir = std::path::PathBuf::from(std::env::var("TDH8_OUT").expect("set TDH8_OUT")).join(v.key);
    std::fs::create_dir_all(&dir).unwrap();
    let seed = crate::seed::test_model("TD-H3 Plus");
    let mut rows = matrix();
    rows.retain(|r| r.name != "MID"); // this model has two levels
    let mut x = c(243.0);
    x.mode = Some("AM".into());
    let mut j = mem(243.0, "", 0.0);
    j["mode"] = json!("AM");
    rows.push(Row { name: "MILAIR", ch: x, chirp: j });
    rows.retain(|r| !matches!(export::channel_fit(&r.ch, &seed), export::ChannelFit::Excluded(_)));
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
            j["number"] = json!(i + 1);
            j["name"] = json!(r.name);
            let rec = CHANNEL_BASE + (i + 1) * ENTRY_LEN;
            if img[rec + 4..rec + 8] == [0xFF; 4] {
                j["duplex"] = json!("off");
                j["offset"] = json!(0);
            }
            j
        })
        .collect();
    let write = |name: &str, bytes: &[u8]| std::fs::write(dir.join(name), bytes).unwrap();
    write("base.bin", &base);
    write("ours.bin", &img);
    write("matrix.json", serde_json::to_string_pretty(&chirp).unwrap().as_bytes());
    println!("{} memories", rows.len());
}

/// The restore gate against real files: every `.img` in the directories named
/// by `TDH8_GATE_DIRS` (`:`-separated), under every family model. Prints which
/// models would take each file; a person reads the table.
#[test]
#[ignore]
fn restore_gate_on_real_files() {
    let dirs = std::env::var("TDH8_GATE_DIRS").expect("set TDH8_GATE_DIRS");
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
