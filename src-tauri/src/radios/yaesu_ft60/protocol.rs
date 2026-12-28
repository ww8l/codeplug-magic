//! The FT-60 clone, both directions — CHIRP's `_download` / `_upload`
//! (`ft60.py`).
//!
//! The radio is in charge. The operator puts it in clone mode from the front
//! panel ([MONI] held while switching on, F8 CLONE, [F/W]) and then:
//!
//! - **read** — the app listens first, then the operator presses [PTT]. The
//!   radio sends the 8-byte header, waits for `06`, then sends 447 blocks of
//!   64 bytes and the checksum byte alone, each after the host's `06`.
//! - **write** — the operator presses [MONI] first (`--RX--`), then the app
//!   sends the same pieces and the radio answers each with `06`.
//!
//! The cable is one wire (the CT-27 and the USB cables built like it): every
//! byte the host sends comes straight back to it. CHIRP reads that echo after
//! every send and stops on a missing or wrong one, and so does this — a cable
//! CHIRP works with is a cable this works with.
//!
//! What this does that CHIRP does not:
//! - the header must carry the FT-60's model code, `AH017`, before anything is
//!   acknowledged; CHIRP takes any 8 bytes;
//! - the checksum is checked on every read (CHIRP checks it too, after the
//!   read) and the image's shape before every write;
//! - the read waits two minutes for the operator's [PTT], where CHIRP waits
//!   about ten seconds after its OK.
//!
//! ⚠ Nothing here has been run against a radio. The mock in `fake_tests.rs`
//! proves the port matches CHIRP's session, not the radio.

use std::time::{Duration, Instant};

use serialport::SerialPort;

use super::layout::{check_image, BLOCKS, BLOCK_LEN, HEADER_LEN, IMAGE_LEN, MODEL_CODE};

pub(crate) const BAUD: u32 = 9600;
pub(crate) const ACK: u8 = 0x06;

#[derive(Clone, Copy)]
pub(crate) struct Patience {
    /// For the header of a read: the operator has to reach the radio.
    pub first: Duration,
    /// For every later block, echo and ACK.
    pub block: Duration,
}

pub(crate) const PATIENCE: Patience =
    Patience { first: Duration::from_secs(120), block: Duration::from_secs(5) };

/// What the operator does, worded once. The manual's "Cloning" page (p. 65)
/// and CHIRP's prompts agree on every step.
pub(crate) const CLONE_MODE_STEP: &str =
    "Turn the radio off, connect the cable to the MIC/SP jack, hold [MONI] while switching the \
     radio on, turn the DIAL to F8 CLONE and press [F/W] until it shows CLONE";
pub(crate) const SEND_STEP: &str = "press [PTT] on the radio to send";
pub(crate) const RCV_STEP: &str = "press [MONI] on the radio (it shows --RX--)";

pub(crate) fn open_port(port: &str) -> Result<Box<dyn SerialPort>, String> {
    let mut p = serialport::new(port, BAUD)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(Duration::from_millis(200))
        .open()
        .map_err(|e| format!("could not open {port}: {e}"))?;
    // Both high, as CHIRP holds them for these radios (`WANTS_RTS`,
    // `WANTS_DTR`): some clone cables take their power from these lines and
    // are dead without it.
    let _ = p.write_request_to_send(true);
    let _ = p.write_data_terminal_ready(true);
    Ok(p)
}

pub(crate) fn read_n(p: &mut dyn SerialPort, n: usize, patience: Duration) -> Result<Vec<u8>, String> {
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

/// The `len`-byte clone header, starting at `code`. The app is already listening
/// while the operator switches the radio on, so a stray byte on the line before
/// the header is skipped, not taken for its start. Gives back the last bytes
/// that came (none, if nothing did) when `code` never arrives: after `first`,
/// or once a header's worth has come and the line has been silent for `quiet`.
pub(crate) fn read_header(
    p: &mut dyn SerialPort,
    code: &[u8],
    len: usize,
    first: Duration,
    quiet: Duration,
) -> Result<Vec<u8>, String> {
    let (start, mut last) = (Instant::now(), Instant::now());
    let mut buf: Vec<u8> = Vec::new();
    loop {
        if buf.ends_with(code) {
            let mut header = code.to_vec();
            header.extend(read_n(p, len - code.len(), quiet)?);
            return Ok(header);
        }
        if start.elapsed() >= first || (buf.len() >= len && last.elapsed() >= quiet) {
            return Ok(buf.split_off(buf.len().saturating_sub(len)));
        }
        for b in read_n(p, 1, Duration::from_millis(1))? {
            buf.push(b);
            last = Instant::now();
        }
    }
}

/// Send, and read the cable's echo of it back (CHIRP `_send`).
fn send(p: &mut dyn SerialPort, data: &[u8], patience: Duration) -> Result<(), String> {
    p.write_all(data).map_err(|e| format!("serial write failed: {e}"))?;
    let echo = read_n(p, data.len(), patience)?;
    if echo.is_empty() {
        return Err("No echo from the cable. The FT-60's cable is one wire, and everything sent on \
                    it comes back; this one returned nothing. Check the cable."
            .to_string());
    }
    if echo != data {
        return Err("The cable's echo did not match what was sent (a bad cable or connection)."
            .to_string());
    }
    Ok(())
}

/// The pieces of the image in the order they cross the wire: the header,
/// 447 blocks, the checksum byte.
fn pieces() -> impl Iterator<Item = (usize, usize)> {
    std::iter::once((0, HEADER_LEN))
        .chain((0..BLOCKS).map(|i| (HEADER_LEN + i * BLOCK_LEN, BLOCK_LEN)))
        .chain(std::iter::once((IMAGE_LEN - 1, 1)))
}

pub(crate) const PIECES: usize = BLOCKS + 2;

/// Receive an image the operator sends from the radio. Call this **before**
/// the operator presses [PTT].
pub(crate) fn read_clone(
    p: &mut dyn SerialPort,
    patience: Patience,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Vec<u8>, String> {
    let mut image = Vec::with_capacity(IMAGE_LEN);
    for (n, (_, len)) in pieces().enumerate() {
        let got = if n == 0 {
            read_header(p, MODEL_CODE, HEADER_LEN, patience.first, patience.block)?
        } else {
            read_n(p, len, patience.block)?
        };
        if n == 0 {
            if got.is_empty() {
                return Err(format!(
                    "Nothing arrived from the radio. {CLONE_MODE_STEP}, then start the read and \
                     {SEND_STEP}."
                ));
            }
            if !got.starts_with(MODEL_CODE) {
                return Err(format!(
                    "The radio's clone header is {} — not an FT-60's (AH017…). Nothing was \
                     changed on the radio.",
                    got.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
                ));
            }
        }
        if got.len() != len {
            return Err(format!(
                "The radio stopped sending at block {n} of {PIECES} ({} of {len} bytes). Check \
                 the cable and try again.",
                got.len()
            ));
        }
        image.extend_from_slice(&got);
        send(p, &[ACK], patience.block)?;
        progress(n + 1, PIECES);
    }
    check_image(&image)?;
    Ok(image)
}

/// In the error of a write that broke off after the header was taken.
pub(crate) const PARTLY_WRITTEN: &str = "partly written";

/// The error of a write that broke off at piece `n`, saying what that leaves in
/// the radio. Piece 0 is the header, which carries no memory.
pub(crate) fn broke_off(e: String, n: usize) -> String {
    let e = e.trim_end_matches('.');
    if n == 0 {
        format!("{e}. Nothing was written.")
    } else {
        format!("{e}. The radio's memory may now be {PARTLY_WRITTEN}.")
    }
}

/// Send `image` to a radio waiting in --RX--. The operator presses [MONI]
/// **before** this is called.
pub(crate) fn write_clone(
    p: &mut dyn SerialPort,
    image: &[u8],
    patience: Patience,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<(), String> {
    check_image(image)?;
    let _ = p.clear(serialport::ClearBuffer::Input);
    for (n, (at, len)) in pieces().enumerate() {
        send(p, &image[at..at + len], patience.block).map_err(|e| broke_off(e, n))?;
        let reply = read_n(p, 1, patience.block).map_err(|e| broke_off(e, n))?;
        match reply.first() {
            Some(&ACK) => {}
            None if n == 0 => {
                return Err(format!(
                    "The radio did not answer. {CLONE_MODE_STEP}, {RCV_STEP}, and only then \
                     start the write. Nothing was written."
                ))
            }
            None => {
                return Err(broke_off(format!("The radio stopped answering at block {n} of {PIECES}"), n))
            }
            Some(b) => {
                return Err(broke_off(
                    format!("The radio refused block {n} of {PIECES} (replied {b:02X})"),
                    n,
                ))
            }
        }
        progress(n + 1, PIECES);
    }
    Ok(())
}
