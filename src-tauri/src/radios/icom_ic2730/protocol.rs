//! Icom clone protocol, as the IC-2730 speaks it.
//!
//! Transcribed from CHIRP's `icf.py` for a radio that is `_raw_frames`,
//! `_highbit_flip` and `_can_hispeed` — the same three flags as the ID-5100,
//! whose session (`icom_id5100::protocol`) is hardware-proven here. Two things
//! differ and are why this is its own file rather than a parameter there:
//!
//! - **2-byte addresses.** CHIRP packs a data frame's address as `>H` for an
//!   image under 64 KB (`send_mem_chunk`, `process_data_frame`); the ID-5100's
//!   0x2A380 bytes take `>I`. CHIRP's comment on the 2-byte branch: "this one
//!   has been tested for raw mode radio (IC-2730)".
//! - **Per-model session** ([`Model`]): the IC-2730E answers its ID query only
//!   at 19200 baud and only to a query carrying its model code, and ends a
//!   clone with `Icom Inc.4D` where the A sends `4E` (CHIRP 1ff87630).
//!
//! ⚠ Nothing here has met an IC-2730. The fake radio below checks the
//! sequencing against what CHIRP sends; it proves the port, not the radio.
//!
//! ## Frames
//!
//! `FE FE <src> <dst> <cmd> <payload> FD`, PC = `EE`, radio = `EF`. Payload
//! bytes above `F9` are escaped as `FF, b & 0x0F`. Clone data frames carry
//! `[addr u16 BE][len][data…][checksum]`, the checksum being the two's
//! complement of the byte sum of everything before it. On the wire every image
//! byte has its high bit flipped; the address does not.

use std::time::Duration;

use serialport::{ClearBuffer, SerialPort};

use super::layout::{Model, IC2730A, IC2730E, IMAGE_LEN, MODEL};
use crate::radios::driver::RadioIdentity;

pub(crate) const BAUD_CLONE: u32 = 38400;

const PC: u8 = 0xEE;
const RADIO: u8 = 0xEF;
const CMD_ID: u8 = 0xE0;
const CMD_MODEL: u8 = 0xE1;
const CMD_CLONE_OUT: u8 = 0xE2;
const CMD_CLONE_IN: u8 = 0xE3;
const CMD_DATA: u8 = 0xE4;
const CMD_END: u8 = 0xE5;
const CMD_OK: u8 = 0xE6;
const CMD_HISPEED: u8 = 0xE8;

/// The memory-layout revision a 49-byte ID reply carries at byte 5. CHIRP's
/// `_icf_data['MapRev']` for this radio, and CHIRP refuses an upload to a radio
/// reporting any other.
const MAP_REV: u8 = 1;

/// How CHIRP sends the image: `_ranges`, `(start, stop, bytes per frame)`.
const UPLOAD_RANGES: [(usize, usize, usize); 3] = [(0x0000, 0x5300, 64), (0x5300, 0x5310, 16), (0x5310, 0x5340, 48)];

const TIMEOUT: Duration = Duration::from_millis(250);
/// Quiet reads before a stalled stream is given up on: 40 x 250 ms = CHIRP's
/// ten seconds.
const STALL_READS: usize = 40;

pub(crate) fn open_port(port: &str, m: &Model) -> Result<Box<dyn SerialPort>, String> {
    serialport::new(port, m.baud_initial)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(TIMEOUT)
        .open()
        .map_err(|e| format!("could not open {port}: {e}"))
}

fn frame(cmd: u8, payload: &[u8]) -> Vec<u8> {
    let mut f = vec![0xFE, 0xFE, PC, RADIO, cmd];
    f.extend_from_slice(payload);
    f.push(0xFD);
    f
}

fn escape(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 8);
    for &b in data {
        if b > 0xF9 {
            out.extend_from_slice(&[0xFF, b & 0x0F]);
        } else {
            out.push(b);
        }
    }
    out
}

fn unescape(data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(data.len());
    let mut it = data.iter();
    while let Some(&b) = it.next() {
        if b == 0xFF {
            let &lo = it.next().ok_or("escape byte at the end of a frame")?;
            out.push(0xF0 | lo);
        } else {
            out.push(b);
        }
    }
    Ok(out)
}

fn checksum(data: &[u8]) -> u8 {
    let sum: u32 = data.iter().map(|&b| u32::from(b)).sum();
    ((sum ^ 0xFFFF) + 1) as u8
}

fn write(p: &mut dyn SerialPort, bytes: &[u8]) -> Result<(), String> {
    p.write_all(bytes).map_err(|e| format!("write to radio failed: {e}"))?;
    p.flush().map_err(|e| format!("write to radio failed: {e}"))
}

/// Radio-to-PC frames, reassembled from whatever the port delivers.
struct Frames {
    buf: Vec<u8>,
}

impl Frames {
    fn new() -> Self {
        Frames { buf: Vec::new() }
    }

    /// Read what is available. `false` means the port was quiet for one timeout.
    fn fill(&mut self, p: &mut dyn SerialPort) -> Result<bool, String> {
        let mut chunk = [0u8; 4096];
        match p.read(&mut chunk) {
            Ok(0) => Ok(false),
            Ok(n) => {
                self.buf.extend_from_slice(&chunk[..n]);
                Ok(true)
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => Ok(false),
            Err(e) => Err(format!("read from radio failed: {e}")),
        }
    }

    /// Next complete frame from the radio as `(cmd, raw payload)`. Frames the PC
    /// sent (an echoing cable) are dropped here, as CHIRP's `munch_echo` does.
    fn next(&mut self) -> Option<(u8, Vec<u8>)> {
        loop {
            let start = self.buf.windows(2).position(|w| w == [0xFE, 0xFE])?;
            self.buf.drain(..start);
            while self.buf.len() >= 3 && self.buf[..3] == [0xFE, 0xFE, 0xFE] {
                self.buf.remove(0);
            }
            let end = self.buf.iter().position(|&b| b == 0xFD)?;
            let f: Vec<u8> = self.buf.drain(..=end).collect();
            if f.len() < 6 || f[2] == PC {
                continue;
            }
            return Some((f[4], f[5..f.len() - 1].to_vec()));
        }
    }
}

/// The ID query's payload: zeros for the A, the model code with its last byte
/// zeroed for the E (CHIRP `_id_query_payload`).
fn id_query(m: &Model) -> [u8; 4] {
    if m.id_query_with_model {
        [MODEL[0], MODEL[1], MODEL[2], 0]
    } else {
        [0; 4]
    }
}

/// Ask the radio who it is, at the model's own rate, and refuse anything but an
/// IC-2730.
///
/// The A and E answer with the same model code, so identify cannot tell them
/// apart; the E simply does not answer an A-shaped query (CHIRP 1ff87630).
/// [`download`] tells them apart afterwards by the end frame.
pub(crate) fn identify(p: &mut dyn SerialPort, m: &Model) -> Result<RadioIdentity, String> {
    p.set_baud_rate(m.baud_initial)
        .map_err(|e| format!("could not set {} baud: {e}", m.baud_initial))?;
    let _ = p.clear(ClearBuffer::Input);
    write(p, &frame(CMD_ID, &id_query(m)))?;
    let mut frames = Frames::new();
    let mut quiet = 0;
    let md = loop {
        if let Some((cmd, payload)) = frames.next() {
            if cmd == CMD_MODEL {
                break unescape(&payload)?;
            }
            continue;
        }
        if !frames.fill(p)? {
            quiet += 1;
            if quiet > 12 {
                let other = if std::ptr::eq(m, &IC2730A) { &IC2730E } else { &IC2730A };
                return Err(format!(
                    "the radio did not answer. Check the cable is in the radio's SP2 jack and the radio is \
                     on. An {} answers at {} baud and an {} at {}: if this radio is the other model, \
                     choose that one.",
                    m.short, m.baud_initial, other.short, other.baud_initial
                ));
            }
        }
    };
    let hex = md.iter().map(|b| format!("{b:02x}")).collect::<String>();
    if md.len() < 4 || md[..4] != MODEL {
        return Err(format!(
            "the radio on this port is not an IC-2730 (it identified as {}). Writing an IC-2730 \
             codeplug to it could not work and might not be harmless.",
            &hex[..hex.len().min(8)]
        ));
    }
    // CHIRP's `decode_model` reads a revision only from a 49-byte reply, and its
    // upload refuses one that differs from MapRev.
    if md.len() == 49 && md[5] != MAP_REV {
        return Err(format!(
            "this IC-2730 reports memory layout revision {}, and CodePlug Magic knows only revision \
             {MAP_REV}. Its memories may be at different addresses, so nothing will be written.",
            md[5]
        ));
    }
    Ok(RadioIdentity { matched: m.short.into(), ident_hex: hex, ident_ascii: None })
}

/// Switch the session to 38400 baud and send `cmd` (clone out or in) —
/// CHIRP's `start_hispeed_clone`, byte for byte.
fn start_hispeed(p: &mut dyn SerialPort, cmd: u8) -> Result<(), String> {
    let mut payload = MODEL.to_vec();
    payload.extend_from_slice(&[0x00, 0x00, 0x02, 0x01, 0xFD]);
    let mut bytes = vec![0xFE; 20];
    bytes.extend(frame(CMD_HISPEED, &payload));
    write(p, &bytes)?;
    // CHIRP reads (and ignores) up to 128 bytes here.
    let mut sink = Frames::new();
    sink.fill(p)?;
    p.set_baud_rate(BAUD_CLONE)
        .map_err(|e| format!("could not switch to {BAUD_CLONE} baud: {e}"))?;
    let mut bytes = vec![0xFE; 14];
    bytes.extend(frame(cmd, &[MODEL[0], MODEL[1], MODEL[2], 0x00]));
    write(p, &bytes)
}

/// Read the whole image. Call [`identify`] on the same port first.
///
/// Returns the image with the high bits restored — the bytes CHIRP stores in an
/// `.img`. Refuses a read with a bad frame checksum, a gap, or an end frame
/// that is not this model's.
pub(crate) fn download(p: &mut dyn SerialPort, m: &Model) -> Result<Vec<u8>, String> {
    start_hispeed(p, CMD_CLONE_OUT)?;
    let mut image = vec![0u8; IMAGE_LEN];
    let mut covered = vec![false; IMAGE_LEN];
    let mut frames = Frames::new();
    let mut quiet = 0;
    let end = loop {
        match frames.next() {
            Some((CMD_DATA, payload)) => {
                quiet = 0;
                let d = unescape(&payload)?;
                if d.len() < 4 {
                    return Err("a clone frame from the radio was too short".into());
                }
                let addr = usize::from(u16::from_be_bytes([d[0], d[1]]));
                let n = usize::from(d[2]);
                if d.len() != 3 + n + 1 {
                    return Err(format!("clone frame at {addr:#06x} has the wrong length"));
                }
                if checksum(&d[..3 + n]) != d[3 + n] {
                    return Err(format!("checksum error in the clone frame at {addr:#06x}"));
                }
                if addr + n > IMAGE_LEN {
                    return Err(format!(
                        "the radio sent data at {addr:#06x}, past the {IMAGE_LEN:#x}-byte image this driver \
                         knows — a different memory layout"
                    ));
                }
                image[addr..addr + n].copy_from_slice(&d[3..3 + n]);
                covered[addr..addr + n].iter_mut().for_each(|c| *c = true);
            }
            Some((CMD_END, payload)) => break unescape(&payload)?,
            Some(_) => {}
            None => {
                if !frames.fill(p)? {
                    quiet += 1;
                    if quiet > STALL_READS {
                        return Err("the radio stopped sending before the clone finished".into());
                    }
                }
            }
        }
    };
    if end != m.endframe {
        let other = [&IC2730A, &IC2730E].into_iter().find(|o| o.endframe == end.as_slice());
        return Err(match other {
            Some(o) => format!(
                "this radio ended its clone as an {} does, not an {}. Choose the {} model and try \
                 again; nothing was written.",
                o.short, m.short, o.short
            ),
            None => format!(
                "the clone ended with {:?}, not {:?} — a different memory layout",
                String::from_utf8_lossy(&end),
                String::from_utf8_lossy(m.endframe)
            ),
        });
    }
    if let Some(gap) = covered.iter().position(|c| !c) {
        return Err(format!("the radio's clone skipped the bytes at {gap:#06x}"));
    }
    image.iter_mut().for_each(|b| *b ^= 0x80);
    Ok(image)
}

/// Write a whole image. Call [`identify`] on the same port first.
///
/// ⚠ Not run against a radio — see the module header.
pub(crate) fn upload(p: &mut dyn SerialPort, m: &Model, image: &[u8]) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        return Err(format!(
            "refusing to write a {}-byte image; an IC-2730 image is {IMAGE_LEN} bytes",
            image.len()
        ));
    }
    start_hispeed(p, CMD_CLONE_IN)?;
    let mut frames = Frames::new();
    for (start, stop, size) in UPLOAD_RANGES {
        for addr in (start..stop).step_by(size) {
            let n = size.min(stop - addr);
            let mut chunk = (addr as u16).to_be_bytes().to_vec();
            chunk.push(n as u8);
            chunk.extend(image[addr..addr + n].iter().map(|b| b ^ 0x80));
            chunk.push(checksum(&chunk));
            write(p, &frame(CMD_DATA, &escape(&chunk)))?;
            if p.bytes_to_read().unwrap_or(0) > 0 {
                frames.fill(p)?;
            }
        }
    }
    write(p, &frame(CMD_END, &escape(m.endframe)))?;

    let mut quiet = 0;
    loop {
        match frames.next() {
            Some((CMD_OK, payload)) => {
                let r = unescape(&payload)?;
                return if r.first() == Some(&0) {
                    Ok(())
                } else {
                    Err(format!(
                        "the radio refused the clone (result {r:02x?}). It may be holding a partial write \
                         — restore the backup before using it."
                    ))
                };
            }
            Some(_) => {}
            None => {
                if !frames.fill(p)? {
                    quiet += 1;
                    if quiet > 20 {
                        return Err("the radio took the whole image but never confirmed it. Power-cycle it \
                                    and read it back before trusting it."
                            .into());
                    }
                }
            }
        }
    }
}

const _: () = assert!(UPLOAD_RANGES[2].1 == IMAGE_LEN);
const _: () = assert!(IMAGE_LEN <= 0x10000);

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::radios::fake_port::{FakePort, FakeRadio};

    /// An IC-2730 at the far end of the cable, as CHIRP describes it: answers
    /// the ID query only at its model's rate and only to its model's query,
    /// streams its image on clone-out (32-byte frames, 2-byte addresses, high
    /// bits flipped) only at 38400, takes frames on clone-in, and confirms on
    /// end.
    pub(crate) struct FakeIc2730 {
        pub model: &'static Model,
        pub image: Vec<u8>,
        pub rev: u8,
        pub written: Vec<u8>,
        pub received: Vec<bool>,
        pub frame_sizes: Vec<(usize, usize)>,
        pub clone_in: bool,
        pub ended: bool,
        pub bad_checksum_at: Option<usize>,
        /// Answer clone-in with a refusal.
        pub refuse: bool,
        /// How many full clones (in) the radio has taken.
        pub writes: usize,
        baud: u32,
    }

    impl FakeIc2730 {
        pub(crate) fn new(model: &'static Model, image: Vec<u8>) -> Self {
            FakeIc2730 {
                model,
                written: image.clone(),
                received: vec![false; image.len()],
                image,
                rev: MAP_REV,
                frame_sizes: Vec::new(),
                clone_in: false,
                ended: false,
                bad_checksum_at: None,
                refuse: false,
                writes: 0,
                baud: 0,
            }
        }

        fn reply(out: &mut Vec<u8>, cmd: u8, payload: &[u8]) {
            out.extend_from_slice(&[0xFE, 0xFE, RADIO, PC, cmd]);
            out.extend(escape(payload));
            out.push(0xFD);
        }
    }

    impl FakeRadio for FakeIc2730 {
        fn host_baud(&mut self, baud: u32) {
            self.baud = baud;
        }

        fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
            let lead = req.iter().take_while(|&&b| b == 0xFD).count();
            if lead > 0 {
                return lead;
            }
            let Some(end) = req.iter().position(|&b| b == 0xFD) else {
                return 0;
            };
            let f = &req[..=end];
            let fe = f.iter().take_while(|&&b| b == 0xFE).count();
            assert!(fe >= 2, "frame without FE FE: {f:02x?}");
            let body = &f[fe..f.len() - 1];
            assert_eq!(&body[..2], &[PC, RADIO], "frame not PC→radio");
            let (cmd, payload) = (body[2], &body[3..]);
            match cmd {
                CMD_ID => {
                    // Silence, as a real radio gives, to a query at the wrong
                    // rate or of the wrong shape.
                    if self.baud == self.model.baud_initial && payload == id_query(self.model) {
                        let mut md = MODEL.to_vec();
                        md.push(0x2D);
                        md.push(self.rev);
                        md.resize(49, 0x20);
                        Self::reply(out, CMD_MODEL, &md);
                    }
                }
                CMD_HISPEED => {}
                CMD_CLONE_OUT => {
                    assert_eq!(self.baud, BAUD_CLONE, "clone-out before the switch to 38400");
                    for addr in (0..self.image.len()).step_by(32) {
                        let mut d = (addr as u16).to_be_bytes().to_vec();
                        d.push(32);
                        d.extend(self.image[addr..addr + 32].iter().map(|b| b ^ 0x80));
                        let mut cs = checksum(&d);
                        if self.bad_checksum_at == Some(addr) {
                            cs ^= 1;
                        }
                        d.push(cs);
                        Self::reply(out, CMD_DATA, &d);
                    }
                    Self::reply(out, CMD_END, self.model.endframe);
                }
                CMD_CLONE_IN => {
                    assert_eq!(self.baud, BAUD_CLONE, "clone-in before the switch to 38400");
                    self.clone_in = true;
                    self.received.iter_mut().for_each(|r| *r = false);
                    self.frame_sizes.clear();
                }
                CMD_DATA => {
                    assert!(self.clone_in, "data before clone-in");
                    let d = unescape(payload).unwrap();
                    let n = usize::from(d[2]);
                    assert_eq!(d.len(), 3 + n + 1, "frame length");
                    assert_eq!(checksum(&d[..3 + n]), d[3 + n], "bad upload checksum");
                    let addr = usize::from(u16::from_be_bytes([d[0], d[1]]));
                    self.frame_sizes.push((addr, n));
                    for (i, b) in d[3..3 + n].iter().enumerate() {
                        self.written[addr + i] = b ^ 0x80;
                        self.received[addr + i] = true;
                    }
                }
                CMD_END => {
                    self.ended = true;
                    if self.clone_in {
                        let ok = !self.refuse && unescape(payload).unwrap() == self.model.endframe;
                        Self::reply(out, CMD_OK, &[if ok { 0x00 } else { 0x01 }]);
                        if ok {
                            self.image = self.written.clone();
                            self.writes += 1;
                        }
                        self.clone_in = false;
                    }
                }
                other => panic!("unexpected command {other:#04x}"),
            }
            end + 1
        }
    }

    fn sample_image() -> Vec<u8> {
        (0..IMAGE_LEN).map(|i| (i * 7 + i / 256) as u8).collect()
    }

    #[test]
    fn escape_round_trips_every_byte() {
        let all: Vec<u8> = (0..=255).collect();
        let e = escape(&all);
        assert!(!e.contains(&0xFD) && !e.contains(&0xFE));
        assert_eq!(unescape(&e).unwrap(), all);
    }

    #[test]
    fn each_model_identifies_only_with_its_own_rate_and_query() {
        for (m, other) in [(&IC2730A, &IC2730E), (&IC2730E, &IC2730A)] {
            let mut p = FakePort::new(FakeIc2730::new(m, sample_image()));
            let id = identify(&mut p, m).unwrap();
            assert_eq!(id.matched, m.short);
            assert!(id.ident_hex.starts_with("359800012d01"), "{}", id.ident_hex);
            // The other model's session gets silence, and says so by name.
            let mut p = FakePort::new(FakeIc2730::new(m, sample_image()));
            let Err(e) = identify(&mut p, other) else { panic!("{} answered an {} query", m.short, other.short) };
            assert!(e.contains("did not answer") && e.contains(m.short), "{e}");
        }
    }

    #[test]
    fn identify_refuses_another_layout_revision() {
        let mut radio = FakeIc2730::new(&IC2730A, sample_image());
        radio.rev = 2;
        let Err(e) = identify(&mut FakePort::new(radio), &IC2730A) else { panic!("revision 2 accepted") };
        assert!(e.contains("revision 2"), "{e}");
    }

    #[test]
    fn download_returns_the_radios_image() {
        for m in [&IC2730A, &IC2730E] {
            let image = sample_image();
            let mut p = FakePort::new(FakeIc2730::new(m, image.clone()));
            identify(&mut p, m).unwrap();
            assert_eq!(download(&mut p, m).unwrap(), image);
        }
    }

    #[test]
    fn a_download_from_the_other_model_names_it() {
        // The end frame is the only thing that tells the two apart on a read,
        // so an E session is fed an A's stream by swapping the fake's model
        // after identify.
        let mut p = FakePort::new(FakeIc2730::new(&IC2730E, sample_image()));
        identify(&mut p, &IC2730E).unwrap();
        p.radio.model = &IC2730A;
        let e = download(&mut p, &IC2730E).unwrap_err();
        assert!(e.contains("Choose the IC-2730A"), "{e}");
    }

    #[test]
    fn a_bad_frame_checksum_fails_the_download() {
        let mut radio = FakeIc2730::new(&IC2730A, sample_image());
        radio.bad_checksum_at = Some(0x1000);
        let mut p = FakePort::new(radio);
        identify(&mut p, &IC2730A).unwrap();
        assert!(download(&mut p, &IC2730A).unwrap_err().contains("0x1000"));
    }

    #[test]
    fn upload_sends_chirps_ranges_and_ends_confirmed() {
        for m in [&IC2730A, &IC2730E] {
            let image = sample_image();
            let mut p = FakePort::new(FakeIc2730::new(m, vec![0; IMAGE_LEN]));
            identify(&mut p, m).unwrap();
            upload(&mut p, m, &image).unwrap();
            assert!(p.radio.ended);
            assert!(p.radio.received.iter().all(|&r| r));
            assert_eq!(p.radio.written, image);
            let sizes = &p.radio.frame_sizes;
            assert_eq!(sizes.len(), 0x5300 / 64 + 1 + 1);
            assert_eq!(sizes[0x5300 / 64], (0x5300, 16));
            assert_eq!(*sizes.last().unwrap(), (0x5310, 48));
        }
    }

    #[test]
    fn a_refused_clone_is_an_error_that_says_restore() {
        let mut radio = FakeIc2730::new(&IC2730A, vec![0; IMAGE_LEN]);
        radio.refuse = true;
        let mut p = FakePort::new(radio);
        identify(&mut p, &IC2730A).unwrap();
        let e = upload(&mut p, &IC2730A, &sample_image()).unwrap_err();
        assert!(e.contains("refused") && e.contains("restore"), "{e}");
    }

    #[test]
    fn upload_refuses_a_wrong_length_image_before_sending() {
        let mut p = FakePort::new(FakeIc2730::new(&IC2730A, vec![0; IMAGE_LEN]));
        assert!(upload(&mut p, &IC2730A, &[0u8; 100]).is_err());
        assert!(!p.radio.clone_in);
    }
}
