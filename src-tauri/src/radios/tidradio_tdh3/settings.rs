//! TIDRADIO TD-H3 non-channel settings (the `SettingsProgrammer` half of the
//! driver). Moved here from `commands/tdh3.rs` in Chunk 3.4.
//!
//! Buffer offsets (image includes the 8-byte ident prefix), taken from CHIRP
//! `tdh8.py` `MEM_FORMAT_H3`'s `settings` struct `#seekto 0x0CA0` and
//! `poweron_msg` `#seekto 0x1c08`. Hardware-verified against real backup images.
//! CHIRP bitfields are MSB-first within each u8 (the first-declared field takes
//! the high bits), so e.g. `scanmode:2` at the top of its byte sits at bit
//! positions 7-6 (lsb 6, width 2).

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use serialport::SerialPort;

use crate::error::MapErrString;
use crate::radios::driver::{SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter};

use crate::radios::tidradio_tdh8::settings::{put, read_value, rejected_settings, with_rejected};
use crate::radios::tidradio_tdh8::settings_table::{Field, Kind};

use super::settings_table::FIELDS_TDH3;
use super::{do_ident, download, open_port, reident, upload, TidradioTdh3};

const SETTINGS_BASE: usize = 0x0CA0;
const POWERON_MSG_BASE: usize = 0x1C08;
const MSG_LEN: usize = 16;

// ============================================================
// SettingsReader / SettingsWriter (schema/JSON path)
// ============================================================

impl SettingsReader for TidradioTdh3 {
    /// Download the full image and decode the profile's settings out of it. The
    /// image doubles as the backup the command layer saves — one session.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let mut p = open_port(port)?;
        let ident = do_ident(&mut *p)?;
        let image = download(&mut *p, &ident)?;
        let settings = decode_profile_settings(&image, schema_json)?;
        Ok(SettingsCapture {
            settings,
            backup: image,
            backup_ext: "img",
        })
    }
}

impl SettingsWriter for TidradioTdh3 {
    /// Download + back up the current image, patch only the profile's settings
    /// bits, upload the whole main range (channels and every unmodeled setting
    /// preserved as read), then read back and verify in the SAME session — the
    /// TD-H3 stays in clone mode after a write, so the verify costs no second
    /// handshake. Verification failure is non-fatal: the write already happened,
    /// so it is reported in `note` rather than raised as an error.
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &std::path::Path,
    ) -> Result<SettingsWriteReport, String> {
        let settings_json = serde_json::to_string(settings).estr()?;
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = backup_dir.join(format!("tdh3-preprofile-{stamp}.img"));

        let mut p = open_port(port)?;

        // 1. Download + back up the current radio contents.
        let ident = do_ident(&mut *p)?;
        let mut image = download(&mut *p, &ident)?;
        refuse_a_plus(&image)?;
        std::fs::write(&backup_path, &image)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        // 2. Patch the profile's settings bits into the downloaded image.
        let rejected = rejected_settings(schema_json, settings, |one| {
            apply_profile_settings(&mut image.clone(), schema_json, one)
        })?;
        let fields_written = apply_profile_settings(&mut image, schema_json, &settings_json)?;

        // 3. Re-identify and upload the whole main range, then leave clone mode.
        std::thread::sleep(Duration::from_secs(1));
        reident(&mut *p)?;
        upload(&mut *p, &image)?;

        // 4. Read back and verify (non-fatal).
        let (verified, note) = match verify_settings_after_write(&mut *p, &image) {
            Ok((ok, note, _settings)) => (ok, note),
            Err(e) => (
                false,
                Some(format!(
                    "Profile written, but read-back verification could not run ({e}). \
                     Power-cycle the radio and use Read to confirm."
                )),
            ),
        };

        Ok(SettingsWriteReport {
            fields_written,
            verified: Some(verified),
            note: with_rejected(note, &rejected),
            backup_path: backup_path.to_string_lossy().to_string(),
            // Clone radios rewrite the whole main range and verify in-session,
            // so there is no per-window list and no `.expected.bin` to diff.
            expected_path: None,
            windows_written: Vec::new(),
        })
    }
}

/// A TD-H3 Plus answers as a TD-H3, and some settings bytes mean something else
/// on it (the side keys, the language), so its settings go through its own model.
fn refuse_a_plus(image: &[u8]) -> Result<(), String> {
    if super::power_tune_blank(image) {
        return Err(
            "this radio looks like a TD-H3 Plus: it has no TD-H3 power calibration. Some TD-H3 \
             settings mean something else on a Plus. Use a profile for the TD-H3 Plus model. \
             Nothing was written."
                .into(),
        );
    }
    Ok(())
}

/// The radio-global "options" Codeplug Magic exposes for editing — the common-settings
/// subset (the DTMF group and the six side/top-key assignments are intentionally
/// left out for now). Multi-value fields are carried as a zero-based index into
/// the matching label list on the frontend (see `Tdh3SETTINGS_*` lists there);
/// switches are plain booleans. These are NOT tied to a codeplug: they are read
/// from and written straight back to the connected radio.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Tdh3Settings {
    /// Squelch level 0..=9.
    pub squelch: u8,
    /// Display brightness as a 0..=4 index (label "1".."5"). Stored inverted on
    /// the radio (stored = 4 - index), handled in decode/encode.
    pub brightness: u8,
    /// Backlight time-out `ligcon`, index 0..=4 (CONT/5s/10s/15s/30s).
    pub backlight: u8,
    /// VOX gain `voxgain`, index 0..=5 (Off/1..5).
    pub vox_gain: u8,
    /// VOX delay `voxdelay`, index 0..=2 (1.05s/2.0s/3.0s).
    pub vox_delay: u8,
    /// Transmit time-out timer `tot`, index 0..=7 (Off/30S..210S).
    pub tot: u8,
    /// Scan resume mode `scanmode`, index 0..=2 (TO/CO/SE).
    pub scan_mode: u8,
    /// Power-on display `ponmsg`, index 0..=2 (Off/Msg/Icon).
    pub power_on_msg_mode: u8,
    /// Battery save `save`, index 0..=5 (Off/1:1/1:2/1:3/1:4/1:8).
    pub power_save: u8,
    /// Breathing LED `breathled`, index 0..=4 (Off/5S/10S/15S/30S).
    pub breath_led: u8,
    /// Display A mode `mdfa`, index 0..=1 (Frequency/Name).
    pub display_a: u8,
    /// Display B mode `mdfb`, index 0..=1 (Frequency/Name).
    pub display_b: u8,
    /// Alarm mode `alarm`, index 0..=1 (On site/Alarm).
    pub alarm_mode: u8,
    /// Key beep `btnvoice`.
    pub beep: bool,
    /// Voice prompt `voiceprompt`.
    pub voice_prompt: bool,
    /// Keypad auto-lock `keyautolock`.
    pub auto_lock: bool,
    /// Dual watch `dbrx`.
    pub dual_watch: bool,
    /// Enable TX on the 220 MHz band `tx220`.
    pub tx_220: bool,
    /// Enable TX on the 350 MHz band `tx350`.
    pub tx_350: bool,
    /// Enable TX on the 500 MHz band `tx500`.
    pub tx_500: bool,
    /// AM band receive `amband`.
    pub am_band: bool,
    /// Three lines of power-on message text (16 chars each).
    pub power_on_msg1: String,
    pub power_on_msg2: String,
    pub power_on_msg3: String,
}

/// Extract `width` bits at LSB position `lsb` from `byte`.
fn bits(byte: u8, lsb: u8, width: u8) -> u8 {
    let mask = ((1u16 << width) - 1) as u8;
    (byte >> lsb) & mask
}

/// Replace `width` bits at LSB position `lsb` in `byte` with `val`'s low bits.
fn set_bits(byte: &mut u8, lsb: u8, width: u8, val: u8) {
    let field = ((1u16 << width) - 1) as u8;
    let mask = field << lsb;
    *byte = (*byte & !mask) | ((val & field) << lsb);
}

/// Decode the editable settings from a full radio image. Byte indices are
/// relative to `SETTINGS_BASE`; see the struct field docs for each meaning.
pub(crate) fn decode_settings(image: &[u8]) -> Tdh3Settings {
    let s = &image[SETTINGS_BASE..];
    let bit = |i: usize, b: u8| (s[i] >> b) & 1 == 1;
    Tdh3Settings {
        squelch: s[17],
        brightness: 4u8.saturating_sub(s[5]),
        backlight: s[21],
        vox_gain: bits(s[15], 0, 3),
        vox_delay: s[22],
        tot: s[18],
        scan_mode: bits(s[9], 6, 2),
        power_on_msg_mode: bits(s[11], 6, 2),
        power_save: s[20],
        breath_led: bits(s[23], 4, 3),
        display_a: bits(s[10], 2, 1),
        display_b: bits(s[11], 4, 1),
        alarm_mode: bits(s[23], 0, 1),
        beep: bit(9, 2),
        voice_prompt: bit(9, 0),
        auto_lock: bit(9, 4),
        dual_watch: bit(11, 2),
        tx_220: bit(19, 4),
        tx_350: bit(19, 3),
        tx_500: bit(19, 2),
        am_band: bit(23, 1),
        power_on_msg1: decode_msg(image, 0),
        power_on_msg2: decode_msg(image, 1),
        power_on_msg3: decode_msg(image, 2),
    }
}

/// Patch the editable settings into a downloaded image in place, touching only
/// the specific bits/bytes each field owns (every other byte — including the
/// unknown/reserved bits packed alongside — is preserved exactly as read).
///
/// TEST-ONLY since Chunk 3.7. The shipping write path is the schema-driven
/// [`apply_profile_settings`]; this typed encoder existed for the form-based
/// `save_tdh3_settings_to_profile` command, which is gone. It is kept because
/// it is the round-trip oracle that locks the `SLoc` bit map against
/// [`decode_settings`] — the decode side is still very much live.
#[cfg(test)]
pub(crate) fn encode_settings(image: &mut [u8], st: &Tdh3Settings) {
    let b = SETTINGS_BASE;
    image[b + 17] = st.squelch.min(9);
    image[b + 5] = 4u8.saturating_sub(st.brightness.min(4));
    image[b + 21] = st.backlight.min(4);
    set_bits(&mut image[b + 15], 0, 3, st.vox_gain.min(5));
    image[b + 22] = st.vox_delay.min(2);
    image[b + 18] = st.tot.min(7);
    set_bits(&mut image[b + 9], 6, 2, st.scan_mode.min(2));
    set_bits(&mut image[b + 11], 6, 2, st.power_on_msg_mode.min(2));
    image[b + 20] = st.power_save.min(5);
    set_bits(&mut image[b + 23], 4, 3, st.breath_led.min(4));
    set_bits(&mut image[b + 10], 2, 1, st.display_a & 1);
    set_bits(&mut image[b + 11], 4, 1, st.display_b & 1);
    set_bits(&mut image[b + 23], 0, 1, st.alarm_mode & 1);
    set_bits(&mut image[b + 9], 2, 1, st.beep as u8);
    set_bits(&mut image[b + 9], 0, 1, st.voice_prompt as u8);
    set_bits(&mut image[b + 9], 4, 1, st.auto_lock as u8);
    set_bits(&mut image[b + 11], 2, 1, st.dual_watch as u8);
    set_bits(&mut image[b + 19], 4, 1, st.tx_220 as u8);
    set_bits(&mut image[b + 19], 3, 1, st.tx_350 as u8);
    set_bits(&mut image[b + 19], 2, 1, st.tx_500 as u8);
    set_bits(&mut image[b + 23], 1, 1, st.am_band as u8);
    encode_msg(image, 0, &st.power_on_msg1);
    encode_msg(image, 1, &st.power_on_msg2);
    encode_msg(image, 2, &st.power_on_msg3);
}

/// Read one 16-byte power-on message line (left-aligned, null/0xFF-padded).
/// Non-printable bytes render as a space so a junk byte stays visible.
fn decode_msg(image: &[u8], i: usize) -> String {
    let off = POWERON_MSG_BASE + i * MSG_LEN;
    if off + MSG_LEN > image.len() {
        return String::new();
    }
    image[off..off + MSG_LEN]
        .iter()
        .take_while(|&&b| b != 0x00 && b != 0xFF)
        .map(|&b| if (0x20..0x7F).contains(&b) { b as char } else { ' ' })
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Write one 16-byte power-on message line: left-aligned ASCII, null-padded,
/// non-ASCII (or out-of-range) chars folded to a space.
fn encode_msg(image: &mut [u8], i: usize, text: &str) {
    let off = POWERON_MSG_BASE + i * MSG_LEN;
    let mut buf = [0u8; MSG_LEN];
    for (j, ch) in text.chars().take(MSG_LEN).enumerate() {
        let c = ch as u32;
        buf[j] = if (0x20..0x7F).contains(&c) { c as u8 } else { b' ' };
    }
    image[off..off + MSG_LEN].copy_from_slice(&buf);
}

/// Re-read the radio and compare decoded settings to what we intended to write.
pub(crate) fn verify_settings_after_write(
    p: &mut dyn SerialPort,
    intended: &[u8],
) -> Result<(bool, Option<String>, Tdh3Settings), String> {
    std::thread::sleep(Duration::from_secs(1));
    let ident = reident(p)?;
    let readback = download(p, &ident)?;

    let expected = decode_settings(intended);
    let actual = decode_settings(&readback);
    if expected == actual && extras_match(intended, &readback) {
        Ok((true, None, actual))
    } else {
        Ok((
            false,
            Some(
                "Read-back settings differ from what was sent. The pre-write backup is saved \
                 if you need to revert."
                    .to_string(),
            ),
            actual,
        ))
    }
}

// ============================================================
// Apply a saved radio profile's settings
// ============================================================
//
// The TD-H3 radio profile stores its `non_channel_settings` as JSON keyed by the
// CHIRP `RadioSetting` names in the model's settings schema (squelch, ligcon,
// btnvoice, ponmsg, brightness, tx220…). This mirrors the UV-5R
// `radios::baofeng_uv5r::settings::apply_profile_settings`: patch each KNOWN key's bits into a
// downloaded image (unknown/unsupported keys — the deferred DTMF + key groups —
// are skipped, so they're preserved as read), then upload. Only the settings
// region changes; channels are untouched.

/// Where one TD-H3 schema key lives, as an index relative to `SETTINGS_BASE`.
enum SLoc {
    /// Whole byte = the resolved index.
    Byte(usize),
    /// Whole byte, but stored INVERTED as `4 - index` (brightness only).
    BrightnessByte(usize),
    /// `width` bits at LSB `lsb` within the byte (others preserved).
    Bits(usize, u8, u8),
    /// One of the three 16-byte power-on message lines (0..=2).
    Msg(usize),
}

/// Resolve a TD-H3 schema key to its storage location, or `None` for keys we
/// don't write (the deferred DTMF group + side/top-key assignments).
fn tdh3_loc(key: &str) -> Option<SLoc> {
    Some(match key {
        "squelch" => SLoc::Byte(17),
        "brightness" => SLoc::BrightnessByte(5),
        "ligcon" => SLoc::Byte(21),
        "voxgain" => SLoc::Bits(15, 0, 3),
        "voxdelay" => SLoc::Byte(22),
        "tot" => SLoc::Byte(18),
        "scanmode" => SLoc::Bits(9, 6, 2),
        "ponmsg" => SLoc::Bits(11, 6, 2),
        "save" => SLoc::Byte(20),
        "breathled" => SLoc::Bits(23, 4, 3),
        "mdfa" => SLoc::Bits(10, 2, 1),
        "mdfb" => SLoc::Bits(11, 4, 1),
        "alarm" => SLoc::Bits(23, 0, 1),
        "btnvoice" => SLoc::Bits(9, 2, 1),
        "voiceprompt" => SLoc::Bits(9, 0, 1),
        "keyautolock" => SLoc::Bits(9, 4, 1),
        "dbrx" => SLoc::Bits(11, 2, 1),
        "tx220" => SLoc::Bits(19, 4, 1),
        "tx350" => SLoc::Bits(19, 3, 1),
        "tx500" => SLoc::Bits(19, 2, 1),
        "amband" => SLoc::Bits(23, 1, 1),
        "poweron_msg.msg1" => SLoc::Msg(0),
        "poweron_msg.msg2" => SLoc::Msg(1),
        "poweron_msg.msg3" => SLoc::Msg(2),
        _ => return None,
    })
}

/// The fields `tdh3_loc` does not carry: generated, and measured from CHIRP
/// rather than seen on a radio.
fn extra_field(key: &str) -> Option<&'static Field> {
    FIELDS_TDH3.iter().find(|f| f.key == key)
}

/// Whether the generated fields hold the same values in two images.
fn extras_match(a: &[u8], b: &[u8]) -> bool {
    FIELDS_TDH3.iter().all(|f| match f.kind {
        Kind::Choice { mask, .. } => a[f.at] & mask == b[f.at] & mask,
        _ => a[f.at..f.at + f.len] == b[f.at..f.at + f.len],
    })
}

/// Build a `key -> option labels` map from the model schema, so a stored select
/// label (e.g. "15s", "Name", "Icon") can be turned back into its byte index.
fn schema_options(schema_json: &str) -> Result<HashMap<String, Vec<String>>, String> {
    let schema: Value = serde_json::from_str(schema_json)
        .map_err(|e| format!("invalid settings schema JSON: {e}"))?;
    let arr = schema.as_array().ok_or("settings schema is not a JSON array")?;
    let mut map = HashMap::new();
    for field in arr {
        if let (Some(key), Some(opts)) = (
            field.get("key").and_then(Value::as_str),
            field.get("options").and_then(Value::as_array),
        ) {
            let labels = opts
                .iter()
                .filter_map(|o| o.as_str().map(str::to_string))
                .collect();
            map.insert(key.to_string(), labels);
        }
    }
    Ok(map)
}

/// Resolve a profile value to a byte index: booleans → 0/1, numbers as-is,
/// select labels → their option index.
fn resolve_index(key: &str, value: &Value, options: &HashMap<String, Vec<String>>) -> Option<i64> {
    match value {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64(),
        Value::String(s) => options
            .get(key)
            .and_then(|opts| opts.iter().position(|o| o == s))
            .map(|i| i as i64),
        _ => None,
    }
}

/// Patch a profile's `non_channel_settings` into a downloaded image. Returns the
/// number of fields applied (unknown keys and unresolvable values are skipped so
/// a partial/odd profile can't corrupt the write). Touches only each field's own
/// bits; every other byte stays exactly as read.
pub fn apply_profile_settings(
    image: &mut [u8],
    schema_json: &str,
    settings_json: &str,
) -> Result<usize, String> {
    let options = schema_options(schema_json)?;
    let settings: Value = serde_json::from_str(settings_json)
        .map_err(|e| format!("invalid profile settings JSON: {e}"))?;
    let obj = settings
        .as_object()
        .ok_or("profile settings is not a JSON object")?;

    let mut applied = 0usize;
    for (key, value) in obj {
        let Some(loc) = tdh3_loc(key) else {
            if let Some(f) = extra_field(key) {
                let none = Vec::new();
                if put(image, f, options.get(key).unwrap_or(&none), value) {
                    applied += 1;
                }
            }
            continue;
        };
        let ok = match loc {
            SLoc::Byte(n) => match resolve_index(key, value, &options) {
                Some(v) if SETTINGS_BASE + n < image.len() => {
                    image[SETTINGS_BASE + n] = v as u8;
                    true
                }
                _ => false,
            },
            SLoc::BrightnessByte(n) => match resolve_index(key, value, &options) {
                Some(v) if SETTINGS_BASE + n < image.len() => {
                    image[SETTINGS_BASE + n] = 4u8.saturating_sub((v as u8).min(4));
                    true
                }
                _ => false,
            },
            SLoc::Bits(n, lsb, w) => match resolve_index(key, value, &options) {
                Some(v) if SETTINGS_BASE + n < image.len() => {
                    set_bits(&mut image[SETTINGS_BASE + n], lsb, w, v as u8);
                    true
                }
                _ => false,
            },
            SLoc::Msg(i) => match value.as_str() {
                Some(s) if POWERON_MSG_BASE + i * MSG_LEN + MSG_LEN <= image.len() => {
                    encode_msg(image, i, s);
                    true
                }
                _ => false,
            },
        };
        if ok {
            applied += 1;
        }
    }
    Ok(applied)
}

/// Read the numeric byte index a non-`Msg` location holds.
fn read_index(image: &[u8], loc: &SLoc) -> i64 {
    match loc {
        SLoc::Byte(n) => *image.get(SETTINGS_BASE + n).unwrap_or(&0) as i64,
        SLoc::BrightnessByte(n) => {
            4i64 - (*image.get(SETTINGS_BASE + n).unwrap_or(&0)).min(4) as i64
        }
        SLoc::Bits(n, lsb, w) => bits(*image.get(SETTINGS_BASE + n).unwrap_or(&0), *lsb, *w) as i64,
        SLoc::Msg(_) => 0,
    }
}

/// Decode an image's settings into the schema-keyed JSON a profile stores
/// (booleans, select labels, integers, text) — the inverse of
/// [`apply_profile_settings`]. Only the keys we know how to locate are emitted.
pub fn decode_profile_settings(image: &[u8], schema_json: &str) -> Result<Value, String> {
    let schema: Value = serde_json::from_str(schema_json)
        .map_err(|e| format!("invalid settings schema JSON: {e}"))?;
    let arr = schema.as_array().ok_or("settings schema is not a JSON array")?;
    let mut map = serde_json::Map::new();
    for field in arr {
        let Some(key) = field.get("key").and_then(Value::as_str) else {
            continue;
        };
        let Some(loc) = tdh3_loc(key) else {
            if let Some(f) = extra_field(key) {
                let options: Vec<String> = field
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|o| o.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                    .unwrap_or_default();
                let value = read_value(image, f, &options);
                if !value.is_null() {
                    map.insert(key.to_string(), value);
                }
            }
            continue;
        };
        let ftype = field.get("type").and_then(Value::as_str).unwrap_or("text");
        let value = match loc {
            // 0xFF is a byte the radio never set, not the dimmest level.
            SLoc::BrightnessByte(n) if image[SETTINGS_BASE + n] > 4 => continue,
            SLoc::Msg(i) => Value::String(decode_msg(image, i)),
            ref other => {
                let n = read_index(image, other);
                match ftype {
                    "boolean" => Value::Bool(n != 0),
                    "select" => {
                        let label = field
                            .get("options")
                            .and_then(Value::as_array)
                            .and_then(|opts| opts.get(n as usize))
                            .and_then(Value::as_str);
                        match label {
                            Some(s) => Value::String(s.to_string()),
                            None => continue, // out-of-range index; skip
                        }
                    }
                    _ => Value::Number(n.into()),
                }
            }
        };
        map.insert(key.to_string(), value);
    }
    Ok(Value::Object(map))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_settings() -> Tdh3Settings {
        Tdh3Settings {
            squelch: 3,
            brightness: 2, // index 2 → stored 4 - 2 = 2
            backlight: 1,
            vox_gain: 4,
            vox_delay: 1,
            tot: 5,
            scan_mode: 2,
            power_on_msg_mode: 1,
            power_save: 3,
            breath_led: 4,
            display_a: 1,
            display_b: 0,
            alarm_mode: 1,
            beep: true,
            voice_prompt: false,
            auto_lock: true,
            dual_watch: true,
            tx_220: true,
            tx_350: false,
            tx_500: true,
            am_band: true,
            power_on_msg1: "WW8L".into(),
            power_on_msg2: "TIM".into(),
            power_on_msg3: "73".into(),
        }
    }

    fn td_h3_schema() -> String {
        crate::seed::test_model("TD-H3").non_channel_settings_schema.unwrap()
    }

    /// 56 of the form's 80 fields once did nothing. None may again.
    #[test]
    fn every_form_field_is_written_and_every_option_has_a_value() {
        let schema: Value = serde_json::from_str(&td_h3_schema()).unwrap();
        for f in schema.as_array().unwrap().iter().filter(|f| f["type"] != "section") {
            let key = f["key"].as_str().unwrap();
            let Some(x) = extra_field(key) else {
                assert!(tdh3_loc(key).is_some(), "{key} is on the form and never written");
                continue;
            };
            assert!(tdh3_loc(key).is_none(), "{key} has two encoders");
            if let Kind::Choice { values, .. } = x.kind {
                let n = f["options"].as_array().map_or(2, Vec::len);
                assert_eq!(n, values.len(), "{key}");
            }
        }
        for f in FIELDS_TDH3 {
            assert!(schema.as_array().unwrap().iter().any(|s| s["key"] == f.key), "{} is on no form", f.key);
        }
    }

    #[test]
    fn a_plus_is_refused_a_td_h3s_settings() {
        let mut image = vec![0u8; 0x2008];
        assert!(refuse_a_plus(&image).is_ok());
        image[0x1F58..0x1F78].fill(0xFF);
        assert!(refuse_a_plus(&image).unwrap_err().contains("TD-H3 Plus model"));
    }

    #[test]
    fn a_code_the_radio_cannot_hold_is_named() {
        let schema = td_h3_schema();
        let image = vec![0u8; 0x2008];
        let settings = serde_json::json!({"group1": "12-34", "group2": "12#", "squelch": "3", "nosuch": 1});
        let r = rejected_settings(&schema, &settings, |one| {
            apply_profile_settings(&mut image.clone(), &schema, one)
        })
        .unwrap();
        assert_eq!(r, ["DTMF Group 1 (\"12-34\" cannot be stored on this radio)"]);
    }

    /// CHIRP's own TD-H3 image holds the code 123 as `01 02 03 FF.. 03`.
    #[test]
    fn a_dtmf_code_carries_its_length() {
        let schema = td_h3_schema();
        let mut image = vec![0u8; 0x2008];
        assert_eq!(apply_profile_settings(&mut image, &schema, r#"{"group1": "123"}"#).unwrap(), 1);
        let mut want = [0xFFu8; 16];
        want[..3].copy_from_slice(&[1, 2, 3]);
        want[15] = 3;
        assert_eq!(image[0x1838..0x1848], want);
        let back = decode_profile_settings(&image, &schema).unwrap();
        assert_eq!((back["group1"].as_str(), back["group2"].as_str()), (Some("123"), Some("")));
        // Blank leaves the radio's code alone.
        assert_eq!(apply_profile_settings(&mut image, &schema, r#"{"group1": ""}"#).unwrap(), 0);
        assert_eq!(image[0x1838..0x1848], want);
    }

    /// `TDH3_BACKUPS`: folders of real backups, `:`-separated (not in CI).
    #[test]
    fn real_backups_reencode_unchanged() {
        let Ok(dirs) = std::env::var("TDH3_BACKUPS") else { return };
        let schema = td_h3_schema();
        let mut n = 0;
        for e in dirs.split(':').flat_map(|d| std::fs::read_dir(d).unwrap().flatten()) {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.contains("tdh3") || !name.ends_with(".img") {
                continue;
            }
            let image = std::fs::read(e.path()).unwrap();
            let s = decode_profile_settings(&image, &schema).unwrap();
            let mut again = image.clone();
            apply_profile_settings(&mut again, &schema, &s.to_string()).unwrap();
            let d: Vec<_> = (0..image.len()).filter(|&i| image[i] != again[i]).map(|i| format!("{i:04X}")).collect();
            assert!(d.is_empty(), "{name}: {d:?}");
            assert!(!crate::radios::tidradio_tdh3::power_tune_blank(&image), "{name}");
            n += 1;
        }
        println!("{n} real backups unchanged");
        assert!(n > 0);
    }

    #[test]
    fn settings_round_trip_through_an_image() {
        // Start from a realistic image (0xFF fill) and confirm encode → decode
        // returns exactly what we put in for every field.
        let mut image = vec![0xFFu8; 0x2008];
        let st = sample_settings();
        encode_settings(&mut image, &st);
        assert_eq!(decode_settings(&image), st);
    }

    #[test]
    fn settings_encode_preserves_neighbouring_bits() {
        // The reserved/unknown bits packed alongside our fields must survive a
        // write untouched. Fill with 0xFF, encode all-zero-ish settings, and
        // check a byte we only partially own keeps its foreign bits.
        let mut image = vec![0xFFu8; 0x2008];
        let st = Tdh3Settings {
            scan_mode: 0,
            power_on_msg_mode: 0,
            beep: false,
            voice_prompt: false,
            auto_lock: false,
            dual_watch: false,
            display_b: 0,
            ..sample_settings()
        };
        encode_settings(&mut image, &st);
        // Byte 9 holds scanmode(7-6), keyautolock(4), btnvoice(2), voiceprompt(0)
        // plus unused16(5)/unused17(3)/unknown18(1) which started as 1s and must
        // remain set: 0b0010_1010 = 0x2A.
        assert_eq!(image[SETTINGS_BASE + 9], 0x2A);
    }

    #[test]
    fn brightness_inverts_between_stored_and_index() {
        let mut image = vec![0xFFu8; 0x2008];
        let mut st = sample_settings();
        st.brightness = 0; // brightest display → stored 4
        encode_settings(&mut image, &st);
        assert_eq!(image[SETTINGS_BASE + 5], 4);
        assert_eq!(decode_settings(&image).brightness, 0);
    }

    #[test]
    fn power_on_message_is_left_aligned_null_padded() {
        let mut image = vec![0xFFu8; 0x2008];
        let mut st = sample_settings();
        st.power_on_msg1 = "WW8L".into();
        encode_settings(&mut image, &st);
        assert_eq!(&image[POWERON_MSG_BASE..POWERON_MSG_BASE + 4], b"WW8L");
        assert_eq!(image[POWERON_MSG_BASE + 4], 0x00);
        assert_eq!(decode_settings(&image).power_on_msg1, "WW8L");
    }

    #[test]
    fn profile_settings_apply_by_schema_key() {
        // The TD-H3 schema keys (CHIRP names) with select labels + booleans +
        // text, applied to an image, must land at the right bits — and decode
        // back to the expected struct values (proves the schema→bits mapping).
        let schema = r#"[
            {"key":"squelch","type":"select","options":["0","1","2","3","4","5","6","7","8","9"]},
            {"key":"brightness","type":"select","options":["1","2","3","4","5"]},
            {"key":"ligcon","type":"select","options":["CONT","5s","10s","15s","30s"]},
            {"key":"voxgain","type":"select","options":["Off","1","2","3","4","5"]},
            {"key":"ponmsg","type":"select","options":["Off","Msg","Icon"]},
            {"key":"mdfa","type":"select","options":["Frequency","Name"]},
            {"key":"alarm","type":"select","options":["On site","Alarm"]},
            {"key":"btnvoice","type":"boolean"},
            {"key":"tx220","type":"boolean"},
            {"key":"poweron_msg.msg1","type":"text"},
            {"key":"ssidekey1","type":"select","options":["None","FM Radio"]}
        ]"#;
        let settings = r#"{
            "squelch":"7","brightness":"5","ligcon":"15s","voxgain":"3",
            "ponmsg":"Icon","mdfa":"Name","alarm":"Alarm","btnvoice":true,
            "tx220":true,"poweron_msg.msg1":"WW8L","ssidekey1":"FM Radio"
        }"#;
        let mut image = vec![0xFFu8; 0x2008];
        let applied = apply_profile_settings(&mut image, schema, settings).unwrap();
        assert_eq!(applied, 11);
        assert_eq!(image[0x0C99], 1); // PF1 short press, from the generated table

        let d = decode_settings(&image);
        assert_eq!(d.squelch, 7);
        assert_eq!(d.brightness, 4); // label "5" → index 4 (stored inverted as 0)
        assert_eq!(image[SETTINGS_BASE + 5], 0);
        assert_eq!(d.backlight, 3); // "15s" → index 3
        assert_eq!(d.vox_gain, 3);
        assert_eq!(d.power_on_msg_mode, 2); // "Icon"
        assert_eq!(d.display_a, 1); // "Name"
        assert_eq!(d.alarm_mode, 1); // "Alarm"
        assert!(d.beep);
        assert!(d.tx_220);
        assert_eq!(d.power_on_msg1, "WW8L");
    }

    #[test]
    fn decode_profile_settings_round_trips_apply() {
        // Apply a schema-keyed profile to an image, then decode it back out: the
        // emitted JSON must match the input for every supported key (the
        // radio→profile import is the faithful inverse of profile→radio apply).
        let schema = r#"[
            {"key":"squelch","type":"select","options":["0","1","2","3","4","5","6","7","8","9"]},
            {"key":"brightness","type":"select","options":["1","2","3","4","5"]},
            {"key":"ligcon","type":"select","options":["CONT","5s","10s","15s","30s"]},
            {"key":"ponmsg","type":"select","options":["Off","Msg","Icon"]},
            {"key":"mdfa","type":"select","options":["Frequency","Name"]},
            {"key":"btnvoice","type":"boolean"},
            {"key":"tx220","type":"boolean"},
            {"key":"poweron_msg.msg1","type":"text"},
            {"key":"ssidekey1","type":"select","options":["None","FM Radio"]}
        ]"#;
        let input = r#"{
            "squelch":"7","brightness":"5","ligcon":"15s","ponmsg":"Icon",
            "mdfa":"Name","btnvoice":true,"tx220":true,"poweron_msg.msg1":"WW8L"
        }"#;
        let mut image = vec![0xFFu8; 0x2008];
        apply_profile_settings(&mut image, schema, input).unwrap();

        let decoded = decode_profile_settings(&image, schema).unwrap();
        assert_eq!(decoded["squelch"], serde_json::json!("7"));
        assert_eq!(decoded["brightness"], serde_json::json!("5"));
        assert_eq!(decoded["ligcon"], serde_json::json!("15s"));
        assert_eq!(decoded["ponmsg"], serde_json::json!("Icon"));
        assert_eq!(decoded["mdfa"], serde_json::json!("Name"));
        assert_eq!(decoded["btnvoice"], serde_json::json!(true));
        assert_eq!(decoded["tx220"], serde_json::json!(true));
        assert_eq!(decoded["poweron_msg.msg1"], serde_json::json!("WW8L"));
        // Never set: 0xFF is none of the key's values, so it is left out.
        assert!(decoded.get("ssidekey1").is_none());
    }

    #[test]
    fn profile_apply_skips_unknown_keys_and_preserves_neighbors() {
        // An unsupported key must be skipped, and applying one bitfield must not
        // disturb the reserved bits sharing its byte.
        let schema = r#"[{"key":"dbrx","type":"boolean"},{"key":"nosuch","type":"boolean"}]"#;
        let mut image = vec![0xFFu8; 0x2008];
        let applied =
            apply_profile_settings(&mut image, schema, r#"{"dbrx":false,"nosuch":true}"#).unwrap();
        assert_eq!(applied, 1);
        // byte 11: dbrx is bit 2 → cleared; the other bits stay 1 → 0xFB.
        assert_eq!(image[SETTINGS_BASE + 11], 0xFB);
    }

    #[test]
    fn set_bits_replaces_only_the_field() {
        let mut byte = 0xFFu8;
        set_bits(&mut byte, 6, 2, 0b01); // top two bits → 01
        assert_eq!(byte, 0b0111_1111);
        let mut byte = 0x00u8;
        set_bits(&mut byte, 2, 1, 1);
        assert_eq!(byte, 0b0000_0100);
    }
}
