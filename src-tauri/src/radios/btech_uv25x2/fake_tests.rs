//! The family's clone session against a mock radio (#168).
//!
//! [`FakeMobile`] answers the protocol CHIRP's `btech.py` speaks and records
//! what it was sent. It proves the SEQUENCING: what is read, which blocks a
//! write sends, that a refused block stops the write, that another model's
//! radio is refused before anything is written, that a radio still restarting
//! is asked again.
//!
//! ⚠ It cannot prove the wire format or the map: it replays what CHIRP
//! believes. Nobody here has put one of these radios on a cable.

use std::sync::{Arc, Mutex, MutexGuard};

use super::*;
use crate::radios::fake_port::{FakePort, FakeRadio};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Damage {
    NoiseFirst,
    CutShort,
    /// The magic goes unheard; a stray byte is on the line.
    OnlyNoise,
}

pub(crate) struct FakeMobile {
    v: &'static Variant,
    fingerprint: &'static str,
    in_session: bool,
    /// Magics to ignore first, as a restarting radio does.
    pub deaf: usize,
    /// Spoil the next identify reply.
    pub damage: Option<Damage>,
    pub mem: Vec<u8>,
    pub reads: Vec<(usize, usize)>,
    pub writes: Vec<usize>,
    pub idents: usize,
    /// Times the port was opened.
    pub opened: usize,
    /// Answer 0x15 to a write of this address.
    pub refuse_write: Option<usize>,
    /// Put this byte in front of every write acknowledgement.
    pub stray: Option<u8>,
    /// Answer the 06 in front of a write frame as well as the frame.
    pub answers_each_06: bool,
    /// Acknowledge writes and store nothing.
    pub forgets: bool,
}

/// CHIRP's test image for a radio on this variant's map, with its fingerprint.
pub(crate) fn image_for(v: &Variant) -> Vec<u8> {
    let file: &[u8] = match v.layout {
        Layout::Color => include_bytes!("testdata/uv25x4-chirp.img"),
        Layout::Mono => include_bytes!("testdata/mini8900-chirp.img"),
    };
    let mut image = file.to_vec();
    let fp = v.fingerprints[0].as_bytes();
    image[FINGERPRINT_AT..FINGERPRINT_AT + fp.len()].copy_from_slice(fp);
    image
}

impl FakeMobile {
    pub fn new(v: &'static Variant) -> Self {
        Self {
            v,
            fingerprint: v.fingerprints[0],
            in_session: false,
            deaf: 0,
            damage: None,
            mem: image_for(v),
            reads: Vec::new(),
            writes: Vec::new(),
            idents: 0,
            opened: 0,
            refuse_write: None,
            stray: None,
            answers_each_06: false,
            forgets: false,
        }
    }

    /// The port was opened again, which ends any session.
    pub fn hang_up(&mut self) {
        self.in_session = false;
        self.opened += 1;
    }
}

impl FakeRadio for FakeMobile {
    fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
        match req {
            [] => 0,
            [0x55, ..] => {
                if req.len() < 8 {
                    return 0;
                }
                if &req[..8] != self.v.magic {
                    return 8; // silence: not this radio's magic
                }
                // One session per opening of the port is all that is known to work.
                if self.in_session {
                    return 8;
                }
                if self.deaf > 0 {
                    self.deaf -= 1;
                    return 8;
                }
                let damage = self.damage.take();
                if matches!(damage, Some(Damage::OnlyNoise)) {
                    out.push(0xFE);
                    return 8;
                }
                // The layout of a real KT8900's reply (CHIRP issue 2673).
                let mut reply = vec![ACK];
                reply.extend_from_slice(b"\x01\x03\x06\x01\x07\x04\x04\x00\x00\x04\x08\x00WHKJHTY288");
                reply.extend_from_slice(self.fingerprint.as_bytes());
                reply.resize(IDENT_REPLY - 1, b'0');
                reply.push(0x55);
                match damage {
                    Some(Damage::NoiseFirst) => out.push(0xFE),
                    Some(Damage::CutShort) => reply.truncate(20),
                    _ => {}
                }
                out.extend(reply);
                self.in_session = true;
                self.idents += 1;
                8
            }
            // The end of a read.
            [ACK, 0x55, ..] => 1,
            [ACK, cmd @ (b'S' | b'X'), rest @ ..] => {
                assert!(self.in_session, "a frame outside a session");
                if rest.len() < 3 {
                    return 0;
                }
                let (addr, len) = (usize::from(rest[0]) << 8 | usize::from(rest[1]), usize::from(rest[2]));
                if *cmd == b'S' {
                    self.reads.push((addr, len));
                    out.extend_from_slice(&[ACK, b'X', rest[0], rest[1], rest[2]]);
                    out.extend_from_slice(&self.mem[addr..addr + len]);
                    return 5;
                }
                if rest.len() < 3 + len {
                    return 0;
                }
                assert_eq!(len, WRITE_BLOCK);
                if self.refuse_write == Some(addr) {
                    out.push(0x15);
                    return 5 + len;
                }
                if !self.forgets {
                    self.mem[addr..addr + len].copy_from_slice(&rest[3..3 + len]);
                }
                self.writes.push(addr);
                if self.answers_each_06 {
                    out.push(ACK);
                }
                out.extend(self.stray);
                out.push(ACK);
                5 + len
            }
            [ACK] => 0,
            _ => panic!("unexpected bytes {:02X?}", &req[..req.len().min(8)]),
        }
    }
}

pub(crate) fn port(v: &'static Variant) -> FakePort<FakeMobile> {
    FakePort::new(FakeMobile::new(v))
}

/// A radio on the desk: its port can be opened more than once.
struct Desk(Arc<Mutex<FakeMobile>>);

struct OnCable(Arc<Mutex<FakeMobile>>);

impl FakeRadio for OnCable {
    fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
        self.0.lock().unwrap().step(req, out)
    }
}

impl Desk {
    fn new(v: &'static Variant) -> Self {
        Desk(Arc::new(Mutex::new(FakeMobile::new(v))))
    }

    fn open(&self) -> Result<Box<dyn SerialPort>, String> {
        self.0.lock().unwrap().hang_up();
        Ok(Box::new(FakePort::new(OnCable(self.0.clone()))))
    }

    fn radio(&self) -> MutexGuard<'_, FakeMobile> {
        self.0.lock().unwrap()
    }

    fn read(&self, v: &Variant) -> Vec<u8> {
        read_session(&mut || self.open(), v).unwrap().1
    }

    fn write(&self, v: &Variant, base: &[u8], image: &[u8]) -> Result<(bool, Option<String>), String> {
        write_changed(&mut || self.open(), v, base, image, |e| format!("HINT {e}"))
    }
}

#[test]
fn download_reads_the_whole_map_in_the_models_blocks() {
    for v in family() {
        let p = Desk::new(v);
        let image = p.read(v);
        assert_eq!(image, p.radio().mem, "{}", v.key);
        let want: Vec<_> = (0..IMAGE_LEN).step_by(v.read_block).map(|a| (a, v.read_block)).collect();
        assert_eq!(p.radio().reads, want, "{}", v.key);
        assert!(check_restore_image(v, &image).is_ok(), "{}", v.key);
        // CHIRP issue 11851: this one drops data from 0x40 reads.
        assert_eq!(v.read_block == 0x10, v.key == "qyt_kt8900d", "{}", v.key);
    }
}

#[test]
fn every_fingerprint_chirp_knows_is_taken() {
    for v in family() {
        for &fp in v.fingerprints {
            let p = Desk::new(v);
            p.radio().fingerprint = fp;
            let (_, ident) = connect(&mut || p.open(), v).unwrap();
            assert_eq!(identity(v, &ident).ident_ascii.as_deref(), Some(fp));
        }
    }
}

#[test]
fn another_model_is_named_and_an_unknown_one_refused() {
    // Same magic, another fingerprint: only the reply can say.
    let gen1 = &VARIANT;
    let p = Desk::new(&crate::radios::btech_uv25x2g2::VARIANT);
    let e = connect(&mut || p.open(), gen1).err().unwrap();
    assert!(e.contains("UV-25X2 Gen 2") && e.contains("Nothing was written"), "{e}");
    assert_eq!(p.radio().idents, 1, "asked once: the answer was clear");

    let p = Desk::new(gen1);
    p.radio().fingerprint = "UC9999";
    let e = connect(&mut || p.open(), gen1).err().unwrap();
    assert!(e.contains("UC9999") && e.contains("UC2012"), "{e}");
    assert!(p.radio().reads.is_empty() && p.radio().writes.is_empty());
}

/// What real radios answered, from the recordings owners attached to CHIRP's
/// issues 2673 (a KT8900 and a KT8900R) and 4269 (a KT8900D).
#[test]
fn recorded_radios_are_recognized() {
    let kt8900 = "0601030601070404000004080057484b4a4854593238384d3239313534553838303030303030303030303030303030303055";
    let kt8900d = "0601030601070400010000202020202020020000020700000100005643323030320400000408000001030500030900000155";
    let kt8900r = "0601030601070400000000485459333838020400020700000000004d33473231340400000408000000000000000000000055";
    struct Says(Vec<u8>);
    impl FakeRadio for Says {
        fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
            if req.len() < 8 {
                return 0;
            }
            out.extend(&self.0);
            8
        }
    }
    let says = |hex: &str| {
        let bytes = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect::<Vec<_>>();
        assert_eq!(bytes.len(), IDENT_REPLY);
        move || Ok(Box::new(FakePort::new(Says(bytes.clone()))) as Box<dyn SerialPort>)
    };
    let (k, d) = (&crate::radios::qyt_kt8900::VARIANT, &crate::radios::qyt_kt8900d::VARIANT);
    assert!(connect(&mut says(kt8900), k).is_ok());
    assert!(connect(&mut says(kt8900d), d).is_ok());
    let e = connect(&mut says(kt8900), d).err().unwrap();
    assert!(e.contains("answers as a KT8900, not"), "{e}");
    for v in family() {
        assert!(connect(&mut says(kt8900r), v).is_err(), "{}: a three-band KT8900R", v.key);
    }
}

#[test]
fn a_radio_that_answers_every_06_is_still_written_whole() {
    let p = Desk::new(&VARIANT);
    p.radio().answers_each_06 = true;
    let base = p.read(&VARIANT);
    let mut image = base.clone();
    for at in (0..WRITE_END).step_by(0x35) {
        image[at] ^= 1;
    }
    assert!(p.write(&VARIANT, &base, &image).unwrap().0);
    assert_eq!(p.radio().mem, image);
}

#[test]
fn a_radio_lost_after_the_backup_is_called_untouched() {
    let p = Desk::new(&VARIANT);
    let base = p.read(&VARIANT);
    p.radio().deaf = usize::MAX;
    let mut image = base.clone();
    image[0x0E02] ^= 1;
    let e = p.write(&VARIANT, &base, &image).unwrap_err();
    assert!(e.contains("not written") && !e.contains("HINT"), "{e}");
    assert!(p.radio().writes.is_empty());
}

#[test]
fn a_restore_writes_all_but_the_band_limits_and_identity() {
    for v in family() {
        let p = Desk::new(v);
        let mut backup = p.read(v);
        backup[0x0E02] ^= 1;
        backup[0x3080] ^= 1;
        backup[0x3D80] ^= 1;
        restore(v, &mut || p.open(), &backup).unwrap();
        let r = p.radio();
        assert_eq!(r.writes, (0..WRITE_END).step_by(WRITE_BLOCK).collect::<Vec<_>>(), "{}", v.key);
        assert_eq!(r.mem[..WRITE_END], backup[..WRITE_END], "{}", v.key);
        assert_ne!(r.mem[0x3D80], backup[0x3D80], "{}", v.key);
        assert_eq!(r.opened, 3);
    }
}

#[test]
fn a_radio_that_is_restarting_is_asked_again() {
    let p = Desk::new(&VARIANT);
    p.radio().deaf = IDENT_TRIES - 1;
    assert!(connect(&mut || p.open(), &VARIANT).is_ok());
    assert_eq!(p.radio().opened, 1, "silence is asked again on the same opening");
    p.radio().deaf = IDENT_TRIES;
    let e = connect(&mut || p.open(), &VARIANT).err().unwrap();
    assert!(e.contains("no response") && e.contains("cable"), "{e}");
}

/// The radio took the magic, so it hears no other until the port is reopened.
#[test]
fn a_damaged_identify_reply_opens_the_port_again() {
    for (damage, opened) in [(Damage::NoiseFirst, 2), (Damage::CutShort, 2), (Damage::OnlyNoise, 1)] {
        let p = Desk::new(&VARIANT);
        p.radio().damage = Some(damage);
        assert!(connect(&mut || p.open(), &VARIANT).is_ok(), "{damage:?}");
        assert_eq!(p.radio().opened, opened, "{damage:?}");
    }
}

#[test]
fn a_settings_change_writes_only_its_block_and_reads_back_true() {
    for v in family() {
        let p = Desk::new(v);
        let base = p.read(v);
        let schema = crate::seed::btech_uv25x2_family_schema(v.key);
        let mut image = base.clone();
        let n = settings::apply_profile_settings(v, &mut image, schema, r#"{"settings.sql": "7"}"#);
        assert_eq!(n.unwrap(), 1, "{}", v.key);
        let (ok, note) = p.write(v, &base, &image).unwrap();
        assert!(ok, "{}: {note:?}", v.key);
        assert_eq!(p.radio().writes, vec![0x0E00], "{}", v.key);
        assert_eq!(p.radio().mem[0x0E02], 7, "menu 2");
        let r = p.radio();
        assert_eq!((r.idents, r.opened), (3, 3), "{}: read, write, read-back, each on its own opening", v.key);
    }
}

#[test]
fn nothing_changed_means_nothing_written() {
    let p = Desk::new(&VARIANT);
    let base = p.read(&VARIANT);
    let (ok, note) = p.write(&VARIANT, &base, &base).unwrap();
    assert!(ok && note.is_some());
    assert!(p.radio().writes.is_empty());
    assert_eq!(p.radio().idents, 1);
}

#[test]
fn a_change_to_the_band_limits_is_refused_before_anything_is_written() {
    let p = Desk::new(&VARIANT);
    let base = p.read(&VARIANT);
    let mut image = base.clone();
    image[0x0E02] ^= 1;
    image[0x3D80] ^= 1;
    let e = p.write(&VARIANT, &base, &image).unwrap_err();
    assert!(e.contains("0x3D80") && e.contains("Nothing was written"), "{e}");
    assert!(p.radio().writes.is_empty());
}

#[test]
fn a_refused_block_stops_the_write() {
    let p = Desk::new(&VARIANT);
    p.radio().refuse_write = Some(0x0010);
    let base = p.read(&VARIANT);
    let mut image = base.clone();
    for at in [0x0000, 0x0010, 0x0020] {
        image[at] ^= 1;
    }
    let e = p.write(&VARIANT, &base, &image).unwrap_err();
    assert!(e.starts_with("HINT") && e.contains("0x0010") && e.contains("0x15"), "{e}");
    assert_eq!(p.radio().writes, vec![0x0000], "nothing after the refused block");
}

#[test]
fn one_stray_byte_before_an_acknowledgement_is_allowed() {
    let p = Desk::new(&VARIANT);
    p.radio().stray = Some(0x05);
    let base = p.read(&VARIANT);
    let mut image = base.clone();
    image[0x0E02] ^= 1;
    assert!(p.write(&VARIANT, &base, &image).unwrap().0);
}

#[test]
fn a_write_the_radio_did_not_keep_is_reported() {
    let p = Desk::new(&VARIANT);
    p.radio().forgets = true;
    let base = p.read(&VARIANT);
    let mut image = base.clone();
    image[0x0E02] ^= 1;
    let (ok, note) = p.write(&VARIANT, &base, &image).unwrap();
    assert!(!ok);
    assert!(note.unwrap().contains("0x0E02"));
}

#[test]
fn a_channel_program_reads_back_as_the_channel() {
    for (v, model) in [
        (&crate::radios::btech_uv25x4::VARIANT, "UV-25X4"),
        (&crate::radios::waccom_mini8900::VARIANT, "MINI-8900"),
    ] {
        let p = Desk::new(v);
        let base = p.read(v);
        let mut image = base.clone();
        let slots = [SlotChannel {
            slot: 1,
            name: "Repeater".into(),
            channel: Channel {
                rx_freq: 146.94,
                duplex: Some("-".into()),
                offset: Some(0.6),
                mode: Some("NFM".into()),
                ..Default::default()
            },
        }];
        patch_image(v, &crate::seed::test_model(model), &mut image, &slots);
        let (ok, note) = p.write(v, &base, &image).unwrap();
        assert!(ok, "{note:?}");
        let back = p.read(v);
        let decoded = decode_channels(v, &back);
        assert_eq!(decoded.len(), 1, "every other slot emptied");
        let d = &decoded[0];
        assert_eq!((d.index, d.mode.as_deref(), d.shift.as_deref()), (1, Some("NFM"), Some("-0.600")));
        assert_eq!(d.name, "REPEATER"[..v.layout.name_len()], "{model}");
        assert_eq!(&back[0x0C80..0x1000], &base[0x0C80..0x1000], "settings untouched");
        assert_eq!(&back[0x1C80..], &base[0x1C80..], "nothing past the names");
    }
}
