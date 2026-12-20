//! Hardware ladder for a real TD-H3 Plus. Each step is one radio operation;
//! reattach the radio between them. All ignored; run one by name:
//!
//! ```sh
//! TDH3PLUS_PORT=/dev/cu.usbmodem… TDH3PLUS_OUT=<folder for the files> \
//!   cargo test --lib tidradio_tdh3plus::hw_ladder::step1 -- --ignored --nocapture
//! ```

use serde_json::json;

use super::VARIANT;
use crate::commands::export::SlotChannel;
use crate::models::Channel;
use crate::radios::driver::RadioDriver;
use crate::radios::tidradio_tdh3 as tdh3;
use crate::radios::tidradio_tdh8::settings::apply_profile_settings_for;
use crate::radios::tidradio_tdh8::{compare, decode_channels, download, ident, name_at, patch_image, write_and_verify};
use crate::seed::TIDRADIO_TDH3PLUS_SCHEMA as SCHEMA;

/// Change power-on message line 3 alone, through the driver's own encoder,
/// write and read-back. The backup is on disk before anything is sent.
#[test]
#[ignore]
fn step1_one_power_on_line() {
    const LINE3: std::ops::Range<usize> = 0x1C28..0x1C38;
    let port = std::env::var("TDH3PLUS_PORT").expect("set TDH3PLUS_PORT");
    let out = std::path::PathBuf::from(std::env::var("TDH3PLUS_OUT").expect("set TDH3PLUS_OUT"));
    let v = &VARIANT;

    let mut p = tdh3::open_port(&port).unwrap();
    let id = ident(&mut *p, v).unwrap();
    let before = download(&mut *p, v, &id).unwrap();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup = out.join(format!("tdh3plus-prewrite-{stamp}.img"));
    std::fs::write(&backup, &before).unwrap();
    assert!(std::fs::read(&backup).unwrap() == before, "the backup did not save");
    println!("backup: {}", backup.display());

    let mut image = before.clone();
    let values = json!({ "poweron_msg.msg3": "PLUS WRITE OK" }).to_string();
    assert_eq!(apply_profile_settings_for(v, &mut image, SCHEMA, &values).unwrap(), 1);
    let changed: Vec<usize> = (0..image.len()).filter(|&i| image[i] != before[i]).collect();
    assert!(!changed.is_empty() && changed.iter().all(|i| LINE3.contains(i)), "{changed:04X?}");
    println!("changing {} bytes, all in line 3", changed.len());

    let (ok, note) = write_and_verify(&mut *p, v, &image).unwrap();
    println!("verified: {ok} {}", note.unwrap_or_default());
    assert!(ok);
    assert!(compare(v, &image, &before).is_some());
}

/// Four channels in slots that are empty, everything else as read, and line 3
/// of the power-on message back to what it was before step 1.
fn step2_image(before: &[u8]) -> Vec<u8> {
    const SLOTS: std::ops::RangeInclusive<usize> = 196..=199;
    let v = &VARIANT;
    let base = |rx: f64, mode: &str, power: &str| Channel {
        rx_freq: rx,
        mode: Some(mode.into()),
        power: Some(power.into()),
        dcs_polarity: "NN".into(),
        ..Default::default()
    };
    let mut rpt = base(146.94, "FM", "Low");
    rpt.duplex = Some("-".into());
    rpt.offset = Some(0.6);
    rpt.tone_mode = Some("Tone".into());
    rpt.ctcss_uplink = Some(100.0);
    let slots: Vec<SlotChannel> = [
        ("AM TEST", base(121.5, "AM", "High")),
        ("LO TEST", base(146.52, "FM", "Low")),
        ("HI TEST", base(146.52, "FM", "High")),
        ("RPT TEST", rpt),
    ]
    .into_iter()
    .zip(SLOTS)
    .map(|((name, channel), n)| SlotChannel { slot: n - 1, name: name.into(), channel })
    .collect();
    let model = crate::seed::test_model("TD-H3 Plus");
    let mut patched = before.to_vec();
    patch_image(v, &model, &mut patched, &slots);

    // `patch_image` empties every other channel; take only these four from it.
    let mut image = before.to_vec();
    for n in SLOTS {
        let rec = 0x0008 + n * 16;
        assert_eq!(before[rec], 0xFF, "channel {n} is in use");
        image[rec..rec + 16].copy_from_slice(&patched[rec..rec + 16]);
        let name = name_at(v, n);
        image[name..name + 8].copy_from_slice(&patched[name..name + 8]);
        for flags in [v.layout.used_base, v.layout.scan_base] {
            let (at, bit) = (flags + (n - 1) / 8, 1u8 << ((n - 1) % 8));
            image[at] = (image[at] & !bit) | (patched[at] & bit);
        }
    }
    let values = json!({ "poweron_msg.msg3": "THIS IS THE WAY" }).to_string();
    assert_eq!(apply_profile_settings_for(v, &mut image, SCHEMA, &values).unwrap(), 1);

    let (was, now) = (decode_channels(v, before), decode_channels(v, &image));
    assert_eq!(now.len(), was.len() + 4);
    assert_eq!(now[..was.len()], was[..], "an existing channel changed");
    let names: Vec<&str> = now[was.len()..].iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["AM TEST", "LO TEST", "HI TEST", "RPT TEST"]);
    assert!(image[v.layout.written_len()..] == before[v.layout.written_len()..]);
    for c in &now[was.len()..] {
        println!("  {c:?}");
    }
    let changed: Vec<String> =
        (0..image.len()).filter(|&i| image[i] != before[i]).map(|i| format!("{i:04X}")).collect();
    println!("{} bytes change: {}", changed.len(), changed.join(" "));
    image
}

/// No radio: `TDH3PLUS_IMG` is a saved backup.
#[test]
#[ignore]
fn step2_dry_run() {
    step2_image(&std::fs::read(std::env::var("TDH3PLUS_IMG").expect("set TDH3PLUS_IMG")).unwrap());
}

#[test]
#[ignore]
fn step2_four_channels() {
    let port = std::env::var("TDH3PLUS_PORT").expect("set TDH3PLUS_PORT");
    let out = std::path::PathBuf::from(std::env::var("TDH3PLUS_OUT").expect("set TDH3PLUS_OUT"));
    let mut p = tdh3::open_port(&port).unwrap();
    let id = ident(&mut *p, &VARIANT).unwrap();
    let before = download(&mut *p, &VARIANT, &id).unwrap();
    let backup = out.join(format!(
        "tdh3plus-prewrite-{}.img",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    std::fs::write(&backup, &before).unwrap();
    assert!(std::fs::read(&backup).unwrap() == before, "the backup did not save");
    println!("backup: {}", backup.display());
    let image = step2_image(&before);
    let (ok, note) = write_and_verify(&mut *p, &VARIANT, &image).unwrap();
    println!("verified: {ok} {}", note.unwrap_or_default());
    assert!(ok);
}

/// Put a backup back through the trait the app's Restore button calls, gates
/// included. `TDH3PLUS_IMG` is the backup.
#[test]
#[ignore]
fn step3_restore() {
    let port = std::env::var("TDH3PLUS_PORT").expect("set TDH3PLUS_PORT");
    let path = std::path::PathBuf::from(std::env::var("TDH3PLUS_IMG").expect("set TDH3PLUS_IMG"));
    let image = std::fs::read(&path).unwrap();
    let restorer = super::DRIVER.as_image_restorer().unwrap();
    restorer.check_restore_file_name(path.file_name().unwrap().to_str().unwrap()).unwrap();
    restorer.check_restore_image(&image).unwrap();
    println!("restoring {} ({} channels)", path.display(), decode_channels(&VARIANT, &image).len());
    restorer.restore_image(&port, &image).unwrap();
    println!("restored, and the read-back matched");
}

/// A backup and nothing else. Replug the radio, then give the file to step 3:
/// right after a read, a radio whose port was closed did not answer a new
/// handshake (2026-12-20).
#[test]
#[ignore]
fn step4_backup() {
    let port = std::env::var("TDH3PLUS_PORT").expect("set TDH3PLUS_PORT");
    let out = std::path::PathBuf::from(std::env::var("TDH3PLUS_OUT").expect("set TDH3PLUS_OUT"));
    let mut p = tdh3::open_port(&port).unwrap();
    let id = ident(&mut *p, &VARIANT).unwrap();
    let image = download(&mut *p, &VARIANT, &id).unwrap();
    let backup = out.join(format!("tdh3plus-{}.img", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    std::fs::write(&backup, &image).unwrap();
    assert!(std::fs::read(&backup).unwrap() == image, "the backup did not save");
    println!("backup: {} ({} channels)", backup.display(), decode_channels(&VARIANT, &image).len());
}
