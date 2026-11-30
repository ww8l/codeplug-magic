//! THROWAWAY (#44): the CHIRP oracle for the memory encoder. Writes our image of
//! a channel matrix plus the same matrix described in CHIRP's terms; the
//! companion `scratchpad/quansheng_uvk5/chirp_oracle.py` encodes that matrix
//! with CHIRP's own `uvk5.py` onto the same base and diffs. Proves the PORT
//! matches CHIRP — not that CHIRP's map is right; the radio settles that.
//!
//! ```sh
//! K5_BASE=…/capture-c.bin K5_OUT=../scratchpad/quansheng_uvk5/oracle \
//!   cargo test --lib quansheng_uvk5::oracle -- --ignored --nocapture
//! python3.12 -I ../scratchpad/quansheng_uvk5/chirp_oracle.py ../scratchpad/quansheng_uvk5/oracle
//! ```

use serde_json::json;

use super::memory::patch_image;
use crate::commands::export::SlotChannel;
use crate::models::{Channel, RadioModel};

pub(crate) fn ch(rx: f64) -> Channel {
    Channel {
        rx_freq: rx,
        mode: Some("FM".into()),
        tone_mode: Some("off".into()),
        dcs_polarity: "NN".into(),
        cross_mode: String::new(),
        ..Default::default()
    }
}

/// (our channel, its name, CHIRP's description of the same memory)
pub(crate) fn matrix() -> Vec<(Channel, &'static str, serde_json::Value)> {
    let mut v = Vec::new();
    let base = |f: f64| {
        json!({"freq": (f * 1e6).round() as u64, "duplex": "", "offset": 0,
        "tmode": "", "rtone": 88.5, "ctone": 88.5, "dtcs": 23, "rx_dtcs": 23,
        "dtcs_polarity": "NN", "cross_mode": "Tone->Tone", "mode": "FM", "power": "High"})
    };
    let with = |mut b: serde_json::Value, extra: serde_json::Value| {
        for (k, x) in extra.as_object().unwrap() {
            b[k] = x.clone();
        }
        b
    };

    v.push((ch(146.52), "SIMPLEX", base(146.52)));
    v.push((ch(52.525), "SIX", base(52.525)));
    v.push((ch(223.5), "220", base(223.5)));
    v.push((ch(446.0), "PMR", base(446.0)));
    v.push((ch(599.99), "TOP", base(599.99)));

    let mut c = ch(147.18);
    c.tx_freq = Some(147.78);
    c.tone_mode = Some("Tone".into());
    c.ctcss_uplink = Some(100.0);
    v.push((
        c,
        "RPT PLUS",
        with(
            base(147.18),
            json!({"duplex": "+", "offset": 600_000, "tmode": "Tone", "rtone": 100.0}),
        ),
    ));

    let mut c = ch(444.1);
    c.tx_freq = Some(449.1);
    c.tone_mode = Some("TSQL".into());
    c.ctcss_downlink = Some(131.8);
    v.push((
        c,
        "UHF TSQL",
        with(
            base(444.1),
            json!({"duplex": "+", "offset": 5_000_000, "tmode": "TSQL", "ctone": 131.8}),
        ),
    ));

    let mut c = ch(146.94);
    c.tx_freq = Some(146.34);
    c.tone_mode = Some("DTCS".into());
    c.dcs_code = Some("023".into());
    c.dcs_polarity = "RN".into();
    let d = json!({"duplex": "-", "offset": 600_000, "tmode": "DTCS", "dtcs": 23,
                   "dtcs_polarity": "RN"});
    v.push((c, "DCS MINUS", with(base(146.94), d)));

    for (cm, extra) in [
        ("Tone->DTCS", json!({"rtone": 67.0, "rx_dtcs": 754})),
        ("DTCS->Tone", json!({"dtcs": 411, "ctone": 254.1})),
        ("->Tone", json!({"ctone": 77.0})),
        ("DTCS->", json!({"dtcs": 65})),
        ("Tone->Tone", json!({"rtone": 123.0, "ctone": 151.4})),
    ] {
        let mut c = ch(145.33);
        c.tone_mode = Some("Cross".into());
        c.cross_mode = cm.into();
        let e = extra.as_object().unwrap();
        c.ctcss_uplink = e.get("rtone").and_then(|x| x.as_f64());
        c.ctcss_downlink = e.get("ctone").and_then(|x| x.as_f64());
        c.dcs_code = e.get("dtcs").map(|x| format!("{:03}", x.as_u64().unwrap()));
        c.dcs_rx_code = e
            .get("rx_dtcs")
            .map(|x| format!("{:03}", x.as_u64().unwrap()));
        let mut d = with(base(145.33), json!({"tmode": "Cross", "cross_mode": cm}));
        d = with(d, extra);
        v.push((c, "CROSS", d));
    }

    for (m, p) in [
        ("NFM", "Low"),
        ("AM", "Med"),
        ("FM", "Med"),
        ("NFM", "High"),
    ] {
        let mut c = ch(if m == "AM" { 121.5 } else { 462.5625 });
        c.mode = Some(m.into());
        c.power = Some(p.into());
        let f = c.rx_freq;
        v.push((c, "MODEPWR", with(base(f), json!({"mode": m, "power": p}))));
    }

    v.push((ch(146.52), "", base(146.52)));
    v.push((ch(146.52), "lower case", base(146.52)));
    v
}

#[test]
#[ignore]
fn oracle() {
    let base = std::fs::read(std::env::var("K5_BASE").expect("set K5_BASE")).unwrap();
    let out = std::path::PathBuf::from(std::env::var("K5_OUT").expect("set K5_OUT"));
    std::fs::create_dir_all(&out).unwrap();

    let m = matrix();
    let slots: Vec<SlotChannel> = m
        .iter()
        .enumerate()
        .map(|(i, (c, n, _))| SlotChannel {
            slot: i,
            name: n.to_string(),
            channel: c.clone(),
        })
        .collect();
    let mut img = base.clone();
    // Default model: no TX bands, so channel_fit never says receive-only here;
    // the receive-only form has its own unit test.
    patch_image(&mut img, &slots, &RadioModel::default()).unwrap();

    let chirp: Vec<_> = m
        .iter()
        .enumerate()
        .map(|(i, (_, n, d))| {
            let mut d = d.clone();
            d["number"] = json!(i + 1);
            d["name"] = json!(n);
            d
        })
        .collect();
    std::fs::write(out.join("ours.bin"), &img).unwrap();
    std::fs::write(out.join("base.bin"), &base).unwrap();
    std::fs::write(
        out.join("matrix.json"),
        serde_json::to_string_pretty(&chirp).unwrap(),
    )
    .unwrap();
    println!("{} memories -> {}", chirp.len(), out.display());
}
