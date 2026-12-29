//! Radtel RT-470 family (`driver_key = "radtel_rt470"` and its siblings) —
//! Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/mml_jc8810.py` (GPLv2-or-later, by the CHIRP
//! contributors; CHIRP 6b872c1), then checked against eight of the makers' own
//! programmers and against dumps, menu lists and a USB recording that owners
//! posted on CHIRP's tracker. Nobody here owns one of these radios: every model
//! ships Experimental and the app warns before every write. See
//! `docs/radios/radtel-rt470-family.md`.
//!
//! Eleven models, one memory map, one `Variant` each: the Radtel RT-470, RT-470L,
//! RT-470X, RT-470X BT, RT-630 and RT-495, Hiroyasu HI-8811, Anysecu UV-A37,
//! Abbree AR-730, and Talkpod A36plus in its 5 W and 8 W versions.
//!
//! ## The clone session
//!
//! 57600 8N1: a 12-byte ident answered `0x06`; `F` answered with 8 bytes; then
//! `R hi lo 40` / `W hi lo 40 <64 bytes>` blocks and `E`. It is the RT-900's
//! session (`radtel_rt900`) without its `SEND` step and its cipher, and half of its
//! `F` answer. CHIRP, all eight programmers and the recorded A36plus agree on it.
//!
//! The `F` answer differs between firmware versions, and several models share
//! one, so it can refuse a stranger but not tell an RT-470X from a HI-8811.
//!
//! ## ⚠ Writing block 0 of a sector erases all 4 KB of it
//!
//! That is what the firmware source of the RT-900 does, and the recorded A36plus
//! behaves the same: it took about 90 ms to acknowledge blocks 0x0000, 0x1000,
//! 0xA000 and 0xB000 and about 15 ms for any other. So a [`Region`] always goes out
//! whole and from its first block. The regions are what the makers' programmers
//! write.
//!
//! ⚠ Never written: 0x4000-0x7FFF. Talkpod's 999-channel programmer keeps channels
//! 513-999 there on the A36plus 8W, but a radio that was sent 999 channels by a
//! CHIRP test driver came back with a corrupted display (CHIRP issue 11354).
//!
//! The image is the radio's address space from 0, CHIRP's `.img` body.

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
use crate::radios::baofeng_uv17pro::{
    backup_name, find, hex, printable, read_exact, write_all, DecodedChannel,
};
use crate::radios::baofeng_uv5r::{
    chirp_metadata_model, decode_tone_summary, encode_tones, freq_to_lbcd, lbcd_to_u32,
    CHIRP_METADATA_MAGIC,
};
use crate::radios::driver::{
    CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest, ImageProgrammer, ImageReader,
    ImageRestorer, RadioDriver, RadioIdentity,
};

const BAUD: u32 = 57_600;
const TIMEOUT: Duration = Duration::from_secs(3);
/// How long each try at the ident waits for its `0x06`.
const IDENT_TIMEOUT: Duration = Duration::from_secs(1);
/// CHIRP sends the ident up to five times.
const IDENT_TRIES: usize = 5;
/// A write ACK waits for a flash erase, 93 ms on the recorded A36plus.
const ACK_TIMEOUT: Duration = Duration::from_secs(15);
/// Between one clone session and the next. The RT-900's firmware restarts the
/// radio after `E`; whether these do is not known, so the next ident waits for it.
pub(crate) const SETTLE: Duration = Duration::from_secs(6);

const ACK: u8 = 0x06;
const BLOCK: usize = 0x40;
#[cfg(test)]
const SECTOR: usize = 0x1000;

pub(crate) const ENTRY_LEN: usize = 32;
const NAME_AT: usize = 20;
const NAME_LEN: usize = 12;
/// Memories every A36plus firmware has; 512 came with V1.22.
const A36PLUS_BASE_CHANNELS: usize = 256;

/// The ident the Radtel and Hiroyasu radios answer.
pub(crate) const IDENT_81: &[u8; 12] = b"PROGRAMJC81U";
/// The ident the Anysecu, Abbree and Talkpod radios answer.
pub(crate) const IDENT_37: &[u8; 12] = b"PROGRAMJC37U";

/// Address ranges `(first, end)` that have to be written together, in order:
/// see the module notes on erasing.
pub(crate) type Region = &'static [(usize, usize)];

// The channels are one region per sector, so an unchanged sector is left alone.
const CH0: Region = &[(0x0000, 0x1000)];
const CH1: Region = &[(0x1000, 0x2000)];
const CH2: Region = &[(0x2000, 0x3000)];
const CH3: Region = &[(0x3000, 0x4000)];
const VFO: Region = &[(0x8000, 0x8040)];
const SETTINGS: Region = &[(0x9000, 0x9040)];
const DTMF: Region = &[(0xA000, 0xA140)];

/// RT-470 and RT-470X BT: 256 memories, ANI list.
pub(crate) const REGIONS_RT470: &[Region] = &[CH0, CH1, VFO, SETTINGS, DTMF, &[(0xB000, 0xB300)]];
/// RT-470L, RT-470X and HI-8811: the same, and the channel names their V1.17-V1.19
/// firmware reads from 0xB500. Neither CHIRP nor Radtel's programs know of those;
/// they share the ANI list's sector, so they have to be put back with it.
pub(crate) const REGIONS_RT470L: &[Region] =
    &[CH0, CH1, VFO, SETTINGS, DTMF, &[(0xB000, 0xB300), (0xB500, 0xB740)]];
/// RT-630 and RT-495: the ANI list and a list of channel names.
pub(crate) const REGIONS_RT630: &[Region] =
    &[CH0, CH1, VFO, SETTINGS, DTMF, &[(0xB000, 0xB2C0), (0xB500, 0xB740)]];
/// UV-A37 and AR-730: 256 memories, ANI list and channel names together.
pub(crate) const REGIONS_UVA37: &[Region] = &[CH0, CH1, VFO, SETTINGS, DTMF, &[(0xB000, 0xB440)]];
/// A36plus, 5 W and 8 W: 512 memories.
pub(crate) const REGIONS_A36: &[Region] =
    &[CH0, CH1, CH2, CH3, VFO, SETTINGS, DTMF, &[(0xB000, 0xB440)]];

/// One model on the RT-470 layout.
pub(crate) struct Variant {
    /// `driver_key`, which is also the folder name.
    pub key: &'static str,
    /// What the app and the README call it.
    pub display_name: &'static str,
    /// Short model name for messages.
    pub short: &'static str,
    /// The 12-byte ident.
    pub ident: &'static [u8; 12],
    /// The answers to `F` CHIRP has seen from this model, one per firmware or board.
    pub fingerprints: &'static [[u8; 8]],
    /// Memories, from address 0.
    pub channels: usize,
    /// Image bytes: what this app reads and backs up.
    pub image_len: usize,
    /// What CHIRP reads: a shorter image where it stops before the channel names.
    pub chirp_len: usize,
    /// What a program or a restore may write.
    pub regions: &'static [Region],
    /// Whether the transmitter has a middle power level.
    pub middle_power: bool,
    /// The bands the radio tunes, in MHz (CHIRP's `VALID_BANDS`).
    pub bands: &'static [(f64, f64)],
    /// Earlier firmware for this model had fewer memories than [`Self::channels`].
    pub old_firmware_holds_less: bool,
    /// The model names CHIRP writes in an `.img`'s metadata for this radio.
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`rt470-prewrite-….img`).
    pub file_prefix: &'static str,
    /// [`RadioDriver::hardware_verified`].
    pub hardware_verified: bool,
}

/// The driver: a [`Variant`] and the shared session code.
pub(crate) struct RadtelRt470(pub &'static Variant);

/// The RT-470 itself.
pub(crate) static VARIANT: Variant = Variant {
    key: "radtel_rt470",
    display_name: "Radtel RT-470",
    short: "RT-470",
    ident: IDENT_81,
    fingerprints: &[
        [0x00, 0x00, 0x00, 0x26, 0x00, 0x20, 0xD8, 0x04],
        [0x00, 0x00, 0x00, 0x42, 0x00, 0x20, 0xF0, 0x04],
        [0x00, 0x00, 0x00, 0x4A, 0x00, 0x20, 0xF8, 0x04],
        [0x00, 0x00, 0x00, 0x3A, 0x00, 0x20, 0xE8, 0x04],
        [0x00, 0x00, 0x00, 0x42, 0x00, 0x20, 0xEC, 0x04],
        [0x00, 0x00, 0x00, 0x28, 0x00, 0x20, 0xD4, 0x04],
        [0x00, 0x00, 0x00, 0x2C, 0x00, 0x20, 0xD8, 0x04],
        [0x00, 0x00, 0x00, 0x36, 0x00, 0x20, 0xDC, 0x04],
    ],
    channels: 256,
    image_len: 0xB300,
    chirp_len: 0xB300,
    regions: REGIONS_RT470,
    middle_power: true,
    bands: &[(16.0, 560.0), (740.0, 999.9999)],
    old_firmware_holds_less: false,
    chirp_models: &["RT-470"],
    file_prefix: "rt470",
    hardware_verified: false,
};

/// Registry entry for the RT-470 itself.
pub(crate) static DRIVER: RadtelRt470 = RadtelRt470(&VARIANT);

/// Every family member: a restore refuses a sibling's backup, and a radio that
/// answers as a sibling is named.
static FAMILY: [&Variant; 11] = [
    &VARIANT,
    &crate::radios::radtel_rt470l::VARIANT,
    &crate::radios::radtel_rt470x::VARIANT,
    &crate::radios::radtel_rt470xbt::VARIANT,
    &crate::radios::hiroyasu_hi8811::VARIANT,
    &crate::radios::radtel_rt630::VARIANT,
    &crate::radios::radtel_rt495::VARIANT,
    &crate::radios::anysecu_uva37::VARIANT,
    &crate::radios::abbree_ar730::VARIANT,
    &crate::radios::talkpod_a36plus::VARIANT,
    &crate::radios::talkpod_a36plus8w::VARIANT,
];

impl RadioDriver for RadtelRt470 {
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

    fn analog_modes(&self) -> &'static [&'static str] {
        &["FM", "NFM", "AM"]
    }

    /// AM is how the air band is received; nothing transmits it.
    fn am_receive_only(&self) -> bool {
        true
    }

    /// There is no AM bit: the radio picks AM by frequency.
    fn unstorable_channel(&self, channel: &Channel) -> Option<String> {
        let am = channel.mode.as_deref().is_some_and(|m| m.eq_ignore_ascii_case("AM"));
        (am && !in_airband(channel.rx_freq))
            .then(|| "it receives AM only between 108 and 136 MHz".to_string())
    }

    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, self.0)?;
        end_session(&mut *p);
        Ok(identity(self.0, &hs))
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

fn identity(v: &Variant, hs: &Handshake) -> RadioIdentity {
    RadioIdentity {
        matched: v.short.to_string(),
        ident_hex: hex(&hs.fingerprint),
        ident_ascii: Some(printable(v.ident)),
    }
}

impl ImageRestorer for RadtelRt470 {
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        check_restore_file_for(self.0, &restore_image_for(self.0, image)?)
    }

    /// CHIRP's trailer is not sent.
    fn restore_len(&self, image: &[u8]) -> usize {
        restore_image_for(self.0, image).map_or(image.len(), |i| i.len())
    }

    fn check_restore_file_name(&self, file_name: &str) -> Result<(), String> {
        check_restore_file_name_for(self.0, file_name)
    }

    /// Every region back, then a read-back of all of them.
    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        let file = restore_image_for(self.0, image)?;
        check_restore_file_for(self.0, &file)?;
        let v = self.0;
        let mut p = open_port(port)?;
        handshake(&mut *p, v)?;
        let image = whole_image(&mut *p, v, &file, SETTLE)?;
        upload_regions(&mut *p, &image, v.regions)?;
        std::thread::sleep(SETTLE);
        let unconfirmed = |e: String| {
            format!(
                "the radio acknowledged every block of the restore, but it could not be read \
                 back to confirm ({e}). Power-cycle the radio and use Download to check it \
                 before restoring again."
            )
        };
        handshake_with_retry(&mut *p, v).map_err(unconfirmed)?;
        let back = download(&mut *p, v).map_err(unconfirmed)?;
        match compare_regions(&image, &back, v.regions) {
            None => Ok(()),
            Some(why) => Err(format!(
                "the radio acknowledged the restore, but {why}. The radio does NOT hold this \
                 backup. Power-cycle it and try the restore again."
            )),
        }
    }
}

impl ImageReader for RadtelRt470 {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, self.0)?;
        let image = download(&mut *p, self.0)?;
        Ok((identity(self.0, &hs), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        decode_channels(self.0, image).into_iter().map(decoded_to_sample).collect()
    }
}

impl ImageProgrammer for RadtelRt470 {
    /// Yes: the profile's settings go with the channels. The encoder is a patch,
    /// so a key the profile does not carry stays as the radio had it.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        check_restore_image_for(self.0, image)?;
        let mut p = open_port(port)?;
        handshake(&mut *p, self.0)?;
        upload_regions(&mut *p, image, self.0.regions)
    }

    fn build_image(
        &self,
        model: &RadioModel,
        channels: &[SlotChannel],
        base: &[u8],
    ) -> Result<Vec<u8>, String> {
        check_restore_image_for(self.0, base)?;
        check_capacity(self.0, channels)?;
        let mut image = base.to_vec();
        patch_image(self.0, model, &mut image, channels);
        Ok(image)
    }

    /// Download and back up, patch channels and the profile's settings into
    /// that image, write the regions that changed, read back and
    /// compare them.
    fn program_codeplug(
        &self,
        port: &str,
        req: &ImageProgramRequest,
    ) -> Result<CodeplugProgramReport, String> {
        check_capacity(self.0, req.channels)?;
        let mut p = open_port(port)?;
        program_on(&mut *p, self.0, req, SETTLE)
    }
}

/// `file` as a whole image. A CHIRP image stops before the channel names that the
/// restore's erase would take, so those come from the radio. Needs an open session
/// and leaves one open.
pub(crate) fn whole_image(
    p: &mut dyn SerialPort,
    v: &Variant,
    file: &[u8],
    settle: Duration,
) -> Result<Vec<u8>, String> {
    if file.len() == v.image_len {
        return Ok(file.to_vec());
    }
    let mut image = download(p, v)?;
    image[..file.len()].copy_from_slice(file);
    std::thread::sleep(settle);
    handshake_with_retry(p, v)?;
    Ok(image)
}

/// [`ImageProgrammer::program_codeplug`] on an open port.
pub(crate) fn program_on(
    p: &mut dyn SerialPort,
    v: &'static Variant,
    req: &ImageProgramRequest,
    settle: Duration,
) -> Result<CodeplugProgramReport, String> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup_path =
        req.backup_dir.join(backup_name(v.file_prefix, "prewrite", req.label, &stamp));

    // 1. Download + back up.
    handshake(p, v)?;
    let base = download(p, v)?;
    std::fs::write(&backup_path, &base)
        .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

    // 2. Patch channels, then the profile's settings.
    let mut image = base.clone();
    patch_image(v, req.model, &mut image, req.channels);
    let settings_written = match req.settings {
        Some((settings, schema)) => {
            let settings_json = serde_json::to_string(settings).estr()?;
            Some(settings::apply_profile_settings(v, &mut image, schema, &settings_json)?)
        }
        None => None,
    };

    // 3. Write the regions that changed, in a fresh session.
    let restore_hint = |e: String| {
        crate::radios::driver::with_restore_hint(
            e,
            &backup_path,
            "Restore it with \"Restore backup…\" in the Program dialog and pick that file. Do \
             not program again first — a second write would overwrite the half-written \
             contents with a fresh backup of them.",
        )
    };
    let regions = changed_regions(v, &base, &image);
    let (verified, note) = if regions.is_empty() {
        (true, Some("The radio already held this codeplug — nothing was written.".into()))
    } else {
        std::thread::sleep(settle);
        handshake_with_retry(p, v).map_err(restore_hint)?;
        upload_regions(p, &image, &regions).map_err(restore_hint)?;
        // 4. Read back and verify. Non-fatal: every block was acknowledged.
        std::thread::sleep(settle);
        verify_after_write(p, v, &image, &regions).unwrap_or_else(|e| {
            (
                false,
                Some(format!(
                    "Write completed, but read-back verification could not run ({e}). \
                     Power-cycle the radio and use Download to confirm."
                )),
            )
        })
    };

    let mut warnings = Vec::new();
    if v.old_firmware_holds_less && req.channels.iter().any(|c| c.slot >= A36PLUS_BASE_CHANNELS) {
        warnings.push(format!(
            "The {} holds 512 channels from firmware V1.22 and 256 before it, and the app cannot \
             tell which this one runs. The check above only shows that the memory took all {}. \
             Make sure the last channel appears on the radio.",
            v.short,
            req.channels.len()
        ));
    }

    Ok(CodeplugProgramReport {
        channels_written: req.channels.len(),
        slots_cleared: v.channels - req.channels.len(),
        settings_written,
        verified: Some(verified),
        note,
        backup_path: backup_path.to_string_lossy().to_string(),
        channels: decode_channels(v, &image).into_iter().map(decoded_to_sample).collect(),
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
        warnings,
    })
}

fn check_capacity(v: &Variant, channels: &[SlotChannel]) -> Result<(), String> {
    if channels.len() > v.channels || channels.iter().any(|c| c.slot >= v.channels) {
        return Err(format!(
            "This codeplug needs more than the {}'s {} memories.",
            v.short, v.channels
        ));
    }
    Ok(())
}

// ============================================================
// Restore files
// ============================================================

/// A file picked for restore, as this driver's image. A CHIRP-saved `.img` is
/// this image followed by CHIRP's metadata; that is dropped, and the file is
/// refused unless the metadata names one of this model's
/// [`Variant::chirp_models`] — the layout alone is shared by the whole family.
pub(crate) fn restore_image_for<'a>(
    v: &Variant,
    file: &'a [u8],
) -> Result<std::borrow::Cow<'a, [u8]>, String> {
    if file.len() <= v.chirp_len {
        return Ok(std::borrow::Cow::Borrowed(file));
    }
    let tail = &file[v.chirp_len..];
    let Some(at) = find(tail, CHIRP_METADATA_MAGIC) else {
        return Ok(std::borrow::Cow::Borrowed(file));
    };
    let model = chirp_metadata_model(&tail[at + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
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
    Ok(std::borrow::Cow::Borrowed(&file[..v.chirp_len]))
}

/// [`check_restore_image_for`], or an image of the length CHIRP reads.
pub(crate) fn check_restore_file_for(v: &Variant, file: &[u8]) -> Result<(), String> {
    if file.len() == v.chirp_len {
        return Ok(());
    }
    check_restore_image_for(v, file)
}

/// Shape only: nothing in the image says which unit, or which model of the same
/// length, it came from.
pub(crate) fn check_restore_image_for(v: &Variant, image: &[u8]) -> Result<(), String> {
    if image.len() != v.image_len {
        let short = v.short;
        return Err(format!(
            "this file is {} bytes — a {short} backup is exactly {}. Pick a .img taken \
             from a {short} (radio-backups/ also holds images for other radios, which must not \
             be written to this one).",
            image.len(),
            v.image_len
        ));
    }
    Ok(())
}

/// Refuse a sibling's backup by the prefix in its name. A name with no family
/// prefix (a CHIRP `.img`, a renamed file) is allowed.
pub(crate) fn check_restore_file_name_for(v: &Variant, file_name: &str) -> Result<(), String> {
    let lower = file_name.to_ascii_lowercase();
    // The generic Download names its files by driver key; a program by prefix.
    let writer = FAMILY.iter().find(|s| {
        [s.file_prefix, s.key].iter().any(|n| lower.starts_with(&format!("{n}-")))
    });
    match writer {
        Some(s) if s.key != v.key => Err(format!(
            "{file_name} is a backup this app took from a {}, not a {}. The two have different \
             memories or settings, so it is not written here. Pick a {}-… backup.",
            s.short, v.short, v.file_prefix
        )),
        _ => Ok(()),
    }
}

// ============================================================
// Serial protocol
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

/// An open clone session.
#[derive(Debug)]
pub(crate) struct Handshake {
    /// The eight bytes `F` returns.
    pub fingerprint: Vec<u8>,
}

fn set_timeout(p: &mut dyn SerialPort, t: Duration) -> Result<(), String> {
    p.set_timeout(t).map_err(|e| format!("could not change the serial timeout: {e}"))
}

/// Open a clone session as `v`. Reads no memory.
pub(crate) fn handshake(p: &mut dyn SerialPort, v: &Variant) -> Result<Handshake, String> {
    set_timeout(p, IDENT_TIMEOUT)?;
    let mut answer = None;
    for _ in 0..IDENT_TRIES {
        let _ = p.clear(ClearBuffer::All);
        write_all(p, v.ident)?;
        if let Ok(b) = read_exact(p, 1) {
            answer = Some(b[0]);
            if b[0] == ACK {
                break;
            }
        }
    }
    set_timeout(p, TIMEOUT)?;
    match answer {
        Some(ACK) => {}
        Some(b) => {
            return Err(format!(
                "the radio answered the {} clone handshake with 0x{b:02X}, not 0x{ACK:02X} — it \
                 is not this model, or not ready. Nothing was read or written.",
                v.short
            ))
        }
        None => {
            return Err(format!(
                "no answer to the {} clone handshake. Check the cable, that the radio is \
                 switched on with the volume up, and that the model picked is the radio on the \
                 cable.",
                v.short
            ))
        }
    }
    write_all(p, b"F")?;
    let fingerprint = read_exact(p, 8).map_err(|e| {
        end_session(p);
        format!(
            "the radio did not finish identifying itself ({e}). Power-cycle the radio and try \
             again."
        )
    })?;
    if !v.fingerprints.iter().any(|f| fingerprint == f[..]) {
        end_session(p);
        let like: Vec<&str> = FAMILY
            .iter()
            .filter(|s| s.ident == v.ident && s.fingerprints.iter().any(|f| fingerprint == f[..]))
            .map(|s| s.display_name)
            .collect();
        let what = if like.is_empty() {
            "may be another model or a newer firmware".to_string()
        } else {
            format!("answers like this one: {}", like.join(", "))
        };
        return Err(format!(
            "this radio identifies itself as {}, which is not known for the {}. It {what}. Nothing \
             was read or written.",
            hex(&fingerprint),
            v.short
        ));
    }
    Ok(Handshake { fingerprint })
}

/// [`handshake`] for the second session of a program, when the radio may still
/// be starting up after the first.
pub(crate) fn handshake_with_retry(p: &mut dyn SerialPort, v: &Variant) -> Result<Handshake, String> {
    handshake(p, v).or_else(|_| {
        std::thread::sleep(Duration::from_secs(2));
        handshake(p, v)
    })
}

/// Leave clone mode. The radio answers `0x06`; that byte is taken here so the next
/// handshake cannot read it as its own. Best effort: the session's work is already
/// done. (After a write the makers' programmers just close the port; CHIRP sends
/// this.)
fn end_session(p: &mut dyn SerialPort) {
    let _ = write_all(p, b"E");
    let _ = p.set_timeout(IDENT_TIMEOUT);
    let _ = read_exact(p, 1);
    let _ = p.set_timeout(TIMEOUT);
}

/// Read the whole image, then end the session.
pub(crate) fn download(p: &mut dyn SerialPort, v: &Variant) -> Result<Vec<u8>, String> {
    let mut image = vec![0u8; v.image_len];
    for addr in (0..v.image_len).step_by(BLOCK) {
        let request = [b'R', (addr >> 8) as u8, addr as u8, BLOCK as u8];
        write_all(p, &request)?;
        let reply = read_exact(p, 4 + BLOCK).map_err(|e| {
            end_session(p);
            format!(
                "reading radio address 0x{addr:04X}: {e}. Power-cycle the radio and try again."
            )
        })?;
        // CHIRP and the makers' programmers both compare the echoed header.
        if reply[..4] != request {
            end_session(p);
            return Err(format!(
                "the radio's reply for address 0x{addr:04X} was headed {}, not {} — the read is \
                 out of step. Nothing was written; power-cycle the radio and try again.",
                hex(&reply[..4]),
                hex(&request)
            ));
        }
        image[addr..addr + BLOCK].copy_from_slice(&reply[4..]);
    }
    end_session(p);
    Ok(image)
}

/// Write `regions` of `image`, each whole and in order, then end the session.
/// Stops at the first block the radio does not acknowledge.
pub(crate) fn upload_regions(
    p: &mut dyn SerialPort,
    image: &[u8],
    regions: &[Region],
) -> Result<(), String> {
    set_timeout(p, ACK_TIMEOUT)?;
    let result = write_blocks(p, image, regions);
    end_session(p); // puts the timeout back
    result
}

fn write_blocks(p: &mut dyn SerialPort, image: &[u8], regions: &[Region]) -> Result<(), String> {
    for &(first, end) in regions.iter().flat_map(|r| r.iter()) {
        for addr in (first..end).step_by(BLOCK) {
            let mut frame = vec![b'W', (addr >> 8) as u8, addr as u8, BLOCK as u8];
            frame.extend_from_slice(&image[addr..addr + BLOCK]);
            write_all(p, &frame)?;
            let ack = read_exact(p, 1).map_err(|e| {
                format!("no acknowledgement for the block at 0x{addr:04X} ({e}); write stopped there")
            })?;
            if ack[0] != ACK {
                return Err(format!(
                    "radio rejected the block at 0x{addr:04X} (answered 0x{:02X}); write stopped \
                     there",
                    ack[0]
                ));
            }
        }
    }
    Ok(())
}

/// The regions whose bytes differ between two images, in the order written.
pub(crate) fn changed_regions(v: &Variant, before: &[u8], after: &[u8]) -> Vec<Region> {
    v.regions
        .iter()
        .copied()
        .filter(|r| r.iter().any(|&(a, b)| before[a..b] != after[a..b]))
        .collect()
}

/// `None` when every byte of `regions` matches, else where it first does not.
fn compare_regions(want: &[u8], got: &[u8], regions: &[Region]) -> Option<String> {
    let differing: Vec<usize> = regions
        .iter()
        .flat_map(|r| r.iter())
        .flat_map(|&(a, b)| a..b)
        .filter(|&i| want[i] != got[i])
        .collect();
    differing.first().map(|&at| {
        format!(
            "{} byte(s) read back differently, first at radio address 0x{at:04X} (wrote \
             0x{:02X}, read back 0x{:02X})",
            differing.len(),
            want[at],
            got[at]
        )
    })
}

/// Fresh session, full read, compare exactly the regions written.
pub(crate) fn verify_after_write(
    p: &mut dyn SerialPort,
    v: &Variant,
    intended: &[u8],
    written: &[Region],
) -> Result<(bool, Option<String>), String> {
    handshake_with_retry(p, v)?;
    let back = download(p, v)?;
    Ok(match compare_regions(intended, &back, written) {
        None => (true, None),
        Some(why) => (
            false,
            Some(format!(
                "Read-back differs from what was written: {why}. The backup is saved if you \
                 need to revert."
            )),
        ),
    })
}

// ============================================================
// Channels (CHIRP `get_memory` / `set_memory`)
// ============================================================

/// Stored power index by name: High 0, Low 1, Middle 2 (CHIRP and every maker's
/// programmer; the RT-900 has the last two the other way round).
const POWER: [&str; 3] = ["High", "Low", "Middle"];

/// The air band, which the radio receives as AM. Nothing in the memory says so.
fn in_airband(mhz: f64) -> bool {
    (108.0..136.0).contains(&mhz)
}

pub(crate) fn decode_channels(v: &Variant, image: &[u8]) -> Vec<DecodedChannel> {
    let mut out = Vec::new();
    for i in 0..v.channels {
        let m = &image[i * ENTRY_LEN..(i + 1) * ENTRY_LEN];
        let rx = lbcd_to_u32(&m[0..4]);
        // CHIRP: empty when it starts 0xFF. A zero frequency is no channel either.
        if m[0] == 0xFF || rx == 0 {
            continue;
        }
        let rx_mhz = rx as f64 / 100_000.0;
        let tx_mhz = if m[4..8] == [0xFF; 4] || m[4..8] == [0x00; 4] {
            None
        } else {
            Some(lbcd_to_u32(&m[4..8]) as f64 / 100_000.0)
        };
        let mode = match (in_airband(rx_mhz), m[15] & 0x40 != 0) {
            (true, _) => "AM",
            (false, true) => "NFM",
            (false, false) => "FM",
        };
        out.push(DecodedChannel {
            index: i,
            name: decode_text(&m[NAME_AT..NAME_AT + NAME_LEN]),
            rx_mhz,
            tx_mhz,
            tone: decode_tone_summary(
                u16::from_le_bytes([m[8], m[9]]),
                u16::from_le_bytes([m[10], m[11]]),
            ),
            power: POWER.get((m[14] & 0x03) as usize).unwrap_or(&POWER[0]).to_string(),
            mode: mode.to_string(),
        });
    }
    out
}

fn decode_text(raw: &[u8]) -> String {
    raw.iter()
        .filter(|&&b| b != 0x00)
        .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// An unset or unknown level is High, as in CHIRP; so is Middle on a radio
/// without one.
fn power_index(v: &Variant, c: &Channel) -> u8 {
    match c.power.as_deref().unwrap_or("").to_ascii_lowercase().as_str() {
        "low" => 1,
        "med" | "mid" | "medium" | "middle" if v.middle_power => 2,
        _ => 0,
    }
}

/// One 32-byte record, as CHIRP's `set_memory` builds it with no extras. BCL,
/// PTT-ID, S-CODE, scramble and encryption stay off.
fn encode_channel(v: &Variant, c: &Channel, name: &str, rx_only: bool) -> [u8; ENTRY_LEN] {
    let mut m = [0u8; ENTRY_LEN];
    m[16..].fill(0xFF);
    for (cell, ch) in m[NAME_AT..NAME_AT + NAME_LEN].iter_mut().zip(name.trim().chars()) {
        *cell = if ch.is_ascii_graphic() { ch as u8 } else { b' ' };
    }
    m[0..4].copy_from_slice(&freq_to_lbcd(c.rx_freq));
    if rx_only {
        m[4..8].fill(0xFF); // CHIRP duplex "off"
    } else {
        m[4..8].copy_from_slice(&freq_to_lbcd(export::tx_frequency(c)));
    }
    let (rxtone, txtone) = encode_tones(c);
    m[8..10].copy_from_slice(&rxtone.to_le_bytes());
    m[10..12].copy_from_slice(&txtone.to_le_bytes());
    m[14] = power_index(v, c);
    let narrow = c.mode.as_deref().is_some_and(|s| s.eq_ignore_ascii_case("NFM"));
    // Bit 6 narrow, bit 2 scan.
    m[15] = (u8::from(narrow) << 6) | (1 << 2);
    m
}

/// Lay the channels into their slots and empty every other slot.
pub(crate) fn patch_image(
    v: &Variant,
    model: &RadioModel,
    image: &mut [u8],
    slots: &[SlotChannel],
) {
    image[..v.channels * ENTRY_LEN].fill(0xFF);
    for s in slots.iter().filter(|s| s.slot < v.channels) {
        let rx_only =
            matches!(export::channel_fit(&s.channel, model), export::ChannelFit::ReceiveOnly(_));
        let at = s.slot * ENTRY_LEN;
        image[at..at + ENTRY_LEN]
            .copy_from_slice(&encode_channel(v, &s.channel, &s.name, rx_only));
    }
}

fn decoded_to_sample(c: DecodedChannel) -> DecodedChannelSample {
    DecodedChannelSample {
        // The radio's menus count from CH-001.
        index: c.index + 1,
        name: c.name,
        rx_mhz: c.rx_mhz,
        shift: Some(match c.tx_mhz {
            None => "RX-only".to_string(),
            Some(tx) if (tx - c.rx_mhz).abs() < 1e-9 => String::new(),
            Some(tx) => format!("{:+.3}", tx - c.rx_mhz),
        }),
        tone: c.tone,
        power: c.power,
        mode: Some(c.mode),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chan(rx: f64, mode: &str) -> Channel {
        Channel { rx_freq: rx, mode: Some(mode.into()), ..Default::default() }
    }

    /// The erase rule: the first block of a region is the first of a sector, no two
    /// regions share one, and nothing reaches the 999-channel area.
    #[test]
    fn regions_own_whole_sectors_and_stay_inside_the_image() {
        for v in FAMILY {
            let mut sectors = std::collections::HashSet::new();
            let mut channels = 0;
            for r in v.regions {
                assert_eq!(r[0].0 % SECTOR, 0, "{}", v.key);
                let mut mine = std::collections::HashSet::new();
                for &(a, b) in r.iter() {
                    assert!(a < b && b <= v.image_len && a % BLOCK == 0 && b % BLOCK == 0, "{}", v.key);
                    assert!(b <= 0x4000 || a >= 0x8000, "{}: the 999-channel area", v.key);
                    channels += if b <= 0x4000 { b - a } else { 0 };
                    mine.extend(a / SECTOR..=(b - 1) / SECTOR);
                }
                for s in mine {
                    assert!(sectors.insert(s), "{}: sector {s:X} in two regions", v.key);
                }
            }
            assert_eq!(channels, v.channels * ENTRY_LEN, "{}", v.key);
        }
    }

    #[test]
    fn a_channel_encodes_as_chirps_set_memory() {
        let a36 = &crate::radios::talkpod_a36plus::VARIANT;
        let mut c = chan(146.52, "NFM");
        c.power = Some("Medium".into());
        let m = encode_channel(&VARIANT, &c, "Simplex", false);
        assert_eq!(&m[0..8], &[0x00, 0x20, 0x65, 0x14, 0x00, 0x20, 0x65, 0x14]);
        assert_eq!((m[14], m[15]), (2, 0x44));
        assert_eq!(&m[16..], b"\xFF\xFF\xFF\xFFSimplex\xFF\xFF\xFF\xFF\xFF");
        assert_eq!(encode_channel(a36, &c, "X", true)[4..8], [0xFF; 4]);
        assert_eq!(encode_channel(a36, &c, "X", true)[14], 0, "no middle level to store");
        c.power = Some("Low".into());
        assert_eq!(encode_channel(a36, &c, "X", true)[14], 1);
    }

    #[test]
    fn am_is_the_air_band_and_nowhere_else() {
        for v in FAMILY {
            let d = RadtelRt470(v);
            assert!(d.unstorable_channel(&chan(121.5, "AM")).is_none());
            assert!(d.unstorable_channel(&chan(146.52, "AM")).unwrap().contains("136 MHz"));
            assert!(d.unstorable_channel(&chan(146.52, "FM")).is_none());
        }
    }

    #[test]
    fn restore_refuses_a_sibling_by_name_and_by_length() {
        let l = &crate::radios::radtel_rt470l::VARIANT;
        for ok in ["rt470-prewrite-x.img", "radtel_rt470-20261229.img", "my radio.img"] {
            assert!(check_restore_file_name_for(&VARIANT, ok).is_ok(), "{ok}");
        }
        for bad in ["rt470l-prewrite-x.img", "radtel_rt470x-1.img", "hiroyasu_hi8811-1.img"] {
            assert!(check_restore_file_name_for(&VARIANT, bad).is_err(), "{bad}");
        }
        assert!(check_restore_file_name_for(l, "rt470l-prewrite-x.img").is_ok());
        for v in FAMILY {
            assert!(check_restore_image_for(v, &vec![0xFF; v.image_len]).is_ok());
            assert!(check_restore_image_for(v, &vec![0xFF; v.image_len - 1]).is_err());
        }
    }

    #[test]
    fn prefixes_and_keys_are_unique_and_the_seed_has_the_same_bands() {
        let (mut keys, mut prefixes) = (std::collections::HashSet::new(), std::collections::HashSet::new());
        for v in FAMILY {
            assert!(keys.insert(v.key) && prefixes.insert(v.file_prefix), "{}", v.key);
            assert!(!v.hardware_verified, "{} has not been on a radio", v.key);
            assert!(crate::radios::registry::driver_for_key(v.key).is_some(), "{}", v.key);
            let model = crate::seed::test_model(v.short);
            assert_eq!(model.driver_key.as_deref(), Some(v.key));
            assert_eq!(model.memory_channels, Some(v.channels as i64), "{}", v.key);
            let bands: Vec<(f64, f64)> = serde_json::from_str(model.rx_bands.as_deref().unwrap()).unwrap();
            assert_eq!(bands, v.bands, "{}", v.key);
        }
    }
}
