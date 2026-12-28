//! The FT-70D's sessions over the operating system's own serial layer (#168).
//!
//! `fake_tests` replaces the port; here the driver runs unchanged, with its real
//! [`PATIENCE`], on one end of a pseudo-terminal pair, and a radio paced at
//! 38400 baud is on the other. What that adds is what a mock port hides:
//! partial reads, a full buffer, `flush`, the two-second pause and the block
//! gap as they really fall, a cable pulled in the middle.
//!
//! A pseudo-terminal has no baud rate, so `open_port` is not covered.
//! ⚠ The radio is still ours; nothing here says what an FT-70D does.
//!
//! A program takes over a minute, so these are run by hand:
//!
//! ```sh
//! cargo test --lib yaesu_ft70d::pty -- --ignored --nocapture
//! ```

use std::io::{ErrorKind, Read, Write};
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serialport::{SerialPort, TTYPort};

use super::protocol::{ACK, PATIENCE, RCV_STEP, SEND_STEP};
use super::settings::tests::img;
use super::*;
use crate::commands::export::{SlotBank, SlotChannel};
use crate::models::Channel;

const IDLE: u8 = 0;
const BAND: u8 = 1;
const MODE: u8 = 2;

/// Where the cable is pulled, counted in bytes of the transfer.
#[derive(Clone, Copy, PartialEq)]
enum Pull {
    Never,
    Reading(usize),
    Writing(usize),
}

struct Heard {
    /// When each piece of a write came, and how long it was.
    pieces: Vec<(Instant, usize)>,
    mem: Vec<u8>,
}

struct Keys(Arc<AtomicU8>);

impl Panel for Keys {
    fn say(&self, text: &str) {
        if text.contains(SEND_STEP) {
            self.0.store(BAND, SeqCst);
        }
    }
    fn wait(&self, text: &str) -> Result<(), String> {
        assert!(text.contains(RCV_STEP));
        self.0.store(MODE, SeqCst);
        // The operator's hand goes back to the mouse.
        std::thread::sleep(Duration::from_millis(300));
        Ok(())
    }
}

/// Up to `want` bytes; fewer once the line is quiet for `quiet`.
fn take(p: &mut TTYPort, want: usize, quiet: Duration, pieces: &mut Vec<(Instant, usize)>) -> Vec<u8> {
    let (mut out, mut last, mut buf) = (Vec::new(), Instant::now(), [0u8; 512]);
    while out.len() < want && last.elapsed() < quiet {
        let n = (want - out.len()).min(buf.len());
        match p.read(&mut buf[..n]) {
            Ok(k) if k > 0 => {
                out.extend_from_slice(&buf[..k]);
                last = Instant::now();
                pieces.push((last, k));
            }
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::TimedOut => {}
            Err(_) => break,
        }
    }
    out
}

fn radio(mut p: TTYPort, key: Arc<AtomicU8>, heard: Arc<Mutex<Heard>>, pull: Pull) {
    p.set_timeout(Duration::from_millis(5)).unwrap();
    loop {
        // The driver closing its end finishes the radio.
        match key.swap(IDLE, SeqCst) {
            BAND => {
                let mem = heard.lock().unwrap().mem.clone();
                std::thread::sleep(Duration::from_millis(400));
                p.write_all(&mem[..HEADER_LEN]).unwrap();
                assert_eq!(take(&mut p, 1, Duration::from_secs(5), &mut Vec::new()), [ACK]);
                let start = Instant::now();
                let mut sent = 0;
                while HEADER_LEN + sent < mem.len() {
                    if matches!(pull, Pull::Reading(n) if sent >= n) {
                        return;
                    }
                    // 3840 bytes a second, whatever the sleeps really take.
                    let due = (start.elapsed().as_secs_f64() * 3840.0) as usize;
                    let end = (HEADER_LEN + due).min(mem.len());
                    p.write_all(&mem[HEADER_LEN + sent..end]).unwrap();
                    sent = end - HEADER_LEN;
                    std::thread::sleep(Duration::from_millis(3));
                }
            }
            MODE => {
                let mut pieces = Vec::new();
                let mut got = take(&mut p, HEADER_LEN, Duration::from_secs(10), &mut pieces);
                assert_eq!(got, img()[..HEADER_LEN]);
                p.write_all(&[ACK]).unwrap();
                let rest = if let Pull::Writing(n) = pull { n } else { IMAGE_LEN - HEADER_LEN };
                got.extend(take(&mut p, rest, Duration::from_secs(4), &mut pieces));
                if pull != Pull::Never {
                    return;
                }
                let mut h = heard.lock().unwrap();
                if check_image(&got).is_ok() {
                    h.mem = got;
                }
                h.pieces = pieces;
            }
            99 => return,
            _ => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

struct Rig {
    port: TTYPort,
    keys: Keys,
    heard: Arc<Mutex<Heard>>,
    radio: Option<std::thread::JoinHandle<()>>,
}

fn rig(pull: Pull) -> Rig {
    let (master, mut port) = TTYPort::pair().unwrap();
    port.set_timeout(Duration::from_millis(200)).unwrap(); // as `open_port`
    let key = Arc::new(AtomicU8::new(IDLE));
    let heard = Arc::new(Mutex::new(Heard { pieces: Vec::new(), mem: img() }));
    let (k, h) = (key.clone(), heard.clone());
    let radio = Some(std::thread::spawn(move || radio(master, k, h, pull)));
    Rig { port, keys: Keys(key), heard, radio }
}

impl Rig {
    fn session(&mut self) -> Session<'_> {
        Session { p: &mut self.port, panel: &self.keys, patience: PATIENCE }
    }
    fn done(&mut self) {
        self.keys.0.store(99, SeqCst);
        self.radio.take().unwrap().join().unwrap();
    }
}

fn full_radio() -> (Vec<SlotChannel>, Vec<SlotBank>) {
    let channels = (0..CHANNEL_COUNT)
        .map(|slot| SlotChannel {
            slot,
            name: format!("M{slot}"),
            channel: Channel {
                id: slot as i64 + 1,
                rx_freq: 430.0 + slot as f64 * 0.0125,
                mode: Some("FM".into()),
                dcs_polarity: "NN".into(),
                ..Default::default()
            },
        })
        .collect();
    let banks = (0..24).map(|b| SlotBank { name: format!("B{b}"), slots: (b * 37..(b + 1) * 37).collect() }).collect();
    (channels, banks)
}

fn program(rig: &mut Rig, name: &str) -> (Result<CodeplugProgramReport, String>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("cpm-ft70d-pty-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (channels, banks) = full_radio();
    let req = ImageProgramRequest {
        model: &crate::seed::test_model("FT-70D"),
        channels: &channels,
        settings: None,
        banks: &banks,
        zones: &[],
        memory_options: crate::radios::driver::no_memory_options(),
        backup_dir: &dir,
        label: name,
    };
    (rig.session().program(&req), dir)
}

#[test]
#[ignore = "real time: over a minute"]
fn a_full_radio_is_programmed_and_restored_at_line_speed() {
    let mut r = rig(Pull::Never);
    let (report, dir) = program(&mut r, "full");
    let report = report.unwrap();
    assert_eq!((report.channels_written, report.verified), (CHANNEL_COUNT, Some(true)), "{:?}", report.note);
    let backup = std::fs::read(&report.backup_path).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    assert!(backup == img());
    {
        let h = r.heard.lock().unwrap();
        assert!(h.mem != img());
        let first = h.pieces.iter().scan(0, |n, p| { *n += p.1; Some((*n, p.0)) }).find(|(n, _)| *n > HEADER_LEN).unwrap().1;
        let (start, end) = (h.pieces[0].0, h.pieces.last().unwrap().0);
        println!(
            "write: first block {} ms after the header; 65217 bytes in {:.1} s, {:.1} ms a block",
            (first - start).as_millis(),
            (end - first).as_secs_f64(),
            (end - first).as_secs_f64() * 1000.0 / 1019.0
        );
        assert!(first - start >= PATIENCE.settle);
        // Never faster than ADMS-10's 15 ms a block.
        assert!((end - first).as_secs_f64() * 1000.0 / 1019.0 >= 15.0);
    }
    r.session().restore(&backup).unwrap();
    assert!(r.heard.lock().unwrap().mem == backup);
    r.done();
}

#[test]
#[ignore = "real time"]
fn a_cable_pulled_during_the_backup_writes_nothing() {
    let mut r = rig(Pull::Reading(20_000));
    let (e, dir) = program(&mut r, "pullread");
    let e = e.unwrap_err();
    println!("pulled while reading: {e}");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "no half backup is left behind");
    std::fs::remove_dir_all(dir).unwrap();
    assert!(r.heard.lock().unwrap().mem == img());
}

#[test]
#[ignore = "real time"]
fn a_cable_pulled_during_the_write_says_so_and_names_the_backup() {
    let mut r = rig(Pull::Writing(20_000));
    let (e, dir) = program(&mut r, "pullwrite");
    let e = e.unwrap_err();
    println!("pulled while writing: {e}");
    assert!(e.contains("partly written") && e.contains("a mix of") && e.contains("prewrite"), "{e}");
    let backup = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    assert!(std::fs::read(backup).unwrap() == img());
    std::fs::remove_dir_all(dir).unwrap();
}
