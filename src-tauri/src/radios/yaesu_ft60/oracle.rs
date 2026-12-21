//! The CHIRP oracle for the FT-60 (#168).
//!
//! On CHIRP's radio-written `Yaesu_FT-60.img` this writes:
//!
//! 1. `anchor.bin` and `anchor.json` — our decode of every memory in use, for
//!    CHIRP to decode the same bytes and compare field by field;
//! 2. `base.bin`, `matrix.json` and `ours.bin` — the anchor with memories
//!    2-1000 cleared (CHIRP's delete: the used bit), and our program of a
//!    channel matrix and two banks onto it (memory 1 rewritten as itself).
//!    CHIRP sets the same memories and bank mappings on the same base, and the
//!    whole image, checksum included, must match byte for byte;
//! 3. `settings.json` and `settings_ours.bin` — every form field set to a
//!    value the anchor does not hold, through our encoder; CHIRP sets the same
//!    values through its own `get_settings()`/`set_settings()`.
//!
//! `scripts/yaesu_ft60/chirp_oracle.py` does CHIRP's half. It proves the PORT
//! matches CHIRP — not that CHIRP's map is right for the radio.
//!
//! ```sh
//! FT60_OUT=/tmp/ft60-oracle cargo test --lib yaesu_ft60::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/yaesu_ft60/chirp_oracle.py /tmp/ft60-oracle
//! ```

use serde_json::{json, Value};

use super::layout::{fix_checksum, CHANNEL_COUNT};
use super::memory::{clear_slot, decode_channel, is_used, name_text, power_text, read_name_entry, read_record, skip};
use super::settings::tests::{img, schema};
use super::settings::{apply_settings, decode_settings, parse_schema};
use super::*;
use crate::commands::export::SlotBank;
use crate::models::Channel;

fn c(rx: f64, mode: &str) -> Channel {
    Channel {
        rx_freq: rx,
        mode: Some(mode.into()),
        dcs_polarity: "NN".into(),
        cross_mode: "Tone->Tone".into(),
        ..Default::default()
    }
}

/// CHIRP's view of a memory: `chirp_common.Memory` fields.
fn mem(freq_hz: u64, mode: &str) -> Value {
    json!({"freq": freq_hz, "duplex": "", "offset": 0, "mode": mode, "tmode": "", "rtone": 88.5,
           "dtcs": 23, "cross_mode": "Tone->Tone", "power": "High", "skip": "", "tuning_step": 5.0})
}

fn matrix() -> Vec<(&'static str, Channel, Value)> {
    let mut m = Vec::new();
    m.push(("CALL", c(146.52, "FM"), mem(146_520_000, "FM")));

    let mut x = c(146.94, "FM");
    x.tx_freq = Some(146.34);
    x.tone_mode = Some("Tone".into());
    x.ctcss_uplink = Some(100.0);
    let mut j = mem(146_940_000, "FM");
    j["duplex"] = json!("-");
    j["offset"] = json!(600_000);
    j["tmode"] = json!("Tone");
    j["rtone"] = json!(100.0);
    m.push(("W8ABC", x, j));

    let mut x = c(444.1, "NFM");
    x.tx_freq = Some(449.1);
    x.tone_mode = Some("TSQL".into());
    x.ctcss_uplink = Some(131.8);
    x.ctcss_downlink = Some(131.8);
    x.power = Some("Low".into());
    let mut j = mem(444_100_000, "NFM");
    j["duplex"] = json!("+");
    j["offset"] = json!(5_000_000);
    j["tmode"] = json!("TSQL");
    j["rtone"] = json!(131.8);
    j["power"] = json!("Low");
    m.push(("RPT-1", x, j));

    let mut x = c(443.5, "FM");
    x.tx_freq = Some(448.5);
    x.tone_mode = Some("DTCS".into());
    x.dcs_code = Some("754".into());
    x.power = Some("Mid".into());
    let mut j = mem(443_500_000, "FM");
    j["duplex"] = json!("+");
    j["offset"] = json!(5_000_000);
    j["tmode"] = json!("DTCS");
    j["dtcs"] = json!(754);
    j["power"] = json!("Mid");
    m.push(("DCS", x, j));

    let mut x = c(145.2, "FM");
    x.tone_mode = Some("Cross".into());
    x.cross_mode = "DTCS->Tone".into();
    x.dcs_code = Some("654".into());
    x.ctcss_downlink = Some(88.5);
    let mut j = mem(145_200_000, "FM");
    j["tmode"] = json!("Cross");
    j["cross_mode"] = json!("DTCS->Tone");
    j["dtcs"] = json!(654);
    m.push(("X-DT", x, j));

    let mut x = c(146.0, "FM");
    x.tone_mode = Some("Cross".into());
    x.cross_mode = "Tone->DTCS".into();
    x.ctcss_uplink = Some(123.0);
    x.dcs_rx_code = Some("025".into());
    let mut j = mem(146_000_000, "FM");
    j["tmode"] = json!("Cross");
    j["cross_mode"] = json!("Tone->DTCS");
    j["rtone"] = json!(123.0);
    j["dtcs"] = json!(25);
    m.push(("X-TD", x, j));

    let mut x = c(147.0, "FM");
    x.tone_mode = Some("Cross".into());
    x.cross_mode = "DTCS->".into();
    x.dcs_code = Some("023".into());
    let mut j = mem(147_000_000, "FM");
    j["tmode"] = json!("Cross");
    j["cross_mode"] = json!("DTCS->");
    j["dtcs"] = json!(23);
    m.push(("X-D", x, j));

    let mut x = c(446.0, "FM");
    x.tx_freq = Some(146.0);
    x.duplex = Some("split".into());
    let mut j = mem(446_000_000, "FM");
    j["duplex"] = json!("split");
    j["offset"] = json!(146_000_000);
    m.push(("SPLIT", x, j));

    let mut x = c(162.55, "FM");
    x.duplex = Some("off".into());
    let mut j = mem(162_550_000, "FM");
    j["duplex"] = json!("off");
    m.push(("WX1", x, j));

    let mut j = mem(121_500_000, "AM");
    j["tuning_step"] = json!(5.0);
    m.push(("AIR", c(121.5, "AM"), j));

    // 12.5 kHz frequencies: the 0x40 flag alone, and with 0x80.
    let mut j = mem(145_412_500, "FM");
    j["tuning_step"] = json!(12.5);
    m.push(("12K5", c(145.4125, "FM"), j));
    let mut j = mem(462_562_500, "NFM");
    j["tuning_step"] = json!(12.5);
    m.push(("12K5HI", c(462.5625, "NFM"), j));
    m.push(("5K", c(146.555, "FM"), mem(146_555_000, "FM")));
    m.push(("UHF EDGE", c(519.995, "FM"), mem(519_995_000, "FM")));
    m.push(("/-+=?@", c(851.0125, "NFM"), {
        let mut j = mem(851_012_500, "NFM");
        j["tuning_step"] = json!(12.5);
        j
    }));
    // The top edge, 999.990 MHz (the manual's): CHIRP's own range check calls
    // it out of range (an exclusive bound) but writes it; FT-60 Commander shows it.
    m.push(("", c(999.99, "FM"), mem(999_990_000, "FM")));
    m
}

#[test]
#[ignore = "writes the oracle's inputs; set FT60_OUT"]
fn write_oracle_inputs() {
    let out = std::path::PathBuf::from(std::env::var("FT60_OUT").expect("set FT60_OUT"));
    let d = out.join("ft60");
    std::fs::create_dir_all(&d).unwrap();
    let anchor = img("chirp-ft60.img");
    std::fs::write(d.join("anchor.bin"), &anchor).unwrap();

    // 1. Our decode of the anchor.
    let mut ours = Vec::new();
    for slot in 0..CHANNEL_COUNT {
        let m = read_record(&anchor, slot);
        if !is_used(&m) {
            continue;
        }
        let ch = decode_channel(&m);
        let freq = (ch.rx_freq * 1e6).round() as u64;
        let (duplex, offset) = match ch.duplex.as_deref() {
            Some("+") | Some("-") => (ch.duplex.clone().unwrap(), (ch.offset.unwrap() * 1e6).round() as u64),
            Some("split") => ("split".into(), (ch.tx_freq.unwrap() * 1e6).round() as u64),
            Some("off") => ("off".into(), 0),
            _ => (String::new(), 0),
        };
        let skip_text = ["", "S", "P", "?"][skip(&anchor, slot) as usize];
        ours.push(json!({
            "number": slot + 1, "freq": freq, "duplex": duplex, "offset": offset,
            "mode": ch.mode, "tmode": ch.tone_mode.as_deref().map(|t| if t == "off" { "" } else { t }),
            "cross_mode": ch.cross_mode, "power": power_text(&m),
            "name": name_text(&read_name_entry(&anchor, slot)),
            "skip": skip_text,
            "rtone": ch.ctcss_uplink.or(ch.ctcss_downlink),
            "dtcs": ch.dcs_code.as_deref().or(ch.dcs_rx_code.as_deref()).map(|s| s.parse::<u32>().unwrap()),
        }));
    }
    std::fs::write(d.join("anchor.json"), serde_json::to_string_pretty(&ours).unwrap()).unwrap();

    // 2. The matrix on the emptied base.
    let mut base = anchor.clone();
    for slot in 1..CHANNEL_COUNT {
        clear_slot(&mut base, slot);
    }
    fix_checksum(&mut base);
    std::fs::write(d.join("base.bin"), &base).unwrap();
    let first = decode_channel(&read_record(&anchor, 0));
    let mut slots = vec![SlotChannel { slot: 0, name: name_text(&read_name_entry(&anchor, 0)), channel: first }];
    let mut rows = Vec::new();
    for (i, (name, ch, mut j)) in matrix().into_iter().enumerate() {
        let slot = 10 + i * 37;
        j["number"] = json!(slot + 1);
        j["name"] = json!(name);
        rows.push(j);
        slots.push(SlotChannel { slot, name: name.to_string(), channel: ch });
    }
    let banks = vec![
        SlotBank { name: "A".into(), slots: vec![slots[1].slot, slots[2].slot] },
        SlotBank { name: "B".into(), slots: vec![slots[2].slot, slots[3].slot, 0] },
    ];
    let bank_json: Vec<Vec<usize>> = banks.iter().map(|b| b.slots.iter().map(|s| s + 1).collect()).collect();
    let model = crate::seed::test_model("FT-60");
    let built = program::build_image(&model, &slots, &banks, &base).unwrap();
    std::fs::write(d.join("ours.bin"), &built.image).unwrap();
    std::fs::write(
        d.join("matrix.json"),
        serde_json::to_string_pretty(&json!({"memories": rows, "banks": bank_json})).unwrap(),
    )
    .unwrap();

    // 3. Every setting, to a value the anchor does not hold.
    let had = decode_settings(&anchor, schema()).unwrap();
    let mut want = serde_json::Map::new();
    let mut chirp = serde_json::Map::new();
    for sf in parse_schema(schema()).unwrap() {
        let chirp_key = if sf.key == "beep" { "beep_key".to_string() } else { sf.key.clone() };
        let cur = &had[&sf.key];
        let (v, cv) = match sf.ty.as_str() {
            "boolean" => {
                let b = !cur.as_bool().unwrap_or(false);
                (json!(b), json!({"index": usize::from(b)}))
            }
            "text" => {
                let n: usize = sf.key.trim_start_matches("dtmf_").parse().unwrap();
                let s = ["0123456789ABCD*#", "911", "*73#", "A", "BCD", "1", "22", "333", "4444"][n];
                (json!(s), json!({"text": s}))
            }
            _ => {
                // I.NET stored 0 (the anchor's) is blank here and "MEM" in
                // CHIRP (its index -1), so MEM is no change to CHIRP and it
                // would not write it: COD is.
                let i = (0..sf.options.len())
                    .rev()
                    .find(|&i| cur.as_str() != Some(sf.options[i].as_str()) && !(sf.key == "inet" && i == 2))
                    .unwrap();
                (json!(sf.options[i]), json!({"index": i}))
            }
        };
        want.insert(sf.key.clone(), v);
        chirp.insert(chirp_key, cv);
    }
    let mut image = anchor.clone();
    let (n, notes) = apply_settings(&mut image, schema(), &Value::Object(want)).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    fix_checksum(&mut image);
    std::fs::write(d.join("settings_ours.bin"), &image).unwrap();
    std::fs::write(d.join("settings.json"), serde_json::to_string_pretty(&chirp).unwrap()).unwrap();
    println!("FT-60 oracle: {} anchor memories, {} matrix rows, {n} settings", ours.len(), slots.len() - 1);
}
