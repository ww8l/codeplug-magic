//! Hardware checks for what changed on the TD-H3 in December 2026: settings
//! that never reached the radio, and the restore's look at the calibration.
//! All ignored, one radio operation each:
//!
//! ```sh
//! TDH3_PORT=/dev/cu.… TDH3_OUT=<folder for the backup> \
//!   cargo test --lib tidradio_tdh3::hw_ladder::step1 -- --ignored --nocapture
//! ```

use serde_json::json;

use super::settings::{apply_profile_settings, decode_profile_settings};
use super::*;

/// PF1 short press and Roger Beep, through the settings encoder.
#[test]
#[ignore]
fn step1_two_settings() {
    let port = std::env::var("TDH3_PORT").expect("set TDH3_PORT");
    let out = std::path::PathBuf::from(std::env::var("TDH3_OUT").expect("set TDH3_OUT"));
    let schema = crate::seed::test_model("TD-H3").non_channel_settings_schema.unwrap();

    let mut p = open_port(&port).unwrap();
    let id = do_ident(&mut *p).unwrap();
    let before = download(&mut *p, &id).unwrap();
    let backup = out.join(format!("tdh3-prewrite-{}.img", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    std::fs::write(&backup, &before).unwrap();
    assert!(std::fs::read(&backup).unwrap() == before, "the backup did not save");
    println!("backup: {} ({} channels)", backup.display(), decode_channels(&before).len());
    assert!(!power_tune_blank(&before), "no TD-H3 calibration: not a TD-H3, nothing written");

    let was = decode_profile_settings(&before, &schema).unwrap();
    println!("{}", serde_json::to_string_pretty(&was).unwrap());
    let other = |key: &str, a: &str, b: &str| if was[key] == a { b.to_string() } else { a.to_string() };
    let values = json!({
        "ssidekey1": other("ssidekey1", "Monitor", "Lamp"),
        "rogerprompt": other("rogerprompt", "TONE1", "Off"),
    });
    let mut image = before.clone();
    assert_eq!(apply_profile_settings(&mut image, &schema, &values.to_string()).unwrap(), 2);
    let changed: Vec<usize> = (0..image.len()).filter(|&i| image[i] != before[i]).collect();
    println!("writing {values}, bytes {changed:04X?}");
    assert_eq!(changed, [0x0C99, 0x0CB3]);

    std::thread::sleep(Duration::from_secs(1));
    reident(&mut *p).unwrap();
    upload(&mut *p, &image).unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let id = reident(&mut *p).unwrap();
    let back = download(&mut *p, &id).unwrap();
    let wrong: Vec<usize> = (8..image.len()).filter(|&i| image[i] != back[i]).collect();
    assert!(wrong.is_empty(), "read-back differs at {wrong:04X?}");
    println!("verified: every byte read back as sent");
}

/// `TDH3_IMG`: the backup step 1 took, through the Restore button's trait calls.
#[test]
#[ignore]
fn step2_restore() {
    let port = std::env::var("TDH3_PORT").expect("set TDH3_PORT");
    let path = std::path::PathBuf::from(std::env::var("TDH3_IMG").expect("set TDH3_IMG"));
    let image = std::fs::read(&path).unwrap();
    let d = TidradioTdh3;
    d.check_restore_file_name(path.file_name().unwrap().to_str().unwrap()).unwrap();
    d.check_restore_image(&image).unwrap();
    d.restore_image(&port, &image).unwrap();
    println!("restore sent");

    std::thread::sleep(Duration::from_secs(1));
    let mut p = open_port(&port).unwrap();
    let id = reident(&mut *p).unwrap();
    let back = download(&mut *p, &id).unwrap();
    let wrong: Vec<usize> = (8..image.len()).filter(|&i| image[i] != back[i]).collect();
    assert!(wrong.is_empty(), "read-back differs at {wrong:04X?}");
    println!("verified: every byte read back as sent");
}
