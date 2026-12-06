//! The CHIRP oracle for the FT-817 family (#168).
//!
//! For each model's radio-written anchor (CHIRP's own test images), this
//! writes:
//!
//! 1. `anchor.bin` and `anchor.json` — our decode of every visible memory, for
//!    CHIRP to decode the same bytes and compare field by field;
//! 2. `base.bin`, `matrix.json` and `ours.bin` — the anchor with memories
//!    2-200 emptied (record `FF`, both bits clear), and our program of a fixed
//!    channel matrix into fresh slots 2… onto it (memory 1 rewritten as
//!    itself). CHIRP sets the same memories on the same base and the whole
//!    image must match byte for byte;
//! 3. `settings.json` and `settings_ours.bin` — every field in the model's
//!    form set to a value the anchor does not hold, through our encoder; CHIRP
//!    sets the same values through its own `get_settings()`/`set_settings()`
//!    and the whole image must match byte for byte.
//!
//! `scripts/yaesu_ft817_family/chirp_oracle.py` does CHIRP's half. It proves
//! the PORT matches CHIRP — not that CHIRP's map is right for the radio. The
//! one departure, memories 42/58/84 of the FT-817ND image decoding as + 1.6
//! MHz where CHIRP reads simplex (FTBasicMMO's reading), is listed in
//! `departures` and is the only difference allowed.
//!
//! ```sh
//! FT817_OUT=/tmp/ft817-oracle cargo test --lib yaesu_ft817::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/yaesu_ft817_family/chirp_oracle.py /tmp/ft817-oracle
//! ```

use serde_json::{json, Value};

use super::layout::{Layout, CHANNEL_COUNT, ENTRY_LEN, FT817 as L817, FT817ND as L817ND, FT818 as L818};
use super::memory::{decode_channel, existing_memory, is_visible, read_memory, tag_text};
use super::settings::tests::{ft817_schema, img, nd_schema};
use super::settings::{decode_settings, parse_schema};
use super::*;
use crate::models::Channel;

struct Row {
    name: &'static str,
    ch: Channel,
    /// The same memory in CHIRP's terms (`chirp_common.Memory` fields).
    chirp: Value,
}

fn c(rx: f64, mode: &str) -> Channel {
    Channel {
        rx_freq: rx,
        mode: Some(mode.into()),
        dcs_polarity: "NN".into(),
        cross_mode: "Tone->Tone".into(),
        ..Default::default()
    }
}

fn mem(freq: f64, mode: &str) -> Value {
    json!({"freq": (freq * 1e6).round() as u64, "duplex": "", "offset": 0, "tmode": "",
           "rtone": 88.5, "dtcs": 23, "mode": mode})
}

fn matrix() -> Vec<Row> {
    let row = |name, ch, chirp| Row { name, ch, chirp };
    let mut m = vec![
        row("CALL", c(146.52, "FM"), mem(146.52, "FM")),
        row("SSB20", c(14.230, "USB"), mem(14.23, "USB")),
        row("SSB40", c(7.180, "LSB"), mem(7.18, "LSB")),
        row("CW", c(7.030, "CW"), mem(7.03, "CW")),
        row("AIR", c(121.5, "AM"), mem(121.5, "AM")),
        row("BCAST", c(98.1, "FM"), mem(98.1, "FM")),
        row("6M", c(52.525, "FM"), mem(52.525, "FM")),
    ];

    let mut x = c(146.94, "FM");
    x.duplex = Some("-".into());
    x.offset = Some(0.6);
    x.tone_mode = Some("Tone".into());
    x.ctcss_uplink = Some(100.0);
    let mut j = mem(146.94, "FM");
    j["duplex"] = json!("-");
    j["offset"] = json!(600_000);
    j["tmode"] = json!("Tone");
    j["rtone"] = json!(100.0);
    m.push(row("RPT-", x, j));

    let mut x = c(147.3, "NFM");
    x.duplex = Some("+".into());
    x.offset = Some(0.6);
    x.tone_mode = Some("TSQL".into());
    x.ctcss_downlink = Some(103.5);
    let mut j = mem(147.3, "NFM");
    j["duplex"] = json!("+");
    j["offset"] = json!(600_000);
    j["tmode"] = json!("TSQL");
    j["rtone"] = json!(103.5);
    m.push(row("TSQL NFM", x, j));

    let mut x = c(444.0, "FM");
    x.duplex = Some("+".into());
    x.offset = Some(5.0);
    x.tone_mode = Some("DTCS".into());
    x.dcs_code = Some("754".into());
    let mut j = mem(444.0, "FM");
    j["duplex"] = json!("+");
    j["offset"] = json!(5_000_000);
    j["tmode"] = json!("DTCS");
    j["dtcs"] = json!(754);
    m.push(row("DCS", x, j));

    let mut x = c(145.8, "FM");
    x.duplex = Some("split".into());
    x.tx_freq = Some(435.9);
    let mut j = mem(145.8, "FM");
    j["duplex"] = json!("split");
    j["offset"] = json!(435_900_000);
    m.push(row("ISS", x, j));

    let mut x = c(446.0, "NFM");
    x.tone_mode = Some("Tone".into());
    x.ctcss_uplink = Some(254.1);
    let mut j = mem(446.0, "NFM");
    j["tmode"] = json!("Tone");
    j["rtone"] = json!(254.1);
    m.push(row("", x, j));
    m
}

/// The anchor with memories 2-200 emptied as a radio that never held them.
fn emptied(l: &Layout, anchor: &[u8]) -> Vec<u8> {
    let mut b = anchor.to_vec();
    for slot in 1..CHANNEL_COUNT {
        let at = l.memory_offset(slot);
        b[at..at + ENTRY_LEN].fill(0xFF);
        b[l.visible + slot / 8] &= !(1 << (slot % 8));
        b[l.filled + slot / 8] &= !(1 << (slot % 8));
    }
    b
}

/// A value for every field in the form that the anchor does not hold.
fn every_field_changed(l: &Layout, anchor: &[u8], schema: &str) -> Value {
    let now = decode_settings(l, anchor, schema).unwrap();
    let mut out = serde_json::Map::new();
    for sf in parse_schema(schema).unwrap() {
        let cur = &now[&sf.key];
        let v = match sf.ty.as_str() {
            "boolean" => match cur.as_bool() {
                Some(b) => json!(!b),
                None => continue, // EMERGENCY on an export radio
            },
            "integer" => {
                let (lo, hi) = (sf.min.unwrap(), sf.max.unwrap());
                json!(if cur.as_i64() == Some(hi) { lo } else { hi })
            }
            "select" => {
                let i = sf.options.iter().position(|o| Some(o.as_str()) == cur.as_str()).unwrap_or(0);
                json!(sf.options[(i + 1) % sf.options.len()])
            }
            "text" => json!(if cur.as_str() == Some("W1AW") { "KC8XYZ" } else { "W1AW" }),
            other => panic!("{other}"),
        };
        out.insert(sf.key.clone(), v);
    }
    Value::Object(out)
}

#[test]
#[ignore]
fn write_oracle_inputs() {
    let out = std::path::PathBuf::from(std::env::var("FT817_OUT").expect("set FT817_OUT"));
    for (case, v, l, chirp_class, anchor, schema) in [
        ("ft817", &FT817, &L817, "ft817.FT817Radio", img("chirp-ft817.img"), ft817_schema()),
        ("ft817nd", &FT817ND, &L817ND, "ft817.FT817NDRadio", img("chirp-ft817nd.img"), nd_schema()),
        ("ft817nd-us", &FT817ND, &L817ND, "ft817.FT817NDUSRadio", img("chirp-ft817nd-us.img"), nd_schema()),
        ("ft818nd", &FT818ND, &L818, "ft818.FT818Radio", img("chirp-ft818nd.img"), nd_schema()),
    ] {
        let dir = out.join(case);
        std::fs::create_dir_all(&dir).unwrap();
        let w = |name: &str, b: &[u8]| std::fs::write(dir.join(name), b).unwrap();

        // 1. Our decode of the anchor.
        let mut decoded = Vec::new();
        for slot in 0..CHANNEL_COUNT {
            if !is_visible(l, &anchor, slot) {
                continue;
            }
            let m = read_memory(l, &anchor, slot);
            let ch = decode_channel(&m);
            decoded.push(json!({
                "number": slot + 1,
                "freq": (ch.rx_freq * 1e6).round() as u64,
                "duplex": ch.duplex.clone().unwrap_or_default(),
                "offset": match ch.duplex.as_deref() {
                    Some("split") => (ch.tx_freq.unwrap() * 1e6).round() as u64,
                    Some(_) => (ch.offset.unwrap() * 1e6).round() as u64,
                    None => 0,
                },
                "mode": memory::mode_text(&m),
                "tmode": match ch.tone_mode.as_deref() { Some("Tone") => "Tone", Some("TSQL") => "TSQL",
                                                          Some("DTCS") => "DTCS", _ => "" },
                "name": tag_text(&m),
            }));
        }
        w("anchor.bin", &anchor);
        w("anchor.json", serde_json::to_string_pretty(&decoded).unwrap().as_bytes());

        // 2. The channel matrix into fresh slots.
        let base = emptied(l, &anchor);
        let first = existing_memory(l, &base, 0).unwrap();
        let mut slots = vec![SlotChannel { slot: 0, name: tag_text(&first), channel: decode_channel(&first) }];
        let mut chirp = Vec::new();
        for (i, r) in matrix().into_iter().enumerate() {
            slots.push(SlotChannel { slot: i + 1, name: r.name.to_string(), channel: r.ch });
            let mut j = r.chirp;
            j["number"] = json!(i + 2);
            j["name"] = json!(r.name);
            chirp.push(j);
        }
        let model = crate::seed::test_model(v.short);
        let ours = program::build_image(l, &model, &slots, &base).unwrap();
        w("base.bin", &base);
        w("ours.bin", &ours);
        w("matrix.json", serde_json::to_string_pretty(&chirp).unwrap().as_bytes());

        // 3. Every setting changed.
        let settings = every_field_changed(l, &anchor, schema);
        let mut s_ours = anchor.clone();
        let (n, refused) = settings::apply_settings(l, &mut s_ours, schema, &settings).unwrap();
        assert!(refused.is_empty(), "{case}: {refused:?}");
        w("settings.json", serde_json::to_string_pretty(&settings).unwrap().as_bytes());
        w("settings_ours.bin", &s_ours);

        let meta = json!({
            "class": chirp_class,
            "memory": l.memory, "visible": l.visible, "filled": l.filled,
            // FTBasicMMO reads these as + 1.6 MHz; CHIRP as simplex.
            "departures": if case == "ft817nd" { json!([42, 58, 84]) } else { json!([]) },
        });
        w("meta.json", serde_json::to_string_pretty(&meta).unwrap().as_bytes());
        println!("{case}: {} memories decoded, {} matrix rows, {n} settings", decoded.len(), slots.len() - 1);
    }
}
