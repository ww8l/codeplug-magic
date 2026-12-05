//! The CHIRP oracle for the FT5D's siblings (#168), with the FT5D as control.
//!
//! For each model, on CHIRP's radio-authored test image for it, turned into the
//! card file that radio writes: our export of a fixed channel matrix in two
//! banks, and our settings pass that sets every field in the model's schema to
//! a value the base does not hold. `scripts/yaesu_ft_family/chirp_oracle.py`
//! reads both back through CHIRP's `ft1d.py` / `ft2d.py` — memories, banks and
//! settings by value — has CHIRP apply the same settings to the same base and
//! diffs the whole image, and compares our settings decode of the base with
//! CHIRP's. It proves the PORT matches CHIRP — not that CHIRP's map is right
//! for any of these radios; only a radio can say that. The FT5D runs as the
//! control: its writer is hardware-verified, so a difference it shares with
//! the siblings is a CHIRP-vs-radio difference, not a porting one.
//!
//! ```sh
//! CHIRP_SRC=… YAESU_FT_OUT=/tmp/yaesu-ft-oracle \
//!   cargo test --lib yaesu_ft5d::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/yaesu_ft_family/chirp_oracle.py /tmp/yaesu-ft-oracle
//! ```

use serde_json::{json, Map, Value};

use crate::commands::export::{CodeplugGroup, ExpandedChannel};
use crate::models::Channel;

use super::sd_image::{
    body_of, patch_backup_v, patch_settings_v, test_file_from_body, Container, Variant, FT5D,
};
use super::settings::{decode_settings_v, fields_v, SK};

fn text_fields(v: &Variant) -> Value {
    let mut m = Map::new();
    for f in fields_v(v) {
        if let SK::Text { len } = f.kind {
            m.insert(f.key.to_string(), json!([f.byte, len]));
        }
    }
    Value::Object(m)
}

/// The clone image's ident header, which the card file does not carry.
const HEADER: usize = 10;
const BODY_LEN: usize = 130496;

/// (seed model, variant, CHIRP class, CHIRP test image)
fn models() -> Vec<(&'static str, &'static Variant, &'static str, &'static str)> {
    vec![
        ("FT-1D", &crate::radios::yaesu_ft1d::VARIANT, "FT1Radio", "Yaesu_FT-1D_R.img"),
        ("FT2D", &crate::radios::yaesu_ft2d::VARIANT, "FT2D", "Yaesu_FT2D_R.img"),
        ("FT3D", &crate::radios::yaesu_ft3d::VARIANT, "FT3D", "Yaesu_FT3D_R.img"),
        ("FT5D", &FT5D, "FT5D", "Yaesu_FT5D_R.img"),
    ]
}

/// One matrix row: our channel, and what CHIRP's `get_memory` should then say.
struct Row {
    ch: Channel,
    want: Value,
}

fn c(id: i64, name: &str, rx: f64) -> Channel {
    Channel {
        id,
        name_short: Some(name.into()),
        rx_freq: rx,
        mode: Some("FM".into()),
        dcs_polarity: "NN".into(),
        cross_mode: "Tone->Tone".into(),
        source: "oracle".into(),
        ..Default::default()
    }
}

/// `tx` in Hz, or None for simplex; `tmode`/`tone`/`dtcs` CHIRP's terms. One
/// argument per column of the matrix, so each row reads as a table line.
#[allow(clippy::too_many_arguments)]
fn want(name: &str, rx: f64, tx: Option<f64>, tmode: &str, tone: f64, dtcs: u16, mode: &str, power: &str) -> Value {
    json!({"name": name, "freq": (rx * 1e6).round() as u64,
           "tx": tx.map(|t| (t * 1e6).round() as u64),
           "tmode": tmode, "tone": tone, "dtcs": dtcs, "mode": mode, "power": power})
}

fn matrix() -> Vec<Row> {
    let mut m = Vec::new();
    let mut push = |ch: Channel, w: Value| m.push(Row { ch, want: w });

    push(c(1, "Simplex", 146.52), want("Simplex", 146.52, None, "", 88.5, 23, "FM", "Hi"));

    let mut x = c(2, "RPT minus", 146.94);
    x.tx_freq = Some(146.34);
    x.tone_mode = Some("Tone".into());
    x.ctcss_uplink = Some(100.0);
    push(x, want("RPT minus", 146.94, Some(146.34), "Tone", 100.0, 23, "FM", "Hi"));

    let mut x = c(3, "TSQL low", 147.3);
    x.tx_freq = Some(147.9);
    x.tone_mode = Some("TSQL".into());
    x.ctcss_downlink = Some(103.5);
    x.power = Some("Low".into());
    push(x, want("TSQL low", 147.3, Some(147.9), "TSQL", 103.5, 23, "FM", "L1"));

    let mut x = c(4, "DCS 754", 444.0);
    x.tx_freq = Some(449.0);
    x.tone_mode = Some("DTCS".into());
    x.dcs_code = Some("754".into());
    x.power = Some("Med".into());
    push(x, want("DCS 754", 444.0, Some(449.0), "DTCS", 88.5, 754, "FM", "L3"));

    let mut x = c(5, "C4FM DN", 145.375);
    x.tx_freq = Some(144.775);
    x.mode = Some("YSF".into());
    push(x, want("C4FM DN", 145.375, Some(144.775), "", 88.5, 23, "DN", "Hi"));

    let mut x = c(6, "AIR", 121.5);
    x.mode = Some("AM".into());
    push(x, want("AIR", 121.5, None, "", 88.5, 23, "AM", "Hi"));

    push(c(7, "WX1", 162.55), want("WX1", 162.55, None, "", 88.5, 23, "FM", "Hi"));
    push(c(8, "GMRS 12.5k", 462.5625), want("GMRS 12.5k", 462.5625, None, "", 88.5, 23, "FM", "Hi"));
    push(c(9, "220 rx", 223.5), want("220 rx", 223.5, None, "", 88.5, 23, "FM", "Hi"));
    push(c(10, "Sixteen chars ok", 440.0), want("Sixteen chars ok", 440.0, None, "", 88.5, 23, "FM", "Hi"));
    push(c(11, "UHF 900", 950.0), want("UHF 900", 950.0, None, "", 88.5, 23, "FM", "Hi"));
    push(c(12, "HF 10m", 29.6), want("HF 10m", 29.6, None, "", 88.5, 23, "FM", "Hi"));
    m
}

/// A value for every schema field that the base does not already hold, so
/// every field the settings pass claims to write has to land.
fn settings_for(schema: &str, decoded: &Value) -> Value {
    let fields: Value = serde_json::from_str(schema).unwrap();
    let mut out = Map::new();
    for f in fields.as_array().unwrap() {
        let key = f["key"].as_str().unwrap();
        let cur = decoded.get(key).cloned().unwrap_or(Value::Null);
        let val = match f["type"].as_str().unwrap() {
            "section" => continue,
            "boolean" => json!(!cur.as_bool().unwrap_or(false)),
            "select" => {
                let opts = f["options"].as_array().unwrap();
                if opts[1] != cur { opts[1].clone() } else { opts.last().unwrap().clone() }
            }
            "integer" => {
                let hi = f["max"].as_u64().unwrap_or(15);
                let now = cur.as_u64().unwrap_or(0);
                json!(if now == 1 { 2.min(hi) } else { 1 })
            }
            "text" => match key {
                "opening-message-message-padded-yaesu" => json!("Hello CPM 73"),
                "mycall-callsign" => json!("W1AW"),
                "aprs-my-callsign-callsign" => json!("K1ABC"),
                k => panic!("no oracle value for text field {k}"),
            },
            t => panic!("unexpected field type {t}"),
        };
        out.insert(key.to_string(), val);
    }
    Value::Object(out)
}

fn as_clone(raw: &[u8], body: &[u8]) -> Vec<u8> {
    let mut img = raw.to_vec();
    img[HEADER..HEADER + BODY_LEN].copy_from_slice(body);
    img
}

#[test]
#[ignore]
fn oracle() {
    let chirp = std::env::var("CHIRP_SRC").expect("set CHIRP_SRC");
    let out = std::path::PathBuf::from(std::env::var("YAESU_FT_OUT").expect("set YAESU_FT_OUT"));
    std::fs::create_dir_all(&out).unwrap();

    for (model, v, class, file) in models() {
        let raw = std::fs::read(std::path::Path::new(&chirp).join("tests/images").join(file)).unwrap();
        let base = test_file_from_body(v, &raw[HEADER..HEADER + BODY_LEN]);
        let seed = crate::seed::test_model(model);

        let rows = matrix();
        let ecs: Vec<ExpandedChannel> = rows
            .iter()
            .map(|r| ExpandedChannel {
                channel: r.ch.clone(),
                tg_label: None,
                timeslot: None,
                tg_number: None,
                tg_call_type: None,
                tg_inline: false,
            })
            .collect();
        let refs: Vec<&ExpandedChannel> = ecs.iter().collect();
        // Bank 1 "Repeaters" = rows 2-5, bank 2 "Listen" = rows 6-9.
        let groups = vec![
            CodeplugGroup {
                list_id: 1,
                list_name: "Repeaters".into(),
                channels: rows[1..5].iter().map(|r| r.ch.clone()).collect(),
            },
            CodeplugGroup {
                list_id: 2,
                list_name: "Listen".into(),
                channels: rows[5..9].iter().map(|r| r.ch.clone()).collect(),
            },
        ];
        let mem = patch_backup_v(v, &base, &refs, &groups, &seed, None).expect("patch");

        let schema = seed.non_channel_settings_schema.clone().unwrap();
        let decoded = decode_settings_v(v, &body_of(v, &base));
        let wanted = settings_for(&schema, &decoded);
        let (set, n) =
            patch_settings_v(v, &base, wanted.as_object().unwrap()).expect("settings patch");

        let dir = out.join(v.key);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("base.img"), as_clone(&raw, &body_of(v, &base))).unwrap();
        std::fs::write(dir.join("ours_mem.img"), as_clone(&raw, &body_of(v, &mem))).unwrap();
        std::fs::write(dir.join("ours_set.img"), as_clone(&raw, &body_of(v, &set))).unwrap();
        // The card files themselves, for the vendor programmers (ADMS) to open.
        std::fs::write(dir.join("base.dat"), &base).unwrap();
        std::fs::write(dir.join("ours_mem.dat"), &mem).unwrap();
        std::fs::write(dir.join("ours_set.dat"), &set).unwrap();
        let want: Vec<Value> = rows.iter().map(|r| r.want.clone()).collect();
        std::fs::write(
            dir.join("spec.json"),
            serde_json::to_string_pretty(&json!({
                "class": class,
                "charset": if v.key == "yaesu_ft1d" { "yaesu" } else { "ascii" },
                "matrix": want,
                "banks": [["Repeaters", [2, 3, 4, 5]], ["Listen", [6, 7, 8, 9]]],
                "settings": wanted,
                "decoded_base": decoded,
                "known_bytes": {"scan-settings-lcd-contrast": 0x04C9},
                // Where the text fields lie, so a pad-byte-only difference can
                // be told from a wrong character.
                "text_fields": text_fields(v),
                // The card checksum inside a linear body, which CHIRP's clone
                // image does not maintain.
                "checksum_in_body": matches!(v.container, Container::Linear).then_some(0x1FDBC),
            }))
            .unwrap(),
        )
        .unwrap();
        println!("{model:6} {} memories, {n} settings -> {}", rows.len(), dir.display());
    }
}
