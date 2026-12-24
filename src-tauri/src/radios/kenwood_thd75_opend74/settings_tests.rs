use serde_json::json;

use super::super::usb::tests::{image, FakeD75};
use super::*;
use crate::radios::driver::RadioDriver;
use crate::radios::kenwood_thd75_opend74::DRIVER;

const TX_INHIBIT: usize = 0x1001;
const POWER_ON_MESSAGE: usize = 0x10C0;

struct Backup(std::path::PathBuf);

impl Backup {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("opend74-settings-{name}-{}.img", std::process::id())))
    }
}

impl Drop for Backup {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn radio() -> Vec<u8> {
    let mut v = image();
    v[TX_INHIBIT] = 0;
    v[POWER_ON_MESSAGE..][..16].copy_from_slice(b"HELLO\0\0\0\0\0\0\0\0\0\0\0");
    v
}

#[test]
fn a_read_decodes_the_radio_and_keeps_all_of_it_as_the_backup() {
    let mut p = FakeD75::port(radio());
    let c = read_on(&mut p).unwrap();
    assert_eq!(c.settings["power-on-message"], "HELLO");
    assert_eq!(c.settings["tx-inhibit"], false);
    assert!(c.backup == radio());
    assert!(p.radio.ended && p.radio.writes.is_empty());
}

#[test]
fn a_write_changes_the_settings_given_and_nothing_else() {
    let b = Backup::new("ok");
    let mut p = FakeD75::port(radio());
    let r = write_on(&mut p, &json!({"tx-inhibit": true, "power-on-message": "HI"}), &b.0).unwrap();

    let mut want = radio();
    want[TX_INHIBIT] = 1;
    want[POWER_ON_MESSAGE..][..16].copy_from_slice(b"HI\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
    assert!(p.radio.image == want);
    assert_eq!(p.radio.writes, [0x10], "one block holds both");
    assert_eq!((r.fields_written, r.verified, r.note), (2, Some(true), None));
    assert!(std::fs::read(&b.0).unwrap() == radio(), "the backup is the radio as it was");
    assert!(p.radio.ended);
}

#[test]
fn settings_the_radio_already_has_are_not_written() {
    let b = Backup::new("same");
    let mut p = FakeD75::port(radio());
    let r = write_on(&mut p, &json!({"tx-inhibit": false, "power-on-message": "HELLO"}), &b.0).unwrap();
    assert!(p.radio.writes.is_empty());
    assert_eq!((r.fields_written, r.verified), (0, Some(true)));
    assert!(r.note.unwrap().contains("nothing was written"));
}

#[test]
fn a_block_that_did_not_stick_is_not_called_verified() {
    let b = Backup::new("forgot");
    let mut p = FakeD75::port(radio());
    p.radio.forget = Some(0x10);
    let r = write_on(&mut p, &json!({"tx-inhibit": true}), &b.0).unwrap();
    assert_eq!(r.verified, Some(false));
    assert!(r.note.unwrap().contains("read back differently"));
}

#[test]
fn a_refused_block_names_the_backup() {
    let b = Backup::new("refused");
    let mut p = FakeD75::port(radio());
    p.radio.refuse = Some(0x10);
    let e = write_on(&mut p, &json!({"tx-inhibit": true}), &b.0).expect_err("must fail");
    assert!(e.contains("opend74-settings-refused"), "{e}");
    assert!(e.contains("Program Radio dialog") && !e.contains("this dialog"), "{e}");
    assert!(p.radio.ended);
}

/// `D75_IMAGE` is a USB backup. Loading a radio's settings into a profile and
/// writing that profile back must change nothing.
#[test]
#[ignore = "needs a USB backup in D75_IMAGE"]
fn a_real_radio_s_settings_survive_the_round_trip() {
    let before = std::fs::read(std::env::var("D75_IMAGE").expect("D75_IMAGE")).unwrap();
    let mut after = before.clone();
    let settings = stock::decode_settings(&before[..RADIO_BODY_LEN]);
    let n = stock::apply_settings(&mut after[..RADIO_BODY_LEN], settings.as_object().unwrap());
    let moved: Vec<String> = (0..before.len())
        .filter(|&i| before[i] != after[i])
        .map(|i| format!("{i:#x}: {:02x} -> {:02x}", before[i], after[i]))
        .collect();
    println!("{n} settings, {} bytes moved {moved:?}", moved.len());
    assert!(moved.is_empty());
}

/// Changes DTMF Pause Time on a real radio through the driver's own entry points,
/// checks it in a new session, and puts it back.
#[test]
#[ignore = "needs a TH-D75 on D75_PORT; D75_DIR takes the backups"]
fn hw_opend74_usb_settings() {
    const KEY: &str = "dtmf-pause-time";
    let port = std::env::var("D75_PORT").expect("D75_PORT");
    let dir = std::path::PathBuf::from(std::env::var("D75_DIR").expect("D75_DIR"));
    let (reader, writer) = (DRIVER.as_settings_reader().unwrap(), DRIVER.as_settings_writer().unwrap());
    let read = || reader.read_settings(&port, "").expect("read");

    let before = read();
    println!("{} settings read", before.settings.as_object().unwrap().len());
    let was = before.settings[KEY].clone();
    let other = if was == "1000 ms" { "750 ms" } else { "1000 ms" };
    for value in [json!(other), was] {
        let r = writer.write_settings(&port, &json!({ KEY: value }), "", &dir).expect("write");
        println!("wrote {value}: {:?} verified {:?}", r.windows_written, r.verified);
        assert_eq!((r.verified, r.windows_written.len()), (Some(true), 1));
        assert_eq!(read().settings[KEY], value);
    }
    let after = read().backup;
    assert!(after[0x1000..0x15000] == before.backup[0x1000..0x15000], "not as it was");
    assert!(after[0x50000..] == before.backup[0x50000..], "the startup pictures changed");
    println!("put back as it was");
}
