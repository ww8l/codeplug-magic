//! UV-K5 cable protocol — the READ half only (#44).
//!
//! Ported from CHIRP's `uvk5.py` (Jacek Lipkowski SQ5BPF, GPL), cross-checked
//! against DualTachyon's open reimplementation of the stock firmware
//! (`app/uart.c`), which is where the reply layouts below come from.
//!
//! Writes go through [`upload`], which refuses anything at or above
//! [`WRITE_END`] — calibration lives at 0x1E00 and is never written — and by
//! default sends only the 0x80 blocks that differ from what was just read.
//!
//! Wire format, both directions:
//!
//! ```text
//! AB CD  len(LE16)  XOR( id(LE16) bodylen(LE16) body… crc(LE16) )  DC BA
//! ```
//!
//! `len` counts the payload (id + bodylen + body) but not the two CRC bytes.
//! The host sends CRC-16/XMODEM over the payload; the radio's replies carry
//! `0xFFFF` there instead (DualTachyon `SendReply`), which is not a checksum, so
//! a reply's CRC slot is not checked.
//!
//! HW-proven on Tim's K5 (stock 2.01.32, 2026-11-29): the hello frame below is
//! answered with a well-formed 0x0515. Nothing else here has met a radio yet.

use std::time::Duration;

use serialport::{ClearBuffer, SerialPort};

use crate::error::MapErrString;

pub(crate) const BAUD: u32 = 38_400;
/// One serial read waits this long before it counts as "the radio is quiet".
const TIMEOUT: Duration = Duration::from_millis(500);
/// The whole EEPROM. 0x1E00.. is calibration, 0x1D00.. is never written by
/// CHIRP; reading all of it is harmless and is the backup.
pub(crate) const IMAGE_SIZE: usize = 0x2000;
/// The largest block the firmware answers (`REPLY_051B_t.Data[128]`).
pub(crate) const BLOCK: usize = 0x80;

/// The obfuscation table (`Obfuscation[16]` in the firmware source).
const XOR: [u8; 16] = [
    0x16, 0x6C, 0x14, 0xE6, 0x2E, 0x91, 0x0D, 0x40, 0x21, 0x35, 0xD5, 0x40, 0x13, 0x03, 0xE9, 0x80,
];

/// The session stamp. The radio remembers the one sent with hello and ignores
/// every later read or write that does not repeat it — silently, so a mismatch
/// looks like a dead radio, not an error.
const SESSION: [u8; 4] = [0x6A, 0x39, 0x57, 0x64];

const CMD_HELLO: u16 = 0x0514;
const REPLY_HELLO: u16 = 0x0515;
/// The bootloader's unsolicited beacon: the radio was powered on holding PTT.
const BOOTLOADER_BEACON: u16 = 0x0518;
const CMD_READ: u16 = 0x051B;
const REPLY_READ: u16 = 0x051C;
const CMD_WRITE: u16 = 0x051D;
const REPLY_WRITE: u16 = 0x051E;
/// Reboot. The firmware reloads EEPROM into RAM on start, so a write does not
/// take effect until this (CHIRP sends it after every upload). No reply.
const CMD_RESET: u16 = 0x05DD;

/// The top of what may ever be written: CHIRP's `PROG_SIZE`. 0x1D00-0x1DFF is
/// factory band/power data, 0x1E00.. calibration.
pub(crate) const WRITE_END: usize = 0x1D00;

/// Which firmware family answered hello. The memory map depends on it, so a
/// string not on this list is refused rather than guessed at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Firmware {
    /// Quansheng / Radtel OEM builds for the original K5 board. CHIRP's stock
    /// driver approves `2.01.` (and others this driver has not seen).
    Stock,
    /// egzumer custom firmware — same transport, different channel byte 0x0B.
    Egzumer,
}

pub(crate) fn classify(firmware: &str) -> Option<Firmware> {
    if firmware.starts_with("2.01.") {
        Some(Firmware::Stock)
    } else if firmware.starts_with("EGZUMER ") {
        Some(Firmware::Egzumer)
    } else {
        None
    }
}

/// What the radio said about itself in its hello reply (`REPLY_0514_t`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Identity {
    pub firmware: String,
    /// A custom AES key is set; while the radio is locked, reads come back as
    /// ZEROES rather than an error (`CMD_051B`), so a read must refuse this.
    pub has_custom_aes_key: bool,
    pub in_lock_screen: bool,
}

pub(crate) fn crc16_xmodem(data: &[u8]) -> u16 {
    let mut crc: u16 = 0;
    for &b in data {
        crc ^= (b as u16) << 8;
        for _ in 0..8 {
            crc = if crc & 0x8000 != 0 {
                (crc << 1) ^ 0x1021
            } else {
                crc << 1
            };
        }
    }
    crc
}

fn obfuscate(buf: &mut [u8]) {
    for (i, b) in buf.iter_mut().enumerate() {
        *b ^= XOR[i % XOR.len()];
    }
}

/// A host→radio frame for command `id` with `body`.
pub(crate) fn frame(id: u16, body: &[u8]) -> Vec<u8> {
    let mut payload = Vec::with_capacity(4 + body.len() + 2);
    payload.extend_from_slice(&id.to_le_bytes());
    payload.extend_from_slice(&(body.len() as u16).to_le_bytes());
    payload.extend_from_slice(body);
    let crc = crc16_xmodem(&payload);
    let len = payload.len() as u16;
    payload.extend_from_slice(&crc.to_le_bytes());
    obfuscate(&mut payload);

    let mut out = Vec::with_capacity(payload.len() + 6);
    out.extend_from_slice(&[0xAB, 0xCD]);
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(&[0xDC, 0xBA]);
    out
}

pub(crate) fn hello_frame() -> Vec<u8> {
    frame(CMD_HELLO, &SESSION)
}

pub(crate) fn read_frame(addr: u16, len: u8) -> Vec<u8> {
    let mut body = Vec::with_capacity(8);
    body.extend_from_slice(&addr.to_le_bytes());
    body.push(len);
    body.push(0);
    body.extend_from_slice(&SESSION);
    frame(CMD_READ, &body)
}

/// A reply, de-obfuscated: its command id and the body after the inner header.
#[derive(Debug)]
pub(crate) struct Reply {
    pub id: u16,
    pub body: Vec<u8>,
}

/// Decode one reply payload (the bytes between the outer header and footer).
pub(crate) fn decode_payload(raw: &[u8]) -> Result<Reply, String> {
    let mut p = raw.to_vec();
    obfuscate(&mut p);
    if p.len() < 4 {
        return Err(format!("reply too short ({} bytes)", p.len()));
    }
    let id = u16::from_le_bytes([p[0], p[1]]);
    let n = u16::from_le_bytes([p[2], p[3]]) as usize;
    if p.len() < 4 + n {
        return Err(format!(
            "reply 0x{id:04X} says {n} body bytes but carries {}",
            p.len() - 4
        ));
    }
    Ok(Reply {
        id,
        body: p[4..4 + n].to_vec(),
    })
}

pub(crate) fn decode_identity(r: &Reply) -> Result<Identity, String> {
    if r.id == BOOTLOADER_BEACON {
        return Err(
            "the radio is in flash mode (it was powered on holding PTT). \
                    Turn it off, then on normally, and try again."
                .into(),
        );
    }
    if r.id != REPLY_HELLO {
        return Err(format!(
            "expected a hello reply (0x0515), got 0x{:04X}",
            r.id
        ));
    }
    if r.body.len() < 18 {
        return Err(format!("hello reply too short ({} bytes)", r.body.len()));
    }
    let v = &r.body[..16];
    let end = v
        .iter()
        .position(|&c| !(0x20..=0x7E).contains(&c))
        .unwrap_or(16);
    Ok(Identity {
        firmware: String::from_utf8_lossy(&v[..end]).into_owned(),
        has_custom_aes_key: r.body[16] != 0,
        in_lock_screen: r.body[17] != 0,
    })
}

// ============================================================
// Serial I/O
// ============================================================

pub(crate) fn open_port(port: &str) -> Result<Box<dyn SerialPort>, String> {
    serialport::new(port, BAUD)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(TIMEOUT)
        .open()
        .map_err(|e| format!("could not open {port}: {e}"))
}

/// Read exactly `n` bytes, giving up after a few quiet reads in a row.
fn read_n(p: &mut dyn SerialPort, n: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(n);
    let mut buf = [0u8; 256];
    let mut quiet = 0;
    while out.len() < n {
        let want = (n - out.len()).min(buf.len());
        match p.read(&mut buf[..want]) {
            Ok(0) => quiet += 1,
            Ok(k) => {
                out.extend_from_slice(&buf[..k]);
                quiet = 0;
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => quiet += 1,
            Err(e) => return Err(e.to_string()),
        }
        if quiet > 3 {
            return Err(format!(
                "radio went quiet: expected {n} bytes, got {}",
                out.len()
            ));
        }
    }
    Ok(out)
}

/// Read one framed reply off the wire.
fn recv(p: &mut dyn SerialPort) -> Result<Reply, String> {
    let head = read_n(p, 4).map_err(|e| format!("no reply from the radio ({e})"))?;
    if head[0] != 0xAB || head[1] != 0xCD {
        return Err(format!("bad reply header {:02X?}", head));
    }
    let len = u16::from_le_bytes([head[2], head[3]]) as usize;
    let payload = read_n(p, len)?;
    let foot = read_n(p, 4)?;
    if foot[2] != 0xDC || foot[3] != 0xBA {
        return Err(format!("bad reply footer {:02X?}", foot));
    }
    decode_payload(&payload)
}

fn send(p: &mut dyn SerialPort, bytes: &[u8]) -> Result<(), String> {
    p.write_all(bytes).estr()?;
    p.flush().estr()
}

/// The harmless handshake: sends hello, reads no memory.
pub(crate) fn hello(p: &mut dyn SerialPort) -> Result<Identity, String> {
    let _ = p.clear(ClearBuffer::All);
    send(p, &hello_frame())?;
    decode_identity(&recv(p)?)
}

/// Read `len` bytes at `addr`. The session stamp must already be established
/// by [`hello`] on this connection.
pub(crate) fn read_block(p: &mut dyn SerialPort, addr: u16, len: u8) -> Result<Vec<u8>, String> {
    send(p, &read_frame(addr, len))?;
    let r = recv(p)?;
    if r.id != REPLY_READ {
        return Err(format!(
            "read 0x{addr:04X}: expected reply 0x051C, got 0x{:04X}",
            r.id
        ));
    }
    let n = len as usize;
    if r.body.len() < 4 + n {
        return Err(format!(
            "read 0x{addr:04X}: reply carries {} bytes, wanted {n}",
            r.body.len()
        ));
    }
    let echo_addr = u16::from_le_bytes([r.body[0], r.body[1]]);
    if echo_addr != addr || r.body[2] as usize != n {
        return Err(format!(
            "read 0x{addr:04X}+{n}: radio answered for 0x{echo_addr:04X}+{}",
            r.body[2]
        ));
    }
    Ok(r.body[4..4 + n].to_vec())
}

pub(crate) fn write_frame(addr: u16, data: &[u8]) -> Vec<u8> {
    let mut body = Vec::with_capacity(8 + data.len());
    body.extend_from_slice(&addr.to_le_bytes());
    body.push(data.len() as u8);
    body.push(1); // bAllowPassword, as CHIRP sends it
    body.extend_from_slice(&SESSION);
    body.extend_from_slice(data);
    frame(CMD_WRITE, &body)
}

/// Write one block. The firmware commits in 8-byte pages, so `data` must be a
/// whole number of them; and nothing may land at or above [`WRITE_END`].
pub(crate) fn write_block(p: &mut dyn SerialPort, addr: u16, data: &[u8]) -> Result<(), String> {
    let end = addr as usize + data.len();
    if end > WRITE_END {
        return Err(format!(
            "refusing to write 0x{addr:04X}..0x{end:04X}: past 0x{WRITE_END:04X} is calibration"
        ));
    }
    if data.is_empty()
        || data.len() > BLOCK
        || !data.len().is_multiple_of(8)
        || !addr.is_multiple_of(8)
    {
        return Err(format!("bad write block 0x{addr:04X}+{}", data.len()));
    }
    send(p, &write_frame(addr, data))?;
    let r = recv(p).map_err(|e| format!("write 0x{addr:04X}: {e}"))?;
    if r.id != REPLY_WRITE || r.body.len() < 2 || u16::from_le_bytes([r.body[0], r.body[1]]) != addr
    {
        return Err(format!(
            "write 0x{addr:04X}: unexpected reply 0x{:04X} {:02X?}",
            r.id, r.body
        ));
    }
    Ok(())
}

/// Reboot the radio so it loads what was written. Sends and does not wait.
pub(crate) fn reset(p: &mut dyn SerialPort) -> Result<(), String> {
    send(p, &frame(CMD_RESET, &[]))
}

/// Which blocks an upload sends: every block below [`WRITE_END`] when `base`
/// is `None`, otherwise only those where `image` differs from `base`.
pub(crate) fn blocks_to_write(image: &[u8], base: Option<&[u8]>) -> Vec<usize> {
    (0..WRITE_END)
        .step_by(BLOCK)
        .filter(|&a| base.is_none_or(|b| b[a..a + BLOCK] != image[a..a + BLOCK]))
        .collect()
}

/// Write `image` to the radio on a connection where [`hello`] has run.
/// Returns the addresses written. Does not reset — the caller reads back first.
pub(crate) fn upload(
    p: &mut dyn SerialPort,
    image: &[u8],
    base: Option<&[u8]>,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Vec<usize>, String> {
    if image.len() != IMAGE_SIZE || base.is_some_and(|b| b.len() != IMAGE_SIZE) {
        return Err(format!(
            "a UV-K5 image is {IMAGE_SIZE} bytes; got {}",
            image.len()
        ));
    }
    let blocks = blocks_to_write(image, base);
    for (i, &a) in blocks.iter().enumerate() {
        write_block(p, a as u16, &image[a..a + BLOCK])?;
        progress(i + 1, blocks.len());
    }
    Ok(blocks)
}

/// Hello, then the whole EEPROM in 0x80 blocks. Refuses a radio whose reads
/// would come back blanked, and a firmware string not on the known list.
pub(crate) fn read_image(
    p: &mut dyn SerialPort,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<(Identity, Vec<u8>), String> {
    let id = hello(p)?;
    if classify(&id.firmware).is_none() {
        return Err(format!(
            "firmware \"{}\" is not one this driver knows; its memory map is unknown",
            id.firmware
        ));
    }
    if id.has_custom_aes_key && id.in_lock_screen {
        return Err(
            "the radio is locked (custom key set) and would answer every read with zeroes".into(),
        );
    }
    let mut image = Vec::with_capacity(IMAGE_SIZE);
    let total = IMAGE_SIZE / BLOCK;
    for i in 0..total {
        let addr = (i * BLOCK) as u16;
        image.extend(read_block(p, addr, BLOCK as u8)?);
        progress(i + 1, total);
    }
    Ok((id, image))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::radios::fake_port::{FakePort, FakeRadio};

    fn hex(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    #[test]
    fn crc_is_xmodem() {
        assert_eq!(crc16_xmodem(b"123456789"), 0x31C3);
    }

    /// Byte-for-byte what CHIRP's `_send_command` emits for the same commands
    /// (generated by running CHIRP's own functions, 2026-11-29).
    #[test]
    fn frames_match_chirp() {
        assert_eq!(hello_frame(), hex("abcd0800026910e644a85a24b9a9dcba"));
        assert_eq!(
            read_frame(0x1E80, 0x80),
            hex("abcd0c000d691ce6ae8f8d404b0c82242414dcba")
        );
    }

    /// The reply Tim's K5 actually sent to that hello (stock 2.01.32).
    #[test]
    fn decodes_the_real_hello_reply() {
        let raw = hex(concat!(
            "abcd2800036930e61cbf3d710f06e740b3e1e980166c14c62e910d40",
            "08dd415ddb9555905257f99a69a28174decadcba"
        ));
        let len = u16::from_le_bytes([raw[2], raw[3]]) as usize;
        let r = decode_payload(&raw[4..4 + len]).unwrap();
        let id = decode_identity(&r).unwrap();
        assert_eq!(id.firmware, "2.01.32");
        assert!(!id.has_custom_aes_key && !id.in_lock_screen);
        assert_eq!(classify(&id.firmware), Some(Firmware::Stock));
        // The reply's CRC slot is the firmware's fixed 0xFFFF, not a checksum.
        assert_eq!(
            &raw[4 + len..4 + len + 2],
            &[XOR[len % 16] ^ 0xFF, XOR[(len + 1) % 16] ^ 0xFF]
        );
    }

    #[test]
    fn classifies_firmware_strings() {
        assert_eq!(classify("2.01.32"), Some(Firmware::Stock));
        assert_eq!(classify("EGZUMER v0.22"), Some(Firmware::Egzumer));
        assert_eq!(classify("F4HWN v4.3"), None);
        assert_eq!(classify("1o11-abc"), None);
        assert_eq!(classify("7.03.01"), None);
    }

    /// A K5 behind the cable, modelled on DualTachyon's `uart.c`: it checks the
    /// host's CRC, ignores commands without the session stamp, serves reads from
    /// `image`, commits writes into it, and records everything.
    pub(crate) struct FakeK5 {
        pub firmware: &'static str,
        pub locked: bool,
        pub image: Vec<u8>,
        session: Option<[u8; 4]>,
        pub reads: Vec<(u16, u8)>,
        pub writes: Vec<(u16, usize)>,
        pub resets: usize,
        /// Answer reads for the wrong address, to prove the echo is checked.
        pub lie_about_addr: bool,
        /// Acknowledge writes without committing them (an ACK is not a commit).
        pub drop_writes: bool,
    }

    impl FakeK5 {
        pub(crate) fn new(firmware: &'static str) -> Self {
            let image = (0..IMAGE_SIZE).map(|i| (i * 7 + (i >> 8)) as u8).collect();
            Self {
                firmware,
                locked: false,
                image,
                session: None,
                reads: vec![],
                writes: vec![],
                resets: 0,
                lie_about_addr: false,
                drop_writes: false,
            }
        }

        fn reply(id: u16, body: &[u8], out: &mut Vec<u8>) {
            let mut p = Vec::new();
            p.extend_from_slice(&id.to_le_bytes());
            p.extend_from_slice(&(body.len() as u16).to_le_bytes());
            p.extend_from_slice(body);
            let n = p.len();
            obfuscate(&mut p);
            out.extend_from_slice(&[0xAB, 0xCD]);
            out.extend_from_slice(&(n as u16).to_le_bytes());
            out.extend_from_slice(&p);
            out.extend_from_slice(&[XOR[n % 16] ^ 0xFF, XOR[(n + 1) % 16] ^ 0xFF, 0xDC, 0xBA]);
        }
    }

    impl FakeRadio for FakeK5 {
        fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
            if req.len() < 4 {
                return 0;
            }
            assert_eq!(&req[..2], &[0xAB, 0xCD], "host frame must start AB CD");
            let len = u16::from_le_bytes([req[2], req[3]]) as usize;
            let total = 4 + len + 2 + 2;
            if req.len() < total {
                return 0;
            }
            assert_eq!(
                &req[total - 2..total],
                &[0xDC, 0xBA],
                "host frame must end DC BA"
            );
            let mut p = req[4..4 + len + 2].to_vec();
            obfuscate(&mut p);
            let crc = u16::from_le_bytes([p[len], p[len + 1]]);
            assert_eq!(crc, crc16_xmodem(&p[..len]), "host CRC");
            let id = u16::from_le_bytes([p[0], p[1]]);
            let body = &p[4..len];
            match id {
                CMD_HELLO => {
                    self.session = Some(body[..4].try_into().unwrap());
                    let mut b = [0u8; 36];
                    b[..self.firmware.len()].copy_from_slice(self.firmware.as_bytes());
                    b[16] = self.locked as u8;
                    b[17] = self.locked as u8;
                    Self::reply(REPLY_HELLO, &b, out);
                }
                CMD_READ => {
                    if Some(<[u8; 4]>::try_from(&body[4..8]).unwrap()) != self.session {
                        return total; // the real firmware just ignores it
                    }
                    let addr = u16::from_le_bytes([body[0], body[1]]);
                    let n = body[2];
                    self.reads.push((addr, n));
                    let echo = if self.lie_about_addr {
                        addr ^ 0x80
                    } else {
                        addr
                    };
                    let mut b = Vec::new();
                    b.extend_from_slice(&echo.to_le_bytes());
                    b.extend_from_slice(&[n, 0]);
                    b.extend_from_slice(&self.image[addr as usize..addr as usize + n as usize]);
                    Self::reply(REPLY_READ, &b, out);
                }
                CMD_WRITE => {
                    if Some(<[u8; 4]>::try_from(&body[4..8]).unwrap()) != self.session {
                        return total;
                    }
                    let addr = u16::from_le_bytes([body[0], body[1]]);
                    let n = body[2] as usize;
                    let data = &body[8..8 + n];
                    assert!(
                        addr as usize + n <= WRITE_END,
                        "write reached 0x{:04X}",
                        addr as usize + n
                    );
                    self.writes.push((addr, n));
                    if !self.drop_writes {
                        self.image[addr as usize..addr as usize + n].copy_from_slice(data);
                    }
                    Self::reply(REPLY_WRITE, &addr.to_le_bytes(), out);
                }
                CMD_RESET => {
                    self.resets += 1;
                    self.session = None;
                }
                other => panic!("unexpected command 0x{other:04X}"),
            }
            total
        }
    }

    #[test]
    fn reads_the_whole_image_in_order_and_nothing_else() {
        let mut port = FakePort::new(FakeK5::new("2.01.32"));
        let mut last = (0, 0);
        let (id, image) = read_image(&mut port, &mut |d, t| last = (d, t)).unwrap();
        assert_eq!(id.firmware, "2.01.32");
        assert_eq!(image, port.radio.image);
        assert_eq!(last, (64, 64));
        let expect: Vec<(u16, u8)> = (0..64).map(|i| ((i * 0x80) as u16, 0x80)).collect();
        assert_eq!(port.radio.reads, expect);
    }

    #[test]
    fn refuses_an_unknown_firmware_before_reading() {
        let mut port = FakePort::new(FakeK5::new("F4HWN v4.3"));
        let err = read_image(&mut port, &mut |_, _| {}).unwrap_err();
        assert!(err.contains("F4HWN v4.3"), "{err}");
        assert!(port.radio.reads.is_empty());
    }

    #[test]
    fn refuses_a_locked_radio_before_reading() {
        let mut fake = FakeK5::new("2.01.32");
        fake.locked = true;
        let mut port = FakePort::new(fake);
        assert!(read_image(&mut port, &mut |_, _| {})
            .unwrap_err()
            .contains("locked"));
        assert!(port.radio.reads.is_empty());
    }

    #[test]
    fn rejects_a_reply_for_the_wrong_address() {
        let mut fake = FakeK5::new("2.01.32");
        fake.lie_about_addr = true;
        let mut port = FakePort::new(fake);
        let err = read_image(&mut port, &mut |_, _| {}).unwrap_err();
        assert!(err.contains("answered for 0x0080"), "{err}");
    }

    #[test]
    fn a_read_without_hello_gets_silence_not_data() {
        let mut port = FakePort::new(FakeK5::new("2.01.32"));
        assert!(read_block(&mut port, 0, 0x80)
            .unwrap_err()
            .contains("no reply"));
    }

    #[test]
    fn write_and_reset_frames_match_chirp() {
        assert_eq!(
            write_frame(0x0F50, &[0, 1, 2, 3, 4, 5, 6, 7]),
            hex("abcd14000b6904e67e9e05414b0c82241302eb83126912e1910ddcba")
        );
        assert_eq!(frame(CMD_RESET, &[]), hex("abcd0400cb6914e65bebdcba"));
    }

    #[test]
    fn upload_sends_only_changed_blocks_and_never_calibration() {
        let mut port = FakePort::new(FakeK5::new("2.01.32"));
        let (_, base) = read_image(&mut port, &mut |_, _| {}).unwrap();
        let mut img = base.clone();
        img[0x0010] ^= 1; // block 0x0000
        img[0x0F55] ^= 1; // block 0x0F00
        img[0x1E00] ^= 1; // calibration: must NOT go out
        let sent = upload(&mut port, &img, Some(&base), &mut |_, _| {}).unwrap();
        assert_eq!(sent, vec![0x0000, 0x0F00]);
        assert_eq!(port.radio.writes, vec![(0x0000, 0x80), (0x0F00, 0x80)]);
        assert_eq!(port.radio.image[..WRITE_END], img[..WRITE_END]);
        assert_ne!(port.radio.image[0x1E00], img[0x1E00]);
    }

    #[test]
    fn a_full_upload_stops_below_0x1d00() {
        let mut port = FakePort::new(FakeK5::new("2.01.32"));
        let (_, base) = read_image(&mut port, &mut |_, _| {}).unwrap();
        let sent = upload(&mut port, &base, None, &mut |_, _| {}).unwrap();
        assert_eq!(sent.len(), WRITE_END / BLOCK);
        assert_eq!(*sent.last().unwrap(), WRITE_END - BLOCK);
    }

    #[test]
    fn write_block_refuses_calibration_and_misalignment() {
        let mut port = FakePort::new(FakeK5::new("2.01.32"));
        hello(&mut port).unwrap();
        assert!(write_block(&mut port, 0x1D00, &[0; 8])
            .unwrap_err()
            .contains("calibration"));
        assert!(write_block(&mut port, 0x1CF8, &[0; 16])
            .unwrap_err()
            .contains("calibration"));
        assert!(write_block(&mut port, 0x0004, &[0; 8]).is_err());
        assert!(write_block(&mut port, 0x0000, &[0; 5]).is_err());
        assert!(port.radio.writes.is_empty());
    }

    #[test]
    fn flash_mode_beacon_is_named() {
        let mut out = Vec::new();
        FakeK5::reply(BOOTLOADER_BEACON, &[0u8; 32], &mut out);
        let len = u16::from_le_bytes([out[2], out[3]]) as usize;
        let r = decode_payload(&out[4..4 + len]).unwrap();
        assert!(decode_identity(&r).unwrap_err().contains("flash mode"));
    }
}
