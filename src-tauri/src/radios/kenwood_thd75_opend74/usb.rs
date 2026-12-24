//! Programming the TH-D75 over its own USB-C port, with no card.
//!
//! The clone protocol of CHIRP's `thd74.py`, which covers the D75: `ID` and
//! `0M PROGRAM` as text at 9600, then 256-byte blocks. OpenD74 leaves the
//! radio's handler for it in place (`research/dv_data_arm.md` there). The first
//! [`RADIO_BODY_LEN`] bytes of the image are the body of the `.d75` the radio
//! saves for itself, so the card writer's encoder is used on it unchanged.
//!
//! One session does it all — read everything, save it, write the blocks that
//! changed, read those back — because leaving program mode costs a reconnect.
//!
//! Measured on one radio (OpenD74 on V1.03, 2026-12-22): 12 whole reads in a row,
//! then 15 programs in a row, each verified and the last also compared by a
//! separate program. Earlier versions of this file locked the radio up now and
//! then; what changed is noted at [`write_block`], [`session`] and [`connect`],
//! and which of it mattered most is not known. The radio rewrites a few bytes of its own outside the
//! memories afterwards, so only the blocks written are ever compared.

use std::path::Path;
use std::time::{Duration, Instant};

use serialport::{ClearBuffer, SerialPort};

use crate::commands::export::{expanded_name, memory_fit, ChannelFit, ExpandedChannel};
use crate::error::MapErrString;
use crate::radios::driver::{
    with_restore_hint, CodeplugPayload, CodeplugPreview, CodeplugProgrammer, DecodedChannelSample,
    ExportRequest, ImageReader, ImageRestorer, ProgramReport, RadioIdentity, SkippedChannel,
};
use crate::radios::kenwood_thd75::{d75::RADIO_BODY_LEN, memory};

use super::KenwoodThd75OpenD74;

pub(super) const BLOCK_LEN: usize = 256;
/// The whole clone image; past [`RADIO_BODY_LEN`] it is not in a `.d75` save.
pub(super) const IMAGE_LEN: usize = 0x7A300;
/// Flags, records and names: all that programming a codeplug may change.
pub(super) const MEMORY_BLOCKS: std::ops::Range<usize> = 0x20..0x150;
/// What a restore puts back: what the radio's own Load Setting does. The rest
/// is the startup pictures: `picture.rs` writes one, and the switch that shows it is
/// in the body, so a restore turns it on or off but does not put the pixels back.
const BODY_BLOCKS: std::ops::Range<usize> = 0..RADIO_BODY_LEN / BLOCK_LEN;

const BAUD_CLONE: u32 = 57600;
const ENTER_TIMEOUT: Duration = Duration::from_secs(6);
const QUIET: Duration = Duration::from_millis(600);
const STRAY_TIMEOUT: Duration = Duration::from_millis(250);
const SETTLE: Duration = Duration::from_millis(1000);
const BLOCK_TIMEOUT: Duration = Duration::from_secs(6);
const RESTART_TIMEOUT: Duration = Duration::from_secs(10);
const ACK: u8 = 0x06;
/// OpenD74's DMR ID, `{id, !id}` little-endian, in a gap of the settings page.
const DMR_ID_AT: usize = 0x10F0;

const RESTORE_HOW: &str = "Put it back with \"Restore backup…\" in this dialog.";

// ============================================================
// Protocol
// ============================================================

/// A reply that stopped short is an error that says how much of it came.
fn read_exact(p: &mut dyn SerialPort, buf: &mut [u8]) -> Result<(), String> {
    let mut got = 0;
    while got < buf.len() {
        match p.read(&mut buf[got..]) {
            Ok(n) if n > 0 => got += n,
            _ => {
                return Err(format!(
                    "the radio stopped answering ({got} of {} bytes came). If its screen shows a \
                     communication error, switch it off and on",
                    buf.len()
                ));
            }
        }
    }
    Ok(())
}

/// Discard whatever is waiting, until the line has been quiet for one timeout.
fn drain(p: &mut dyn SerialPort) {
    let until = Instant::now() + Duration::from_secs(3);
    let mut b = [0u8; 64];
    while Instant::now() < until && matches!(p.read(&mut b), Ok(n) if n > 0) {}
}

/// One text command and its reply, without the closing carriage return.
fn command(p: &mut dyn SerialPort, cmd: &str) -> Result<String, String> {
    p.write_all(format!("{cmd}\r").as_bytes()).estr()?;
    p.flush().estr()?;
    let mut out = Vec::new();
    let mut b = [0u8; 1];
    while out.len() < 64 && matches!(p.read(&mut b), Ok(1)) && b[0] != b'\r' {
        out.push(b[0]);
    }
    Ok(String::from_utf8_lossy(&out).trim().to_string())
}

/// The bare returns clear a half-typed command. The radio answers each with `?`,
/// and just after a restart it can do so half a second late, so an answer that is
/// not an `ID` or `FV` one is taken for one of those: wait for quiet, ask again.
pub(super) fn identify(p: &mut dyn SerialPort) -> Result<RadioIdentity, String> {
    let _ = p.write_data_terminal_ready(true);
    let _ = p.clear(ClearBuffer::Input);
    p.write_all(b"\r\r").estr()?;
    let mut ask = |cmd: &str| -> Result<String, String> {
        let mut reply = String::new();
        for _ in 0..3 {
            let usual = p.timeout();
            p.set_timeout(QUIET).estr()?;
            drain(p);
            p.set_timeout(usual).estr()?;
            reply = command(p, cmd)?;
            if reply.is_empty() || reply.starts_with(&format!("{cmd} ")) {
                break;
            }
        }
        Ok(reply)
    };
    let reply = ask("ID")?;
    if reply.is_empty() {
        return Err("No answer on this port. Check that the radio is on and that menu 980 (USB \
                    Function) is set to COM, not Mass Storage."
            .into());
    }
    if reply != "ID TH-D75" {
        return Err(format!("The radio on this port is not a TH-D75 (it answered {reply:?})."));
    }
    let firmware = ask("FV")?;
    if !firmware.starts_with("FV ") {
        return Err(format!("The TH-D75 did not give its firmware version (it answered {firmware:?})."));
    }
    let token = format!("TH-D75 {firmware}").trim().to_string();
    Ok(RadioIdentity {
        matched: "TH-D75".into(),
        ident_hex: token.bytes().map(|b| format!("{b:02x}")).collect(),
        ident_ascii: Some(token),
    })
}

fn header(cmd: u8, block: usize) -> [u8; 5] {
    let [hi, lo] = (block as u16).to_be_bytes();
    [cmd, hi, lo, 0, 0]
}

fn read_block(p: &mut dyn SerialPort, block: usize) -> Result<[u8; BLOCK_LEN], String> {
    p.write_all(&header(b'R', block)).estr()?;
    let mut head = [0u8; 5];
    read_exact(p, &mut head)?;
    if head != header(b'W', block) {
        return Err(format!("the radio answered block {block:#x} with {head:02x?}"));
    }
    let mut data = [0u8; BLOCK_LEN];
    read_exact(p, &mut data)?;
    p.write_all(&[ACK]).estr()?;
    let mut ack = [0u8; 1];
    read_exact(p, &mut ack)?;
    if ack[0] != ACK {
        return Err(format!("no acknowledgement after block {block:#x}"));
    }
    Ok(data)
}

/// Header and data go out in ONE write, as CHIRP sends them. Sent as two they are
/// two USB transfers, and a radio being programmed that way stopped answering
/// part way through (2026-12-22).
fn write_block(p: &mut dyn SerialPort, block: usize, data: &[u8]) -> Result<(), String> {
    let mut frame = header(b'W', block).to_vec();
    frame.extend_from_slice(data);
    p.write_all(&frame).estr()?;
    p.flush().estr()?;
    let mut ack = [0u8; 1];
    read_exact(p, &mut ack)?;
    if ack[0] != ACK {
        return Err(format!("the radio refused block {block:#x} (it answered {:#04x})", ack[0]));
    }
    Ok(())
}

/// Identify, run `body` in program mode, and leave it whatever happened: a radio
/// left in program mode sits on that screen until it is switched off.
pub(super) fn session<T>(
    p: &mut dyn SerialPort,
    body: impl FnOnce(&mut dyn SerialPort, RadioIdentity) -> Result<T, String>,
) -> Result<T, String> {
    let ident = identify(p)?;
    // The reply takes 0.7 s. Wait far longer: a session given up on here left the
    // radio on "An error occurred during communication", silent until it was
    // switched off and on (2026-12-22).
    let usual = p.timeout();
    p.set_timeout(ENTER_TIMEOUT).estr()?;
    let reply = command(p, "0M PROGRAM");
    p.set_timeout(usual).estr()?;
    let reply = reply?;
    if reply != "0M" {
        // It may be in program mode all the same, so take it out.
        let _ = p.set_baud_rate(BAUD_CLONE);
        let _ = p.write_all(b"E").and_then(|()| p.flush());
        return Err(format!(
            "The radio did not enter program mode (it answered {reply:?}), and nothing was read or \
             written. If its screen shows a communication error, switch it off and on, then try \
             again."
        ));
    }
    let result = p.set_baud_rate(BAUD_CLONE).estr().and_then(|()| {
        // CHIRP drops one byte here, waiting a quarter of a second for it. It is
        // part of no frame and has never come.
        p.set_timeout(STRAY_TIMEOUT).estr()?;
        let _ = p.read(&mut [0u8; 1]);
        p.set_timeout(BLOCK_TIMEOUT).estr()?;
        body(&mut *p, ident)
    });
    let ended = p.write_all(b"E").and_then(|()| p.flush());
    // It restarts now, and is still on USB for up to half a second. A session
    // opened in that window would have the port taken from under it.
    std::thread::sleep(SETTLE);
    let value = result?;
    ended.map_err(|e| format!("the radio did not take the end of the session: {e}"))?;
    Ok(value)
}

pub(super) fn read_image(p: &mut dyn SerialPort) -> Result<Vec<u8>, String> {
    let mut image = Vec::with_capacity(IMAGE_LEN);
    for block in 0..IMAGE_LEN / BLOCK_LEN {
        let data = read_block(p, block).map_err(|e| format!("reading block {block:#x}: {e}"))?;
        image.extend_from_slice(&data);
    }
    Ok(image)
}

fn block_of(image: &[u8], block: usize) -> &[u8] {
    &image[block * BLOCK_LEN..][..BLOCK_LEN]
}

/// Write every block of `image` that differs from `base`, then read those back.
/// Returns the blocks written and the ones that did not come back as sent.
/// Refuses before the first byte if anything outside `allowed` would change.
pub(super) fn write_changes(
    p: &mut dyn SerialPort,
    base: &[u8],
    image: &[u8],
    allowed: std::ops::Range<usize>,
) -> Result<(Vec<usize>, Vec<usize>), String> {
    let changed: Vec<usize> = (0..IMAGE_LEN / BLOCK_LEN)
        .filter(|&b| block_of(base, b) != block_of(image, b))
        .collect();
    if let Some(b) = changed.iter().find(|b| !allowed.contains(b)) {
        return Err(format!("refusing to write block {b:#x}, which is not this driver's to change"));
    }
    for (n, &b) in changed.iter().enumerate() {
        write_block(p, b, block_of(image, b)).map_err(|e| {
            format!("writing block {b:#x}, number {} of {}: {e}", n + 1, changed.len())
        })?;
    }
    let mut bad = Vec::new();
    for &b in &changed {
        if read_block(p, b)?[..] != *block_of(image, b) {
            bad.push(b);
        }
    }
    Ok((changed, bad))
}

// ============================================================
// Codeplug
// ============================================================

/// The rows this radio can take, and the ones it cannot with the reason.
fn fitting<'a>(payload: &CodeplugPayload<'a>) -> (Vec<&'a ExpandedChannel>, Vec<SkippedChannel>) {
    let mut rows = Vec::new();
    let mut skipped = Vec::new();
    for ec in payload.channels {
        match memory_fit(ec, payload.model) {
            ChannelFit::Excluded(reason) => {
                skipped.push(SkippedChannel { name: expanded_name(ec, payload.model), reason });
            }
            _ => rows.push(ec),
        }
    }
    (rows, skipped)
}

/// Patch the codeplug into `image`. Returns the memories written and the notes.
fn apply(
    image: &mut [u8],
    payload: &CodeplugPayload,
    rows: &[&ExpandedChannel],
) -> Result<(usize, Vec<String>), String> {
    let req = ExportRequest {
        channels: rows,
        groups: payload.groups,
        model: payload.model,
        profile_settings: None,
        memory_group: &[],
    };
    super::write(&mut image[..RADIO_BODY_LEN], &req)
}

fn has_dmr_id(image: &[u8]) -> bool {
    let word = |at: usize| u32::from_le_bytes(image[at..at + 4].try_into().expect("4 bytes"));
    let id = word(DMR_ID_AT);
    id != 0 && word(DMR_ID_AT + 4) == !id
}

/// [`CodeplugProgrammer::program`] on an open port.
fn program_on(
    p: &mut dyn SerialPort,
    payload: &CodeplugPayload,
    backup: &Path,
    expected: &Path,
) -> Result<ProgramReport, String> {
    let (rows, skipped) = fitting(payload);
    if rows.is_empty() {
        return Err("Nothing in this codeplug can go to this radio, so it was not touched.".into());
    }
    session(p, |p, _| {
        let base = read_image(p)?;
        // Stock firmware answers `ID` and `FV` the same way. The DMR ID is the one
        // thing in the image that only OpenD74 puts there, so without it these
        // memories are not written: a stock radio would call `TG91` over D-STAR.
        if rows.iter().any(|ec| super::needs_opend74(ec)) && !has_dmr_id(&base) {
            return Err("This radio has no DMR ID in OpenD74's menu 993, and this codeplug has \
                        channels that only work on OpenD74 (DMR, Fusion, NXDN or P25). Set the DMR \
                        ID and program again. If the radio has no menu 993 it is running Kenwood's \
                        own firmware: use the Kenwood TH-D75 model instead. Nothing was written."
                .into());
        }
        let mut image = base.clone();
        let (written, notes) = apply(&mut image, payload, &rows)?;
        for (path, bytes) in [(backup, &base), (expected, &image)] {
            std::fs::write(path, bytes)
                .map_err(|e| format!("could not write {}: {e}", path.display()))?;
        }
        let (blocks, bad) = write_changes(p, &base, &image, MEMORY_BLOCKS)
            .map_err(|e| with_restore_hint(e, backup, RESTORE_HOW))?;

        let mut warnings = Vec::new();
        if !notes.is_empty() {
            warnings.push(format!("Not written: {}.", notes.join("; ")));
        }
        Ok(ProgramReport {
            channels_written: written,
            slots_cleared: memory::used_slots(&base).saturating_sub(written),
            zones_written: 0,
            zones_cleared: 0,
            scan_lists_written: 0,
            scan_lists_cleared: 0,
            contacts_written: 0,
            contacts_cleared: 0,
            windows_written: blocks.iter().map(|b| format!("{:#07X}", b * BLOCK_LEN)).collect(),
            backup_path: backup.to_string_lossy().into_owned(),
            expected_path: expected.to_string_lossy().into_owned(),
            warnings,
            note: if bad.is_empty() {
                "Your channel lists are the radio's memory groups. With both bands on screen, use \
                 DMR, Fusion, NXDN and P25 memories on band B: OpenD74 keeps band A to analog and \
                 D-STAR."
                    .into()
            } else {
                format!(
                    "Written, but {} of {} blocks read back differently. Keep the backup; restore \
                     it if the radio misbehaves.",
                    bad.len(),
                    blocks.len()
                )
            },
            verified: Some(bad.is_empty()),
            channels: memory::decode_sample(&image),
            skipped,
        })
    })
}

/// [`ImageRestorer::restore_image`] on an open port.
fn restore_on(p: &mut dyn SerialPort, image: &[u8]) -> Result<(), String> {
    session(p, |p, _| {
        let base = read_image(p)?;
        let mut target = base.clone();
        target[..RADIO_BODY_LEN].copy_from_slice(&image[..RADIO_BODY_LEN]);
        let (blocks, bad) = write_changes(p, &base, &target, BODY_BLOCKS)?;
        if !bad.is_empty() {
            return Err(format!(
                "The backup was written, but {} of {} blocks read back differently. Try the \
                 restore again.",
                bad.len(),
                blocks.len()
            ));
        }
        Ok(())
    })
}

/// Open the port and wait for the radio to answer on it, with the D72's port
/// settings (CHIRP asks for hardware flow control on a Mac for both radios).
///
/// The wait is for the radio's own restart: 4 seconds after a session ends it is
/// back on USB as a new device (measured four times), so a program straight after
/// a download would otherwise find no port.
pub(super) fn connect(port: &str) -> Result<(Box<dyn SerialPort>, RadioIdentity), String> {
    let until = Instant::now() + RESTART_TIMEOUT;
    loop {
        let tried = crate::radios::kenwood_thd72::protocol::open_port(port)
            .and_then(|mut p| identify(&mut *p).map(|ident| (p, ident)));
        match tried {
            Err(e) if Instant::now() < until && !e.contains("is not a TH-D75") => {
                std::thread::sleep(Duration::from_millis(500));
            }
            done => return done,
        }
    }
}

impl ImageReader for KenwoodThd75OpenD74 {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        session(&mut *connect(port)?.0, |p, ident| Ok((ident, read_image(p)?)))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        memory::decode_sample(image)
    }
}

impl CodeplugProgrammer for KenwoodThd75OpenD74 {
    fn preview(&self, payload: &CodeplugPayload) -> Result<CodeplugPreview, String> {
        let (rows, skipped) = fitting(payload);
        let (channels, warnings) = if rows.is_empty() {
            (0, Vec::new())
        } else {
            apply(&mut vec![0xFF; RADIO_BODY_LEN], payload, &rows)?
        };
        Ok(CodeplugPreview {
            radio: payload.model.display_name.clone(),
            channels,
            zones: 0,
            scan_lists: 0,
            contacts: 0,
            zone_names: Vec::new(),
            scan_list_names: Vec::new(),
            skipped,
            warnings,
        })
    }

    fn program(
        &self,
        port: &str,
        payload: &CodeplugPayload,
        backup_dir: &Path,
    ) -> Result<ProgramReport, String> {
        std::fs::create_dir_all(backup_dir).estr()?;
        let stem = format!(
            "kenwood_thd75_opend74-{}",
            chrono::Local::now().format("%Y%m%d-%H%M%S")
        );
        program_on(
            &mut *connect(port)?.0,
            payload,
            &backup_dir.join(format!("{stem}.img")),
            &backup_dir.join(format!("{stem}.expected.img")),
        )
    }
}

impl ImageRestorer for KenwoodThd75OpenD74 {
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        if image.len() != IMAGE_LEN {
            return Err(format!(
                "This is not a TH-D75 USB backup: those are {IMAGE_LEN} bytes and this is {}.",
                image.len()
            ));
        }
        // Byte 3 of a memory's flag is FF whether or not it is in use. Only the 1000
        // memories: the weather channels behind them carry C0.
        if !(0..1000).all(|k| image[MEMORY_BLOCKS.start * BLOCK_LEN + k * 4 + 3] == 0xFF) {
            return Err("This file is the right size for a TH-D75 USB backup but does not hold \
                        its memories."
                .into());
        }
        Ok(())
    }

    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        self.check_restore_image(image)?;
        restore_on(&mut *connect(port)?.0, image)
    }

    fn restore_len(&self, _image: &[u8]) -> usize {
        RADIO_BODY_LEN
    }
}

#[cfg(test)]
#[path = "usb_tests.rs"]
pub(super) mod tests;
