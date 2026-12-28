//! Registry-dispatched radio commands + the UV-5R's remaining per-radio ones.
//!
//! Two kinds of command live here. The generic ones resolve a driver through
//! `radios/registry.rs` and serve every radio: `identify_radio` and
//! `download_image` (Chunk 3.6c), then `read_radio_settings`,
//! `write_radio_settings`, and `write_callsign_db` (Chunk 3.6d), and
//! `program_radio` (Chunk 3.6e). `restore_image` is the last genuinely
//! UV-5R-specific one — it writes a CHIRP-format `.img` straight back, which
//! only means anything on a clone radio; the protocol it calls has lived in
//! `radios/baofeng_uv5r` since 3.3.
//!
//! `program_radio` dispatches on CAPABILITY, not on a driver key: clone radios
//! (`ImageProgrammer`) are programmed from a patched memory image, the AnyTone
//! (`CodeplugProgrammer`) from DB state as a full replace.
//!
//! Either way this module is only the Tauri layer — DB lookups, backup-file
//! naming, and the result DTOs the frontend renders. `list_serial_ports` is
//! model-agnostic and shared by every radio's dialog.
//!
//! Note which commands take a `driver_key` and which do not: the 3.6c pair is
//! handed a bare port name, which carries no model hint, so the caller must say
//! what it expects to find. The 3.6d trio is anchored to a radio profile, whose
//! model row already carries the key.

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::commands::dmr_users::select_prioritized_dmr_users;
use crate::commands::export;
use crate::db::AppState;
use crate::error::MapErrString;
use crate::radios::driver::{
    CallsignDbReport, CallsignRecord, CodeplugProgramReport, DecodedChannelSample,
    DriverCapabilities, ImageProgramRequest, ProgramReport, RadioDriver, SettingsWriteReport,
};
use crate::radios::registry;

// ============================================================
// Tauri commands
// ============================================================

#[derive(Serialize)]
pub struct PortInfo {
    pub name: String,
    /// "usb" | "usb-ptt" | "bluetooth" | "pci" | "unknown" — lets the UI
    /// highlight the likely programming cable (usb). "usb-ptt" is a radio's
    /// built-in PTT/keying port (a CP2105's Standard half, #53): listed so it
    /// can be seen, never the default.
    pub kind: String,
    /// "Vendor Product" for USB ports, when the OS exposes it.
    pub product: Option<String>,
}

/// List serial ports the OS can see. The UV-5R cable shows up as a `usb` port
/// (e.g. `/dev/cu.usbserial-*` on macOS). The UI also allows typing a path.
#[tauri::command]
pub async fn list_serial_ports() -> Result<Vec<PortInfo>, String> {
    let ports = serialport::available_ports().estr()?;
    // `mut` is used only by the macOS supplement below, so on every other
    // platform this binding is never mutated. Scoped to not(macos) rather than a
    // blanket allow, so the day the mut genuinely becomes dead on macOS too, the
    // lint still says so.
    #[cfg_attr(not(target_os = "macos"), allow(unused_mut))]
    let mut out: Vec<PortInfo> = ports
        .into_iter()
        .map(|p| {
            let (kind, product) = match &p.port_type {
                serialport::SerialPortType::UsbPort(info) => {
                    let product = match (&info.manufacturer, &info.product) {
                        (Some(m), Some(p)) => Some(format!("{m} {p}")),
                        (None, Some(p)) => Some(p.clone()),
                        (Some(m), None) => Some(m.clone()),
                        _ => None,
                    };
                    // A CP2105's PTT/keying half is never a programming port:
                    // say so, and `kind` keeps it out of the pickers' "first
                    // USB port" default (#53).
                    if crate::radios::usb_ports::is_cp2105_ptt_port(info) {
                        let label = product.map(|p| format!("{p} — PTT/keying line, not CAT"));
                        return PortInfo { name: p.port_name, kind: "usb-ptt".to_string(), product: label };
                    }
                    ("usb", product)
                }
                serialport::SerialPortType::BluetoothPort => ("bluetooth", None),
                serialport::SerialPortType::PciPort => ("pci", None),
                serialport::SerialPortType::Unknown => ("unknown", None),
            };
            PortInfo {
                name: p.port_name,
                kind: kind.to_string(),
                product,
            }
        })
        .collect();

    // macOS: the serialport crate's IOKit enumeration misses some USB CDC-ACM
    // ("usbmodem") callout devices — notably the TIDRADIO TD-H3's built-in
    // USB-C port. Supplement the list from /dev/cu.* so the radio still shows up
    // in the picker. Dedupe by name so anything already enumerated is untouched.
    #[cfg(target_os = "macos")]
    supplement_macos_usb_ports(&mut out);

    Ok(out)
}

/// Scan `/dev` for USB serial callout devices the crate may have skipped and add
/// any that aren't already listed (kind = "usb").
#[cfg(target_os = "macos")]
fn supplement_macos_usb_ports(out: &mut Vec<PortInfo>) {
    let Ok(entries) = std::fs::read_dir("/dev") else {
        return;
    };
    for entry in entries.flatten() {
        let fname = entry.file_name();
        let fname = fname.to_string_lossy();
        let is_usb_callout = fname.starts_with("cu.usbmodem")
            || fname.starts_with("cu.usbserial")
            || fname.starts_with("cu.wchusbserial")
            || fname.starts_with("cu.SLAB_USBtoUART");
        if !is_usb_callout {
            continue;
        }
        let path = format!("/dev/{fname}");
        if out.iter().any(|p| p.name == path) {
            continue;
        }
        out.push(PortInfo {
            name: path,
            kind: "usb".to_string(),
            product: None,
        });
    }
}

/// Resolve a `radio_models.driver_key` to its compiled-in driver, with an error
/// message the UI can show as-is. Shared by every registry-dispatched command.
fn driver(driver_key: &str) -> Result<&'static dyn RadioDriver, String> {
    registry::driver_for_key(driver_key)
        .ok_or_else(|| format!("no driver is compiled in for '{driver_key}'"))
}

/// What a driver can actually do, derived from its trait impls.
///
/// The frontend gates UI on this instead of comparing model names (Chunk 3.7):
/// which buttons a program dialog offers, and whether the profile editor shows
/// its read-from-radio bar, are ground truth from the driver rather than a
/// hand-maintained list that silently rots when a radio is added.
///
/// Static per driver, so the UI may fetch it once and cache it.
#[tauri::command]
pub async fn driver_capabilities(driver_key: String) -> Result<DriverCapabilities, String> {
    Ok(DriverCapabilities::of(driver(&driver_key)?))
}

#[derive(Serialize)]
pub struct RadioIdent {
    /// Which handshake matched: a magic key like "UV5R_ORIG" on radios with a
    /// magic table, otherwise the model token the radio reported.
    pub matched_magic: String,
    /// The raw ident bytes the radio returned, as hex.
    pub ident_hex: String,
    /// The same bytes as printable ASCII (e.g. "P31183", "ID890UV"), or null on
    /// radios whose ident is binary.
    pub ident_ascii: Option<String>,
}

/// Harmless handshake: confirm the expected radio is connected and in clone/PC
/// mode. Reads no memory, so it cannot affect the radio's contents.
///
/// Registry-dispatched (Chunk 3.6c) — replaces the former per-radio
/// `identify_radio` / `identify_tdh3` / `identify_anytone` trio. `driver_key`
/// comes from `radio_models.driver_key`; the port alone carries no model hint,
/// so the caller must say which radio it expects.
///
/// The operator sink is installed for radios with no handshake of their own
/// (the FT-60, the FT-70D), whose identify is a clone read the operator starts from the
/// radio's panel; every other driver never calls it.
#[tauri::command]
pub async fn identify_radio(app: AppHandle, driver_key: String, port: String) -> Result<RadioIdent, String> {
    let driver = driver(&driver_key)?;
    let op_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // One radio operation per port: this guard lives for the whole blocking
        // session and releases on the way out, panic included. (#67)
        let _port_guard = crate::radios::port_lock::claim(&port)?;
        let ident = crate::radios::operator::with_sink(operator_sink(&op_app), || driver.identify(&port))?;
        Ok(RadioIdent {
            matched_magic: ident.matched,
            ident_hex: ident.ident_hex,
            ident_ascii: ident.ident_ascii,
        })
    })
    .await
    .estr()?
}

#[derive(Serialize)]
pub struct DownloadResult {
    pub matched_magic: String,
    pub ident_hex: String,
    pub ident_ascii: Option<String>,
    pub image_bytes: usize,
    /// Absolute path of the saved CHIRP-compatible backup `.img`.
    pub backup_path: String,
    /// Number of programmed (non-empty) channels found in the image.
    pub channel_count: usize,
    /// A sanity sample of decoded channels (first programmed ones) so the user
    /// can eyeball that the read is real before we ever build the write path.
    pub channels: Vec<DecodedChannelSample>,
}

/// The dialog's view of a radio session: every [`crate::radios::operator`]
/// step becomes a `radio-operator-step` event. Built inside the blocking
/// closure because the sink is thread-local to the session's thread.
fn operator_sink(app: &AppHandle) -> crate::radios::operator::Sink {
    let app = app.clone();
    Box::new(move |step| {
        let _ = app.emit("radio-operator-step", step);
    })
}

/// Continue (`true`) or Cancel (`false`) on the step a radio session is waiting
/// on — the FT-857D/897's "press RCV on the radio, then Continue".
#[tauri::command]
pub fn operator_answer(proceed: bool) {
    crate::radios::operator::answer(proceed);
}

/// Read a clone-mode radio's full memory image and save it as a timestamped
/// backup. This is the non-destructive proof that the protocol port is correct,
/// and it produces the safety backup the write path always takes first.
///
/// Registry-dispatched (Chunk 3.6c) — replaces `download_image` (UV-5R) and
/// `download_tdh3_image`. Only [`ImageProgrammer`] radios are image-clonable;
/// the AnyTone is programmed from DB state rather than a memory image, so its
/// read path stays `download_anytone_image` (a region probe that feeds the
/// importer, not an image download).
#[tauri::command]
pub async fn download_image(
    app: AppHandle,
    driver_key: String,
    port: String,
) -> Result<DownloadResult, String> {
    let driver = driver(&driver_key)?;
    let imager = driver
        .as_image_reader()
        .ok_or_else(|| format!("{} cannot download a memory image", driver.display_name()))?;

    // Resolve the backup directory on the main thread (AppHandle path API).
    let backup_dir = app
        .path()
        .app_data_dir()
        .estr()?
        .join("radio-backups");
    std::fs::create_dir_all(&backup_dir).estr()?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    // Backup names stay driver-keyed so a folder of .img files is still
    // self-identifying (previously hardcoded "uv5r-"/"tdh3-").
    let backup_path = backup_dir.join(format!("{driver_key}-{stamp}.img"));

    let op_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // One radio operation per port: this guard lives for the whole blocking
        // session and releases on the way out, panic included. (#67)
        let _port_guard = crate::radios::port_lock::claim(&port)?;
        let (ident, image) = crate::radios::operator::with_sink(operator_sink(&op_app), || {
            imager.download_image(&port)
        })?;

        std::fs::write(&backup_path, &image)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let channels = imager.decode_sample(&image);
        Ok(DownloadResult {
            matched_magic: ident.matched,
            ident_hex: ident.ident_hex,
            ident_ascii: ident.ident_ascii,
            image_bytes: image.len(),
            backup_path: backup_path.to_string_lossy().to_string(),
            channel_count: channels.len(),
            channels,
        })
    })
    .await
    .estr()?
}

#[derive(Serialize)]
pub struct RadioSettingsRead {
    /// Decoded non-channel settings, keyed by CHIRP setting name with values
    /// shaped like the profile form (booleans, numbers, select labels, text).
    pub settings: serde_json::Value,
    /// How many settings were decoded.
    pub count: usize,
    /// Absolute path of the backup `.img` saved during the read.
    pub backup_path: String,
}

/// What a radio profile resolves to for the settings commands: the driver that
/// speaks to its radio, the schema its values are keyed by, and the profile's
/// own name (for backup filenames).
struct ProfileTarget {
    driver: &'static dyn RadioDriver,
    schema: String,
    profile_name: String,
}

/// Resolve `profile_id` to its driver + settings schema.
///
/// Unlike the 3.6c commands, the settings commands take NO `driver_key`
/// argument: they are anchored to a profile, and a profile's model row already
/// carries the key. (`identify`/`download_image` needed one because a bare port
/// name carries no model hint.)
async fn profile_target(
    pool: &sqlx::SqlitePool,
    profile_id: i64,
) -> Result<ProfileTarget, String> {
    let row: Option<(Option<String>, String, Option<String>, String)> = sqlx::query_as(
        "SELECT rm.driver_key, rm.display_name, rm.non_channel_settings_schema, rp.display_name \
         FROM radio_profiles rp JOIN radio_models rm ON rm.id = rp.radio_model_id \
         WHERE rp.id = ?1",
    )
    .bind(profile_id)
    .fetch_optional(pool)
    .await
    .estr()?;
    let (driver_key, model_name, schema, profile_name) = row.ok_or("radio profile not found")?;
    let driver_key = driver_key
        .ok_or_else(|| format!("{model_name} has no live-radio driver — it is export-only"))?;
    let driver = driver(&driver_key)?;
    let schema = schema
        .ok_or_else(|| format!("{model_name} has no settings schema to decode into"))?;
    Ok(ProfileTarget {
        driver,
        schema,
        profile_name,
    })
}

/// Slugify a profile name for a backup filename: lowercase alphanumerics, runs
/// of anything else collapsed to a single dash, capped at 40 chars.
fn slug(label: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_end_matches('-').chars().take(40).collect()
}

/// Read the radio's current non-channel settings into a profile's shape. Lets
/// the user pull configuration changes they made on the radio back into the
/// profile (the inverse of writing settings during programming). Whatever the
/// session read is also saved as a backup, exactly like a normal download.
///
/// Registry-dispatched (Chunk 3.6d) — replaces the former
/// `read_radio_settings` (UV-5R) / `read_tdh3_settings_for_profile` /
/// `read_anytone_settings_for_profile` trio, which already returned this same
/// DTO. The backup bytes come back from the driver alongside the decoded
/// values so the read stays ONE hardware session.
#[tauri::command]
pub async fn read_radio_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: i64,
    port: String,
) -> Result<RadioSettingsRead, String> {
    let target = profile_target(&state.pool, profile_id).await?;
    let reader = target.driver.as_settings_reader().ok_or_else(|| {
        format!(
            "{} cannot report its settings over the cable",
            target.driver.display_name()
        )
    })?;

    let backup_dir = app.path().app_data_dir().estr()?.join("radio-backups");
    std::fs::create_dir_all(&backup_dir).estr()?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let key = target.driver.key();
    let slug = slug(&target.profile_name);

    let op_app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // One radio operation per port: this guard lives for the whole blocking
        // session and releases on the way out, panic included. (#67)
        let _port_guard = crate::radios::port_lock::claim(&port)?;
        let capture = crate::radios::operator::with_sink(operator_sink(&op_app), || {
            reader.read_settings(&port, &target.schema)
        })?;

        // Named after the driver key, matching `download_image`'s convention, so
        // a folder of backups stays self-identifying.
        let ext = capture.backup_ext;
        let backup_path = backup_dir.join(if slug.is_empty() {
            format!("{key}-settings-{stamp}.{ext}")
        } else {
            format!("{key}-settings-{slug}-{stamp}.{ext}")
        });
        std::fs::write(&backup_path, &capture.backup)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let count = capture.settings.as_object().map(|o| o.len()).unwrap_or(0);
        Ok(RadioSettingsRead {
            settings: capture.settings,
            count,
            backup_path: backup_path.to_string_lossy().to_string(),
        })
    })
    .await
    .estr()?
}

/// Read an FT5D's non-channel settings out of a microSD `BACKUP.dat`.
///
/// Removable cards that look like a radio's own backup card.
///
/// The radio always writes to the same place on the card, so there is nothing
/// for the operator to navigate to — asking them to find
/// `FT5D/BACKUP/BACKUP.dat` themselves is how you end up patching the wrong
/// file. Only cards that actually hold a readable, valid backup are offered;
/// anything doubtful is left to the manual picker.
#[derive(serde::Serialize)]
pub struct MemoryCard {
    /// Full path to the backup file, ready to hand to the exporter.
    pub path: String,
    /// The mounted volume, for showing the user which card this is.
    pub volume: String,
    /// True once a previous write has left a pristine copy beside it.
    pub has_original: bool,
}

/// Mounted removable media, wherever this OS puts it. Windows gives each card a
/// drive letter; macOS mounts under /Volumes; Linux has no fixed place at all,
/// so its mount table is read instead. None of the three needs any permission
/// the app does not already have.
///
/// Split three ways on purpose rather than "Windows, or else". #106 shipped
/// because Linux fell through to the macOS branch, read a `/Volumes` that does
/// not exist there, and swallowed the error: on a platform with published
/// installers, no microSD card was ever detected and nothing said why. A fourth
/// platform now fails to build rather than inheriting whichever branch it lands
/// in.
fn mounted_roots() -> Vec<std::path::PathBuf> {
    #[cfg(target_os = "windows")]
    {
        ('D'..='Z')
            .map(|d| std::path::PathBuf::from(format!("{d}:\\")))
            .collect()
    }

    #[cfg(target_os = "macos")]
    {
        std::fs::read_dir("/Volumes")
            .map(|rd| rd.flatten().map(|e| e.path()).collect())
            .unwrap_or_default()
    }

    #[cfg(target_os = "linux")]
    {
        // Unreadable /proc/mounts means "no cards", the same as an empty one:
        // the manual picker is always there, and a card is not worth an error
        // dialog about procfs.
        parse_proc_mounts(&std::fs::read_to_string("/proc/mounts").unwrap_or_default())
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    compile_error!(
        "mounted_roots: this platform's convention for removable media is unknown — give it \
         its own branch instead of inheriting another OS's (#106)"
    );
}

/// Mount points from `/proc/mounts` that could be a radio's card.
///
/// Linux mounts removable media through udisks2, which puts it under
/// `/media/<user>/<label>` on Debian and Ubuntu and `/run/media/<user>/<label>`
/// on Fedora and Arch — and an operator who mounted the card by hand put it
/// wherever they liked. So this filters the real mount table rather than
/// guessing at directories: every radio here writes its card as FAT or exFAT,
/// and no Linux system volume is either. `fuseblk` is in the list because
/// exfat-fuse reports itself that way.
///
/// The one vfat volume a Linux desktop always has is the EFI system partition,
/// so /boot is dropped — it can never hold a codeplug and does not belong in a
/// list the UI calls "cards".
///
/// Compiled into the tests on every OS, so the parsing is checked on the
/// machine this was written on and not only on the one that had the bug.
#[cfg(any(target_os = "linux", test))]
fn parse_proc_mounts(table: &str) -> Vec<std::path::PathBuf> {
    table
        .lines()
        .filter_map(|line| {
            // device, mount point, fs type, then options this does not care about.
            let mut fields = line.split_whitespace();
            let _device = fields.next()?;
            let point = unescape_mount_point(fields.next()?);
            let fstype = fields.next()?;
            let removable = matches!(fstype, "vfat" | "exfat" | "msdos" | "fuseblk");
            (removable && point != "/boot" && !point.starts_with("/boot/"))
                .then(|| std::path::PathBuf::from(point))
        })
        .collect()
}

/// The kernel writes space, tab, newline and backslash in a mount point as
/// three-digit octal escapes, so a card the operator labelled `MY CARD` arrives
/// as `MY\040CARD` and a path built from that verbatim would not exist.
///
/// Anything else following a backslash is left exactly as it was rather than
/// guessed at, and the bytes are only reassembled into a `String` at the end so
/// that an accented label survives the walk.
#[cfg(any(target_os = "linux", test))]
fn unescape_mount_point(field: &str) -> String {
    let bytes = field.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\\' && i + 3 < bytes.len() {
            if let Some(b) = std::str::from_utf8(&bytes[i + 1..i + 4])
                .ok()
                .and_then(|digits| u8::from_str_radix(digits, 8).ok())
            {
                out.push(b);
                i += 4;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn volume_name(root: &std::path::Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.to_string_lossy().into_owned())
}

/// Find mounted cards holding a file this codeplug format can be written into.
///
/// Keyed on `export_format` rather than on a model or a driver, the same way
/// [`crate::commands::export::generate_codeplug`] picks its exporter — a format
/// with no card path simply finds nothing. Never errors: a card that cannot be
/// read is not offered, and an empty list means "use the picker".
#[tauri::command]
pub async fn find_memory_cards(format: String) -> Vec<MemoryCard> {
    tauri::async_runtime::spawn_blocking(move || match format.as_str() {
        "yaesu_ft5d_sd" => ft5d_cards(),
        "icom_id51_icf" => id51_cards(),
        "icom_id52_icf" => id52_cards(),
        "kenwood_thd75_sd" | "kenwood_thd75_opend74_sd" => thd75_cards(),
        "yaesu_ftm300_sd" => ftm300_cards(),
        "yaesu_ftm400_sd" => ftm400_cards(),
        "yaesu_ftm510_sd" => ftm510_cards(),
        "yaesu_ft1d_sd" => yaesu_family_cards("yaesu_ft1d_sd"),
        "yaesu_ft2d_sd" => yaesu_family_cards("yaesu_ft2d_sd"),
        "yaesu_ft3d_sd" => yaesu_family_cards("yaesu_ft3d_sd"),
        _ => Vec::new(),
    })
    .await
    .unwrap_or_default()
}

/// The FT5D writes to one fixed path, so there is nothing for the operator to
/// navigate to.
fn ft5d_cards() -> Vec<MemoryCard> {
    let mut out = Vec::new();
    for root in mounted_roots() {
        let path = root.join("FT5D").join("BACKUP").join("BACKUP.dat");
        let Ok(image) = std::fs::read(&path) else {
            continue;
        };
        // Validate rather than trust the name — a stale file from another
        // model would otherwise be offered as a safe target.
        if crate::radios::yaesu_ft5d::sd_image::validate_backup(&image).is_err() {
            continue;
        }
        out.push(MemoryCard {
            has_original: path.with_extension("dat.orig").exists(),
            volume: volume_name(&root),
            path: path.to_string_lossy().into_owned(),
        });
    }
    out
}

/// The FT5D's siblings (FT-1D, FT2D, FT3D) back up to `<MODEL>/BACKUP/BACKUP.dat`
/// the way it does. The folder is what names the model: the FT-1D's and
/// FT2D's files carry no model token, so the size and checksum are all the
/// file itself can be checked for.
fn yaesu_family_cards(format: &str) -> Vec<MemoryCard> {
    let Some(v) = crate::radios::yaesu_ft5d::family::variant_for_format(format) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for root in mounted_roots() {
        let path = root.join(v.folder).join("BACKUP").join("BACKUP.dat");
        let Ok(image) = std::fs::read(&path) else {
            continue;
        };
        if crate::radios::yaesu_ft5d::sd_image::validate_backup_v(v, &image).is_err() {
            continue;
        }
        out.push(MemoryCard {
            has_original: path.with_extension("dat.orig").exists(),
            volume: volume_name(&root),
            path: path.to_string_lossy().into_owned(),
        });
    }
    out
}

/// The FTM-300, like the FT5D, writes its ALL backup to one fixed path — the
/// path READ FROM SD → ALL loads back — so there is nothing to navigate to.
fn ftm300_cards() -> Vec<MemoryCard> {
    let mut out = Vec::new();
    for root in mounted_roots() {
        let path = root.join("FTM300D").join("BACKUP").join("CLNFTM300D.dat");
        let Ok(image) = std::fs::read(&path) else {
            continue;
        };
        if crate::radios::yaesu_ftm300::sd_image::validate_backup(&image).is_err() {
            continue;
        }
        out.push(MemoryCard {
            has_original: path.with_extension("dat.orig").exists(),
            volume: volume_name(&root),
            path: path.to_string_lossy().into_owned(),
        });
    }
    out
}

/// The FTM-400's ALL backup lands in a CLONE subfolder (MEMORY and SETUP hold
/// the partial backups, which this writer does not take): SD CARD → BACKUP →
/// Write to SD → ALL writes this path, Read from SD → ALL loads it back.
fn ftm400_cards() -> Vec<MemoryCard> {
    let mut out = Vec::new();
    for root in mounted_roots() {
        let path = root.join("FTM400D").join("BACKUP").join("CLONE").join("CLNFTM400D.dat");
        let Ok(image) = std::fs::read(&path) else {
            continue;
        };
        if crate::radios::yaesu_ftm400::sd_image::validate_backup(&image).is_err() {
            continue;
        }
        out.push(MemoryCard {
            has_original: path.with_extension("dat.orig").exists(),
            volume: volume_name(&root),
            path: path.to_string_lossy().into_owned(),
        });
    }
    out
}

/// The FTM-510 is the FTM-300's arrangement under its own folder and name:
/// Setup Menu 107 BACKUP → WRITE TO SD → ALL writes this path, READ FROM SD
/// → ALL loads it back.
fn ftm510_cards() -> Vec<MemoryCard> {
    let mut out = Vec::new();
    for root in mounted_roots() {
        let path = root.join("FTM510D").join("BACKUP").join("CLNFTM510D.dat");
        let Ok(image) = std::fs::read(&path) else {
            continue;
        };
        if crate::radios::yaesu_ftm510::sd_image::validate_backup(&image).is_err() {
            continue;
        }
        out.push(MemoryCard {
            has_original: path.with_extension("dat.orig").exists(),
            volume: volume_name(&root),
            path: path.to_string_lossy().into_owned(),
        });
    }
    out
}

/// The ID-51 Plus keeps its settings files in `ID-51/Setting/` and names them
/// itself, as the ID-52 does: what is offered is the **folder**, and the write
/// creates a new `SetYYYYMMDD_NN.icf` there from the newest file the radio
/// saved. Offered only if that folder holds a file this driver can use.
fn id51_cards() -> Vec<MemoryCard> {
    let mut out = Vec::new();
    for root in mounted_roots() {
        let dir = root.join("ID-51").join("Setting");
        if crate::radios::icom_id51::ID51_CARD.newest_settings_file(&dir).is_err() {
            continue;
        }
        out.push(MemoryCard {
            has_original: false,
            volume: volume_name(&root),
            path: dir.to_string_lossy().into_owned(),
        });
    }
    out
}

/// The ID-52 keeps its settings files in one fixed folder but names them
/// itself, so what gets offered is the **folder**, not a file: the write creates
/// a new `SetYYYYMMDD_NN.icf` in it rather than overwriting anything the
/// operator saved. One entry per card, so the "write straight to the card"
/// action appears exactly as it does for the FT5D.
///
/// A folder is only offered if it holds at least one file this driver can
/// actually use as a template — a file from another Icom, or one saved to an
/// older firmware layout, is no more use here than no file at all.
fn id52_cards() -> Vec<MemoryCard> {
    let mut out = Vec::new();
    for root in mounted_roots() {
        let dir = root.join("ID-52").join("Setting");
        let usable = std::fs::read_dir(&dir).is_ok_and(|entries| {
            entries.flatten().any(|e| {
                let p = e.path();
                p.extension().is_some_and(|x| x.eq_ignore_ascii_case("icf"))
                    && std::fs::read_to_string(&p).is_ok_and(|t| {
                        crate::radios::icom_id52::icf::IcfFile::parse(&t)
                            .is_ok_and(|f| {
                                crate::radios::icom_id52::check_is_an_id52_file(&f).is_ok()
                            })
                    })
            })
        });
        if !usable {
            continue;
        }
        out.push(MemoryCard {
            // Nothing of the operator's is modified, so there is no pristine
            // copy to keep and nothing for the UI to reassure them about.
            has_original: false,
            volume: volume_name(&root),
            path: dir.to_string_lossy().into_owned(),
        });
    }
    out
}

/// The TH-D75 names its own config files too, so — like the ID-52 — what gets
/// offered is the **folder**, `KENWOOD/TH-D75/SETTINGS/DATA`. The write builds a
/// new `MMDDYYYY_HHMMSS.d75` in it from the newest save there, so every file the
/// operator has taken off the radio survives untouched.
///
/// A folder counts only if it holds a file this driver can actually use as a
/// template. That is a stricter test than "there is a `.d75` in here": Kenwood's
/// own MCP-D75 software writes the full clone image into the same folder with
/// the same extension, and a partial save declares the same header as a good
/// one. Both parse-fail by name, and neither should make the card look ready.
fn thd75_cards() -> Vec<MemoryCard> {
    let mut out = Vec::new();
    for root in mounted_roots() {
        let dir = root
            .join("KENWOOD")
            .join("TH-D75")
            .join("SETTINGS")
            .join("DATA");
        let usable = std::fs::read_dir(&dir).is_ok_and(|entries| {
            entries.flatten().any(|e| {
                let p = e.path();
                p.extension().is_some_and(|x| x.eq_ignore_ascii_case("d75"))
                    && std::fs::read(&p).is_ok_and(|b| {
                        crate::radios::kenwood_thd75::d75::D75File::parse(&b).is_ok()
                    })
            })
        });
        if !usable {
            continue;
        }
        out.push(MemoryCard {
            // A new file every time, so there is nothing of the operator's to
            // keep a pristine copy of.
            has_original: false,
            volume: volume_name(&root),
            path: dir.to_string_lossy().into_owned(),
        });
    }
    out
}

/// The file-based sibling of [`read_radio_settings`]. The FT5D has no proven
/// cable modality, so its "radio" for settings purposes is the backup file its
/// own Back Up menu writes — the same file the codeplug export patches. Nothing
/// is written here, and no backup copy is taken, because the source file is
/// itself the operator's backup and is left untouched.
///
/// Returns the decoded settings for the profile form to merge; saving them is
/// the form's job, exactly as with the cable path.
#[tauri::command]
pub async fn read_ft5d_settings_from_backup(path: String) -> Result<RadioSettingsRead, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let image = std::fs::read(&path).map_err(|e| {
            format!(
                "Could not read {path}: {e}. Pick FT5D/BACKUP/BACKUP.dat from the \
                 radio's microSD card."
            )
        })?;
        crate::radios::yaesu_ft5d::sd_image::validate_backup(&image)?;
        let settings = crate::radios::yaesu_ft5d::settings::decode_settings(&image);
        let count = settings.as_object().map(|o| o.len()).unwrap_or(0);
        Ok(RadioSettingsRead {
            settings,
            count,
            backup_path: path,
        })
    })
    .await
    .estr()?
}

/// [`read_ft5d_settings_from_backup`] for the FT5D's siblings, keyed on the
/// card format (`yaesu_ft1d_sd`, `yaesu_ft2d_sd`, `yaesu_ft3d_sd`). Refuses a
/// file sitting in another family model's folder before decoding anything.
#[tauri::command]
pub async fn read_yaesu_family_settings_from_backup(
    format: String,
    path: String,
) -> Result<RadioSettingsRead, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let v = crate::radios::yaesu_ft5d::family::variant_for_format(&format)
            .ok_or_else(|| format!("{format} is not a Yaesu FT-1D / FT2D / FT3D card format"))?;
        if let Some(e) = crate::radios::yaesu_ft5d::family::folder_mismatch(v, &path) {
            return Err(e);
        }
        let image = std::fs::read(&path).map_err(|e| {
            format!(
                "Could not read {path}: {e}. Pick {}/BACKUP/BACKUP.dat from the \
                 radio's microSD card.",
                v.folder
            )
        })?;
        let settings = crate::radios::yaesu_ft5d::sd_image::read_settings_v(v, &image)?;
        let count = settings.as_object().map(|o| o.len()).unwrap_or(0);
        Ok(RadioSettingsRead {
            settings,
            count,
            backup_path: path,
        })
    })
    .await
    .estr()?
}

/// The FTM-300's version of [`read_ft5d_settings_from_backup`], reading the
/// `CLNFTM300D.dat` the radio writes with SD CARD → BACKUP → WRITE TO SD → ALL.
#[tauri::command]
pub async fn read_ftm300_settings_from_backup(path: String) -> Result<RadioSettingsRead, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let image = std::fs::read(&path).map_err(|e| {
            format!(
                "Could not read {path}: {e}. Pick FTM300D/BACKUP/CLNFTM300D.dat from the \
                 radio's microSD card."
            )
        })?;
        crate::radios::yaesu_ftm300::sd_image::validate_backup(&image)?;
        let settings = crate::radios::yaesu_ftm300::settings::decode_settings(&image);
        let count = settings.as_object().map(|o| o.len()).unwrap_or(0);
        Ok(RadioSettingsRead {
            settings,
            count,
            backup_path: path,
        })
    })
    .await
    .estr()?
}

/// The FTM-400's version of [`read_ftm300_settings_from_backup`], reading the
/// `CLNFTM400D.dat` the radio writes with SD CARD → BACKUP → Write to SD → ALL.
#[tauri::command]
pub async fn read_ftm400_settings_from_backup(path: String) -> Result<RadioSettingsRead, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let image = std::fs::read(&path).map_err(|e| {
            format!(
                "Could not read {path}: {e}. Pick FTM400D/BACKUP/CLONE/CLNFTM400D.dat from the \
                 radio's microSD card."
            )
        })?;
        crate::radios::yaesu_ftm400::sd_image::validate_backup(&image)?;
        let settings = crate::radios::yaesu_ftm400::settings::decode_settings(&image);
        let count = settings.as_object().map(|o| o.len()).unwrap_or(0);
        Ok(RadioSettingsRead {
            settings,
            count,
            backup_path: path,
        })
    })
    .await
    .estr()?
}

/// The FTM-510's version of [`read_ftm300_settings_from_backup`], reading the
/// `CLNFTM510D.dat` the radio writes with Setup Menu 107 BACKUP → WRITE TO SD →
/// ALL.
#[tauri::command]
pub async fn read_ftm510_settings_from_backup(path: String) -> Result<RadioSettingsRead, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let image = std::fs::read(&path).map_err(|e| {
            format!(
                "Could not read {path}: {e}. Pick FTM510D/BACKUP/CLNFTM510D.dat from the \
                 radio's microSD card."
            )
        })?;
        crate::radios::yaesu_ftm510::sd_image::validate_backup(&image)?;
        let settings = crate::radios::yaesu_ftm510::settings::decode_settings(&image);
        let count = settings.as_object().map(|o| o.len()).unwrap_or(0);
        Ok(RadioSettingsRead {
            settings,
            count,
            backup_path: path,
        })
    })
    .await
    .estr()?
}

/// The ID-52's version of [`read_ft5d_settings_from_backup`], reading the `.icf`
/// the radio writes with `SET > SD Card > Save Setting`.
///
/// Nothing is written here. The values land in the profile form, and they go
/// back out into an `.icf` when the codeplug is written to the card — one file
/// carries the memories and the settings together, because `Load Setting > ALL`
/// restores both in one operation.
#[tauri::command]
pub async fn read_id52_settings_from_card(path: String) -> Result<RadioSettingsRead, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let text = std::fs::read_to_string(&path).map_err(|e| {
            format!(
                "Could not read {path}: {e}. Pick a settings file from ID-52/Setting/ on \
                 the radio's microSD card — save one with SET > SD Card > Save Setting if \
                 it is not there."
            )
        })?;
        let icf = crate::radios::icom_id52::icf::IcfFile::parse(&text)?;
        crate::radios::icom_id52::check_is_an_id52_file(&icf)?;
        let settings = crate::radios::icom_id52::settings::decode_settings(icf.image());
        let count = settings.as_object().map(|o| o.len()).unwrap_or(0);
        Ok(RadioSettingsRead {
            settings,
            count,
            backup_path: path,
        })
    })
    .await
    .estr()?
}

/// The ID-51 Plus's version of [`read_id52_settings_from_card`], reading the
/// `.icf` the radio writes with MENU > SD Card > Save Setting. Nothing is
/// written; the values land in the profile form and ride back out in the same
/// file as the memories.
#[tauri::command]
pub async fn read_id51_settings_from_card(path: String) -> Result<RadioSettingsRead, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let text = std::fs::read_to_string(&path).map_err(|e| {
            format!(
                "Could not read {path}: {e}. Pick a settings file from ID-51/Setting/ on the \
                 radio's microSD card — save one with MENU > SD Card > Save Setting if it is \
                 not there."
            )
        })?;
        let icf = crate::radios::icom_id52::icf::IcfFile::parse(&text)?;
        crate::radios::icom_id51::check_is_an_id51_file(&icf)?;
        let settings = crate::radios::icom_id51::settings::decode_settings(icf.image());
        let count = settings.as_object().map(|o| o.len()).unwrap_or(0);
        Ok(RadioSettingsRead {
            settings,
            count,
            backup_path: path,
        })
    })
    .await
    .estr()?
}

/// The TH-D75's version of the same, reading the `.d75` the radio writes to its
/// microSD card.
///
/// Nothing is written here. The values land in the profile form and go back out
/// into a `.d75` when the codeplug is written, the way the ID-52's do — this
/// radio also carries memories and settings in one file.
///
/// Offsets in the settings table are BODY offsets, so the decoder gets
/// `d75.body()` rather than the whole file.
#[tauri::command]
pub async fn read_thd75_settings_from_card(path: String) -> Result<RadioSettingsRead, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(&path).map_err(|e| {
            format!(
                "Could not read {path}: {e}. Pick a config file from \
                 KENWOOD/TH-D75/SETTINGS/DATA/ on the radio's microSD card — save one \
                 with Menu > Configuration > SD Card > Save Setting if it is not there."
            )
        })?;
        let d75 = crate::radios::kenwood_thd75::d75::D75File::parse(&bytes)?;
        let settings = crate::radios::kenwood_thd75::settings::decode_settings(d75.body());
        let count = settings.as_object().map(|o| o.len()).unwrap_or(0);
        Ok(RadioSettingsRead {
            settings,
            count,
            backup_path: path,
        })
    })
    .await
    .estr()?
}

/// Push a saved radio profile's non-channel settings to the connected radio,
/// leaving channels untouched. Every driver takes a mandatory backup before the
/// first byte goes out; the returned report says how to verify (in-session
/// read-back on the clone radios, a fresh-session byte-diff against
/// `expected_path` on the AnyTone). Brick-capable — UI-gated with an ack.
///
/// Registry-dispatched (Chunk 3.6d) — replaces `apply_tdh3_profile` and
/// `program_anytone_settings`. The AnyTone command took a `codeplug_id` purely
/// to reach its profile's model; settings belong to the profile, so this one is
/// profile-anchored like the TD-H3's always was.
#[tauri::command]
pub async fn write_radio_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    profile_id: i64,
    port: String,
) -> Result<SettingsWriteReport, String> {
    let target = profile_target(&state.pool, profile_id).await?;
    let writer = target.driver.as_settings_writer().ok_or_else(|| {
        format!(
            "{} cannot have settings written on their own — they go out with the \
             channels when you program a codeplug.",
            target.driver.display_name()
        )
    })?;

    let saved: Option<String> =
        sqlx::query_scalar("SELECT non_channel_settings FROM radio_profiles WHERE id = ?1")
            .bind(profile_id)
            .fetch_optional(&state.pool)
            .await
            .estr()?
            .flatten();
    let saved = saved.ok_or(
        "This profile has no saved settings to apply. Open it under Radios, run \
         \"Download from radio\", and save first.",
    )?;
    let mut settings: serde_json::Value = serde_json::from_str(&saved)
        .map_err(|e| format!("saved profile settings are not valid JSON: {e}"))?;
    // A value outside the range its schema declares would be cast down to a
    // byte by whichever encoder this driver uses and land on the radio as a
    // different setting entirely, so it is dropped here rather than written
    // (#87). The report says which, so a field that stayed behind is visible.
    let dropped = crate::radios::settings_bounds::strip_out_of_range(&target.schema, &mut settings);

    let backup_dir = app.path().app_data_dir().estr()?.join("radio-backups");
    std::fs::create_dir_all(&backup_dir).estr()?;

    let op_app = app.clone();
    let mut report = tauri::async_runtime::spawn_blocking(move || {
        // One radio operation per port: this guard lives for the whole blocking
        // session and releases on the way out, panic included. (#67)
        let _port_guard = crate::radios::port_lock::claim(&port)?;
        crate::radios::operator::with_sink(operator_sink(&op_app), || {
            writer.write_settings(&port, &settings, &target.schema, &backup_dir)
        })
    })
    .await
    .estr()??;
    if let Some(line) = crate::radios::settings_bounds::note_line(&dropped) {
        report.note = Some(match report.note {
            Some(existing) => format!("{existing} {line}"),
            None => line,
        });
    }
    Ok(report)
}

/// What a settings-only card write produced.
#[derive(Serialize, Debug)]
pub struct CardSettingsWritten {
    /// Settings that now hold the profile's value.
    pub fields_written: usize,
    /// The file written — a new one beside the radio's saves, or the picked
    /// file patched in place, by the format's own rule.
    pub path: String,
    /// Values left out because they are outside their schema's range (#87).
    pub note: Option<String>,
}

/// Write a profile's settings into a card radio's own file, every memory left
/// as the file has it — the card counterpart of [`write_radio_settings`]. The
/// radio then loads the file from its own menu, exactly as after an export.
///
/// The target goes through the format's `resolve_target` and the same
/// file-type check as a codeplug export, so it obeys the same file rules (a new
/// file beside the saves, or the picked file in place with its `.orig`).
#[tauri::command]
pub async fn write_card_settings(
    state: State<'_, AppState>,
    profile_id: i64,
    path: String,
) -> Result<CardSettingsWritten, String> {
    let target = profile_target(&state.pool, profile_id).await?;
    let saved: Option<String> =
        sqlx::query_scalar("SELECT non_channel_settings FROM radio_profiles WHERE id = ?1")
            .bind(profile_id)
            .fetch_optional(&state.pool)
            .await
            .estr()?
            .flatten();
    // After the last await: the exporter is not Sync, so it must not be held
    // across one.
    let exporter = target
        .driver
        .as_codeplug_exporter()
        .filter(|e| e.as_card_settings_writer().is_some())
        .ok_or_else(|| {
            format!(
                "{} has no card file that takes settings on their own.",
                target.driver.display_name()
            )
        })?;
    let saved = saved.ok_or(
        "This profile has no saved settings to write. Load them from the radio's card, \
         or set some, and Save first.",
    )?;
    let mut settings: serde_json::Value = serde_json::from_str(&saved)
        .map_err(|e| format!("saved profile settings are not valid JSON: {e}"))?;
    let dropped = crate::radios::settings_bounds::strip_out_of_range(&target.schema, &mut settings);
    let map = settings.as_object().ok_or("saved profile settings are not an object")?;

    let file = exporter.resolve_target(&path)?;
    crate::commands::write_paths::check_write_target(&file, exporter.target_extensions())?;
    let writer = exporter.as_card_settings_writer().expect("checked above");
    let (fields_written, notes) = writer.export_settings_noting(&file, map)?;
    Ok(CardSettingsWritten {
        fields_written,
        path: file,
        note: crate::radios::settings_bounds::note_line_with(&dropped, &notes),
    })
}

/// Push the DMR **call-sign database** (caller-ID / "UserDB") to a radio that
/// has one: pull a capacity-capped, country/continent-prioritized batch from
/// the local `dmr_users` library and hand it to the driver, which owns the
/// on-flash layout and the write discipline.
///
/// Radio-wide rather than codeplug-scoped: the codeplug only names the radio.
/// Verification is the driver's — the AnyTone's is FUNCTIONAL (the radio's own
/// caller-ID screen), the MD-380 reads its database back (`verified`).
/// Brick-capable; UI-gated.
///
/// Registry-dispatched (Chunk 3.6d) — replaces `program_anytone_callsign_db`.
#[tauri::command]
pub async fn write_callsign_db(
    state: State<'_, AppState>,
    codeplug_id: i64,
    port: String,
    max_count: Option<i64>,
    priority_countries: Vec<String>,
) -> Result<CallsignDbReport, String> {
    // The radio comes from the codeplug's model, as for `program_radio`: the
    // database is the library's, so a profile has nothing to add to it.
    let model = export::codeplug_model(&state.pool, codeplug_id).await?;
    let db_writer = registry::driver_for_model(&model)
        .and_then(|d| d.as_callsign_db_writer())
        .ok_or_else(|| format!("{} has no on-board call-sign database", model.display_name))?;

    let records = callsign_records(&state.pool, max_count, &priority_countries).await?;

    // Checked on the COMBINED set, not on the users alone: a codeplug with
    // talkgroups but no downloaded user library is still worth writing — it is
    // exactly what gives the TX screen its names.
    if records.is_empty() {
        return Err(crate::radios::driver::NO_DMR_USERS.to_string());
    }

    tauri::async_runtime::spawn_blocking(move || {
        // One radio operation per port: this guard lives for the whole blocking
        // session and releases on the way out, panic included. (#67)
        let _port_guard = crate::radios::port_lock::claim(&port)?;
        db_writer.write_callsign_db(&port, &records)
    })
    .await
    .estr()?
}

/// Everything a call-sign database write carries: the library's users, capped
/// and prioritized, then the talkgroup library as group-call entries.
pub(crate) async fn callsign_records(
    pool: &sqlx::SqlitePool,
    max_count: Option<i64>,
    priority_countries: &[String],
) -> Result<Vec<CallsignRecord>, String> {
    let mut records = user_records(pool, max_count, priority_countries).await?;

    // Append the talkgroup library as GROUP-call entries (issue #30). The
    // caller-ID DB is what the radio's TX screen resolves a talkgroup ID
    // through, so a DB holding only individual users leaves TX showing a bare
    // number. `talkgroups` is a global reusable library, not codeplug-scoped,
    // which matches this command being radio-wide.
    //
    // Appended AFTER the users so that on a number collision the hand-curated
    // talkgroup wins the encoder's last-wins dedup. `max_count` deliberately
    // does not apply: it caps the bulk user library, and the talkgroups are the
    // few dozen entries the user actually cares about naming.
    let talkgroups: Vec<(i64, String, String)> =
        sqlx::query_as("SELECT tg_number, name, call_type FROM talkgroups ORDER BY tg_number")
            .fetch_all(pool)
            .await
            .estr()?;
    records.extend(talkgroups.into_iter().map(|(tg_number, name, call_type)| {
        CallsignRecord {
            dmr_id: tg_number.max(0) as u32,
            // The library models a "talkgroup" that is really a private contact
            // (call_type 'Private'), so honour the column rather than assuming.
            group_call: !call_type.eq_ignore_ascii_case("private"),
            // Description field 1 ("name") is what the TX screen renders for a
            // group call — HW-proven (s76): TG 31088 displayed "Colorado HD" in
            // full, not the 8-char "Colorado" that field 3 ("call") would have
            // been truncated to. A talkgroup has no callsign, so field 3 stays
            // empty; do not put the name there too.
            name,
            callsign: String::new(),
            city: None,
            state: None,
            country: None,
            comment: None,
        }
    }));
    Ok(records)
}

/// The library's DMR users, capped and prioritized, as call-sign records.
async fn user_records(
    pool: &sqlx::SqlitePool,
    max_count: Option<i64>,
    priority_countries: &[String],
) -> Result<Vec<CallsignRecord>, String> {
    let users = select_prioritized_dmr_users(pool, max_count, priority_countries).await?;
    Ok(users
        .into_iter()
        .map(|u| CallsignRecord {
            dmr_id: u.dmr_id as u32,
            group_call: false,
            name: u.display_name(),
            callsign: u.callsign,
            city: u.city,
            state: u.state,
            country: u.country,
            comment: u.remarks,
        })
        .collect())
}

/// Which library users a program puts in the codeplug's spare contacts — the
/// same cap and priority the call-sign DB write takes.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct UserContactFill {
    pub max_count: Option<i64>,
    pub priority_countries: Vec<String>,
}

// ============================================================
// Write / upload
// ============================================================

/// Program a codeplug to whichever radio it targets.
///
/// Registry-dispatched (Chunk 3.6e). Two programming models coexist behind one
/// command, which is why the dispatch is on capability rather than a driver key:
///
///   * [`CodeplugProgrammer`] radios (AnyTone D890UV) are programmed from DB
///     state as a full replace — channels *plus* zones, scan lists, and contacts
///     — so they get the whole resolved payload.
///   * [`ImageProgrammer`] radios (UV-5R, TD-H3) are clone radios: the codeplug's
///     channels are patched into a freshly-read image, alongside the profile's
///     settings on radios that write them during a program.
///
/// `CodeplugProgrammer` is tried first: a radio advertising both would be one
/// that can do the richer DB-driven program, and that is the better write.
///
/// Brick-capable — every driver takes a mandatory backup before the first byte,
/// and the UI gates this behind an explicit acknowledgement.
#[tauri::command]
pub async fn program_radio(
    app: AppHandle,
    state: State<'_, AppState>,
    codeplug_id: i64,
    port: String,
    user_contacts: Option<UserContactFill>,
) -> Result<CodeplugProgramReport, String> {
    let model = export::codeplug_model(&state.pool, codeplug_id).await?;
    let driver = registry::driver_for_model(&model).ok_or_else(|| {
        format!(
            "no live-radio driver for {} — it is export-only",
            model.display_name
        )
    })?;

    // Refused for every other driver, not ignored: a fill the operator chose
    // must not silently become a program without it.
    let capacity = driver.as_codeplug_programmer().and_then(|p| p.user_contact_capacity());
    if user_contacts.is_some() && capacity.is_none() {
        return Err(format!(
            "{} has no codeplug contact list to fill with DMR users",
            model.display_name
        ));
    }

    let backup_dir = app.path().app_data_dir().estr()?.join("radio-backups");
    std::fs::create_dir_all(&backup_dir).estr()?;

    let report = if let Some(programmer) = driver.as_codeplug_programmer() {
        // `resolved` owns every row the planner needs, so it moves into the
        // blocking task wholesale — the payload borrows from it in there.
        let mut resolved = export::resolve_codeplug_payload(&state.pool, codeplug_id).await?;
        if let (Some(fill), Some(cap)) = (&user_contacts, capacity) {
            // Never more than the radio can hold, whatever the request says:
            // the planner keeps at most `cap`, so the rest is only memory.
            let cap = cap as i64;
            let max = fill.max_count.map_or(cap, |m| m.min(cap));
            resolved.contact_users =
                user_records(&state.pool, Some(max), &fill.priority_countries).await?;
            if resolved.contact_users.is_empty() {
                return Err(crate::radios::driver::NO_DMR_USERS.to_string());
            }
        }
        let report = tauri::async_runtime::spawn_blocking(move || {
            // One radio operation per port: this guard lives for the whole
            // blocking session and releases on the way out, panic included. (#67)
            let _port_guard = crate::radios::port_lock::claim(&port)?;
            programmer.program(&port, &resolved.payload(), &backup_dir)
        })
        .await
        .estr()??;
        program_report_to_generic(report)
    } else if let Some(imager) = driver.as_image_programmer() {
        // How the channels land in memory. Two layouts, chosen by the model:
        //
        // * Fixed-zone radios (the BT-9000: 10 blocks of 99, the last one 69
        //   long, and a memory's zone is its index / 99) get one channel list
        //   per zone, so the zones the operator switches between on the radio
        //   ARE the codeplug's lists.
        //   Slots are deliberately NOT dense — the gap after a short list is
        //   what keeps the next list in its own zone.
        // * Everything else packs contiguously from slot 0; excluded (e.g.
        //   digital-mode) channels drop out and the rest close up behind them.
        // What the codeplug asks for, before any layout: the emptiness test
        // below has to tell "nothing to program" apart from "nothing could be
        // placed", and only the flat resolution knows the difference.
        let (_model, slots_wanted) =
            export::resolve_codeplug_slots(&state.pool, codeplug_id).await?;
        let (slots, zones, mut layout_warnings) =
            match export::fixed_zone_layout(&model) {
                Some(layout) => {
                    let (_model, zoned) =
                        export::resolve_codeplug_zone_slots(&state.pool, codeplug_id, layout)
                            .await?;
                    // ⚠ A layout that placed NOTHING must not reach the port.
                    // `program_codeplug` refuses a codeplug with more channels
                    // than the radio holds — but after the zone layout runs, an
                    // over-capacity codeplug arrives as an EMPTY slot list
                    // instead of an over-long one, so that guard cannot fire and
                    // the write would sail through, blanking all 960 memories to
                    // "match" a codeplug whose channels it could not place.
                    if zoned.slots.is_empty() && !slots_wanted.is_empty() {
                        return Err(format!(
                            "None of this codeplug's channel lists fit in the \
                             {}'s {} zones, so programming it would clear the radio \
                             rather than fill it.\n\n{}",
                            model.display_name,
                            layout.zones,
                            zoned.warnings.join("\n")
                        ));
                    }
                    (zoned.slots, zoned.zones, zoned.warnings)
                }
                None => (slots_wanted, Vec::new(), Vec::new()),
            };

        // The radio profile's settings + the model's schema. Used by the
        // UV-5R and the BT-9000, whose settings live inside the image the
        // program uploads; the TD-H3 ignores them and pushes settings through
        // its separate, explicitly-acknowledged settings write. Which drivers
        // use them is not guesswork — `carries_profile_settings` declares it,
        // and the Program dialog's banner is written from that flag.
        let profile_settings: Option<String> = sqlx::query_scalar(
            "SELECT rp.non_channel_settings FROM codeplugs cp \
             JOIN radio_profiles rp ON rp.id = cp.radio_profile_id WHERE cp.id = ?1",
        )
        .bind(codeplug_id)
        .fetch_optional(&state.pool)
        .await
        .estr()?
        .flatten();
        let schema = model.non_channel_settings_schema.clone();

        // The channel lists as named banks of the slots just placed. Read only
        // by a radio whose banks name arbitrary memories (the ID-5100).
        let banks = export::resolve_codeplug_banks(&state.pool, codeplug_id, &slots).await?;

        // Per-memory options, only the ones this radio has: a codeplug moved here
        // from another radio may still hold that one's.
        let mut memory_options: std::collections::HashMap<i64, std::collections::BTreeMap<String, String>> =
            std::collections::HashMap::new();
        if !driver.memory_options().is_empty() {
            for o in crate::commands::codeplugs::codeplug_channel_options(&state.pool, codeplug_id).await? {
                if driver.memory_options().iter().any(|m| m.key == o.option_key) {
                    memory_options.entry(o.channel_id).or_default().insert(o.option_key, o.value);
                }
            }
        }

        // Label the pre-write backup with the codeplug name so several
        // codeplugs for one radio stay distinguishable when restoring.
        let label: String = sqlx::query_scalar("SELECT name FROM codeplugs WHERE id = ?1")
            .bind(codeplug_id)
            .fetch_one(&state.pool)
            .await
            .estr()?;

        // Resolved out here so a value the schema says the radio cannot take is
        // dropped before the port is opened — the encoder past this point casts
        // straight down to a byte, which is how 300 was programmed as 44 (#87).
        let mut dropped: Vec<String> = Vec::new();
        let settings: Option<(serde_json::Value, String)> = match (&profile_settings, &schema) {
            (Some(s), Some(schema)) => {
                let mut value: serde_json::Value = serde_json::from_str(s)
                    .map_err(|e| format!("saved profile settings are not valid JSON: {e}"))?;
                dropped = crate::radios::settings_bounds::strip_out_of_range(schema, &mut value);
                Some((value, schema.clone()))
            }
            _ => None,
        };

        let zone_count = zones.len();
        let op_app = app.clone();
        let mut report = tauri::async_runtime::spawn_blocking(move || {
            // One radio operation per port: this guard lives for the whole
            // blocking session and releases on the way out, panic included. (#67)
            let _port_guard = crate::radios::port_lock::claim(&port)?;
            let req = ImageProgramRequest {
                model: &model,
                channels: &slots,
                banks: &banks,
                zones: &zones,
                settings: settings.as_ref().map(|(v, s)| (v, s.as_str())),
                memory_options: &memory_options,
                backup_dir: &backup_dir,
                label: &label,
            };
            crate::radios::operator::with_sink(operator_sink(&op_app), || {
                imager.program_codeplug(&port, &req)
            })
        })
        .await
        .estr()??;
        report
            .warnings
            .extend(crate::radios::settings_bounds::note_line(&dropped));
        // The zone layout is the command layer's, not the driver's: on these
        // radios a zone is a range of slots, so the driver only ever saw
        // channels at the positions this function chose for them.
        report.zones_written = zone_count;
        report.warnings.append(&mut layout_warnings);
        report
    } else {
        return Err(format!(
            "{} cannot be programmed over the cable",
            driver.display_name()
        ));
    };

    // Every block ack'd, so record this as the codeplug's last program time (the
    // Codeplugs screen shows "Programmed <date>"). Verification is best-effort
    // and deliberately does not gate the stamp.
    // The digest lets the dashboard say when the radio has fallen behind; a
    // failure to compute it must not fail a write that already succeeded.
    let fingerprint = crate::commands::export::codeplug_fingerprint(&state.pool, codeplug_id)
        .await
        .ok();
    sqlx::query(
        "UPDATE codeplugs SET last_exported = CURRENT_TIMESTAMP, last_export_kind = 'radio', \
         programmed_fingerprint = ?2 WHERE id = ?1",
    )
    .bind(codeplug_id)
    .bind(fingerprint)
    .execute(&state.pool)
    .await
    .estr()?;

    Ok(report)
}

/// Widen a [`CodeplugProgrammer`] report into the unified shape. The DB-driven
/// path reports zones/scan lists/contacts and an `.expected.bin` for a
/// fresh-session byte-diff, but cannot read back in-session (the commit reboots
/// the radio), so `verified` stays `None`.
fn program_report_to_generic(r: ProgramReport) -> CodeplugProgramReport {
    CodeplugProgramReport {
        channels_written: r.channels_written,
        slots_cleared: r.slots_cleared,
        settings_written: None,
        zones_written: r.zones_written,
        zones_cleared: r.zones_cleared,
        banks_written: 0,
        scan_lists_written: r.scan_lists_written,
        scan_lists_cleared: r.scan_lists_cleared,
        contacts_written: r.contacts_written,
        contacts_cleared: r.contacts_cleared,
        verified: r.verified,
        note: Some(r.note),
        backup_path: r.backup_path,
        expected_path: Some(r.expected_path),
        windows_written: r.windows_written,
        channels: r.channels,
        skipped: r.skipped,
        warnings: r.warnings,
    }
}

#[derive(Serialize, Debug)]
pub struct RestoreResult {
    pub bytes: usize,
    pub source: String,
}

/// Put a picture on the radio for it to show while it starts. Returns the path of
/// the backup taken first. The file is checked before the port is opened.
#[tauri::command]
pub async fn write_startup_picture(
    app: AppHandle,
    driver_key: String,
    port: String,
    path: String,
) -> Result<String, String> {
    let driver = driver(&driver_key)?;
    let writer = driver.as_startup_picture_writer().ok_or_else(|| {
        format!("{} has no startup picture this app can write.", driver.display_name())
    })?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
    let backup = app
        .path()
        .app_data_dir()
        .estr()?
        .join("radio-backups")
        .join(format!("{driver_key}-{stamp}.img"));
    tauri::async_runtime::spawn_blocking(move || {
        let file = std::fs::read(&path).map_err(|e| format!("could not read {path}: {e}"))?;
        writer.check_picture(&file)?;
        let _port_guard = crate::radios::port_lock::claim(&port)?;
        writer.write_picture(&port, &file, &backup)?;
        Ok(backup.to_string_lossy().into_owned())
    })
    .await
    .estr()?
}

/// Restore a previously-saved backup image to the radio — the recovery path
/// after a bad write.
///
/// Registry-dispatched, and it takes a `driver_key` for the same reason
/// `identify`/`download_image` do: a bare port name carries no model hint, and
/// this command writes a whole image into flash. Only drivers implementing
/// [`ImageRestorer`] reach it, which is also what the dialog gates its button
/// on — the button used to appear for every clone radio while the body of this
/// function spoke UV-5R and nothing else.
#[tauri::command]
pub async fn restore_image(
    app: AppHandle,
    driver_key: String,
    port: String,
    path: String,
) -> Result<RestoreResult, String> {
    restore_image_from(Some(move || operator_sink(&app)), driver_key, port, path).await
}

/// [`restore_image`]'s body. `sink` builds the operator-step sink on the
/// session's thread; it is `None` only in tests, which have no window.
///
/// ⚠ A sink FACTORY, not an `AppHandle`: a test that so much as names
/// `AppHandle` links Tauri's window runtime into the test binary, and on
/// Windows that binary then dies at load with STATUS_ENTRYPOINT_NOT_FOUND —
/// the runtime imports functions that resolve only under the app's manifest,
/// which a test executable does not carry (PR #153's first CI run).
async fn restore_image_from<F>(
    sink: Option<F>,
    driver_key: String,
    port: String,
    path: String,
) -> Result<RestoreResult, String>
where
    F: FnOnce() -> crate::radios::operator::Sink + Send + 'static,
{
    let driver = driver(&driver_key)?;
    let restorer = driver.as_image_restorer().ok_or_else(|| {
        format!(
            "{} cannot put a backup back over the cable yet. The file is still a complete \
             copy of the radio's memory — keep it.",
            driver.display_name()
        )
    })?;

    tauri::async_runtime::spawn_blocking(move || {
        // One radio operation per port: this guard lives for the whole blocking
        // session and releases on the way out, panic included. (#67)
        let _port_guard = crate::radios::port_lock::claim(&port)?;
        let image = std::fs::read(&path).map_err(|e| format!("could not read {path}: {e}"))?;
        // Validate the FILE, not just the port: `radio-backups/` holds backups
        // for every radio, and this path writes whatever it is handed straight
        // into flash. (#61)
        restorer
            .check_restore_image(&image)
            .map_err(|e| format!("{path}: {e}"))?;
        let file_name = std::path::Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        restorer
            .check_restore_file_name(&file_name)
            .map_err(|e| format!("{path}: {e}"))?;
        match sink {
            Some(make) => crate::radios::operator::with_sink(make(), || {
                restorer.restore_image(&port, &image)
            })?,
            None => restorer.restore_image(&port, &image)?,
        }
        Ok(RestoreResult {
            bytes: restorer.restore_len(&image),
            source: path,
        })
    })
    .await
    .estr()?
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No window in a test: a typed `None` that never names Tauri's runtime.
    const NO_SINK: Option<fn() -> crate::radios::operator::Sink> = None;

    /// A restore is now dispatched by driver key, and a driver that cannot put
    /// a backup back says so instead of speaking somebody else's protocol at
    /// the radio.
    ///
    /// This is the shape of the bug: `restore_image` opened the port with UV-5R
    /// timings and sent the UV-5R handshake no matter which radio was on the
    /// cable, while the dialog offered the button to every clone radio.
    #[tokio::test]
    async fn a_driver_that_cannot_restore_says_so_before_touching_the_port() {
        let err = restore_image_from(
            NO_SINK,
            "kenwood_thd75".into(),
            "/dev/cu.nonesuch-restore-thd75".into(),
            "/nonexistent.img".into(),
        )
        .await
        .unwrap_err();
        assert!(err.contains("cannot put a backup back"), "{err}");
        // …and it does not tell the operator to throw the file away.
        assert!(err.contains("keep it"), "{err}");
    }

    #[tokio::test]
    async fn an_unknown_driver_key_is_refused() {
        assert!(restore_image_from(NO_SINK, "no_such_radio".into(), "p".into(), "f".into())
            .await
            .is_err());
    }

    /// The FILE is checked before the port is opened, so pointing a UV-5R at a
    /// TD-H3 backup fails on the file rather than on a serial timeout — and the
    /// error names the file. (#61's rule, now running per driver.)
    #[tokio::test]
    async fn the_wrong_radios_backup_is_refused_before_any_port_is_opened() {
        let path = std::env::temp_dir().join("cpm-restore-dispatch-test.img");
        // A TD-H3-shaped image: right length for that radio, wrong for a UV-5R.
        std::fs::write(&path, vec![0u8; 0x2008]).unwrap();
        let err = restore_image_from(
            NO_SINK,
            "baofeng_uv5r".into(),
            // A port name of this test's own. `port_lock` is process-wide and
            // tests run in parallel, so two restore tests on one fake port
            // can find it "already running" (it failed on Ubuntu CI once).
            "/dev/cu.nonesuch-restore-uv5r".into(),
            path.to_string_lossy().into_owned(),
        )
        .await
        .unwrap_err();
        assert!(err.contains("a UV-5R backup is"), "{err}");
        assert!(err.contains("cpm-restore-dispatch-test.img"), "{err}");
        let _ = std::fs::remove_file(&path);
    }

    /// A UV-K5 image does not say which firmware wrote it, so the egzumer
    /// model's restore goes by the name every egzumer backup is given, and a
    /// stock backup is refused before any port is opened (review finding,
    /// 2026-11-30).
    #[tokio::test]
    async fn a_stock_k5_backup_is_not_restored_onto_the_egzumer_model() {
        let path = std::env::temp_dir().join("uvk5-prewrite-restore-test.img");
        std::fs::write(&path, vec![0xFFu8; 0x2000]).unwrap();
        let err = restore_image_from(
            NO_SINK,
            "quansheng_uvk5_egzumer".into(),
            "/dev/cu.nonesuch-restore-egzumer".into(),
            path.to_string_lossy().into_owned(),
        )
        .await
        .unwrap_err();
        assert!(err.contains("not marked as an egzumer backup"), "{err}");
        let _ = std::fs::remove_file(&path);
    }

    /// A real Ubuntu mount table, of the shape the box that reproduced #106
    /// writes: the card is under /media/<user>/, which the old code never
    /// looked at because it read /Volumes and got an error it threw away.
    const UBUNTU_MOUNTS: &str = "\
sysfs /sys sysfs rw,nosuid,nodev,noexec,relatime 0 0
proc /proc proc rw,nosuid,nodev,noexec,relatime 0 0
/dev/sda2 / ext4 rw,relatime,errors=remount-ro 0 0
/dev/sda1 /boot/efi vfat rw,relatime,fmask=0077,dmask=0077 0 0
tmpfs /run/user/1000 tmpfs rw,nosuid,nodev,relatime,size=1608276k 0 0
/dev/mmcblk0p1 /media/tim/FT5D vfat rw,nosuid,nodev,relatime,uid=1000,gid=1000 0 0
/dev/sdb1 /run/media/tim/ID-52 exfat rw,nosuid,nodev,relatime,uid=1000 0 0
/dev/sdc1 /mnt/MY\\040CARD vfat rw,relatime,uid=1000,gid=1000 0 0
";

    /// #106: on Linux the card is found through the mount table, wherever the
    /// desktop or the operator put it — Debian/Ubuntu's /media/<user>,
    /// Fedora/Arch's /run/media/<user>, and a hand mount under /mnt all count.
    #[test]
    fn a_linux_card_is_found_wherever_it_was_mounted() {
        let roots = parse_proc_mounts(UBUNTU_MOUNTS);
        assert!(roots.contains(&std::path::PathBuf::from("/media/tim/FT5D")), "{roots:?}");
        assert!(roots.contains(&std::path::PathBuf::from("/run/media/tim/ID-52")), "{roots:?}");
        // The escape is undone, so joining FT5D/BACKUP onto it names a real file.
        assert!(roots.contains(&std::path::PathBuf::from("/mnt/MY CARD")), "{roots:?}");
        // …and the volume the UI shows is the label, not the whole path.
        assert_eq!(volume_name(std::path::Path::new("/media/tim/FT5D")), "FT5D");
    }

    /// The system's own volumes are not cards. Dropping the ESP matters
    /// because it is vfat and every UEFI Linux has one, so a plain
    /// "FAT means removable" rule would offer /boot/efi on every machine.
    #[test]
    fn the_root_filesystem_and_the_esp_are_not_offered_as_cards() {
        let roots = parse_proc_mounts(UBUNTU_MOUNTS);
        for not_a_card in ["/", "/sys", "/proc", "/run/user/1000", "/boot/efi"] {
            assert!(
                !roots.contains(&std::path::PathBuf::from(not_a_card)),
                "{not_a_card} was offered as a card: {roots:?}"
            );
        }
        assert_eq!(roots.len(), 3, "{roots:?}");
    }

    /// A line the kernel could never write should not panic or half-parse: a
    /// truncated line is skipped, and a backslash that is not an octal escape
    /// stays a backslash rather than being guessed at.
    #[test]
    fn a_malformed_mount_line_is_skipped_not_guessed_at() {
        assert!(parse_proc_mounts("/dev/sdb1 /mnt/card\n\n   \n").is_empty());
        assert_eq!(unescape_mount_point("/mnt/a\\b"), "/mnt/a\\b");
        assert_eq!(unescape_mount_point("/mnt/a\\99"), "/mnt/a\\99");
        // Octal 400 does not fit in a byte, so it is left alone rather than wrapped.
        assert_eq!(unescape_mount_point("/mnt/a\\400"), "/mnt/a\\400");
        // Tab and newline are escaped too, and a label can be non-ASCII.
        assert_eq!(unescape_mount_point("/mnt/a\\011b"), "/mnt/a\tb");
        assert_eq!(unescape_mount_point("/media/tim/CARTÃO"), "/media/tim/CARTÃO");
    }
}
