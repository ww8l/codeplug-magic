//! UV-5R non-channel settings encoder (Phase C).
//!
//! Ports CHIRP's `uv5r.py` `set_settings` so the radio profile's 74 editable
//! settings (the `non_channel_settings` JSON, keyed by CHIRP `RadioSetting`
//! names) can be written straight to the radio. The values are encoded into the
//! freshly-downloaded image — the same round-tripped buffer the channel encoder
//! patches — so only the bytes we explicitly set change; everything else is
//! exactly what we read back from the radio.
//!
//! Memory map. CHIRP's `MEM_FORMAT` `#seekto` values are IMAGE offsets: the
//! image keeps the 8-byte ident prefix, so radio address 0x0000 is at image
//! 0x0008 (the channel struct is `#seekto 0x0008`). We therefore use the seektos
//! verbatim — do NOT re-add the +8. The aux block, read from radio 0x1EC0, is
//! appended after names at image 0x1808, so an aux address maps to
//! `0x1808 + (addr - 0x1EC0)`:
//!   - `settings`  struct @ image 0x0E28
//!   - `wmchannel` struct @ image 0x0E7E
//!   - `vfoa`/`vfob` @ image 0x0F10/0x0F30
//!   - `ani` (DTMF)  @ image 0x0C88
//!   - `pttid[15]`   @ image 0x0B08
//!   - `poweron_msg` @ image 0x1828 (radio 0x1EE0)
//!   - `limits_new`  @ image 0x1908 (radio 0x1FC0)

use std::collections::HashMap;

use serde_json::Value;

use crate::radios::driver::{SettingsCapture, SettingsReader, SettingsWriteReport, SettingsWriter};

use super::{backup_filename_for, download, upload_and_verify, BaofengUv5r, Chirp, Variant};

impl SettingsReader for BaofengUv5r {
    /// Download the full image and decode the profile's settings out of it. One
    /// session: the image doubles as the backup the command layer saves, so the
    /// port is never opened twice for a single read.
    fn read_settings(&self, port: &str, schema_json: &str) -> Result<SettingsCapture, String> {
        let (mut p, _magic, ident) = self.connect(port)?;
        let image = download(&mut *p, &ident, self.0.aux_block)?;
        let settings = decode_settings_from_image_for(self.0, &image, schema_json)?;
        Ok(SettingsCapture {
            settings,
            backup: image,
            backup_ext: "img",
        })
    }
}

impl SettingsWriter for BaofengUv5r {
    /// The profile's settings alone, channels untouched — the Program path's
    /// own settings upload with the channel patch left out. Download and back
    /// up, apply the settings to that image, upload the settings ranges (the
    /// channels inside them go back exactly as read), then read back and compare
    /// every written byte. Nothing is uploaded when no byte changed.
    fn write_settings(
        &self,
        port: &str,
        settings: &Value,
        schema_json: &str,
        backup_dir: &std::path::Path,
    ) -> Result<SettingsWriteReport, String> {
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let v = self.0;
        let backup_path = backup_dir.join(backup_filename_for(v, "presettings", "", &stamp));
        let (mut p, _magic, ident) = self.connect(port)?;
        let base = download(&mut *p, &ident, v.aux_block)?;
        std::fs::write(&backup_path, &base)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        let mut image = base.clone();
        let settings_json =
            serde_json::to_string(settings).map_err(|e| format!("invalid profile settings: {e}"))?;
        let fields_written = apply_profile_settings_for(v, &mut image, schema_json, &settings_json)?;
        let report = |verified, note| SettingsWriteReport {
            fields_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            expected_path: None,
            windows_written: Vec::new(),
        };
        if image == base {
            return Ok(report(
                true,
                Some("every setting already matched the radio — nothing was written".into()),
            ));
        }

        // Only the 16-byte blocks whose bytes changed. The settings ranges also
        // hold every channel and name, and a settings write has no business
        // re-sending them: a dropped cable would leave channels half-rewritten
        // that were never meant to change.
        let main = changed_runs(&base, &image, SETTINGS_MAIN_RANGES, super::main_offset);
        let aux = changed_runs(&base, &image, aux_ranges(v, &base), super::aux_offset);

        std::thread::sleep(std::time::Duration::from_secs(1));
        let restore_hint = |e: String| {
            crate::radios::driver::with_restore_hint(
                e,
                &backup_path,
                "Restore it with \"Restore backup…\" in the Program dialog and pick that file.",
            )
        };
        let checked = upload_and_verify(&mut *p, v, &image, &main, &aux).map_err(restore_hint)?;
        Ok(match checked {
            Ok((ok, note, _)) => report(ok, note),
            Err(e) => report(
                false,
                Some(format!(
                    "Settings written, but read-back verification could not run ({e}). \
                     Power-cycle the radio and use Read to confirm."
                )),
            ),
        })
    }
}

/// The parts of `ranges` (radio addresses) whose bytes differ between two
/// images, as runs of whole 0x10-byte blocks — the unit the radio is written
/// in. A block past the end of either image (no aux data was read) is skipped.
pub(crate) fn changed_runs(
    before: &[u8],
    after: &[u8],
    ranges: &[(u16, u16)],
    offset: fn(u16) -> usize,
) -> Vec<(u16, u16)> {
    let mut runs: Vec<(u16, u16)> = Vec::new();
    for &(start, end) in ranges {
        let mut addr = start;
        while addr < end {
            let off = offset(addr);
            let differs = off + 0x10 <= before.len().min(after.len())
                && before[off..off + 0x10] != after[off..off + 0x10];
            if differs {
                match runs.last_mut() {
                    Some(last) if last.1 == addr => last.1 = addr + 0x10,
                    _ => runs.push((addr, addr + 0x10)),
                }
            }
            addr += 0x10;
        }
    }
    runs
}

// Aux-block relocation: the bytes read from radio 0x1EC0 onward are stored in
// the image immediately after the main block + names (which end at 0x1808).
pub const AUX_IMAGE_BASE: usize = 0x1808;
pub const AUX_RADIO_BASE: u16 = 0x1EC0;

/// Radio-address ranges to upload when settings are written. These mirror
/// CHIRP's `_do_upload` main ranges (converted from image offsets to radio
/// addresses) and cover channels, names, DTMF, and the whole settings block.
/// The two skipped gaps (radio 0x0CF0–0x0D00 and 0x0DF0–0x0E00) are calibration
/// bytes CHIRP never writes.
pub const SETTINGS_MAIN_RANGES: &[(u16, u16)] =
    &[(0x0000, 0x0CF0), (0x0D00, 0x0DF0), (0x0E00, 0x1800)];

/// Aux-block ranges holding the power-on message (0x1EE0) and the "new" band
/// limits (0x1FC0). Written in addition to the main ranges.
pub const SETTINGS_AUX_RANGES: &[(u16, u16)] = &[(0x1EE0, 0x1EF0), (0x1FC0, 0x1FD0)];

/// The same for firmware before BFB291 (CHIRP `_do_upload`, `_image_is_orig`):
/// its band limits are the "old" block, which runs to radio 0x1FE0.
pub const ORIG_AUX_RANGES: &[(u16, u16)] = &[(0x1EE0, 0x1EF0), (0x1FC0, 0x1FE0)];

/// The aux ranges a settings write sends for this model and image: none for a
/// radio without the aux block (the UV-6), which CHIRP never writes there
/// either, and the old band-limit block's range on pre-BFB291 firmware.
pub(crate) fn aux_ranges(v: &Variant, image: &[u8]) -> &'static [(u16, u16)] {
    if !v.aux_block {
        &[]
    } else if is_orig(v, image) {
        ORIG_AUX_RANGES
    } else {
        SETTINGS_AUX_RANGES
    }
}

/// CHIRP's `_is_orig()`: firmware before BFB291, read from the image's
/// firmware string (image 0x1838). Only models whose CHIRP class leaves it to
/// the firmware ask (the UV-5R, GT-5R and UV-5G); the others are never orig.
///
/// It decides two things on those radios: which band-limit block the firmware
/// uses, and which VFO step list. Tim's UV-5R (BFB251) is orig, and its backups
/// show it: `limits_old` holds the radio's factory 136-174 / 400-479 in all 40,
/// while `limits_new` reads zeros in 39 of them.
pub(crate) fn is_orig(v: &Variant, image: &[u8]) -> bool {
    v.orig_by_firmware && image_is_orig(image)
}

/// The firmware half of [`is_orig`]: `BFB` followed by a version below 291.
fn image_is_orig(image: &[u8]) -> bool {
    let Some(tag) = image.get(0x1838..0x1846) else {
        return false;
    };
    let Some(at) = tag.windows(3).position(|w| w == b"BFB") else {
        return false;
    };
    std::str::from_utf8(tag.get(at + 3..at + 6).unwrap_or_default())
        .ok()
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|n| n < 291)
}

/// CHIRP's VFO step lists: `STEP_LIST` (6) on orig firmware, `STEP291_LIST` (8)
/// after. A schema whose step options are the other list's would write the
/// wrong step, so a step field is only written or read when they agree.
const STEP_KEYS: [&str; 2] = ["vfoa.step", "vfob.step"];
fn step_list_len(orig: bool) -> usize {
    if orig {
        6
    } else {
        8
    }
}

/// DTMF code character set used by CHIRP to map code digits to byte values.
const DTMF_CHARS: &[u8] = b"0123456789 *#ABCD";

/// The same map on `HN5RV01` firmware (CHIRP `_get_settings`: the Radioddity
/// UV-5G and UV-82X3 images carry it), where A-D come before * and #.
const DTMF_CHARS_HN5RV01: &[u8] = b"0123456789ABCD*#";

/// The digits alone: the part of a DTMF code both maps above agree on.
const DTMF_DIGITS: &[u8] = b"0123456789";

/// Which DTMF map this image's firmware uses — CHIRP's `uv5r.py` decides it
/// from the firmware message's first line (image 0x1838), so it is a property
/// of the radio, not of the model picked. The digits 0-9 are the same in both,
/// so the ANI code (digits only) is unaffected.
///
/// CHIRP's `baofeng_wp970i.py` never switches: it uses `DTMF_CHARS` on every
/// firmware, including `HN5RV011`, which its own UV-S9X3 and 5RX test images
/// carry. Two CHIRP drivers disagreeing on the same firmware is an encoding
/// nobody has settled, so on a WP970I-class model with that firmware only the
/// digits are used: a code is read or written only when every character is a
/// digit, and left exactly as read otherwise.
fn dtmf_chars(v: &Variant, image: &[u8]) -> &'static [u8] {
    let hn5rv01 = image.get(0x1838..0x1838 + 7) == Some(b"HN5RV01".as_slice());
    match (v.chirp, hn5rv01) {
        (Chirp::Uv5r, true) => DTMF_CHARS_HN5RV01,
        (Chirp::Wp970i, true) => DTMF_DIGITS,
        (_, false) => DTMF_CHARS,
    }
}

/// How one setting key is stored in the image.
enum Loc {
    /// Whole byte at `off`.
    Byte(usize),
    /// `width` bits at `shift` within the byte at `off` (others preserved).
    Bits(usize, u8, u8),
    /// VFO frequency: 8 single-digit bytes at `off` (big-endian), plus a band
    /// bit at `band` set from the frequency. Value is a MHz string.
    Freq { off: usize, band: (usize, u8) },
    /// VFO offset: 6 single-digit bytes at `off` (big-endian). MHz string.
    Offset(usize),
    /// Two big-endian BCD bytes at `off` (band limit, MHz). Integer value.
    Bbcd(usize),
    /// `width` bits at `shift` in the byte at `off`, where select option `i`
    /// stores `values[i]` (the BF-A58S class's VFO power: High 0, Low 2).
    Mapped(usize, u8, u8, &'static [u8]),
    /// DTMF code: `len` bytes at `off`, each a `DTMF_CHARS` index; pad 0xFF.
    Dtmf(usize, usize),
    /// ASCII text (power-on message): `len` bytes at `off`; pad 0xFF.
    Text(usize, usize),
}

// CHIRP `#seekto` values are IMAGE offsets (the image keeps the 8-byte ident
// prefix, so radio address 0x0000 sits at image 0x0008 — exactly like our
// channel struct at #seekto 0x0008). These are the struct seektos verbatim; do
// NOT add the +8 ident offset, it is already baked into the seekto.
const SETTINGS: usize = 0x0E28; // `settings` struct
const WMCH: usize = 0x0E7E; // `wmchannel`
const VFOA: usize = 0x0F10; // `vfoa`
const VFOB: usize = 0x0F30; // `vfob`
const ANI: usize = 0x0C88; // `ani`
const PTTID: usize = 0x0B08; // `pttid[0]`
const PONMSG: usize = 0x1828; // `poweron_msg`
const LIMITS: usize = 0x1908; // `limits_new`
const LIMITS_OLD: usize = 0x1910; // `limits_old`

/// Resolve a setting key to its storage location. Returns `None` for keys we
/// don't write (unknown / read-only), which are skipped.
#[cfg(test)]
fn loc(key: &str) -> Option<Loc> {
    loc_for(key, false)
}

/// [`loc`] on firmware that may be orig: the band limits move to `limits_old`
/// (`unknown1[2]`, then vhf `enable, lower[2], upper[2]` at +2, then 11 unknown
/// bytes, then uhf at +0x12).
fn loc_for(key: &str, orig: bool) -> Option<Loc> {
    if orig {
        let (vhf, uhf) = (LIMITS_OLD + 2, LIMITS_OLD + 0x12);
        match key {
            "limits.vhf.enable" => return Some(Loc::Byte(vhf)),
            "limits.vhf.lower" => return Some(Loc::Bbcd(vhf + 1)),
            "limits.vhf.upper" => return Some(Loc::Bbcd(vhf + 3)),
            "limits.uhf.enable" => return Some(Loc::Byte(uhf)),
            "limits.uhf.lower" => return Some(Loc::Bbcd(uhf + 1)),
            "limits.uhf.upper" => return Some(Loc::Bbcd(uhf + 3)),
            _ => {}
        }
    }
    // pttid/<n>.code — 15 DTMF codes, 16 bytes apart, 5-byte codes.
    if let Some(rest) = key.strip_prefix("pttid/") {
        if let Some(idx) = rest.strip_suffix(".code").and_then(|n| n.parse::<usize>().ok()) {
            if idx < 15 {
                return Some(Loc::Dtmf(PTTID + idx * 16, 5));
            }
        }
        return None;
    }

    Some(match key {
        // ---- settings struct (whole bytes) ----
        "squelch" => Loc::Byte(SETTINGS),
        "save" => Loc::Byte(SETTINGS + 0x03),
        "vox" => Loc::Byte(SETTINGS + 0x04),
        "abr" => Loc::Byte(SETTINGS + 0x06),
        "tdr" => Loc::Byte(SETTINGS + 0x07),
        "beep" => Loc::Byte(SETTINGS + 0x08),
        "timeout" => Loc::Byte(SETTINGS + 0x09),
        "voice" => Loc::Byte(SETTINGS + 0x0E),
        "dtmfst" => Loc::Byte(SETTINGS + 0x10),
        "screv" => Loc::Bits(SETTINGS + 0x12, 0, 2),
        // When to send the PTT ID (Off / BOT / EOT / Both). The WP970I class
        // offers it (`settings.pttid`); `uv5r.py` does not.
        "pttid" => Loc::Byte(SETTINGS + 0x13),
        "pttlt" => Loc::Byte(SETTINGS + 0x14),
        "mdfa" => Loc::Byte(SETTINGS + 0x15),
        "mdfb" => Loc::Byte(SETTINGS + 0x16),
        "bcl" => Loc::Byte(SETTINGS + 0x17),
        "autolk" => Loc::Byte(SETTINGS + 0x18),
        "wtled" => Loc::Byte(SETTINGS + 0x1D),
        "rxled" => Loc::Byte(SETTINGS + 0x1E),
        "txled" => Loc::Byte(SETTINGS + 0x1F),
        "almod" => Loc::Byte(SETTINGS + 0x20),
        "tdrab" => Loc::Byte(SETTINGS + 0x22),
        "ste" => Loc::Byte(SETTINGS + 0x23),
        "rpste" => Loc::Byte(SETTINGS + 0x24),
        "rptrl" => Loc::Byte(SETTINGS + 0x25),
        "roger" => Loc::Byte(SETTINGS + 0x27),
        // UV-82 family (CHIRP: `isinstance(self, BaofengUV82Radio)`): roger beep
        // on receive, Off / A / B.
        "rogerrx" => Loc::Byte(SETTINGS + 0x28),
        // One byte, three meanings by model, as CHIRP's own comment on the
        // struct says: the UV-6's dual-watch channel, the UV-82HP's tone-burst
        // frequency. Each model's schema gives it that model's options.
        "tdrch" => Loc::Byte(SETTINGS + 0x29),
        "workmode" => Loc::Byte(SETTINGS + 0x2C),
        "keylock" => Loc::Byte(SETTINGS + 0x2D),
        // ---- packed flag byte at settings+0x2A (image 0x0E5A) ----
        "displayab" => Loc::Bits(SETTINGS + 0x2A, 7, 1),
        "fmradio" => Loc::Bits(SETTINGS + 0x2A, 4, 1),
        "reset" => Loc::Bits(SETTINGS + 0x2A, 1, 1),
        "menu" => Loc::Bits(SETTINGS + 0x2A, 0, 1),
        // UV-6 only: alarm sound.
        "alarm" => Loc::Bits(SETTINGS + 0x2A, 3, 1),
        // ---- second flag byte at settings+0x2B: unknown9:6, singleptt:1,
        //      vfomrlock:1 (UV-82 family, UV-82HP) ----
        "singleptt" => Loc::Bits(SETTINGS + 0x2B, 1, 1),
        "vfomrlock" => Loc::Bits(SETTINGS + 0x2B, 0, 1),
        // ---- work-mode channels ----
        "wmchannel.mrcha" => Loc::Bits(WMCH, 0, 7),
        "wmchannel.mrchb" => Loc::Bits(WMCH + 1, 0, 7),
        // ---- VFO A / B ----
        "vfoa.freq" => Loc::Freq { off: VFOA, band: (VFOA + 0x12, 0) },
        "vfob.freq" => Loc::Freq { off: VFOB, band: (VFOB + 0x12, 0) },
        "vfoa.offset" => Loc::Offset(VFOA + 0x08),
        "vfob.offset" => Loc::Offset(VFOB + 0x08),
        "vfoa.sftd" => Loc::Bits(VFOA + 0x14, 4, 2),
        "vfob.sftd" => Loc::Bits(VFOB + 0x14, 4, 2),
        "vfoa.scode" => Loc::Bits(VFOA + 0x14, 0, 4),
        "vfob.scode" => Loc::Bits(VFOB + 0x14, 0, 4),
        "vfoa.step" => Loc::Bits(VFOA + 0x16, 4, 3),
        "vfob.step" => Loc::Bits(VFOB + 0x16, 4, 3),
        "vfoa.txpower" => Loc::Bits(VFOA + 0x17, 7, 1),
        "vfob.txpower" => Loc::Bits(VFOB + 0x17, 7, 1),
        // Tri-power models (CHIRP `_tri_power`): High / Mid / Low in the low two
        // bits of the same byte.
        "vfoa.txpower3" => Loc::Bits(VFOA + 0x17, 0, 2),
        "vfob.txpower3" => Loc::Bits(VFOB + 0x17, 0, 2),
        // The BF-A58S class (`baofeng_common` `_tri_band`): the same two bits,
        // High 0 and Low 2 (CHIRP `TXP_VALUES`).
        "vfoa.txpower_hilo" => Loc::Mapped(VFOA + 0x17, 0, 2, &[0x00, 0x02]),
        "vfob.txpower_hilo" => Loc::Mapped(VFOB + 0x17, 0, 2, &[0x00, 0x02]),
        "vfoa.widenarr" => Loc::Bits(VFOA + 0x17, 6, 1),
        "vfob.widenarr" => Loc::Bits(VFOB + 0x17, 6, 1),
        // ---- DTMF / ANI ----
        "ani.code" => Loc::Dtmf(ANI + 0x2A, 5),
        "ani.alarmcode" => Loc::Dtmf(ANI + 0x0A, 3),
        "ani.aniid" => Loc::Bits(ANI + 0x2F, 0, 2),
        "ani.dtmfon" => Loc::Byte(ANI + 0x32),
        "ani.dtmfoff" => Loc::Byte(ANI + 0x33),
        // ---- power-on message ----
        "poweron_msg.line1" => Loc::Text(PONMSG, 7),
        "poweron_msg.line2" => Loc::Text(PONMSG + 7, 7),
        // ---- band limits (new) ----
        "limits.vhf.enable" => Loc::Byte(LIMITS),
        "limits.vhf.lower" => Loc::Bbcd(LIMITS + 1),
        "limits.vhf.upper" => Loc::Bbcd(LIMITS + 3),
        "limits.uhf.enable" => Loc::Byte(LIMITS + 5),
        "limits.uhf.lower" => Loc::Bbcd(LIMITS + 6),
        "limits.uhf.upper" => Loc::Bbcd(LIMITS + 8),
        // The 220 band's limits on the BF-A58S class (`baofeng_wp970i.py`
        // `limits.vhf2`, the third `limit` struct after vhf and uhf).
        "limits.vhf2.lower" => Loc::Bbcd(LIMITS + 0x0B),
        "limits.vhf2.upper" => Loc::Bbcd(LIMITS + 0x0D),
        _ => return None,
    })
}

/// A select field's option labels, indexed by the schema, so a stored label
/// (e.g. "Purple") can be turned back into the byte value the radio expects.
struct SelectOptions(HashMap<String, Vec<String>>);

impl SelectOptions {
    fn from_schema(schema_json: &str) -> Result<Self, String> {
        let schema: Value = serde_json::from_str(schema_json)
            .map_err(|e| format!("invalid settings schema JSON: {e}"))?;
        let arr = schema
            .as_array()
            .ok_or("settings schema is not a JSON array")?;
        let mut map = HashMap::new();
        for field in arr {
            let key = field.get("key").and_then(Value::as_str);
            let opts = field.get("options").and_then(Value::as_array);
            if let (Some(key), Some(opts)) = (key, opts) {
                let labels = opts
                    .iter()
                    .filter_map(|o| o.as_str().map(str::to_string))
                    .collect();
                map.insert(key.to_string(), labels);
            }
        }
        Ok(Self(map))
    }

    fn index_of(&self, key: &str, label: &str) -> Option<i64> {
        self.0
            .get(key)
            .and_then(|opts| opts.iter().position(|o| o == label))
            .map(|i| i as i64)
    }
}

/// Encode the profile's `non_channel_settings` into `image`. Returns the number
/// of fields applied (skipping unknown keys and empty free-text fields, which
/// leave the round-tripped bytes untouched). Never panics: out-of-range offsets
/// and unresolvable values are skipped so a partial/odd profile can't corrupt
/// the write.
#[cfg(test)]
pub fn apply_profile_settings(
    image: &mut [u8],
    schema_json: &str,
    settings_json: &str,
) -> Result<usize, String> {
    apply_profile_settings_for(&super::UV5R, image, schema_json, settings_json)
}

/// [`apply_profile_settings`] for a family member, on this image's firmware.
pub fn apply_profile_settings_for(
    v: &Variant,
    image: &mut [u8],
    schema_json: &str,
    settings_json: &str,
) -> Result<usize, String> {
    let orig = is_orig(v, image);
    let options = SelectOptions::from_schema(schema_json)?;
    let settings: Value = serde_json::from_str(settings_json)
        .map_err(|e| format!("invalid profile settings JSON: {e}"))?;
    let obj = settings
        .as_object()
        .ok_or("profile settings is not a JSON object")?;

    let dtmf = dtmf_chars(v, image);
    let mut applied = 0usize;
    for (key, value) in obj {
        if STEP_KEYS.contains(&key.as_str())
            && options.0.get(key.as_str()).is_some_and(|o| o.len() != step_list_len(orig))
        {
            continue; // this firmware's step list is not the schema's
        }
        let Some(loc) = loc_for(key, orig) else { continue };
        if apply_one(image, key, &loc, value, &options, dtmf) {
            applied += 1;
        }
    }
    Ok(applied)
}

/// Apply one setting; returns true if a byte was written.
fn apply_one(
    image: &mut [u8],
    key: &str,
    loc: &Loc,
    value: &Value,
    options: &SelectOptions,
    dtmf: &[u8],
) -> bool {
    match loc {
        Loc::Byte(off) => match resolve_int(key, value, options) {
            Some(n) => put(image, *off, n as u8),
            None => false,
        },
        Loc::Bits(off, shift, width) => match resolve_int(key, value, options) {
            Some(n) => put_bits(image, *off, *shift, *width, n as u8),
            None => false,
        },
        Loc::Bbcd(off) => match resolve_int(key, value, options) {
            Some(n) => put_bbcd2(image, *off, n.max(0) as u32),
            None => false,
        },
        Loc::Mapped(off, shift, width, values) => {
            match resolve_int(key, value, options).and_then(|i| values.get(i as usize)) {
                Some(&n) => put_bits(image, *off, *shift, *width, n),
                None => false,
            }
        }
        Loc::Freq { off, band } => match value.as_str().map(str::trim) {
            Some(s) if !s.is_empty() => put_freq(image, *off, *band, s),
            _ => false, // blank VFO frequency: leave as read
        },
        Loc::Offset(off) => match value.as_str().map(str::trim) {
            Some(s) if !s.is_empty() => put_offset(image, *off, s),
            _ => false,
        },
        Loc::Dtmf(off, len) => match value.as_str() {
            // Blank is "not set", not "clear the code": the form saves an
            // untouched field as "", and a code the digits-only map hides
            // shows blank (see `read_value`), so writing it would wipe it.
            Some(s) if s.trim().is_empty() => false,
            // On the digits-only map (see `dtmf_chars`) a code with anything
            // else in it is left as read rather than written with gaps.
            Some(s) if dtmf == DTMF_DIGITS && !s.bytes().all(|c| dtmf.contains(&c)) => false,
            Some(s) => put_dtmf(image, *off, *len, s, dtmf),
            None => false,
        },
        Loc::Text(off, len) => match value.as_str() {
            Some(s) => put_text(image, *off, *len, s),
            None => false,
        },
    }
}

/// Resolve a JSON value to an integer byte value: booleans → 0/1, numbers as-is,
/// strings via the select-option index.
fn resolve_int(key: &str, value: &Value, options: &SelectOptions) -> Option<i64> {
    match value {
        Value::Bool(b) => Some(*b as i64),
        Value::Number(n) => n.as_i64(),
        Value::String(s) => options.index_of(key, s),
        _ => None,
    }
}

fn put(image: &mut [u8], off: usize, v: u8) -> bool {
    if off < image.len() {
        image[off] = v;
        true
    } else {
        false
    }
}

fn put_bits(image: &mut [u8], off: usize, shift: u8, width: u8, v: u8) -> bool {
    if off >= image.len() {
        return false;
    }
    let mask = ((1u16 << width) - 1) as u8;
    let cur = image[off];
    image[off] = (cur & !(mask << shift)) | ((v & mask) << shift);
    true
}

/// Two big-endian BCD bytes (4 decimal digits) for a band limit in MHz.
fn put_bbcd2(image: &mut [u8], off: usize, mhz: u32) -> bool {
    if off + 1 >= image.len() {
        return false;
    }
    let d3 = (mhz / 1000 % 10) as u8;
    let d2 = (mhz / 100 % 10) as u8;
    let d1 = (mhz / 10 % 10) as u8;
    let d0 = (mhz % 10) as u8;
    image[off] = (d3 << 4) | d2;
    image[off + 1] = (d1 << 4) | d0;
    true
}

/// VFO frequency: 8 single-decimal-digit bytes (big-endian), value = Hz/10.
fn put_freq(image: &mut [u8], off: usize, band: (usize, u8), mhz_str: &str) -> bool {
    let Ok(mhz) = mhz_str.parse::<f64>() else {
        return false;
    };
    let hz = (mhz * 1_000_000.0).round() as u64;
    let mut value = hz / 10;
    if off + 8 > image.len() {
        return false;
    }
    for i in (0..8).rev() {
        image[off + i] = (value % 10) as u8;
        value /= 10;
    }
    // band bit: set for >= 400 MHz (UHF), like CHIRP's apply_freq.
    put_bits(image, band.0, band.1, 1, (hz >= 400_000_000) as u8);
    true
}

/// VFO offset: 6 single-decimal-digit bytes (big-endian), value = Hz/1000.
fn put_offset(image: &mut [u8], off: usize, mhz_str: &str) -> bool {
    let Ok(mhz) = mhz_str.parse::<f64>() else {
        return false;
    };
    let mut value = (mhz * 1_000.0).round() as u64; // MHz -> kHz units
    if off + 6 > image.len() {
        return false;
    }
    for i in (0..6).rev() {
        image[off + i] = (value % 10) as u8;
        value /= 10;
    }
    true
}

/// DTMF code: each char mapped to its `DTMF_CHARS` index; unused cells 0xFF.
fn put_dtmf(image: &mut [u8], off: usize, len: usize, code: &str, dtmf: &[u8]) -> bool {
    if off + len > image.len() {
        return false;
    }
    let chars: Vec<u8> = code.bytes().collect();
    for i in 0..len {
        image[off + i] = match chars.get(i) {
            Some(&c) => dtmf
                .iter()
                .position(|&d| d == c)
                .map(|p| p as u8)
                .unwrap_or(0xFF),
            None => 0xFF,
        };
    }
    true
}

/// ASCII text (power-on message): chars then SPACE padding. The radio renders
/// the power-on banner byte-for-byte and shows 0xFF as solid blocks, so unused
/// cells must be spaces (0x20) — which is how the radio pads this field itself.
fn put_text(image: &mut [u8], off: usize, len: usize, text: &str) -> bool {
    if off + len > image.len() {
        return false;
    }
    let bytes: Vec<u8> = text.bytes().collect();
    for i in 0..len {
        image[off + i] = match bytes.get(i) {
            Some(&c) if c.is_ascii() => c,
            _ => 0x20,
        };
    }
    true
}

// ============================================================
// Decode: radio image -> profile settings (inverse of the encoder)
// ============================================================

struct FieldDef {
    ftype: String,
    options: Vec<String>,
}

/// Parse the schema into ordered (key, def) pairs so decode produces a settings
/// object covering exactly the model's editable fields, in schema order.
fn parse_fields(schema_json: &str) -> Result<Vec<(String, FieldDef)>, String> {
    let schema: Value = serde_json::from_str(schema_json)
        .map_err(|e| format!("invalid settings schema JSON: {e}"))?;
    let arr = schema.as_array().ok_or("settings schema is not a JSON array")?;
    let mut out = Vec::with_capacity(arr.len());
    for field in arr {
        let Some(key) = field.get("key").and_then(Value::as_str) else {
            continue;
        };
        let ftype = field
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("text")
            .to_string();
        let options = field
            .get("options")
            .and_then(Value::as_array)
            .map(|opts| {
                opts.iter()
                    .filter_map(|o| o.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        out.push((key.to_string(), FieldDef { ftype, options }));
    }
    Ok(out)
}

/// Decode the model's settings out of a downloaded image into a JSON object
/// keyed by CHIRP setting names, with values shaped like the profile form
/// (booleans, numbers, select labels, text). The inverse of
/// [`apply_profile_settings`]; reads only fields the schema declares and we know
/// how to locate.
#[cfg(test)]
pub fn decode_settings_from_image(image: &[u8], schema_json: &str) -> Result<Value, String> {
    decode_settings_from_image_for(&super::UV5R, image, schema_json)
}

/// [`decode_settings_from_image`] for a family member, on this image's firmware.
pub fn decode_settings_from_image_for(v: &Variant, image: &[u8], schema_json: &str) -> Result<Value, String> {
    let orig = is_orig(v, image);
    let fields = parse_fields(schema_json)?;
    let dtmf = dtmf_chars(v, image);
    let mut map = serde_json::Map::new();
    for (key, def) in fields {
        if STEP_KEYS.contains(&key.as_str()) && def.options.len() != step_list_len(orig) {
            continue;
        }
        let Some(loc) = loc_for(&key, orig) else { continue };
        if let Some(v) = read_value(image, &loc, &def, dtmf) {
            map.insert(key, v);
        }
    }
    Ok(Value::Object(map))
}

/// Read one setting's value from the image, formatted per the field type.
fn read_value(image: &[u8], loc: &Loc, def: &FieldDef, dtmf: &[u8]) -> Option<Value> {
    let numeric = |n: i64| -> Option<Value> {
        match def.ftype.as_str() {
            "boolean" => Some(Value::Bool(n != 0)),
            "select" => def
                .options
                .get(n as usize)
                .map(|label| Value::String(label.clone())),
            _ => Some(Value::Number(n.into())), // integer (and any numeric fallback)
        }
    };
    match loc {
        Loc::Byte(off) => image.get(*off).and_then(|&b| numeric(b as i64)),
        Loc::Bits(off, shift, width) => {
            let b = *image.get(*off)?;
            let mask = ((1u16 << width) - 1) as u8;
            numeric(((b >> shift) & mask) as i64)
        }
        Loc::Bbcd(off) => {
            let hi = *image.get(*off)?;
            let lo = *image.get(*off + 1)?;
            let n = (hi >> 4) as i64 * 1000
                + (hi & 0x0F) as i64 * 100
                + (lo >> 4) as i64 * 10
                + (lo & 0x0F) as i64;
            // The only Bbcd fields are the four band TX limits, and 0 MHz is
            // not a limit — it is a `limits_new` block the radio has never
            // filled in. Eighteen of the nineteen UV-5R backups this app has
            // taken read 00 00 00 00 00 across the whole block (the one that
            // does not reads 136/174/400/520), so the empty state is the normal
            // one for this radio.
            //
            // Decoding that as the NUMBER 0 put a 0 in the profile, which the
            // form then showed as a real setting and the encoder wrote back as
            // BCD 0000 on the next settings write — the app pushing a limit of
            // 000 MHz onto a radio whose block was simply unset. Unset decodes
            // as unset: the form leaves it blank and the writer skips it.
            //
            // ★ Hardware-proven on Tim's UV-5R, 2026-08-21. Read from the radio
            // the four fields came back blank, saved blank, and the program that
            // followed changed exactly five bytes of the image — four of them the
            // power-on message it was meant to change. Image 0x1908 read
            // 00 00 00 00 00 both before and after, so nothing was pushed at a
            // block the radio has never filled in.
            if n == 0 {
                return Some(Value::String(String::new()));
            }
            numeric(n)
        }
        Loc::Mapped(off, shift, width, values) => {
            let b = *image.get(*off)?;
            let mask = ((1u16 << width) - 1) as u8;
            let stored = (b >> shift) & mask;
            // A value outside the map is shown as nothing, not guessed.
            let i = values.iter().position(|&x| x == stored)?;
            numeric(i as i64)
        }
        Loc::Freq { off, .. } => Some(Value::String(read_digits_mhz(image, *off, 8, 10))),
        Loc::Offset(off) => Some(Value::String(read_digits_mhz(image, *off, 6, 1000))),
        Loc::Dtmf(off, len) => {
            // On the digits-only map, a stored code holding anything but digits
            // is not shown: dropping the characters it cannot name and writing
            // the rest back would change the code.
            let end = (*off + *len).min(image.len());
            let cells = image.get(*off..end)?;
            if dtmf == DTMF_DIGITS && cells.iter().any(|&b| b < 0x1F && b as usize >= dtmf.len()) {
                return None;
            }
            Some(Value::String(read_dtmf(image, *off, *len, dtmf)))
        }
        Loc::Text(off, len) => Some(Value::String(read_text(image, *off, *len))),
    }
}

/// Decode `count` single-digit bytes (big-endian) into a MHz string. `div` is
/// the Hz-per-unit divisor used at encode time (10 for freq, 1000 for offset).
/// Returns "" if the field is blank (any non-decimal byte, e.g. 0xFF).
fn read_digits_mhz(image: &[u8], off: usize, count: usize, hz_per_unit: u64) -> String {
    if off + count > image.len() {
        return String::new();
    }
    let mut value: u64 = 0;
    for i in 0..count {
        let d = image[off + i];
        if d > 9 {
            return String::new(); // unprogrammed / blank
        }
        value = value * 10 + d as u64;
    }
    if value == 0 {
        return String::new();
    }
    let mhz = (value * hz_per_unit) as f64 / 1_000_000.0;
    // Trim trailing zeros while keeping the value readable (e.g. "146.52").
    let s = format!("{mhz:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

fn read_dtmf(image: &[u8], off: usize, len: usize, dtmf: &[u8]) -> String {
    let end = (off + len).min(image.len());
    image[off..end]
        .iter()
        .filter(|&&b| b < 0x1F)
        .filter_map(|&b| dtmf.get(b as usize).map(|&c| c as char))
        .collect()
}

fn read_text(image: &[u8], off: usize, len: usize) -> String {
    let end = (off + len).min(image.len());
    let mut s = String::new();
    for &b in &image[off..end] {
        if (0x20..=0x7E).contains(&b) {
            s.push(b as char);
        } else {
            break; // 0xFF / 0x00 terminates the message
        }
    }
    s.trim_end().to_string()
}

#[cfg(test)]
mod narrow_tests {
    use super::*;

    /// One changed settings byte goes out as one 16-byte block — never the
    /// channel block that shares its range.
    #[test]
    fn a_settings_write_sends_only_the_blocks_that_changed() {
        let before = vec![0u8; 0x1808 + 0x140];
        let mut after = before.clone();
        after[super::super::main_offset(0x0E28) + 3] = 1; // in the settings struct
        let runs = changed_runs(&before, &after, SETTINGS_MAIN_RANGES, super::super::main_offset);
        assert_eq!(runs, [(0x0E20, 0x0E30)]);
        after[super::super::main_offset(0x0E30)] = 1; // the next block: one run
        let runs = changed_runs(&before, &after, SETTINGS_MAIN_RANGES, super::super::main_offset);
        assert_eq!(runs, [(0x0E20, 0x0E40)]);
        assert!(changed_runs(&before, &before, SETTINGS_MAIN_RANGES, super::super::main_offset).is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCHEMA: &str = r#"[
        {"key":"squelch","type":"integer","min":0,"max":9},
        {"key":"wtled","type":"select","options":["Off","Blue","Orange","Purple"]},
        {"key":"screv","type":"select","options":["TO","CO","SE"]},
        {"key":"beep","type":"boolean"},
        {"key":"limits.vhf.lower","type":"integer"},
        {"key":"vfoa.scode","type":"select","options":["1","2","3"]}
    ]"#;

    fn blank() -> Vec<u8> {
        // Large enough to cover all aux offsets (limits end ~0x1912).
        vec![0u8; 0x1A00]
    }

    /// An unfilled `limits_new` block is unset, not a band limit of 0 MHz.
    ///
    /// The real backups say this is the normal state of the radio: 18 of the 19
    /// UV-5R images this app has taken read the whole block as zeros. Decoding
    /// that as the number 0 put a 0 in the profile, the form showed it as a
    /// setting, and the next settings write pushed BCD 0000 back at the radio.
    #[test]
    fn an_unfilled_band_limit_decodes_as_unset_and_is_never_written_back() {
        let schema = r#"[
            {"key":"limits.vhf.lower","type":"integer","min":1,"max":1000},
            {"key":"limits.vhf.upper","type":"integer","min":1,"max":1000}
        ]"#;

        // All zeros — what the radio actually reads back.
        let img = blank();
        let decoded = decode_settings_from_image(&img, schema).unwrap();
        assert_eq!(decoded["limits.vhf.lower"], Value::String(String::new()));
        assert_eq!(decoded["limits.vhf.upper"], Value::String(String::new()));

        // A filled block still decodes as the number it is — the bytes from the
        // one backup that had them: 01 36 / 01 74 = 136 / 174 MHz.
        let mut filled = blank();
        filled[LIMITS + 1] = 0x01;
        filled[LIMITS + 2] = 0x36;
        filled[LIMITS + 3] = 0x01;
        filled[LIMITS + 4] = 0x74;
        let decoded = decode_settings_from_image(&filled, schema).unwrap();
        assert_eq!(decoded["limits.vhf.lower"], Value::from(136));
        assert_eq!(decoded["limits.vhf.upper"], Value::from(174));

        // And an unset value written back moves nothing: the encoder skips a
        // value it cannot resolve to a number, so a profile read off a radio
        // with no limits does not push 000 MHz onto the next one.
        let mut round = filled.clone();
        let applied = apply_profile_settings(
            &mut round,
            schema,
            &serde_json::to_string(&decode_settings_from_image(&blank(), schema).unwrap()).unwrap(),
        )
        .unwrap();
        assert_eq!(applied, 0, "an unset limit is not a field to write");
        assert_eq!(round, filled, "no byte moved");
    }

    #[test]
    fn settings_land_at_absolute_chirp_offsets() {
        // Anchor against CHIRP's #seekto IMAGE offsets so the +8 ident prefix is
        // never re-added by mistake. squelch is the first byte of the settings
        // struct (#seekto 0x0E28); the menu bit is in the flag byte at 0x0E52.
        assert_eq!(SETTINGS, 0x0E28);
        let mut img = blank();
        let schema = r#"[{"key":"squelch","type":"integer"},{"key":"menu","type":"boolean"}]"#;
        apply_profile_settings(&mut img, schema, r#"{"squelch":5,"menu":true}"#).unwrap();
        assert_eq!(img[0x0E28], 5); // squelch at the struct base, not 0x0E30
        assert_eq!(img[0x0E52] & 0x01, 0x01); // menu bit at the real flag byte
    }

    #[test]
    fn integer_select_bool_encode_to_expected_bytes() {
        let mut img = blank();
        let settings = r#"{"squelch":5,"wtled":"Purple","beep":true,"vfoa.scode":"2"}"#;
        let n = apply_profile_settings(&mut img, SCHEMA, settings).unwrap();
        assert_eq!(n, 4);
        assert_eq!(img[SETTINGS], 5); // squelch
        assert_eq!(img[SETTINGS + 0x1D], 3); // wtled "Purple" -> index 3
        assert_eq!(img[SETTINGS + 0x08], 1); // beep true -> 1
        assert_eq!(img[VFOA + 0x14] & 0x0F, 1); // scode "2" -> index 1 in low nibble
    }

    #[test]
    fn bitfields_preserve_neighbor_bits() {
        let mut img = blank();
        // Pre-set the flag byte to all 1s; setting menu=false (bit0) and
        // fmradio=true (bit4) must leave the other bits untouched.
        img[SETTINGS + 0x2A] = 0xFF;
        let schema = r#"[{"key":"menu","type":"boolean"},{"key":"fmradio","type":"boolean"}]"#;
        apply_profile_settings(&mut img, schema, r#"{"menu":false,"fmradio":true}"#).unwrap();
        assert_eq!(img[SETTINGS + 0x2A] & 0x01, 0x00); // menu bit cleared
        assert_eq!(img[SETTINGS + 0x2A] & 0x10, 0x10); // fmradio bit set
        assert_eq!(img[SETTINGS + 0x2A] & 0xEE, 0xEE); // neighbors preserved
    }

    #[test]
    fn screv_writes_low_two_bits_only() {
        let mut img = blank();
        img[SETTINGS + 0x12] = 0xFC; // upper 6 bits set
        apply_profile_settings(&mut img, SCHEMA, r#"{"screv":"SE"}"#).unwrap();
        // "SE" -> index 2 in low 2 bits; upper 6 preserved.
        assert_eq!(img[SETTINGS + 0x12], 0xFE);
    }

    #[test]
    fn band_limit_encodes_big_endian_bcd() {
        let mut img = blank();
        apply_profile_settings(&mut img, SCHEMA, r#"{"limits.vhf.lower":136}"#).unwrap();
        assert_eq!(img[LIMITS + 1], 0x01);
        assert_eq!(img[LIMITS + 2], 0x36);
    }

    #[test]
    fn poweron_message_writes_chars_and_pads() {
        let mut img = blank();
        let schema = r#"[{"key":"poweron_msg.line1","type":"text"}]"#;
        apply_profile_settings(&mut img, schema, r#"{"poweron_msg.line1":"WW8L"}"#).unwrap();
        assert_eq!(&img[PONMSG..PONMSG + 4], b"WW8L");
        // Unused cells are spaces (the radio shows 0xFF as black blocks).
        assert_eq!(&img[PONMSG + 4..PONMSG + 7], b"   ");
    }

    #[test]
    fn unknown_keys_and_blank_freq_are_skipped() {
        let mut img = blank();
        let schema = r#"[{"key":"vfoa.freq","type":"text"}]"#;
        let n = apply_profile_settings(
            &mut img,
            schema,
            r#"{"vfoa.freq":"","not_a_real_key":7}"#,
        )
        .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn encode_then_decode_round_trips() {
        let schema = r#"[
            {"key":"squelch","type":"integer","min":0,"max":9},
            {"key":"wtled","type":"select","options":["Off","Blue","Orange","Purple"]},
            {"key":"beep","type":"boolean"},
            {"key":"screv","type":"select","options":["TO","CO","SE"]},
            {"key":"limits.vhf.lower","type":"integer"},
            {"key":"poweron_msg.line1","type":"text"},
            {"key":"vfoa.freq","type":"text"}
        ]"#;
        let original = r#"{"squelch":4,"wtled":"Orange","beep":false,"screv":"SE","limits.vhf.lower":144,"poweron_msg.line1":"HELLO","vfoa.freq":"446"}"#;
        let mut img = blank();
        // Start the screv byte non-zero to prove only the low 2 bits round-trip.
        img[SETTINGS + 0x12] = 0xA0;
        apply_profile_settings(&mut img, schema, original).unwrap();
        let decoded = decode_settings_from_image(&img, schema).unwrap();

        assert_eq!(decoded["squelch"], serde_json::json!(4));
        assert_eq!(decoded["wtled"], serde_json::json!("Orange"));
        assert_eq!(decoded["beep"], serde_json::json!(false));
        assert_eq!(decoded["screv"], serde_json::json!("SE"));
        assert_eq!(decoded["limits.vhf.lower"], serde_json::json!(144));
        assert_eq!(decoded["poweron_msg.line1"], serde_json::json!("HELLO"));
        assert_eq!(decoded["vfoa.freq"], serde_json::json!("446"));
    }

    #[test]
    fn vfo_frequency_encodes_digits_and_band_bit() {
        let mut img = blank();
        let schema = r#"[{"key":"vfoa.freq","type":"text"}]"#;
        apply_profile_settings(&mut img, schema, r#"{"vfoa.freq":"446.000"}"#).unwrap();
        // Hz/10 = 44600000 -> digits 4 4 6 0 0 0 0 0
        assert_eq!(&img[VFOA..VFOA + 8], &[4, 4, 6, 0, 0, 0, 0, 0]);
        assert_eq!(img[VFOA + 0x12] & 0x01, 1); // 446 MHz >= 400 -> band bit set
    }

    /// The WP970I class sets the band bit too, although CHIRP's
    /// `baofeng_wp970i` leaves it as read. Its radio-authored images (BF-A58S,
    /// 5RX, UV-S9X3, UV-9G) store VFO B on UHF with band 1, and the vendor
    /// WP970I / GT-3WP CPS writes 1 with UHF -- and refuses a UHF frequency
    /// while the band says VHF.
    #[test]
    fn wp970i_class_vfo_frequency_sets_the_band_bit() {
        let schema = r#"[{"key":"vfob.freq","type":"text"}]"#;
        let mut img = blank();
        apply_profile_settings_for(&crate::radios::baofeng_uv9r::BAOFENG_UV9R, &mut img, schema, r#"{"vfob.freq":"446.125"}"#)
            .unwrap();
        assert_eq!(img[VFOB + 0x12] & 0x01, 1);
        apply_profile_settings_for(&crate::radios::baofeng_uv9r::BAOFENG_UV9R, &mut img, schema, r#"{"vfob.freq":"146.520"}"#)
            .unwrap();
        assert_eq!(img[VFOB + 0x12] & 0x01, 0);
    }

    /// The two-level WP970I models' VFO power is bit 7 of VFO+0x17, where
    /// Baofeng's GT-3WP programmer wrote LOW (0x41 -> 0xC1 on each VFO), not
    /// CHIRP's `txpower3` bits 0-1. Their generated schema must name it.
    #[test]
    fn two_level_wp970i_vfo_power_is_bit_7() {
        let uv9r = &crate::radios::baofeng_uv9r::BAOFENG_UV9R;
        let schema = crate::seed::UV9R_SETTINGS_SCHEMA;
        assert!(!schema.contains("txpower3"));
        let mut img = blank();
        img[VFOA + 0x17] = 0x41;
        img[VFOB + 0x17] = 0x41;
        apply_profile_settings_for(uv9r, &mut img, schema, r#"{"vfoa.txpower":"Low","vfob.txpower":"Low"}"#)
            .unwrap();
        assert_eq!(img[VFOA + 0x17], 0xC1);
        assert_eq!(img[VFOB + 0x17], 0xC1);
    }

    /// Every key in every family schema is one the encoder can locate, and
    /// every select's options fit the bits it is stored in. A key `loc()` does
    /// not know is a form field that silently does nothing; an option list
    /// longer than its field writes the wrong value into the neighbouring bits.
    #[test]
    fn family_schemas_only_name_keys_the_encoder_knows() {
        // Every family member, by its seed row: a model added to the family
        // list is checked here without this test being edited.
        let rows = crate::seed::model_capability_rows();
        let schemas: Vec<(&str, &str)> = super::super::family()
            .iter()
            .map(|v| {
                let row = rows.iter().find(|(n, _, _)| *n == v.display_name);
                (v.short, row.unwrap_or_else(|| panic!("{} is not seeded", v.display_name)).2)
            })
            .collect();
        for (name, schema) in schemas {
            let fields: Value = serde_json::from_str(schema).unwrap();
            for f in fields.as_array().unwrap() {
                if f["type"] == "section" {
                    continue;
                }
                let key = f["key"].as_str().unwrap();
                let loc = loc(key).unwrap_or_else(|| panic!("{name}: {key} has no location"));
                if let Some(opts) = f["options"].as_array() {
                    let room = match loc {
                        Loc::Bits(_, _, width) => 1usize << width,
                        Loc::Byte(_) => 256,
                        Loc::Mapped(_, _, _, values) => values.len(),
                        _ => panic!("{name}: {key} is a select on a non-integer field"),
                    };
                    assert!(opts.len() <= room, "{name}: {key} has {} options in {room}", opts.len());
                }
            }
        }
    }

    /// The UV-82HP's VFO power is the low two bits of the byte whose top bit
    /// is the two-level radios' power; the other bits stay as read.
    #[test]
    fn vfo_tri_power_writes_the_low_two_bits() {
        let mut img = blank();
        img[VFOA + 0x17] = 0xFC;
        let schema = crate::seed::UV82HP_SETTINGS_SCHEMA;
        apply_profile_settings(&mut img, schema, r#"{"vfoa.txpower3":"Low"}"#).unwrap();
        assert_eq!(img[VFOA + 0x17], 0xFE);
        let back = decode_settings_from_image(&img, schema).unwrap();
        assert_eq!(back["vfoa.txpower3"], "Low");
    }

    /// The flag byte after the menu bits: single PTT is bit 1, VFO/MR lock bit
    /// 0 (CHIRP `unknown9:6, singleptt:1, vfomrlock:1`).
    #[test]
    fn uv82_flags_land_in_the_second_flag_byte() {
        let mut img = blank();
        let schema = crate::seed::UV82_SETTINGS_SCHEMA;
        apply_profile_settings(&mut img, schema, r#"{"singleptt":true,"rogerrx":"B"}"#).unwrap();
        assert_eq!(img[SETTINGS + 0x2B], 0x02);
        assert_eq!(img[SETTINGS + 0x28], 2);
        apply_profile_settings(&mut img, schema, r#"{"vfomrlock":true}"#).unwrap();
        assert_eq!(img[SETTINGS + 0x2B], 0x03);
    }

    /// `HN5RV01` firmware uses another DTMF map, A-D before * and # (CHIRP
    /// `_get_settings`). CHIRP's own UV-5G image carries that firmware.
    #[test]
    fn hn5rv01_firmware_uses_its_own_dtmf_map() {
        let schema = r#"[{"key":"pttid/0.code","type":"text"}]"#;
        let mut img = blank();
        apply_profile_settings(&mut img, schema, r#"{"pttid/0.code":"1A*"}"#).unwrap();
        assert_eq!(&img[PTTID..PTTID + 3], &[1, 13, 11]);
        let mut hn = blank();
        hn[0x1838..0x1838 + 7].copy_from_slice(b"HN5RV01");
        apply_profile_settings(&mut hn, schema, r#"{"pttid/0.code":"1A*"}"#).unwrap();
        assert_eq!(&hn[PTTID..PTTID + 3], &[1, 10, 14]);
        assert_eq!(decode_settings_from_image(&hn, schema).unwrap()["pttid/0.code"], "1A*");
    }

    /// A blank DTMF field is "not set": the code stays as read. On a WP970I
    /// model with HN5RV01 firmware a code holding A-D, * or # is not shown, so
    /// the form saves it as "", and writing that would wipe the radio's code.
    #[test]
    fn a_blank_dtmf_field_leaves_the_code_as_read() {
        let schema = r#"[{"key":"pttid/0.code","type":"text"}]"#;
        let s9 = &crate::radios::baofeng_uvs9x3::BAOFENG_UVS9X3;
        let mut hn = blank();
        hn[0x1838..0x1838 + 7].copy_from_slice(b"HN5RV01");
        hn[PTTID..PTTID + 5].copy_from_slice(&[1, 2, 10, 0xFF, 0xFF]);
        let shown = decode_settings_from_image_for(s9, &hn, schema).unwrap();
        assert!(shown.get("pttid/0.code").is_none());
        for blank_value in [r#"{"pttid/0.code":""}"#, r#"{"pttid/0.code":"  "}"#] {
            assert_eq!(apply_profile_settings_for(s9, &mut hn, schema, blank_value).unwrap(), 0);
            assert_eq!(&hn[PTTID..PTTID + 5], &[1, 2, 10, 0xFF, 0xFF]);
        }
        // The UV-5R too: blank never clears a code.
        let mut img = blank();
        img[PTTID..PTTID + 3].copy_from_slice(&[1, 2, 3]);
        apply_profile_settings(&mut img, schema, r#"{"pttid/0.code":""}"#).unwrap();
        assert_eq!(&img[PTTID..PTTID + 3], &[1, 2, 3]);
    }
    /// An image whose firmware string says BFB251, as Tim's UV-5R's does, with
    /// that radio's own `limits_old` bytes (identical in all 40 of its backups:
    /// VHF on, 136-174; UHF on, 400-479) and the `limits_new` zeros 39 of them
    /// carry.
    fn bfb251() -> Vec<u8> {
        let mut img = vec![0u8; 0x1948];
        img[0x1838..0x1846].copy_from_slice(b"  Ver  BFB251 ");
        img[0x1910..0x1928].copy_from_slice(&[
            0x00, 0x00, 0x01, 0x01, 0x36, 0x01, 0x74, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x04, 0x00, 0x04, 0x79, 0x00,
        ]);
        img
    }

    const LIMITS_SCHEMA: &str = r#"[
        {"key":"limits.vhf.enable","type":"boolean"},
        {"key":"limits.vhf.lower","type":"integer","min":1,"max":1000},
        {"key":"limits.vhf.upper","type":"integer","min":1,"max":1000},
        {"key":"limits.uhf.enable","type":"boolean"},
        {"key":"limits.uhf.lower","type":"integer","min":1,"max":1000},
        {"key":"limits.uhf.upper","type":"integer","min":1,"max":1000}
    ]"#;

    /// CHIRP's `_is_orig()`: BFB below 291, and only on models whose class
    /// leaves it to the firmware.
    #[test]
    fn orig_is_bfb_below_291_on_models_that_ask_the_firmware() {
        let uv5r = &super::super::UV5R;
        let uv82 = &crate::radios::baofeng_uv82::BAOFENG_UV82;
        assert!(is_orig(uv5r, &bfb251()));
        assert!(!is_orig(uv82, &bfb251()), "CHIRP pins the UV-82 to not-orig");
        let mut img = bfb251();
        img[0x1838..0x1846].copy_from_slice(b"  Ver  BFB297 ");
        assert!(!is_orig(uv5r, &img));
        img[0x1838..0x1846].copy_from_slice(b"HN5RV011\xff\xff\xff\xff\xff\xff");
        assert!(!is_orig(uv5r, &img));
        assert!(!is_orig(uv5r, &[0u8; 0x1808]), "no aux, no firmware string");
        assert_eq!(aux_ranges(uv5r, &bfb251()), ORIG_AUX_RANGES);
        assert_eq!(aux_ranges(uv5r, &img), SETTINGS_AUX_RANGES);
    }

    /// On BFB251 the band limits are `limits_old`: the radio's own factory
    /// 136-174 / 400-479 read back, and an edit lands there, inside the aux
    /// range that a settings write sends.
    #[test]
    fn orig_firmware_band_limits_are_the_old_block() {
        let uv5r = &super::super::UV5R;
        let img = bfb251();
        let got = decode_settings_from_image_for(uv5r, &img, LIMITS_SCHEMA).unwrap();
        assert_eq!(got["limits.vhf.enable"], true);
        assert_eq!(got["limits.vhf.lower"], 136);
        assert_eq!(got["limits.vhf.upper"], 174);
        assert_eq!(got["limits.uhf.enable"], true);
        assert_eq!(got["limits.uhf.lower"], 400);
        assert_eq!(got["limits.uhf.upper"], 479);

        // Writing what was read changes nothing.
        let mut same = img.clone();
        apply_profile_settings_for(uv5r, &mut same, LIMITS_SCHEMA, &got.to_string()).unwrap();
        assert_eq!(same, img);

        // An edit lands in limits_old, and limits_new is untouched.
        let mut edited = img.clone();
        apply_profile_settings_for(uv5r, &mut edited, LIMITS_SCHEMA, r#"{"limits.uhf.upper":450}"#).unwrap();
        assert_eq!(&edited[0x1925..0x1927], &[0x04, 0x50]);
        assert_eq!(&edited[0x1908..0x1910], &img[0x1908..0x1910]);
        let runs = changed_runs(&img, &edited, aux_ranges(uv5r, &img), super::super::aux_offset);
        assert_eq!(runs, [(0x1FD0, 0x1FE0)], "only reachable with the orig aux range");
    }

    /// A VFO step is written or read only when the schema's list is the one
    /// this firmware uses: index 5 is 25.0 kHz on orig and 20.0 after.
    #[test]
    fn a_step_list_for_the_other_firmware_is_left_alone() {
        let uv5r = &super::super::UV5R;
        let gt5r = &crate::radios::baofeng_gt5r::BAOFENG_GT5R;
        let six = r#"[{"key":"vfoa.step","type":"select","options":["2.5","5.0","6.25","10.0","12.5","25.0"]}]"#;
        let eight = r#"[{"key":"vfoa.step","type":"select","options":["2.5","5.0","6.25","10.0","12.5","20.0","25.0","50.0"]}]"#;
        let orig = bfb251();
        let mut newer = bfb251();
        newer[0x1838..0x1846].copy_from_slice(b"  Ver  BFB297 ");

        let mut img = orig.clone();
        assert_eq!(apply_profile_settings_for(uv5r, &mut img, six, r#"{"vfoa.step":"25.0"}"#).unwrap(), 1);
        let mut img = newer.clone();
        assert_eq!(apply_profile_settings_for(uv5r, &mut img, six, r#"{"vfoa.step":"25.0"}"#).unwrap(), 0);
        assert!(decode_settings_from_image_for(uv5r, &newer, six).unwrap().get("vfoa.step").is_none());

        let mut img = orig.clone();
        assert_eq!(apply_profile_settings_for(gt5r, &mut img, eight, r#"{"vfoa.step":"20.0"}"#).unwrap(), 0);
        let mut img = newer.clone();
        assert_eq!(apply_profile_settings_for(gt5r, &mut img, eight, r#"{"vfoa.step":"20.0"}"#).unwrap(), 1);
    }
}
