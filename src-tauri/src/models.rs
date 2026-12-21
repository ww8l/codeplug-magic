use serde::{Deserialize, Serialize};
use sqlx::FromRow;

// ============================================================
// channels
// ============================================================
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow)]
pub struct Channel {
    pub id: i64,
    pub rb_name: Option<String>,
    pub name_long: Option<String>,
    pub name_short: Option<String>,
    pub callsign: Option<String>,
    pub rx_freq: f64,
    pub tx_freq: Option<f64>,
    pub offset: Option<f64>,
    pub duplex: Option<String>,
    pub band: Option<String>,
    pub mode: Option<String>,
    pub tone_mode: Option<String>,
    pub ctcss_uplink: Option<f64>,
    pub ctcss_downlink: Option<f64>,
    pub dcs_code: Option<String>,
    pub dcs_rx_code: Option<String>,
    pub dcs_polarity: String,
    pub cross_mode: String,
    pub power: Option<String>,
    pub dmr_color_code: Option<i64>,
    pub dmr_timeslot: Option<i64>,
    pub dmr_talkgroup: Option<i64>,
    pub dstar_capable: bool,
    /// The three D-STAR call signs (issue #41), or None to let the driver
    /// derive them. `dstar_ur_call` is the destination — CQCQCQ, a reflector
    /// command, or a routed call sign; `dstar_rpt1` is the repeater's module
    /// and `dstar_rpt2` its gateway. Stored as the operator types them and
    /// packed to each radio's own width by its driver.
    pub dstar_ur_call: Option<String>,
    pub dstar_rpt1: Option<String>,
    pub dstar_rpt2: Option<String>,
    pub ysf_capable: bool,
    pub nxdn_capable: bool,
    pub p25_capable: bool,
    pub p25_nac: Option<String>,
    pub m17_capable: bool,
    pub m17_can: Option<i64>,
    pub tetra_capable: bool,
    pub allstar_node: Option<String>,
    pub echolink_node: Option<String>,
    pub irlp_node: Option<String>,
    pub wires_node: Option<String>,
    pub use_type: Option<String>,
    pub operational_status: Option<String>,
    pub service_type: Option<String>,
    pub city: Option<String>,
    pub county: Option<String>,
    pub state: Option<String>,
    pub country: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub notes: Option<String>,
    pub source: String,
    pub repeaterbook_id: Option<String>,
    pub rb_dcs_code: Option<String>,
    pub rb_dcs_rx_code: Option<String>,
    pub rb_ctcss_uplink: Option<f64>,
    pub rb_ctcss_downlink: Option<f64>,
    pub rb_operational_status: Option<String>,
    pub rb_notes: Option<String>,
    pub ctcss_uplink_overridden: bool,
    pub ctcss_downlink_overridden: bool,
    pub operational_status_overridden: bool,
    pub notes_overridden: bool,
    pub has_overrides: bool,
    pub last_rb_update: Option<String>,
    pub last_user_edit: Option<String>,
    pub created_at: Option<String>,
}

fn default_polarity() -> String {
    "NN".to_string()
}
fn default_cross_mode() -> String {
    "Tone->Tone".to_string()
}

/// User-editable fields for creating / updating a channel.
/// RepeaterBook-managed columns (rb_*) are not part of this input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelInput {
    pub name_long: Option<String>,
    pub name_short: Option<String>,
    pub callsign: Option<String>,
    pub rx_freq: f64,
    pub tx_freq: Option<f64>,
    pub offset: Option<f64>,
    pub duplex: Option<String>,
    pub mode: Option<String>,
    pub tone_mode: Option<String>,
    pub ctcss_uplink: Option<f64>,
    pub ctcss_downlink: Option<f64>,
    pub dcs_code: Option<String>,
    pub dcs_rx_code: Option<String>,
    #[serde(default = "default_polarity")]
    pub dcs_polarity: String,
    #[serde(default = "default_cross_mode")]
    pub cross_mode: String,
    pub power: Option<String>,
    pub dmr_color_code: Option<i64>,
    pub dmr_timeslot: Option<i64>,
    pub dmr_talkgroup: Option<i64>,
    #[serde(default)]
    pub dstar_capable: bool,
    /// See [`Channel`]. Absent or blank means "derive it", which is what every
    /// channel imported from RepeaterBook needs — it carries a call sign but
    /// never a module letter.
    #[serde(default)]
    pub dstar_ur_call: Option<String>,
    #[serde(default)]
    pub dstar_rpt1: Option<String>,
    #[serde(default)]
    pub dstar_rpt2: Option<String>,
    #[serde(default)]
    pub ysf_capable: bool,
    #[serde(default)]
    pub nxdn_capable: bool,
    #[serde(default)]
    pub p25_capable: bool,
    pub p25_nac: Option<String>,
    #[serde(default)]
    pub m17_capable: bool,
    pub m17_can: Option<i64>,
    pub use_type: Option<String>,
    pub operational_status: Option<String>,
    pub service_type: Option<String>,
    pub city: Option<String>,
    pub county: Option<String>,
    pub state: Option<String>,
    pub country: Option<String>,
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    pub notes: Option<String>,
    /// Where the channel data came from. Imports set this themselves
    /// ("repeaterbook"); for a manual channel the user supplies it (defaults to
    /// "manual" when blank). Omitted/None on update preserves the existing value.
    pub source: Option<String>,
}

/// Filters for listing channels.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChannelFilter {
    pub search: Option<String>,
    pub band: Option<String>,
    pub mode: Option<String>,
    pub state: Option<String>,
    pub operational_status: Option<String>,
    pub source: Option<String>,
}

// ============================================================
// radio_models
// ============================================================
#[derive(Debug, Clone, Default, Serialize, Deserialize, FromRow)]
pub struct RadioModel {
    pub id: i64,
    pub manufacturer: String,
    pub model: String,
    pub display_name: String,
    pub analog_capable: bool,
    pub dmr_capable: bool,
    pub dstar_capable: bool,
    pub ysf_capable: bool,
    pub nxdn_capable: bool,
    pub p25_capable: bool,
    pub m17_capable: bool,
    pub aprs_capable: bool,
    pub covers_hf: bool,
    pub covers_vhf: bool,
    pub covers_uhf: bool,
    pub covers_220: bool,
    pub covers_900: bool,
    pub freq_min: Option<f64>,
    pub freq_max: Option<f64>,
    /// The bands this radio can transmit on, as a JSON array of
    /// `[min_mhz, max_mhz]` pairs (migration 0016). Unlike `freq_min`/`freq_max`
    /// this can describe disjoint bands — the FT5D's 144-148 + 430-450. NULL
    /// means the model has not been surveyed and the contiguous span plus the
    /// `covers_*` flags decide, as they always did.
    pub tx_bands: Option<String>,
    /// The bands this radio can receive on, same JSON shape. NULL means "the
    /// same as transmit". A channel inside this but outside `tx_bands` is still
    /// programmed, as a receive-only memory.
    pub rx_bands: Option<String>,
    pub memory_channels: Option<i64>,
    pub zones_supported: bool,
    pub max_zones: Option<i64>,
    pub channels_per_zone: Option<i64>,
    pub scan_lists_supported: bool,
    pub max_scan_lists: Option<i64>,
    pub banks_supported: bool,
    pub max_name_length: Option<i64>,
    pub export_format: Option<String>,
    pub connection_type: Option<String>,
    /// Live-USB driver key → `radios/<driver_key>/` (see migration 0014).
    /// NULL for export-only models with no serial driver.
    pub driver_key: Option<String>,
    /// Which frontend "Program radio" dialog to render: "generic" (default),
    /// "anytone", or NULL for no live-programming UI.
    pub programming_ui: Option<String>,
    pub non_channel_settings_schema: Option<String>,
}

// ============================================================
// radio_profiles
// ============================================================
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct RadioProfile {
    pub id: i64,
    pub display_name: String,
    pub radio_model_id: i64,
    pub non_channel_settings: Option<String>,
    pub notes: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RadioProfileInput {
    pub display_name: String,
    pub radio_model_id: i64,
    pub non_channel_settings: Option<String>,
    pub notes: Option<String>,
}

// ============================================================
// channel_lists
// ============================================================
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ChannelList {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ChannelListSummary {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub channel_count: i64,
}

/// A distinct city present in the channel data, with a representative
/// (averaged) coordinate. Used as the "distance from" origin picker.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct CityCentroid {
    pub city: String,
    pub state: Option<String>,
    pub latitude: f64,
    pub longitude: f64,
    pub count: i64,
}

// ============================================================
// scan_lists
// ============================================================
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ScanList {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub priority_channel_id: Option<i64>,
    pub priority_channel_2_id: Option<i64>,
    pub priority_select: i64,
    pub look_back_a: i64,
    pub look_back_b: i64,
    pub dropout_delay: i64,
    pub dwell_time: i64,
    pub revert_channel: i64,
    pub created_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct ScanListSummary {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub priority_channel_id: Option<i64>,
    pub priority_channel_2_id: Option<i64>,
    pub priority_select: i64,
    pub look_back_a: i64,
    pub look_back_b: i64,
    pub dropout_delay: i64,
    pub dwell_time: i64,
    pub revert_channel: i64,
    pub channel_count: i64,
}

/// The eight editable per-scan-list settings, as they arrive from the frontend
/// (channel ids, not radio slots). `priority_channel_id` is "priority channel 1".
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanListSettings {
    pub priority_channel_id: Option<i64>,
    pub priority_channel_2_id: Option<i64>,
    pub priority_select: i64,
    pub look_back_a: i64,
    pub look_back_b: i64,
    pub dropout_delay: i64,
    pub dwell_time: i64,
    pub revert_channel: i64,
}

// ============================================================
// talkgroups
// ============================================================
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Talkgroup {
    pub id: i64,
    pub tg_number: i64,
    pub name: String,
    pub network: String,
    pub call_type: String,
    pub notes: Option<String>,
    pub source: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

/// User-editable fields for creating / updating a talkgroup.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TalkgroupInput {
    pub tg_number: i64,
    pub name: String,
    pub network: String,
    pub call_type: String,
    pub notes: Option<String>,
}

/// A talkgroup assigned to a repeater channel, joined with the talkgroup's
/// library fields for display. Returned by `get_repeater_talkgroups`.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct RepeaterTalkgroup {
    pub id: i64,
    pub channel_id: i64,
    pub talkgroup_id: i64,
    pub timeslot: i64,
    pub position: i64,
    pub name_override: Option<String>,
    // joined from talkgroups
    pub tg_number: i64,
    pub name: String,
    pub network: String,
    pub call_type: String,
}

// ============================================================
// codeplugs
// ============================================================
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Codeplug {
    pub id: i64,
    pub name: String,
    pub radio_profile_id: Option<i64>,
    pub notes: Option<String>,
    pub last_exported: Option<String>,
    pub last_export_kind: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

/// Summary row for the codeplug card grid.
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct CodeplugSummary {
    pub id: i64,
    pub name: String,
    pub radio_profile_id: Option<i64>,
    pub profile_name: Option<String>,
    pub model_display_name: Option<String>,
    pub last_exported: Option<String>,
    pub last_export_kind: Option<String>,
    pub channel_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodeplugInput {
    pub name: String,
    pub radio_profile_id: Option<i64>,
    pub notes: Option<String>,
}

// ============================================================
// dashboard
// ============================================================
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardStats {
    pub total_channels: i64,
    pub total_channel_lists: i64,
    pub total_scan_lists: i64,
    pub total_codeplugs: i64,
    pub total_radio_profiles: i64,
    pub total_talkgroups: i64,
}

/// One record a dashboard warning points at: enough to name it and open it.
#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct DashboardWarningItem {
    pub id: i64,
    pub label: String,
}

/// Problems worth seeing before program time, grouped by the stat card they
/// belong to. An empty list means that check has nothing to say.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DashboardWarnings {
    /// DMR channels a codeplug will program with no talkgroup — the same test
    /// the direct programmers warn on at program time.
    pub dmr_without_talkgroup_in_codeplug: Vec<DashboardWarningItem>,
    /// The same, for channels no codeplug includes yet.
    pub dmr_without_talkgroup_unused: Vec<DashboardWarningItem>,
    /// DMR channels in a codeplug with no color code.
    pub dmr_without_color_code: Vec<DashboardWarningItem>,
    /// Channels in a codeplug that are marked Off Air.
    pub off_air_in_codeplug: Vec<DashboardWarningItem>,
    /// RepeaterBook records not refreshed within a year (#136).
    pub stale_repeaterbook: Vec<DashboardWarningItem>,
    /// Zones/groups not included in any codeplug.
    pub unused_channel_lists: Vec<DashboardWarningItem>,
    /// Zones/groups with no channels.
    pub empty_channel_lists: Vec<DashboardWarningItem>,
    /// Scan lists not included in any codeplug, nor assigned to any channel
    /// within one.
    pub unused_scan_lists: Vec<DashboardWarningItem>,
    /// Scan lists with no channels.
    pub empty_scan_lists: Vec<DashboardWarningItem>,
    /// A codeplug's scan list naming channels that codeplug does not program;
    /// one item per (codeplug, scan list).
    pub scan_list_channels_outside_zones: Vec<DashboardWarningItem>,
    /// Codeplugs with no radio profile, which cannot be programmed.
    pub codeplugs_without_profile: Vec<DashboardWarningItem>,
    /// Codeplugs with no zones/groups, so nothing to program.
    pub codeplugs_without_zones: Vec<DashboardWarningItem>,
    /// Codeplugs whose content differs from what was last programmed or
    /// exported. Only codeplugs stamped since migration 0021 can say.
    pub codeplugs_changed_since_programmed: Vec<DashboardWarningItem>,
    /// What programming each codeplug would warn about, skip, or refuse —
    /// one item per message, from the driver's own preview where it has one.
    pub codeplugs_program_problems: Vec<DashboardWarningItem>,
}

// ============================================================
// export
// ============================================================
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportPreviewRow {
    pub channel_id: i64,
    pub name: String,
    pub rx_freq: f64,
    pub mode: Option<String>,
    pub included: bool,
    /// Programmed, but the radio cannot transmit there — `included` is still
    /// true and `reason` explains the restriction rather than an exclusion.
    pub receive_only: bool,
    pub reason: Option<String>,
}

/// One zone in the preview's zone map, for a radio whose zones are fixed blocks
/// of memories. Most such radios store no zone names, so this map is the only
/// place the operator can learn that zone 2 is their GMRS list.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewZone {
    /// 1-based zone number, as the radio's own zone selector shows it.
    pub number: usize,
    pub list_name: String,
    /// The name as the radio will hold it; `None` when it stores none.
    pub stored_name: Option<String>,
    pub channels: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportPreview {
    pub codeplug_id: i64,
    pub radio_model: String,
    /// The exporter that will run: "chirp_csv" (single file) or "anytone_csv"
    /// (a Channel + TalkGroups CSV bundle). Lets the UI explain the output.
    pub export_format: String,
    pub included_count: usize,
    pub excluded_count: usize,
    /// How many of `included_count` are receive-only. Counted separately so a
    /// dialog can say "62 channels, 13 of them receive-only" without walking
    /// the rows.
    pub receive_only_count: usize,
    pub rows: Vec<ExportPreviewRow>,
    /// Whether this radio lays its memories out as fixed zone blocks at all.
    ///
    /// ⚠ Declared rather than inferred from `zones` being non-empty. Those are
    /// two different things: a fixed-zone radio whose every channel list was
    /// refused ALSO has no zones, and treating that as "not a zone radio" made
    /// the dialog fall back to a channel count for a write that would have
    /// placed nothing and blanked the radio.
    pub fixed_zones: bool,
    /// How many characters of a zone's name this radio stores, or `None` when it
    /// knows its zones by number only.
    pub fixed_zone_name_len: Option<usize>,
    /// The zone map, for radios that lay their memories out as fixed zone
    /// blocks. Empty for everything else — including zone radios whose zones
    /// are named records the driver writes (the AnyTone), because there the
    /// zones are not a property of where the channels land.
    ///
    /// ⚠ A channel in two of the codeplug's lists appears in BOTH zones and is
    /// programmed twice, so `zones` summed is the real memory count and
    /// `included_count` (which dedups across lists) can be lower.
    pub zones: Vec<PreviewZone>,
    /// What the operator needs told about that layout: a list that outgrew one
    /// zone, a list with nothing programmable in it, lists past the last zone.
    pub zone_notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportSummary {
    pub added: usize,
    /// Existing rows (matched by `repeaterbook_id`) merged from the fresh export:
    /// RB-authoritative fields refreshed, user overrides and custom names
    /// preserved. Used by the RepeaterBook re-import path.
    #[serde(default)]
    pub updated: usize,
    /// Existing rows left untouched. The native-backup restore skips duplicates
    /// rather than merging them, so it reports here instead of `updated`.
    #[serde(default)]
    pub skipped: usize,
    /// RepeaterBook API records a channel-backup file held and the import
    /// refused (#136): such data never moves between installs by file. Kept
    /// apart from `skipped` so they are not reported as duplicates.
    #[serde(default)]
    pub excluded_repeaterbook: usize,
}

// ============================================================
// dmr_users : DMR-ID -> callsign/name lookup library (radioid.net)
// ============================================================
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct DmrUser {
    pub id: i64,
    pub dmr_id: i64,
    pub callsign: String,
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub city: Option<String>,
    pub state: Option<String>,
    pub country: Option<String>,
    pub remarks: Option<String>,
    pub source: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmrUsersStatus {
    pub total: i64,
    pub last_refreshed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmrUsersRefreshSummary {
    pub fetched: usize,
    pub added: usize,
    pub updated: usize,
    pub total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmrExportCountryBreakdown {
    pub country: String,
    pub count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmrExportPreview {
    pub total_available: i64,
    pub will_export: i64,
    pub by_country: Vec<DmrExportCountryBreakdown>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DmrExportSummary {
    pub written: i64,
}
