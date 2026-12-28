//! The FT-70D's front-panel sessions against a mock radio (#168).
//!
//! [`MockRadio`] plays the radio ADMS-10's `SerialProtocol` and CHIRP talk to.
//! It does nothing until a key is pressed. [BAND] sends the 10-byte header and,
//! after the host's `06`, the whole body and checksum in one stream; [MODE]
//! (-WAIT-) receives the header, answers `06` (or `15`, where told to), then
//! takes the rest without a word, and keeps the image only if all of it came
//! and its checksum holds. The test [`Panel`] presses the keys the operator is
//! told to press, when told.
//!
//! What it proves: the SEQUENCING of a program, a settings write, a restore
//! and a download — which key is asked for when, that the backup is the
//! radio's image, that nothing is sent before -WAIT- is asked for, that a
//! refused or unanswered header writes nothing, that a write the radio dropped
//! is caught by the read-back, that another radio's header is refused.
//!
//! ⚠ What it cannot prove: the wire format, its timing or the map. Nobody here
//! has put an FT-70D on a cable.

use std::collections::VecDeque;
use std::io::{Read, Result as IoResult, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use serialport::{ClearBuffer, DataBits, FlowControl, Parity, Result as SpResult, SerialPort, StopBits};

use super::protocol::{Patience, ACK, CLONE_MODE_STEP, RCV_STEP, SEND_STEP};
use super::settings::tests::{img, schema};
use super::*;
use crate::commands::export::{SlotBank, SlotChannel};
use crate::models::Channel;

const QUICK: Patience = Patience {
    first: Duration::from_millis(60),
    block: Duration::from_millis(60),
    settle: Duration::ZERO,
    gap: Duration::ZERO,
};

#[derive(Debug, PartialEq)]
enum Mode {
    Idle,
    /// The header is out; the rest follows the host's ACK.
    Sending,
    Receiving,
}

pub(crate) struct MockRadio {
    pub mem: Vec<u8>,
    mode: Mode,
    got: Vec<u8>,
    inbox: VecDeque<u8>,
    pub presses: Vec<&'static str>,
    pub writes: usize,
    /// Answer a write's header with `15`.
    pub refuse: bool,
    /// Lose the byte a write puts here.
    pub lose: Option<usize>,
    /// Stop a read after this many bytes of body.
    pub stop_at: Option<usize>,
    /// Bytes the host sent while no key was pressed.
    pub ignored: usize,
    /// What the line carries before the header.
    noise: Vec<u8>,
    /// A two-wire cable, on which the host hears itself.
    pub echo: bool,
}

impl MockRadio {
    fn new(mem: Vec<u8>) -> Self {
        Self {
            mem,
            mode: Mode::Idle,
            got: Vec::new(),
            inbox: VecDeque::new(),
            presses: Vec::new(),
            writes: 0,
            refuse: false,
            lose: None,
            stop_at: None,
            ignored: 0,
            noise: Vec::new(),
            echo: false,
        }
    }

    fn press_band(&mut self) {
        self.presses.push("BAND");
        self.inbox.extend(self.noise.iter().copied());
        self.inbox.extend(self.mem[..HEADER_LEN].iter().copied());
        self.mode = Mode::Sending;
    }

    fn press_mode(&mut self) {
        self.presses.push("MODE");
        self.got.clear();
        self.mode = Mode::Receiving;
    }

    fn hear(&mut self, bytes: &[u8]) {
        // Only what goes out before the radio streams matters as an echo: the
        // write's blocks are never read back.
        if self.echo && self.got.len() < HEADER_LEN {
            self.inbox.extend(bytes.iter().copied());
        }
        match self.mode {
            Mode::Idle => self.ignored += bytes.len(),
            Mode::Sending => {
                assert_eq!(bytes, [ACK], "the host only ever sends one ACK during a read");
                let end = self.stop_at.map_or(self.mem.len(), |n| HEADER_LEN + n);
                self.inbox.extend(self.mem[HEADER_LEN..end].iter().copied());
                self.mode = Mode::Idle;
            }
            Mode::Receiving => {
                for &b in bytes {
                    if self.lose == Some(self.got.len()) {
                        self.lose = None;
                        continue;
                    }
                    self.got.push(b);
                    if self.got.len() == HEADER_LEN {
                        self.inbox.push_back(if self.refuse { 0x15 } else { ACK });
                        if self.refuse {
                            self.mode = Mode::Idle;
                        }
                    }
                }
                if self.got.len() == IMAGE_LEN {
                    self.mode = Mode::Idle;
                    if check_image(&self.got).is_ok() {
                        self.mem = self.got.clone();
                        self.writes += 1;
                    }
                }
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
        Ok(38400)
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
    skip_mode: bool,
    cancel: bool,
    said: Mutex<Vec<String>>,
}

impl Panel for TestPanel {
    fn say(&self, text: &str) {
        self.said.lock().unwrap().push(text.to_string());
        if text.contains(SEND_STEP) {
            self.radio.lock().unwrap().press_band();
        }
    }

    fn wait(&self, text: &str) -> Result<(), String> {
        self.said.lock().unwrap().push(text.to_string());
        if self.cancel {
            return Err("Cancelled.".into());
        }
        if text.contains(RCV_STEP) && !self.skip_mode {
            self.radio.lock().unwrap().press_mode();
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
        panel: TestPanel { radio: radio.clone(), skip_mode: false, cancel: false, said: Mutex::new(Vec::new()) },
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
        let d = std::env::temp_dir().join(format!("cpm-ft70d-{name}-{}", std::process::id()));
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
fn a_download_takes_one_press_of_band_and_reads_the_radio() {
    let mem = img();
    // Also over a cable that echoes the host's ACK.
    for echo in [false, true] {
        let mut r = rig(mem.clone());
        r.radio.lock().unwrap().echo = echo;
        let got = r.session().read("Backup").unwrap();
        assert!(got == mem, "echo {echo}");
        assert_eq!(r.presses(), "BAND");
        assert_eq!(identity_of(&got).ident_ascii.as_deref(), Some("AH51G"));
        assert!(r.radio.lock().unwrap().inbox.is_empty());
    }
}

#[test]
fn another_radio_a_cut_read_and_a_damaged_one_are_refused() {
    let mut other = img();
    other[..5].copy_from_slice(b"AH017");
    let mut r = rig(other);
    let e = r.session().read("Backup").unwrap_err();
    assert!(e.contains("not an FT-70D") && e.contains("41 48 30 31 37"), "{e}");

    let mut r = rig(img());
    r.radio.lock().unwrap().stop_at = Some(5000);
    let e = r.session().read("Backup").unwrap_err();
    assert!(e.contains("5010 of 65227"), "{e}");

    let mut bad = img();
    bad[9000] ^= 1;
    let e = rig(bad).session().read("Backup").unwrap_err();
    assert!(e.contains("checksum"), "{e}");
}

#[test]
fn a_program_is_backup_write_readback_and_carries_banks_settings_and_options() {
    let dir = TempDir::new("program");
    let model = crate::seed::test_model("FT-70D");
    let mem = img();
    for echo in [false, true] {
        let mut r = rig(mem.clone());
        r.radio.lock().unwrap().echo = echo;
        let mut chs = slots(&[(146.52, "FM", "CALL"), (446.0, "YSF", "wires"), (121.5, "AM", "AIR")]);
        chs[1].channel.id = 7;
        let banks = vec![
            SlotBank { name: "Simplex".into(), slots: vec![0, 1] },
            SlotBank { name: "Air".into(), slots: vec![2] },
        ];
        let settings = json!({"tot": "3.0 min", "beep": "OFF", "apo": "S-8"});
        let options = [(7, [("ams".to_string(), "on".to_string())].into())].into();
        let mut req = request(&model, &chs, &banks, Some((&settings, schema())), dir.path());
        req.memory_options = &options;
        let report = r.session().program(&req).unwrap();
        assert_eq!(r.presses(), "BAND MODE BAND", "backup, write, read-back");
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
        assert_eq!((report.channels_written, report.slots_cleared, report.banks_written), (3, 897, 2));
        assert_eq!(report.settings_written, Some(2));
        assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
        assert!(report.warnings[0].contains("S-8"));
        assert!(std::fs::read(&report.backup_path).unwrap() == mem);
        assert!(report.backup_path.contains("ft70d-prewrite-test-plug-"), "{}", report.backup_path);

        let now = r.mem();
        let sample = program::decode_sample(&now);
        assert_eq!(sample.len(), 3);
        assert_eq!((sample[1].name.as_str(), sample[1].mode.as_deref()), ("WIRES", Some("YSF")));
        assert_eq!(memory::read_record(&now, 1)[5] >> 4 & 3, 1, "AMS on");
        let d = settings::decode_settings(&now, schema()).unwrap();
        assert_eq!((d["tot"].clone(), d["beep"].clone()), (json!("3.0 min"), json!("OFF")));
        // Skip-search, PMS and everything digital went back as read.
        assert!(now[layout::SPECIALS_AT..layout::CHECKSUM_AT] == mem[layout::SPECIALS_AT..layout::CHECKSUM_AT]);
    }
}

#[test]
fn a_codeplug_the_radio_cannot_hold_is_refused_before_anything_is_written() {
    let dir = TempDir::new("refuse_before");
    let model = crate::seed::test_model("FT-70D");
    let mem = img();
    let mut r = rig(mem.clone());
    let chs = slots(&[(146.52, "FM", "OK"), (14.230, "USB", "HF")]);
    let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
    assert!(e.contains("HF") && e.contains("USB"), "{e}");
    assert_eq!(r.presses(), "BAND", "only the backup was asked for");
    assert!(r.mem() == mem);
}

#[test]
fn nothing_is_sent_until_wait_is_asked_for_and_an_unanswered_header_writes_nothing() {
    let dir = TempDir::new("silent");
    let model = crate::seed::test_model("FT-70D");
    let mem = img();
    let chs = slots(&[(146.52, "FM", "CALL")]);
    let mut r = rig(mem.clone());
    r.panel.skip_mode = true;
    let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
    assert!(e.contains("did not answer") && e.contains("Nothing was written"), "{e}");
    assert!(e.contains("ft70d-prewrite-"), "the backup is named: {e}");
    assert!(r.mem() == mem);
    assert_eq!(r.radio.lock().unwrap().ignored, HEADER_LEN, "the header and no more");

    let mut r = rig(mem.clone());
    r.radio.lock().unwrap().refuse = true;
    let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
    assert!(e.contains("refused") && e.contains("Nothing was written"), "{e}");
    assert!(e.contains("The radio is as it was") && !e.contains("mix"), "{e}");
    assert!(r.mem() == mem);

    let mut r = rig(mem);
    r.panel.cancel = true;
    let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
    assert!(e.contains("Cancelled"), "{e}");
    assert_eq!(r.radio.lock().unwrap().ignored, 0);
}

/// The radio says nothing after the header, so a byte lost on the way can only
/// be found by reading back.
#[test]
fn a_write_the_radio_did_not_keep_is_caught_by_the_read_back() {
    let dir = TempDir::new("lost");
    let model = crate::seed::test_model("FT-70D");
    let mem = img();
    let chs = slots(&[(146.52, "FM", "CALL")]);
    let mut r = rig(mem.clone());
    r.radio.lock().unwrap().lose = Some(30_000);
    let rep = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap();
    assert_eq!(rep.verified, Some(false));
    let note = rep.note.unwrap();
    assert!(note.contains("differs") && !note.contains("none of them"), "{note}");

    // A difference outside the memories and banks says so.
    let mut a = mem.clone();
    a[0x6B6] ^= 1;
    assert!(codeplug_matches(&a, &mem));
    a[layout::MEMORY_AT + 3] ^= 1;
    assert!(!codeplug_matches(&a, &mem));
}

#[test]
fn a_settings_write_that_changes_nothing_asks_for_nothing_more() {
    let dir = TempDir::new("settings");
    let mem = img();
    let mut r = rig(mem.clone());
    let same = settings::decode_settings(&mem, schema()).unwrap();
    let rep = r.session().write_settings(&same, schema(), dir.path()).unwrap();
    assert_eq!(r.presses(), "BAND");
    assert!(rep.note.unwrap().contains("nothing was written"));

    let rep = r.session().write_settings(&json!({"apo": "1.5 h"}), schema(), dir.path()).unwrap();
    assert_eq!(r.presses(), "BAND BAND MODE BAND");
    assert_eq!((rep.verified, rep.fields_written), (Some(true), 1));
    assert_eq!(r.mem()[0x4BD], 3);
}

#[test]
fn a_restore_reads_first_and_checks_the_write() {
    let file = img();
    let mut changed = file.clone();
    changed[layout::MEMORY_AT + 2] ^= 0x01;
    layout::fix_checksums(&mut changed);
    let mut r = rig(changed);
    r.session().restore(&file).unwrap();
    assert_eq!(r.presses(), "BAND MODE BAND");
    assert!(r.mem() == file);

    // A file from another region's radio stops after the read.
    let mut japan = file.clone();
    japan[5] = 1;
    layout::fix_checksums(&mut japan);
    let mut r = rig(japan.clone());
    let e = r.session().restore(&file).unwrap_err();
    assert!(e.contains("another region") && e.contains("Nothing was written"), "{e}");
    assert_eq!(r.presses(), "BAND");
    assert!(r.mem() == japan);

    // A damaged one never reaches the radio.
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
    let file = img();
    assert!(d.check_restore_image(&file).is_ok());
    // CHIRP's own save, trailer and all: {"rclass": …, "model": "FT-70D"}.
    for (json, ok) in [
        ("eyJyY2xhc3MiOiAiRlQ3MFJhZGlvIiwgInZlbmRvciI6ICJZYWVzdSIsICJtb2RlbCI6ICJGVC03MEQifQ==", true),
        ("eyJyY2xhc3MiOiAiRlQ2MFJhZGlvIiwgInZlbmRvciI6ICJZYWVzdSIsICJtb2RlbCI6ICJGVC02MCJ9", false),
    ] {
        let mut saved = file.clone();
        saved.extend_from_slice(CHIRP_METADATA_MAGIC);
        saved.extend_from_slice(json.as_bytes());
        assert_eq!(d.check_restore_image(&saved).is_ok(), ok, "{:?}", d.check_restore_image(&saved));
        if ok {
            assert_eq!(d.restore_len(&saved), IMAGE_LEN);
        }
    }
    assert!(d.check_restore_image(&file[..1000]).unwrap_err().contains("not an FT-70D"));
    assert!(!d.hardware_verified());
    assert!(d.as_image_programmer().unwrap().carries_profile_settings());
}

/// Applying power can put a stray byte on the line the app is already
/// listening to; even one that looks like the header's first letter.
#[test]
fn stray_bytes_before_the_header_are_skipped() {
    let mem = img();
    let mut r = rig(mem.clone());
    r.radio.lock().unwrap().noise = vec![0x00, 0xFF, b'A', b'A', b'H'];
    assert!(r.session().read("Backup").unwrap() == mem);
}
