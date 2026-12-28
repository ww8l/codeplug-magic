//! The FT-70D clone, both directions — as Yaesu's ADMS-10 (`SerialProtocol`)
//! and CHIRP (`yaesu_clone.py` with `ft70.py`'s block lengths) speak it.
//!
//! The operator puts the radio in its ADMS mode ([AMS] held while power is
//! applied) and starts each transfer from its keys:
//!
//! - **read** — the app listens, the operator presses [BAND] (`--TX--`). The
//!   radio sends the 10-byte header, waits for `06`, then streams 65216 bytes
//!   and the checksum byte without a pause for an answer.
//! - **write** — the operator presses [MODE] (`-WAIT-`), then the app sends the
//!   header. The radio answers `06`; the app waits two seconds and streams the
//!   body in 64-byte blocks 15 ms apart, then the checksum byte. That pacing is
//!   ADMS-10's (CHIRP sends 32 bytes every 30 ms, with no pause first).
//!
//! ⚠ **The radio acknowledges only the header.** Nothing says whether it took
//! the rest, so the read-back afterwards is the only check there is.
//!
//! The radio has its own USB jack, so nothing echoes; a two-wire cable's echo
//! is tolerated both ways, as CHIRP does.
//!
//! ⚠ Nothing here has been run against a radio.

use std::time::{Duration, Instant};

use serialport::SerialPort;

use super::layout::{check_image, BODY_LEN, CHECKSUM_AT, HEADER_LEN, IMAGE_LEN, MODEL_CODE};
use crate::radios::yaesu_ft60::protocol::{read_header, read_n, PARTLY_WRITTEN};

pub(crate) const BAUD: u32 = 38400;
pub(crate) const ACK: u8 = 0x06;
const BLOCK: usize = 64;

#[derive(Clone, Copy)]
pub(crate) struct Patience {
    /// For the header of a read: the operator has to reach the radio.
    pub first: Duration,
    /// For the ACK, and for a silence in the stream.
    pub block: Duration,
    /// Between the header's ACK and the first block of a write.
    pub settle: Duration,
    /// Between two blocks of a write.
    pub gap: Duration,
}

pub(crate) const PATIENCE: Patience = Patience {
    first: Duration::from_secs(120),
    block: Duration::from_secs(5),
    settle: Duration::from_millis(2000),
    gap: Duration::from_millis(15),
};

/// What the operator does, worded once. The ADMS-10 manual and CHIRP's prompts
/// agree on the keys.
pub(crate) const CLONE_MODE_STEP: &str =
    "connect the USB cable to the radio's DATA jack and turn the radio off with its battery off. \
     Hold [AMS] while plugging the AC adapter into EXT DC IN (or hold [AMS] and the Power switch \
     while clipping the battery on) until it shows ADMS";
pub(crate) const SEND_STEP: &str = "press [BAND] on the radio to send";
pub(crate) const RCV_STEP: &str = "press [MODE] on the radio (it shows -WAIT-)";

pub(crate) fn open_port(port: &str) -> Result<Box<dyn SerialPort>, String> {
    let mut p = serialport::new(port, BAUD)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(Duration::from_millis(200))
        .open()
        .map_err(|e| format!("could not open {port}: {e}"))?;
    // Both high, as CHIRP holds them. ADMS-10 leaves both low.
    let _ = p.write_request_to_send(true);
    let _ = p.write_data_terminal_ready(true);
    Ok(p)
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

/// Up to `n` bytes, giving up once the line has been silent for `quiet`.
fn read_stream(p: &mut dyn SerialPort, n: usize, quiet: Duration) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity(n);
    let mut last = Instant::now();
    let mut chunk = [0u8; 1024];
    while buf.len() < n && last.elapsed() < quiet {
        let want = (n - buf.len()).min(chunk.len());
        match p.read(&mut chunk[..want]) {
            Ok(0) => {}
            Ok(k) => {
                buf.extend_from_slice(&chunk[..k]);
                last = Instant::now();
            }
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(format!("serial read failed: {e}")),
        }
    }
    Ok(buf)
}

/// Receive an image the operator sends from the radio. Call this **before**
/// the operator presses [BAND].
pub(crate) fn read_clone(p: &mut dyn SerialPort, t: Patience) -> Result<Vec<u8>, String> {
    let header = read_header(p, MODEL_CODE, HEADER_LEN, t.first, t.block)?;
    if header.is_empty() {
        return Err(format!(
            "Nothing arrived from the radio. Put it in ADMS mode ({CLONE_MODE_STEP}), then start the read and \
             {SEND_STEP}."
        ));
    }
    if !header.starts_with(MODEL_CODE) {
        return Err(format!(
            "The radio's clone header is {} — not an FT-70D's (AH51G…). Nothing was changed on the \
             radio.",
            hex(&header)
        ));
    }
    if header.len() != HEADER_LEN {
        return Err("The radio stopped sending in the middle of its header. Try again.".to_string());
    }
    p.write_all(&[ACK]).map_err(|e| format!("serial write failed: {e}"))?;

    let mut image = header;
    image.extend(read_stream(p, BODY_LEN + 1, t.block)?);
    if image.len() != IMAGE_LEN {
        return Err(format!(
            "The radio stopped sending after {} of {IMAGE_LEN} bytes. Check the cable and try again.",
            image.len()
        ));
    }
    if let Err(e) = check_image(&image) {
        // A two-wire cable gives the ACK back at the head of the stream, which
        // pushes the last byte out by one.
        if image[HEADER_LEN] == ACK {
            let last = read_n(p, 1, t.block)?;
            image.remove(HEADER_LEN);
            image.extend(last);
            if check_image(&image).is_ok() {
                return Ok(image);
            }
        }
        return Err(e);
    }
    Ok(image)
}

/// Send `image` to a radio showing -WAIT-. The operator presses [MODE]
/// **before** this is called.
pub(crate) fn write_clone(p: &mut dyn SerialPort, image: &[u8], t: Patience) -> Result<(), String> {
    check_image(image)?;
    let _ = p.clear(serialport::ClearBuffer::Input);
    p.write_all(&image[..HEADER_LEN]).map_err(|e| format!("serial write failed: {e}. Nothing was written."))?;
    let mut reply = read_n(p, 1, t.block)?;
    if reply.first() == Some(&image[0]) {
        // Our own header coming back, on a cable that echoes; the ACK is next.
        read_n(p, HEADER_LEN - 1, t.block)?;
        reply = read_n(p, 1, t.block)?;
    }
    match reply.first() {
        Some(&ACK) => {}
        None => {
            return Err(format!(
                "The radio did not answer. Put it in ADMS mode ({CLONE_MODE_STEP}), {RCV_STEP}, and \
                 only then start the write. Nothing was written."
            ))
        }
        Some(b) => {
            return Err(format!("The radio refused the clone (replied {b:02X}). Nothing was written."))
        }
    }
    std::thread::sleep(t.settle);
    let partly = |e: std::io::Error| {
        format!("serial write failed: {e}. The radio's memory is now {PARTLY_WRITTEN}.")
    };
    for block in image[HEADER_LEN..CHECKSUM_AT].chunks(BLOCK) {
        std::thread::sleep(t.gap);
        p.write_all(block).map_err(partly)?;
        p.flush().map_err(partly)?;
    }
    p.write_all(&image[CHECKSUM_AT..]).map_err(partly)?;
    p.flush().map_err(partly)?;
    Ok(())
}
