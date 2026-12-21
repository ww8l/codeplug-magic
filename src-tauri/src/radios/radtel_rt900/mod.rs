//! Radtel RT-900 family (`driver_key = "radtel_rt900"` and its siblings) —
//! Experimental (#168).
//!
//! Ported from CHIRP's `chirp/drivers/radtel_rt900.py` (GPLv2-or-later, by Fred
//! Trimble, Pavel Moravec, Jim Unroe and the CHIRP contributors; CHIRP
//! b63b38d1), then checked against Radtel's own RT-900, RT-910 and RT-920
//! programmers and Radtel's published RT-900 firmware source. Nobody here owns
//! one of these radios: every model ships Experimental and the app warns before
//! every write. See `docs/radios/radtel-rt900-family.md`.
//!
//! Seven models, one memory map, one `Variant` each: the RT-900 and RT-900 BT,
//! RT-910 and RT-910 BT, RT-920, Radioddity GS-10B and Bajeton BJ7800. They
//! differ in the ident, how many memories they hold, whether those memories are
//! in fixed zones, and which settings they have.
//!
//! ## The clone session
//!
//! 57600 8N1, the BT-9000's session (`binteradio_bt9000`, hardware-proven there)
//! without its `M` step: a 12-byte ident answered `0x06`; `F` answered with 16
//! bytes; a 25-byte `SEND` frame that picks a row of the BT-9000's keystream
//! table, answered `0x06`; then `R hi lo 40` / `W hi lo 40 <64 bytes>` blocks and
//! `E`. Radtel's programmers run the same steps. Addresses from 0xF000 up are
//! sent in the clear.
//!
//! The `F` answer is the radio's band table, not a serial number: `01 36 01 80
//! 04 00 05 20 | 02 00 02 60 01 03 30 04` reads 136-180, 400-520, 200-260 and
//! 330-400 MHz. CHIRP accepts only the tables it has seen; so does this.
//!
//! ## ⚠ Writing block 0 of a sector erases all 4 KB of it
//!
//! Radtel's firmware source (`CPS/ProgromFlash.c`) erases the flash sector when
//! a block whose address is a multiple of 0x1000 arrives, and only then. A
//! block written alone into the middle of a sector would be ANDed onto what is
//! there, and anything in a sector that is not written again is gone. So a
//! [`Region`] always goes out whole and from its first block, and the two parts
//! of the RT-920's and BJ7800's 0xC000 sector (station names, zone names) are one
//! region. The regions are what Radtel's programmers write; the BJ7800's, whose
//! programmer could not be had, are the RT-920's.
//!
//! ⚠ Never written: 0xD000 (a hidden mode byte that unlocks transmit bands) and
//! everything from 0xE000 (running state, then the factory calibration).
//! [`write_blocks`] refuses those addresses outright.
//!
//! The image is the radio's address space 0x0000-0xF27F, CHIRP's `.img` body.

pub(crate) mod settings;
pub(crate) mod settings_table;

#[cfg(test)]
mod fake_tests;
#[cfg(test)]
mod oracle;

use std::time::Duration;

use serialport::{ClearBuffer, SerialPort};

use crate::commands::export::{self, ProgrammedZone, SlotChannel};
use crate::error::MapErrString;
use crate::models::{Channel, RadioModel};
use crate::radios::baofeng_uv17pro::{
    backup_name, find, hex, printable, read_exact, write_all, DecodedChannel,
};
use crate::radios::baofeng_uv5r::{
    chirp_metadata_model, decode_tone_summary, encode_tones, freq_to_lbcd, lbcd_to_u32,
    CHIRP_METADATA_MAGIC,
};
use crate::radios::binteradio_bt9000::{apply_xor, key_for_frame};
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
/// A write ACK can wait for a flash erase; the BT-9000 took up to 15 s.
const ACK_TIMEOUT: Duration = Duration::from_secs(15);
/// Between one clone session and the next. Radtel's firmware restarts the radio
/// after `E`, so the next ident has to wait for it to boot.
pub(crate) const SETTLE: Duration = Duration::from_secs(6);

const ACK: u8 = 0x06;
const BLOCK: usize = 0x40;
/// From here up the radio sends its bytes in the clear.
const CLEAR_FROM: usize = 0xF000;
/// Nothing at or above this address is ever written.
const WRITE_LIMIT: usize = 0xD000;

/// The whole read: CHIRP's, rounded up to a block as CHIRP's download is.
pub(crate) const IMAGE_LEN: usize = 0xF280;

pub(crate) const ENTRY_LEN: usize = 32;
const NAME_AT: usize = 20;
const NAME_LEN: usize = 12;
const ZONE_STRIDE: usize = 16;
/// Radtel's programmers allow twelve characters in a zone name.
const ZONE_NAME_LEN: usize = 12;
/// Memories every RT-900 firmware has. Radtel's 512- and 999-channel firmware
/// came later, and the handshake does not say which one a radio runs.
const RT900_BASE_CHANNELS: usize = 256;

/// The ident the RT-900 and RT-910 radios and the GS-10B answer.
pub(crate) const IDENT_BT80: &[u8; 12] = b"PROGRAMBT80U";
/// The ident the RT-920 and BJ7800 answer.
pub(crate) const IDENT_BT11: &[u8; 12] = b"PROGRAMBT11U";
/// CHIRP's `SEND` frame. The byte after `SEND` is a space (0x20), so the
/// BT-9000's rule reads row 1, "CO 7", which is the row CHIRP names.
const SEND: &[u8; 25] =
    b"SEND\x20\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00\x00";

/// The band tables CHIRP has seen: the first eight bytes of the `F` answer...
const BANDS_LOW: [[u8; 8]; 2] = [
    [0x01, 0x36, 0x01, 0x80, 0x04, 0x00, 0x05, 0x20],
    [0x01, 0x00, 0x01, 0x80, 0x04, 0x00, 0x05, 0x20],
];
/// ...and the second eight.
const BANDS_HIGH: [u8; 8] = [0x02, 0x00, 0x02, 0x60, 0x01, 0x03, 0x30, 0x04];

/// Address ranges `(first, end)` that have to be written together, in order:
/// see the module notes on erasing.
pub(crate) type Region = &'static [(usize, usize)];

const VFO: Region = &[(0x8000, 0x8040)];
const SETTINGS: Region = &[(0x9000, 0x9040)];
const DTMF: Region = &[(0xA000, 0xA140)];
/// The RT-910s keep their zone names in the DTMF sector.
const DTMF_ZONES: Region = &[(0xA000, 0xA300)];
/// The RT-920's and BJ7800's AM / FM / SSB receiver.
const HF: Region = &[(0xB000, 0xB0C0)];
/// The RT-920's and BJ7800's broadcast station names, then zone names.
const STATIONS_ZONES: Region = &[(0xC000, 0xC300), (0xC800, 0xC900)];

/// RT-900 and RT-900 BT: 999 memories.
pub(crate) const REGIONS_RT900: &[Region] = &[&[(0x0000, 0x7D00)], VFO, SETTINGS, DTMF];
/// RT-910 and RT-910 BT: 960 memories, zone names.
pub(crate) const REGIONS_RT910: &[Region] = &[&[(0x0000, 0x7800)], VFO, SETTINGS, DTMF_ZONES];
/// RT-920: 990 memories, HF receiver, zone names.
pub(crate) const REGIONS_RT920: &[Region] =
    &[&[(0x0000, 0x7BC0)], VFO, SETTINGS, DTMF, HF, STATIONS_ZONES];
/// GS-10B: 256 memories.
pub(crate) const REGIONS_GS10B: &[Region] = &[&[(0x0000, 0x2000)], VFO, SETTINGS, DTMF];
/// BJ7800: 960 memories, HF receiver, zone names. CHIRP says it has no names, but
/// its own test image holds "GMRS/FRS", "Marine" and "NOAA WX" where the RT-920
/// keeps them, and old names over new zones would mislead.
pub(crate) const REGIONS_BJ7800: &[Region] =
    &[&[(0x0000, 0x7800)], VFO, SETTINGS, DTMF, HF, STATIONS_ZONES];

/// One model on the RT-900 layout.
pub(crate) struct Variant {
    /// `driver_key`, which is also the folder name.
    pub key: &'static str,
    /// What the app and the README call it.
    pub display_name: &'static str,
    /// Short model name for messages.
    pub short: &'static str,
    /// The 12-byte ident. Shared by siblings, and so is the `F` answer: nothing
    /// in the session tells an RT-900 from an RT-910 or a GS-10B, so the model
    /// picked has to be the radio on the cable.
    pub ident: &'static [u8; 12],
    /// Memories, from address 0.
    pub channels: usize,
    /// What a program or a restore may write.
    pub regions: &'static [Region],
    /// Where zone names live and how many zones there are, on the models that
    /// store them.
    pub zone_names: Option<(usize, usize)>,
    /// Where the radio keeps its choice between zones (0) and one long list (1).
    pub zone_mode_at: Option<usize>,
    /// Earlier firmware for this model had fewer memories than [`Self::channels`].
    pub old_firmware_holds_less: bool,
    /// The model names CHIRP writes in an `.img`'s metadata for this radio.
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`rt900-prewrite-….img`).
    pub file_prefix: &'static str,
    /// [`RadioDriver::hardware_verified`].
    pub hardware_verified: bool,
}

/// Every family member's backup prefix and name, so a restore can refuse a
/// sibling's backup, whose image is exactly the same shape.
const FAMILY_PREFIXES: &[(&str, &str)] = &[
    ("rt900", "RT-900"),
    ("rt900bt", "RT-900 BT"),
    ("rt910", "RT-910"),
    ("rt910bt", "RT-910 BT"),
    ("rt920", "RT-920"),
    ("gs10b", "GS-10B"),
    ("bj7800", "BJ7800"),
];

/// The driver: a [`Variant`] and the shared session code.
pub(crate) struct RadtelRt900(pub &'static Variant);

/// The RT-900 without Bluetooth.
pub(crate) static RT900: Variant = Variant {
    key: "radtel_rt900",
    display_name: "Radtel RT-900",
    short: "RT-900",
    ident: IDENT_BT80,
    channels: 999,
    regions: REGIONS_RT900,
    zone_names: None,
    zone_mode_at: None,
    old_firmware_holds_less: true,
    chirp_models: &["RT-900"],
    file_prefix: "rt900",
    hardware_verified: false,
};

/// Registry entry for the RT-900 itself.
pub(crate) static DRIVER: RadtelRt900 = RadtelRt900(&RT900);

/// Every family member, for tests that must cover them all.
#[cfg(test)]
pub(crate) fn family() -> Vec<&'static Variant> {
    vec![
        &RT900,
        &crate::radios::radtel_rt900bt::VARIANT,
        &crate::radios::radtel_rt910::VARIANT,
        &crate::radios::radtel_rt910bt::VARIANT,
        &crate::radios::radtel_rt920::VARIANT,
        &crate::radios::radioddity_gs10b::VARIANT,
        &crate::radios::bajeton_bj7800::VARIANT,
    ]
}

impl RadioDriver for RadtelRt900 {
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

    /// The AM bit is "RX Modulation" in all three of Radtel's programmers: the
    /// transmitter would send FM.
    fn am_receive_only(&self) -> bool {
        true
    }

    fn fixed_zone_name_len(&self) -> Option<usize> {
        self.0.zone_names.map(|_| ZONE_NAME_LEN)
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
        ident_hex: hex(&hs.bands),
        ident_ascii: Some(printable(v.ident)),
    }
}

impl ImageRestorer for RadtelRt900 {
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        check_restore_image_for(self.0, &restore_image_for(self.0, image)?)
    }

    /// CHIRP's trailer is not sent.
    fn restore_len(&self, image: &[u8]) -> usize {
        restore_image_for(self.0, image).map_or(image.len(), |i| i.len())
    }

    fn check_restore_file_name(&self, file_name: &str) -> Result<(), String> {
        check_restore_file_name_for(self.0, file_name)
    }

    /// Every region back, then a read-back of all of them. The hidden radio mode
    /// and the calibration stay as the radio has them.
    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        let image = restore_image_for(self.0, image)?;
        check_restore_image_for(self.0, &image)?;
        let v = self.0;
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, v)?;
        upload_regions(&mut *p, &hs, &image, v.regions)?;
        std::thread::sleep(SETTLE);
        let unconfirmed = |e: String| {
            format!(
                "the radio acknowledged every block of the restore, but it could not be read \
                 back to confirm ({e}). Power-cycle the radio and use Download to check it \
                 before restoring again."
            )
        };
        let hs = handshake_with_retry(&mut *p, v).map_err(unconfirmed)?;
        let back = download(&mut *p, &hs).map_err(unconfirmed)?;
        match compare_regions(&image, &back, v.regions) {
            None => Ok(()),
            Some(why) => Err(format!(
                "the radio acknowledged the restore, but {why}. The radio does NOT hold this \
                 backup. Power-cycle it and try the restore again."
            )),
        }
    }
}

impl ImageReader for RadtelRt900 {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, self.0)?;
        let image = download(&mut *p, &hs)?;
        Ok((identity(self.0, &hs), image))
    }

    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        decode_channels(self.0, image).into_iter().map(decoded_to_sample).collect()
    }
}

impl ImageProgrammer for RadtelRt900 {
    /// Yes: the profile's settings go with the channels. The encoder is a patch,
    /// so a key the profile does not carry stays as the radio had it.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        check_restore_image_for(self.0, image)?;
        let mut p = open_port(port)?;
        let hs = handshake(&mut *p, self.0)?;
        upload_regions(&mut *p, &hs, image, self.0.regions)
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
        patch_image(self.0, model, &mut image, channels, &[]);
        Ok(image)
    }

    /// Download and back up, patch channels, zone names and the profile's
    /// settings into that image, write the regions that changed, read back and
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
    let hs = handshake(p, v)?;
    let base = download(p, &hs)?;
    std::fs::write(&backup_path, &base)
        .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

    // 2. Patch channels and zone names, then the profile's settings.
    let mut image = base.clone();
    patch_image(v, req.model, &mut image, req.channels, req.zones);
    let settings_written = match req.settings {
        Some((settings, schema)) => {
            let settings_json = serde_json::to_string(settings).estr()?;
            Some(settings::apply_profile_settings(&mut image, schema, &settings_json)?)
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
        let hs = handshake_with_retry(p, v).map_err(restore_hint)?;
        upload_regions(p, &hs, &image, &regions).map_err(restore_hint)?;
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
    if !req.zones.is_empty() && v.zone_mode_at.is_some_and(|at| image[at] == 1) {
        warnings.push(
            "The radio is set to Full Channel mode, so it shows one long list with gaps instead \
             of these zones. Set Zone or Channel Mode to Zone Mode in the radio profile or on \
             the radio."
                .to_string(),
        );
    }
    if v.old_firmware_holds_less && req.channels.iter().any(|c| c.slot >= RT900_BASE_CHANNELS) {
        warnings.push(format!(
            "The {} holds 256, 512 or 999 channels depending on its firmware, and the app cannot \
             tell which this one runs. The check above only shows that the memory took all {}. \
             Make sure the last channel appears on the radio; if not, it needs Radtel's \
             999-channel firmware.",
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
    if file.len() <= IMAGE_LEN {
        return Ok(std::borrow::Cow::Borrowed(file));
    }
    let tail = &file[IMAGE_LEN..];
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
    Ok(std::borrow::Cow::Borrowed(&file[..IMAGE_LEN]))
}

/// Shape only: nothing in the image says which unit, or which of the seven
/// models, it came from.
pub(crate) fn check_restore_image_for(v: &Variant, image: &[u8]) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        let short = v.short;
        return Err(format!(
            "this file is {} bytes — a {short} backup is exactly {IMAGE_LEN}. Pick a .img taken \
             from a {short} (radio-backups/ also holds images for other radios, which must not \
             be written to this one).",
            image.len()
        ));
    }
    Ok(())
}

/// Refuse a sibling's backup by the prefix in its name. A name with no family
/// prefix (a CHIRP `.img`, a renamed file) is allowed.
pub(crate) fn check_restore_file_name_for(v: &Variant, file_name: &str) -> Result<(), String> {
    let lower = file_name.to_ascii_lowercase();
    // The generic Download names its files by driver key; a program by prefix.
    let writer = family_names()
        .find(|(_, names)| names.iter().any(|n| lower.starts_with(&format!("{n}-"))));
    match writer {
        Some((model, _)) if model != v.short => Err(format!(
            "{file_name} is a backup this app took from a {model}, not a {}. The two hold \
             different numbers of memories and settings, so it is not written here. Pick a {}-… \
             backup.",
            v.short, v.file_prefix
        )),
        _ => Ok(()),
    }
}

/// Each model with the names its backups start with.
fn family_names() -> impl Iterator<Item = (&'static str, [String; 2])> {
    FAMILY_PREFIXES.iter().map(|(prefix, model)| {
        let maker = match *prefix {
            "gs10b" => "radioddity",
            "bj7800" => "bajeton",
            _ => "radtel",
        };
        (*model, [prefix.to_string(), format!("{maker}_{prefix}")])
    })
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
    /// The 16 bytes `F` returns: the radio's band table.
    pub bands: Vec<u8>,
    key: [u8; 4],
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
    let bands = read_exact(p, 16)?;
    if !BANDS_LOW.iter().any(|b| bands[..8] == b[..]) || bands[8..] != BANDS_HIGH[..] {
        end_session(p);
        return Err(format!(
            "this radio reports a frequency table ({}) that is not one known for the {}. It may \
             be another model, a newer firmware or a special start-up mode. Nothing was read or \
             written.",
            hex(&bands),
            v.short
        ));
    }
    write_all(p, SEND)?;
    let ack = read_exact(p, 1)?;
    if ack[0] != ACK {
        return Err(format!(
            "the {} refused to start the transfer (answered 0x{:02X}). Nothing was read or \
             written; power-cycle the radio and try again.",
            v.short, ack[0]
        ));
    }
    Ok(Handshake { bands, key: key_for_frame(SEND) })
}

/// [`handshake`] for the second session of a program, when the radio may still
/// be starting up after the first.
pub(crate) fn handshake_with_retry(p: &mut dyn SerialPort, v: &Variant) -> Result<Handshake, String> {
    handshake(p, v).or_else(|_| {
        std::thread::sleep(Duration::from_secs(2));
        handshake(p, v)
    })
}

/// Leave clone mode. Radtel's firmware answers `0x06` and restarts; that byte is
/// taken here so the next handshake cannot read it as its own. Best effort: the
/// session's work is already done.
fn end_session(p: &mut dyn SerialPort) {
    let _ = write_all(p, b"E");
    let _ = p.set_timeout(IDENT_TIMEOUT);
    let _ = read_exact(p, 1);
    let _ = p.set_timeout(TIMEOUT);
}

/// Read the whole image, then end the session.
pub(crate) fn download(p: &mut dyn SerialPort, hs: &Handshake) -> Result<Vec<u8>, String> {
    let mut image = vec![0u8; IMAGE_LEN];
    for addr in (0..IMAGE_LEN).step_by(BLOCK) {
        let request = [b'R', (addr >> 8) as u8, addr as u8, BLOCK as u8];
        write_all(p, &request)?;
        let reply = read_exact(p, 4 + BLOCK)
            .map_err(|e| format!("reading radio address 0x{addr:04X}: {e}"))?;
        // CHIRP and Radtel's programmers both compare the echoed header.
        if reply[..4] != request {
            end_session(p);
            return Err(format!(
                "the radio's reply for address 0x{addr:04X} was headed {}, not {} — the read is \
                 out of step. Nothing was written; power-cycle the radio and try again.",
                hex(&reply[..4]),
                hex(&request)
            ));
        }
        let block = &mut image[addr..addr + BLOCK];
        block.copy_from_slice(&reply[4..]);
        if addr < CLEAR_FROM {
            apply_xor(block, &hs.key);
        }
    }
    end_session(p);
    Ok(image)
}

/// Write `regions` of `image`, each whole and in order, then end the session.
/// Stops at the first block the radio does not acknowledge.
pub(crate) fn upload_regions(
    p: &mut dyn SerialPort,
    hs: &Handshake,
    image: &[u8],
    regions: &[Region],
) -> Result<(), String> {
    if image.len() != IMAGE_LEN {
        return Err(format!(
            "refusing to write a {}-byte image; this radio's image is exactly {IMAGE_LEN}",
            image.len()
        ));
    }
    set_timeout(p, ACK_TIMEOUT)?;
    let result = write_blocks(p, hs, image, regions);
    end_session(p); // puts the timeout back
    result
}

fn write_blocks(
    p: &mut dyn SerialPort,
    hs: &Handshake,
    image: &[u8],
    regions: &[Region],
) -> Result<(), String> {
    for &(first, end) in regions.iter().flat_map(|r| r.iter()) {
        if end > WRITE_LIMIT {
            return Err(format!("refusing to write 0x{first:04X}-0x{end:04X}: not a user area"));
        }
        for addr in (first..end).step_by(BLOCK) {
            let mut frame = vec![b'W', (addr >> 8) as u8, addr as u8, BLOCK as u8];
            let mut payload = image[addr..addr + BLOCK].to_vec();
            apply_xor(&mut payload, &hs.key);
            frame.extend_from_slice(&payload);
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
    let hs = handshake_with_retry(p, v)?;
    let back = download(p, &hs)?;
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

/// Stored power index by name: High 0, Middle 1, Low 2 (CHIRP's constants and
/// all three Radtel programmers; CHIRP's own memory-map comment says otherwise).
const POWER: [&str; 3] = ["High", "Middle", "Low"];

/// The air band, which the radio receives as AM (CHIRP: 108-136.975 MHz).
fn in_airband(mhz: f64) -> bool {
    (108.0..137.0).contains(&mhz)
}

pub(crate) fn decode_channels(v: &Variant, image: &[u8]) -> Vec<DecodedChannel> {
    let mut out = Vec::new();
    for i in 0..v.channels {
        let m = &image[i * ENTRY_LEN..(i + 1) * ENTRY_LEN];
        let rx = lbcd_to_u32(&m[0..4]);
        // CHIRP: empty when it starts 0xFF or the frequency is zero (the
        // firmware's own delete writes zeros over the two frequencies).
        if m[0] == 0xFF || rx == 0 {
            continue;
        }
        let rx_mhz = rx as f64 / 100_000.0;
        let tx_mhz = if m[4..8] == [0xFF; 4] || m[4..8] == [0x00; 4] {
            None
        } else {
            Some(lbcd_to_u32(&m[4..8]) as f64 / 100_000.0)
        };
        let mode = match (in_airband(rx_mhz) || m[15] & 0x02 != 0, m[15] & 0x40 != 0) {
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

/// Text cells, unused ones 0xFF. Anything outside printable ASCII is a space.
fn text_bytes<const N: usize>(text: &str) -> [u8; N] {
    let mut out = [0xFFu8; N];
    for (cell, ch) in out.iter_mut().zip(text.trim().chars()) {
        *cell = if ch.is_ascii_graphic() { ch as u8 } else { b' ' };
    }
    out
}

/// An unset or unknown level is High, as on the UV-5R.
fn power_index(c: &Channel) -> u8 {
    match c.power.as_deref().unwrap_or("").to_ascii_lowercase().as_str() {
        "low" => 2,
        "med" | "mid" | "medium" | "middle" => 1,
        _ => 0,
    }
}

/// One 32-byte record, as CHIRP's `set_memory` builds it with no extras. BCL,
/// PTT-ID, S-CODE, scramble, encryption and FHSS stay off.
fn encode_channel(c: &Channel, name: &str, rx_only: bool) -> [u8; ENTRY_LEN] {
    let mut m = [0u8; ENTRY_LEN];
    m[16..].fill(0xFF);
    m[NAME_AT..NAME_AT + NAME_LEN].copy_from_slice(&text_bytes::<NAME_LEN>(name));
    m[0..4].copy_from_slice(&freq_to_lbcd(c.rx_freq));
    if rx_only {
        m[4..8].fill(0xFF); // CHIRP duplex "off"
    } else {
        m[4..8].copy_from_slice(&freq_to_lbcd(export::tx_frequency(c)));
    }
    let (rxtone, txtone) = encode_tones(c);
    m[8..10].copy_from_slice(&rxtone.to_le_bytes());
    m[10..12].copy_from_slice(&txtone.to_le_bytes());
    m[14] = power_index(c);
    let mode = |want: &str| c.mode.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(want));
    let am = mode("AM") || in_airband(c.rx_freq);
    // Bit 6 narrow, bit 2 scan, bit 1 AM.
    m[15] = (u8::from(mode("NFM")) << 6) | (1 << 2) | (u8::from(am) << 1);
    m
}

/// Lay the channels into their slots, empty every other slot, and name the
/// zones they were laid into on the models that store zone names.
pub(crate) fn patch_image(
    v: &Variant,
    model: &RadioModel,
    image: &mut [u8],
    slots: &[SlotChannel],
    zones: &[ProgrammedZone],
) {
    image[..v.channels * ENTRY_LEN].fill(0xFF);
    for s in slots.iter().filter(|s| s.slot < v.channels) {
        let rx_only =
            matches!(export::channel_fit(&s.channel, model), export::ChannelFit::ReceiveOnly(_));
        let at = s.slot * ENTRY_LEN;
        image[at..at + ENTRY_LEN].copy_from_slice(&encode_channel(&s.channel, &s.name, rx_only));
    }
    let Some((names_at, count)) = v.zone_names else { return };
    if zones.is_empty() {
        return;
    }
    // Every zone was just refilled or emptied, so every name is replaced: an
    // unused zone goes back to the radio's own "Zone n".
    image[names_at..names_at + count * ZONE_STRIDE].fill(0xFF);
    for (z, name) in zones.iter().zip(export::stored_zone_names(zones, ZONE_NAME_LEN)) {
        if (1..=count).contains(&z.number) {
            let at = names_at + (z.number - 1) * ZONE_STRIDE;
            image[at..at + ZONE_NAME_LEN].copy_from_slice(&text_bytes::<ZONE_NAME_LEN>(&name));
        }
    }
}

fn decoded_to_sample(c: DecodedChannel) -> DecodedChannelSample {
    DecodedChannelSample {
        index: c.index,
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

    #[test]
    fn the_send_frame_selects_the_row_chirp_names() {
        assert_eq!(&key_for_frame(SEND), b"CO 7");
        assert_eq!(&SEND[..7], b"SEND \x01\x01");
    }

    /// The erase rule: the first block of a region is the first of a sector, and
    /// no two regions share one (or writing the second would wipe the first).
    #[test]
    fn regions_own_whole_sectors_and_stay_out_of_the_hidden_areas() {
        for v in family() {
            let mut sectors = std::collections::HashSet::new();
            for r in v.regions {
                assert_eq!(r[0].0 % 0x1000, 0, "{}", v.key);
                let mut mine = std::collections::HashSet::new();
                for &(a, b) in r.iter() {
                    assert!(a < b && b <= WRITE_LIMIT && a % BLOCK == 0 && b % BLOCK == 0, "{}", v.key);
                    mine.extend(a / 0x1000..=(b - 1) / 0x1000);
                }
                for s in mine {
                    assert!(sectors.insert(s), "{}: sector {s:X} in two regions", v.key);
                }
            }
            let end = v.regions[0][0].1;
            assert!(v.channels * ENTRY_LEN <= end && end - v.channels * ENTRY_LEN < BLOCK, "{}", v.key);
            if let Some((at, n)) = v.zone_names {
                let end = at + n * ZONE_STRIDE;
                assert!(
                    v.regions.iter().flat_map(|r| r.iter()).any(|&(a, b)| a <= at && end <= b),
                    "{}: zone names outside what is written",
                    v.key
                );
            }
        }
    }

    #[test]
    fn a_channel_encodes_as_chirps_set_memory() {
        let mut c = chan(146.52, "NFM");
        c.power = Some("Medium".into());
        let m = encode_channel(&c, "Simplex", false);
        assert_eq!(&m[0..8], &[0x00, 0x20, 0x65, 0x14, 0x00, 0x20, 0x65, 0x14]);
        assert_eq!((m[14], m[15]), (1, 0x44));
        assert_eq!(&m[16..], b"\xFF\xFF\xFF\xFFSimplex\xFF\xFF\xFF\xFF\xFF");
        assert_eq!(encode_channel(&c, "X", true)[4..8], [0xFF; 4]);
        assert_eq!(encode_channel(&chan(360.0, "AM"), "A", false)[15], 0x06);
        assert_eq!(encode_channel(&chan(121.5, "FM"), "A", true)[15], 0x06, "the air band is AM");
    }

    #[test]
    fn restore_refuses_a_sibling_by_name_and_by_chirps_metadata() {
        let bt = &crate::radios::radtel_rt900bt::VARIANT;
        for ok in ["rt900-prewrite-x.img", "radtel_rt900-20261221.img", "my radio.img"] {
            assert!(check_restore_file_name_for(&RT900, ok).is_ok(), "{ok}");
        }
        for bad in ["rt900bt-prewrite-x.img", "radtel_rt900bt-1.img", "radioddity_gs10b-1.img"] {
            assert!(check_restore_file_name_for(&RT900, bad).is_err(), "{bad}");
        }
        assert!(check_restore_file_name_for(bt, "rt900bt-prewrite-x.img").is_ok());
        assert!(check_restore_image_for(&RT900, &vec![0xFF; IMAGE_LEN]).is_ok());
        assert!(check_restore_image_for(&RT900, &vec![0xFF; IMAGE_LEN - 1]).is_err());
    }

    #[test]
    fn family_prefixes_and_keys_are_unique_and_listed() {
        let mut keys = std::collections::HashSet::new();
        for v in family() {
            assert!(keys.insert(v.key), "{}", v.key);
            assert!(FAMILY_PREFIXES.contains(&(v.file_prefix, v.short)), "{}", v.key);
            assert!(family_names().any(|(m, n)| m == v.short && n[1] == v.key), "{}", v.key);
            assert!(!v.hardware_verified, "{} has not been on a radio", v.key);
            assert!(crate::radios::registry::driver_for_key(v.key).is_some(), "{}", v.key);
        }
        assert_eq!(FAMILY_PREFIXES.len(), family().len());
    }
}
