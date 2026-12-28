//! BTECH UV-25X2 (`driver_key = "btech_uv25x2"`), and nine more mobiles on the
//! same clone session — Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/btech.py` (GPLv2-or-later, by Pavel
//! Milanes, Jim Unroe and the CHIRP contributors; CHIRP 7dd6b67), then checked
//! against BTECH's, QYT's and Juentai's own programmers. Nobody here owns one of
//! these radios: every model ships Experimental and the app warns before every
//! write. See `docs/radios/btech-uv25x2-family.md`.
//!
//! The models: BTECH UV-25X2, UV-25X4 and UV-50X2, each in two generations; QYT
//! KT7900D, KT8900D and KT8900; WACCOM MINI-8900. They share the session, the
//! memory records and the DTMF area. The color-screen radios ([`Layout::Color`])
//! show four channels, hold 8-character names and number their menus one way; the
//! mono ones ([`Layout::Mono`]) show two, hold 6 and number them another.
//!
//! ## The clone session (`btech._do_ident` / `_download` / `_upload`)
//!
//! 9600 8N1. An 8-byte magic, answered with 50 bytes: `06`, 48 bytes of
//! description, `55`. The description carries a six-character fingerprint, the
//! only thing that tells these radios apart (four magics cover all ten), and a
//! radio whose fingerprint CHIRP does not list for the chosen model is refused.
//! Read: `06 S hi lo len`, answered `06` (sometimes `05`), `X hi lo len` and the
//! data; `06` ends the read. Write: `06 X hi lo 10` and 16 bytes, answered `06`,
//! sometimes after one stray byte. No checksum. One session per opening of the
//! port: see [`Open`].
//!
//! Recordings of the makers' programmers talking to real radios, attached to
//! CHIRP's issues 2673 and 4269, show the same frames, and that a radio takes
//! single 16-byte blocks in any order. So a write here sends only the blocks
//! that changed, where CHIRP sends all of 0x0000-0x3100.
//!
//! ⚠ Never written: anything from 0x3100 up, where the band limits and the
//! fingerprint are. [`write_blocks`] refuses those addresses.
//!
//! The image is the radio's address space 0x0000-0x4000, CHIRP's `.img` body.

pub(crate) mod settings;
pub(crate) mod settings_table;

#[cfg(test)]
mod fake_tests;
#[cfg(test)]
mod oracle;
#[cfg(all(test, unix))]
mod pty_tests;

use std::time::Duration;

use serialport::{ClearBuffer, SerialPort};

use crate::commands::export::{self, SlotChannel};
use crate::error::MapErrString;
use crate::models::{Channel, RadioModel};
use crate::radios::baofeng_uv17pro::backup_name;
use crate::radios::baofeng_uv5r::{
    chirp_metadata_model, decode_tone_summary, encode_tones, freq_to_lbcd, lbcd_to_u32,
    CHIRP_METADATA_MAGIC,
};
use crate::radios::driver::{
    CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest, ImageProgrammer, ImageReader,
    ImageRestorer, RadioDriver, RadioIdentity,
};

const BAUD: u32 = 9600;
/// CHIRP `STIMEOUT`.
const TIMEOUT: Duration = Duration::from_millis(1500);
const ACK: u8 = 0x06;
/// CHIRP's pause after a good identify, "for the radio to catch up".
const IDENT_PAUSE: Duration = Duration::from_millis(100);
/// Between closing the port and opening it for the next session.
const SETTLE: Duration = Duration::from_millis(1500);
/// Between identify attempts.
const RETRY_PAUSE: Duration = Duration::from_millis(1000);
/// Identify attempts, about 15 s of them: these radios can restart when the
/// port opens or a session ends, and answer nothing until they are up.
const IDENT_TRIES: usize = 6;

/// The identify reply: `06`, 48 bytes, `55`.
const IDENT_REPLY: usize = 50;
/// Radio memory, and CHIRP's `.img` body.
pub(crate) const IMAGE_LEN: usize = 0x4000;
/// CHIRP `UPLOAD_MEM_SIZE`: nothing from here up is ever written.
pub(crate) const WRITE_END: usize = 0x3100;
/// CHIRP `TX_BLOCK_SIZE`.
const WRITE_BLOCK: usize = 0x10;
/// Where the image keeps the fingerprint.
pub(crate) const FINGERPRINT_AT: usize = 0x3F70;

pub(crate) const CHANNEL_COUNT: usize = 200;
const ENTRY_LEN: usize = 16;
const NAME_BASE: usize = 0x1000;

/// Which of the two maps a radio has: names, displays, settings menus.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Layout {
    Color,
    Mono,
}

impl Layout {
    const fn name_len(self) -> usize {
        match self {
            Layout::Color => 8,
            Layout::Mono => 6,
        }
    }
}

/// One model.
pub(crate) struct Variant {
    /// `driver_key`, which is also the folder name.
    pub key: &'static str,
    /// What the app and the README call it.
    pub display_name: &'static str,
    /// Short model name for messages.
    pub short: &'static str,
    pub layout: Layout,
    /// CHIRP `_magic`.
    pub magic: &'static [u8; 8],
    /// CHIRP `_fileid`. A radio or file with another is not this model.
    pub fingerprints: &'static [&'static str],
    /// CHIRP `_block_size`: how much one read asks for.
    pub read_block: usize,
    /// What a VFO may be set to, in MHz: the limits the radio's own memory
    /// states, whole MHz with the upper one included.
    pub bands: &'static [(f64, f64)],
    /// The model names CHIRP writes in an `.img`'s metadata for this radio.
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`uv25x2-prewrite-….img`).
    pub file_prefix: &'static str,
    /// [`RadioDriver::hardware_verified`].
    pub hardware_verified: bool,
}

/// CHIRP `MSTRING_UV25X2`, the UV-50X2's too.
pub(crate) const MAGIC_UV25X2: &[u8; 8] = b"\x55\x20\x16\x12\x28\xFF\xDC\x02";
/// CHIRP `MSTRING_UV25X4`.
pub(crate) const MAGIC_UV25X4: &[u8; 8] = b"\x55\x20\x16\x11\x18\xFF\xDC\x02";
/// CHIRP `MSTRING_KT8900D`, the KT7900D's too.
pub(crate) const MAGIC_KT8900D: &[u8; 8] = b"\x55\x20\x16\x08\x01\xFF\xDC\x02";
/// CHIRP `MSTRING_KT8900`.
pub(crate) const MAGIC_KT8900: &[u8; 8] = b"\x55\x20\x15\x09\x16\x45\x4D\x02";
/// CHIRP `MSTRING_MINI8900`.
pub(crate) const MAGIC_MINI8900: &[u8; 8] = b"\x55\xA5\xB5\x45\x55\x45\x4D\x02";

pub(crate) const BANDS_BTECH_2: &[(f64, f64)] = &[(130.0, 180.0), (400.0, 521.0)];
pub(crate) const BANDS_BTECH_4: &[(f64, f64)] =
    &[(130.0, 180.0), (200.0, 271.0), (350.0, 391.0), (400.0, 521.0)];
pub(crate) const BANDS_QYT_2: &[(f64, f64)] = &[(136.0, 175.0), (400.0, 481.0)];
pub(crate) const BANDS_QYT_4: &[(f64, f64)] =
    &[(136.0, 175.0), (200.0, 271.0), (350.0, 391.0), (400.0, 481.0)];

/// The first-generation BTECH UV-25X2.
pub(crate) static VARIANT: Variant = Variant {
    key: "btech_uv25x2",
    display_name: "BTECH UV-25X2",
    short: "UV-25X2",
    layout: Layout::Color,
    magic: MAGIC_UV25X2,
    fingerprints: &["UC2012"],
    read_block: 0x40,
    bands: BANDS_BTECH_2,
    chirp_models: &["UV-25X2"],
    file_prefix: "uv25x2",
    hardware_verified: false,
};

/// Registry entry (see `radios/registry.rs`).
pub(crate) static DRIVER: BtechUv25x2 = BtechUv25x2(&VARIANT);

/// Every family member. A radio that answers as another one is named in the
/// refusal, and a restore refuses another one's backup.
pub(crate) fn family() -> [&'static Variant; 10] {
    use crate::radios::*;
    [
        &VARIANT,
        &btech_uv25x2g2::VARIANT,
        &btech_uv25x4::VARIANT,
        &btech_uv25x4g2::VARIANT,
        &btech_uv50x2::VARIANT,
        &btech_uv50x2g2::VARIANT,
        &qyt_kt7900d::VARIANT,
        &qyt_kt8900d::VARIANT,
        &qyt_kt8900::VARIANT,
        &waccom_mini8900::VARIANT,
    ]
}

/// The driver: a [`Variant`] and the shared session code.
pub(crate) struct BtechUv25x2(pub &'static Variant);

impl RadioDriver for BtechUv25x2 {
    fn key(&self) -> &'static str {
        self.0.key
    }

    fn display_name(&self) -> &'static str {
        self.0.display_name
    }

    fn hardware_verified(&self) -> bool {
        self.0.hardware_verified
    }

    fn baud(&self) -> u32 {
        BAUD
    }

    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let (_, ident) = connect(&mut || open_port(port), self.0)?;
        Ok(identity(self.0, &ident))
    }

    fn as_image_programmer(&self) -> Option<&dyn ImageProgrammer> {
        Some(self)
    }

    fn as_image_restorer(&self) -> Option<&dyn ImageRestorer> {
        Some(self)
    }

    fn as_settings_reader(&self) -> Option<&dyn crate::radios::driver::SettingsReader> {
        Some(self)
    }

    fn as_settings_writer(&self) -> Option<&dyn crate::radios::driver::SettingsWriter> {
        Some(self)
    }
}

fn identity(v: &Variant, ident: &[u8]) -> RadioIdentity {
    RadioIdentity {
        matched: v.short.to_string(),
        ident_hex: hex(ident),
        ident_ascii: fingerprint_in(v, ident).map(str::to_string),
    }
}

impl ImageRestorer for BtechUv25x2 {
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        check_restore_image(self.0, restore_image_for(self.0, image)?)
    }

    /// CHIRP's trailer is not sent.
    fn restore_len(&self, image: &[u8]) -> usize {
        restore_image_for(self.0, image).map_or(image.len(), <[u8]>::len)
    }

    fn check_restore_file_name(&self, file_name: &str) -> Result<(), String> {
        check_restore_file_name(self.0, file_name)
    }

    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        restore(self.0, &mut || open_port(port), image)
    }
}

impl ImageReader for BtechUv25x2 {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let (ident, image) = read_session(&mut || open_port(port), self.0)?;
        Ok((identity(self.0, &ident), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        decode_channels(self.0, image)
    }
}

impl ImageProgrammer for BtechUv25x2 {
    /// Yes: the settings sit in the same image, and the encoder is a patch — a
    /// key the profile does not carry stays as the radio had it.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        check_restore_image(self.0, image)?;
        let blocks: Vec<usize> = (0..WRITE_END).step_by(WRITE_BLOCK).collect();
        write_session(&mut || open_port(port), self.0, image, &blocks)
    }

    fn build_image(
        &self,
        model: &RadioModel,
        channels: &[SlotChannel],
        base: &[u8],
    ) -> Result<Vec<u8>, String> {
        let short = self.0.short;
        if base.len() != IMAGE_LEN {
            return Err(format!(
                "base image is {} bytes, not a {short} image ({IMAGE_LEN}).",
                base.len()
            ));
        }
        check_capacity(self.0, channels.len())?;
        let mut image = base.to_vec();
        patch_image(self.0, model, &mut image, channels);
        Ok(image)
    }

    fn program_codeplug(
        &self,
        port: &str,
        req: &ImageProgramRequest,
    ) -> Result<CodeplugProgramReport, String> {
        program(self.0, &mut || open_port(port), req)
    }
}

/// Everything CHIRP's upload writes, 0x0000-0x3100, then a read-back of it.
fn restore(v: &Variant, open: Open, image: &[u8]) -> Result<(), String> {
    let image = restore_image_for(v, image)?;
    check_restore_image(v, image)?;
    let blocks: Vec<usize> = (0..WRITE_END).step_by(WRITE_BLOCK).collect();
    write_session(open, v, image, &blocks)?;
    // Every block was acknowledged by now: a read-back that cannot run must
    // say so, or it reads as a restore that never happened.
    pause(SETTLE);
    let (_, back) = read_session(open, v).map_err(|e| {
        format!(
            "the radio acknowledged every block of the restore, but it could not be read \
             back to confirm ({e}). Power-cycle the radio and use Download to check it \
             before restoring again."
        )
    })?;
    match compare_blocks(image, &back, &blocks) {
        None => Ok(()),
        Some(why) => Err(format!(
            "the radio acknowledged the restore, but {why}. The radio does NOT hold this \
             backup. Power-cycle it and try the restore again."
        )),
    }
}

/// Download and back up, patch channels (and the profile's settings) into
/// that image so every byte not owned goes back as read, write the 0x10
/// blocks that changed, read back and compare them.
fn program(
    v: &Variant,
    open: Open,
    req: &ImageProgramRequest,
) -> Result<CodeplugProgramReport, String> {
    check_capacity(v, req.channels.len())?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup_path =
        req.backup_dir.join(backup_name(v.file_prefix, "prewrite", req.label, &stamp));

    // 1. Download + back up.
    let (_, base) = read_session(open, v)?;
    std::fs::write(&backup_path, &base)
        .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

    // 2. Patch channels, then the profile's settings, into what was read.
    let mut image = base.clone();
    patch_image(v, req.model, &mut image, req.channels);
    let settings_written = match req.settings {
        Some((settings, schema)) => {
            let settings_json = serde_json::to_string(settings).estr()?;
            Some(settings::apply_profile_settings(v, &mut image, schema, &settings_json)?)
        }
        None => None,
    };

    // 3. Write the blocks that changed.
    let restore_hint = |e: String| {
        crate::radios::driver::with_restore_hint(
            e,
            &backup_path,
            "Restore it with \"Restore backup…\" in the Program dialog and pick that \
             file. Do not program again first — a second write would overwrite the \
             half-written contents with a fresh backup of them.",
        )
    };
    let (verified, note) = write_changed(open, v, &base, &image, restore_hint)?;

    Ok(CodeplugProgramReport {
        channels_written: req.channels.len(),
        slots_cleared: CHANNEL_COUNT - req.channels.len(),
        settings_written,
        verified: Some(verified),
        note,
        backup_path: backup_path.to_string_lossy().to_string(),
        channels: decode_channels(v, &image),
        zones_written: 0,
        zones_cleared: 0,
        banks_written: 0,
        scan_lists_written: 0,
        scan_lists_cleared: 0,
        contacts_written: 0,
        contacts_cleared: 0,
        expected_path: None,
        windows_written: Vec::new(),
        skipped: Vec::new(),
        warnings: Vec::new(),
    })
}

fn check_capacity(v: &Variant, channels: usize) -> Result<(), String> {
    if channels > CHANNEL_COUNT {
        return Err(format!(
            "Codeplug has {channels} programmable channels, but the {} holds only {CHANNEL_COUNT}.",
            v.short
        ));
    }
    Ok(())
}

/// Write the 0x10 blocks in which `image` differs from `base` (the radio as
/// just read, its port closed), then read the radio back and compare those blocks.
///
/// The outer error is a failure before or during the write; the caller has
/// attached its backup to it. The verification is non-fatal: `(false, note)`.
pub(crate) fn write_changed(
    open: Open,
    v: &Variant,
    base: &[u8],
    image: &[u8],
    restore_hint: impl Fn(String) -> String,
) -> Result<(bool, Option<String>), String> {
    let blocks: Vec<usize> = (0..IMAGE_LEN)
        .step_by(WRITE_BLOCK)
        .filter(|&a| base[a..a + WRITE_BLOCK] != image[a..a + WRITE_BLOCK])
        .collect();
    if blocks.is_empty() {
        return Ok((true, Some("The radio already held all of this — nothing was written.".into())));
    }
    pause(SETTLE);
    // Until the first block goes out the radio is as it was, and needs no restore.
    let untouched = |e| format!("the radio was read and backed up, but not written: {e}");
    check_writable(&blocks)?;
    let (mut p, _) = connect(open, v).map_err(untouched)?;
    write_blocks(&mut *p, image, &blocks).map_err(&restore_hint)?;
    drop(p);
    pause(SETTLE);
    let check = read_session(open, v).map(|(_, back)| compare_blocks(image, &back, &blocks));
    Ok(match check {
        Ok(None) => (true, None),
        Ok(Some(why)) => (
            false,
            Some(format!(
                "Read-back differs from what was written: {why}. The backup is saved if you \
                 need to revert."
            )),
        ),
        Err(e) => (
            false,
            Some(format!(
                "Write completed, but read-back verification could not run ({e}). \
                 Power-cycle the radio and use Download to confirm."
            )),
        ),
    })
}

// ============================================================
// Restore files
// ============================================================

/// A file picked for restore, as this driver's image. A CHIRP-saved `.img` is
/// this image followed by CHIRP's metadata trailer, which is dropped; the file
/// is then refused unless the metadata names one of this model's
/// [`Variant::chirp_models`]. (Older CHIRP saved no trailer at all; such a
/// file is judged on its contents alone.)
pub(crate) fn restore_image_for<'a>(v: &Variant, file: &'a [u8]) -> Result<&'a [u8], String> {
    if file.len() <= IMAGE_LEN || !file[IMAGE_LEN..].starts_with(CHIRP_METADATA_MAGIC) {
        return Ok(file);
    }
    let model = chirp_metadata_model(&file[IMAGE_LEN + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
        "this file has CHIRP's metadata, but it does not say which radio it came from, so it \
         is not written to one."
            .to_string()
    })?;
    if !v.chirp_models.iter().any(|m| m.eq_ignore_ascii_case(&model)) {
        return Err(format!(
            "CHIRP saved this file as a {model}, not a {}. Pick a backup taken from a {}.",
            v.short, v.short
        ));
    }
    Ok(&file[..IMAGE_LEN])
}

/// The image is [`IMAGE_LEN`] bytes and holds one of this model's fingerprints.
pub(crate) fn check_restore_image(v: &Variant, image: &[u8]) -> Result<(), String> {
    let short = v.short;
    if image.len() != IMAGE_LEN {
        return Err(format!(
            "this file is {} bytes — a {short} backup is exactly {IMAGE_LEN}. Pick a .img taken \
             from a {short} (radio-backups/ also holds images for other radios, which must not \
             be written to this one).",
            image.len()
        ));
    }
    let fp = &image[FINGERPRINT_AT..FINGERPRINT_AT + 6];
    if v.fingerprints.iter().any(|f| fp.starts_with(f.as_bytes())) {
        return Ok(());
    }
    Err(match family().into_iter().find(|o| fingerprint_in(o, fp).is_some()) {
        Some(other) => format!("this file came from a {}, not a {short}.", other.short),
        None => format!(
            "this file's radio fingerprint is \"{}\", which is not one CHIRP knows for the \
             {short}.",
            printable(fp)
        ),
    })
}

/// The two UV-50X2 generations share a fingerprint, so a backup's contents
/// cannot say which it came from; the prefix this app gave its name can. A name
/// with no family prefix (a CHIRP `.img`, a renamed file) is allowed.
pub(crate) fn check_restore_file_name(v: &Variant, file_name: &str) -> Result<(), String> {
    let lower = file_name.to_ascii_lowercase();
    match family().into_iter().find(|o| lower.starts_with(&format!("{}-", o.file_prefix))) {
        Some(o) if o.key != v.key => Err(format!(
            "{file_name} is a backup this app took from a {}, not a {}. Some settings mean \
             something else on this radio, so it is not written here. Pick a {}-… backup.",
            o.short, v.short, v.file_prefix
        )),
        _ => Ok(()),
    }
}

// ============================================================
// Serial protocol (CHIRP `btech.py`)
// ============================================================

pub(crate) fn open_port(port: &str) -> Result<Box<dyn SerialPort>, String> {
    let mut p = serialport::new(port, BAUD)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(TIMEOUT)
        .open()
        .map_err(|e| format!("could not open {port}: {e}"))?;
    // Both high, as CHIRP holds them; the makers' programs hold DTR high too. The
    // library leaves both low on Windows.
    let _ = p.write_request_to_send(true);
    let _ = p.write_data_terminal_ready(true);
    Ok(p)
}

/// Opens the radio's port. Each session gets an opening of its own.
///
/// In every recording of a maker's program with a real radio (CHIRP issues 2673
/// and 4269), and in CHIRP, the port is opened, the radio identified once, one
/// read or one write done, and the port closed. Nothing shows that a radio takes
/// a second magic while the port stays open, so none is sent.
pub(crate) type Open<'a> = &'a mut dyn FnMut() -> Result<Box<dyn SerialPort>, String>;

/// One read session: open, identify, download, close.
pub(crate) fn read_session(open: Open, v: &Variant) -> Result<(Vec<u8>, Vec<u8>), String> {
    let (mut p, ident) = connect(open, v)?;
    let image = download(&mut *p, v)?;
    Ok((ident, image))
}

/// One write session: open, identify, write the blocks at `addrs`, close.
fn write_session(open: Open, v: &Variant, image: &[u8], addrs: &[usize]) -> Result<(), String> {
    let (mut p, _) = connect(open, v)?;
    write_blocks(&mut *p, image, addrs)
}

#[cfg(test)]
thread_local! {
    /// Make the pauses real on this thread.
    static REAL_TIME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Not in the mock-radio tests, whose radio needs none; `pty_tests` turns them on.
fn pause(d: Duration) {
    #[cfg(test)]
    if !REAL_TIME.get() {
        return;
    }
    std::thread::sleep(d);
}

fn read_exact(p: &mut dyn SerialPort, n: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; n];
    std::io::Read::read_exact(p, &mut buf)
        .map_err(|e| format!("timed out reading {n} bytes from the radio: {e}"))?;
    Ok(buf)
}

/// Up to `n` bytes: what had arrived when the radio went quiet.
fn read_up_to(p: &mut dyn SerialPort, n: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(n);
    let mut buf = [0u8; IDENT_REPLY];
    while out.len() < n {
        let want = (n - out.len()).min(buf.len());
        match std::io::Read::read(p, &mut buf[..want]) {
            Ok(got) if got > 0 => out.extend_from_slice(&buf[..got]),
            _ => break,
        }
    }
    out
}

fn write_all(p: &mut dyn SerialPort, data: &[u8]) -> Result<(), String> {
    std::io::Write::write_all(p, data).map_err(|e| format!("serial write failed: {e}"))
}

/// Which of `v`'s fingerprints is in `bytes`, anywhere, as CHIRP looks.
fn fingerprint_in(v: &Variant, bytes: &[u8]) -> Option<&'static str> {
    v.fingerprints
        .iter()
        .find(|f| bytes.windows(f.len()).any(|w| w == f.as_bytes()))
        .copied()
}

/// Open the port and CHIRP's `_do_ident`: the magic, and a reply holding one of
/// the model's fingerprints. Returns the port and the reply. A radio that says
/// nothing is asked again; one that answers as another model is refused at once.
///
/// A damaged reply means the radio took the magic and may take no other until the
/// port is opened again (see [`Open`]), so it is. Bytes with no `06` among them
/// are no reply but line noise, as a starting radio may make: that one is asked
/// again as it is, since opening the port could restart it once more.
pub(crate) fn connect(open: Open, v: &Variant) -> Result<(Box<dyn SerialPort>, Vec<u8>), String> {
    let mut last = String::new();
    let mut port = None;
    for attempt in 0..IDENT_TRIES {
        if attempt > 0 {
            pause(RETRY_PAUSE);
        }
        let mut p = match port.take() {
            Some(p) => p,
            None => open()?,
        };
        let _ = p.clear(ClearBuffer::All);
        write_all(&mut *p, v.magic)?;
        let reply = read_up_to(&mut *p, IDENT_REPLY);
        if reply.first() != Some(&ACK) {
            last = if reply.is_empty() {
                "no response to identify".into()
            } else {
                format!("unexpected response {} to identify", hex(&reply))
            };
            if !reply.contains(&ACK) {
                port = Some(p);
            }
            continue;
        }
        if fingerprint_in(v, &reply).is_some() {
            pause(IDENT_PAUSE);
            return Ok((p, reply));
        }
        if let Some(other) = family().into_iter().find(|o| fingerprint_in(o, &reply).is_some()) {
            return Err(format!(
                "this radio answers as a {}, not a {}. Choose that model and try again. Nothing \
                 was written.",
                other.short, v.short
            ));
        }
        // A reply cut short by a restarting radio has no fingerprint either.
        if reply.len() < IDENT_REPLY {
            last = format!("only {} bytes of its {IDENT_REPLY}-byte reply", reply.len());
            continue;
        }
        return Err(format!(
            "the radio answered \"{}\", which holds none of the fingerprints CHIRP knows for the \
             {} ({}). Nothing was written: this may be another model, or a firmware nobody has \
             mapped.",
            printable(&reply[1..]),
            v.short,
            v.fingerprints.join(", ")
        ));
    }
    Err(format!(
        "{last}. The radio did not answer as a {} — check the model chosen for this radio, the \
         cable, and that the radio is on.",
        v.short
    ))
}

/// `06 cmd hi lo len` (CHIRP `_make_frame`).
fn frame(cmd: u8, addr: usize, len: usize) -> Vec<u8> {
    vec![ACK, cmd, (addr >> 8) as u8, addr as u8, len as u8]
}

/// CHIRP `_download`: 0x0000-0x4000, in the model's block size, and the `06`
/// that ends it.
pub(crate) fn download(p: &mut dyn SerialPort, v: &Variant) -> Result<Vec<u8>, String> {
    let mut image = Vec::with_capacity(IMAGE_LEN);
    for addr in (0..IMAGE_LEN).step_by(v.read_block) {
        let ask = frame(b'S', addr, v.read_block);
        write_all(p, &ask)?;
        let block = read_exact(p, 5 + v.read_block)
            .map_err(|e| format!("reading the block at 0x{addr:04X}: {e}"))?;
        // "Occasionally the ack returned may be 05."
        if !matches!(block[0], 0x05 | ACK) || block[1] != b'X' || block[2..5] != ask[2..5] {
            return Err(format!(
                "unexpected reply {} to the read at 0x{addr:04X}",
                hex(&block[..5])
            ));
        }
        image.extend_from_slice(&block[5..]);
    }
    write_all(p, &[ACK])?;
    Ok(image)
}

fn check_writable(addrs: &[usize]) -> Result<(), String> {
    match addrs.iter().find(|&&a| a + WRITE_BLOCK > WRITE_END) {
        Some(a) => Err(format!(
            "this write would change radio memory at 0x{a:04X}, where the radio keeps its band \
             limits and identity. Nothing was written."
        )),
        None => Ok(()),
    }
}

/// Write each 0x10 block at `addrs`, in order, stopping at the first the radio
/// does not acknowledge.
pub(crate) fn write_blocks(p: &mut dyn SerialPort, image: &[u8], addrs: &[usize]) -> Result<(), String> {
    check_writable(addrs)?;
    for &addr in addrs {
        let mut out = frame(b'X', addr, WRITE_BLOCK);
        out.extend_from_slice(&image[addr..addr + WRITE_BLOCK]);
        write_all(p, &out)?;
        let silent = |e| {
            format!("no acknowledgement for the block at 0x{addr:04X} ({e}); write stopped there")
        };
        let mut ack = read_exact(p, 1).map_err(silent)?[0];
        if ack != ACK {
            // CHIRP: one stray byte may come before the acknowledgement.
            let stray = ack;
            ack = read_exact(p, 1).map_err(|_| {
                format!(
                    "radio rejected the block at 0x{addr:04X} (answered 0x{stray:02X}); write \
                     stopped there"
                )
            })?[0];
        }
        if ack != ACK {
            return Err(format!(
                "radio rejected the block at 0x{addr:04X} (answered 0x{ack:02X}); write stopped there"
            ));
        }
    }
    Ok(())
}

/// `None` when every byte of `blocks` matches, else where it first does not.
fn compare_blocks(want: &[u8], got: &[u8], blocks: &[usize]) -> Option<String> {
    let differing: Vec<usize> = blocks
        .iter()
        .flat_map(|&b| b..b + WRITE_BLOCK)
        .filter(|&at| got.get(at) != Some(&want[at]))
        .collect();
    let at = *differing.first()?;
    Some(format!(
        "{} byte(s) read back differently, first at radio address 0x{at:04X} (wrote 0x{:02X}, \
         read back {})",
        differing.len(),
        want[at],
        got.get(at).map_or("nothing".into(), |g| format!("0x{g:02X}"))
    ))
}

// ============================================================
// Channels (CHIRP `BTechMobileCommon.get_memory` / `set_memory`)
// ============================================================

pub(crate) fn decode_channels(v: &Variant, image: &[u8]) -> Vec<DecodedChannelSample> {
    let mut out = Vec::new();
    for i in 0..CHANNEL_COUNT {
        let m = &image[i * ENTRY_LEN..(i + 1) * ENTRY_LEN];
        if m[0] == 0xFF {
            continue; // CHIRP: an empty slot starts with 0xFF
        }
        let rx_mhz = f64::from(lbcd_to_u32(&m[0..4])) / 100_000.0;
        let shift = if m[4..8] == [0xFF; 4] {
            "RX-only".to_string()
        } else {
            let tx = f64::from(lbcd_to_u32(&m[4..8])) / 100_000.0;
            if (tx - rx_mhz).abs() < 1e-9 { String::new() } else { format!("{:+.3}", tx - rx_mhz) }
        };
        let at = NAME_BASE + i * ENTRY_LEN;
        out.push(DecodedChannelSample {
            index: i,
            name: decode_name(&image[at..at + v.layout.name_len()]),
            rx_mhz,
            shift: Some(shift),
            tone: decode_tone_summary(
                u16::from_le_bytes([m[8], m[9]]),
                u16::from_le_bytes([m[10], m[11]]),
            ),
            power: if m[14] & 0x01 != 0 { "Low" } else { "High" }.to_string(),
            mode: Some(if m[15] & 0x40 != 0 { "NFM" } else { "FM" }.to_string()),
        });
    }
    out
}

/// CHIRP: a 0xFF cell is a space, trailing ones trimmed.
fn decode_name(raw: &[u8]) -> String {
    raw.iter()
        .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// A character as it is stored for the radio's display: capitals, digits, `+`,
/// `-` and spaces, which is what the makers' programmers show in a power-on
/// message. (Their channel lists leave the last three out of a name; CHIRP stores
/// them.) CHIRP offers more, lower case included; without a radio to say what it
/// draws, those are left out.
pub(crate) fn display_char(c: char) -> u8 {
    let c = c.to_ascii_uppercase();
    if c.is_ascii_alphanumeric() || matches!(c, '+' | '-') { c as u8 } else { b' ' }
}

/// CHIRP's power levels are High (0) and Low (1). Medium is Low here, not
/// High: the library is shared with three-level radios, and a channel asked
/// for less than full power should not go out at full power (the UV-17Pro
/// family's rule).
fn lowpower(c: &Channel) -> u8 {
    let p = c.power.as_deref().unwrap_or("");
    let low = ["Low", "Med", "Medium", "Mid"].iter().any(|l| p.eq_ignore_ascii_case(l));
    u8::from(low)
}

/// One 16-byte record, as CHIRP's `set_memory` builds an empty one: zeros, then
/// frequencies, tones, power, bandwidth and scan. Busy lock, PTT-ID, signaling
/// and scrambler stay zero.
fn encode_channel(c: &Channel, rx_only: bool) -> [u8; ENTRY_LEN] {
    let mut m = [0u8; ENTRY_LEN];
    m[0..4].copy_from_slice(&freq_to_lbcd(c.rx_freq));
    if rx_only {
        m[4..8].fill(0xFF); // CHIRP duplex "off"
    } else {
        m[4..8].copy_from_slice(&freq_to_lbcd(export::tx_frequency(c)));
    }
    let (rxtone, txtone) = encode_tones(c);
    m[8..10].copy_from_slice(&rxtone.to_le_bytes());
    m[10..12].copy_from_slice(&txtone.to_le_bytes());
    m[14] = lowpower(c);
    // Byte 15: bit 6 narrow, bit 2 in the scan.
    let narrow = c.mode.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("NFM"));
    m[15] = (u8::from(narrow) << 6) | (1 << 2);
    m
}

/// Lay the channels into their slots; every slot not filled is emptied (CHIRP
/// `set_raw("\xff" * 16)` on the memory and the name). A filled slot's name
/// record keeps the bytes after the name as read: CHIRP writes only the name.
pub(crate) fn patch_image(v: &Variant, model: &RadioModel, image: &mut [u8], slots: &[SlotChannel]) {
    let mut assigned: Vec<Option<&SlotChannel>> = vec![None; CHANNEL_COUNT];
    for s in slots {
        if s.slot < CHANNEL_COUNT {
            assigned[s.slot] = Some(s);
        }
    }
    for (i, slot) in assigned.iter().enumerate() {
        let at = i * ENTRY_LEN;
        let name_at = NAME_BASE + i * ENTRY_LEN;
        match slot {
            Some(s) => {
                let rx_only = matches!(
                    export::channel_fit(&s.channel, model),
                    export::ChannelFit::ReceiveOnly(_)
                );
                image[at..at + ENTRY_LEN].copy_from_slice(&encode_channel(&s.channel, rx_only));
                let name = &mut image[name_at..name_at + v.layout.name_len()];
                name.fill(0xFF);
                for (cell, c) in name.iter_mut().zip(s.name.trim_end().chars()) {
                    *cell = display_char(c);
                }
            }
            None => {
                image[at..at + ENTRY_LEN].fill(0xFF);
                image[name_at..name_at + ENTRY_LEN].fill(0xFF);
            }
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

fn printable(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { '.' })
        .collect::<String>()
        .trim_matches('.')
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chan(rx: f64) -> Channel {
        Channel { rx_freq: rx, mode: Some("FM".into()), ..Default::default() }
    }

    #[test]
    fn a_channel_encodes_as_chirps_set_memory() {
        let mut c = chan(146.52);
        c.mode = Some("NFM".into());
        c.power = Some("Low".into());
        let m = encode_channel(&c, false);
        assert_eq!(&m[0..8], &[0x00, 0x20, 0x65, 0x14, 0x00, 0x20, 0x65, 0x14]);
        assert_eq!(m[12..16], [0, 0, 1, 0x44], "narrow is the set bit on this family");
        c.mode = Some("FM".into());
        c.power = Some("High".into());
        let m = encode_channel(&c, true);
        assert_eq!(&m[4..8], &[0xFF; 4], "receive-only: no TX frequency");
        assert_eq!(m[14..16], [0, 0x04]);
    }

    #[test]
    fn medium_is_low_and_an_unknown_level_is_high() {
        let mut c = chan(146.52);
        for (p, want) in [("Med", 1), ("Medium", 1), ("Mid", 1), ("High", 0), ("Turbo", 0), ("", 0)] {
            c.power = Some(p.into());
            assert_eq!(lowpower(&c), want, "{p}");
        }
    }

    #[test]
    fn names_take_the_programmers_characters_and_the_models_length() {
        for (v, want) in [(&VARIANT, *b"RPT-1 +Z"), (&crate::radios::qyt_kt8900::VARIANT, *b"RPT-1 zz")] {
            let mut image = vec![b'z'; IMAGE_LEN];
            let slots = [SlotChannel { slot: 0, name: "Rpt-1/+zed".into(), channel: chan(146.52) }];
            patch_image(v, &crate::seed::test_model("UV-25X2"), &mut image, &slots);
            assert_eq!(&image[0x1000..0x1008], &want, "{}", v.key);
        }
    }

    #[test]
    fn fingerprints_and_prefixes_tell_the_models_apart() {
        for a in family() {
            for b in family() {
                if a.key == b.key {
                    continue;
                }
                assert_ne!(a.file_prefix, b.file_prefix);
                let shared = a.fingerprints.iter().any(|f| b.fingerprints.contains(f));
                let uv50x2 = a.key.starts_with("btech_uv50x2") && b.key.starts_with("btech_uv50x2");
                assert_eq!(shared, uv50x2, "{} and {}", a.key, b.key);
                let file = format!("{}-prewrite-x.img", b.file_prefix);
                assert!(check_restore_file_name(a, &file).is_err(), "{} took {file}", a.key);
            }
            assert!(check_restore_file_name(a, &format!("{}-prewrite-x.img", a.file_prefix)).is_ok());
            assert!(check_restore_file_name(a, "BTECH_UV-25X2.img").is_ok());
        }
    }

    #[test]
    fn a_restore_file_must_carry_the_models_fingerprint() {
        let mut image = vec![0u8; IMAGE_LEN];
        image[FINGERPRINT_AT..FINGERPRINT_AT + 6].copy_from_slice(b"UCB282");
        let e = check_restore_image(&VARIANT, &image).unwrap_err();
        assert!(e.contains("UV-25X2 Gen 2"), "{e}");
        image[FINGERPRINT_AT..FINGERPRINT_AT + 6].copy_from_slice(b"ZZ9999");
        assert!(check_restore_image(&VARIANT, &image).unwrap_err().contains("ZZ9999"));
        image[FINGERPRINT_AT..FINGERPRINT_AT + 6].copy_from_slice(b"UC2012");
        assert!(check_restore_image(&VARIANT, &image).is_ok());
        assert!(check_restore_image(&VARIANT, &image[1..]).is_err());
        // Radioddity's QB25 has a five-character fingerprint.
        image[FINGERPRINT_AT..FINGERPRINT_AT + 6].copy_from_slice(b"QB-25\xFF");
        assert!(check_restore_image(&crate::radios::qyt_kt7900d::VARIANT, &image).is_ok());
    }

    #[test]
    fn a_chirp_file_is_taken_only_as_its_own_model() {
        let mut file = vec![0u8; IMAGE_LEN];
        file.extend_from_slice(CHIRP_METADATA_MAGIC);
        // {"vendor": "BTECH", "model": "UV-50X2_G2"}
        file.extend_from_slice(b"eyJ2ZW5kb3IiOiAiQlRFQ0giLCAibW9kZWwiOiAiVVYtNTBYMl9HMiJ9");
        let g2 = &crate::radios::btech_uv50x2g2::VARIANT;
        assert_eq!(restore_image_for(g2, &file).unwrap().len(), IMAGE_LEN);
        let e = restore_image_for(&crate::radios::btech_uv50x2::VARIANT, &file).unwrap_err();
        assert!(e.contains("UV-50X2_G2"), "{e}");
    }

    #[test]
    fn nothing_above_the_upload_area_can_be_written() {
        let mut p = fake_tests::port(&VARIANT);
        let image = vec![0u8; IMAGE_LEN];
        assert!(write_blocks(&mut p, &image, &[0, WRITE_END]).unwrap_err().contains("Nothing was"));
        assert!(p.radio.writes.is_empty());
    }
}
