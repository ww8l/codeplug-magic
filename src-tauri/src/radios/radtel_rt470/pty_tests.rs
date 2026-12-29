//! The family's sessions over the operating system's own serial layer (#168).
//!
//! `fake_tests` replaces the port; here the driver runs unchanged, with its real
//! pauses and time-outs, on one end of a pseudo-terminal pair, and the mock radio
//! is on the other at 57600 baud with the delays recorded from a real A36plus:
//! 59 ms to answer the ident, 90 ms for a block that erases a sector and 15 ms for
//! any other. What that adds is what a mock port hides: partial reads, time-outs as
//! they really fall, a radio restarting, a cable pulled in the middle.
//!
//! A pseudo-terminal has no baud rate, so `open_port` is not covered.
//! ⚠ The radio is still ours; nothing here says what a real one does.
//!
//! These take real time, so they are run by hand:
//!
//! ```sh
//! cargo test --lib radtel_rt470::pty -- --ignored --nocapture
//! ```

use std::io::{ErrorKind, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serialport::TTYPort;

use super::fake_tests::FakeRt470;
use super::*;
use crate::radios::fake_port::FakeRadio;

#[derive(Clone, Copy, Default)]
struct Manner {
    /// Deaf from the start.
    off: bool,
    /// Deaf this long after every `E`, as a radio that restarts.
    boot: Duration,
    /// Hang up after this many bytes sent to the host.
    dies_after: Option<usize>,
    /// Stop answering after this many blocks are written.
    silent_after: Option<usize>,
}

const BYTE: Duration = Duration::from_micros(1_000_000 / 5760);

fn radio(mut p: TTYPort, r: Arc<Mutex<FakeRt470>>, how: Manner) {
    p.set_timeout(Duration::from_millis(5)).unwrap();
    let (mut deaf_until, mut sent, mut pending, mut buf) = (Instant::now(), 0, Vec::new(), [0u8; 256]);
    loop {
        match p.read(&mut buf) {
            Ok(n) if !how.off && Instant::now() >= deaf_until => pending.extend_from_slice(&buf[..n]),
            Ok(_) => continue,
            Err(e) if e.kind() == ErrorKind::TimedOut => continue,
            // The driver closed its end.
            Err(_) => return,
        }
        loop {
            let (mut out, head) = (Vec::new(), pending.get(..4).map(<[u8]>::to_vec));
            let first = pending.first().copied();
            let used = r.lock().unwrap().step(&pending, &mut out);
            if used == 0 {
                break;
            }
            pending.drain(..used);
            let think = match (first, head) {
                (Some(b'P'), _) => 59,
                (Some(b'W'), Some(h)) if h[1] & 0x0F == 0 && h[2] == 0 && h[1] != 0x80 && h[1] != 0x90 => 90,
                (Some(b'W'), _) => 15,
                _ => 2,
            };
            // The request's own time on the wire, then the radio's.
            std::thread::sleep(BYTE * used as u32 + Duration::from_millis(think));
            if how.silent_after.is_some_and(|n| r.lock().unwrap().writes.len() > n) {
                continue;
            }
            let from = Instant::now();
            for (i, piece) in out.chunks(7).enumerate() {
                std::thread::sleep((BYTE * (i as u32 * 7 + piece.len() as u32)).saturating_sub(from.elapsed()));
                if p.write_all(piece).is_err() {
                    return;
                }
                sent += piece.len();
                if how.dies_after.is_some_and(|max| sent > max) {
                    return;
                }
            }
            if first == Some(b'E') {
                deaf_until = Instant::now() + how.boot;
                pending.clear();
            }
        }
    }
}

fn rig(v: &Variant, how: Manner) -> (Arc<Mutex<FakeRt470>>, TTYPort) {
    // Opening a pair is not thread-safe.
    static ONE: Mutex<()> = Mutex::new(());
    let pair = ONE.lock().unwrap();
    let (master, mut port) = TTYPort::pair().unwrap();
    drop(pair);
    port.set_timeout(TIMEOUT).unwrap(); // as `open_port`
    let r = Arc::new(Mutex::new(FakeRt470::new(v)));
    let far = r.clone();
    std::thread::spawn(move || radio(master, far, how));
    (r, port)
}

/// Every memory and one setting, then a restore of the backup it took.
fn whole_program(v: &'static Variant, how: Manner) {
    let (radio, mut port) = rig(v, how);
    let seed = crate::seed::test_model(v.short);
    let channels: Vec<SlotChannel> = (0..v.channels)
        .map(|slot| SlotChannel {
            slot,
            name: format!("CH {slot}"),
            channel: Channel { rx_freq: 146.0 + slot as f64 * 0.005, mode: Some("FM".into()), ..Default::default() },
        })
        .collect();
    let settings = serde_json::json!({"sql": "7", "pttid/0.code": "123", "anicodes/0.code": "321"});
    let dir = std::env::temp_dir().join(format!("rt470-pty-{}-{}-{}", v.key, how.boot.as_secs(), std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let before = radio.lock().unwrap().mem.clone();
    let start = Instant::now();
    let req = ImageProgramRequest {
        model: &seed,
        channels: &channels,
        settings: Some((&settings, crate::seed::rt470_family_schema(v.key))),
        banks: &[],
        zones: &[],
        memory_options: &Default::default(),
        backup_dir: &dir,
        label: "pty",
    };
    let report = program_on(&mut port, v, &req, SETTLE).unwrap();
    println!("{}: {} channels programmed and read back in {:?}", v.short, v.channels, start.elapsed());
    assert_eq!(report.verified, Some(true), "{:?}", report.note);
    assert_eq!((report.channels_written, report.settings_written), (v.channels, Some(3)));
    assert_eq!(report.channels.len(), v.channels);
    let backup = std::fs::read(&report.backup_path).unwrap();
    assert_eq!(backup, before[..v.image_len], "the backup is the radio as it was");
    assert_eq!(radio.lock().unwrap().mem[0x9000], 7);

    std::thread::sleep(SETTLE);
    handshake_with_retry(&mut port, v).unwrap();
    upload_regions(&mut port, &backup, v.regions).unwrap();
    std::thread::sleep(SETTLE);
    let (ok, note) = verify_after_write(&mut port, v, &backup, v.regions).unwrap();
    assert!(ok, "{note:?}");
    assert!(radio.lock().unwrap().mem == before, "the restore put every byte back");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore]
fn every_model_programs_full_and_restores_at_real_speed() {
    std::thread::scope(|s| {
        for v in FAMILY {
            s.spawn(move || whole_program(v, Manner::default()));
        }
    });
}

/// The RT-900 restarts on `E`; whether these do is not known.
#[test]
#[ignore]
fn a_radio_that_restarts_after_each_session() {
    whole_program(&VARIANT, Manner { boot: Duration::from_secs(8), ..Default::default() });
}

#[test]
#[ignore]
fn a_cable_pulled_while_reading_ends_soon_and_says_where() {
    let (_radio, mut port) = rig(&VARIANT, Manner { dies_after: Some(3000), ..Default::default() });
    let start = Instant::now();
    handshake(&mut port, &VARIANT).unwrap();
    let e = download(&mut port, &VARIANT).unwrap_err();
    println!("{e}");
    assert!(e.contains("reading radio address 0x") || e.contains("serial write failed"), "{e}");
    assert!(start.elapsed() < Duration::from_secs(10));
}

#[test]
#[ignore]
fn a_radio_that_stops_answering_mid_write_stops_the_write() {
    let (radio, mut port) = rig(&VARIANT, Manner { silent_after: Some(20), ..Default::default() });
    let image = vec![0u8; VARIANT.image_len];
    handshake(&mut port, &VARIANT).unwrap();
    let start = Instant::now();
    let e = upload_regions(&mut port, &image, VARIANT.regions).unwrap_err();
    println!("{e} after {:?}", start.elapsed());
    assert!(e.contains("no acknowledgement for the block at 0x0500"), "{e}");
    assert_eq!(radio.lock().unwrap().writes.len(), 21, "nothing after the unanswered block");
}

#[test]
#[ignore]
fn a_radio_that_is_off_is_given_up_on() {
    let (_radio, mut port) = rig(&VARIANT, Manner { off: true, ..Default::default() });
    let start = Instant::now();
    let e = handshake(&mut port, &VARIANT).unwrap_err();
    println!("{e} after {:?}", start.elapsed());
    assert!(e.contains("no answer"), "{e}");
    assert!((4..10).contains(&start.elapsed().as_secs()));
}
