//! THROWAWAY (#168): the CHIRP oracle for the UV-5R family's Experimental
//! models.
//!
//! For each model, onto a radio-authored base image with every memory slot
//! blanked: our image of a fixed channel matrix, and our image of a settings
//! pass that sets every field in the model's schema to a non-default value.
//! `scripts/baofeng_uv5r_family/chirp_oracle.py` makes CHIRP's `uv5r.py` do the
//! same on the same base and diffs the bytes. Proves the PORT matches CHIRP —
//! not that CHIRP's map is right for any of these radios; only the vendor CPS
//! (or a radio) can say that.
//!
//! ```sh
//! UV5R_BASE=$CHIRP_SRC/tests/images/Radioddity_UV-5G.img UV5R_OUT=/tmp/uv5r-oracle \
//!   cargo test --lib baofeng_uv5r::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/baofeng_uv5r_family/chirp_oracle.py /tmp/uv5r-oracle
//! ```
//!
//! `scripts/baofeng_uv5r_family/to_dat.py` turns the same images into the
//! `.dat` Baofeng's own VIP programmers open, for the vendor-CPS check.
//!
//! ```text
//! ```

use serde_json::{json, Value};

use super::*;

/// (our seed model name, the variant, CHIRP class name)
fn models() -> Vec<(&'static str, &'static Variant, &'static str)> {
    vec![
        // The UV-5R itself, for the firmware-dependent half (limits_old, the
        // 6-entry step list): run it on a BFB<291 base only.
        ("UV-5R", &UV5R, "BaofengUV5R"),
        ("UV-82", &crate::radios::baofeng_uv82::BAOFENG_UV82, "BaofengUV82Radio"),
        ("UV-82HP", &crate::radios::baofeng_uv82hp::BAOFENG_UV82HP, "BaofengUV82HPRadio"),
        ("UV-82X3", &crate::radios::radioddity_uv82x3::RADIODDITY_UV82X3, "Radioddity82X3Radio"),
        ("BF-F8HP", &crate::radios::baofeng_bff8hp::BAOFENG_BFF8HP, "BaofengBFF8HPRadio"),
        ("UV-6", &crate::radios::baofeng_uv6::BAOFENG_UV6, "BaofengUV6Radio"),
        ("GT-5R", &crate::radios::baofeng_gt5r::BAOFENG_GT5R, "RadioddityGT5RRadio"),
        ("UV-5G", &crate::radios::radioddity_uv5g::RADIODDITY_UV5G, "RadioddityUV5GRadio"),
        // The WP970I class: CHIRP's `baofeng_wp970i.py` (the Python side picks
        // the module from the variant's `chirp`).
        ("BF-A58", &crate::radios::baofeng_bfa58::BAOFENG_BFA58, "BFA58"),
        ("UV-82WP", &crate::radios::baofeng_uv82wp::BAOFENG_UV82WP, "UV82WP"),
        ("GT-3WP", &crate::radios::baofeng_gt3wp::BAOFENG_GT3WP, "GT3WP"),
        ("RT6", &crate::radios::retevis_rt6::RETEVIS_RT6, "RT6"),
        ("BF-A58S", &crate::radios::baofeng_bfa58s::BAOFENG_BFA58S, "BFA58S"),
        ("UV-S9X3", &crate::radios::baofeng_uvs9x3::BAOFENG_UVS9X3, "UVS9X3"),
        ("5RX", &crate::radios::baofeng_5rx::BAOFENG_5RX, "BF5RXRadio"),
        ("UV-9R", &crate::radios::baofeng_uv9r::BAOFENG_UV9R, "UV9R"),
        ("UV-9G", &crate::radios::baofeng_uv9g::BAOFENG_UV9G, "UV9G"),
    ]
}

struct Row {
    name: &'static str,
    ch: Channel,
    /// The same memory in CHIRP's terms (`chirp_common.Memory` fields).
    chirp: Value,
}

fn row(name: &'static str, ch: Channel, chirp: Value) -> Row {
    Row { name, ch, chirp }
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
    x.dcs_code = Some("023".into());
    x.ctcss_downlink = Some(88.5);
    let mut j = mem(145.2, "", 0.0);
    j["tmode"] = json!("Cross");
    j["cross_mode"] = json!("DTCS->Tone");
    m.push(row("X-DT", x, j));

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
    m.push(row("X-TD", x, j));

    let mut x = c(446.0);
    x.tx_freq = Some(146.0);
    x.duplex = Some("split".into());
    m.push(row("SPLIT", x, mem(446.0, "split", 146.0)));

    // NOAA weather: in the receiver everywhere, receive-only on the GT-5R.
    m.push(row("WX1", c(162.55), mem(162.55, "", 0.0)));

    m.push(row("rpt one", c(440.0), mem(440.0, "", 0.0)));

    if v.power.has_med() {
        let mut x = c(146.6);
        x.power = Some("Med".into());
        let mut j = mem(146.6, "", 0.0);
        j["power"] = json!("Med");
        m.push(row("MID", x, j));
    }
    if v.key == "radioddity_uv82x3" || v.power == Power::HighLowAt2 {
        m.push(row("220", c(223.5), mem(223.5, "", 0.0)));
    }
    if v.key == "baofeng_5rx" {
        // The air band and 350-390: in the receiver, receive-only here.
        m.push(row("AIR", c(121.5), mem(121.5, "", 0.0)));
        m.push(row("UHF2", c(360.0), mem(360.0, "", 0.0)));
    }
    m
}

/// A value for every schema field that is not what the base image holds, so
/// every field the settings pass claims to write has to land.
fn hn5rv01(image: &[u8]) -> bool {
    image.get(0x1838..0x183F) == Some(b"HN5RV01".as_slice())
}

/// A base in CHIRP's `baofeng_common` layout (radio 0x0000-0x2000, then the
/// 8-byte ident) as this driver's image: ident, main block, aux from 0x1EC0.
/// Layout only, for any model's image: restore's own conversion also checks
/// which model CHIRP saved the file as, which a base for every model must not.
fn as_our_layout(raw: &[u8]) -> Vec<u8> {
    if raw.len() >= 0x2008 && raw[0x2007] == 0xDD && raw[7] != 0xDD {
        let mut out = raw[0x2000..0x2008].to_vec();
        out.extend_from_slice(&raw[..0x1800]);
        out.extend_from_slice(&raw[0x1EC0..0x2000]);
        out
    } else {
        raw.to_vec()
    }
}

fn settings_for(v: &Variant, schema: &str, base: &[u8]) -> Value {
    let decoded = settings::decode_settings_from_image_for(v, base, schema).unwrap();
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
                // The second option unless that is what is there; then the last.
                let pick = if opts[1] != cur { &opts[1] } else { opts.last().unwrap() };
                pick.clone()
            }
            "integer" => {
                let min = f["min"].as_i64().unwrap_or(0);
                let max = f["max"].as_i64().unwrap_or(9);
                match key {
                    "limits.vhf.lower" => json!(144),
                    "limits.vhf.upper" => json!(148),
                    "limits.uhf.lower" => json!(420),
                    "limits.uhf.upper" => json!(450),
                    "limits.vhf2.lower" => json!(220),
                    "limits.vhf2.upper" => json!(225),
                    _ => {
                        let cur = decoded.get(key).and_then(Value::as_i64).unwrap_or(-1);
                        json!(if cur == min + 1 { (min + max) / 2 } else { min + 1 })
                    }
                }
            }
            _ => match key {
                "vfoa.freq" => json!("146.52"),
                "vfob.freq" => json!("446.125"),
                "vfoa.offset" => json!("0.6"),
                "vfob.offset" => json!("5"),
                "poweron_msg.line1" => json!("HELLO"),
                "poweron_msg.line2" => json!("WORLD"),
                "ani.code" => json!("12345"),
                "ani.alarmcode" => json!("123"),
                // On HN5RV01 firmware a WP970I-class model writes digits only
                // (CHIRP's two drivers disagree on the rest of the map).
                k if k.starts_with("pttid/") && v.chirp == Chirp::Wp970i && hn5rv01(base) => json!("135"),
                k if k.starts_with("pttid/") => json!("1A*#"),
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
    let raw = as_our_layout(&std::fs::read(std::env::var("UV5R_BASE").expect("set UV5R_BASE")).unwrap());
    let out = std::path::PathBuf::from(std::env::var("UV5R_OUT").expect("set UV5R_OUT"));
    let only: Option<Vec<String>> =
        std::env::var("UV5R_ONLY").ok().map(|s| s.split(',').map(str::to_string).collect());
    std::fs::create_dir_all(&out).unwrap();

    for (model, v, class) in models() {
        if only.as_ref().is_some_and(|o| !o.iter().any(|m| m == model)) {
            continue;
        }
        let len = if v.aux_block { FULL_IMAGE_LEN } else { MIN_IMAGE_LEN };
        let mut base = raw[..len].to_vec(); // a CHIRP .img carries a trailer
        // Blank every memory and name: CHIRP keeps a previous occupant's
        // BCL / PTT-ID bits, ours does not, and the comparison is of encoders.
        base[CHANNEL_BASE..CHANNEL_BASE + CHANNEL_COUNT * ENTRY_LEN].fill(0xFF);
        base[NAME_BASE..NAME_BASE + CHANNEL_COUNT * ENTRY_LEN].fill(0xFF);

        let seed = crate::seed::test_model(model);
        let rows = matrix(v);
        let slots: Vec<SlotChannel> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| SlotChannel { slot: i, name: r.name.to_string(), channel: r.ch.clone() })
            .collect();
        let mut img = base.clone();
        patch_image_for(v, &seed, &mut img, &slots);

        let chirp: Vec<Value> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let mut j = r.chirp.clone();
                j["number"] = json!(i);
                // CHIRP's UI filters a name to the model's charset before
                // set_memory; ours writes upper case on every model.
                j["name"] = json!(r.name.to_uppercase());
                // Our encoder decided receive-only by the seed's bands; tell
                // CHIRP the same, as its duplex "off".
                let rec = CHANNEL_BASE + i * ENTRY_LEN;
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
        // Our decode of the base as the radio wrote it (memories intact), for
        // the anchor comparison with CHIRP's decode of the same bytes.
        let anchor: Vec<Value> = decode_channels_for(v, &raw[..len])
            .into_iter()
            .map(|d| json!({"n": d.index, "name": d.name, "freq": d.rx_mhz, "power": d.power}))
            .collect();
        std::fs::write(dir.join("anchor.bin"), &raw[..len]).unwrap();
        std::fs::write(dir.join("anchor_ours.json"), serde_json::to_string_pretty(&anchor).unwrap()).unwrap();
        std::fs::write(dir.join("base.bin"), &base).unwrap();
        std::fs::write(dir.join("ours.bin"), &img).unwrap();
        std::fs::write(dir.join("settings_ours.bin"), &set).unwrap();
        std::fs::write(dir.join("matrix.json"), serde_json::to_string_pretty(&chirp).unwrap()).unwrap();
        std::fs::write(
            dir.join("settings.json"),
            serde_json::to_string_pretty(&json!({
                "class": class,
                "module": match v.chirp { Chirp::Uv5r => "uv5r", Chirp::Wp970i => "baofeng_wp970i" },
                // Power as Baofeng's WP970I / GT-3WP programmers store it, not
                // as CHIRP does: channel Low 1 (CHIRP's Med), VFO power bit 7.
                "cps_power": v.chirp == Chirp::Wp970i && v.power == Power::HighLow,
                "values": wanted,
            }))
            .unwrap(),
        )
        .unwrap();
        println!("{model:8} {} memories, {n} settings -> {}", chirp.len(), dir.display());
    }
}

/// The restore gate against real files: every `.img` in the directories named
/// by `UV5R_GATE_DIRS` (`:`-separated), under every family model. Prints which
/// models would take each file; a person reads the table.
#[test]
#[ignore]
fn restore_gate_on_real_files() {
    let dirs = std::env::var("UV5R_GATE_DIRS").expect("set UV5R_GATE_DIRS");
    for dir in dirs.split(':') {
        let mut names: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
        names.sort();
        for p in names.into_iter().filter(|p| p.extension().is_some_and(|e| e == "img")) {
            let file = std::fs::read(&p).unwrap();
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            let takers: Vec<&str> = super::family()
                .iter()
                .filter(|v| {
                    super::restore_image_for(v, &file).is_ok_and(|i| super::check_restore_image_for(v, &i).is_ok())
                        && super::check_restore_file_name_for(v, &name).is_ok()
                })
                .map(|v| v.key)
                .collect();
            println!("{name:60} {:6} {}", file.len(), if takers.is_empty() { "-".into() } else { takers.join(",") });
        }
    }
}
