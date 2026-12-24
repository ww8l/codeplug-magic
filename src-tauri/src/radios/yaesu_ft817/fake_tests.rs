//! The family's front-panel sessions against a mock radio (#168).
//!
//! [`MockRadio`] is the radio `scratchpad/yaesu_ft817/vm/piperadio817.ps1`
//! played to G4HFQ's FTBasicMMO, which read and wrote it for all five of
//! CHIRP's models: it does nothing until a key is pressed. [A] sends its
//! memory as `[block#][data][sum8]` frames, each after the host's `06` for the
//! one before; [C] (RX) receives frames of its own block table, answers each
//! good one `06` and a bad one `15` (and stops), and keeps what arrived only
//! once every block has. Its block table is its own model's, US block
//! included on a US radio, so the radio — not the operator — decides US or
//! export, as on the air. The test [`Panel`] presses the keys the operator is
//! told to press, when they are told.
//!
//! What it proves: the SEQUENCING of a program, a settings write, a restore
//! and a download — which key is asked for when, that the backup is the
//! radio's image, that nothing is sent before RX is asked for, that a refused
//! or unanswered block stops the write and points at the backup, that a radio
//! of another model is named rather than reported as a broken cable, that a
//! backup of the other kind (US or export) is refused before a byte is
//! written, and that the read-back compares what the radio holds.
//!
//! ⚠ What it cannot prove: the wire format or the map. It replays what CHIRP
//! and FTBasicMMO believe; they agree with each other, and nobody here has
//! put one of these radios on a cable.

use std::collections::VecDeque;
use std::io::{Read, Result as IoResult, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use serialport::{ClearBuffer, DataBits, FlowControl, Parity, Result as SpResult, SerialPort, StopBits};

use super::layout::Layout;
use super::protocol::{sum8, Patience, CLONE_MODE_STEP, RCV_STEP, SEND_STEP};
use super::settings::tests::{ft818_us, img, nd_schema};
use super::*;
use crate::commands::export::SlotChannel;
use crate::models::Channel;

const QUICK: Patience = Patience {
    first: Duration::from_millis(60),
    block: Duration::from_millis(60),
    tail: Duration::from_millis(20),
};

#[derive(Debug)]
enum Mode {
    Idle,
    Sending { frames: Vec<Vec<u8>>, next: usize },
    Receiving { blocks: Vec<usize>, n: usize, buf: Vec<u8>, got: Vec<u8> },
}

pub(crate) struct MockRadio {
    /// What the radio holds.
    pub mem: Vec<u8>,
    layout: &'static Layout,
    mode: Mode,
    inbox: VecDeque<u8>,
    /// Every key pressed, in order.
    pub presses: Vec<char>,
    /// Receives that completed.
    pub writes: usize,
    /// Answer `15` to this block of a receive.
    pub refuse_block: Option<usize>,
    /// Go silent at this block of a receive (the cable pulled).
    pub die_at: Option<usize>,
    /// Bytes the host sent while no key was pressed.
    pub ignored: usize,
}

impl MockRadio {
    fn new(layout: &'static Layout, mem: Vec<u8>) -> Self {
        assert!(layout.accepts_len(mem.len()));
        Self {
            mem,
            layout,
            mode: Mode::Idle,
            inbox: VecDeque::new(),
            presses: Vec::new(),
            writes: 0,
            refuse_block: None,
            die_at: None,
            ignored: 0,
        }
    }

    fn blocks(&self) -> Vec<usize> {
        self.layout.blocks(self.layout.is_us(&self.mem))
    }

    fn press_a(&mut self) {
        self.presses.push('A');
        let mut frames = Vec::new();
        let mut at = 0;
        for (n, len) in self.blocks().into_iter().enumerate() {
            let data = &self.mem[at..at + len];
            let mut f = vec![n as u8];
            f.extend_from_slice(data);
            f.push(sum8(data));
            frames.push(f);
            at += len;
        }
        self.inbox.extend(frames[0].iter().copied());
        self.mode = Mode::Sending { frames, next: 1 };
    }

    fn press_c(&mut self) {
        self.presses.push('C');
        self.mode = Mode::Receiving { blocks: self.blocks(), n: 0, buf: Vec::new(), got: Vec::new() };
    }

    fn hear(&mut self, bytes: &[u8]) {
        match &mut self.mode {
            Mode::Idle => self.ignored += bytes.len(),
            Mode::Sending { frames, next } => {
                for &b in bytes {
                    assert_eq!(b, 0x06, "the host only ever sends ACK during a read");
                    match frames.get(*next) {
                        Some(f) => {
                            self.inbox.extend(f.iter().copied());
                            *next += 1;
                        }
                        None => {
                            self.mode = Mode::Idle;
                            return;
                        }
                    }
                }
            }
            Mode::Receiving { blocks, n, buf, got } => {
                buf.extend_from_slice(bytes);
                while let Some(&len) = blocks.get(*n) {
                    if buf.len() < len + 2 {
                        return;
                    }
                    if self.die_at == Some(*n) {
                        self.mode = Mode::Idle;
                        return;
                    }
                    let frame: Vec<u8> = buf.drain(..len + 2).collect();
                    let good = frame[0] == *n as u8 && sum8(&frame[1..=len]) == frame[len + 1];
                    if !good || self.refuse_block == Some(*n) {
                        self.inbox.push_back(0x15);
                        self.mode = Mode::Idle;
                        return;
                    }
                    got.extend_from_slice(&frame[1..=len]);
                    self.inbox.push_back(0x06);
                    *n += 1;
                }
                // Every block arrived: the radio keeps them.
                let extra = buf.len();
                self.mem = std::mem::take(got);
                self.writes += 1;
                self.ignored += extra;
                self.mode = Mode::Idle;
            }
        }
    }
}

/// The cable: the host's side of a [`MockRadio`].
struct MockPort(Arc<Mutex<MockRadio>>);

impl Read for MockPort {
    fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
        let mut r = self.0.lock().unwrap();
        let n = buf.len().min(r.inbox.len());
        for slot in buf.iter_mut().take(n) {
            *slot = r.inbox.pop_front().unwrap();
        }
        Ok(n)
    }
}

impl Write for MockPort {
    fn write(&mut self, buf: &[u8]) -> IoResult<usize> {
        self.0.lock().unwrap().hear(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> IoResult<()> {
        Ok(())
    }
}

impl SerialPort for MockPort {
    fn name(&self) -> Option<String> {
        Some("mock".into())
    }
    fn baud_rate(&self) -> SpResult<u32> {
        Ok(9600)
    }
    fn data_bits(&self) -> SpResult<DataBits> {
        Ok(DataBits::Eight)
    }
    fn flow_control(&self) -> SpResult<FlowControl> {
        Ok(FlowControl::None)
    }
    fn parity(&self) -> SpResult<Parity> {
        Ok(Parity::None)
    }
    fn stop_bits(&self) -> SpResult<StopBits> {
        Ok(StopBits::One)
    }
    fn timeout(&self) -> Duration {
        Duration::from_millis(1)
    }
    fn set_baud_rate(&mut self, _: u32) -> SpResult<()> {
        Ok(())
    }
    fn set_data_bits(&mut self, _: DataBits) -> SpResult<()> {
        Ok(())
    }
    fn set_flow_control(&mut self, _: FlowControl) -> SpResult<()> {
        Ok(())
    }
    fn set_parity(&mut self, _: Parity) -> SpResult<()> {
        Ok(())
    }
    fn set_stop_bits(&mut self, _: StopBits) -> SpResult<()> {
        Ok(())
    }
    fn set_timeout(&mut self, _: Duration) -> SpResult<()> {
        Ok(())
    }
    fn write_request_to_send(&mut self, _: bool) -> SpResult<()> {
        Ok(())
    }
    fn write_data_terminal_ready(&mut self, _: bool) -> SpResult<()> {
        Ok(())
    }
    fn read_clear_to_send(&mut self) -> SpResult<bool> {
        Ok(true)
    }
    fn read_data_set_ready(&mut self) -> SpResult<bool> {
        Ok(true)
    }
    fn read_ring_indicator(&mut self) -> SpResult<bool> {
        Ok(false)
    }
    fn read_carrier_detect(&mut self) -> SpResult<bool> {
        Ok(true)
    }
    fn bytes_to_read(&self) -> SpResult<u32> {
        Ok(self.0.lock().unwrap().inbox.len() as u32)
    }
    fn bytes_to_write(&self) -> SpResult<u32> {
        Ok(0)
    }
    /// Drops nothing: the radio only ever sends after a key the host asked for.
    fn clear(&self, _: ClearBuffer) -> SpResult<()> {
        Ok(())
    }
    fn try_clone(&self) -> SpResult<Box<dyn SerialPort>> {
        Ok(Box::new(MockPort(self.0.clone())))
    }
    fn set_break(&self) -> SpResult<()> {
        Ok(())
    }
    fn clear_break(&self) -> SpResult<()> {
        Ok(())
    }
}

/// The operator: presses what they are told to, when they are told.
struct TestPanel {
    radio: Arc<Mutex<MockRadio>>,
    /// Click Continue without pressing [C].
    skip_c: bool,
    /// Click Cancel.
    cancel: bool,
    /// Every instruction shown, in order.
    said: Mutex<Vec<String>>,
}

impl Panel for TestPanel {
    fn say(&self, text: &str) {
        self.said.lock().unwrap().push(text.to_string());
        if text.contains(SEND_STEP) {
            self.radio.lock().unwrap().press_a();
        }
    }

    fn wait(&self, text: &str) -> Result<(), String> {
        self.said.lock().unwrap().push(text.to_string());
        if self.cancel {
            return Err("Cancelled.".into());
        }
        if text.contains(RCV_STEP) && !self.skip_c {
            self.radio.lock().unwrap().press_c();
        }
        Ok(())
    }
}

struct Rig {
    radio: Arc<Mutex<MockRadio>>,
    panel: TestPanel,
    port: MockPort,
}

fn rig(layout: &'static Layout, mem: Vec<u8>) -> Rig {
    let radio = Arc::new(Mutex::new(MockRadio::new(layout, mem)));
    Rig {
        panel: TestPanel { radio: radio.clone(), skip_c: false, cancel: false, said: Mutex::new(Vec::new()) },
        port: MockPort(radio.clone()),
        radio,
    }
}

impl Rig {
    fn session(&mut self, v: &'static Variant) -> Session<'_> {
        Session { v, p: &mut self.port, panel: &self.panel, patience: QUICK }
    }
    fn presses(&self) -> String {
        self.radio.lock().unwrap().presses.iter().collect()
    }
    fn mem(&self) -> Vec<u8> {
        self.radio.lock().unwrap().mem.clone()
    }
}

/// A folder for one test's backups, removed after.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("cpm-ft817-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Self(d)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn chan(rx: f64, mode: &str) -> Channel {
    Channel { rx_freq: rx, mode: Some(mode.into()), ..Default::default() }
}

fn slots(chs: &[(f64, &str, &str)]) -> Vec<SlotChannel> {
    chs.iter()
        .enumerate()
        .map(|(slot, (rx, mode, name))| SlotChannel { slot, name: name.to_string(), channel: chan(*rx, mode) })
        .collect()
}

fn request<'a>(
    model: &'a crate::models::RadioModel,
    channels: &'a [SlotChannel],
    settings: Option<(&'a Value, &'a str)>,
    dir: &'a Path,
) -> ImageProgramRequest<'a> {
    ImageProgramRequest { model, channels, settings, banks: &[], zones: &[], memory_options: crate::radios::driver::no_memory_options(), backup_dir: dir, label: "Test Plug" }
}

#[test]
fn a_download_takes_one_press_of_a_and_the_radio_says_us_or_export() {
    for (layout, v, mem) in [
        (&layout::FT817, &FT817, img("chirp-ft817.img")),
        (&layout::FT817ND, &FT817ND, img("chirp-ft817nd.img")),
        (&layout::FT817ND, &FT817ND, img("chirp-ft817nd-us.img")),
        (&layout::FT818, &FT818ND, img("chirp-ft818nd.img")),
        (&layout::FT818, &FT818ND, ft818_us()),
    ] {
        let mut r = rig(layout, mem.clone());
        let got = r.session(v).read("Backup").unwrap();
        assert!(got == mem, "{}: the read is the radio's memory", v.short);
        assert_eq!(r.presses(), "A");
        let id = identity_of(v, &got);
        assert_eq!(id.ident_ascii.unwrap().starts_with("US"), layout.is_us(&mem), "{}", v.short);
    }
}

#[test]
fn a_radio_of_another_model_is_named() {
    // An FT-817ND on the cable, the FT-818ND picked: block 3 is 182 bytes
    // where the FT-818ND sends 208.
    let mut r = rig(&layout::FT817ND, img("chirp-ft817nd.img"));
    let e = r.session(&FT818ND).read("Backup").unwrap_err();
    assert!(e.contains("FT-817") && e.contains("not an FT-818ND"), "{e}");
    // An FT-817ND (US) with the FT-817 picked: its 60 m block arrives after
    // the FT-817's last.
    let mut r = rig(&layout::FT817ND, img("chirp-ft817nd-us.img"));
    let e = r.session(&FT817).read("Backup").unwrap_err();
    assert!(e.contains("FT-817ND"), "{e}");
}

#[test]
fn a_program_is_backup_write_readback_and_carries_the_settings() {
    let dir = TempDir::new("program");
    let model = crate::seed::test_model("FT-817ND");
    let mem = img("chirp-ft817nd-us.img");
    let mut r = rig(&layout::FT817ND, mem.clone());
    let chs = slots(&[(146.52, "FM", "CALL"), (14.230, "USB", "SSTV"), (446.0, "NFM", "PMR")]);
    let settings = json!({"contrast": 8, "callsign": "N0CALL", "vox_gain": 0});
    let report = r
        .session(&FT817ND)
        .program(&request(&model, &chs, Some((&settings, nd_schema())), dir.path()))
        .unwrap();
    assert_eq!(r.presses(), "ACA", "[A] backup, [C] write, [A] read-back");
    // What the operator was told, in order: each step names its own key, and
    // the write's [C] is a Continue the app waits on, not a listen.
    let said = r.panel.said.lock().unwrap().clone();
    assert_eq!(said.len(), 3, "{said:#?}");
    for (text, step, ends) in [
        (&said[0], SEND_STEP, "The app is listening."),
        (&said[1], RCV_STEP, "click Continue."),
        (&said[2], SEND_STEP, "The app is listening."),
    ] {
        assert!(text.contains(step) && text.ends_with(ends), "{text}");
        assert!(text.contains(CLONE_MODE_STEP), "{text}");
    }
    assert!(!said[1].contains(SEND_STEP) && !said[0].contains(RCV_STEP));
    assert_eq!(report.verified, Some(true), "{:?}", report.note);
    assert_eq!((report.channels_written, report.slots_cleared), (3, 197));
    assert_eq!(report.settings_written, Some(2));
    // The refused value is named, not dropped.
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(report.warnings[0].contains("VOX Gain") && report.warnings[0].contains("1-100"));
    // The backup is the radio as it was.
    let backup = std::fs::read(&report.backup_path).unwrap();
    assert!(backup == mem);
    assert!(report.backup_path.contains("ft817nd-prewrite-test-plug-"), "{}", report.backup_path);
    // The radio now holds the codeplug, settings and all.
    let now = r.mem();
    assert_eq!(now.len(), mem.len(), "still a US image");
    let d = settings::decode_settings(&layout::FT817ND, &now, nd_schema()).unwrap();
    assert_eq!((d["contrast"].clone(), d["callsign"].clone()), (json!(8), json!("N0CALL")));
    let sample = program::decode_sample(&layout::FT817ND, &now);
    assert_eq!(sample.len(), 3);
    assert_eq!(sample[1].mode.as_deref(), Some("USB"));
    // The 60 m channels and everything past the memories went back as read.
    assert_eq!(&now[layout::FT817ND.sixty_m..], &mem[layout::FT817ND.sixty_m..]);
}

#[test]
fn a_codeplug_the_radio_cannot_hold_is_refused_before_anything_is_written() {
    let dir = TempDir::new("refuse_before");
    let model = crate::seed::test_model("FT-817");
    let mem = img("chirp-ft817.img");
    let mut r = rig(&layout::FT817, mem.clone());
    let chs = slots(&[(146.52, "FM", "OK"), (300.0, "FM", "GAP")]);
    let e = r.session(&FT817).program(&request(&model, &chs, None, dir.path())).unwrap_err();
    assert!(e.contains("GAP") && e.contains("300"), "{e}");
    assert_eq!(r.presses(), "A", "only the backup was asked for");
    assert!(r.mem() == mem);
}

#[test]
fn nothing_is_sent_until_rx_is_asked_for_and_a_silent_radio_writes_nothing() {
    let dir = TempDir::new("silent");
    let model = crate::seed::test_model("FT-818ND");
    let mem = img("chirp-ft818nd.img");
    let mut r = rig(&layout::FT818, mem.clone());
    r.panel.skip_c = true; // Continue clicked, [C] never pressed
    let chs = slots(&[(146.52, "FM", "CALL")]);
    let e = r.session(&FT818ND).program(&request(&model, &chs, None, dir.path())).unwrap_err();
    assert!(e.contains("did not answer") && e.contains("Nothing was written"), "{e}");
    assert!(e.contains("ft818nd-prewrite-"), "the backup is named: {e}");
    assert!(r.mem() == mem);
    // Every byte was sent to a radio not listening, and it kept none.
    assert!(r.radio.lock().unwrap().ignored > 0);

    // Cancel: nothing sent at all.
    let mut r = rig(&layout::FT818, mem.clone());
    r.panel.cancel = true;
    let e = r.session(&FT818ND).program(&request(&model, &chs, None, dir.path())).unwrap_err();
    assert!(e.contains("Cancelled"), "{e}");
    assert_eq!(r.radio.lock().unwrap().ignored, 0);
    assert_eq!(r.presses(), "A");
}

#[test]
fn a_refused_or_dropped_block_stops_the_write_and_points_at_the_backup() {
    let dir = TempDir::new("refused");
    let model = crate::seed::test_model("FT-817ND");
    let chs = slots(&[(146.52, "FM", "CALL")]);
    for (refuse, die) in [(Some(7), None), (None, Some(20))] {
        let mut r = rig(&layout::FT817ND, img("chirp-ft817nd.img"));
        {
            let mut radio = r.radio.lock().unwrap();
            radio.refuse_block = refuse;
            radio.die_at = die;
        }
        let e = r.session(&FT817ND).program(&request(&model, &chs, None, dir.path())).unwrap_err();
        assert!(e.contains("partly written") && e.contains("Restore backup"), "{e}");
        assert_eq!(r.radio.lock().unwrap().writes, 0);
    }
}

#[test]
fn a_settings_write_that_changes_nothing_asks_for_nothing_more() {
    let dir = TempDir::new("settings");
    let mem = img("chirp-ft817nd.img");
    let mut r = rig(&layout::FT817ND, mem.clone());
    let same = settings::decode_settings(&layout::FT817ND, &mem, nd_schema()).unwrap();
    let rep = r.session(&FT817ND).write_settings(&same, nd_schema(), dir.path()).unwrap();
    assert_eq!(r.presses(), "A");
    assert_eq!(rep.verified, Some(true));
    assert!(rep.note.unwrap().contains("nothing was written"));

    let rep = r
        .session(&FT817ND)
        .write_settings(&json!({"beep_volume": 77, "emergency": true}), nd_schema(), dir.path())
        .unwrap();
    assert_eq!(r.presses(), "AACA");
    assert_eq!(rep.verified, Some(true));
    assert_eq!(rep.fields_written, 1);
    assert!(rep.note.unwrap().contains("Emergency"), "the export radio's refusal is named");
    assert_eq!(r.mem()[0x09] & 0x7F, 77);
}

#[test]
fn a_restore_refuses_the_other_kind_before_writing_and_checks_the_write() {
    // A US backup to an export radio.
    let mut r = rig(&layout::FT817ND, img("chirp-ft817nd.img"));
    let e = r.session(&FT817ND).restore(&img("chirp-ft817nd-us.img")).unwrap_err();
    assert!(e.contains("a US FT-817ND") && e.contains("an export FT-817ND") && e.contains("Nothing was written"), "{e}");
    assert_eq!(r.presses(), "A");

    // CHIRP's own FT-818 file, trailer and all, back onto an FT-818ND whose
    // memories were changed since.
    let file = img("chirp-ft818nd-with-metadata.img");
    let mut changed = img("chirp-ft818nd.img");
    changed[layout::FT818.memory + 10] ^= 0xFF;
    let mut r = rig(&layout::FT818, changed);
    r.session(&FT818ND).restore(&file).unwrap();
    assert_eq!(r.presses(), "ACA");
    assert!(r.mem() == img("chirp-ft818nd.img"));
}

#[test]
fn restore_files_are_judged_by_shape_and_chirps_model_name() {
    let d = &DRIVER_FT818ND;
    let file = img("chirp-ft818nd-with-metadata.img");
    assert!(d.check_restore_image(&file).is_ok());
    assert_eq!(d.restore_len(&file), 6573);
    // CHIRP's FT-818 file is no FT-817ND's, trailer or not.
    let e = DRIVER_FT817ND.check_restore_image(&file).unwrap_err();
    assert!(e.contains("bytes"), "{e}");
    let e = DRIVER_FT817ND.check_restore_image(&img("chirp-ft818nd.img")).unwrap_err();
    assert!(e.contains("FT-818ND clone image, not an FT-817ND"), "{e}");
    // A trailer naming another radio, at an FT-817ND length.
    let mut f = img("chirp-ft817nd.img");
    f.extend_from_slice(&file[6573..]);
    let e = DRIVER_FT817ND.check_restore_image(&f).unwrap_err();
    assert!(e.contains("CHIRP saved this file as a FT-818"), "{e}");
    assert!(DRIVER_FT817.check_restore_image(&img("chirp-ft817.img")).is_ok());
    assert!(DRIVER_FT817.check_restore_image(&img("chirp-ft817nd.img")).is_err());
}

#[test]
fn the_three_drivers_are_experimental_and_name_their_files() {
    for (d, prefix) in [(&DRIVER_FT817, "ft817-"), (&DRIVER_FT817ND, "ft817nd-"), (&DRIVER_FT818ND, "ft818nd-")] {
        assert!(!d.hardware_verified());
        assert!(d.as_image_programmer().unwrap().carries_profile_settings());
        assert!(backup_filename(d.0, "prewrite", "", &"x").starts_with(prefix));
    }
}
