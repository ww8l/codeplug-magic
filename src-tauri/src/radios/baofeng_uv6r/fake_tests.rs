//! The UV-6R's clone session against a mock radio (#168).
//!
//! [`FakeUv6r`] answers the protocol CHIRP's `baofeng_common` speaks to a
//! UV-6R — the magic, `02` for the 8-byte ident, `06`, then `S` reads with no
//! leading ack (`_ack_block = False`) and `X` writes of 0x10 — over 0x2000
//! bytes, and records what it was sent. It is the radio that
//! `scratchpad/baofeng_uv6r/vm/piperadio.ps1` played to Baofeng's own
//! programmer, which read and wrote it without complaint. It proves the
//! SEQUENCING: the probe reads, the dropped-byte re-read, which blocks a write
//! sends, that a change CHIRP's upload would not make is refused before
//! anything is written, that a refused block stops the write, that another
//! model's radio is refused.
//!
//! ⚠ It cannot prove the wire format or the map: it replays what CHIRP and
//! the vendor programmer believe. Nobody here has put a UV-6R on a cable.

use super::*;
use crate::radios::fake_port::{FakePort, FakeRadio};

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Idle,
    Magic,
    Ident,
    Clone,
}

pub(crate) struct FakeUv6r {
    magic: &'static [u8; 7],
    ident: [u8; IDENT_LEN],
    state: State,
    pub mem: Vec<u8>,
    pub reads: Vec<(u16, u8)>,
    pub writes: Vec<u16>,
    pub idents: usize,
    /// Refuse (answer 0x15 to) a write of this address.
    pub refuse_write: Option<u16>,
    /// A "dropped byte" radio: a 0x40 read at 0x1FC0 comes back with 0xFF in
    /// its byte 15; 0x10 reads are right.
    pub dropped: bool,
}

impl FakeUv6r {
    pub fn new() -> Self {
        let file = settings::tests::real_image();
        let mut ident = [0u8; IDENT_LEN];
        ident.copy_from_slice(&file[MEM_LEN..]);
        Self {
            magic: MAGIC,
            ident,
            state: State::Idle,
            mem: file[..MEM_LEN].to_vec(),
            reads: Vec::new(),
            writes: Vec::new(),
            idents: 0,
            refuse_write: None,
            dropped: false,
        }
    }
}

impl FakeRadio for FakeUv6r {
    fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
        if req.is_empty() {
            return 0;
        }
        // The magic starts a session from anywhere (the program's second
        // session follows the read's without a power cycle).
        if req[0] == 0x50 && !matches!(self.state, State::Magic | State::Ident) {
            if req.len() < 7 {
                return 0;
            }
            if &req[..7] == self.magic {
                out.push(ACK);
                self.state = State::Magic;
            } else {
                self.state = State::Idle; // silence: not this radio's magic
            }
            return 7;
        }
        match (self.state, req[0]) {
            (State::Magic, 0x02) => {
                out.extend_from_slice(&self.ident);
                self.state = State::Ident;
                1
            }
            (State::Ident, ACK) => {
                out.push(ACK);
                self.idents += 1;
                self.state = State::Clone;
                1
            }
            (State::Clone, b'S') => {
                if req.len() < 4 {
                    return 0;
                }
                let addr = u16::from_be_bytes([req[1], req[2]]);
                let len = req[3];
                self.reads.push((addr, len));
                // No leading ack, ever: an ack here would be read as the
                // reply's first byte and fail the header check.
                let mut data = self.mem[addr as usize..addr as usize + len as usize].to_vec();
                if self.dropped && addr == 0x1FC0 && len == 0x40 {
                    data[15] = 0xFF;
                }
                out.extend_from_slice(&[b'X', req[1], req[2], len]);
                out.extend_from_slice(&data);
                4
            }
            // The host's ack of a block read.
            (State::Clone, ACK) => 1,
            (State::Clone, b'X') => {
                if req.len() < 4 + WRITE_BLOCK {
                    return 0;
                }
                assert_eq!(req[3] as usize, WRITE_BLOCK);
                let addr = u16::from_be_bytes([req[1], req[2]]);
                if self.refuse_write == Some(addr) {
                    out.push(0x15);
                } else {
                    let at = addr as usize;
                    self.mem[at..at + WRITE_BLOCK].copy_from_slice(&req[4..4 + WRITE_BLOCK]);
                    self.writes.push(addr);
                    out.push(ACK);
                }
                4 + WRITE_BLOCK
            }
            (s, b) => panic!("byte 0x{b:02X} in state {s:?}"),
        }
    }
}

fn port() -> FakePort<FakeUv6r> {
    FakePort::new(FakeUv6r::new())
}

fn read(p: &mut FakePort<FakeUv6r>) -> Vec<u8> {
    let ident = ident_radio(p).unwrap();
    download(p, &ident).unwrap()
}

#[test]
fn download_probes_then_reads_the_whole_map_and_appends_the_ident() {
    let mut p = port();
    let image = read(&mut p);
    assert_eq!(image.len(), IMAGE_LEN);
    assert_eq!(&image[..MEM_LEN], &p.radio.mem[..]);
    assert_eq!(&image[MEM_LEN..], &p.radio.ident);
    let reads = &p.radio.reads;
    assert_eq!(&reads[..3], &[(0x1E80, 0x40), (0x1EC0, 0x40), (0x1FC0, 0x40)]);
    assert_eq!(reads.len(), 3 + MEM_LEN / 0x40);
    assert_eq!(reads[3], (0x0000, 0x40));
    assert_eq!(*reads.last().unwrap(), (0x1FC0, 0x40));
    assert!(check_restore_image(&image).is_ok());
    assert_eq!(image, settings::tests::real_image(), "the anchor, byte for byte");
}

#[test]
fn a_dropped_byte_radio_has_its_last_block_read_in_sixteens() {
    let mut p = port();
    p.radio.dropped = true;
    let image = read(&mut p);
    assert_eq!(&image[..MEM_LEN], &p.radio.mem[..], "the 0x10 reads carry the true byte");
    let tail: Vec<_> = p.radio.reads.iter().rev().take(4).rev().copied().collect();
    assert_eq!(tail, vec![(0x1FC0, 0x10), (0x1FD0, 0x10), (0x1FE0, 0x10), (0x1FF0, 0x10)]);
}

#[test]
fn another_models_radio_is_refused_before_anything_is_read() {
    let mut p = port();
    p.radio.magic = crate::radios::btech_uv5x3::MAGIC_UV5X3;
    let e = ident_radio(&mut p).unwrap_err();
    assert!(e.contains("UV-6R"), "{e}");
    assert!(p.radio.reads.is_empty() && p.radio.writes.is_empty());
}

#[test]
fn a_radio_that_is_not_a_uv6r_by_its_ids_is_not_written() {
    // Same handshake, but CHIRP's model_match fails on what was read.
    let mut p = port();
    p.radio.mem[MODEL_AT..MODEL_AT + 5].copy_from_slice(b"UV-5R");
    let base = read(&mut p);
    assert!(check_model(&base, "radio").is_err());
}

#[test]
fn a_settings_change_writes_only_its_block_and_reads_back_true() {
    let mut p = port();
    let base = read(&mut p);
    let mut image = base.clone();
    image[0x0E20] = 5; // squelch
    let (ok, note) = write_changed(&mut p, &base, &image, |e| e).unwrap();
    assert!(ok, "{note:?}");
    assert_eq!(p.radio.writes, vec![0x0E20]);
    assert_eq!(p.radio.mem[0x0E20], 5);
    assert_eq!(p.radio.idents, 3, "read, write and read-back sessions");
}

#[test]
fn nothing_changed_means_nothing_written() {
    let mut p = port();
    let base = read(&mut p);
    let (ok, note) = write_changed(&mut p, &base, &base, |e| e).unwrap();
    assert!(ok && note.is_some());
    assert!(p.radio.writes.is_empty());
    assert_eq!(p.radio.idents, 1);
}

#[test]
fn a_change_chirp_would_not_upload_is_refused_before_anything_is_written() {
    // 0x1800-0x1E80 is outside every range CHIRP's upload writes.
    let mut p = port();
    let base = read(&mut p);
    let mut image = base.clone();
    image[0x0000] ^= 1;
    image[0x1900] ^= 1;
    let e = write_changed(&mut p, &base, &image, |e| e).unwrap_err();
    assert!(e.contains("0x1900") && e.contains("Nothing was written"), "{e}");
    assert!(p.radio.writes.is_empty());
}

#[test]
fn a_radio_whose_aux_matches_takes_the_aux_ranges() {
    // The UV-6R is a Baofeng: when its aux memory matches the image's (an
    // image just read from it), CHIRP writes 0x1E80-0x2000 and never
    // 0x0DF0-0x0E00.
    let mut p = port();
    let base = read(&mut p);
    let mut image = base.clone();
    image[0x1E90] ^= 1;
    assert!(write_changed(&mut p, &base, &image, |e| e).is_ok());
    assert_eq!(p.radio.writes, vec![0x1E90]);

    let mut p = port();
    let base = read(&mut p);
    let mut image = base.clone();
    image[0x0DF5] ^= 1;
    assert!(write_changed(&mut p, &base, &image, |e| e).is_err());
    assert!(p.radio.writes.is_empty());
}

#[test]
fn a_dropped_byte_radio_whose_aux_differs_is_not_written() {
    let mut p = port();
    p.radio.dropped = true;
    let base = read(&mut p);
    let mut image = base.clone();
    image[0x1F00] ^= 1; // the image's aux area no longer matches the radio's
    image[0x0E20] = 5;
    let e = write_changed(&mut p, &base, &image, |e| e).unwrap_err();
    assert!(e.contains("Image not supported by radio"), "{e}");
    assert!(p.radio.writes.is_empty());
}

#[test]
fn a_refused_block_stops_the_write() {
    let mut p = port();
    p.radio.refuse_write = Some(0x0010);
    let base = read(&mut p);
    let mut image = base.clone();
    for at in [0x0000, 0x0010, 0x0020] {
        image[at] ^= 1;
    }
    let e = write_changed(&mut p, &base, &image, |e| format!("HINT {e}")).unwrap_err();
    assert!(e.starts_with("HINT") && e.contains("0x0010"), "{e}");
    assert_eq!(p.radio.writes, vec![0x0000], "nothing after the refused block");
}

#[test]
fn a_channel_program_reads_back_as_the_channel() {
    let mut p = port();
    let base = read(&mut p);
    let mut image = base.clone();
    let slots = vec![SlotChannel {
        slot: 1,
        name: "Simplex".into(),
        channel: Channel { rx_freq: 446.0, mode: Some("NFM".into()), ..Default::default() },
    }];
    patch_image(&crate::seed::test_model("UV-6R"), &mut image, &slots);
    let (ok, note) = write_changed(&mut p, &base, &image, |e| e).unwrap();
    assert!(ok, "{note:?}");
    let back = read(&mut p);
    let decoded = decode_channels(&back);
    assert_eq!(decoded.len(), 1, "every other slot emptied");
    assert_eq!(decoded[0].index, 1);
    assert_eq!(decoded[0].name, "Simplex");
    assert_eq!(decoded[0].mode, "NFM");
    assert!((decoded[0].rx_mhz - 446.0).abs() < 1e-9);
    assert_eq!(decoded[0].tx_mhz, Some(446.0));
}

#[test]
fn a_settings_profile_reaches_the_radio_with_the_channels() {
    let mut p = port();
    let base = read(&mut p);
    let mut image = base.clone();
    let slots = vec![SlotChannel {
        slot: 0,
        name: "CALL".into(),
        channel: Channel { rx_freq: 146.52, mode: Some("FM".into()), ..Default::default() },
    }];
    patch_image(&crate::seed::test_model("UV-6R"), &mut image, &slots);
    let n = settings::apply_profile_settings(
        &mut image,
        crate::seed::BAOFENG_UV6R_SCHEMA,
        r#"{"settings.squelch": "3", "settings.beep": false}"#,
    )
    .unwrap();
    assert_eq!(n, 2);
    let (ok, note) = write_changed(&mut p, &base, &image, |e| e).unwrap();
    assert!(ok, "{note:?}");
    assert_eq!(p.radio.mem[0x0E20] & 0x0F, 3);
    assert_eq!(p.radio.mem[0x0E28] & 1, 0);
    assert_eq!(decode_channels(&p.radio.mem)[0].name, "CALL");
}
