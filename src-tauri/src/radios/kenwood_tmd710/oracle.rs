//! The CHIRP oracle for the TM-D710G and TM-V71 (#168).
//!
//! Writes, per model, the `ME`/`MN` lines this driver sends for a channel
//! matrix beside the same channels in CHIRP's terms; and for the TM-D710G,
//! whose CHIRP clone driver has a radio-written test image, our decode of that
//! image's settings and the image after every field was changed.
//! `scripts/kenwood_tmd710_family/chirp_oracle.py` does CHIRP's half. It proves
//! the port matches CHIRP, nothing about the radio.
//!
//! ```sh
//! KENWOOD_OUT=/tmp/kw KENWOOD_G_IMG=…/Kenwood_TM-D710G_CloneMode.img \
//!   cargo test --lib kenwood_tmd710::oracle -- --ignored --nocapture
//! CHIRP_SRC=… python3.12 -I ../scripts/kenwood_tmd710_family/chirp_oracle.py /tmp/kw
//! ```

use serde_json::{json, Map, Value};

use super::image_settings::{self as imgset, AK, W};
use super::settings::TK;
use super::{encode, Variant};
use crate::models::Channel;

/// CHIRP's file has the 16-bit part and then everything from 0x10000.
fn file_offset(addr: usize) -> usize {
    if addr >= 0x1_0000 { addr - 0x1_0000 + 0x7F00 } else { addr }
}

fn matrix() -> Vec<(Channel, Value)> {
    let base = |rx: f64, name: &str| {
        (
            Channel {
                rx_freq: rx,
                name_short: Some(name.into()),
                mode: Some("FM".into()),
                cross_mode: "Tone->Tone".into(),
                ..Default::default()
            },
            json!({"freq": (rx * 1e6).round() as u64, "name": name, "mode": "FM", "duplex": "",
                   "offset": 0, "tmode": "", "rtone": 88.5, "ctone": 88.5, "dtcs": 23, "step": 5.0}),
        )
    };
    let mut out = vec![base(146.52, "CALL")];
    for (mode, rx) in [("NFM", 446.0), ("AM", 121.5)] {
        let (mut c, mut j) = base(rx, "MODE");
        c.mode = Some(mode.into());
        j["mode"] = json!(mode);
        out.push((c, j));
    }
    for (dup, off) in [("+", 5.0), ("-", 0.6)] {
        let (mut c, mut j) = base(447.275, "SHIFT");
        c.duplex = Some(dup.into());
        c.offset = Some(off);
        j["duplex"] = json!(dup);
        j["offset"] = json!((off * 1e6) as u64);
        out.push((c, j));
    }
    for tone in [67.0, 100.0, 254.1] {
        let (mut c, mut j) = base(146.94, "TONE");
        c.tone_mode = Some("Tone".into());
        c.ctcss_uplink = Some(tone);
        j["tmode"] = json!("Tone");
        // CHIRP carries both tones; an unset receive tone here repeats the transmit one.
        (j["rtone"], j["ctone"]) = (json!(tone), json!(tone));
        out.push((c, j));
        let (mut c, mut j) = base(146.94, "TSQL");
        c.tone_mode = Some("TSQL".into());
        c.ctcss_uplink = Some(tone);
        c.ctcss_downlink = Some(tone);
        j["tmode"] = json!("TSQL");
        (j["rtone"], j["ctone"]) = (json!(tone), json!(tone));
        out.push((c, j));
    }
    for code in ["023", "311", "754"] {
        let (mut c, mut j) = base(442.1, "DCS");
        c.tone_mode = Some("DTCS".into());
        c.dcs_code = Some(code.into());
        j["tmode"] = json!("DTCS");
        j["dtcs"] = json!(code.parse::<u16>().unwrap());
        out.push((c, j));
    }
    let (mut c, mut j) = base(146.52, "SPLIT");
    c.duplex = Some("split".into());
    c.tx_freq = Some(446.0);
    j["duplex"] = json!("split");
    j["offset"] = json!(446_000_000u64);
    out.push((c, j));
    let (c, mut j) = base(146.5125, "STEP");
    j["step"] = json!(6.25); // the driver picks the first step that divides it
    out.push((c, j));
    let (c, mut j) = base(446.00625, "STEP6");
    j["step"] = json!(6.25);
    out.push((c, j));
    out
}

/// A value for `f` the window does not already hold.
fn moved(f: &imgset::AF, now: &Value) -> Value {
    match &f.kind {
        AK::Bool | AK::Bit { .. } => json!(!now.as_bool().unwrap()),
        AK::Enum { labels } => {
            let i = labels.iter().position(|(_, l)| json!(l) == *now).unwrap_or(0);
            json!(labels[(i + 1) % labels.len()].1)
        }
        AK::Ctcss => json!("67.0 Hz"),
        AK::Uint { min, max } => json!(if *now == json!(min) { max } else { min }),
        AK::Text { chars, .. } => json!("N0CAL"[..(*chars).min(5)]),
        AK::Digits { len, .. } => json!("123456789012"[..(*len).min(12)]),
        AK::LatLon { lon } => json!(if *lon { "W 104 55.840" } else { "N 40 29.240" }),
        AK::Symbol => json!("/>"),
        AK::Target { lon } | AK::FineLatLon { lon } => json!(if *lon { "W 104 55.8400" } else { "N 40 29.2400" }),
        AK::Uint16 { min, max } => json!(if *now == json!(min) { max } else { min }),
    }
}

fn run(v: &'static Variant, out: &std::path::Path) {
    let dir = out.join(v.key);
    std::fs::create_dir_all(&dir).unwrap();
    let mut rows = Vec::new();
    for (slot, (c, chirp)) in matrix().into_iter().enumerate() {
        let m = encode::encode_channel(slot as u16, &c).unwrap();
        let n = encode::encode_name(slot as u16, &c, v);
        rows.push(json!({"chirp": chirp, "me": m.to_line(), "mn": n.to_line()}));
    }
    let save = |f: &str, v: &Value| {
        std::fs::write(dir.join(f), serde_json::to_string_pretty(v).unwrap()).unwrap()
    };
    save("wire.json", &json!(rows));

    let Ok(path) = std::env::var("KENWOOD_G_IMG") else { return };
    if v.key != "kenwood_tmd710g" {
        return;
    }
    let img = std::fs::read(path).unwrap();
    let span = |w: W| {
        let at = file_offset(w.base() as usize);
        at..at + w.len()
    };
    let wins: imgset::Windows = v.windows.iter().map(|w| (*w, img[span(*w)].to_vec())).collect();
    let mut have = Map::new();
    imgset::decode(&wins, &mut have, v.image_fields);
    let want: Map<String, Value> =
        v.image_fields.iter().map(|f| (f.key.to_string(), moved(f, &have[f.key]))).collect();
    let (patched, _) = imgset::patch(&wins, &json!(want), v.image_fields).unwrap();
    let mut ours = img.clone();
    for (w, b) in &patched {
        ours[span(*w)].copy_from_slice(b);
    }
    std::fs::write(dir.join("anchor.img"), &img).unwrap();
    std::fs::write(dir.join("settings_ours.img"), ours).unwrap();
    let fields: Vec<Value> = v
        .image_fields
        .iter()
        .map(|f| {
            json!({"key": f.key, "at": file_offset(f.win.base() as usize + f.off), "span": f.span(),
                   "have": have[f.key], "want": want[f.key]})
        })
        .collect();
    save("settings.json", &json!(fields));
    let mu: Vec<Value> = v.menu_fields.iter().map(|f| json!({"key": f.key, "mu": f.mu})).collect();
    save("mu.json", &json!(mu));
}

#[test]
#[ignore = "writes files for the CHIRP comparison"]
fn write_the_chirp_cases() {
    let out = std::path::PathBuf::from(std::env::var("KENWOOD_OUT").expect("set KENWOOD_OUT"));
    run(&crate::radios::kenwood_tmv71::VARIANT, &out);
    run(&crate::radios::kenwood_tmd710g::VARIANT, &out);
}

/// Where the image keeps `MU` parameter `i`: Kenwood's MCP-2A and MCP-6A show
/// each menu from here, which is what `vendor_compare.py` checks.
fn menu_byte(i: usize) -> usize {
    0x350 + if (24..35).contains(&i) { i - 1 } else { i }
}

fn spell(k: usize, id: usize) -> bool {
    ((id >> (k % 8)) ^ (k / 8)) & 1 == 1
}

/// Value number `k` for a field, as the form would hold it.
fn nth(f: &imgset::AF, k: usize, seed: usize) -> Value {
    match &f.kind {
        // Eight passes spell the field's own number, the next eight its
        // complement, so two controls that were swapped could not both match.
        AK::Bool | AK::Bit { .. } => json!(spell(k, seed)),
        AK::Enum { labels } => json!(labels[(k + k / labels.len()) % labels.len()].1),
        AK::Ctcss => json!(imgset::ctcss_labels()[(k * 5) % 42]),
        AK::Uint { min, max } => json!(min + ((k * 37) as u16 % (*max as u16 - *min as u16 + 1)) as u8),
        AK::Text { chars, .. } => {
            let t = format!("{}{}Z-ABCDEFGHIJ", (b'A' + (k % 26) as u8) as char, seed);
            json!(t[..t.len().min(*chars)].trim_end())
        }
        AK::Digits { len, dtmf, .. } => {
            let t = format!("{}{:03}{}", k % 10, seed, if *dtmf { "*A#BCD" } else { "987654" });
            json!(t[..t.len().min(*len)])
        }
        AK::LatLon { lon } => json!(if *lon {
            format!("{} 1{:02} {:02}.{:02}0", if k.is_multiple_of(2) { "W" } else { "E" }, k, 10 + seed % 49, 11 + k)
        } else {
            format!("{} {:02} {:02}.{:02}0", if k.is_multiple_of(2) { "N" } else { "S" }, 20 + k, 10 + seed % 49, 21 + k)
        }),
        AK::Target { lon } | AK::FineLatLon { lon } => json!(if *lon {
            format!("{} 0{:02} {:02}.{:02}50", if k.is_multiple_of(2) { "W" } else { "E" }, 30 + k, 10 + seed % 49, 11 + k)
        } else {
            format!("{} {:02} {:02}.{:02}50", if k.is_multiple_of(3) { "N" } else { "S" }, 20 + k, 10 + seed % 49, 21 + k)
        }),
        AK::Uint16 { min, max } => json!(min + (k as u16 * 157 + seed as u16) % (max - min + 1)),
        AK::Symbol => json!(["/>", "\\K", "/-", "\\-", "/k"][k % 5]),
    }
}

/// `KENWOOD_VENDOR` holds `v71blank.mc2` and `gblank.mc6`, saved by Kenwood's
/// MCP-2A and MCP-6A. Writes one file per pass with every field set through our
/// own encoders, and the label each control must then show.
#[test]
#[ignore = "writes files for Kenwood's MCP-2A and MCP-6A"]
fn write_the_vendor_cases() {
    let dir = std::path::PathBuf::from(std::env::var("KENWOOD_VENDOR").expect("set KENWOOD_VENDOR"));
    for (v, blank, ext) in [
        (&crate::radios::kenwood_tmv71::VARIANT, "v71blank.mc2", "mc2"),
        (&crate::radios::kenwood_tmd710g::VARIANT, "gblank.mc6", "mc6"),
    ] {
        let file = std::fs::read(dir.join(blank)).unwrap();
        const HEADER: usize = 0x100;
        for k in 0..v.menu_fields.iter().map(|f| match &f.kind {
            TK::Enum { labels } | TK::Hex { labels } => labels.len(),
            _ => 2,
        }).max().unwrap() {
            let mut out = file.clone();
            let mut want = Map::new();
            let span = |w: W| {
                let at = HEADER + file_offset(w.base() as usize);
                at..at + w.len()
            };
            let wins: imgset::Windows = v.windows.iter().map(|w| (*w, out[span(*w)].to_vec())).collect();
            for (i, f) in v.image_fields.iter().enumerate() {
                want.insert(f.key.into(), nth(f, k, i));
            }
            let (patched, _) = imgset::patch(&wins, &json!(want), v.image_fields).unwrap();
            for (w, b) in &patched {
                out[span(*w)].copy_from_slice(b);
            }
            let mut back = Map::new();
            imgset::decode(&patched, &mut back, v.image_fields);
            assert_eq!(back, want, "{} pass {k}", v.key);
            for (i, f) in v.menu_fields.iter().enumerate() {
                let (byte, label) = match &f.kind {
                    TK::Bool => (spell(k, 200 + i) as u8, json!(spell(k, 200 + i))),
                    TK::Uint { min, max } => {
                        let n = min + (k as u8 * 7) % (max - min + 1);
                        (n, json!(n))
                    }
                    TK::Enum { labels } | TK::Hex { labels } => {
                        let (n, l) = labels[k % labels.len()];
                        (n, json!(l))
                    }
                };
                out[HEADER + menu_byte(f.mu)] = byte;
                want.insert(f.key.into(), label);
            }
            std::fs::write(dir.join(format!("{}_{k:02}.{ext}", v.key)), out).unwrap();
            std::fs::write(
                dir.join(format!("{}_{k:02}.json", v.key)),
                serde_json::to_string_pretty(&want).unwrap(),
            )
            .unwrap();
        }
    }
}
