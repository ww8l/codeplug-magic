//! THROWAWAY (egzumer): the hardware ladder for a K5 running egzumer v0.22.
//! ONE radio operation per process, each through the shipping code. Every
//! write saves the image it started from to K5_DIR first. Read-only captures
//! and diffs use the stock harness (`quansheng_uvk5::hw_probe::{identify,
//! backup, compare}`), which talks protocol and does not care which firmware.
//!
//! Each step's file is also built against a simulated radio by a plain unit
//! test below, with its prediction asserted, so a failure at the radio is the
//! radio's answer rather than a bad file.
//!
//! ```sh
//! export K5_PORT=/dev/cu.usbserial-RT2K9QPK K5_DIR=../scratchpad/quansheng_uvk5_egzumer/captures
//! cargo test --lib quansheng_uvk5_egzumer::hw_probe::l1_identity -- --ignored --nocapture
//! K5_NAME=LADDER2 cargo test --lib quansheng_uvk5_egzumer::hw_probe::l2_one_name -- --ignored --nocapture
//! CPM_DEV_DB=… CPM_CODEPLUG=2 cargo test --lib quansheng_uvk5_egzumer::hw_probe::l3_program -- --ignored --nocapture
//! cargo test --lib quansheng_uvk5_egzumer::hw_probe::l4_band_probe -- --ignored --nocapture
//! K5_IMG=…/post-flash-capture.bin cargo test --lib quansheng_uvk5_egzumer::hw_probe::l5_preview -- --ignored --nocapture
//! cargo test --lib quansheng_uvk5_egzumer::hw_probe::l5_settings -- --ignored --nocapture
//! K5_IMG=…/uvk5-egzumer-prewrite-….img cargo test --lib quansheng_uvk5_egzumer::hw_probe::restore -- --ignored --nocapture
//! ```

use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::Value;
use serialport::SerialPort;

use super::{DRIVER, EGZUMER};
use crate::commands::export::{
    channel_fit, exclusion_reason, expand_for_export, expanded_names, resolve_codeplug_groups,
    ChannelFit, SlotChannel,
};
use crate::models::{Channel, RadioModel};
use crate::radios::driver::{ImageProgramRequest, ImageProgrammer, ImageRestorer, SettingsWriter};
use crate::radios::quansheng_uvk5::memory::{encode_name_for, NAME_BASE, NAME_CELL};
use crate::radios::quansheng_uvk5::protocol::{open_port, read_image, reset, upload, IMAGE_SIZE};
use crate::radios::quansheng_uvk5::settings::decode_with;
use crate::radios::quansheng_uvk5::{require, verify};

const SCHEMA: &str = include_str!("../../uvk5_egzumer_settings_schema.json");
const MODEL: &str = "UV-K5 (egzumer)";

fn env(k: &str) -> String {
    std::env::var(k).unwrap_or_else(|_| panic!("set {k}"))
}

/// K5_DIR, or — for the dry runs, which save their fake radio's "before"
/// images too — a temp folder, never the checkout.
fn dir() -> PathBuf {
    let d = std::env::var("K5_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("uvk5-egzumer-dry-run"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn stamp() -> String {
    chrono::Local::now().format("%Y%m%d-%H%M%S").to_string()
}

/// The seeded egzumer row, from a fresh database (migrations + seed) — the row
/// the app itself would use. No dev data is needed for it.
async fn seeded_model() -> RadioModel {
    let path = std::env::temp_dir().join(format!("uvk5e_ladder_{}.sqlite3", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let pool = crate::db::init_pool(&path).await.expect("init db");
    sqlx::query_as("SELECT * FROM radio_models WHERE model = ?")
        .bind(MODEL)
        .fetch_one(&pool)
        .await
        .expect("seeded egzumer row")
}

fn read_and_save(p: &mut dyn SerialPort, tag: &str) -> Vec<u8> {
    let (id, image) = read_image(p, &mut |_, _| {}).unwrap();
    println!("{id:?}");
    require(&EGZUMER, &id).unwrap();
    let path = dir().join(format!("uvk5-egzumer-{tag}-before-{}.bin", stamp()));
    std::fs::write(&path, &image).unwrap();
    println!("before-image -> {}", path.display());
    image
}

fn write_verify_reset(p: &mut dyn SerialPort, image: &[u8], base: Option<&[u8]>) -> Vec<usize> {
    let sent = upload(p, image, base, &mut |_, _| {}).unwrap();
    println!(
        "blocks written: {}",
        sent.iter().map(|a| format!("{a:04X}")).collect::<Vec<_>>().join(" ")
    );
    match verify(p, image).unwrap() {
        None => println!("READ-BACK MATCHES everything below 0x1D00"),
        Some(e) => println!("READ-BACK MISMATCH: {e}"),
    }
    reset(p).unwrap();
    println!("reset sent — the radio should reboot now");
    sent
}

// ---- the steps --------------------------------------------------------

/// L1: write back exactly what was read — every block below 0x1D00.
fn identity_write(p: &mut dyn SerialPort) -> Vec<usize> {
    let image = read_and_save(p, "l1-identity");
    write_verify_reset(p, &image, None)
}

/// L2: rename memory 1 only, in the firmware's own NUL padding — a name form
/// no radio has been shown yet. The checksum test.
fn one_name_image(base: &[u8], name: &str) -> Vec<u8> {
    let mut image = base.to_vec();
    image[NAME_BASE..NAME_BASE + NAME_CELL].copy_from_slice(&encode_name_for(EGZUMER.layout, name));
    image
}

/// L4: a memory at each band edge egzumer's table draws, the 136-137 MHz
/// boundary where it parts from stock, a USB memory, a receive-only memory and
/// a 146.520 control.
const PROBES: [(f64, &str, &str); 13] = [
    (50.000, "P 50.000", "FM"),
    (75.995, "P 75.995", "FM"),
    (108.000, "P 108 AM", "AM"),
    (136.500, "P 136.500", "FM"),
    (136.995, "P 136.995", "FM"),
    (137.000, "P 137.000", "FM"),
    (173.995, "P 173.995", "FM"),
    (223.500, "P 223.500", "FM"),
    (350.000, "P 350.000", "FM"),
    (400.000, "P 400.000", "FM"),
    (599.995, "P 599.995", "FM"),
    (144.200, "P 144 USB", "USB"),
    (146.520, "CTRL 146.5", "FM"),
];

fn probe_slots(model: &RadioModel) -> Vec<SlotChannel> {
    PROBES
        .iter()
        .enumerate()
        .map(|(slot, &(f, name, mode))| {
            let c = Channel {
                rx_freq: f,
                mode: Some(mode.into()),
                tone_mode: Some("off".into()),
                dcs_polarity: "NN".into(),
                cross_mode: String::new(),
                ..Default::default()
            };
            if let ChannelFit::Excluded(why) = channel_fit(&c, model) {
                panic!("{f} excluded: {why}");
            }
            SlotChannel { slot, name: name.into(), channel: c }
        })
        .collect()
}

/// L5's settings: fields whose encoding is egzumer's own (packed bits,
/// nibbles, the two-byte RX mode, the changed option lists), in menu order so
/// they are checked on the radio in ascending batches. `K5_SETTINGS` (a JSON
/// file) replaces it if the post-flash values make any key unchanged.
const LADDER5: &str = r#"{
  "m-key-long": "Lock keypad",
  "tot": "15 min",
  "mic-gain": "+12.0dB",
  "mic-bar": false,
  "channel-display": "NAME + FREQ",
  "battery-text": "VOLTAGE",
  "backlight": "20 sec",
  "backlight-min": 2,
  "backlight-max": 8,
  "backlight-tx-rx": "TX",
  "beep": false,
  "dtmf-live-decoder": false,
  "am-fix": false,
  "rx-mode": "Dual RX, respond",
  "squelch": 3
}"#;

fn ladder5_settings() -> Value {
    let text = match std::env::var("K5_SETTINGS") {
        Ok(path) => std::fs::read_to_string(path).unwrap(),
        Err(_) => LADDER5.to_string(),
    };
    serde_json::from_str(&text).unwrap()
}

/// L5: the settings file, with what each key is on the radio now and will be.
/// A key that would not change proves nothing, so it is called out.
/// Menu numbers on the v0.22 RELEASE build (`egzumer_v0.22.packed.bin`:
/// FM radio, VOX, DTMF calling, audio bar and AM fix in; NOAA, voice and alarm
/// out — what BUILD_OPTIONS 0x1FF0 = `89 13` on Tim's radio said), counted from
/// `ui/menu.c` MenuList. A custom build numbers them differently.
const MENU_NO: [(&str, u8); 39] = [
    ("SList", 19), ("SList1", 20), ("SList2", 21), ("ScnRev", 22), ("F1Shrt", 23),
    ("F1Long", 24), ("F2Shrt", 25), ("F2Long", 26), ("M Long", 27), ("KeyLck", 28),
    ("TxTOut", 29), ("BatSav", 30), ("Mic", 31), ("MicBar", 32), ("ChDisp", 33),
    ("POnMsg", 34), ("BatTxt", 35), ("BackLt", 36), ("BLMin", 37), ("BLMax", 38),
    ("BltTRX", 39), ("Beep", 40), ("Roger", 41), ("STE", 42), ("RP STE", 43),
    ("1 Call", 44), ("ANI ID", 45), ("UPCode", 46), ("DWCode", 47), ("D ST", 49),
    ("D Resp", 50), ("D Hold", 51), ("D Prel", 52), ("D Live", 55), ("AM Fix", 56),
    ("VOX", 57), ("RxMode", 59), ("Sql", 60), ("BatTyp", 68),
];

fn menu_no(menu: &str) -> u8 {
    MENU_NO.iter().find(|(m, _)| *m == menu).map_or(0, |&(_, n)| n)
}

fn settings_plan(base: &[u8], settings: &Value) -> Vec<String> {
    let before = decode_with(EGZUMER.fields, base);
    let mut fields: Vec<_> = EGZUMER.fields.iter().collect();
    fields.sort_by_key(|f| menu_no(f.menu));
    let mut out = Vec::new();
    for f in fields {
        let Some(v) = settings.get(f.key) else { continue };
        let was = &before[f.key];
        out.push(format!(
            "{:>2} {:<8} {:<22} {was} -> {v}{}",
            menu_no(f.menu),
            f.menu,
            f.label,
            if was == v { "   ⚠ UNCHANGED — proves nothing" } else { "" }
        ));
    }
    out
}

// ---- at the radio (ignored; ONE operation each) -------------------------

#[test]
#[ignore = "writes to a real UV-K5 running egzumer"]
fn l1_identity() {
    let mut p = open_port(&env("K5_PORT")).unwrap();
    identity_write(&mut *p);
}

#[test]
#[ignore = "writes to a real UV-K5 running egzumer"]
fn l2_one_name() {
    let mut p = open_port(&env("K5_PORT")).unwrap();
    let base = read_and_save(&mut *p, "l2-onename");
    let name = std::env::var("K5_NAME").unwrap_or_else(|_| "LADDER2".into());
    write_verify_reset(&mut *p, &one_name_image(&base, &name), Some(&base));
}

/// L3: a real codeplug from the dev database through `program_codeplug` — the
/// exact trait call the app makes.
#[tokio::test]
#[ignore = "writes to a real UV-K5 running egzumer"]
async fn l3_program() {
    let db = env("CPM_DEV_DB");
    let codeplug_id: i64 = env("CPM_CODEPLUG").parse().unwrap();
    let copy = std::env::temp_dir().join("uvk5e_l3.sqlite3");
    std::fs::copy(&db, &copy).expect("copy dev db");
    let pool = sqlx::SqlitePool::connect(&format!("sqlite:{}", copy.display()))
        .await
        .unwrap();
    crate::seed::seed_radio_models(&pool).await.unwrap();
    let model: RadioModel = sqlx::query_as("SELECT * FROM radio_models WHERE model = ?")
        .bind(MODEL)
        .fetch_one(&pool)
        .await
        .unwrap();
    let groups = resolve_codeplug_groups(&pool, codeplug_id).await.unwrap();
    let mut seen = HashSet::new();
    let channels: Vec<_> = groups
        .iter()
        .flat_map(|g| g.channels.iter().cloned())
        .filter(|c| seen.insert(c.id))
        .collect();
    let expanded = expand_for_export(&pool, channels).await.unwrap();
    let included: Vec<_> = expanded
        .iter()
        .filter(|ec| exclusion_reason(&ec.channel, &model).is_none())
        .collect();
    let names = expanded_names(included.iter().copied(), &model);
    let slots: Vec<SlotChannel> = included
        .into_iter()
        .zip(names)
        .enumerate()
        .map(|(slot, (ec, name))| SlotChannel { slot, name, channel: ec.channel.clone() })
        .take(200)
        .collect();
    program(&model, &slots, "ladder3");
}

#[tokio::test]
#[ignore = "writes to a real UV-K5 running egzumer"]
async fn l4_band_probe() {
    let model = seeded_model().await;
    program(&model, &probe_slots(&model), "ladder4");
}

fn program(model: &RadioModel, slots: &[SlotChannel], label: &str) {
    let dir = dir();
    let req = ImageProgramRequest {
        model,
        channels: slots,
        settings: None,
        banks: &[],
        zones: &[],
        memory_options: &Default::default(),
        backup_dir: &dir,
        label,
    };
    let r = DRIVER.program_codeplug(&env("K5_PORT"), &req).expect("program");
    println!(
        "written {} · cleared {} · verified {:?} · blocks {}",
        r.channels_written,
        r.slots_cleared,
        r.verified,
        r.windows_written.join(" ")
    );
    if let Some(n) = &r.note {
        println!("NOTE: {n}");
    }
    println!("backup -> {}", r.backup_path);
    for d in &r.channels {
        println!(
            "{:4} {:<10} {:>10.5} {:>8} {:<4} {}",
            d.index,
            d.name,
            d.rx_mhz,
            d.shift.as_deref().unwrap_or(""),
            d.mode.as_deref().unwrap_or(""),
            d.tone
        );
    }
}

/// L5: a settings profile through `write_settings` — the exact trait call the
/// profile editor's Write makes.
#[test]
#[ignore = "writes to a real UV-K5 running egzumer"]
fn l5_settings() {
    let settings = ladder5_settings();
    let r = DRIVER
        .write_settings(&env("K5_PORT"), &settings, SCHEMA, &dir())
        .unwrap();
    let base = std::fs::read(&r.backup_path).unwrap();
    settings_plan(&base, &settings).iter().for_each(|l| println!("{l}"));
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
#[test]
#[ignore = "writes to a real UV-K5 running egzumer"]
fn restore() {
    let image = std::fs::read(env("K5_IMG")).unwrap();
    DRIVER.restore_image(&env("K5_PORT"), &image).unwrap();
    println!("restored {} bytes, read back matched below 0x1D00, reset sent", image.len());
}

/// The L5 plan against a capture, with no radio: what each key is now and
/// will become. Run it on the post-flash capture before L5. K5_IMG=…
#[test]
#[ignore = "needs a capture"]
fn l5_preview() {
    let image = std::fs::read(env("K5_IMG")).unwrap();
    let settings = ladder5_settings();
    settings_plan(&image[..IMAGE_SIZE], &settings).iter().for_each(|l| println!("{l}"));
}

// ---- dry runs: every step against the simulated radio -------------------

#[cfg(test)]
mod dry_run {
    use super::*;
    use crate::radios::fake_port::FakePort;
    use crate::radios::quansheng_uvk5::memory::{decode_sample_for, ATTR_BASE};
    use crate::radios::quansheng_uvk5::protocol::tests::FakeK5;
    use crate::radios::quansheng_uvk5::protocol::WRITE_END;
    use crate::radios::quansheng_uvk5::{apply_settings, build_image};

    fn radio() -> FakePort<FakeK5> {
        FakePort::new(FakeK5::new("EGZUMER v0.22"))
    }

    #[test]
    fn l1_writes_every_block_below_calibration_and_changes_nothing() {
        let mut port = radio();
        let before = port.radio.image.clone();
        let sent = identity_write(&mut port);
        assert_eq!(sent.len(), WRITE_END / 0x80);
        assert_eq!(port.radio.image, before);
        assert_eq!(port.radio.resets, 1);
    }

    #[test]
    fn l1_refuses_a_radio_still_on_stock() {
        let mut port = FakePort::new(FakeK5::new("2.01.32"));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| identity_write(&mut port)));
        assert!(r.is_err());
        assert!(port.radio.writes.is_empty(), "nothing written");
    }

    #[test]
    fn l2_moves_one_name_cell_in_one_block() {
        let mut port = radio();
        let (_, base) = read_image(&mut port, &mut |_, _| {}).unwrap();
        let image = one_name_image(&base, "LADDER2");
        assert_eq!(&image[NAME_BASE..NAME_BASE + NAME_CELL], b"LADDER2\0\0\0\0\0\0\0\0\0");
        let diff: Vec<usize> = (0..IMAGE_SIZE).filter(|&i| image[i] != base[i]).collect();
        assert!(diff.iter().all(|&i| (NAME_BASE..NAME_BASE + NAME_CELL).contains(&i)));
        let sent = write_verify_reset(&mut port, &image, Some(&base));
        assert_eq!(sent, vec![0x0F00]);
    }

    /// The L4 file, against the seeded model exactly as the app builds it.
    /// Predictions: every probe stored; 136.5 and 136.995 in band 1 (stock
    /// would say 2) and receive-only (egzumer TX starts at 137); 137.0 in band
    /// 2; 223.5 receive-only; USB as modulation 2; the control transmits.
    #[tokio::test]
    async fn l4_probe_file_holds_its_predictions() {
        let model = seeded_model().await;
        let slots = probe_slots(&model);
        let mut port = radio();
        let (_, base) = read_image(&mut port, &mut |_, _| {}).unwrap();
        let image = build_image(&EGZUMER, &model, &slots, &base).unwrap();
        let d = decode_sample_for(EGZUMER.layout, &image);
        assert_eq!(d.len(), PROBES.len());
        for (s, (f, _, mode)) in d.iter().zip(PROBES) {
            assert!((s.rx_mhz - f).abs() < 1e-6, "{f}");
            assert_eq!(s.mode.as_deref(), Some(mode), "{f}");
        }
        let band = |slot: usize| image[ATTR_BASE + slot] & 0x0F;
        assert_eq!((band(3), band(4), band(5)), (1, 1, 2), "136.5 / 136.995 / 137.0");
        let rx_only: Vec<f64> = d
            .iter()
            .filter(|s| s.shift.as_deref() == Some("RX-only"))
            .map(|s| s.rx_mhz)
            .collect();
        assert_eq!(rx_only, [50.0, 75.995, 108.0, 136.5, 136.995, 223.5, 350.0, 599.995]);
        assert_eq!(image[11 * 16 + 0x0B] >> 4, 2, "USB");
        assert_eq!(d[12].shift.as_deref(), Some(""), "the control transmits");
    }

    /// The L5 file applies cleanly to the settings page of Tim's radio as
    /// capture A read it (2026-11-30, just flashed to v0.22, before any egzumer
    /// menu was saved), every key moves, and the backlight pair passes the
    /// min-below-max check.
    #[test]
    fn l5_settings_file_applies_and_moves_every_key() {
        let settings: Value = serde_json::from_str(LADDER5).unwrap();
        let mut img = vec![0xFF; IMAGE_SIZE];
        img[0x0E70..0x0E80].copy_from_slice(&[
            0x00, 0x07, 0x02, 0x01, 0x00, 0x00, 0x05, 0x02, 0xFF, 0x02, 0x00, 0x04, 0x01, 0x05,
            0x01, 0x01,
        ]);
        img[0x0E90..0x0E98].copy_from_slice(&[0x01, 0x04, 0x08, 0x01, 0x06, 0x01, 0x00, 0x01]);
        img[0x0EA8..0x0EAD].copy_from_slice(&[0x01, 0x00, 0x00, 0x01, 0xFF]);
        img[0x0F40..0x0F48].copy_from_slice(&[0x00, 0x01, 0x00, 0x01, 0x01, 0x01, 0x01, 0xFF]);
        // Capture B is to set RX Mode to CROSS BAND first (TX VFO is B).
        img[0x0E7A] = 2;
        img[0x0E7C] = 0;
        let plan = settings_plan(&img, &settings);
        assert!(plan.iter().all(|l| !l.contains("UNCHANGED")), "{plan:#?}");
        let base = img.clone();
        let (n, notes) = apply_settings(&EGZUMER, &mut img, &settings).unwrap();
        assert_eq!((n, notes.len()), (settings.as_object().unwrap().len(), 0));
        let after = decode_with(EGZUMER.fields, &img);
        for (k, v) in settings.as_object().unwrap() {
            assert_eq!(&after[k.as_str()], v, "{k}");
        }
        let blocks: HashSet<usize> = (0..IMAGE_SIZE)
            .filter(|&i| img[i] != base[i])
            .map(|i| i & !0x7F)
            .collect();
        // 0x0E70.. / 0x0E90.. (beep, M long) / 0x0F18.. and 0x0F47: the three
        // blocks of the settings page, nothing else.
        assert_eq!(blocks, HashSet::from([0x0E00, 0x0E80, 0x0F00]), "only the settings page");
    }
}
