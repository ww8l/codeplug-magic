//! The UV-5R clone session against a mock radio (#168).
//!
//! [`FakeUv5r`] answers the protocol this driver believes in — magic, ident,
//! `S` reads, `X` writes — over a 0x2000-byte memory, and records what it was
//! sent. It proves the SEQUENCING for the family's variants: which magic is
//! tried, that a radio without the aux block is never asked for it, what a
//! settings write sends and what it reads back.
//!
//! ⚠ It cannot prove the wire format, and it cannot prove a model is right: it
//! replays the format this repo (and CHIRP) believes in. For the Experimental
//! models that is the whole of the evidence about the session — nobody here
//! has put one on a cable.

use super::*;
use crate::radios::fake_port::{FakePort, FakeRadio};

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Idle,
    AwaitStx,
    AwaitAck,
    Clone,
}

pub(crate) struct FakeUv5r {
    magic: &'static [u8],
    ident: [u8; 8],
    /// Radio address space, 0x0000..0x2000.
    pub mem: Vec<u8>,
    /// Whether the radio has (and will serve) the aux block at 0x1EC0.
    aux: bool,
    state: State,
    first_read: bool,
    /// Every `S` read, as (addr, size).
    pub reads: Vec<(u16, u8)>,
    /// Every `X` write, as (addr, len).
    pub writes: Vec<(u16, u8)>,
    /// Magics the host sent that this radio did not answer.
    pub refused_magics: usize,
}

impl FakeUv5r {
    pub fn new(magic: &'static [u8], aux: bool) -> Self {
        // An ident shaped like Tim's UV-5R's (`AA 42 46 42 32 35 31 DD`).
        let mut mem = vec![0xFFu8; 0x2000];
        // A few recognisable settings bytes and a firmware string at 0x1EC0+0x30
        // (image 0x1838), where CHIRP reads it.
        mem[0x0E20] = 3; // squelch
        if aux {
            mem[0x1EF0..0x1EF0 + 7].copy_from_slice(b"BFB297 ");
        }
        Self {
            magic,
            ident: [0xAA, 0x42, 0x46, 0x42, 0x32, 0x39, 0x37, 0xDD],
            mem,
            aux,
            state: State::Idle,
            first_read: true,
            reads: Vec::new(),
            writes: Vec::new(),
            refused_magics: 0,
        }
    }
}

impl FakeRadio for FakeUv5r {
    fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
        if req.is_empty() {
            return 0;
        }
        // A magic can start a session from any state: the host re-identifies
        // between the read and the write.
        if req[0] == 0x50 && self.state != State::AwaitStx && self.state != State::AwaitAck {
            if req.len() < 7 {
                return 0;
            }
            if &req[..7] == self.magic {
                out.push(0x06);
                self.state = State::AwaitStx;
            } else {
                self.refused_magics += 1;
                self.state = State::Idle;
            }
            return 7;
        }
        match self.state {
            State::Idle => panic!("byte 0x{:02X} before any magic", req[0]),
            State::AwaitStx => {
                assert_eq!(req[0], 0x02, "expected STX after the magic");
                out.extend_from_slice(&self.ident);
                self.state = State::AwaitAck;
                1
            }
            State::AwaitAck => {
                assert_eq!(req[0], 0x06, "expected the host's ack after the ident");
                out.push(0x06);
                self.state = State::Clone;
                self.first_read = true;
                1
            }
            State::Clone => match req[0] {
                0x06 => 1, // the host's ack after a block
                b'S' => {
                    if req.len() < 4 {
                        return 0;
                    }
                    let addr = u16::from_be_bytes([req[1], req[2]]);
                    let size = req[3];
                    let end = addr as usize + size as usize;
                    assert!(end <= 0x2000, "read past the end of memory");
                    assert!(
                        self.aux || end <= 0x1800,
                        "read of 0x{addr:04X} from a radio with no aux block"
                    );
                    self.reads.push((addr, size));
                    if !self.first_read {
                        out.push(0x06);
                    }
                    self.first_read = false;
                    out.extend_from_slice(&[b'X', req[1], req[2], size]);
                    out.extend_from_slice(&self.mem[addr as usize..end]);
                    4
                }
                b'X' => {
                    if req.len() < 4 {
                        return 0;
                    }
                    let len = req[3] as usize;
                    if req.len() < 4 + len {
                        return 0;
                    }
                    let addr = u16::from_be_bytes([req[1], req[2]]);
                    assert!(
                        self.aux || addr as usize + len <= 0x1800,
                        "write of 0x{addr:04X} to a radio with no aux block"
                    );
                    self.mem[addr as usize..addr as usize + len].copy_from_slice(&req[4..4 + len]);
                    self.writes.push((addr, len as u8));
                    out.push(0x06);
                    4 + len
                }
                b => panic!("unexpected byte 0x{b:02X} in clone mode"),
            },
        }
    }
}

fn variant(idents: &'static [(&'static str, &'static [u8])], aux_block: bool) -> &'static Variant {
    Box::leak(Box::new(Variant {
        key: "test",
        display_name: "Test",
        short: "TEST",
        idents,
        aux_block,
        tri_power: false,
        orig_by_firmware: false,
        file_prefix: "test",
        hardware_verified: false,
    }))
}

/// The UV-5R reads the aux block, in CHIRP's order: the three probe blocks
/// first (0x1E80 with no leading ack), then main, then aux.
#[test]
fn an_aux_radio_is_read_probe_first_then_main_then_aux() {
    let v = &UV5R;
    let mut port = FakePort::new(FakeUv5r::new(MAGIC_291.1, true));
    let (_m, ident) = ident_radio_as(&mut port, v).unwrap();
    let image = download(&mut port, &ident, v.aux_block).unwrap();
    assert_eq!(image.len(), FULL_IMAGE_LEN);
    let reads = &port.radio.reads;
    assert_eq!(reads[..3], [(0x1E80, 0x40), (0x1EC0, 0x40), (0x1FC0, 0x40)]);
    assert_eq!(reads[3], (0x0000, 0x40));
    assert_eq!(&image[0x1838..0x1838 + 6], b"BFB297", "aux lands at image 0x1808");
}

/// The UV-6 has no aux block. CHIRP opens with one discarded read of 0x0000
/// and never asks for anything above 0x1800 — the fake panics if it is asked.
#[test]
fn a_radio_without_the_aux_block_is_never_asked_for_it() {
    let v = &crate::radios::baofeng_uv6::BAOFENG_UV6;
    let mut port = FakePort::new(FakeUv5r::new(MAGIC_UV6.1, false));
    let (_m, ident) = ident_radio_as(&mut port, v).unwrap();
    let image = download(&mut port, &ident, v.aux_block).unwrap();
    assert_eq!(image.len(), MIN_IMAGE_LEN);
    assert_eq!(port.radio.reads[0], (0x0000, 0x40), "CHIRP's discarded first read");
    assert_eq!(port.radio.reads.len(), 1 + 0x1800 / 0x40);
    assert!(check_restore_image_for(v, &image).is_ok());
    // And a long image is not a UV-6's.
    let mut long = image.clone();
    long.resize(FULL_IMAGE_LEN, 0);
    assert!(check_restore_image_for(v, &long).is_err());
}

/// A model only tries its own magics, so a radio that is a different model is
/// refused before a single block is read.
#[test]
fn a_model_refuses_a_radio_that_does_not_answer_its_magic() {
    let uv82 = &crate::radios::baofeng_uv82::BAOFENG_UV82;
    let mut port = FakePort::new(FakeUv5r::new(MAGIC_291.1, true)); // a UV-5R
    let e = ident_radio_as(&mut port, uv82).unwrap_err();
    assert!(e.contains("did not answer as a UV-82"), "{e}");
    assert_eq!(port.radio.refused_magics, 1);
    assert!(port.radio.reads.is_empty() && port.radio.writes.is_empty());
}

/// The F8HP tries the 291 magic and then the A58 one, as CHIRP does.
#[test]
fn the_f8hp_answers_either_of_its_magics() {
    let v = &crate::radios::baofeng_bff8hp::BAOFENG_BFF8HP;
    let mut port = FakePort::new(FakeUv5r::new(MAGIC_A58.1, true));
    let (m, _ident) = ident_radio_as(&mut port, v).unwrap();
    assert_eq!(m, "A58");
    assert_eq!(port.radio.refused_magics, 1, "291 first, then A58");
}

/// A settings write on the UV-6 sends main-block ranges only, and the
/// read-back compares exactly what went out.
#[test]
fn a_uv6_settings_write_sends_no_aux_and_verifies() {
    let v = &crate::radios::baofeng_uv6::BAOFENG_UV6;
    let mut port = FakePort::new(FakeUv5r::new(MAGIC_UV6.1, false));
    let (_m, ident) = ident_radio_as(&mut port, v).unwrap();
    let base = download(&mut port, &ident, v.aux_block).unwrap();
    let mut image = base.clone();
    let schema = crate::seed::UV6_SETTINGS_SCHEMA;
    let n = settings::apply_profile_settings_for(v, &mut image, schema, r#"{"squelch":7,"alarm":true}"#).unwrap();
    assert_eq!(n, 2);
    let main = settings::changed_runs(&base, &image, settings::SETTINGS_MAIN_RANGES, main_offset);
    let aux = settings::changed_runs(&base, &image, settings::aux_ranges(v, &base), aux_offset);
    assert!(aux.is_empty());
    let (ok, note, _) = upload_and_verify(&mut port, v, &image, &main, &aux).unwrap().unwrap();
    assert!(ok, "{note:?}");
    assert_eq!(port.radio.mem[0x0E20], 7);
    assert_eq!(port.radio.writes, vec![(0x0E20, 0x10)], "one block, the one that changed");
}

/// A whole-image restore onto an aux radio writes the main ranges and then
/// the two aux ranges, and leaves CHIRP's two calibration gaps alone.
#[test]
fn a_restore_skips_the_calibration_gaps() {
    let v = variant(&[MAGIC_UV82], true);
    let mut port = FakePort::new(FakeUv5r::new(MAGIC_UV82.1, true));
    let (_m, ident) = ident_radio_as(&mut port, v).unwrap();
    let image = download(&mut port, &ident, v.aux_block).unwrap();
    ident_radio_as(&mut port, v).unwrap();
    upload_full_image(&mut port, &image, settings::aux_ranges(v, &image)).unwrap();
    let w = &port.radio.writes;
    assert!(w.iter().all(|&(a, _)| !(0x0CF0..0x0D00).contains(&a) && !(0x0DF0..0x0E00).contains(&a)));
    assert!(w.iter().any(|&(a, _)| a == 0x1EE0) && w.iter().any(|&(a, _)| a == 0x1FC0));
}
