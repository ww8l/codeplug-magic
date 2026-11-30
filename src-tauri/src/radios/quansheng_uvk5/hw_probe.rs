//! THROWAWAY (#44): read-only captures through the shipping protocol code. Each
//! test is ONE radio operation. Nothing here can write: `protocol` has no write.
//!
//! ```sh
//! export K5_PORT=/dev/cu.usbserial-RT2K9QPK K5_DIR=../scratchpad/quansheng_uvk5/captures
//! cargo test --lib quansheng_uvk5::hw_probe::identify -- --ignored --nocapture
//! K5_TAG=stock-a cargo test --lib quansheng_uvk5::hw_probe::backup -- --ignored --nocapture
//! # compare two captures (pure, no radio)
//! K5_A=… K5_B=… cargo test --lib quansheng_uvk5::hw_probe::compare -- --ignored --nocapture
//! ```

use std::path::PathBuf;

use super::protocol::{hello, open_port, read_image};

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("set {k}"))
}

fn dir() -> PathBuf {
    let d = PathBuf::from(std::env::var("K5_DIR").unwrap_or_else(|_| ".".into()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

#[test]
#[ignore]
fn identify() {
    let mut p = open_port(&env("K5_PORT")).unwrap();
    println!("{:?}", hello(&mut *p).unwrap());
}

#[test]
#[ignore]
fn backup() {
    let mut p = open_port(&env("K5_PORT")).unwrap();
    let (id, image) = read_image(&mut *p, &mut |d, t| {
        if d % 16 == 0 || d == t {
            println!("  block {d}/{t}");
        }
    })
    .unwrap();
    let fw = id.firmware.replace(' ', "_");
    let path = dir().join(format!("uvk5-{fw}-{}-{}.bin", env("K5_TAG"), stamp()));
    std::fs::write(&path, &image).unwrap();
    let blank = image.iter().filter(|&&b| b == 0xFF).count();
    println!(
        "{id:?}\nread {} bytes ({blank} are 0xFF) -> {}",
        image.len(),
        path.display()
    );
}

/// Byte-level diff of two captures, as address: old -> new runs.
#[test]
#[ignore]
fn compare() {
    let a = std::fs::read(env("K5_A")).unwrap();
    let b = std::fs::read(env("K5_B")).unwrap();
    let n = a.len().min(b.len());
    let mut i = 0;
    let mut runs = 0;
    while i < n {
        if a[i] == b[i] {
            i += 1;
            continue;
        }
        let s = i;
        while i < n && a[i] != b[i] {
            i += 1;
        }
        runs += 1;
        println!(
            "0x{s:04X}+{:<3} {:02X?} -> {:02X?}",
            i - s,
            &a[s..i],
            &b[s..i]
        );
    }
    println!("{runs} differing run(s); lengths {} / {}", a.len(), b.len());
}

// ============================================================
// Hardware ladder (new-radio step 7). ONE radio operation per process, each
// through the shipping protocol code. Every write saves the image it started
// from to K5_DIR first.
//
// K5_TAG=l1 cargo test --lib quansheng_uvk5::hw_probe::ladder_identity -- --ignored --nocapture
// K5_NAME=LADDER2 cargo test --lib quansheng_uvk5::hw_probe::ladder_one_name -- --ignored --nocapture
// CPM_DEV_DB=… CPM_CODEPLUG=2 cargo test --lib quansheng_uvk5::dev_export::ladder_program -- --ignored --nocapture
// ============================================================

use super::memory::{encode_name, NAME_BASE};
use super::protocol::{reset, upload};
use super::{require_stock, verify};

fn read_and_save(p: &mut dyn serialport::SerialPort, tag: &str) -> Vec<u8> {
    let (id, image) = read_image(p, &mut |_, _| {}).unwrap();
    println!("{id:?}");
    require_stock(&id).unwrap();
    let path = dir().join(format!("uvk5-{tag}-before-{}.bin", stamp()));
    std::fs::write(&path, &image).unwrap();
    println!("before-image -> {}", path.display());
    image
}

fn write_verify_reset(p: &mut dyn serialport::SerialPort, image: &[u8], base: Option<&[u8]>) {
    let sent = upload(p, image, base, &mut |d, t| {
        if d % 8 == 0 || d == t {
            println!("  wrote {d}/{t}");
        }
    })
    .unwrap();
    println!(
        "blocks written: {}",
        sent.iter()
            .map(|a| format!("{a:04X}"))
            .collect::<Vec<_>>()
            .join(" ")
    );
    match verify(p, image).unwrap() {
        None => println!("READ-BACK MATCHES everything below 0x1D00"),
        Some(e) => println!("READ-BACK MISMATCH: {e}"),
    }
    reset(p).unwrap();
    println!("reset sent — the radio should reboot now");
}

/// Ladder 1: write back exactly what was read — every block below 0x1D00.
#[test]
#[ignore]
fn ladder_identity() {
    let mut p = open_port(&env("K5_PORT")).unwrap();
    let image = read_and_save(&mut *p, "l1-identity");
    write_verify_reset(&mut *p, &image, None);
}

/// Ladder 2: rename memory 1 only. The checksum test: if the radio has an
/// internal digest, an identical write carries it along and this does not.
#[test]
#[ignore]
fn ladder_one_name() {
    let mut p = open_port(&env("K5_PORT")).unwrap();
    let base = read_and_save(&mut *p, "l2-onename");
    let mut image = base.clone();
    let name = std::env::var("K5_NAME").unwrap_or_else(|_| "LADDER2".into());
    image[NAME_BASE..NAME_BASE + 16].copy_from_slice(&encode_name(&name));
    write_verify_reset(&mut *p, &image, Some(&base));
}

/// Ladder 5: a settings profile through `write_settings` — the exact trait call
/// the profile editor's Write makes. ONE radio operation.
/// K5_SETTINGS=../scratchpad/quansheng_uvk5/ladder5-settings.json
#[test]
#[ignore]
fn ladder_settings() {
    use crate::radios::driver::SettingsWriter;
    let settings: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(env("K5_SETTINGS")).unwrap()).unwrap();
    let schema = include_str!("../../uvk5_settings_schema.json");
    let r = super::DRIVER
        .write_settings(&env("K5_PORT"), &settings, schema, &dir())
        .unwrap();
    println!(
        "fields {} · verified {:?} · blocks {} · backup {}",
        r.fields_written,
        r.verified,
        r.windows_written.join(" "),
        r.backup_path
    );
    if let Some(n) = r.note {
        println!("NOTE: {n}");
    }
}

/// Put a backup back through `restore_image` — the app's Restore path.
/// K5_IMG=…/uvk5-prewrite-….img
#[test]
#[ignore]
fn restore() {
    use crate::radios::driver::ImageRestorer;
    let image = std::fs::read(env("K5_IMG")).unwrap();
    super::DRIVER
        .restore_image(&env("K5_PORT"), &image)
        .unwrap();
    println!(
        "restored {} bytes, read back matched below 0x1D00, reset sent",
        image.len()
    );
}

/// Write ONLY the memory tables (records, attributes, names) of K5_IMG onto a
/// fresh read of the radio; every setting stays as the radio has it.
#[test]
#[ignore]
fn write_memories() {
    use super::memory::{ATTR_BASE, CHANNEL_COUNT, NAME_CELL, RECORD_LEN};
    let src = std::fs::read(env("K5_IMG")).unwrap();
    let mut p = open_port(&env("K5_PORT")).unwrap();
    let base = read_and_save(&mut *p, "memories");
    let mut image = base.clone();
    for r in [
        0..CHANNEL_COUNT * RECORD_LEN,
        ATTR_BASE..ATTR_BASE + CHANNEL_COUNT,
        NAME_BASE..NAME_BASE + CHANNEL_COUNT * NAME_CELL,
    ] {
        image[r.clone()].copy_from_slice(&src[r]);
    }
    println!(
        "{} memories in the image",
        super::memory::decode_sample(&image).len()
    );
    write_verify_reset(&mut *p, &image, Some(&base));
}
