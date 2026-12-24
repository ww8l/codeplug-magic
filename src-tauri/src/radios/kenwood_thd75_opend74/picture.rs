//! The picture the TH-D75 shows while it starts, under the Power-on Message.
//!
//! The radio has two built-in ones and two slots for the owner's, past the end of
//! what a `.d75` holds. Found by reading the V1.03 firmware (the chooser is at
//! `c0056808`, the drawing at `c007be44`):
//!
//! | GPS Operating Mode | slot | switched on by |
//! |---|---|---|
//! | Normal | `0x50000` | `0x11` = 1 |
//! | GPS Receiver | `0x65180` | `0x12` = 1 |
//!
//! A slot is copied to the screen buffer as it is: 240 x 180, RGB565 little-endian,
//! top row first, no header. Only the first slot is written here. The slots are the
//! stock firmware's own, and OpenD74 does not touch them.

use std::path::Path;

use serialport::SerialPort;

use crate::error::MapErrString;
use crate::radios::driver::{RadioIdentity, StartupPictureWriter};

use super::usb::{connect, read_image, session, write_changes, BLOCK_LEN};
use super::KenwoodThd75OpenD74;

const WIDTH: u32 = 240;
const HEIGHT: u32 = 180;
const PICTURE_LEN: usize = (WIDTH * HEIGHT * 2) as usize;
const PICTURE_AT: usize = 0x50000;
/// The last block also holds the start of the other slot, which is sent back as read.
const PICTURE_BLOCKS: std::ops::Range<usize> =
    PICTURE_AT / BLOCK_LEN..(PICTURE_AT + PICTURE_LEN).div_ceil(BLOCK_LEN);
const SWITCH_AT: usize = 0x11;

/// A PNG file as the radio's pixels, or what is wrong with it. Never scaled or
/// cropped: the operator should see the picture they drew.
fn encode(file: &[u8]) -> Result<Vec<u8>, String> {
    let unreadable = |e: png::DecodingError| format!("This is not a PNG picture the app can read: {e}.");
    let mut decoder = png::Decoder::new(std::io::Cursor::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(unreadable)?;
    let (w, h) = (reader.info().width, reader.info().height);
    if (w, h) != (WIDTH, HEIGHT) {
        return Err(format!(
            "The startup picture must be exactly {WIDTH} x {HEIGHT} pixels, and this one is {w} x {h}."
        ));
    }
    let mut buf = vec![0; reader.output_buffer_size().ok_or("This picture is too large.")?];
    let frame = reader.next_frame(&mut buf).map_err(unreadable)?;
    let samples = frame.color_type.samples();
    let mut out = Vec::with_capacity(PICTURE_LEN);
    for px in buf[..frame.buffer_size()].chunks_exact(samples) {
        let (rgb, alpha) = match *px {
            [v] => ([v; 3], 255),
            [v, a] => ([v; 3], a),
            [r, g, b] => ([r, g, b], 255),
            [r, g, b, a] => ([r, g, b], a),
            _ => return Err("This PNG has a color format the app does not know.".into()),
        };
        if alpha != 255 {
            return Err("This picture has transparent parts, which the radio cannot show. Save it \
                        without transparency."
                .into());
        }
        let level = |v: u8, max: u16| (u16::from(v) * max + 127) / 255;
        let pixel = level(rgb[0], 31) << 11 | level(rgb[1], 63) << 5 | level(rgb[2], 31);
        out.extend_from_slice(&pixel.to_le_bytes());
    }
    if out.len() != PICTURE_LEN {
        return Err("This PNG ended before the whole picture was read.".into());
    }
    Ok(out)
}

/// The addresses come from V1.03 and nothing in the image says whether they hold on
/// another version, so only that one is written.
fn has_slot(ident: &RadioIdentity) -> bool {
    ident
        .ident_ascii
        .as_deref()
        .and_then(|id| id.strip_prefix("TH-D75 FV 1.03"))
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()))
}

/// The picture with its switch off, and the switch on only once it has read back
/// right: a write that fails half way must not show half a picture, and a radio that
/// already has one of the owner's starts with the switch on.
fn write_on(p: &mut dyn SerialPort, pixels: &[u8], backup: &Path) -> Result<(), String> {
    session(p, |p, ident| {
        if !has_slot(&ident) {
            return Err(format!(
                "The startup picture can only be sent to firmware 1.03, and this radio answered \
                 {:?}. Nothing was written.",
                ident.ident_ascii.as_deref().unwrap_or_default()
            ));
        }
        let base = read_image(p)?;
        std::fs::write(backup, &base)
            .map_err(|e| format!("could not write {}: {e}", backup.display()))?;

        let mut off = base.clone();
        off[SWITCH_AT] = 0;
        let mut pictured = off.clone();
        pictured[PICTURE_AT..][..PICTURE_LEN].copy_from_slice(pixels);
        let mut switched = pictured.clone();
        switched[SWITCH_AT] = 1;

        for (from, to, allowed) in [
            (&base, &off, 0..1),
            (&off, &pictured, PICTURE_BLOCKS),
            (&pictured, &switched, 0..1),
        ] {
            let (blocks, bad) = write_changes(p, from, to, allowed)
                .map_err(|e| format!("{e}. Send the picture again; the channels were not touched"))?;
            if !bad.is_empty() {
                return Err(format!(
                    "{} of {} blocks of the startup picture read back differently. Send it again; \
                     the channels were not touched.",
                    bad.len(),
                    blocks.len()
                ));
            }
        }
        Ok(())
    })
}

/// Put a backup's picture back, for a restore: the body it writes holds the switch
/// but not the pixels. `base` is the radio as it was read.
pub(super) fn restore_slot(
    p: &mut dyn SerialPort,
    ident: &RadioIdentity,
    base: &[u8],
    image: &[u8],
) -> Result<(), String> {
    // Nothing here writes a picture to such a radio, so there is none to undo.
    if !has_slot(ident) {
        return Ok(());
    }
    let slot = PICTURE_AT..PICTURE_AT + PICTURE_LEN;
    let mut target = base.to_vec();
    target[slot.clone()].copy_from_slice(&image[slot]);
    let failed = |e: String| {
        format!("The channels and settings were restored, but the startup picture was not: {e}. Try the restore again.")
    };
    let (blocks, bad) = write_changes(p, base, &target, PICTURE_BLOCKS).map_err(failed)?;
    if !bad.is_empty() {
        return Err(failed(format!("{} of {} blocks read back differently", bad.len(), blocks.len())));
    }
    Ok(())
}

impl StartupPictureWriter for KenwoodThd75OpenD74 {
    fn check_picture(&self, file: &[u8]) -> Result<(), String> {
        encode(file).map(|_| ())
    }

    fn write_picture(&self, port: &str, file: &[u8], backup: &Path) -> Result<(), String> {
        let pixels = encode(file)?;
        if let Some(dir) = backup.parent() {
            std::fs::create_dir_all(dir).estr()?;
        }
        write_on(&mut *connect(port)?.0, &pixels, backup)
    }
}

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;
