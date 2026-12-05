//! The CHIRP oracle for the Baofeng UV-6R (#168).
//!
//! Onto the radio-authored UV-6R image (CHIRP's test image, never edited) with
//! every memory and name blanked: our image of a fixed channel matrix, and our
//! image of a settings pass that sets every field in the schema to a value the
//! base does not hold. `scripts/baofeng_uv6r/chirp_oracle.py` makes CHIRP's
//! `uv6r.py` do the same on the same base and diffs the bytes. It proves the
//! PORT matches CHIRP — not that CHIRP's map is right for the radio; that is
//! what the vendor-programmer measurements are for. The bytes where this
//! driver follows Baofeng's programmer instead of CHIRP are listed in
//! `departures` (each with why) and must be the only ones that differ.
//!
//! ```sh
//! UV6R_OUT=/tmp/uv6r-oracle cargo test --lib baofeng_uv6r::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/baofeng_uv6r/chirp_oracle.py /tmp/uv6r-oracle
//! ```

use serde_json::{json, Value};

use super::settings_table::{Kind, FIELDS};
use super::*;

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

    m.push(row("WX1", c(162.55), mem(162.55, "", 0.0)));
    m.push(row("Twelve chars", c(440.0), mem(440.0, "", 0.0)));
    m.push(row("Edge lo", c(136.0), mem(136.0, "", 0.0)));
    m.push(row("Edge hi", c(519.9975), mem(519.9975, "", 0.0)));

    let mut x = c(146.6);
    x.power = Some("Med".into());
    let mut j = mem(146.6, "", 0.0);
    j["power"] = json!("Low");
    m.push(row("MID", x, j));
    m
}

/// A value for every schema field that is not what the base holds, so every
/// field the settings pass claims to write has to land. Every value is one
/// CHIRP can also set: a DTMF code of digits only (the letters are where the
/// two code differently), Tone Burst short of 2100 Hz (which CHIRP's field
/// cannot hold), VFO frequencies in the band each VFO already has (CHIRP does
/// not move the band bit).
fn settings_for(schema: &str, base: &[u8]) -> Value {
    let decoded = settings::decode_settings_from_image(base, schema).unwrap();
    let fields: Value = serde_json::from_str(schema).unwrap();
    let mut out = serde_json::Map::new();
    for f in fields.as_array().unwrap() {
        let key = f["key"].as_str().unwrap();
        let v = match f["type"].as_str().unwrap() {
            "section" => continue,
            "boolean" => json!(!decoded.get(key).and_then(Value::as_bool).unwrap_or(false)),
            "select" if key == "settings.tcall" => {
                json!(if decoded[key] == json!("1450 Hz") { "1000 Hz" } else { "1450 Hz" })
            }
            "select" => {
                let opts = f["options"].as_array().unwrap();
                let cur = decoded.get(key).cloned().unwrap_or(Value::Null);
                let pick = if opts[1] != cur { &opts[1] } else { opts.last().unwrap() };
                pick.clone()
            }
            "integer" => match key {
                "limits.vhf.lower" => json!(137),
                "limits.vhf.upper" => json!(173),
                "limits.uhf.lower" => json!(401),
                "limits.uhf.upper" => json!(519),
                "pttlt" => json!(if decoded[key] == json!(20) { 10 } else { 20 }),
                "wmchannel.mrcha" => json!(5),
                "wmchannel.mrchb" => json!(6),
                k => panic!("no oracle value for integer field {k}"),
            },
            _ => match key {
                "vfo.a.freq" => json!("146.52"),
                "vfo.b.freq" => json!("446.125"),
                "vfo.a.offset" => json!("0.6"),
                "vfo.b.offset" => json!("5"),
                "fm_presets" => json!("101.1"),
                "poweron_msg.line1" => json!("HELLO"),
                "poweron_msg.line2" => json!("CQ CQ"),
                "ani.code" => json!("12345"),
                k if k.starts_with("pttid/") => json!("9071"),
                k => panic!("no oracle value for text field {k}"),
            },
        };
        out.insert(key.to_string(), v);
    }
    Value::Object(out)
}

/// The stored number behind each select or integer value in `image` (for
/// CHIRP, whose lists are labelled and sometimes offset differently).
fn stored(image: &[u8]) -> Value {
    let mut out = serde_json::Map::new();
    for f in FIELDS {
        let b = image[f.at];
        let n = match f.kind {
            Kind::Index | Kind::IndexFrom { .. } => b,
            Kind::Bits { shift, width } => (b >> shift) & (((1u16 << width) - 1) as u8),
            _ => continue,
        };
        out.insert(f.key.to_string(), json!(n));
    }
    Value::Object(out)
}

/// The keys only Baofeng's programmer offers: CHIRP has nothing to set, and
/// their bytes are this driver's alone.
const VENDOR_ONLY: &[&str] =
    &["settings.bcl", "vfo.a.rxtone", "vfo.a.txtone", "vfo.b.rxtone", "vfo.b.txtone", "ani.groupcode"];

#[test]
#[ignore]
fn oracle() {
    let anchor = settings::tests::real_image();
    let out = std::path::PathBuf::from(std::env::var("UV6R_OUT").expect("set UV6R_OUT"));
    let dir = out.join("baofeng_uv6r");
    std::fs::create_dir_all(&dir).unwrap();

    let mut base = anchor.clone();
    // Blank every memory and name: CHIRP keeps nothing of a previous
    // occupant, and neither do we, but the comparison is of encoders.
    base[..CHANNEL_COUNT * ENTRY_LEN].fill(0xFF);
    base[NAME_BASE..NAME_BASE + CHANNEL_COUNT * ENTRY_LEN].fill(0xFF);

    let seed = crate::seed::test_model("UV-6R");
    let rows = matrix();
    let slots: Vec<SlotChannel> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| SlotChannel { slot: i, name: r.name.to_string(), channel: r.ch.clone() })
        .collect();
    let mut img = base.clone();
    patch_image(&seed, &mut img, &slots);

    // Departures, [address, our byte, why]: bytes 12-13 of every record we
    // fill, which Baofeng's programmer and the radio's own image hold as 01 FF
    // (CHIRP writes 00 00).
    let mut departures = Vec::new();
    let chirp: Vec<Value> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let mut j = r.chirp.clone();
            j["number"] = json!(i);
            j["name"] = json!(r.name);
            let rec = i * ENTRY_LEN;
            // Our encoder decided receive-only by the seed's bands; tell
            // CHIRP the same, as its duplex "off".
            if img[rec + 4..rec + 8] == [0xFF; 4] {
                j["duplex"] = json!("off");
                j["offset"] = json!(0);
            }
            for k in [12, 13] {
                departures.push(json!([rec + k, img[rec + k], "new-record S-CODE byte (vendor 01 FF)"]));
            }
            j
        })
        .collect();

    let schema = seed.non_channel_settings_schema.clone().unwrap();
    let wanted = settings_for(&schema, &base);
    let mut set = base.clone();
    let n = settings::apply_profile_settings(&mut set, &schema, &wanted.to_string()).unwrap();
    assert_eq!(n, wanted.as_object().unwrap().len(), "every oracle value must be placed");
    let mut settings_departures = Vec::new();
    for f in FIELDS.iter().filter(|f| VENDOR_ONLY.contains(&f.key)) {
        for (at, &b) in set.iter().enumerate().skip(f.at).take(f.len) {
            settings_departures.push(json!([at, b, format!("{}: vendor-only", f.key)]));
        }
    }

    let anchor_ours: Vec<Value> = decode_channels(&anchor)
        .into_iter()
        .map(|d| json!({"n": d.index, "name": d.name, "freq": d.rx_mhz, "power": d.power,
                        "mode": d.mode, "tone": d.tone, "tx": d.tx_mhz}))
        .collect();
    let anchor_settings = settings::decode_settings_from_image(&anchor, &schema).unwrap();
    std::fs::write(dir.join("anchor.bin"), &anchor).unwrap();
    std::fs::write(dir.join("anchor_ours.json"), serde_json::to_string_pretty(&anchor_ours).unwrap()).unwrap();
    std::fs::write(
        dir.join("anchor_settings_ours.json"),
        serde_json::to_string_pretty(&json!({"values": anchor_settings, "stored": stored(&anchor)})).unwrap(),
    )
    .unwrap();
    std::fs::write(dir.join("base.bin"), &base).unwrap();
    std::fs::write(dir.join("ours.bin"), &img).unwrap();
    std::fs::write(dir.join("settings_ours.bin"), &set).unwrap();
    std::fs::write(dir.join("matrix.json"), serde_json::to_string_pretty(&chirp).unwrap()).unwrap();
    std::fs::write(
        dir.join("settings.json"),
        serde_json::to_string_pretty(&json!({
            "values": wanted,
            "stored": stored(&set),
            "vendor_only": VENDOR_ONLY,
            "departures": departures,
            "settings_departures": settings_departures,
        }))
        .unwrap(),
    )
    .unwrap();
    println!("UV-6R {} memories, {n} settings -> {}", chirp.len(), dir.display());
}
