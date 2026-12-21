//! The FT-7800 family's clone, both directions — CHIRP's `_download` /
//! `_upload` (`ft7800.py`), the same exchange as the FT-60's
//! (`yaesu_ft60::protocol`) with each model's own size and keys.
//!
//! The radio is in charge. The operator puts it in clone mode from the front
//! panel, and then:
//!
//! - **read** — the app listens first, then the operator presses the send key.
//!   The radio sends the 8-byte header, waits for `06`, then sends blocks of 64
//!   and the checksum byte alone, each after the host's `06`.
//! - **write** — the operator presses the receive key first, then the app sends
//!   the same pieces and the radio answers each with `06`.
//!
//! The cable is one wire (CT-39A type, on the DATA jack): every byte sent comes
//! straight back, and the echo is read after every send, as CHIRP does.
//!
//! CHIRP's pacing is kept: 2 ms between bytes sent, 10 ms before each ACK, 50
//! ms after each block the radio accepts. Beyond CHIRP: the header must carry
//! the model's code before anything is acknowledged, the checksum is checked on
//! every read, and the image's shape before every write.
//!
//! ⚠ Nothing here has been run against a radio. The mock in `fake_tests.rs`
//! proves the port matches CHIRP's session, not the radio.

use std::time::{Duration, Instant};

use serialport::SerialPort;

use super::layout::{check_image, Layout, BLOCK_LEN, HEADER_LEN};
use super::Variant;

pub(crate) const BAUD: u32 = 9600;
pub(crate) const ACK: u8 = 0x06;

#[derive(Clone, Copy)]
pub(crate) struct Patience {
    /// For the header of a read: the operator has to reach the radio.
    pub first: Duration,
    /// For every later block, echo and ACK.
    pub block: Duration,
    pub per_byte: Duration,
    pub before_ack: Duration,
    pub after_block: Duration,
}

pub(crate) const PATIENCE: Patience = Patience {
    first: Duration::from_secs(120),
    block: Duration::from_secs(5),
    per_byte: Duration::from_millis(2),
    before_ack: Duration::from_millis(10),
    after_block: Duration::from_millis(50),
};

pub(crate) use crate::radios::yaesu_ft60::protocol::{open_port, read_header};

fn read_n(p: &mut dyn SerialPort, n: usize, patience: Duration) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity(n);
    let start = Instant::now();
    let mut chunk = [0u8; 128];
    while buf.len() < n && start.elapsed() < patience {
        let want = (n - buf.len()).min(chunk.len());
        match p.read(&mut chunk[..want]) {
            Ok(k) => buf.extend_from_slice(&chunk[..k]),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(format!("serial read failed: {e}")),
        }
    }
    Ok(buf)
}

/// Send, and read the cable's echo of it back (CHIRP `_send`).
fn send(p: &mut dyn SerialPort, data: &[u8], t: Patience) -> Result<(), String> {
    for b in data {
        p.write_all(&[*b]).map_err(|e| format!("serial write failed: {e}"))?;
        if !t.per_byte.is_zero() {
            std::thread::sleep(t.per_byte);
        }
    }
    let echo = read_n(p, data.len(), t.block)?;
    if echo.is_empty() {
        return Err("No echo from the cable. This radio's clone cable is one wire, and everything sent \
                    on it comes back; this one returned nothing. Check the cable."
            .to_string());
    }
    if echo != data {
        return Err("The cable's echo did not match what was sent (a bad cable or connection).".to_string());
    }
    Ok(())
}

/// The pieces of the image in the order they cross the wire.
fn pieces(l: &Layout) -> impl Iterator<Item = (usize, usize)> {
    std::iter::once((0, HEADER_LEN))
        .chain((0..l.blocks()).map(|i| (HEADER_LEN + i * BLOCK_LEN, BLOCK_LEN)))
        .chain(std::iter::once((l.checksum_at(), 1)))
}

/// Receive an image the operator sends from the radio. Call this **before**
/// the operator presses the send key.
pub(crate) fn read_clone(v: &Variant, p: &mut dyn SerialPort, t: Patience) -> Result<Vec<u8>, String> {
    let l = v.layout;
    let total = l.blocks() + 2;
    let mut image = Vec::with_capacity(l.image_len);
    for (n, (_, len)) in pieces(l).enumerate() {
        let got = if n == 0 {
            read_header(p, l.model_code, t.first, t.block)?
        } else {
            read_n(p, len, t.block)?
        };
        if n == 0 {
            if got.is_empty() {
                return Err(format!(
                    "Nothing arrived from the radio. {}, then start the read and {}.",
                    v.keys.clone_mode, v.keys.send
                ));
            }
            if !got.starts_with(l.model_code) {
                return Err(format!(
                    "The radio's clone header is {} — not an {}'s ({}…). Nothing was changed on the radio.",
                    super::hex(&got),
                    v.short,
                    String::from_utf8_lossy(l.model_code)
                ));
            }
        }
        if got.len() != len {
            return Err(format!(
                "The radio stopped sending at block {n} of {total} ({} of {len} bytes). Check the cable \
                 and try again.",
                got.len()
            ));
        }
        image.extend_from_slice(&got);
        std::thread::sleep(t.before_ack);
        send(p, &[ACK], t)?;
    }
    check_image(l, v.short, &image)?;
    Ok(image)
}

/// Send `image` to a radio waiting to receive. The operator presses the
/// receive key **before** this is called.
pub(crate) fn write_clone(v: &Variant, p: &mut dyn SerialPort, image: &[u8], t: Patience) -> Result<(), String> {
    let l = v.layout;
    check_image(l, v.short, image)?;
    let total = l.blocks() + 2;
    let _ = p.clear(serialport::ClearBuffer::Input);
    for (n, (at, len)) in pieces(l).enumerate() {
        send(p, &image[at..at + len], t)?;
        match read_n(p, 1, t.block)?.first() {
            Some(&ACK) => std::thread::sleep(t.after_block),
            None if n == 0 => {
                return Err(format!(
                    "The radio did not answer. {}, {}, and only then start the write. Nothing was written.",
                    v.keys.clone_mode, v.keys.receive
                ))
            }
            None => {
                return Err(format!(
                    "The radio stopped answering at block {n} of {total}. Its memory is now partly written."
                ))
            }
            Some(b) => {
                return Err(format!(
                    "The radio refused block {n} of {total} (replied {b:02X}). Its memory may now be partly \
                     written."
                ))
            }
        }
    }
    Ok(())
}
