//! THROWAWAY (egzumer): the CHIRP oracle for the egzumer memory encoder, and
//! the decode of a real egzumer read for comparison with CHIRP's.
//!
//! Writes our image of the stock oracle's channel matrix plus egzumer-only
//! cases (USB, the 136-137 MHz band edge), and the same matrix in CHIRP's terms;
//! `scratchpad/quansheng_uvk5_egzumer/chirp_oracle.py` encodes that matrix with
//! CHIRP's `uvk5_egzumer.py` onto the same base and diffs. With `K5_ANCHOR` set
//! (a CHIRP `.img` of a radio running egzumer), also writes our decode of it.
//! Proves the PORT matches CHIRP — not that the map is right; a radio running
//! egzumer settles that, and none has been written yet.
//!
//! ```sh
//! K5_BASE=…/egzumer-0.22-chirp.img K5_ANCHOR=…/egzumer-0.22-chirp.img \
//!   K5_OUT=../scratchpad/quansheng_uvk5_egzumer/oracle \
//!   cargo test --lib quansheng_uvk5_egzumer::oracle -- --ignored --nocapture
//! python3.12 -I ../scratchpad/quansheng_uvk5_egzumer/chirp_oracle.py ../scratchpad/quansheng_uvk5_egzumer/oracle
//! ```

use serde_json::json;

use crate::commands::export::SlotChannel;
use crate::models::RadioModel;
use crate::radios::quansheng_uvk5::memory::{decode_sample_for, patch_image_for, Layout};
use crate::radios::quansheng_uvk5::oracle::{ch, matrix};
use crate::radios::quansheng_uvk5::protocol::IMAGE_SIZE;

#[test]
#[ignore]
fn oracle() {
    let raw = std::fs::read(std::env::var("K5_BASE").expect("set K5_BASE")).unwrap();
    let base = raw[..IMAGE_SIZE].to_vec(); // a CHIRP .img carries a trailer
    let out = std::path::PathBuf::from(std::env::var("K5_OUT").expect("set K5_OUT"));
    std::fs::create_dir_all(&out).unwrap();

    let mut m = matrix();
    let base_json = |f: f64| {
        json!({"freq": (f * 1e6).round() as u64, "duplex": "", "offset": 0,
        "tmode": "", "rtone": 88.5, "ctone": 88.5, "dtcs": 23, "rx_dtcs": 23,
        "dtcs_polarity": "NN", "cross_mode": "Tone->Tone", "mode": "FM", "power": "High"})
    };
    let mut usb = ch(144.2);
    usb.mode = Some("USB".into());
    m.push((usb, "SSB", {
        let mut d = base_json(144.2);
        d["mode"] = json!("USB");
        d
    }));
    for f in [136.5, 136.99, 137.0] {
        m.push((ch(f), "EDGE", base_json(f)));
    }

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
    patch_image_for(Layout::Egzumer, &mut img, &slots, &RadioModel::default()).unwrap();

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

    if let Ok(anchor) = std::env::var("K5_ANCHOR") {
        let a = std::fs::read(anchor).unwrap();
        let decoded: Vec<_> = decode_sample_for(Layout::Egzumer, &a[..IMAGE_SIZE])
            .into_iter()
            .map(|s| {
                json!({"n": s.index, "name": s.name, "freq": s.rx_mhz, "shift": s.shift,
                       "tone": s.tone, "power": s.power, "mode": s.mode})
            })
            .collect();
        std::fs::write(
            out.join("anchor_ours.json"),
            serde_json::to_string_pretty(&decoded).unwrap(),
        )
        .unwrap();
        println!("anchor: {} memories decoded", decoded.len());
    }
}
