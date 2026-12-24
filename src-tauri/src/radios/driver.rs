//! Live-USB radio driver trait and its capability sub-traits (Chunk 3.1).
//!
//! A driver bundles everything needed to talk to one radio over a cable. The
//! base [`RadioDriver`] trait carries identity (`key`, `display_name`, `baud`)
//! plus a set of `as_*` accessors, one per capability. Each accessor defaults
//! to `None`; a concrete driver overrides only the ones it supports. Frontend
//! capability flags are therefore *derived* from the trait (see
//! [`DriverCapabilities`]) and never hand-maintained alongside it.
//!
//! ## Why the trait is synchronous
//!
//! Serial I/O in this codebase is blocking: the async Tauri commands resolve
//! DB state with `.await`, then hand the work to `spawn_blocking` around
//! synchronous `serialport` calls (see `commands/program.rs`). Keeping these
//! trait methods synchronous makes the trait object-safe, so the registry can
//! store `&'static dyn RadioDriver` without pulling in `async_trait` or boxed
//! futures. The async + DB responsibility stays in the command layer; the
//! driver only sees already-resolved data and a port name.
//!
//! ## Status
//!
//! All three drivers live under `radios/<key>/`: 3.3 (UV-5R), 3.4 (TD-H3), 3.5
//! (AnyTone D890UV). The command layer dispatches through the registry for
//! `identify`/`download_image` (3.6c) and for settings read/write + the
//! call-sign DB (3.6d); the remaining per-radio commands follow in 3.6e.
//!
//! `dead_code` is still allowed here: [`ChannelWriter`] has no implementor yet
//! (no shipping radio is programmed channels-only), and a few trait methods are
//! reached only from the command paths that 3.6d/3.6e will rewire.
#![allow(dead_code)]

use std::path::Path;

use crate::commands::export::{
    ChannelScanListOverride, CodeplugGroup, CodeplugScanList, ExpandedChannel, SlotChannel,
};
use crate::models::RadioModel;

/// A radio's self-reported identity, read during the connect handshake.
pub(crate) struct RadioIdentity {
    /// Which handshake matched: the UV-5R magic key `"UV5R_ORIG"`, or the model
    /// token the radio returned (`"P31183"`, `"ID890UV"`) for radios whose
    /// handshake has no magic table.
    pub matched: String,
    /// The raw ident bytes the radio returned, as hex.
    pub ident_hex: String,
    /// The same bytes rendered as printable ASCII, when the radio returns a
    /// readable token. `None` for radios whose ident is not text (UV-5R).
    pub ident_ascii: Option<String>,
}

/// One channel decoded out of a freshly-read image for the download sanity
/// sample — the "is this read real?" table the program dialogs show. A superset
/// of what the image-clone radios decode: `shift` and `mode` are `None` on
/// radios that do not report them (UV-5R).
///
/// Deliberately separate from each driver's own richer `*DecodedChannel` (which
/// still backs the per-radio program/verify results): this one exists only to
/// give the generic `download_image` command a single wire shape.
#[derive(Debug, Clone, serde::Serialize)]
pub struct DecodedChannelSample {
    pub index: usize,
    pub name: String,
    pub rx_mhz: f64,
    /// TX shift as the radio applies it, e.g. `"−0.600"`, `"+5.000"`,
    /// `"RX-only"`, or `""` for simplex. `None` if the driver doesn't decode it.
    pub shift: Option<String>,
    /// Human-readable tone summary, e.g. `"T 88.5"`, `"DTCS 023 N"`, `"—"`.
    pub tone: String,
    /// The radio's stored TX power level, e.g. `"High"` / `"Low"`.
    pub power: String,
    /// `"FM"` (wide) or `"NFM"` (narrow). `None` if the driver doesn't decode it.
    pub mode: Option<String>,
}

/// One DMR contacts / call-sign DB entry, as the command layer hands it to a
/// driver. Radios encode this into their own on-flash layout; the DB→DTO
/// mapping lives in the command layer so drivers stay storage-agnostic.
pub(crate) struct CallsignRecord {
    pub dmr_id: u32,
    /// `true` if this is a talkgroup (Group Call) rather than an individual DMR
    /// user (Private Call). Radios that key their caller-ID lookup by call type
    /// need both kinds: the group entries are what let the radio name a
    /// talkgroup on its TX screen.
    pub group_call: bool,
    pub callsign: String,
    pub name: String,
    pub city: Option<String>,
    pub state: Option<String>,
    pub country: Option<String>,
    /// Free-text remarks from the source library, for radios with a comment
    /// column in their DB entry.
    pub comment: Option<String>,
}

/// Base trait every live-USB radio driver implements. Object-safe: stored as
/// `&'static dyn RadioDriver` in the registry (see `radios/registry.rs`, 3.2).
pub(crate) trait RadioDriver: Send + Sync {
    /// Stable key. Matches `radio_models.driver_key` and the `radios/<key>/`
    /// folder name. Never renamed once shipped (it's a persisted foreign key).
    fn key(&self) -> &'static str;

    /// Human-readable label for logs and error messages.
    fn display_name(&self) -> &'static str;

    /// Whether this driver has been proven on a real radio: the hardware
    /// ladder climbed through a write and a read-back. `false` marks a driver
    /// built from research alone (a CHIRP port, a published format), which the
    /// app labels "Experimental" and warns about before any write.
    ///
    /// Deliberately has no default, so every new driver has to answer it. It
    /// flips to `true` only when someone runs the ladder on the radio — never
    /// because a test, a CHIRP comparison or a second tool agreed. The README's
    /// Supported radios table states the same thing, and `wiring.rs` holds the
    /// two together.
    fn hardware_verified(&self) -> bool;

    /// Serial baud rate for the handshake and bulk transfer.
    fn baud(&self) -> u32;

    /// Harmless connect handshake: confirm the right radio is on `port`. Reads
    /// no memory, so it can never affect the radio's contents.
    ///
    /// This sits on the base trait rather than on a capability sub-trait because
    /// *every* driver can identify — it's how the user proves the cable works
    /// before committing to anything. Notably the AnyTone has no
    /// [`ImageProgrammer`] (it is programmed as a whole codeplug from the DB,
    /// not as a memory image), yet still handshakes.
    fn identify(&self, port: &str) -> Result<RadioIdentity, String>;

    /// Whether the radio is found on the USB bus by its own id rather than
    /// through a serial port the operator picks. The MD-380 has no serial port
    /// at all — the radio itself is the USB device — so its dialog shows no
    /// port picker and its methods ignore the `port` they are handed.
    fn usb_direct(&self) -> bool {
        false
    }

    /// What the operator has to know about plugging this radio in, shown under
    /// the Program dialog's port picker. Only for what the port list cannot say
    /// for itself — a cable that looks right and never appears in it.
    fn connection_hint(&self) -> Option<&'static str> {
        None
    }

    /// The radio receives AM and cannot transmit it, so an AM channel is written
    /// receive-only wherever it is. `export::channel_fit` says so beforehand.
    fn am_receive_only(&self) -> bool {
        false
    }

    /// The analog modes this driver's encoder writes as themselves, in the
    /// channel library's vocabulary (upper case). `export::channel_fit` excludes
    /// any other analog mode for the radio, with a reason.
    ///
    /// This is what the *encoder* does, not what the radio can do. Every encoder
    /// here falls back to FM for a mode it does not handle, so a USB or AM channel
    /// that got past `channel_fit` used to program as a silent, useless FM memory.
    /// A driver lists a mode — NFM included — only once its encoder writes that
    /// mode as itself; a radio whose encoder has no narrow bit leaves NFM off and
    /// NFM channels are excluded rather than sent out wide.
    fn analog_modes(&self) -> &'static [&'static str] {
        &["FM", "NFM"]
    }

    /// Settings each memory holds of its own that the channel library has no
    /// field for (the FT-891's noise blanker, attenuator, name-or-frequency
    /// display…). The codeplug page offers them per channel, and
    /// [`ImageProgramRequest::memory_options`] carries the choices. List one only
    /// once it is measured to stay with the memory.
    fn memory_options(&self) -> &'static [MemoryOption] {
        &[]
    }

    /// Why this radio cannot store a memory at `rx_mhz`, or `None` when it can.
    ///
    /// For a frequency that is inside the receiver's coverage but on none of the
    /// channel grids the encoder writes (the ID-51's 5 and 6.25 kHz, which leave
    /// out 8.33 kHz airband). `channel_fit` excludes such a channel with this
    /// reason, so it is listed like any other channel the radio cannot hold
    /// instead of failing the whole build when the encoder meets it (#50
    /// review). The default stores everything the bands allow.
    fn unstorable_frequency(&self, _rx_mhz: f64) -> Option<String> {
        None
    }

    /// Why this radio's memory cannot hold the channel for a reason other than
    /// its mode or receive frequency — a tone pairing it lacks, a transmit
    /// frequency off its steps. Asked before anything is programmed, so the one
    /// channel is left out with the reason instead of the whole codeplug being
    /// refused.
    fn unstorable_channel(&self, _c: &crate::models::Channel) -> Option<String> {
        None
    }

    /// [`unstorable_channel`](Self::unstorable_channel) for one memory of a
    /// DMR-expanded codeplug: a talkgroup or timeslot this radio cannot call. The
    /// channel alone does not say, since one repeater expands to many of them.
    fn unstorable_memory(&self, _ec: &crate::commands::export::ExpandedChannel) -> Option<String> {
        None
    }

    /// How many characters of a zone's name the radio stores, on a radio whose
    /// zones are fixed blocks of memories. `None`: it knows them by number only,
    /// and the Program window has to say which list is which.
    fn fixed_zone_name_len(&self) -> Option<usize> {
        None
    }

    // --- Capability accessors -------------------------------------------------
    // Default `None`; a driver overrides the ones it supports. The derived
    // `DriverCapabilities` (below) reads these, so a capability is advertised to
    // the frontend if and only if the accessor returns `Some`.

    fn as_image_programmer(&self) -> Option<&dyn ImageProgrammer> {
        None
    }
    /// Every image programmer can download its image; a radio that only
    /// backs one up overrides this alone.
    fn as_image_reader(&self) -> Option<&dyn ImageReader> {
        self.as_image_programmer().map(|p| p as &dyn ImageReader)
    }
    fn as_image_restorer(&self) -> Option<&dyn ImageRestorer> {
        None
    }
    fn as_startup_picture_writer(&self) -> Option<&dyn StartupPictureWriter> {
        None
    }
    fn as_settings_reader(&self) -> Option<&dyn SettingsReader> {
        None
    }
    fn as_settings_writer(&self) -> Option<&dyn SettingsWriter> {
        None
    }
    fn as_channel_writer(&self) -> Option<&dyn ChannelWriter> {
        None
    }
    fn as_codeplug_programmer(&self) -> Option<&dyn CodeplugProgrammer> {
        None
    }
    fn as_callsign_db_writer(&self) -> Option<&dyn CallsignDbWriter> {
        None
    }
    fn as_codeplug_exporter(&self) -> Option<&dyn CodeplugExporter> {
        None
    }
    fn as_diagnostics(&self) -> Option<&dyn DriverDiagnostics> {
        None
    }
}

/// Radios whose whole memory image can be read off for a backup — every clone
/// radio, and the MD-380, which is programmed through [`CodeplugProgrammer`]
/// but still downloads one image. Split from [`ImageProgrammer`] so a radio
/// that backs up an image without being programmed AS one does not have to
/// claim (and stub) the programming half.
pub(crate) trait ImageReader: Send + Sync {
    /// Read the radio's full memory image (raw codeplug bytes), returning the
    /// handshake identity alongside it.
    ///
    /// The identity comes back from *this* session rather than the caller
    /// running [`RadioDriver::identify`] first: the clone protocols hand the
    /// ident bytes straight to the block reader, and opening the port twice
    /// would mean two handshakes where the hardware-verified flow has one.
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String>;

    /// Decode the programmed channels out of an image for the download sanity
    /// sample. Pure — no radio required, so it's unit-testable.
    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample>;
}

/// Clone-mode radios: the whole memory image is read, patched, and written back
/// as one blob (Baofeng UV-5R, TIDRADIO TD-H3).
/// `Send + Sync` because the command layer resolves the driver on the async
/// side and then moves the `&'static dyn` reference into `spawn_blocking`.
pub(crate) trait ImageProgrammer: ImageReader {
    /// Write a prepared memory image back to the radio.
    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String>;

    /// Patch `channels` (slot-resolved, see `export::resolve_codeplug_slots`)
    /// into `base` (a freshly-read image), returning the image to write. Kept
    /// separate from I/O so it's unit-testable without hardware.
    fn build_image(
        &self,
        model: &RadioModel,
        channels: &[SlotChannel],
        base: &[u8],
    ) -> Result<Vec<u8>, String>;

    /// Full clone-mode program: back up, patch channels (and the profile's
    /// settings, when it carries them), write, and read back to verify — all in
    /// ONE session, which is why this is a single trait method rather than the
    /// caller composing the primitives above. Verification is best-effort: a
    /// write whose blocks all ack'd succeeded, so a failed read-back is reported
    /// in `note`, not raised as an error.
    fn program_codeplug(
        &self,
        port: &str,
        req: &ImageProgramRequest,
    ) -> Result<CodeplugProgramReport, String>;

    /// Whether `program_codeplug` writes the profile's non-channel settings
    /// alongside the channels.
    ///
    /// It is NOT implied by `req.settings` being populated — the command layer
    /// fills that for every driver, and some deliberately ignore it. A radio
    /// whose settings live outside the region a channel program writes treats
    /// them as a separate, explicitly-acknowledged operation and leaves the
    /// radio's own alone during a program (the TD-H3 does). A radio whose
    /// program already rewrites the settings region either way should answer
    /// true, or it puts the radio's old settings back over the profile's every
    /// time (the BT-9000 did exactly that).
    ///
    /// Declared rather than inferred because the generic Program dialog states
    /// in a safety banner what the operation will change, and that sentence was
    /// promising settings on five of the six radios it serves.
    fn carries_profile_settings(&self) -> bool {
        false
    }

    /// What the operator has to do at the radio once an upload finishes, if
    /// anything. Shown above the Program / Restore buttons and while the write
    /// runs, because the driver's read-back waits on it.
    ///
    /// The ID-5100 is why: after a clone-in it shows a message and sits there
    /// until its POWER button is pressed, answering ID queries but stalling
    /// any read (measured, #49). Nothing in the protocol can press it.
    fn after_write_instruction(&self) -> Option<&'static str> {
        None
    }

    /// Whether a program empties the memories the codeplug does not fill.
    ///
    /// Every clone radio does — the image it uploads is the whole memory. The
    /// FT-891 cannot: CAT has no command that erases a memory (both zero-
    /// frequency forms are refused, #53), so its program leaves them and names
    /// them afterwards. The Program dialog's confirm said "clear the remaining
    /// 30" for it until this existed — the sentence read before the write.
    fn clears_unused_slots(&self) -> bool {
        true
    }
}

/// Attach the pre-write backup to an error raised DURING the write phase.
///
/// A write that fails partway through leaves the radio holding a mix of the old
/// and the new codeplug, and the frame-level messages already say so — the
/// AnyTone's is literally "STOP and restore from the backup". None of them named
/// the file. Every one of these functions has the backup path as a local, taken
/// moments earlier, and was dropping it on the way out: the recovery instruction
/// did not name its own input, and `radio-backups/` is a folder of
/// similarly-named files. (#66)
///
/// `how` is per-radio because the affordance is: the AnyTone dialog has a
/// Restore button already pointed at this file, and the UV-5R's and the TD-H3's
/// each pick one. (This last read "the TD-H3 has no in-app restore at all"
/// until it grew one — a recovery message that misdescribes the recovery is
/// worse than none, so check it whenever a driver gains or loses
/// [`ImageRestorer`].)
pub(crate) fn with_restore_hint(
    e: impl std::fmt::Display,
    backup: &Path,
    how: &str,
) -> String {
    format!(
        "{e}\n\nThe radio may now hold a mix of the old and the new codeplug. \
         The backup taken before this write is:\n\n    {}\n\n{how}",
        backup.display()
    )
}

/// Everything a clone radio needs to program a codeplug, resolved from the
/// database by the command layer (drivers never query). Mirrors
/// [`CodeplugPayload`]'s role for [`CodeplugProgrammer`] radios.
pub(crate) struct ImageProgramRequest<'a> {
    pub model: &'a RadioModel,
    /// Slot-resolved channels, packed from slot 0 (see
    /// `export::resolve_codeplug_slots`).
    pub channels: &'a [SlotChannel],
    /// The radio profile's non-channel settings and the model's schema, when the
    /// profile carries them. `None` writes channels + names only. Passing them
    /// makes the profile authoritative over every editable setting.
    pub settings: Option<(&'a serde_json::Value, &'a str)>,
    /// The codeplug's channel lists as banks of the slots above, in list order
    /// (`export::banks_for_slots`). Only radios with NAMED banks of arbitrary
    /// memories read it (the ID-5100); a radio whose groups are positional, or
    /// that has none, ignores it.
    pub banks: &'a [crate::commands::export::SlotBank],
    /// Which channel list was laid into which fixed zone, on a radio whose zones
    /// are blocks of memories (`export::resolve_codeplug_zone_slots`). Read only
    /// by one that can also store the zone's NAME (the Radtel RT-910 and
    /// RT-920, the Bajeton BJ7800); empty everywhere else.
    pub zones: &'a [crate::commands::export::ProgrammedZone],
    /// The codeplug's choices for [`RadioDriver::memory_options`]: channel id →
    /// option key → value. An option not chosen has no entry and keeps what the
    /// radio holds.
    pub memory_options: &'a std::collections::HashMap<i64, std::collections::BTreeMap<String, String>>,
    /// Where the mandatory pre-write backup goes; the driver names the file.
    pub backup_dir: &'a Path,
    /// Codeplug name, slugged into that filename so several codeplugs for one
    /// radio stay distinguishable when restoring.
    pub label: &'a str,
}

/// Unified outcome of a codeplug program, for every radio. The union of what
/// the clone-mode and DB-driven paths report; fields a given radio cannot
/// produce are `None`/zero/empty.
///
/// Clone radios fill `verified`/`channels` (they read back in the same session)
/// and leave the zone/scan-list/contact counts at zero — they program channels
/// and settings only. The AnyTone is the inverse: it reboots on commit, so it
/// reports `expected_path` for a fresh-session byte-diff instead of `verified`.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CodeplugProgramReport {
    pub channels_written: usize,
    /// Previously-programmed slots beyond the new channel set that were blanked.
    pub slots_cleared: usize,
    /// Non-channel settings written from the radio profile, or `None` when the
    /// profile carried none and only channels/names went out.
    pub settings_written: Option<usize>,
    pub zones_written: usize,
    pub zones_cleared: usize,
    /// Named banks written (the ID-5100's A-Z). Zero on radios without them.
    pub banks_written: usize,
    pub scan_lists_written: usize,
    pub scan_lists_cleared: usize,
    pub contacts_written: usize,
    pub contacts_cleared: usize,
    /// Whether an in-session read-back matched. `None` when the driver cannot
    /// read back in the same session (the AnyTone reboots on commit).
    pub verified: Option<bool>,
    /// Set when verification could not run, found differences, or the radio
    /// needs post-write handling.
    pub note: Option<String>,
    pub backup_path: String,
    /// Image for a fresh-session byte-verify, on drivers that write one.
    pub expected_path: Option<String>,
    /// Flash regions rewritten, as hex addresses — driver-defined granularity.
    /// Empty on clone radios, which rewrite whole ranges.
    pub windows_written: Vec<String>,
    /// Every channel actually on the radio after writing, read back. Not a
    /// sample: the dialog shows this list as the record of what was programmed,
    /// so truncating it hides whole channel lists (#37).
    pub channels: Vec<DecodedChannelSample>,
    /// Channels that could not be programmed, and why.
    pub skipped: Vec<SkippedChannel>,
    pub warnings: Vec<String>,
}

/// What one settings-read session captured.
///
/// The raw bytes come back alongside the decoded values because the read is a
/// *single* hardware session: the clone radios decode settings out of the very
/// image they just downloaded, and the AnyTone out of the windows it just read.
/// Handing the command layer only `settings` would force it to open the port a
/// second time to produce the safety backup — the same one-session rule that
/// shaped [`ImageProgrammer::download_image`].
pub(crate) struct SettingsCapture {
    /// Decoded settings, keyed and shaped like the profile form.
    pub settings: serde_json::Value,
    /// Everything the session read, for the command layer to save as a backup.
    /// Driver-defined format: the whole memory image on clone radios, a
    /// `[addr:BE][len:BE][data]` window dump on the AnyTone.
    pub backup: Vec<u8>,
    /// Extension for that backup file, without the dot (`"img"`, `"bin"`).
    pub backup_ext: &'static str,
}

/// Outcome of a committed settings write. The union of what the per-radio write
/// paths report; fields a given radio cannot produce are `None`/empty.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SettingsWriteReport {
    /// Settings fields actually written to the radio.
    pub fields_written: usize,
    /// Whether an in-session read-back matched. `None` when the driver cannot
    /// read back in the same session (the AnyTone reboots on END/commit, so its
    /// verify is a separate fresh-session byte-diff against `expected_path`).
    pub verified: Option<bool>,
    /// How to interpret the result — set when verification could not run, found
    /// differences, or the radio needs post-write handling.
    pub note: Option<String>,
    /// Absolute path of the mandatory pre-write backup.
    pub backup_path: String,
    /// Absolute path of an `.expected.bin` image for a fresh-session byte
    /// verify, on drivers that write one.
    pub expected_path: Option<String>,
    /// Flash regions rewritten, as hex addresses — driver-defined granularity.
    /// Empty on whole-image clone radios, which rewrite the entire main range.
    pub windows_written: Vec<String>,
}

/// Radios whose non-channel settings (General Settings, keys, display, …) can be
/// READ off the radio and decoded into a profile's shape (UV-5R, TD-H3, AnyTone
/// D890UV).
///
/// Split from [`SettingsWriter`] because reading and writing settings are not
/// the same capability: the UV-5R has no standalone settings-write path (its
/// settings go out inside `program_codeplug`), so folding both halves into one
/// trait would force it to advertise a write it cannot perform.
/// `Send + Sync`: the command layer resolves the driver on the async side and
/// moves the `&'static dyn` into `spawn_blocking`.
pub(crate) trait SettingsReader: Send + Sync {
    /// Read current settings off the radio, decoded into the schema's shape,
    /// with the raw bytes the session captured. Drivers with a built-in field
    /// table may ignore `schema_json`.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String>;
}

/// Radios that can have a saved profile's settings pushed to them on their own,
/// without rewriting channels (TD-H3, AnyTone D890UV).
///
/// The driver owns the backup filenames (they differ per radio and some are
/// scanned by name — see `latest_anytone_program`), so it is handed the
/// directory rather than finished paths.
pub(crate) trait SettingsWriter: Send + Sync {
    /// Encode `settings` per the schema and write them to the radio, taking the
    /// mandatory pre-write backup under `backup_dir` first.
    fn write_settings(
        &self,
        port: &str,
        settings: &serde_json::Value,
        schema_json: &str,
        backup_dir: &Path,
    ) -> Result<SettingsWriteReport, String>;
}

/// Everything a driver needs to program a whole codeplug, resolved from the
/// database by the command layer. Drivers are synchronous and storage-agnostic,
/// so every row a planner might need is gathered up front — a driver never
/// issues a query. See `export::resolve_codeplug_payload`, which builds this.
///
/// Contacts/talkgroups are deliberately absent: they are derived from
/// `channels` (first-use order of `tg_number`), not stored separately.
pub(crate) struct CodeplugPayload<'a> {
    pub model: &'a RadioModel,
    /// The codeplug's channel lists in assignment order. One group becomes one
    /// zone on zone-capable radios, one bank on bank-capable ones.
    pub groups: &'a [CodeplugGroup],
    /// DMR-expanded channel rows in memory-slot order (a repeater carrying N
    /// talkgroups occupies N entries).
    pub channels: &'a [ExpandedChannel],
    /// Scan lists assigned to this codeplug, with their member channel ids.
    pub scan_lists: &'a [CodeplugScanList],
    /// Explicit per-channel scan-list assignments (`codeplug_channel_scan_lists`).
    /// A list named here is *manually managed* — see `scan-list-per-channel-field`.
    pub scan_list_overrides: &'a [ChannelScanListOverride],
    /// DMR users from the local library to fill the codeplug's spare contact
    /// slots with, already prioritized — so a stock radio names a caller from
    /// its own contact list. Empty unless the operator asked for it, and read
    /// only by a driver with a [`CodeplugProgrammer::user_contact_capacity`].
    pub contact_users: &'a [CallsignRecord],
}

/// A channel that could not be programmed, and why. Surfaced in the preview so
/// the user can fix the codeplug before touching the radio.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SkippedChannel {
    pub name: String,
    pub reason: String,
}

/// Dry-run summary of what [`CodeplugProgrammer::program`] would write. Pure —
/// no radio required, so the UI can show it before the user commits.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CodeplugPreview {
    pub radio: String,
    pub channels: usize,
    pub zones: usize,
    pub scan_lists: usize,
    pub contacts: usize,
    pub zone_names: Vec<String>,
    pub scan_list_names: Vec<String>,
    pub skipped: Vec<SkippedChannel>,
    pub warnings: Vec<String>,
}

/// Outcome of a committed full-replace program.
#[derive(Debug, Clone, serde::Serialize)]
pub struct ProgramReport {
    pub channels_written: usize,
    /// Previously-programmed slots beyond the new channel set that were blanked.
    pub slots_cleared: usize,
    pub zones_written: usize,
    pub zones_cleared: usize,
    pub scan_lists_written: usize,
    pub scan_lists_cleared: usize,
    pub contacts_written: usize,
    pub contacts_cleared: usize,
    /// Flash regions actually rewritten, as hex addresses — driver-defined
    /// granularity (0x4000 windows/banks on the AnyTone).
    pub windows_written: Vec<String>,
    pub backup_path: String,
    /// Image to hand back for a post-commit byte-verify.
    pub expected_path: String,
    pub warnings: Vec<String>,
    pub note: String,
    /// Whether an in-session read-back matched the expected image. `None` on
    /// radios that cannot read back in the session that wrote (the AnyTone
    /// reboots on commit); the MD-380 can, and fills it.
    pub verified: Option<bool>,
    /// The channels read back after the write, on drivers that read back.
    pub channels: Vec<DecodedChannelSample>,
    /// Channels the plan left out, and why.
    pub skipped: Vec<SkippedChannel>,
}

/// Radios programmed as a whole codeplug — channels *plus* zones, scan lists,
/// and contacts — in one session, from database state rather than a memory
/// image (AnyTone D890UV).
///
/// This is distinct from [`ImageProgrammer`] (whole-blob clone radios) and from
/// [`ChannelWriter`] (channels only). It exists because the AnyTone flow is
/// DB-shaped: it needs list membership and scan-list rows that a flat channel
/// slice cannot carry, and it writes a mandatory backup before any byte goes
/// out. The command layer resolves the payload and owns the backup directory;
/// the driver owns planning and the hardware session.
/// `Send + Sync` because the command layer resolves the driver on the async
/// side and then moves the `&'static dyn` reference into `spawn_blocking` to
/// run the serial session.
pub(crate) trait CodeplugProgrammer: Send + Sync {
    /// Summarize what [`program`](Self::program) would write. Pure — must not
    /// open the port. Errors only on structural problems (wrong model, over
    /// capacity); per-channel issues become `skipped` or `warnings`.
    fn preview(&self, payload: &CodeplugPayload) -> Result<CodeplugPreview, String>;

    /// Full-replace program: write the payload as the radio's entire
    /// channel/zone/scan-list/contact set. Writes a backup and an expected
    /// image under `backup_dir` *before* the first byte goes to the radio.
    fn program(
        &self,
        port: &str,
        payload: &CodeplugPayload,
        backup_dir: &Path,
    ) -> Result<ProgramReport, String>;

    /// How many contacts the codeplug holds, when [`CodeplugPayload::contact_users`]
    /// reaches the radio: its contact list doubles as a caller-ID list (the
    /// MD-380's 1000). `None` for a radio that ignores them.
    fn user_contact_capacity(&self) -> Option<usize> {
        None
    }
}

/// Radios programmed by targeted per-channel/bank writes rather than a full
/// image clone. Channels only — see [`CodeplugProgrammer`] when zones, scan
/// lists, or contacts are also involved.
pub(crate) trait ChannelWriter {
    /// Write `channels` to the radio, returning the number of channels written.
    fn program_channels(
        &self,
        port: &str,
        model: &RadioModel,
        channels: &[ExpandedChannel],
    ) -> Result<usize, String>;
}

/// What every DMR-user write says when the library selection is empty.
pub(crate) const NO_DMR_USERS: &str = "No DMR users to write — open DMR Contacts and Refresh \
     the library first (or widen the country selection).";

/// Outcome of a committed call-sign DB write.
#[derive(Debug, Clone, serde::Serialize)]
pub struct CallsignDbReport {
    /// Entries actually encoded and written.
    pub entries_written: usize,
    /// Flash regions rewritten, as hex addresses.
    pub windows_written: Vec<String>,
    /// How to verify — this region has no golden image to byte-diff, so
    /// verification is functional (the radio's own caller-ID screen).
    pub note: String,
    /// Whether the driver read the database back and found it as written.
    /// The AnyTone's is checked on the radio's screen instead, so `false`.
    pub verified: bool,
}

/// Radios that can take one of their own backups and put it back.
///
/// Separate from [`ImageProgrammer`] on purpose. Every clone radio can *take* a
/// backup, and until this trait existed the Program dialog offered "Restore
/// backup…" to all of them — while `restore_image` spoke UV-5R and nothing
/// else, so a TD-H3 owner got a button that could only ever answer "the
/// connected radio did not identify as a UV-5R". That is the one moment
/// recovery matters. A capability the UI can read has to come from a driver
/// that actually implements the write, which is what this is.
///
/// `Send + Sync` for the same `spawn_blocking` reason as the others.
pub(crate) trait ImageRestorer: Send + Sync {
    /// Whether `image` is one of THIS radio's backups, before a byte of it is
    /// uploaded. Pure — no radio — so it is unit-testable and runs first.
    ///
    /// `radio-backups/` holds images for every radio the app talks to, and the
    /// picker opens there. Checks SHAPE, not which unit the image came from:
    /// restoring a backup taken from another radio of the same model is a
    /// normal thing to do, and this is the path reached for after a bad write.
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String>;

    /// Whether the backup's FILE NAME fits this model. Only for models whose
    /// images carry nothing to tell them apart from a sibling's: a UV-K5 image
    /// is the same 8 KB under stock and egzumer firmware, and each loads the
    /// other's memories and settings wrongly. Every other radio's image says
    /// what it is, so the default has no opinion.
    fn check_restore_file_name(&self, _file_name: &str) -> Result<(), String> {
        Ok(())
    }

    /// Write a whole backup image back, in ONE session — handshake included.
    /// Not composed from `identify` + `upload_image` by the caller: the clone
    /// protocols hand the ident straight to the block writer, and a proven
    /// one-session flow must not become two to satisfy a trait shape.
    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String>;

    /// How many bytes [`restore_image`](Self::restore_image) puts on the radio
    /// from this file, for the report. The file's length, unless the driver
    /// rearranges it first (the UV-5R family drops CHIRP's metadata trailer).
    fn restore_len(&self, image: &[u8]) -> usize {
        image.len()
    }
}

/// Radios that can show a picture of the owner's while they start (TH-D75).
/// `Send + Sync` for the same `spawn_blocking` reason as the others.
pub(crate) trait StartupPictureWriter: Send + Sync {
    /// Whether this picture file has the size and format the radio needs. Pure, and
    /// run before the port is opened.
    fn check_picture(&self, file: &[u8]) -> Result<(), String>;

    /// Save the radio's image to `backup`, then write the picture, verify it and
    /// switch it on.
    fn write_picture(
        &self,
        port: &str,
        file: &[u8],
        backup: &std::path::Path,
    ) -> Result<(), String>;
}

/// Radios with an on-board DMR contacts / call-sign database (AnyTone D890UV).
/// `Send + Sync` for the same `spawn_blocking` reason as the other capabilities.
pub(crate) trait CallsignDbWriter: Send + Sync {
    /// Encode and write `records` to the radio's call-sign DB region.
    fn write_callsign_db(
        &self,
        port: &str,
        records: &[CallsignRecord],
    ) -> Result<CallsignDbReport, String>;

    /// What the radio needs before this write can work, for the Program
    /// dialog to say up front (the MD-380's patched firmware).
    fn requirement(&self) -> Option<&'static str> {
        None
    }
}

/// Everything an exporter gets to write a codeplug file. The file-side twin of
/// [`CodeplugPayload`], and it grows the same way: one struct rather than an
/// ever-widening argument list.
pub(crate) struct ExportRequest<'a> {
    /// Included rows in memory-slot order. By reference because the export
    /// command filters a larger expansion down without copying it.
    pub channels: &'a [&'a ExpandedChannel],
    /// The same channels grouped by the channel list they came from — the unit
    /// that becomes one bank (or zone) on radios that have them. Flat formats
    /// like the CHIRP CSV ignore it; the FT5D writer turns each into a bank.
    pub groups: &'a [CodeplugGroup],
    pub model: &'a RadioModel,
    /// The codeplug's radio-profile settings
    /// (`radio_profiles.non_channel_settings`), when it has a profile. Formats
    /// that carry non-channel settings apply them; the CSV formats cannot.
    pub profile_settings: Option<&'a str>,
    /// Channel ids the codeplug puts in the radio's one user memory group (the
    /// FTM-300's M-GRP), chosen channel by channel on the codeplug page. Every
    /// other exporter ignores it.
    pub memory_group: &'a [i64],
}

/// Card formats whose file takes the profile's settings ON THEIR OWN: the
/// radio's own file patched with settings only, every memory left as it is.
/// The card counterpart of [`SettingsWriter`], reached through
/// [`CodeplugExporter::as_card_settings_writer`].
pub(crate) trait CardSettingsWriter {
    /// Patch only `settings` into the radio's file at `target` — already
    /// through [`CodeplugExporter::resolve_target`], so it follows exactly the
    /// file rules the export does — returning the fields applied.
    fn export_settings(
        &self,
        target: &str,
        settings: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<usize, String>;

    /// [`export_settings`](Self::export_settings) plus a note for every setting
    /// the driver could not write (a refused combination, an unparseable
    /// position, a key it does not know). The default has none to give; a
    /// driver whose encoder reports them overrides this so they reach the
    /// operator instead of being dropped (#50 review).
    fn export_settings_noting(
        &self,
        target: &str,
        settings: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<(usize, Vec<String>), String> {
        self.export_settings(target, settings).map(|n| (n, Vec::new()))
    }
}

/// File-format exporters (CHIRP-style CSV, AnyTone dual-CSV bundle, …). The
/// `export_format` key matches `radio_models.export_format`.
pub(crate) trait CodeplugExporter {
    /// Format key this exporter handles, e.g. `"anytone_csv"`.
    fn export_format(&self) -> &'static str;

    /// Write the codeplug file(s) rooted at `path`, returning channels written.
    fn export(&self, path: &str, req: &ExportRequest) -> Result<usize, String>;

    /// [`export`](Self::export) plus a note for every profile setting the
    /// driver could not write. What the export command calls; the default has
    /// no notes to give (see [`CardSettingsWriter::export_settings_noting`]).
    fn export_noting(&self, path: &str, req: &ExportRequest) -> Result<(usize, Vec<String>), String> {
        self.export(path, req).map(|n| (n, Vec::new()))
    }

    /// The format's settings-only write, when its file can take the
    /// profile's settings on their own (the card radios). Declared, not
    /// inferred, like every other capability: a format either implements
    /// [`CardSettingsWriter`] or it does not, so the profile page's button and
    /// the write behind it cannot disagree.
    /// Whether this format writes the codeplug's memory group (the FTM-300's
    /// M-GRP) — so the export only reads it for the formats that use it.
    fn has_memory_group(&self) -> bool {
        false
    }

    fn as_card_settings_writer(&self) -> Option<&dyn CardSettingsWriter> {
        None
    }

    /// Extensions this exporter's finished file can end in, lowercase and
    /// without dots.
    ///
    /// No default: a new exporter has to say what it writes, because the export
    /// command refuses to write a target whose name is not one of these. The
    /// check runs on the output of [`resolve_target`](Self::resolve_target), so
    /// an exporter that NAMES its own file only has to be honest about what it
    /// named (#91).
    fn target_extensions(&self) -> &'static [&'static str];

    /// The concrete file this export will write, given whatever target the UI
    /// handed over. Identity for every exporter that writes exactly where it is
    /// told — override it only when the exporter can CREATE a file the operator
    /// did not name, so the app can tell them which file to look for afterwards.
    ///
    /// Called before [`export`](Self::export), and its result is what `export`
    /// is then given, so the name is decided in exactly one place.
    fn resolve_target(&self, path: &str) -> Result<String, String> {
        Ok(path.to_string())
    }
}

/// Optional low-level diagnostics used during protocol reverse-engineering
/// (raw memory dumps, dump diffing). Not surfaced in the normal UI.
pub(crate) trait DriverDiagnostics {
    /// Deterministic raw dump of a memory region, for byte-level comparison.
    fn dump_raw(&self, port: &str, start: u32, len: u32) -> Result<Vec<u8>, String>;
}

/// One per-memory setting a radio has beyond the channel library's fields; see
/// [`RadioDriver::memory_options`]. `modes` are the library's mode names it
/// applies to, empty for all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct MemoryOption {
    pub key: &'static str,
    pub label: &'static str,
    pub modes: &'static [&'static str],
    pub choices: &'static [MemoryOptionChoice],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct MemoryOptionChoice {
    pub value: &'static str,
    pub label: &'static str,
    /// Modes this one choice applies to, empty for all the option has.
    pub modes: &'static [&'static str],
}

/// For tests that build an [`ImageProgramRequest`] without any options.
#[cfg(test)]
pub(crate) fn no_memory_options(
) -> &'static std::collections::HashMap<i64, std::collections::BTreeMap<String, String>> {
    static NONE: std::sync::LazyLock<
        std::collections::HashMap<i64, std::collections::BTreeMap<String, String>>,
    > = std::sync::LazyLock::new(Default::default);
    &NONE
}

/// Frontend-facing capability flags, derived from a driver's `as_*` accessors.
/// Serialized to the UI so dialogs enable actions from ground truth (the trait
/// impls) rather than a hand-maintained list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct DriverCapabilities {
    /// Can read its whole image off for a backup ([`ImageReader`]).
    pub download_image: bool,
    pub program_image: bool,
    /// Can put one of its own backups back on the radio — NOT implied by
    /// `program_image`.
    pub restore_image: bool,
    /// Can take a picture to show while it starts ([`StartupPictureWriter`]).
    pub startup_picture: bool,
    pub read_settings: bool,
    pub write_settings: bool,
    pub write_channels: bool,
    pub program_codeplug: bool,
    /// Whether a codeplug program also writes the profile's settings. The
    /// UV-5R and the BT-9000 do: their settings live inside the image
    /// `program_codeplug` uploads, so they ride out with the channels. (The
    /// BT-9000 also keeps its standalone narrow settings write, which is a
    /// third of a second against four minutes.)
    pub programs_settings: bool,
    pub write_callsign_db: bool,
    /// [`CallsignDbWriter::requirement`].
    pub callsign_db_requirement: Option<&'static str>,
    /// [`CodeplugProgrammer::user_contact_capacity`]: a program can fill the
    /// codeplug's spare contacts with DMR users, up to this many contacts.
    pub codeplug_contact_capacity: Option<usize>,
    pub export: bool,
    pub diagnostics: bool,
    /// [`ImageProgrammer::after_write_instruction`], for the Program dialog.
    pub after_write: Option<&'static str>,
    /// [`RadioDriver::usb_direct`]: no port picker; the radio is found by id.
    pub usb_direct: bool,
    /// [`RadioDriver::connection_hint`].
    pub connection_hint: Option<&'static str>,
    /// [`ImageProgrammer::clears_unused_slots`]; true for a radio with no image
    /// programmer, whose program paths clear on their own terms.
    pub clears_unused_slots: bool,
    /// [`CodeplugExporter::as_card_settings_writer`]: the profile's settings
    /// can be written into the radio's own card file without its memories.
    pub write_card_settings: bool,
    /// [`RadioDriver::hardware_verified`]: `false` puts an "Experimental" notice
    /// above every write button for this radio.
    pub hardware_verified: bool,
    /// [`RadioDriver::memory_options`]; empty for a radio that has none.
    pub memory_options: &'static [MemoryOption],
}

impl DriverCapabilities {
    /// Compute the capability set for a driver from its accessors.
    /// `pub(crate)` while the struct itself is `pub`: the flags cross the Tauri
    /// boundary as a command result, but `RadioDriver` never leaves the crate.
    pub(crate) fn of(driver: &dyn RadioDriver) -> Self {
        Self {
            download_image: driver.as_image_reader().is_some(),
            program_image: driver.as_image_programmer().is_some(),
            restore_image: driver.as_image_restorer().is_some(),
            startup_picture: driver.as_startup_picture_writer().is_some(),
            read_settings: driver.as_settings_reader().is_some(),
            write_settings: driver.as_settings_writer().is_some(),
            write_channels: driver.as_channel_writer().is_some(),
            program_codeplug: driver.as_codeplug_programmer().is_some(),
            programs_settings: driver
                .as_image_programmer()
                .is_some_and(ImageProgrammer::carries_profile_settings),
            write_callsign_db: driver.as_callsign_db_writer().is_some(),
            callsign_db_requirement: driver
                .as_callsign_db_writer()
                .and_then(CallsignDbWriter::requirement),
            codeplug_contact_capacity: driver
                .as_codeplug_programmer()
                .and_then(|p| p.user_contact_capacity()),
            export: driver.as_codeplug_exporter().is_some(),
            diagnostics: driver.as_diagnostics().is_some(),
            after_write: driver
                .as_image_programmer()
                .and_then(ImageProgrammer::after_write_instruction),
            usb_direct: driver.usb_direct(),
            connection_hint: driver.connection_hint(),
            clears_unused_slots: driver
                .as_image_programmer()
                .is_none_or(ImageProgrammer::clears_unused_slots),
            write_card_settings: driver
                .as_codeplug_exporter()
                .is_some_and(|e| e.as_card_settings_writer().is_some()),
            hardware_verified: driver.hardware_verified(),
            memory_options: driver.memory_options(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The message has to carry the path, or it is the message we already had.
    #[test]
    fn a_write_failure_names_the_backup_and_what_to_do_with_it() {
        let msg = with_restore_hint(
            "no write ack at 0x0100C000 (got None) — the radio rejected the frame; \
             STOP and restore from the backup",
            Path::new("/tmp/radio-backups/anytone-program-20260820-101530.bin"),
            "Use \"Restore backup\" in the Program dialog.",
        );
        // The original frame-level message survives…
        assert!(msg.contains("STOP and restore from the backup"), "{msg}");
        // …and now names its own input, and what to do with it.
        assert!(msg.contains("anytone-program-20260820-101530.bin"), "{msg}");
        assert!(msg.contains("Use \"Restore backup\""), "{msg}");
        // And says why it matters: "restore" alone does not convey that the
        // radio is holding half of each codeplug right now.
        assert!(msg.contains("mix of the old and the new"), "{msg}");
    }
}
