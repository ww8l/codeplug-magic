//! The FT-60's front-panel sessions against a mock radio (#168).
//!
//! [`MockRadio`] plays the radio CHIRP's `_download` / `_upload` talk to, on a
//! one-wire cable: every byte the host sends comes back to it first. It does
//! nothing until a key is pressed. [PTT] sends the header, then each block
//! after the host's `06` for the one before; [MONI] (--RX--) receives the
//! header and blocks, answers each `06` (or `15`, and stops, where told to),
//! and keeps the image only once every piece has arrived. The test [`Panel`]
//! presses the keys the operator is told to press, when told.
//!
//! What it proves: the SEQUENCING of a program, a settings write, a restore
//! and a download — which key is asked for when, that the echo is consumed,
//! that the backup is the radio's image, that nothing is sent before --RX-- is
//! asked for, that a refused or unanswered block stops the write and points at
//! the backup, that another radio's header is refused, and that the read-back
//! compares what the radio holds.
//!
//! ⚠ What it cannot prove: the wire format or the map. It replays what CHIRP
//! believes, and nobody here has put an FT-60 on a cable.

use std::collections::VecDeque;
use std::io::{Read, Result as IoResult, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use serialport::{ClearBuffer, DataBits, FlowControl, Parity, Result as SpResult, SerialPort, StopBits};

use super::layout::{BLOCKS, BLOCK_LEN};
use super::protocol::{Patience, ACK, CLONE_MODE_STEP, RCV_STEP, SEND_STEP};
use super::settings::tests::{img, schema};
use super::*;
use crate::commands::export::{SlotBank, SlotChannel};
use crate::models::Channel;

const QUICK: Patience = Patience { first: Duration::from_millis(60), block: Duration::from_millis(60) };

fn pieces() -> Vec<usize> {
    let mut v = vec![HEADER_LEN];
    v.extend(std::iter::repeat_n(BLOCK_LEN, BLOCKS));
    v.push(1);
    v
}

#[derive(Debug)]
enum Mode {
    Idle,
    Sending { next: usize, at: usize },
    Receiving { n: usize, buf: Vec<u8>, got: Vec<u8> },
}

pub(crate) struct MockRadio {
    pub mem: Vec<u8>,
    mode: Mode,
    inbox: VecDeque<u8>,
    pub presses: Vec<&'static str>,
    pub writes: usize,
    pub refuse_block: Option<usize>,
    pub die_at: Option<usize>,
    /// The cable stops echoing from this piece of a write on.
    mute_at: Option<usize>,
    /// Bytes the host sent while no key was pressed.
    pub ignored: usize,
    /// What the line carries before the header.
    noise: Vec<u8>,
    /// The cable echoes (it does, on every cable CHIRP works with).
    pub echo: bool,
}

impl MockRadio {
    fn new(mem: Vec<u8>) -> Self {
        Self {
            mem,
            mode: Mode::Idle,
            inbox: VecDeque::new(),
            presses: Vec::new(),
            writes: 0,
            refuse_block: None,
            die_at: None,
            mute_at: None,
            ignored: 0,
            noise: Vec::new(),
            echo: true,
        }
    }

    fn press_ptt(&mut self) {
        self.presses.push("PTT");
        self.inbox.extend(self.noise.iter().copied());
        self.inbox.extend(self.mem[..HEADER_LEN].iter().copied());
        self.mode = Mode::Sending { next: 1, at: HEADER_LEN };
    }

    fn press_moni(&mut self) {
        self.presses.push("MONI");
        self.mode = Mode::Receiving { n: 0, buf: Vec::new(), got: Vec::new() };
    }

    fn hear(&mut self, bytes: &[u8]) {
        let muted = matches!((&self.mode, self.mute_at), (Mode::Receiving { n, .. }, Some(at)) if *n >= at);
        if self.echo && !muted {
            self.inbox.extend(bytes.iter().copied());
        }
        let p = pieces();
        match &mut self.mode {
            Mode::Idle => self.ignored += bytes.len(),
            Mode::Sending { next, at } => {
                for &b in bytes {
                    assert_eq!(b, ACK, "the host only ever sends ACK during a read");
                    match p.get(*next) {
                        Some(&len) => {
                            self.inbox.extend(self.mem[*at..*at + len].iter().copied());
                            *at += len;
                            *next += 1;
                        }
                        None => {
                            self.mode = Mode::Idle;
                            return;
                        }
                    }
                }
            }
            Mode::Receiving { n, buf, got } => {
                buf.extend_from_slice(bytes);
                while let Some(&len) = p.get(*n) {
                    if buf.len() < len {
                        return;
                    }
                    if self.die_at == Some(*n) {
                        self.mode = Mode::Idle;
                        return;
                    }
                    got.extend(buf.drain(..len));
                    if self.refuse_block == Some(*n) {
                        self.inbox.push_back(0x15);
                        self.mode = Mode::Idle;
                        return;
                    }
                    self.inbox.push_back(ACK);
                    *n += 1;
                }
                self.mem = std::mem::take(got);
                self.writes += 1;
                self.mode = Mode::Idle;
            }
        }
    }
}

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

struct TestPanel {
    radio: Arc<Mutex<MockRadio>>,
    skip_moni: bool,
    cancel: bool,
    said: Mutex<Vec<String>>,
}

impl Panel for TestPanel {
    fn say(&self, text: &str) {
        self.said.lock().unwrap().push(text.to_string());
        if text.contains(SEND_STEP) {
            self.radio.lock().unwrap().press_ptt();
        }
    }

    fn wait(&self, text: &str) -> Result<(), String> {
        self.said.lock().unwrap().push(text.to_string());
        if self.cancel {
            return Err("Cancelled.".into());
        }
        if text.contains(RCV_STEP) && !self.skip_moni {
            self.radio.lock().unwrap().press_moni();
        }
        Ok(())
    }
}

struct Rig {
    radio: Arc<Mutex<MockRadio>>,
    panel: TestPanel,
    port: MockPort,
}

fn rig(mem: Vec<u8>) -> Rig {
    let radio = Arc::new(Mutex::new(MockRadio::new(mem)));
    Rig {
        panel: TestPanel { radio: radio.clone(), skip_moni: false, cancel: false, said: Mutex::new(Vec::new()) },
        port: MockPort(radio.clone()),
        radio,
    }
}

impl Rig {
    fn session(&mut self) -> Session<'_> {
        Session { p: &mut self.port, panel: &self.panel, patience: QUICK }
    }
    fn presses(&self) -> String {
        self.radio.lock().unwrap().presses.join(" ")
    }
    fn mem(&self) -> Vec<u8> {
        self.radio.lock().unwrap().mem.clone()
    }
}

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let d = std::env::temp_dir().join(format!("cpm-ft60-{name}-{}", std::process::id()));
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
    banks: &'a [SlotBank],
    settings: Option<(&'a Value, &'a str)>,
    dir: &'a Path,
) -> ImageProgramRequest<'a> {
    ImageProgramRequest { model, channels, settings, banks, zones: &[], memory_options: crate::radios::driver::no_memory_options(), backup_dir: dir, label: "Test Plug" }
}

#[test]
fn a_download_takes_one_press_of_ptt_and_reads_the_radio() {
    let mem = img("chirp-ft60.img");
    let mut r = rig(mem.clone());
    let got = r.session().read("Backup").unwrap();
    assert!(got == mem);
    assert_eq!(r.presses(), "PTT");
    assert_eq!(identity_of(&got).ident_ascii.as_deref(), Some("AH017"));
    assert!(r.radio.lock().unwrap().inbox.is_empty(), "every echo and block was consumed");
}

#[test]
fn a_cable_that_does_not_echo_and_another_radio_are_refused() {
    let mut r = rig(img("chirp-ft60.img"));
    r.radio.lock().unwrap().echo = false;
    // Without the echo, the radio's next block arrives where the echo of the
    // ACK should be.
    let e = r.session().read("Backup").unwrap_err();
    assert!(e.contains("echo"), "{e}");

    let mut other = img("chirp-ft60.img");
    other[..5].copy_from_slice(b"AH003");
    let mut r = rig(other);
    let e = r.session().read("Backup").unwrap_err();
    assert!(e.contains("not an FT-60") && e.contains("41 48 30 30 33"), "{e}");
}

#[test]
fn a_program_is_backup_write_readback_and_carries_banks_and_settings() {
    let dir = TempDir::new("program");
    let model = crate::seed::test_model("FT-60");
    let mem = img("chirp-ft60.img");
    let mut r = rig(mem.clone());
    let chs = slots(&[(146.52, "FM", "CALL"), (446.0, "NFM", "pmr"), (121.5, "AM", "AIR")]);
    let banks = vec![
        SlotBank { name: "Simplex".into(), slots: vec![0, 1] },
        SlotBank { name: "Air".into(), slots: vec![2, 0] },
    ];
    let settings = json!({"tot": "3 min", "beep": "OFF", "rf_sql": "S-8"});
    let report = r
        .session()
        .program(&request(&model, &chs, &banks, Some((&settings, schema())), dir.path()))
        .unwrap();
    assert_eq!(r.presses(), "PTT MONI PTT", "backup, write, read-back");
    let said = r.panel.said.lock().unwrap().clone();
    assert_eq!(said.len(), 3, "{said:#?}");
    for (text, step, ends) in [
        (&said[0], SEND_STEP, "The app is listening."),
        (&said[1], RCV_STEP, "click Continue."),
        (&said[2], SEND_STEP, "The app is listening."),
    ] {
        assert!(text.contains(step) && text.ends_with(ends) && text.contains(CLONE_MODE_STEP), "{text}");
    }
    assert_eq!(report.verified, Some(true), "{:?}", report.note);
    assert_eq!((report.channels_written, report.slots_cleared, report.banks_written), (3, 997, 2));
    assert_eq!(report.settings_written, Some(2));
    assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
    assert!(report.warnings[0].contains("S-8"));
    assert!(std::fs::read(&report.backup_path).unwrap() == mem);
    assert!(report.backup_path.contains("ft60-prewrite-test-plug-"), "{}", report.backup_path);

    let now = r.mem();
    layout::check_image(&now).unwrap();
    let sample = program::decode_sample(&now);
    assert_eq!(sample.len(), 3);
    assert_eq!((sample[1].name.as_str(), sample[1].mode.as_deref()), ("PMR", Some("NFM")));
    assert_eq!(sample[2].mode.as_deref(), Some("AM"));
    assert!(memory::in_bank(&now, 0, 0) && memory::in_bank(&now, 0, 1) && !memory::in_bank(&now, 0, 2));
    assert!(memory::in_bank(&now, 1, 2) && memory::in_bank(&now, 1, 0), "a memory in two banks");
    let d = settings::decode_settings(&now, schema()).unwrap();
    assert_eq!((d["tot"].clone(), d["beep"].clone()), (json!("3 min"), json!("OFF")));
    // PMS, VFOs and the DTMF memories went back as read.
    assert_eq!(&now[layout::PMS_AT..layout::NAMES_AT], &mem[layout::PMS_AT..layout::NAMES_AT]);
    assert_eq!(&now[layout::DTMF_AT..layout::MEMORY_AT], &mem[layout::DTMF_AT..layout::MEMORY_AT]);
}

#[test]
fn a_codeplug_the_radio_cannot_hold_is_refused_before_anything_is_written() {
    let dir = TempDir::new("refuse_before");
    let model = crate::seed::test_model("FT-60");
    let mem = img("chirp-ft60.img");
    let mut r = rig(mem.clone());
    let chs = slots(&[(146.52, "FM", "OK"), (14.230, "USB", "HF")]);
    let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
    assert!(e.contains("HF") && e.contains("USB"), "{e}");
    assert_eq!(r.presses(), "PTT", "only the backup was asked for");
    assert!(r.mem() == mem);
}

#[test]
fn nothing_is_sent_until_rx_is_asked_for_and_a_silent_radio_writes_nothing() {
    let dir = TempDir::new("silent");
    let model = crate::seed::test_model("FT-60");
    let mem = img("chirp-ft60.img");
    let chs = slots(&[(146.52, "FM", "CALL")]);
    let mut r = rig(mem.clone());
    r.panel.skip_moni = true;
    let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
    assert!(e.contains("did not answer") && e.contains("Nothing was written"), "{e}");
    assert!(e.contains("ft60-prewrite-"), "the backup is named: {e}");
    assert!(e.contains("The radio is as it was") && !e.contains("a mix"), "{e}");
    assert!(r.mem() == mem);

    let mut r = rig(mem);
    r.panel.cancel = true;
    let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
    assert!(e.contains("Cancelled"), "{e}");
    assert!(e.contains("The radio is as it was") && !e.contains("a mix"), "{e}");
    assert_eq!(r.radio.lock().unwrap().ignored, 0);

    // A header the radio or the cable turns down has written nothing either.
    for (refuse, mute) in [(Some(0), None), (None, Some(0))] {
        let mut r = rig(img("chirp-ft60.img"));
        {
            let mut radio = r.radio.lock().unwrap();
            radio.refuse_block = refuse;
            radio.mute_at = mute;
        }
        let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
        assert!(e.contains("Nothing was written") && !e.contains("partly"), "{e}");
        assert!(e.contains("The radio is as it was") && !e.contains("a mix"), "{e}");
    }
}

#[test]
fn a_refused_or_dropped_block_stops_the_write_and_points_at_the_backup() {
    let dir = TempDir::new("refused");
    let model = crate::seed::test_model("FT-60");
    let chs = slots(&[(146.52, "FM", "CALL")]);
    for (refuse, die, mute) in [(Some(7), None, None), (None, Some(200), None), (None, None, Some(9))] {
        let mut r = rig(img("chirp-ft60.img"));
        {
            let mut radio = r.radio.lock().unwrap();
            radio.refuse_block = refuse;
            radio.die_at = die;
            radio.mute_at = mute;
        }
        let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
        assert!(e.contains("partly written") && e.contains("a mix") && e.contains("Restore backup"), "{e}");
        assert_eq!(r.radio.lock().unwrap().writes, 0);
    }
}

#[test]
fn a_settings_write_that_changes_nothing_asks_for_nothing_more() {
    let dir = TempDir::new("settings");
    let mem = img("chirp-ft60.img");
    let mut r = rig(mem.clone());
    let same = settings::decode_settings(&mem, schema()).unwrap();
    let rep = r.session().write_settings(&same, schema(), dir.path()).unwrap();
    assert_eq!(r.presses(), "PTT");
    assert!(rep.note.unwrap().contains("nothing was written"));

    let rep = r.session().write_settings(&json!({"apo": "1.5 h"}), schema(), dir.path()).unwrap();
    assert_eq!(r.presses(), "PTT PTT MONI PTT");
    assert_eq!((rep.verified, rep.fields_written), (Some(true), 1));
    assert_eq!(r.mem()[0x24], 3);

    // Broken off half way. The profile editor shows this, and the Restore
    // button is not there but in the Program Radio window.
    r.radio.lock().unwrap().die_at = Some(200);
    let e = r.session().write_settings(&json!({"apo": "2.0 h"}), schema(), dir.path()).unwrap_err();
    assert!(e.contains("partly written") && e.contains("-presettings-"), "{e}");
    assert!(e.contains("\"Restore backup…\" in the Program Radio window") && !e.contains("this dialog"), "{e}");
}

#[test]
fn a_restore_reads_first_and_checks_the_write() {
    let file = img("chirp-ft60.img");
    let mut changed = file.clone();
    changed[layout::MEMORY_AT + 2] ^= 0x01;
    layout::fix_checksum(&mut changed);
    let mut r = rig(changed);
    r.session().restore(&file).unwrap();
    assert_eq!(r.presses(), "PTT MONI PTT");
    assert!(r.mem() == file);

    // A damaged file never reaches the radio.
    let mut bad = file.clone();
    bad[100] ^= 0xFF;
    let mut r = rig(file);
    let e = r.session().restore(&bad).unwrap_err();
    assert!(e.contains("checksum"), "{e}");
    assert_eq!(r.presses(), "");
}

#[test]
fn restore_files_are_judged_by_shape_model_code_and_checksum() {
    let d = &DRIVER;
    let file = img("chirp-ft60.img");
    assert!(d.check_restore_image(&file).is_ok());
    // CHIRP's own save, trailer and all.
    let mut saved = file.clone();
    saved.extend_from_slice(CHIRP_METADATA_MAGIC);
    saved.extend_from_slice(b"eyJyY2xhc3MiOiAiRlQ2MFJhZGlvIiwgInZlbmRvciI6ICJZYWVzdSIsICJtb2RlbCI6ICJGVC02MCJ9");
    assert!(d.check_restore_image(&saved).is_ok(), "{:?}", d.check_restore_image(&saved));
    assert_eq!(d.restore_len(&saved), IMAGE_LEN);
    assert!(d.check_restore_image(&file[..1000]).unwrap_err().contains("not an FT-60"));
    assert!(!d.hardware_verified());
    assert!(d.as_image_programmer().unwrap().carries_profile_settings());
}

/// Switching the radio on can put a stray byte on the line the app is already
/// listening to; even one that looks like the header's first letter.
#[test]
fn stray_bytes_before_the_header_are_skipped() {
    let mem = img("chirp-ft60.img");
    let mut r = rig(mem.clone());
    r.radio.lock().unwrap().noise = vec![0x00, 0xFF, b'A', b'A', b'H'];
    assert!(r.session().read("Backup").unwrap() == mem);
}
