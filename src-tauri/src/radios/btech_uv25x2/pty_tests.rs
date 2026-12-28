//! The family's sessions over the operating system's own serial layer (#168).
//!
//! `fake_tests` replaces the port; here the driver runs unchanged, with its real
//! pauses and time-outs, on one end of a pseudo-terminal pair, and the mock radio
//! is on the other at 9600 baud with the delays recorded from a real KT8900D
//! (CHIRP issue 4269): half a second to answer the magic, 20-30 ms for a block.
//! What that adds is what a mock port hides: partial reads, time-outs as they
//! really fall, a radio restarting, a cable pulled in the middle.
//!
//! A pseudo-terminal has no baud rate, so `open_port` is not covered.
//! ⚠ The radio is still ours; nothing here says what a real one does.
//!
//! The longest takes over a minute, so these are run by hand:
//!
//! ```sh
//! cargo test --lib btech_uv25x2::pty -- --ignored --nocapture
//! ```

use std::io::{ErrorKind, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serialport::TTYPort;

use super::fake_tests::FakeMobile;
use super::*;
use crate::radios::fake_port::FakeRadio;

#[derive(Clone, Copy, Default)]
struct Manner {
    /// Deaf this long after each opening of the port.
    boot: Duration,
    /// Hang up after this many bytes sent to the host in all.
    dies_after: Option<usize>,
    /// Stop answering after this many blocks are written.
    silent_after: Option<usize>,
}

const BYTE: Duration = Duration::from_micros(1_000_000 / 960);

fn radio(mut p: TTYPort, r: Arc<Mutex<FakeMobile>>, sent: Arc<Mutex<usize>>, how: Manner) {
    p.set_timeout(Duration::from_millis(5)).unwrap();
    let (start, mut pending, mut buf) = (Instant::now(), Vec::new(), [0u8; 256]);
    loop {
        match p.read(&mut buf) {
            Ok(n) if start.elapsed() >= how.boot => pending.extend_from_slice(&buf[..n]),
            Ok(_) => continue,
            Err(e) if e.kind() == ErrorKind::TimedOut => continue,
            // The driver closed its end.
            Err(_) => return,
        }
        loop {
            let (mut out, magic) = (Vec::new(), pending.first() == Some(&0x55));
            let used = r.lock().unwrap().step(&pending, &mut out);
            if used == 0 {
                break;
            }
            pending.drain(..used);
            // The request's own time on the wire, then the radio's.
            std::thread::sleep(BYTE * used as u32 + Duration::from_millis(if magic { 460 } else { 22 }));
            if how.silent_after.is_some_and(|n| r.lock().unwrap().writes.len() > n) {
                continue;
            }
            let from = Instant::now();
            for (i, piece) in out.chunks(7).enumerate() {
                std::thread::sleep((BYTE * (i as u32 * 7 + piece.len() as u32)).saturating_sub(from.elapsed()));
                if p.write_all(piece).is_err() {
                    return;
                }
                let mut n = sent.lock().unwrap();
                *n += piece.len();
                if how.dies_after.is_some_and(|max| *n > max) {
                    return;
                }
            }
        }
    }
}

struct Rig {
    radio: Arc<Mutex<FakeMobile>>,
    sent: Arc<Mutex<usize>>,
    how: Manner,
}

fn rig(v: &'static Variant, how: Manner) -> Rig {
    REAL_TIME.set(true);
    Rig { radio: Arc::new(Mutex::new(FakeMobile::new(v))), sent: Arc::default(), how }
}

impl Rig {
    fn open(&self) -> Result<Box<dyn SerialPort>, String> {
        let (master, mut port) = TTYPort::pair().map_err(|e| e.to_string())?;
        port.set_timeout(TIMEOUT).unwrap(); // as `open_port`
        self.radio.lock().unwrap().hang_up();
        let (r, sent, how) = (self.radio.clone(), self.sent.clone(), self.how);
        std::thread::spawn(move || radio(master, r, sent, how));
        Ok(Box::new(port))
    }
}

fn whole_program(v: &'static Variant, model: &str, how: Manner) {
    let rig = rig(v, how);
    let seed = crate::seed::test_model(model);
    let channels: Vec<SlotChannel> = (0..CHANNEL_COUNT)
        .map(|slot| SlotChannel {
            slot,
            name: format!("CH {slot}"),
            channel: Channel { rx_freq: 146.0 + slot as f64 * 0.005, mode: Some("FM".into()), ..Default::default() },
        })
        .collect();
    let settings = serde_json::json!({"settings.sql": "7"});
    let schema = crate::seed::btech_uv25x2_family_schema(v.key);
    let dir = std::env::temp_dir().join(format!("uv25x2-pty-{}-{}", v.key, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let before = rig.radio.lock().unwrap().mem.clone();
    let start = Instant::now();
    let report = program(
        v,
        &mut || rig.open(),
        &ImageProgramRequest {
            model: &seed,
            channels: &channels,
            settings: Some((&settings, schema)),
            banks: &[],
            zones: &[],
            memory_options: &Default::default(),
            backup_dir: &dir,
            label: "pty",
        },
    )
    .unwrap();
    println!("{model}: 200 channels programmed and read back in {:?}", start.elapsed());
    assert_eq!(report.verified, Some(true), "{:?}", report.note);
    assert_eq!((report.channels_written, report.settings_written), (200, Some(1)));
    assert_eq!(report.channels.len(), 200);
    assert_eq!(std::fs::read(&report.backup_path).unwrap(), before, "the backup is the radio as it was");
    let r = rig.radio.lock().unwrap();
    assert_eq!((r.opened, r.mem[0x0E02]), (3, 7));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore]
fn a_full_radio_programs_at_real_speed() {
    whole_program(&VARIANT, "UV-25X2", Manner::default());
}

/// The slow reader, on a radio that restarts whenever its port opens.
#[test]
#[ignore]
fn a_full_kt8900d_that_restarts_on_every_opening() {
    let how = Manner { boot: Duration::from_secs(6), ..Default::default() };
    whole_program(&crate::radios::qyt_kt8900d::VARIANT, "KT8900D", how);
}

#[test]
#[ignore]
fn a_cable_pulled_while_reading_ends_soon_and_says_where() {
    let rig = rig(&VARIANT, Manner { dies_after: Some(3000), ..Default::default() });
    let start = Instant::now();
    let e = read_session(&mut || rig.open(), &VARIANT).unwrap_err();
    println!("{e}");
    assert!(e.contains("reading the block at 0x") || e.contains("serial write failed"), "{e}");
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
#[ignore]
fn a_radio_that_stops_answering_mid_write_stops_the_write() {
    let rig = rig(&VARIANT, Manner { silent_after: Some(20), ..Default::default() });
    let base = rig.radio.lock().unwrap().mem.clone();
    let mut image = base.clone();
    for at in (0..0x0C80).step_by(16) {
        image[at] ^= 1;
    }
    let e = write_changed(&mut || rig.open(), &VARIANT, &base, &image, |e| format!("HINT {e}")).unwrap_err();
    println!("{e}");
    assert!(e.starts_with("HINT") && e.contains("no acknowledgement for the block at 0x0140"), "{e}");
    assert_eq!(rig.radio.lock().unwrap().writes.len(), 21, "nothing after the unanswered block");
}

#[test]
#[ignore]
fn a_radio_that_is_off_is_given_up_on() {
    let rig = rig(&VARIANT, Manner { boot: Duration::from_secs(3600), ..Default::default() });
    let start = Instant::now();
    let e = read_session(&mut || rig.open(), &VARIANT).unwrap_err();
    println!("{e} after {:?}", start.elapsed());
    assert!(e.contains("no response"), "{e}");
    assert!((10..25).contains(&start.elapsed().as_secs()));
}
