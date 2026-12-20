//! The TD-H8 family's clone session against a mock radio (#168).
//!
//! [`FakeTdh8`] answers the protocol CHIRP's `tdh8.py` speaks — the model's
//! magic, `0x02` for the ident, the second `0x06`, then `R` / `W` blocks of
//! 0x20 with a one-byte sum — and records what it was sent. It proves the
//! SEQUENCING: that the whole range is read, that a program writes the whole
//! range and ends with `E` only when something changed, that a refused block
//! stops the write, that a radio answering another ident is refused before a
//! byte is read.
//!
//! ⚠ It cannot prove the wire format or that a model is right: it replays what
//! CHIRP (and the hardware-proven TD-H3) believe. Nobody here has put one of
//! these radios on a cable.

use super::*;
use crate::radios::fake_port::{FakePort, FakeRadio};

pub(crate) struct FakeTdh8 {
    magic: &'static [u8],
    ident: [u8; 8],
    /// Radio address space.
    pub mem: Vec<u8>,
    pub reads: Vec<u16>,
    pub writes: Vec<u16>,
    pub ends: usize,
    pub idents: usize,
    /// Refuse (answer 0x15 to) a write of this address.
    pub refuse_write: Option<u16>,
    /// 0 = idle, 1 = magic acked, 2 = ident sent, 3 = clone mode.
    state: u8,
}

impl FakeTdh8 {
    pub fn new(v: &Variant, ident: &[u8; 6]) -> Self {
        let mut id = [0xFFu8; 8];
        id[..6].copy_from_slice(ident);
        let mut mem = vec![0xFFu8; 0x10000];
        mem[0x0CA9] = 0x05; // something that is not 0xFF in the settings
        Self {
            magic: v.magic,
            ident: id,
            mem,
            reads: Vec::new(),
            writes: Vec::new(),
            ends: 0,
            idents: 0,
            refuse_write: None,
            state: 0,
        }
    }

    /// The image a download of `v` should produce.
    pub fn image(&self, v: &Variant) -> Vec<u8> {
        let mut out = self.ident.to_vec();
        out.extend_from_slice(&self.mem[..v.layout.image_len() - IDENT_LEN]);
        out
    }
}

impl FakeRadio for FakeTdh8 {
    fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
        if req.is_empty() {
            return 0;
        }
        // The TD-H3 is re-identified with no `E` after a read: a magic is taken
        // in any state, as the real one evidently does.
        if req[0] == b'P' {
            if req.len() < self.magic.len() {
                return 0;
            }
            if &req[..self.magic.len()] == self.magic {
                out.push(0x06);
                self.state = 1;
                self.idents += 1;
            }
            return self.magic.len();
        }
        match (self.state, req[0]) {
            (1, 0x02) => {
                out.extend_from_slice(&self.ident);
                self.state = 2;
                1
            }
            (2, 0x06) => {
                out.push(0x06);
                self.state = 3;
                1
            }
            (3, b'R') => {
                if req.len() < 4 {
                    return 0;
                }
                let addr = u16::from_be_bytes([req[1], req[2]]);
                let n = req[3] as usize;
                self.reads.push(addr);
                let data = &self.mem[addr as usize..addr as usize + n];
                out.extend_from_slice(&[b'W', req[1], req[2], req[3]]);
                out.extend_from_slice(data);
                out.push(data.iter().fold(0u8, |a, &b| a.wrapping_add(b)));
                4
            }
            (3, b'W') => {
                if req.len() < 4 {
                    return 0;
                }
                let n = req[3] as usize;
                if req.len() < 4 + n + 1 {
                    return 0;
                }
                let addr = u16::from_be_bytes([req[1], req[2]]);
                let data = &req[4..4 + n];
                let sum = data.iter().fold(0u8, |a, &b| a.wrapping_add(b));
                assert_eq!(sum, req[4 + n], "bad checksum on the block at 0x{addr:04X}");
                if self.refuse_write == Some(addr) {
                    out.push(0x15);
                } else {
                    self.mem[addr as usize..addr as usize + n].copy_from_slice(data);
                    self.writes.push(addr);
                    out.push(0x06);
                }
                5 + n
            }
            (3, b'E') => {
                self.ends += 1;
                self.state = 0;
                1
            }
            (s, b) => panic!("byte 0x{b:02X} in state {s}"),
        }
    }
}

fn port(r: FakeTdh8) -> FakePort<FakeTdh8> {
    FakePort::new(r)
}

#[test]
fn a_download_reads_every_block_below_memsize() {
    for v in family() {
        let mut p = port(FakeTdh8::new(v, v.ident));
        let id = ident(&mut p, v).unwrap();
        let image = download(&mut p, v, &id).unwrap();
        assert_eq!(image.len(), v.layout.image_len(), "{}", v.key);
        assert_eq!(image, p.radio.image(v), "{}", v.key);
        let want: Vec<u16> = (0..v.layout.memsize).step_by(BLOCK).collect();
        assert_eq!(p.radio.reads, want, "{}", v.key);
    }
}

#[test]
fn a_radio_answering_another_ident_is_refused_before_a_read() {
    let mut p = port(FakeTdh8::new(&TDH8, IDENT_HAM));
    let e = ident(&mut p, &TDH8).unwrap_err();
    assert!(e.contains("HAM model"), "{e}");
    assert!(p.radio.reads.is_empty());
}

#[test]
fn a_write_covers_the_whole_range_ends_with_e_and_reads_back() {
    for v in family() {
        let mut p = port(FakeTdh8::new(v, v.ident));
        let id = ident(&mut p, v).unwrap();
        let base = download(&mut p, v, &id).unwrap();
        let mut image = base.clone();
        image[CHANNEL_BASE + ENTRY_LEN] = 0x00; // channel 1's first byte
        let (ok, note) = write_and_verify(&mut p, v, &image).unwrap();
        assert!(ok, "{}: {note:?}", v.key);
        let want: Vec<u16> = (0..v.layout.write_end).step_by(BLOCK).collect();
        assert_eq!(p.radio.writes, want, "{}", v.key);
        assert_eq!(p.radio.ends, 1, "{}", v.key);
        assert_eq!(p.radio.image(v), image, "{}", v.key);
    }
}

#[test]
fn a_refused_block_stops_the_write() {
    let v = &TDH8;
    let mut p = port(FakeTdh8::new(v, v.ident));
    p.radio.refuse_write = Some(0x0100);
    let id = ident(&mut p, v).unwrap();
    let mut image = download(&mut p, v, &id).unwrap();
    image[0x0200] ^= 0xFF;
    let e = write_and_verify(&mut p, v, &image).unwrap_err();
    assert!(e.contains("0x0100"), "{e}");
    assert_eq!(p.radio.writes.last(), Some(&0x00E0), "stopped at the refusal");
}

#[test]
fn a_read_back_that_differs_is_reported_not_hidden() {
    // A radio that takes a block but keeps something else: the fake stores
    // what it is sent, so make the image the radio "keeps" differ by writing
    // a byte the driver never sends — the ident region is not compared, so
    // use a mismatch the comparison must see.
    let v = &TDH8;
    let mut p = port(FakeTdh8::new(v, v.ident));
    let id = ident(&mut p, v).unwrap();
    let base = download(&mut p, v, &id).unwrap();
    assert!(compare(v, &base, &base).is_none());
    let mut other = base.clone();
    other[0x0CA9] ^= 0x01;
    let why = compare(v, &base, &other).unwrap();
    assert!(why.contains("0x0CA1"), "{why}"); // radio address = image offset - 8
}
