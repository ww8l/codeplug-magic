//! The UV-17Pro family's clone session against a mock radio (#168).
//!
//! [`FakeUv17`] answers the protocol CHIRP's `baofeng_uv17Pro.py` speaks —
//! ident, `F`, `M`, `SEND`, then `R` / `W` blocks under the keystream the
//! `SEND` frame chose — over a 64 KB address space, and records what it was
//! sent. It proves the SEQUENCING: which segments are read, that a write sends
//! only the segments that changed and keeps the keystream, that a refused
//! block stops the write, that a radio answering another ident is refused.
//!
//! ⚠ It cannot prove the wire format or that a model is right: it replays what
//! CHIRP believes. Nobody here has put one of these radios on a cable.

use super::*;
use crate::radios::binteradio_bt9000::ENCRYPT_STRINGS;
use crate::radios::fake_port::{FakePort, FakeRadio};

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Idle,
    Probed,
    Clone,
}

pub(crate) struct FakeUv17 {
    ident: &'static [u8; 16],
    m_reply: Vec<u8>,
    /// The keystream row the radio uses, from its own reading of SEND.
    key: Option<[u8; 4]>,
    state: State,
    /// Radio address space.
    pub mem: Vec<u8>,
    pub reads: Vec<u16>,
    pub writes: Vec<u16>,
    /// Refuse (answer 0x15 to) a write of this address.
    pub refuse_write: Option<u16>,
    /// `E`s received.
    pub ends: usize,
    /// Answer a read of this address with a header that does not start `R`.
    pub bad_header_at: Option<u16>,
}

impl FakeUv17 {
    pub fn new(v: &Variant) -> Self {
        let mut mem = vec![0xFFu8; 0x10000];
        mem[0x9000] = 3; // squelch
        Self {
            ident: v.ident,
            m_reply: vec![0x20; v.m_len],
            key: None,
            state: State::Idle,
            mem,
            reads: Vec::new(),
            writes: Vec::new(),
            refuse_write: None,
            ends: 0,
            bad_header_at: None,
        }
    }
}

impl FakeRadio for FakeUv17 {
    fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
        if req.is_empty() {
            return 0;
        }
        // An ident starts a session, but not inside one: a radio still in clone
        // mode would not take it.
        if req[0] == b'P' && self.state == State::Idle {
            if req.len() < 16 {
                return 0;
            }
            if &req[..16] == self.ident {
                out.push(ACK);
                self.state = State::Probed;
            }
            return 16;
        }
        match (self.state, req[0]) {
            (State::Idle, b) => panic!("byte 0x{b:02X} before an ident"),
            (State::Clone, b'E') => {
                self.state = State::Idle;
                self.ends += 1;
                1
            }
            (State::Probed, b'F') => {
                out.extend_from_slice(&[0x01; 16]);
                1
            }
            (State::Probed, b'M') => {
                out.extend_from_slice(&self.m_reply);
                1
            }
            (State::Probed, b'S') => {
                if req.len() < 25 {
                    return 0;
                }
                let mut frame = [0u8; 25];
                frame.copy_from_slice(&req[..25]);
                // The radio's own reading of the frame: the BT-9000 rule.
                let code = frame[4];
                let idx = if code & 0x20 != 0 {
                    (code as usize - 0x20) * 2 + 1
                } else {
                    (code as usize - 0x10) * 2
                } + 1;
                self.key = Some(*ENCRYPT_STRINGS[frame[4 + idx] as usize]);
                self.state = State::Clone;
                out.push(ACK);
                25
            }
            (State::Clone, b'R') => {
                if req.len() < 4 {
                    return 0;
                }
                let addr = u16::from_be_bytes([req[1], req[2]]);
                let len = req[3] as usize;
                self.reads.push(addr);
                let mut data = self.mem[addr as usize..addr as usize + len].to_vec();
                apply_xor(&mut data, &self.key.unwrap());
                let lead = if self.bad_header_at == Some(addr) { 0x00 } else { b'R' };
                out.extend_from_slice(&[lead, req[1], req[2], req[3]]);
                out.extend_from_slice(&data);
                4
            }
            (State::Clone, b'W') => {
                if req.len() < 4 || req.len() < 4 + req[3] as usize {
                    return 0;
                }
                let addr = u16::from_be_bytes([req[1], req[2]]);
                let len = req[3] as usize;
                if self.refuse_write == Some(addr) {
                    out.push(0x15);
                    return 4 + len;
                }
                let mut data = req[4..4 + len].to_vec();
                apply_xor(&mut data, &self.key.unwrap());
                self.mem[addr as usize..addr as usize + len].copy_from_slice(&data);
                self.writes.push(addr);
                out.push(ACK);
                4 + len
            }
            (s, b) => panic!("byte 0x{b:02X} in state {s:?}"),
        }
    }
}

fn port(v: &Variant) -> FakePort<FakeUv17> {
    FakePort::new(FakeUv17::new(v))
}

#[test]
fn download_reads_every_segment_and_undoes_the_keystream() {
    for v in family() {
        let mut p = port(v);
        p.radio.mem[0x0000..0x0004].copy_from_slice(&[0x00, 0x20, 0x65, 0x14]);
        p.radio.mem[0xA000] = 7;
        let hs = handshake(&mut p, v).unwrap();
        let image = download(&mut p, &hs).unwrap();
        assert_eq!(image.len(), IMAGE_LEN);
        assert_eq!(&image[0..4], &[0x00, 0x20, 0x65, 0x14], "{}", v.key);
        assert_eq!(image[0x8040], 3, "{}: settings segment lands at 0x8040", v.key);
        assert_eq!(image[0x8080], 7, "{}: 0xA000 lands at 0x8080", v.key);
        assert_eq!(p.radio.reads.len(), IMAGE_LEN / BLOCK);
        assert_eq!(p.radio.reads[0], 0x0000);
        assert_eq!(*p.radio.reads.last().unwrap(), 0xD000);
    }
}

#[test]
fn a_sibling_ident_is_refused_before_anything_is_read() {
    let gps = &crate::radios::baofeng_uv17progps::VARIANT;
    let mut p = FakePort::new(FakeUv17::new(gps));
    let e = handshake(&mut p, &UV17PRO).err().expect("a GPS-class radio does not answer PROGRAMBFNORMALU");
    assert!(e.contains("UV-17Pro"), "{e}");
    assert!(p.radio.reads.is_empty() && p.radio.writes.is_empty());
}

#[test]
fn a_write_sends_only_the_changed_segments_and_reads_back_true() {
    let v = &UV17PRO;
    let mut p = port(v);
    let hs = handshake(&mut p, v).unwrap();
    let base = download(&mut p, &hs).unwrap();
    let mut image = base.clone();
    image[0x8040] = 5; // squelch, segment 0x9000 only
    let segs = changed_segments(&base, &image);
    assert_eq!(segs.len(), 1);
    assert_eq!(segs[0].address, 0x9000);
    let hs = handshake(&mut p, v).unwrap();
    upload_segments(&mut p, &hs, &image, &segs).unwrap();
    assert_eq!(p.radio.writes, vec![0x9000]);
    assert_eq!(p.radio.mem[0x9000], 5);
    let (ok, note) = verify_after_write(&mut p, v, &image, &segs).unwrap();
    assert!(ok, "{note:?}");
    assert_eq!(p.radio.ends, 3, "read, write and read-back each end their session");
}

#[test]
fn a_channel_program_writes_segment_zero_whole() {
    let v = &crate::radios::baofeng_5rm::VARIANT;
    let mut p = port(v);
    let hs = handshake(&mut p, v).unwrap();
    let base = download(&mut p, &hs).unwrap();
    let mut image = base.clone();
    let slots = vec![SlotChannel {
        slot: 0,
        name: "Simplex".into(),
        channel: Channel { rx_freq: 146.52, mode: Some("FM".into()), ..Default::default() },
    }];
    patch_image(v, &crate::seed::test_model("5RM"), &mut image, &slots);
    let segs = changed_segments(&base, &image);
    assert_eq!(segs.iter().map(|s| s.address).collect::<Vec<_>>(), vec![0x0000]);
    let hs = handshake(&mut p, v).unwrap();
    upload_segments(&mut p, &hs, &image, &segs).unwrap();
    assert_eq!(p.radio.writes.len(), 0x8040 / BLOCK);
    let hs = handshake(&mut p, v).unwrap();
    let back = download(&mut p, &hs).unwrap();
    let decoded = decode_channels(v, &back);
    assert_eq!(decoded.len(), 1);
    assert_eq!(decoded[0].name, "Simplex");
    assert!((decoded[0].rx_mhz - 146.52).abs() < 1e-9);
}

#[test]
fn a_refused_block_stops_the_write() {
    let v = &UV17PRO;
    let mut p = port(v);
    p.radio.refuse_write = Some(0x0040);
    let hs = handshake(&mut p, v).unwrap();
    let image = download(&mut p, &hs).unwrap();
    let hs = handshake(&mut p, v).unwrap();
    let e = upload_segments(&mut p, &hs, &image, &SEGMENTS).unwrap_err();
    assert_eq!(p.radio.ends, 2, "the failed write still ends its session");
    assert!(e.contains("0x0040"), "{e}");
    assert_eq!(p.radio.writes, vec![0x0000], "nothing after the refused block");
}

#[test]
fn a_reply_out_of_step_stops_the_read() {
    // Baofeng's programmers check the reply's first byte is `R`; so does this.
    let v = &UV17PRO;
    let mut p = port(v);
    p.radio.bad_header_at = Some(0x0080);
    let hs = handshake(&mut p, v).unwrap();
    let e = download(&mut p, &hs).unwrap_err();
    assert!(e.contains("0x0080") && e.contains("out of step"), "{e}");
    assert_eq!(p.radio.reads, vec![0x0000, 0x0040, 0x0080], "nothing read after it");
}

#[test]
fn the_uv5rm_plus_keystream_is_its_own() {
    // Row 13, not row 1: an image read under the wrong row would decode as
    // noise, which this would catch.
    let v = &crate::radios::baofeng_uv5rmplus::VARIANT;
    let mut p = port(v);
    p.radio.mem[0x0000..0x0004].copy_from_slice(&[0x00, 0x20, 0x65, 0x14]);
    let hs = handshake(&mut p, v).unwrap();
    assert_eq!(&hs.key, ENCRYPT_STRINGS[13]);
    let image = download(&mut p, &hs).unwrap();
    assert_eq!(&image[0..4], &[0x00, 0x20, 0x65, 0x14]);
}
