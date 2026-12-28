//! The FT-7800 family's front-panel sessions against a mock radio (#168).
//!
//! [`MockRadio`] is the FT-60's mock with each model's size and keys: it plays
//! the radio CHIRP's `_download` / `_upload` talk to, on a one-wire cable that
//! echoes every byte the host sends. It does nothing until a key is pressed.
//! The send key sends the header, then each block after the host's `06` for the
//! one before; the receive key takes the header and blocks, answers each `06`
//! (or `15`, and stops, where told to), and keeps the image only once every
//! piece has arrived.
//!
//! What it proves: the SEQUENCING of a program, a settings write, a restore and
//! a download on all four models.
//!
//! ⚠ What it cannot prove: the wire format or the map. It replays what CHIRP
//! believes, and nobody here has put one of these radios on a cable.

use std::collections::VecDeque;
use std::io::{Read, Result as IoResult, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;
use serialport::{ClearBuffer, DataBits, FlowControl, Parity, Result as SpResult, SerialPort, StopBits};

use super::layout::BLOCK_LEN;
use super::protocol::{Patience, ACK};
use super::real_images::{cases, fm};
use super::*;
use crate::commands::export::{SlotBank, SlotChannel};

const QUICK: Patience = Patience {
    first: Duration::from_millis(60),
    block: Duration::from_millis(60),
    per_byte: Duration::ZERO,
    before_ack: Duration::ZERO,
    after_block: Duration::ZERO,
};

fn pieces(l: &Layout) -> Vec<usize> {
    let mut v = vec![HEADER_LEN];
    v.extend(std::iter::repeat_n(BLOCK_LEN, l.blocks()));
    v.push(1);
    v
}

#[derive(Debug)]
enum Mode {
    Idle,
    Sending { next: usize, at: usize },
    Receiving { n: usize, buf: Vec<u8>, got: Vec<u8> },
}

struct MockRadio {
    v: &'static Variant,
    mem: Vec<u8>,
    mode: Mode,
    inbox: VecDeque<u8>,
    presses: Vec<&'static str>,
    writes: usize,
    refuse_block: Option<usize>,
    die_at: Option<usize>,
    /// The cable stops echoing from this piece of a write on.
    mute_at: Option<usize>,
    /// Bytes the host sent while no key was pressed.
    ignored: usize,
    /// What the line carries before the header.
    noise: Vec<u8>,
    /// The cable echoes (it does, on every cable CHIRP works with).
    echo: bool,
}

impl MockRadio {
    fn new(v: &'static Variant, mem: Vec<u8>) -> Self {
        Self {
            v,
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

    fn press_send(&mut self) {
        self.presses.push("SEND");
        self.inbox.extend(self.noise.iter().copied());
        self.inbox.extend(self.mem[..HEADER_LEN].iter().copied());
        self.mode = Mode::Sending { next: 1, at: HEADER_LEN };
    }

    fn press_receive(&mut self) {
        self.presses.push("RCV");
        self.mode = Mode::Receiving { n: 0, buf: Vec::new(), got: Vec::new() };
    }

    fn hear(&mut self, bytes: &[u8]) {
        let muted = matches!((&self.mode, self.mute_at), (Mode::Receiving { n, .. }, Some(at)) if *n >= at);
        if self.echo && !muted {
            self.inbox.extend(bytes.iter().copied());
        }
        let p = pieces(self.v.layout);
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
    v: &'static Variant,
    radio: Arc<Mutex<MockRadio>>,
    skip_receive: bool,
    cancel: bool,
    said: Mutex<Vec<String>>,
}

impl Panel for TestPanel {
    fn say(&self, text: &str) {
        self.said.lock().unwrap().push(text.to_string());
        if text.contains(self.v.keys.send) {
            self.radio.lock().unwrap().press_send();
        }
    }

    fn wait(&self, text: &str) -> Result<(), String> {
        self.said.lock().unwrap().push(text.to_string());
        if self.cancel {
            return Err("Cancelled.".into());
        }
        if text.contains(self.v.keys.receive) && !self.skip_receive {
            self.radio.lock().unwrap().press_receive();
        }
        Ok(())
    }
}

struct Rig {
    radio: Arc<Mutex<MockRadio>>,
    panel: TestPanel,
    port: MockPort,
}

fn rig(v: &'static Variant, mem: Vec<u8>) -> Rig {
    let radio = Arc::new(Mutex::new(MockRadio::new(v, mem)));
    Rig {
        panel: TestPanel { v, radio: radio.clone(), skip_receive: false, cancel: false, said: Mutex::new(Vec::new()) },
        port: MockPort(radio.clone()),
        radio,
    }
}

impl Rig {
    fn session(&mut self) -> Session<'_> {
        Session { v: self.panel.v, p: &mut self.port, panel: &self.panel, patience: QUICK }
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
        let d = std::env::temp_dir().join(format!("cpm-ft7800-{name}-{}", std::process::id()));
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

fn slots(chs: &[(f64, &str)]) -> Vec<SlotChannel> {
    chs.iter()
        .enumerate()
        .map(|(slot, (rx, name))| SlotChannel { slot, name: name.to_string(), channel: fm(*rx, *rx) })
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
fn a_download_reads_every_model_and_refuses_another_radio() {
    for (v, mem, _) in cases() {
        let mut r = rig(v, mem.clone());
        let got = r.session().read("Backup").unwrap();
        assert!(got == mem);
        assert_eq!(r.presses(), "SEND");
        assert_eq!(identity_of(v, &got).matched, v.short);
        assert!(r.radio.lock().unwrap().inbox.is_empty(), "every echo and block was consumed");

        let mut other = mem.clone();
        other[..5].copy_from_slice(b"AH017");
        let e = rig(v, other).session().read("Backup").unwrap_err();
        assert!(e.contains(&format!("not an {}", v.short)) && e.contains("41 48 30 31 37"), "{e}");

        let mut r = rig(v, mem);
        r.radio.lock().unwrap().echo = false;
        let e = r.session().read("Backup").unwrap_err();
        assert!(e.contains("echo"), "{e}");
    }
}

#[test]
fn a_program_is_backup_write_readback_on_every_model() {
    for (v, mem, schema) in cases() {
        let dir = TempDir::new(&format!("program-{}", v.file_prefix));
        let model = crate::seed::test_model(v.short);
        let mut r = rig(v, mem.clone());
        let chs = slots(&[(146.52, "CALL"), (446.0, "pmr")]);
        let banks = vec![SlotBank { name: "Simplex".into(), slots: vec![1] }];
        let settings = json!({"tot": "3 min", "apo": "LATER"});
        let report =
            r.session().program(&request(&model, &chs, &banks, Some((&settings, schema)), dir.path())).unwrap();
        assert_eq!(r.presses(), "SEND RCV SEND", "backup, write, read-back");
        let said = r.panel.said.lock().unwrap().clone();
        assert_eq!(said.len(), 3);
        assert!(said.iter().all(|t| t.contains(v.keys.clone_mode)), "{said:#?}");
        assert!(said[1].contains(v.keys.receive) && said[1].ends_with("click Continue."));
        assert_eq!(report.verified, Some(true), "{:?}", report.note);
        assert_eq!((report.channels_written, report.slots_cleared), (2, v.layout.slots - 2));
        assert_eq!(report.banks_written, usize::from(v.layout.bank_count > 0));
        assert_eq!((report.settings_written, report.warnings.len()), (Some(1), 1), "{:?}", report.warnings);
        assert!(report.warnings[0].contains("LATER"));
        assert!(std::fs::read(&report.backup_path).unwrap() == mem);
        assert!(report.backup_path.contains(&format!("{}-prewrite-test-plug-", v.file_prefix)));

        let now = r.mem();
        check_image(v.layout, v.short, &now).unwrap();
        assert_eq!(now[0x3B], 3);
        let sample = program::decode_sample(v.layout, &now);
        assert_eq!(sample.len(), 2 * v.layout.sides.len(), "both sides of the FT-8800");
        assert_eq!(sample[1].name, "PMR");
        // Everything before the settings block, and the VFOs after it, as read.
        assert_eq!(now[..0x32], mem[..0x32]);
        assert_eq!(now[0x68..0xC8], mem[0x68..0xC8]);
    }
}

#[test]
fn a_codeplug_the_radio_cannot_hold_is_refused_before_anything_is_written() {
    for (v, mem, _) in cases() {
        let dir = TempDir::new(&format!("refuse-{}", v.file_prefix));
        let model = crate::seed::test_model(v.short);
        let mut r = rig(v, mem.clone());
        let mut chs = slots(&[(146.52, "OK"), (145.0, "SSB")]);
        chs[1].channel.mode = Some("USB".into());
        let e = r.session().program(&request(&model, &chs, &[], None, dir.path())).unwrap_err();
        assert!(e.contains("SSB") && e.contains("USB"), "{e}");
        assert_eq!(r.presses(), "SEND", "only the backup was asked for");
        assert!(r.mem() == mem);
    }
}

#[test]
fn a_silent_cancelled_refused_or_dropped_write_says_what_happened() {
    let dir = TempDir::new("trouble");
    let chs = slots(&[(146.52, "CALL")]);
    for (v, mem, _) in cases() {
        let model = crate::seed::test_model(v.short);
        let req = request(&model, &chs, &[], None, dir.path());
        let mut r = rig(v, mem.clone());
        r.panel.skip_receive = true;
        let e = r.session().program(&req).unwrap_err();
        assert!(e.contains("did not answer") && e.contains("Nothing was written") && e.contains("-prewrite-"), "{e}");
        assert!(e.contains("The radio is as it was") && !e.contains("a mix"), "{e}");
        assert!(r.mem() == mem);

        let mut r = rig(v, mem.clone());
        r.panel.cancel = true;
        let e = r.session().program(&req).unwrap_err();
        assert!(e.contains("Cancelled"), "{e}");
        assert!(e.contains("The radio is as it was") && !e.contains("a mix"), "{e}");
        assert_eq!(r.radio.lock().unwrap().ignored, 0);

        // A header the radio or the cable turns down has written nothing either.
        for (refuse, mute) in [(Some(0), None), (None, Some(0))] {
            let mut r = rig(v, mem.clone());
            {
                let mut radio = r.radio.lock().unwrap();
                radio.refuse_block = refuse;
                radio.mute_at = mute;
            }
            let e = r.session().program(&req).unwrap_err();
            assert!(e.contains("Nothing was written") && !e.contains("partly"), "{e}");
            assert!(e.contains("The radio is as it was") && !e.contains("a mix"), "{e}");
        }

        for (refuse, die, mute) in [(Some(7), None, None), (None, Some(200), None), (None, None, Some(9))] {
            let mut r = rig(v, mem.clone());
            {
                let mut radio = r.radio.lock().unwrap();
                radio.refuse_block = refuse;
                radio.die_at = die;
                radio.mute_at = mute;
            }
            let e = r.session().program(&req).unwrap_err();
            assert!(e.contains("partly written") && e.contains("a mix") && e.contains("Restore backup"), "{e}");
            assert_eq!(r.radio.lock().unwrap().writes, 0);
        }
    }
}

#[test]
fn a_settings_write_that_changes_nothing_asks_for_nothing_more() {
    let dir = TempDir::new("settings");
    for (v, mem, schema) in cases() {
        let mut r = rig(v, mem.clone());
        let same = settings::decode_settings(v.fields, &mem, schema).unwrap();
        let rep = r.session().write_settings(&same, schema, dir.path()).unwrap();
        assert_eq!(r.presses(), "SEND");
        assert!(rep.note.unwrap().contains("nothing was written"));
        let rep = r.session().write_settings(&json!({"apo": "1.5 h"}), schema, dir.path()).unwrap();
        assert_eq!(r.presses(), "SEND SEND RCV SEND");
        assert_eq!((rep.verified, rep.fields_written), (Some(true), 1));
        assert_eq!(r.mem()[0x3A], 3);

        // Broken off half way: the advice names the window with the button.
        r.radio.lock().unwrap().die_at = Some(200);
        let e = r.session().write_settings(&json!({"apo": "2.0 h"}), schema, dir.path()).unwrap_err();
        assert!(e.contains("partly written") && e.contains("in the Program Radio window"), "{e}");
    }
}

#[test]
fn a_restore_reads_first_and_only_the_same_version_is_written() {
    for (v, file, _) in cases() {
        let mut changed = file.clone();
        changed[v.layout.sides[0].memory + 2] ^= 0x01;
        fix_checksum(v.layout, &mut changed);
        let mut r = rig(v, changed);
        r.session().restore(&file).unwrap();
        assert_eq!(r.presses(), "SEND RCV SEND");
        assert!(r.mem() == file);

        // A European radio (its version byte is 75 on the FT-7900E).
        let mut eu = file.clone();
        eu[6] = 0x75;
        fix_checksum(v.layout, &mut eu);
        let mut r = rig(v, eu);
        let e = r.session().restore(&file).unwrap_err();
        assert!(e.contains("different version") && r.presses() == "SEND", "{e}");

        // A damaged file never reaches the radio.
        let mut bad = file.clone();
        bad[100] ^= 0xFF;
        let mut r = rig(v, file);
        assert!(r.session().restore(&bad).unwrap_err().contains("checksum"));
        assert_eq!(r.presses(), "");
    }
}

#[test]
fn restore_files_are_judged_by_shape_model_code_and_chirps_metadata() {
    let drivers = [&DRIVER_FT7800, &DRIVER_FT7900, &DRIVER_FT8800, &DRIVER_FT8900];
    for (i, (v, file, _)) in cases().into_iter().enumerate() {
        let d = drivers[i];
        assert_eq!(d.0.key, v.key);
        assert!(d.check_restore_image(&file).is_ok());
        assert!(d.check_restore_image(&file[..1000]).is_err());
        let other = &cases()[(i + 2) % 4].1;
        assert!(d.check_restore_image(other).is_err(), "{} takes no other radio's image", v.short);
        assert!(!d.hardware_verified() && d.carries_profile_settings());
    }
    // CHIRP's own save, trailer and all: one class for the FT-7800 and FT-7900.
    let mut saved = cases()[0].1.clone();
    saved.extend_from_slice(CHIRP_METADATA_MAGIC);
    // {"rclass": "FT7800Radio", "vendor": "Yaesu", "model": "FT-7800/7900"}
    saved.extend_from_slice(
        b"eyJyY2xhc3MiOiAiRlQ3ODAwUmFkaW8iLCAidmVuZG9yIjogIllhZXN1IiwgIm1vZGVsIjogIkZULTc4MDAvNzkwMCJ9",
    );
    for d in &drivers[..2] {
        assert!(d.check_restore_image(&saved).is_ok(), "{:?}", d.check_restore_image(&saved));
        assert_eq!(d.restore_len(&saved), d.0.layout.image_len);
    }
}

/// Switching the radio on can put a stray byte on the line the app is already
/// listening to; even one that looks like the header's first letter.
#[test]
fn stray_bytes_before_the_header_are_skipped() {
    for (v, mem, _) in cases() {
        let mut r = rig(v, mem.clone());
        r.radio.lock().unwrap().noise = vec![0x00, 0xFF, b'A', b'A', b'H'];
        assert!(r.session().read("Backup").unwrap() == mem, "{}", v.short);
    }
}
