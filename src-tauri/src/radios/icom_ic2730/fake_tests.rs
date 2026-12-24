//! The whole write path — backup, build, settings, upload, read-back — against
//! a fake IC-2730 that speaks CHIRP's protocol (`protocol::tests::FakeIc2730`).
//!
//! ⚠ What this proves is that the session follows CHIRP's sequence and that
//! every byte built is the byte sent. It proves nothing about the radio.

use std::time::Duration;

use serde_json::json;

use super::protocol::tests::FakeIc2730;
use super::real_images::{chirp_a, chirp_e};
use super::*;
use crate::commands::export::{SlotBank, SlotChannel};
use crate::models::Channel;
use crate::radios::fake_port::FakePort;
use crate::seed::ICOM_IC2730_SCHEMA;

struct FakeLink {
    m: &'static Model,
    port: FakePort<FakeIc2730>,
}

impl FakeLink {
    fn new(m: &'static Model, image: &[u8]) -> Self {
        FakeLink { m, port: FakePort::new(FakeIc2730::new(m, image[..IMAGE_LEN].to_vec())) }
    }
}

impl Link for FakeLink {
    fn read(&mut self) -> Result<Vec<u8>, String> {
        protocol::identify(&mut self.port, self.m)?;
        protocol::download(&mut self.port, self.m)
    }

    fn write(&mut self, image: &[u8]) -> Result<(), String> {
        protocol::identify(&mut self.port, self.m)?;
        protocol::upload(&mut self.port, self.m, image)
    }
}

const NO_WAIT: Duration = Duration::ZERO;

fn tmp() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ic2730-fake-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn model() -> RadioModel {
    RadioModel { memory_channels: Some(1000), ..Default::default() }
}

fn slot(n: usize, name: &str, f: impl FnOnce(&mut Channel)) -> SlotChannel {
    let mut c = Channel { id: n as i64, rx_freq: 146.52, dcs_polarity: "NN".into(), ..Default::default() };
    f(&mut c);
    SlotChannel { slot: n, name: name.into(), channel: c }
}

#[test]
fn a_program_backs_up_then_writes_channels_banks_and_settings_and_verifies() {
    for (m, file) in [(&IC2730A, chirp_a()), (&IC2730E, chirp_e())] {
        let original = file[..IMAGE_LEN].to_vec();
        let mut link = FakeLink::new(m, &original);
        let dir = tmp();
        let channels = vec![
            slot(0, "W8ABC", |c| {
                c.rx_freq = 146.94;
                c.tx_freq = Some(146.34);
                c.tone_mode = Some("Tone".into());
                c.ctcss_uplink = Some(100.0);
            }),
            slot(1, "DSTAR", |c| c.rx_freq = 145.3875),
            slot(2, "UHF", |c| {
                c.rx_freq = 444.1;
                c.tx_freq = Some(449.1);
                c.mode = Some("NFM".into());
            }),
        ];
        let banks = vec![SlotBank { name: "Local".into(), slots: vec![0, 2] }];
        let profile = json!({ "tot": "3 min", "beeplv": "2", "name": true });
        let req = ImageProgramRequest {
            model: &model(),
            channels: &channels,
            settings: Some((&profile, ICOM_IC2730_SCHEMA)),
            banks: &banks,
            zones: &[],
            label: "My Codeplug",
            memory_options: &Default::default(),
            backup_dir: &dir,
        };
        let report = program(m, &mut link, &req, NO_WAIT).unwrap();
        assert_eq!(report.verified, Some(true), "{:?}", report.note);
        assert_eq!((report.channels_written, report.banks_written, report.settings_written), (3, 1, Some(3)));
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        // The backup is the radio as it was.
        let backup = std::fs::read(&report.backup_path).unwrap();
        assert_eq!(backup, original);
        assert!(report.backup_path.contains(&format!("{}-prewrite-my-codeplug-", m.file_prefix)));
        // The radio now holds the build.
        let held = &link.port.radio.image;
        assert_eq!(link.port.radio.writes, 1);
        assert_eq!(memory::read_record(held, 0).name(), "W8ABC");
        assert_eq!(memory::read_bank(held, 2), Some((0, 1)));
        assert_eq!(memory::bank_name(held, 0), "Local");
        assert!(!memory::is_used(held, 3));
        assert_eq!((held[0x5008], held[0x5034], held[0x502B]), (2, 2, 1));
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn a_settings_write_that_changes_nothing_sends_nothing() {
    let mut link = FakeLink::new(&IC2730A, &chirp_a());
    let dir = tmp();
    let values = settings::decode_settings(&chirp_a(), ICOM_IC2730_SCHEMA).unwrap();
    let r = write_settings(&IC2730A, &mut link, &values, ICOM_IC2730_SCHEMA, &dir, NO_WAIT).unwrap();
    assert_eq!(link.port.radio.writes, 0);
    assert!(r.note.unwrap().contains("nothing was written"));

    let r = write_settings(&IC2730A, &mut link, &json!({ "fan": "FAST" }), ICOM_IC2730_SCHEMA, &dir, NO_WAIT).unwrap();
    assert_eq!((r.fields_written, r.verified, link.port.radio.writes), (1, Some(true), 1));
    assert_eq!(link.port.radio.image[0x5014] & 0x0F, 2);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_chirp_file_restores_to_its_own_model_only() {
    // CHIRP's E file onto a radio holding the A image's bytes.
    let mut link = FakeLink::new(&IC2730E, &chirp_a());
    restore(&IC2730E, &mut link, &chirp_e(), NO_WAIT).unwrap();
    assert_eq!(link.port.radio.image, chirp_e()[..IMAGE_LEN].to_vec());

    let mut link = FakeLink::new(&IC2730A, &chirp_a());
    let e = restore(&IC2730A, &mut link, &chirp_e(), NO_WAIT).unwrap_err();
    assert!(e.contains("IC-2730E"), "{e}");
    assert_eq!(link.port.radio.writes, 0);
}

#[test]
fn a_refused_clone_names_the_backup() {
    let mut link = FakeLink::new(&IC2730A, &chirp_a());
    link.port.radio.refuse = true;
    let dir = tmp();
    let channels = vec![slot(0, "X", |_| {})];
    let req = ImageProgramRequest {
        model: &model(),
        channels: &channels,
        settings: None,
        banks: &[],
        zones: &[],
        label: "",
        memory_options: &Default::default(),
        backup_dir: &dir,
    };
    let e = program(&IC2730A, &mut link, &req, NO_WAIT).unwrap_err();
    assert!(e.contains("refused") && e.contains("ic2730a-prewrite-"), "{e}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_with_an_out_of_coverage_memory_is_never_sent() {
    let mut image = chirp_a()[..IMAGE_LEN].to_vec();
    // Memory 0 to 300.000 MHz (60000 x 5 kHz), between the two receive bands.
    image[0..3].copy_from_slice(&60_000u32.to_be_bytes()[1..]);
    let mut link = FakeLink::new(&IC2730A, &chirp_a());
    let e = restore(&IC2730A, &mut link, &image, NO_WAIT).unwrap_err();
    assert!(e.contains("memory 0") && e.contains("factory defaults"), "{e}");
    assert_eq!(link.port.radio.writes, 0);
}

/// A byte the radio rewrites by itself above the memory area (its VFO state,
/// say, around the power cycle) is not a failed write; a setting this write
/// changed that did not stick is, and so is any byte in the memory area.
#[test]
fn verification_holds_the_memory_area_and_only_what_we_changed_above_it() {
    let base = chirp_a()[..IMAGE_LEN].to_vec();
    let mut built = base.clone();
    built[0x0010] ^= 1; // a memory record we wrote
    built[0x5008] = 4; // a setting we wrote
    let mut after = built.clone();
    after[0x5070] ^= 0xFF; // the radio's own state
    after[0x5281] ^= 1; // its write counter
    assert_eq!(mismatches(&base, &built, &after), 0);
    after[0x5008] = 0;
    assert_eq!(mismatches(&base, &built, &after), 1);
    after[0x5008] = 4;
    after[0x0100] ^= 1; // a memory byte we did not change still counts
    assert_eq!(mismatches(&base, &built, &after), 1);
}
