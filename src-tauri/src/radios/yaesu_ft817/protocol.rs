//! The FT-817 / FT-817ND / FT-818ND clone, both directions.
//!
//! CHIRP's `FT817Radio._clone_in` / `_clone_out`. There is no handshake and
//! the PC is never in charge. The operator puts the radio in CLONE MODE and
//! then:
//!
//! - **read** — the app listens first, then the operator presses the radio's
//!   send key. The radio sends `[block#][data][sum8(data)]` and waits for
//!   `0x06` after each block.
//! - **write** — the operator presses the radio's receive key first, then the
//!   app sends the same frames and the radio acknowledges each with `0x06`.
//!
//! The frame is the FT-857D's, but this is its own copy: the block tables,
//! the keys the operator presses and the radio's answer to a wrong model all
//! differ, and the FT-857D driver is hardware-verified and is not touched.
//!
//! What CHIRP does and this does too: 9600 8N1; patience for block 0 (CHIRP
//! retries for about two minutes); `0x06` after each block read; a 10 ms pause
//! before each block written; the sum is over the data bytes only.
//!
//! What this does that CHIRP does not:
//! - The radio, not the operator, decides US or export: a US FT-817ND/FT-818ND
//!   sends one more block (the 60 m channels). CHIRP makes the operator pick a
//!   "(US)" model and errors on the wrong one.
//! - A radio whose blocks fit another of the three models is named in the
//!   error ("this is an FT-817ND"), from the length of the block that failed.
//! - Line junk before block 0 is skipped (the FT-897 put a stray byte there
//!   once; whether an FT-817 does is unknown).
//!
//! ⚠ Nothing here has been run against a radio. The mock in `fake_tests.rs`
//! proves the port matches CHIRP's session, not the radio.

use std::io::Write;
use std::time::{Duration, Instant};

use serialport::SerialPort;

use super::layout::{Layout, ALL, US_EXTRA_BLOCK};

pub(crate) const BAUD: u32 = 9600;
const ACK: u8 = 0x06;

/// How long to wait at each point. Tests shrink these; the radio does not.
#[derive(Clone, Copy)]
pub(crate) struct Patience {
    /// For block 0 of a read: the operator has to reach the radio and press SEND.
    pub first: Duration,
    /// For every later block, and for each ACK during a write.
    pub block: Duration,
    /// After the last export block, for the US radio's extra block.
    pub tail: Duration,
}

pub(crate) const PATIENCE: Patience = Patience {
    first: Duration::from_secs(120),
    block: Duration::from_secs(5),
    tail: Duration::from_secs(3),
};

/// What the operator does, worded once so the error messages and the dialog
/// cannot drift apart. CHIRP's prompts (`ft817.py` `get_prompts`), checked
/// against the FT-817ND and FT-818ND operating manuals' "Clone" pages.
pub(crate) const CLONE_MODE_STEP: &str =
    "Turn the radio off, then hold [MODE◄] and [MODE►] while switching it on until it shows \
     CLONE MODE";
pub(crate) const SEND_STEP: &str = "press [A] on the radio to send";
pub(crate) const RCV_STEP: &str = "press [C] on the radio (it shows RX)";

pub(crate) fn open_port(port: &str) -> Result<Box<dyn SerialPort>, String> {
    let mut p = serialport::new(port, BAUD)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(Duration::from_millis(200))
        .open()
        .map_err(|e| format!("could not open {port}: {e}"))?;
    // Held low, as for the FT-857D: an interface that keys PTT on RTS must not
    // transmit during a clone.
    let _ = p.write_request_to_send(false);
    let _ = p.write_data_terminal_ready(false);
    Ok(p)
}

/// Read up to `n` bytes, giving up at `patience`. A short result is the
/// caller's to judge — the radio going quiet is an answer, not an I/O error.
fn read_n(p: &mut dyn SerialPort, n: usize, patience: Duration) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity(n);
    let start = Instant::now();
    let mut chunk = [0u8; 512];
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

pub(crate) fn sum8(data: &[u8]) -> u8 {
    data.iter().fold(0u8, |a, b| a.wrapping_add(*b))
}

/// Whether `frame` is block `n` of `len` data bytes with a good sum.
pub(crate) fn frame_ok(frame: &[u8], n: usize, len: usize) -> bool {
    frame.len() == len + 2 && frame[0] == n as u8 && sum8(&frame[1..=len]) == frame[len + 1]
}

/// The models whose block `n` is a good frame of exactly what arrived: how a
/// radio of another model is named instead of reported as a broken cable.
fn models_fitting(frame: &[u8], n: usize) -> Vec<&'static str> {
    ALL.iter()
        .filter(|(_, l)| {
            let lens = l.blocks(l.us_len.is_some());
            lens.get(n).is_some_and(|&len| frame_ok(frame, n, len))
        })
        .map(|(name, _)| *name)
        .collect()
}

/// Receive an image the operator sends from the radio. Call this **before**
/// the operator presses the send key; it waits `patience.first` for block 0.
///
/// `model` names the radio in errors. `progress(done, total)` is called after
/// each block; `total` counts the US block when the model has one, since
/// which kind of radio this is is not known until the end.
pub(crate) fn read_clone(
    p: &mut dyn SerialPort,
    layout: &Layout,
    model: &str,
    patience: Patience,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Vec<u8>, String> {
    let blocks = layout.blocks(false);
    let total = blocks.len() + usize::from(layout.us_len.is_some());
    let mut image = Vec::with_capacity(layout.us_len.unwrap_or(layout.image_len));
    for (n, &len) in blocks.iter().enumerate() {
        let mut frame =
            read_n(p, len + 2, if n == 0 { patience.first } else { patience.block })?;
        if n == 0 {
            if frame.is_empty() {
                return Err(format!(
                    "Nothing arrived from the radio. {CLONE_MODE_STEP}, then start the read and \
                     {SEND_STEP}."
                ));
            }
            // Slide past line junk until block 0 checks out.
            let deadline = Instant::now() + patience.first;
            while !frame_ok(&frame, 0, len) && frame.len() == len + 2 && Instant::now() < deadline {
                frame.remove(0);
                frame.extend(read_n(p, 1, patience.block)?);
            }
        }
        if !frame_ok(&frame, n, len) {
            // A longer block of another model: take what else is coming.
            if frame.len() == len + 2 {
                frame.extend(read_n(p, 64, patience.tail.min(Duration::from_secs(1)))?);
            }
            let others: Vec<_> =
                models_fitting(&frame, n).into_iter().filter(|m| *m != model).collect();
            if !others.is_empty() {
                return Err(format!(
                    "This radio's clone is an {}'s, not an {model}'s (block {n} is {} bytes where \
                     the {model} sends {len}). Pick the {} model and read again. Nothing was \
                     changed on the radio.",
                    others.join(" or "),
                    frame.len() - 2,
                    others.join(" or ")
                ));
            }
            return Err(if frame.len() < len + 2 {
                format!(
                    "The radio stopped sending at block {n} of {total} ({} of {} bytes). Check the \
                     cable and try again.",
                    frame.len(),
                    len + 2
                )
            } else {
                format!(
                    "Block {n} arrived damaged (header {:02X}, {} bytes where {} were expected).",
                    frame[0],
                    frame.len(),
                    len + 2
                )
            });
        }
        image.extend_from_slice(&frame[1..=len]);
        p.write_all(&[ACK]).map_err(|e| format!("serial write failed: {e}"))?;
        progress(n + 1, total);
    }

    // A US radio sends one more block; an export radio goes quiet.
    let n = blocks.len();
    let tail = read_n(p, US_EXTRA_BLOCK + 2, patience.tail)?;
    if !tail.is_empty() {
        if layout.us_len.is_none() || !frame_ok(&tail, n, US_EXTRA_BLOCK) {
            return Err(format!(
                "The radio sent {} bytes after the last block an {model} sends. {}Nothing was \
                 changed on the radio.",
                tail.len(),
                if layout.us_len.is_none() {
                    "An FT-817ND (US) sends its 60 m channels there: if this is an FT-817ND, \
                     pick that model. "
                } else {
                    ""
                }
            ));
        }
        image.extend_from_slice(&tail[1..=US_EXTRA_BLOCK]);
        p.write_all(&[ACK]).map_err(|e| format!("serial write failed: {e}"))?;
        progress(total, total);
    }
    check_image(layout, model, &image)?;
    Ok(image)
}

/// The image's shape: one of the lengths this model's radio produces. Says
/// nothing about which unit it came from.
pub(crate) fn check_image(layout: &Layout, model: &str, image: &[u8]) -> Result<(), String> {
    if layout.accepts_len(image.len()) {
        return Ok(());
    }
    let fits: Vec<&str> = ALL
        .iter()
        .filter(|(_, l)| l.accepts_len(image.len()))
        .map(|(name, _)| *name)
        .collect();
    let want = match layout.us_len {
        Some(us) => format!("{} or {us} (US)", layout.image_len),
        None => layout.image_len.to_string(),
    };
    Err(if fits.is_empty() {
        format!("{} bytes is not an {model} clone image ({want} bytes).", image.len())
    } else {
        format!(
            "{} bytes is an {} clone image, not an {model}'s ({want} bytes).",
            image.len(),
            fits.join(" or ")
        )
    })
}

/// Send `image` to a radio waiting in RCV. The operator presses the receive
/// key **before** this is called.
pub(crate) fn write_clone(
    p: &mut dyn SerialPort,
    layout: &Layout,
    model: &str,
    image: &[u8],
    patience: Patience,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<(), String> {
    check_image(layout, model, image)?;
    let blocks = layout.blocks(layout.is_us(image));
    let total = blocks.len();
    let _ = p.clear(serialport::ClearBuffer::Input);
    let mut at = 0;
    for (n, &len) in blocks.iter().enumerate() {
        let data = &image[at..at + len];
        let mut frame = Vec::with_capacity(len + 2);
        frame.push(n as u8);
        frame.extend_from_slice(data);
        frame.push(sum8(data));
        // CHIRP pauses 10 ms before each block.
        if !cfg!(test) {
            std::thread::sleep(Duration::from_millis(10));
        }
        p.write_all(&frame).map_err(|e| format!("serial write failed: {e}"))?;
        let reply = read_n(p, 1, patience.block)?;
        match reply.first() {
            Some(&ACK) => {}
            None if n == 0 => {
                return Err(format!(
                    "The radio did not answer. {CLONE_MODE_STEP}, {RCV_STEP}, and only then start \
                     the write. Nothing was written."
                ))
            }
            None => {
                return Err(format!(
                    "The radio stopped answering at block {n} of {total}. Its memory is now \
                     partly written."
                ))
            }
            Some(b) => {
                return Err(format!(
                    "The radio refused block {n} of {total} (replied {b:02X}). Its memory may now \
                     be partly written."
                ))
            }
        }
        at += len;
        progress(n + 1, total);
    }
    Ok(())
}

/// Identify over CAT, not clone: with the radio switched on normally, send the
/// read-only "read frequency and mode" command (`00 00 00 00 03`, the FT-817
/// manual's CAT table) at each of the three CAT rates and report what answers.
/// It reads no memory and cannot tell the three models apart — the clone's
/// block lengths are what does that.
pub(crate) fn cat_identify(port: &str) -> Result<(u32, [u8; 5]), String> {
    for baud in [4800, 9600, 38400] {
        let mut p = serialport::new(port, baud)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::Two)
            .flow_control(serialport::FlowControl::None)
            .timeout(Duration::from_millis(100))
            .open()
            .map_err(|e| format!("could not open {port}: {e}"))?;
        let _ = p.write_request_to_send(false);
        let _ = p.write_data_terminal_ready(false);
        let _ = p.clear(serialport::ClearBuffer::All);
        p.write_all(&[0, 0, 0, 0, 0x03]).map_err(|e| format!("serial write failed: {e}"))?;
        let r = read_n(&mut *p, 5, Duration::from_millis(600))?;
        if let Ok(reply) = <[u8; 5]>::try_from(r.as_slice()) {
            return Ok((baud, reply));
        }
    }
    Err("No answer over CAT at 4800, 9600 or 38400. Switch the radio on normally (not in clone \
         mode) and check the cable is in the ACC jack."
        .to_string())
}

/// `01 42 35 65 01` → "14.23565 MHz USB". The mode byte is the FT-817 CAT
/// table's.
pub(crate) fn cat_reply_text(r: &[u8; 5]) -> String {
    let digits: String = r[..4].iter().map(|b| format!("{b:02X}")).collect();
    let mhz = digits.parse::<u64>().map(|v| v as f64 / 100_000.0).unwrap_or(0.0);
    let mode = match r[4] {
        0x00 => "LSB",
        0x01 => "USB",
        0x02 => "CW",
        0x03 => "CWR",
        0x04 => "AM",
        0x06 => "WFM",
        0x08 => "FM",
        0x0A => "DIG",
        0x0C => "PKT",
        _ => "?",
    };
    format!("{mhz:.5} MHz {mode}")
}
