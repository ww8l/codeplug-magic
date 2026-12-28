//! The CHIRP and ADMS-10 oracles for the FT-70D (#168).
//!
//! On CHIRP's radio-written `Yaesu_FT-70D.img`, its header made a USA radio's,
//! this writes, in FT70_OUT:
//!
//! 1. `base.bin` (the anchor), `matrix.json` and `ours.bin`: our program of a
//!    channel matrix and two banks onto it. CHIRP sets the same memories and
//!    bank mappings on the same base; `chirp_oracle.py` compares every byte,
//!    allowing only the differences it lists by name;
//! 2. `settings.json` and `settings_ours.bin`: every form field set to a value
//!    the anchor does not hold. CHIRP sets the ones it has, and ADMS-10 is
//!    asked what it reads for the rest;
//! 3. `sweep.json` and `sweep/NN.bin`: the settings again, each field through
//!    all its options, one image per option index, for ADMS-10 to name.
//!
//! 4. `wide_N.json` and `wide_N.bin`: full radios, 900 memories in 24 banks
//!    ([`wide`]), which both compare like the matrix.
//!
//! `scripts/yaesu_ft70d/chirp_oracle.py` does CHIRP's half and
//! `scripts/yaesu_ft70d/adms10_oracle.ps1` ADMS-10's.
//!
//! ```sh
//! FT70_OUT=/tmp/ft70 cargo test --lib yaesu_ft70d::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/yaesu_ft70d/chirp_oracle.py /tmp/ft70
//! ```

use std::collections::HashMap;

use serde_json::{json, Value};

use super::layout::{fix_checksums, CHANNEL_COUNT};
use super::memory::{decode_channel, name_text, power_text, read_record, Choices};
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
           "dtcs": 23, "cross_mode": "Tone->Tone", "power": "High", "pol": "NN", "tuning_step": 5.0, "options": {}})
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
    m.push(("EDGE", c(579.99, "FM"), mem(579_990_000, "FM")));
    m.push(("/-+=<@", c(462.0625, "NFM"), {
        let mut j = mem(462_062_500, "NFM");
        j["tuning_step"] = json!(12.5);
        j
    }));
    let mut j = mem(446_006_250, "NFM");
    j["tuning_step"] = json!(6.25);
    m.push(("PMR1", c(446.00625, "NFM"), j));
    for (name, rx, khz) in [("AIR833", 118.00833, 118_008_333u64), ("AIR167", 126.51667, 126_516_667)] {
        let mut j = mem(khz, "AM");
        j["tuning_step"] = json!(8.33);
        m.push((name, c(rx, "AM"), j));
    }
    // A split whose transmit frequency is off the 5 kHz grid too.
    let mut x = c(146.0, "FM");
    x.tx_freq = Some(446.0125);
    x.duplex = Some("split".into());
    let mut j = mem(146_000_000, "FM");
    j["duplex"] = json!("split");
    j["offset"] = json!(446_012_500);
    m.push(("SPL125", x, j));
    for (name, mode) in [("DN", "YSF"), ("VW", "YSF-VW")] {
        let mut x = c(443.125, mode);
        x.tx_freq = Some(448.125);
        let mut j = mem(443_125_000, mode);
        j["duplex"] = json!("+");
        j["offset"] = json!(5_000_000);
        m.push((name, x, j));
    }
    for pol in ["NR", "RN", "RR"] {
        let mut x = c(147.5, "FM");
        x.tone_mode = Some("DTCS".into());
        x.dcs_code = Some("311".into());
        x.dcs_polarity = pol.into();
        let mut j = mem(147_500_000, "FM");
        j["tmode"] = json!("DTCS");
        j["dtcs"] = json!(311);
        j["pol"] = json!(pol);
        m.push((pol, x, j));
    }
    // Every memory option, and AMS in each mode it can sit in.
    for (name, mode) in [("AMSFM", "FM"), ("AMSAM", "AM"), ("AMSDN", "YSF"), ("AMSVW", "YSF-VW")] {
        let mut j = mem(145_500_000, mode);
        j["options"] = json!({"ams": "on"});
        m.push((name, c(145.5, mode), j));
    }
    let mut j = mem(145_550_000, "FM");
    j["options"] = json!({"display": "frequency", "att": "on", "rf_squelch": "s7", "bell": "on", "clock_shift": "on"});
    m.push(("OPTS", c(145.55, "FM"), j));
    m
}

/// A full radio: channels for memories 2-900, every dimension of the record on
/// a cycle of its own length, so that each of the 50 tones, 104 codes, 4
/// polarities, steps, shifts, modes, powers, options and name characters is
/// met with each of the others somewhere in [`WIDE`] images.
fn wide(round: usize) -> Vec<(String, Channel, Value)> {
    const BANDS: [(u64, u64); 6] = [(108_000, 137_000), (137_000, 144_000), (144_000, 148_000), (174_000, 222_000), (430_000, 450_000), (450_000, 580_000)];
    let names: Vec<u8> = super::memory::NAME_CHARS.iter().copied().filter(|&b| b != b' ').collect();
    (1..CHANNEL_COUNT)
        .map(|i| {
            let k = i + round * 911;
            let (lo, hi) = BANDS[k % 6];
            let at = lo + (k as u64 * 7919) % (hi - lo - 100);
            // The raster, and the frequency on it.
            let (step, hz) = match k % 5 {
                // The air band's channels are 25 and 8.33 kHz; CHIRP reads no other.
                0 | 1 if hi == 137_000 => (5.0, at / 25 * 25_000),
                2..=4 if hi == 137_000 => (8.33, at / 25 * 25_000 + if k.is_multiple_of(2) { 8333 } else { 16_667 }),
                0 => (5.0, at / 5 * 5000),
                1 => (12.5, at / 25 * 25_000 + 12_500),
                2 => (6.25, at / 25 * 25_000 + 6250),
                3 => (6.25, at / 25 * 25_000 + 18_750),
                _ => (5.0, at / 10 * 10_000),
            };
            let mode = if hi == 137_000 { "AM" } else { ["FM", "NFM", "YSF", "YSF-VW", "AM", "FM", "NFM"][k / 6 % 7] };
            // C4FM and AMS are on the 144 and 430 MHz bands only.
            let digital = super::memory::has_digital(hz);
            let mode = if mode.starts_with("YSF") && !digital { "FM" } else { mode };
            let mut x = c(hz as f64 / 1e6, mode);
            let mut j = mem(hz, mode);
            j["tuning_step"] = json!(step);
            // Shift: none, either way, either way off the 50 kHz grid's end, split.
            let shift = [50_000, 600_000, 1_600_000, 5_000_000, 7_600_000, 9_450_000, 45_000_000, 99_950_000][k / 5 % 8];
            match k / 3 % 5 {
                1 => {
                    x.tx_freq = Some((hz + shift) as f64 / 1e6);
                    (j["duplex"], j["offset"]) = (json!("+"), json!(shift));
                }
                2 => {
                    x.tx_freq = Some((hz - shift) as f64 / 1e6);
                    (j["duplex"], j["offset"]) = (json!("-"), json!(shift));
                }
                3 => {
                    let tx = 430_000_000 + (k as u64 * 35_000) % 20_000_000;
                    x.tx_freq = Some(tx as f64 / 1e6);
                    x.duplex = Some("split".into());
                    (j["duplex"], j["offset"]) = (json!("split"), json!(tx));
                }
                _ => {}
            }
            let tone = f64::from(crate::radios::yaesu_ft60::memory::TONES_DHZ[k % 50]) / 10.0;
            let code = crate::radios::yaesu_ft60::memory::DTCS_CODES[k % 104];
            let pol = ["NN", "NR", "RN", "RR"][(k / 13 + k / 104) % 4];
            let dcs = Some(format!("{code:03}"));
            let kind = k % 7;
            if (3..7).contains(&kind) {
                x.dcs_polarity = pol.into();
                (j["dtcs"], j["pol"]) = (json!(code), json!(pol));
            }
            if [1, 2, 5, 6].contains(&kind) {
                j["rtone"] = json!(tone);
            }
            let (tmode, cross) = [
                ("", ""), ("Tone", ""), ("TSQL", ""), ("DTCS", ""), ("Cross", "DTCS->"), ("Cross", "Tone->DTCS"),
                ("Cross", "DTCS->Tone"),
            ][kind];
            j["tmode"] = json!(tmode);
            x.tone_mode = (!tmode.is_empty()).then(|| tmode.into());
            if !cross.is_empty() {
                x.cross_mode = cross.into();
                j["cross_mode"] = json!(cross);
            }
            match kind {
                1 => x.ctcss_uplink = Some(tone),
                2 => (x.ctcss_uplink, x.ctcss_downlink) = (Some(tone), Some(tone)),
                3 | 4 => x.dcs_code = dcs,
                5 => (x.ctcss_uplink, x.dcs_rx_code) = (Some(tone), dcs),
                6 => (x.dcs_code, x.ctcss_downlink) = (dcs, Some(tone)),
                _ => {}
            }
            let power = ["High", "Mid", "Low"][k / 7 % 3];
            x.power = Some(power.into());
            j["power"] = json!(power);
            let mut o = serde_json::Map::new();
            for (n, key, on) in [(2, "ams", "on"), (3, "att", "on"), (5, "bell", "on"), (7, "clock_shift", "on"), (11, "display", "frequency")] {
                if (k / 11).is_multiple_of(n) && (key != "ams" || digital) {
                    o.insert(key.into(), json!(on));
                }
            }
            if !k.is_multiple_of(10) {
                o.insert("rf_squelch".into(), json!(format!("s{}", k % 10)));
            }
            j["options"] = Value::Object(o);
            let name: String = (0..1 + k % 6).map(|n| names[(k * 5 + n * 17) % names.len()] as char).collect();
            (name, x, j)
        })
        .collect()
}

/// How many [`wide`] images.
const WIDE: usize = 4;

/// A value for `sf` the image does not hold.
fn other_value(sf: &settings::SchemaField, cur: &Value) -> Value {
    match (sf.ty.as_str(), sf.key.as_str()) {
        ("boolean", _) => json!(!cur.as_bool().unwrap_or(false)),
        ("text", "mycall") => json!("N0CALL/P-1"),
        ("text", "opn_text") => json!("HI-70D"),
        ("text", "pswdwt") => json!("4096"),
        ("text", key) => {
            let n: usize = key.trim_start_matches("dtmf_").parse().unwrap();
            json!(["0123456789ABCD*#", "911", "*73#", "A", "BCD-1", "1", "22", "333", "4444", "55555"][n])
        }
        // Two pager numbers may not agree, so each gets its own.
        ("select", "pag_cdr2" | "pag_cdt2") => json!("12"),
        _ => json!(sf.options.iter().rev().find(|o| cur.as_str() != Some(o)).unwrap()),
    }
}

#[test]
#[ignore = "writes the oracles' inputs; set FT70_OUT"]
fn write_oracle_inputs() {
    let d = std::path::PathBuf::from(std::env::var("FT70_OUT").expect("set FT70_OUT"));
    std::fs::create_dir_all(d.join("sweep")).unwrap();
    // The anchor is an export radio's; stamped as a USA one, so that the weather
    // alert is written and read too.
    let mut anchor = img();
    (anchor[5], anchor[7]) = (0, 1);
    fix_checksums(&mut anchor);
    std::fs::write(d.join("base.bin"), &anchor).unwrap();

    // 1. The matrix.
    let first = read_record(&anchor, 0);
    let mut slots = vec![SlotChannel { slot: 0, name: name_text(&first), channel: decode_channel(&first) }];
    let mut rows = Vec::new();
    let mut options: HashMap<i64, Choices> = HashMap::new();
    for (i, (name, mut ch, mut j)) in matrix().into_iter().enumerate() {
        let slot = 10 + i * 25;
        assert!(slot < CHANNEL_COUNT);
        ch.id = i as i64 + 100;
        options.insert(ch.id, serde_json::from_value(j["options"].clone()).unwrap());
        j["number"] = json!(slot + 1);
        j["name"] = json!(name);
        rows.push(j);
        slots.push(SlotChannel { slot, name: name.to_string(), channel: ch });
    }
    let banks = [
        SlotBank { name: "LOCAL".into(), slots: vec![slots[1].slot, slots[2].slot] },
        SlotBank { name: "SEC@ND".into(), slots: vec![slots[4].slot, slots[3].slot, 0] },
    ];
    let model = crate::seed::test_model("FT-70D");
    let built = program::build_image(&model, &slots, &banks, &anchor, &options).unwrap();
    std::fs::write(d.join("ours.bin"), &built.image).unwrap();
    let bank_json: Vec<Value> = banks
        .iter()
        .map(|b| json!({"name": b.name, "members": b.slots.iter().map(|s| s + 1).collect::<Vec<_>>()}))
        .collect();
    let decoded: Vec<Value> = slots
        .iter()
        .map(|sc| {
            let m = read_record(&built.image, sc.slot);
            json!({"number": sc.slot + 1, "channel": decode_channel(&m), "power": power_text(&m), "name": name_text(&m)})
        })
        .collect();
    std::fs::write(
        d.join("matrix.json"),
        serde_json::to_string_pretty(&json!({"memories": rows, "banks": bank_json, "decoded": decoded})).unwrap(),
    )
    .unwrap();

    // 1b. Full radios: 900 memories, four full banks and the rest shared out.
    for round in 0..WIDE {
        let mut slots = vec![SlotChannel { slot: 0, name: name_text(&first), channel: decode_channel(&first) }];
        let mut rows = Vec::new();
        let mut options: HashMap<i64, Choices> = HashMap::new();
        for (i, (name, mut ch, mut j)) in wide(round).into_iter().enumerate() {
            ch.id = i as i64 + 1000;
            options.insert(ch.id, serde_json::from_value(j["options"].clone()).unwrap());
            j["number"] = json!(i + 2);
            j["name"] = json!(name);
            rows.push(j);
            slots.push(SlotChannel { slot: i + 1, name, channel: ch });
        }
        let mut next = 0;
        let banks: Vec<SlotBank> = (0..24)
            .map(|b| {
                let n = if b < 4 { 100 } else { 25 };
                next += n;
                SlotBank { name: format!("WD{round}-{b:02}"), slots: (next - n..next).collect() }
            })
            .collect();
        let built = program::build_image(&model, &slots, &banks, &anchor, &options).unwrap();
        assert_eq!(built.banks_written, 24);
        std::fs::write(d.join(format!("wide_{round}.bin")), &built.image).unwrap();
        let banks: Vec<Value> = banks
            .iter()
            .map(|b| json!({"name": b.name, "members": b.slots.iter().map(|s| s + 1).collect::<Vec<_>>()}))
            .collect();
        std::fs::write(d.join(format!("wide_{round}.json")), json!({"memories": rows, "banks": banks}).to_string()).unwrap();
        // And what we read back is what was asked.
        for sc in &slots[1..] {
            let got = decode_channel(&read_record(&built.image, sc.slot));
            assert!((got.rx_freq - sc.channel.rx_freq).abs() < 1e-6, "{} {}", sc.slot, got.rx_freq);
            assert_eq!(got.mode, sc.channel.mode, "{}", sc.slot);
        }
    }

    // 2. Every setting, to a value the anchor does not hold.
    let fields: Vec<_> = parse_schema(schema()).unwrap().into_iter().filter(|sf| sf.ty != "section").collect();
    let had = decode_settings(&anchor, schema()).unwrap();
    let want: serde_json::Map<String, Value> =
        fields.iter().map(|sf| (sf.key.clone(), other_value(sf, &had[&sf.key]))).collect();
    let mut image = anchor.clone();
    let (n, notes) = apply_settings(&mut image, schema(), &Value::Object(want.clone())).unwrap();
    assert!(notes.is_empty(), "{notes:?}");
    fix_checksums(&mut image);
    std::fs::write(d.join("settings_ours.bin"), &image).unwrap();
    std::fs::write(d.join("settings.json"), serde_json::to_string_pretty(&want).unwrap()).unwrap();

    // 3. Each select through all its options.
    let most = fields.iter().map(|sf| sf.options.len()).max().unwrap();
    let mut sweep = Vec::new();
    for i in 0..most {
        let mut want = serde_json::Map::new();
        for sf in &fields {
            if sf.ty == "boolean" {
                want.insert(sf.key.clone(), json!(i % 2 == 1));
            } else if let Some(o) = sf.options.get((i + usize::from(sf.key.ends_with("r2") || sf.key.ends_with("t2"))) % sf.options.len().max(1)) {
                want.insert(sf.key.clone(), json!(o));
            }
        }
        want.remove("passwd");
        let mut image = anchor.clone();
        let (_, notes) = apply_settings(&mut image, schema(), &Value::Object(want.clone())).unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        fix_checksums(&mut image);
        std::fs::write(d.join(format!("sweep/{i:02}.bin")), &image).unwrap();
        sweep.push(want);
    }
    std::fs::write(d.join("sweep.json"), serde_json::to_string(&sweep).unwrap()).unwrap();
    println!("FT-70D oracle: {} matrix rows, {n} settings, {most} sweep images", rows.len());
}
