//! Baofeng UV-5R driver (`driver_key = "baofeng_uv5r"`).
//!
//! Speaks the Baofeng UV-5R clone protocol — the same one CHIRP's
//! `chirp/drivers/uv5r.py` implements — so the app can read from and write to
//! the radio without going through CHIRP. Moved here from
//! `commands/program.rs` in Chunk 3.3 (mechanical extraction); the Tauri
//! command layer there still owns DB access, backup paths, and result DTOs.
//!
//! Protocol notes (ported verbatim from `uv5r.py`):
//!   - serial: 9600 8N1, 1s timeout.
//!   - identify: send a 7-byte magic byte-by-byte (~10ms gaps); expect ack
//!     0x06; send 0x02; read 8 or 12 bytes terminated by 0xDD; send ack 0x06.
//!   - read block: send `S` + u16 addr (big-endian) + u8 size; reply is a 4-byte
//!     header `X` + addr + size, then `size` data bytes; then send ack 0x06.
//!   - the downloaded buffer begins with the 8-byte ident, so it is
//!     CHIRP-`.img`-compatible. That means radio address 0x0000 sits at BUFFER
//!     offset 0x0008: channels[128] live at buffer 0x0008 (16 bytes each) and
//!     names[128] at buffer 0x1008. `_memsize` (0x1808) counts the ident prefix.

pub(crate) mod settings;

#[cfg(test)]
mod fake_tests;
#[cfg(test)]
mod oracle;

use std::time::Duration;

use serde::Serialize;
use serialport::{ClearBuffer, SerialPort};

use crate::commands::export;
use crate::commands::export::SlotChannel;
use crate::error::MapErrString;
use crate::models::{Channel, RadioModel};
use crate::radios::driver::{
    CodeplugProgramReport, DecodedChannelSample, ImageProgramRequest, ImageProgrammer, ImageReader,
    ImageRestorer, RadioDriver, RadioIdentity,
};

const BAUD: u32 = 9600;
const TIMEOUT: Duration = Duration::from_secs(1);

/// UV-5R identify magics, CHIRP `uv5r.py`'s `BaofengUV5R._idents`. Tried in
/// order; the label is reported back so the user can see which matched.
///
/// The UV-6's magic used to be here too, which CHIRP's UV-5R never tries: a
/// UV-6 on the cable was taken for a UV-5R and read and written with the aux
/// block it does not have. The UV-6 is a model of its own now (#168), with no
/// aux block, so a UV-5R that answers only that magic is refused here.
const IDENTS: &[(&str, &[u8])] = &[
    ("UV5R_ORIG", &[0x50, 0xBB, 0xFF, 0x01, 0x25, 0x98, 0x4D]),
    ("UV5R_291", &[0x50, 0xBB, 0xFF, 0x20, 0x12, 0x07, 0x25]),
];

/// One radio model on the UV-5R clone protocol. The UV-5R itself is [`UV5R`];
/// the experimental siblings from CHIRP's `uv5r.py` (#168) each have a folder
/// of their own holding a `Variant` and a [`BaofengUv5r`] around it, so they
/// share this hardware-proven session code and differ only in what CHIRP says
/// differs: which magics the radio answers, whether it has the aux block, and
/// two or three power levels.
pub(crate) struct Variant {
    /// `driver_key`, which is also the folder name.
    pub key: &'static str,
    /// What the app and the README call it ("Baofeng UV-82").
    pub display_name: &'static str,
    /// Short model name for messages ("UV-82").
    pub short: &'static str,
    /// The magics this model answers, in the order CHIRP tries them. A radio
    /// that answers none of them is not this model, and nothing is read or
    /// written.
    pub idents: &'static [(&'static str, &'static [u8])],
    /// The aux block at radio 0x1EC0 (firmware string, power-on message, band
    /// limits). CHIRP's `_aux_block`; only the UV-6 lacks it.
    pub aux_block: bool,
    /// How the channel's `lowpower` bits encode the power levels.
    pub power: Power,
    /// Name characters the radio shows: 7, or 6 on the WP970I-class UV-82WP
    /// and RT6 (CHIRP `LENGTH_NAME`). The cell is 7 bytes either way.
    pub name_len: usize,
    /// Which CHIRP driver the model's map is ported from.
    pub chirp: Chirp,
    /// Whether the firmware string decides CHIRP's `_is_orig()` (pre-BFB291:
    /// old band-limit block, 6-entry VFO step list). True where CHIRP's class
    /// leaves it to the firmware (UV-5R, GT-5R, UV-5G); false where the class
    /// pins it to "not orig" (the UV-82 family, BF-F8HP, UV-6).
    pub orig_by_firmware: bool,
    /// The model names CHIRP writes in an `.img`'s metadata for this radio:
    /// its class's `MODEL` and its `ALIASES`. A file CHIRP saved restores only
    /// onto a model its metadata names (see [`restore_image_for`]).
    pub chirp_models: &'static [&'static str],
    /// Backup file-name prefix (`uv5r-prewrite-….img`). Also how a restore
    /// refuses a sibling's backup, whose image looks exactly like this one's.
    pub file_prefix: &'static str,
    /// [`RadioDriver::hardware_verified`].
    pub hardware_verified: bool,
}

/// The channel power encodings CHIRP uses across the family (`lowpower:2`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Power {
    /// High 0, Low 1 (the UV-5R). Also the WP970I class's two-level models
    /// (BF-A58, UV-82WP, GT-3WP, RT6, UV-9R, UV-9G): CHIRP gives them High /
    /// Med / Low, but Baofeng's WP970I and GT-3WP programmers offer High / Low
    /// and store Low as 1, and we follow the programmer (Tim, 2026-12-02).
    HighLow,
    /// High 0, Med 1, Low 2 (CHIRP `UV5R_POWER_LEVELS3`: UV-82HP, BF-F8HP).
    HighMedLow,
    /// High 0, Low 2: two levels, skipping 1 (`baofeng_common`'s `_tri_band`
    /// models, the BF-A58S, UV-S9X3 and 5RX; `TXPOWER_HIGH` / `TXPOWER_LOW`).
    HighLowAt2,
}

impl Power {
    /// The model has a Med level.
    pub(crate) fn has_med(self) -> bool {
        self == Power::HighMedLow
    }
}

/// The CHIRP driver a model's map comes from. The radio-address map is the
/// same in both (`baofeng_wp970i.py`'s `#seekto`s are radio addresses, `uv5r.py`'s
/// are the same addresses plus its 8-byte ident prefix); what differs is what
/// each driver does with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Chirp {
    /// `uv5r.py`: the UV-5R and its seven siblings.
    Uv5r,
    /// `baofeng_wp970i.py` on `baofeng_common.py`: the BF-A58 / UV-9R class.
    /// It has one DTMF map whatever the firmware. (Its VFO frequency write
    /// also leaves the band bit as read; we set it, as the radio-authored
    /// images and the vendor CPS do -- see the family doc.)
    Wp970i,
}

/// The Baofeng UV-5R — the hardware-verified member of the family.
pub(crate) static UV5R: Variant = Variant {
    key: "baofeng_uv5r",
    display_name: "Baofeng UV-5R",
    short: "UV-5R",
    idents: IDENTS,
    aux_block: true,
    power: Power::HighLow,
    name_len: 7,
    chirp: Chirp::Uv5r,
    orig_by_firmware: true,
    chirp_models: &["UV-5R", "UV-5X", "RT5R", "RT5RV", "RT5", "RH5R", "UV-5R EX", "A-5R"],
    file_prefix: "uv5r",
    hardware_verified: true,
};

/// CHIRP's other `uv5r.py` magics, for the experimental siblings.
pub(crate) const MAGIC_291: (&str, &[u8]) = ("UV5R_291", &[0x50, 0xBB, 0xFF, 0x20, 0x12, 0x07, 0x25]);
pub(crate) const MAGIC_ORIG: (&str, &[u8]) = ("UV5R_ORIG", &[0x50, 0xBB, 0xFF, 0x01, 0x25, 0x98, 0x4D]);
pub(crate) const MAGIC_UV82: (&str, &[u8]) = ("UV82", &[0x50, 0xBB, 0xFF, 0x20, 0x13, 0x01, 0x05]);
pub(crate) const MAGIC_UV6: (&str, &[u8]) = ("UV6", &[0x50, 0xBB, 0xFF, 0x20, 0x12, 0x08, 0x23]);
pub(crate) const MAGIC_UV6_ORIG: (&str, &[u8]) = ("UV6_ORIG", &[0x50, 0xBB, 0xFF, 0x12, 0x03, 0x98, 0x4D]);
pub(crate) const MAGIC_A58: (&str, &[u8]) = ("A58", &[0x50, 0xBB, 0xFF, 0x20, 0x14, 0x04, 0x13]);
pub(crate) const MAGIC_UV5G: (&str, &[u8]) = ("UV5G", &[0x50, 0xBB, 0xFF, 0x20, 0x12, 0x06, 0x25]);

/// `baofeng_wp970i.py`'s magics. The WP970I one is byte for byte the A58 magic
/// above, and the UV-S9X3 one is the UV-5R's 291 magic: CHIRP names them per
/// driver, and so do we, so the label reported back says which model asked.
pub(crate) const MAGIC_WP970I: (&str, &[u8]) = ("WP970I", &[0x50, 0xBB, 0xFF, 0x20, 0x14, 0x04, 0x13]);
pub(crate) const MAGIC_UV9G: (&str, &[u8]) = ("UV9G", &[0x50, 0xBB, 0xFF, 0x20, 0x12, 0x05, 0x25]);
pub(crate) const MAGIC_UVS9X3: (&str, &[u8]) = ("UVS9X3", &[0x50, 0xBB, 0xFF, 0x20, 0x12, 0x07, 0x25]);

/// Every name a family member's backup can start with, and the model it
/// belongs to, so a restore can tell a sibling's backup from an unrelated file
/// name (a CHIRP `.img`, say), which it allows. Two per model: the driver's own
/// prefix (`uv82hp-prewrite-…`, `uv82hp-presettings-…`) and the driver key the
/// command layer names Download and settings-read backups with
/// (`baofeng_uv82hp-…`, `baofeng_uv82hp-settings-…`).
const FAMILY_PREFIXES: &[(&str, &str)] = &[
    ("uv5r", "UV-5R"),
    ("baofeng_uv5r", "UV-5R"),
    ("uv82", "UV-82"),
    ("baofeng_uv82", "UV-82"),
    ("uv82hp", "UV-82HP"),
    ("baofeng_uv82hp", "UV-82HP"),
    ("uv82x3", "UV-82X3"),
    ("radioddity_uv82x3", "UV-82X3"),
    ("bff8hp", "BF-F8HP"),
    ("baofeng_bff8hp", "BF-F8HP"),
    ("uv6", "UV-6"),
    ("baofeng_uv6", "UV-6"),
    ("gt5r", "GT-5R"),
    ("baofeng_gt5r", "GT-5R"),
    ("uv5g", "UV-5G"),
    ("radioddity_uv5g", "UV-5G"),
    ("bfa58", "BF-A58"),
    ("baofeng_bfa58", "BF-A58"),
    ("uv82wp", "UV-82WP"),
    ("baofeng_uv82wp", "UV-82WP"),
    ("gt3wp", "GT-3WP"),
    ("baofeng_gt3wp", "GT-3WP"),
    ("rt6", "RT6"),
    ("retevis_rt6", "RT6"),
    ("bfa58s", "BF-A58S"),
    ("baofeng_bfa58s", "BF-A58S"),
    ("uvs9x3", "UV-S9X3"),
    ("baofeng_uvs9x3", "UV-S9X3"),
    ("5rx", "5RX"),
    ("baofeng_5rx", "5RX"),
    ("uv9r", "UV-9R"),
    ("baofeng_uv9r", "UV-9R"),
    ("uv9g", "UV-9G"),
    ("baofeng_uv9g", "UV-9G"),
];

// Buffer-offset memory map (image includes the 8-byte ident prefix).
const CHANNEL_BASE: usize = 0x0008;
const NAME_BASE: usize = 0x1008;
const ENTRY_LEN: usize = 16;
pub(crate) const CHANNEL_COUNT: usize = 128;
const NAME_LEN: usize = 7;

/// Minimum plausible image: ident prefix + main block + names (no aux).
pub(crate) const MIN_IMAGE_LEN: usize = 0x1808;
/// Full image as [`download`] writes it: `MIN_IMAGE_LEN` plus the aux block,
/// which is read from radio 0x1EC0 to 0x2000 whichever of the two read shapes
/// the firmware needs. Every backup this app takes is exactly this long.
pub(crate) const FULL_IMAGE_LEN: usize = MIN_IMAGE_LEN + 0x140;
/// Last byte of the 8-byte ident prefix. Both ident read paths terminate on it
/// (`do_ident` breaks at 0xDD and compresses a 12-byte reply to bytes
/// `[0, 3, 5, 7..]`, whose last element is that same 0xDD), so an image carrying
/// a real ident always has it here.
const IDENT_TERMINATOR: u8 = 0xDD;

/// Reject a file that is not a UV-5R image before uploading a byte of it.
///
/// `restore_image` already proves a UV-5R is on the CABLE; this proves the FILE
/// is one too. They are independent, and `radio-backups/` holds images for every
/// radio this app talks to — a TD-H3 backup is 0x2008 bytes, so length is what
/// separates them. (Its ident is not 0xDD-terminated, contra CHIRP's comment:
/// every real TD-H3 backup to hand ends `ff ff`. Only the length is load-bearing.)
///
/// Deliberately checks SHAPE, not which unit the image came from: uploading a
/// backup taken from another UV-5R of the same family is a normal thing to do,
/// and this is the path an operator reaches for after a bad write. The lengths
/// are the two [`download`] produces (`0x1948`) and the aux-less CHIRP form
/// (`0x1808`) — the same pair CHIRP's own `match_model` accepts.
#[cfg(test)]
pub(crate) fn check_restore_image(image: &[u8]) -> Result<(), String> {
    check_restore_image_for(&UV5R, image)
}

/// The start of the metadata CHIRP appends to every `.img` it saves, after the
/// radio's bytes (`chirp_common.FileBackedRadio`'s `MAGIC`, then base64 JSON).
pub(crate) const CHIRP_METADATA_MAGIC: &[u8] = b"\x00\xffchirp\xeeimg\x00\x01";

/// CHIRP's `baofeng_wp970i` image: radio 0x0000-0x2000, then the 8-byte ident.
const WP970I_CHIRP_LEN: usize = 0x2008;

/// A file picked for restore, as this driver's image. Two shapes CHIRP saves
/// are rearranged; anything else comes back as given, for
/// [`check_restore_image_for`] to judge:
///
/// - CHIRP's metadata trailer is dropped, when it starts exactly where one of
///   the image lengths a family member uses ends (so a stray match inside
///   radio data never truncates a file). The trailer names the model CHIRP
///   saved the file as, and a file is refused unless that is one of this
///   model's [`Variant::chirp_models`]: the shape alone would let any
///   `baofeng_common` radio's file (a GMRS-V1, a UV-6R) through;
/// - on the WP970I class, CHIRP's ident-last layout becomes ours: ident, main
///   block, aux from 0x1EC0. The 0x1800-0x1EC0 gap, which neither driver maps,
///   is dropped. Every file CHIRP's `baofeng_wp970i` writes carries the
///   trailer, so one in this layout without it is refused: nothing says which
///   radio it is. A TD-H3 backup is the same 0x2008 bytes, but its last byte
///   is not the ident's 0xDD, so it is left alone and then refused on shape.
pub(crate) fn restore_image_for<'a>(v: &Variant, file: &'a [u8]) -> Result<std::borrow::Cow<'a, [u8]>, String> {
    let lens = [MIN_IMAGE_LEN, FULL_IMAGE_LEN, WP970I_CHIRP_LEN];
    let cut = lens.iter().copied().find(|&n| file.len() > n && file[n..].starts_with(CHIRP_METADATA_MAGIC));
    let body = match cut {
        Some(n) => {
            let model = chirp_metadata_model(&file[n + CHIRP_METADATA_MAGIC.len()..]).ok_or_else(|| {
                "this file has CHIRP's metadata, but it does not say which radio it came from, \
                 so it is not written to one."
                    .to_string()
            })?;
            if !v.chirp_models.iter().any(|m| m.eq_ignore_ascii_case(&model)) {
                return Err(format!(
                    "CHIRP saved this file as a {model}, not a {}. Pick a backup taken from a {}.",
                    v.short, v.short
                ));
            }
            &file[..n]
        }
        None => file,
    };
    let ident_last = body.len() == WP970I_CHIRP_LEN && body[WP970I_CHIRP_LEN - 1] == IDENT_TERMINATOR;
    if v.chirp == Chirp::Wp970i && ident_last {
        if cut.is_none() {
            return Err(format!(
                "this file is laid out as CHIRP saves a {}, but it has none of the metadata \
                 CHIRP writes with one, so which radio it came from is not known.",
                v.short
            ));
        }
        let mut out = body[0x2000..WP970I_CHIRP_LEN].to_vec();
        out.extend_from_slice(&body[..0x1800]);
        out.extend_from_slice(&body[0x1EC0..0x2000]);
        return Ok(std::borrow::Cow::Owned(out));
    }
    Ok(std::borrow::Cow::Borrowed(body))
}

/// The `model` named in a CHIRP metadata trailer: base64 of a JSON object.
pub(crate) fn chirp_metadata_model(b64: &[u8]) -> Option<String> {
    let mut bits = 0u32;
    let mut n = 0;
    let mut raw = Vec::with_capacity(b64.len() * 3 / 4);
    for &c in b64 {
        let d = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\n' | b'\r' => continue,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(d);
        n += 6;
        if n >= 8 {
            n -= 8;
            raw.push((bits >> n) as u8);
        }
    }
    let meta: serde_json::Value = serde_json::from_slice(&raw).ok()?;
    meta.get("model")?.as_str().map(str::to_string)
}

/// [`check_restore_image`] for any family member. A model without the aux
/// block (the UV-6) only ever produces the short form, so a long image is some
/// other radio's.
pub(crate) fn check_restore_image_for(v: &Variant, image: &[u8]) -> Result<(), String> {
    let short = v.short;
    let ok_len = if v.aux_block {
        image.len() == MIN_IMAGE_LEN || image.len() == FULL_IMAGE_LEN
    } else {
        image.len() == MIN_IMAGE_LEN
    };
    if !ok_len {
        let lens = if v.aux_block {
            format!("{MIN_IMAGE_LEN} or {FULL_IMAGE_LEN}")
        } else {
            format!("{MIN_IMAGE_LEN}")
        };
        return Err(format!(
            "this file is {} bytes — a {short} backup is {lens}. \
             Pick a .img taken from a {short} (radio-backups/ also holds images for other \
             radios, which must not be written to this one).",
            image.len()
        ));
    }
    if image[7] != IDENT_TERMINATOR {
        return Err(format!(
            "this file does not start with a radio ident (byte 7 is 0x{:02X}, expected \
             0x{IDENT_TERMINATOR:02X}) — it is not a {short} backup image.",
            image[7]
        ));
    }
    Ok(())
}

/// A backup this app took from a SIBLING model is the same shape as this
/// model's own, and its band limits and power levels mean something else here.
/// Refuse it by its file name, the one thing that says which model wrote it.
/// A name with no family prefix (a CHIRP `.img`, a renamed file) is allowed.
pub(crate) fn check_restore_file_name_for(v: &Variant, file_name: &str) -> Result<(), String> {
    let lower = file_name.to_ascii_lowercase();
    let writer = FAMILY_PREFIXES
        .iter()
        .filter(|(prefix, _)| lower.starts_with(&format!("{prefix}-")))
        .max_by_key(|(prefix, _)| prefix.len());
    match writer {
        Some((prefix, model)) if *prefix != v.file_prefix && *prefix != v.key => Err(format!(
            "{file_name} is a backup this app took from a {model}, not a {}. Its band \
             limits and power levels mean something else on this radio, so it is not \
             written here. Pick a {}-… backup.",
            v.short, v.file_prefix
        )),
        _ => Ok(()),
    }
}

// Radio-address ranges we write on upload (buffer offset = addr + 8). We touch
// ONLY the channel array and the name array — never settings/aux — to keep the
// blast radius of a write as small as possible. Each spans 128 * 16 bytes.
pub(crate) const CHANNEL_ADDR: (u16, u16) = (0x0000, 0x0800);
pub(crate) const NAME_ADDR: (u16, u16) = (0x1000, 0x1800);

/// UV-5R DTCS/DCS code table = `sorted(chirp_common.DTCS_CODES + (645,))`. The
/// stored ul16 tone for a DCS channel is this index + 1 (normal polarity).
pub(crate) const UV5R_DTCS: [u16; 105] = [
    23, 25, 26, 31, 32, 36, 43, 47, 51, 53, 54, 65, 71, 72, 73, 74, 114, 115, 116, 122, 125, 131,
    132, 134, 143, 145, 152, 155, 156, 162, 165, 172, 174, 205, 212, 223, 225, 226, 243, 244, 245,
    246, 251, 252, 255, 261, 263, 265, 266, 271, 274, 306, 311, 315, 325, 331, 332, 343, 346, 351,
    356, 364, 365, 371, 411, 412, 413, 423, 431, 432, 445, 446, 452, 454, 455, 462, 464, 465, 466,
    503, 506, 516, 523, 526, 532, 546, 565, 606, 612, 624, 627, 631, 632, 645, 654, 662, 664, 703,
    712, 723, 731, 732, 734, 743, 754,
];

// ============================================================
// Driver registration (RadioDriver + ImageProgrammer)
// ============================================================

/// A UV-5R-family driver: the shared session code below, parameterised by the
/// model's [`Variant`]. All protocol state lives on the serial port; the driver
/// itself is stateless, so one static instance per model serves the registry.
pub(crate) struct BaofengUv5r(pub &'static Variant);

/// Every model on this driver, the UV-5R first. Tests walk it so that a model
/// added here is covered without each test being edited.
#[cfg(test)]
pub(crate) fn family() -> Vec<&'static Variant> {
    use crate::radios as r;
    vec![
        &UV5R,
        &r::baofeng_uv82::BAOFENG_UV82,
        &r::baofeng_uv82hp::BAOFENG_UV82HP,
        &r::radioddity_uv82x3::RADIODDITY_UV82X3,
        &r::baofeng_bff8hp::BAOFENG_BFF8HP,
        &r::baofeng_uv6::BAOFENG_UV6,
        &r::baofeng_gt5r::BAOFENG_GT5R,
        &r::radioddity_uv5g::RADIODDITY_UV5G,
        &r::baofeng_bfa58::BAOFENG_BFA58,
        &r::baofeng_uv82wp::BAOFENG_UV82WP,
        &r::baofeng_gt3wp::BAOFENG_GT3WP,
        &r::retevis_rt6::RETEVIS_RT6,
        &r::baofeng_bfa58s::BAOFENG_BFA58S,
        &r::baofeng_uvs9x3::BAOFENG_UVS9X3,
        &r::baofeng_5rx::BAOFENG_5RX,
        &r::baofeng_uv9r::BAOFENG_UV9R,
        &r::baofeng_uv9g::BAOFENG_UV9G,
    ]
}

/// Every family member is registered under its own key and display name, and
/// a sibling's backup can be told from it by file name.
#[cfg(test)]
#[test]
fn family_members_are_registered_with_backup_prefixes() {
    for v in family() {
        let d = crate::radios::registry::driver_for_key(v.key)
            .unwrap_or_else(|| panic!("{} is not registered", v.key));
        assert_eq!(d.display_name(), v.display_name);
        assert_eq!(d.hardware_verified(), v.hardware_verified);
        assert!(FAMILY_PREFIXES.contains(&(v.file_prefix, v.short)), "{}: file prefix", v.key);
        assert!(FAMILY_PREFIXES.contains(&(v.key, v.short)), "{}: key prefix", v.key);
    }
}

/// Registry entry (see `radios/registry.rs`) for the UV-5R itself.
pub(crate) static DRIVER: BaofengUv5r = BaofengUv5r(&UV5R);

/// An open, identified clone session: the port, the magic that matched, the ident.
pub(crate) type Session = (Box<dyn SerialPort>, String, Vec<u8>);

impl BaofengUv5r {
    /// Open the port and identify as THIS model: only its own magics are tried,
    /// so a radio that is some other model is refused before a byte is read.
    pub(crate) fn connect(&self, port: &str) -> Result<Session, String> {
        let mut p = open_port(port)?;
        let (magic, ident) = ident_radio_as(&mut *p, self.0)?;
        Ok((p, magic, ident))
    }
}

impl RadioDriver for BaofengUv5r {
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
        let (_p, matched, ident) = self.connect(port)?;
        Ok(RadioIdentity {
            matched,
            ident_hex: hex(&ident),
            // The UV-5R ident is a binary magic, not a printable model token.
            ident_ascii: None,
        })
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

    /// Settings on their own, channels untouched — so the Program dialog's
    /// Profile option exists here as on every radio that can write settings.
    fn as_settings_writer(&self) -> Option<&dyn crate::radios::driver::SettingsWriter> {
        Some(self)
    }
}

impl ImageRestorer for BaofengUv5r {
    /// Judged as [`restore_image_for`] rearranges it, so a file CHIRP saved
    /// passes on the same terms as one this app took.
    fn check_restore_image(&self, image: &[u8]) -> Result<(), String> {
        check_restore_image_for(self.0, &restore_image_for(self.0, image)?)
    }

    /// What [`restore_image`](ImageRestorer::restore_image) writes: CHIRP's
    /// trailer and the WP970I layout's unmapped gap are not sent.
    fn restore_len(&self, image: &[u8]) -> usize {
        restore_image_for(self.0, image).map_or(image.len(), |i| i.len())
    }

    fn check_restore_file_name(&self, file_name: &str) -> Result<(), String> {
        check_restore_file_name_for(self.0, file_name)
    }

    /// Hardware-proven flow (on the UV-5R), moved here verbatim from
    /// `restore_image`: one port, one handshake, one upload. The ident check
    /// stays — the file having the right shape does not make the radio on the
    /// cable this model.
    fn restore_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        let image = restore_image_for(self.0, image)?;
        let (mut p, _magic, _ident) = self.connect(port)?;
        upload_full_image(&mut *p, &image, settings::aux_ranges(self.0, &image))
    }
}

impl ImageReader for BaofengUv5r {
    fn download_image(&self, port: &str) -> Result<(RadioIdentity, Vec<u8>), String> {
        let (mut p, matched, ident) = self.connect(port)?;
        let image = download(&mut *p, &ident, self.0.aux_block)?;
        Ok((
            RadioIdentity {
                matched,
                ident_hex: hex(&ident),
                ident_ascii: None,
            },
            image,
        ))
    }
    fn decode_sample(&self, image: &[u8]) -> Vec<DecodedChannelSample> {
        decode_channels_for(self.0, image).into_iter().map(decoded_to_sample).collect()
    }
}

impl ImageProgrammer for BaofengUv5r {
    /// The UV-5R is the only radio here that answers yes. It has no standalone
    /// settings-write path — `SettingsWriter` is deliberately not implemented —
    /// so the profile's settings ride out inside the image this uploads, which
    /// is exactly why the two halves are separate traits.
    fn carries_profile_settings(&self) -> bool {
        true
    }

    fn upload_image(&self, port: &str, image: &[u8]) -> Result<(), String> {
        let short = self.0.short;
        if image.len() < MIN_IMAGE_LEN {
            return Err(format!(
                "image is only {} bytes — not a {short} image.",
                image.len()
            ));
        }
        let (mut p, _magic, _ident) = self.connect(port)?;
        upload_full_image(&mut *p, image, settings::aux_ranges(self.0, image))
    }

    fn build_image(
        &self,
        model: &RadioModel,
        channels: &[SlotChannel],
        base: &[u8],
    ) -> Result<Vec<u8>, String> {
        let short = self.0.short;
        if base.len() < MIN_IMAGE_LEN {
            return Err(format!(
                "base image is only {} bytes — not a {short} image.",
                base.len()
            ));
        }
        if channels.len() > CHANNEL_COUNT {
            return Err(format!(
                "{} channels exceed the {short}'s {CHANNEL_COUNT} memories.",
                channels.len()
            ));
        }
        let mut image = base.to_vec();
        patch_image_for(self.0, model, &mut image, channels);
        Ok(image)
    }

    /// Moved verbatim from `commands::program::program_codeplug` in Chunk 3.6e.
    /// Hardware-proven flow (on the UV-5R), unchanged: download + back up the
    /// current image, patch channels/names (and the profile's settings, if any)
    /// into THAT image so every untouched byte goes back exactly as read,
    /// upload, verify.
    ///
    /// Which ranges get uploaded depends on whether settings are written —
    /// CHIRP's full main + aux ranges when they are, channels + names alone when
    /// they are not. Keeping the blast radius that small is deliberate.
    fn program_codeplug(
        &self,
        port: &str,
        req: &ImageProgramRequest,
    ) -> Result<CodeplugProgramReport, String> {
        let v = self.0;
        if req.channels.len() > CHANNEL_COUNT {
            return Err(format!(
                "Codeplug has {} programmable channels, but the {} holds only {CHANNEL_COUNT}.",
                req.channels.len(),
                v.short
            ));
        }
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let backup_path = req
            .backup_dir
            .join(backup_filename_for(v, "prewrite", req.label, &stamp));

        // 1. Download + back up the current radio contents.
        let (mut p, _magic, ident) = self.connect(port)?;
        let mut image = download(&mut *p, &ident, v.aux_block)?;
        std::fs::write(&backup_path, &image)
            .map_err(|e| format!("could not write backup {}: {e}", backup_path.display()))?;

        // 2. Patch the channel + name regions in the downloaded image.
        let channels_written = req.channels.len();
        patch_image_for(v, req.model, &mut image, req.channels);

        // 2b. Patch the radio profile's non-channel settings into the image, if
        //     the profile carries them. This makes the profile authoritative:
        //     every editable setting is written from the profile.
        let settings_written = match req.settings {
            Some((settings, schema)) => {
                let settings_json = serde_json::to_string(settings).estr()?;
                Some(settings::apply_profile_settings_for(
                    v,
                    &mut image,
                    schema,
                    &settings_json,
                )?)
            }
            None => None,
        };

        // 3. Upload the patched regions (re-identify to start a clone session).
        //    The radio may take a moment to be ready to talk again after the
        //    full read, so settle first, then retry the identify.
        std::thread::sleep(Duration::from_secs(1));
        // From here on the radio's contents are in play, so every failure names
        // the backup taken above — `radio-backups/` is a folder of
        // similarly-named files and the operator has no other way to tell which
        // one is theirs. (#66)
        let restore_hint = |e: String| {
            crate::radios::driver::with_restore_hint(
                e,
                &backup_path,
                "Restore it with \"Restore backup…\" in the Program dialog and pick that \
                 file. Do not program again first — a second write would overwrite the \
                 half-written contents with a fresh backup of them.",
            )
        };
        let (main, aux): (&[Range], &[Range]) = if settings_written.is_some() {
            (settings::SETTINGS_MAIN_RANGES, settings::aux_ranges(v, &image))
        } else {
            (&[CHANNEL_ADDR, NAME_ADDR], &[])
        };
        let checked = upload_and_verify(&mut *p, v, &image, main, aux).map_err(restore_hint)?;

        // 4. Read back and verify (non-fatal: a write that ack'd every block
        //    succeeded; verification is a best-effort confirmation).
        let (verified, note, channels) = match checked {
            Ok((ok, note, ch)) => (ok, note, ch),
            Err(e) => (
                false,
                Some(format!(
                    "Write completed, but read-back verification could not run ({e}). \
                     Power-cycle the radio and use Download to confirm."
                )),
                decode_channels_for(v, &image),
            ),
        };

        Ok(CodeplugProgramReport {
            channels_written,
            slots_cleared: CHANNEL_COUNT - channels_written,
            settings_written,
            verified: Some(verified),
            note,
            backup_path: backup_path.to_string_lossy().to_string(),
            channels: channels.into_iter().map(decoded_to_sample).collect(),
            // The UV-5R programs channels + settings only, and rewrites whole
            // ranges rather than addressed windows.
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
}

/// A radio-address range `[start, end)`.
pub(crate) type Range = (u16, u16);

/// A verification outcome: matched, a note when it did not, and the channels
/// read back.
pub(crate) type Verified = (bool, Option<String>, Vec<DecodedChannel>);

/// Re-identify, upload `main` and `aux` (radio-address ranges), then read back
/// and compare exactly the bytes sent. Shared by the codeplug program and the
/// settings-only write so the two cannot drift.
///
/// The outer error is a WRITE failure — the caller attaches its backup path.
/// The inner result is the verification, which is non-fatal by contract (#62):
/// every range that went out is recorded and handed to the verifier, so what
/// is checked is exactly what was written.
pub(crate) fn upload_and_verify(
    p: &mut dyn SerialPort,
    v: &Variant,
    image: &[u8],
    main: &[Range],
    aux: &[Range],
) -> Result<Result<Verified, String>, String> {
    reident_with_retry(p, v)?;
    let mut written: Vec<WrittenRange> = Vec::new();
    for &range in main {
        write_region(p, image, range.0, range.1)?;
        written.push(WrittenRange::main(range));
    }
    for &range in aux {
        write_aux_region(p, image, range.0, range.1)?;
        written.push(WrittenRange::aux(range));
    }
    Ok(verify_after_write(p, v, image, &written))
}

/// Narrow the driver's own richer decode to the generic sanity-sample shape.
fn decoded_to_sample(c: DecodedChannel) -> DecodedChannelSample {
    DecodedChannelSample {
        index: c.index,
        name: c.name,
        rx_mhz: c.rx_mhz,
        // The UV-5R decoder reports neither shift nor bandwidth.
        shift: None,
        tone: c.tone,
        power: c.power,
        mode: None,
    }
}

// ============================================================
// Serial protocol (ported from CHIRP uv5r.py)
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

/// Read a single byte, or `None` on timeout (no data).
fn read_byte(p: &mut dyn SerialPort) -> Result<Option<u8>, String> {
    let mut b = [0u8; 1];
    match std::io::Read::read(p, &mut b) {
        Ok(0) => Ok(None),
        Ok(_) => Ok(Some(b[0])),
        Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Read exactly `n` bytes (looping across timeouts up to a bounded number of
/// empty reads), erroring if the radio goes quiet mid-block.
fn read_exact(p: &mut dyn SerialPort, n: usize) -> Result<Vec<u8>, String> {
    let mut buf = Vec::with_capacity(n);
    let mut empty = 0;
    while buf.len() < n {
        match read_byte(p)? {
            Some(b) => {
                buf.push(b);
                empty = 0;
            }
            None => {
                empty += 1;
                if empty > 3 {
                    return Err(format!("timed out: expected {n} bytes, got {}", buf.len()));
                }
            }
        }
    }
    Ok(buf)
}

/// Handshake with one magic. Returns the 8-byte ident on success.
fn do_ident(p: &mut dyn SerialPort, magic: &[u8], secondack: bool) -> Result<Vec<u8>, String> {
    let _ = p.clear(ClearBuffer::All);
    for b in magic {
        p.write_all(&[*b]).estr()?;
        std::thread::sleep(Duration::from_millis(10));
    }
    if read_byte(p)? != Some(0x06) {
        return Err("no response to identify (radio off, wrong cable, or not this model?)".into());
    }
    p.write_all(&[0x02]).estr()?;

    let mut response = Vec::new();
    for _ in 0..12 {
        match read_byte(p)? {
            Some(b) => {
                response.push(b);
                if b == 0xDD {
                    break;
                }
            }
            None => break,
        }
    }
    if response.len() != 8 && response.len() != 12 {
        return Err(format!(
            "unexpected ident ({} bytes): {}",
            response.len(),
            hex(&response)
        ));
    }
    // 12-byte responses are compressed to the canonical 8-byte ident.
    let ident = if response.len() == 12 {
        let mut v = vec![response[0], response[3], response[5]];
        v.extend_from_slice(&response[7..]);
        v
    } else {
        response
    };

    if secondack {
        p.write_all(&[0x06]).estr()?;
        if read_byte(p)? != Some(0x06) {
            return Err("radio refused clone (no second ack)".into());
        }
    }
    Ok(ident)
}

/// Try each of the model's magics until one identifies the radio.
///
/// Only THIS model's magics: a radio that answers none of them is not this
/// model, and it is refused here, before anything is read or written. That is
/// CHIRP's gate too — its `_basetype` firmware strings only label a FILE, and
/// they cannot tell siblings apart (the Radioddity UV-5G's `HN5RV011` is in the
/// UV-82X3's list).
pub(crate) fn ident_radio_as(p: &mut dyn SerialPort, v: &Variant) -> Result<(String, Vec<u8>), String> {
    ident_radio_with(p, v.idents).map_err(|e| {
        format!(
            "{e}. The radio did not answer as a {} — check the model chosen for this \
             radio, the cable, and that the radio is on.",
            v.short
        )
    })
}

fn ident_radio_with(
    p: &mut dyn SerialPort,
    idents: &[(&'static str, &'static [u8])],
) -> Result<(String, Vec<u8>), String> {
    let mut last = String::from("no contact with radio");
    for (name, magic) in idents {
        match do_ident(p, magic, true) {
            Ok(ident) => return Ok((name.to_string(), ident)),
            Err(e) => {
                last = e;
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    }
    Err(format!("could not identify radio: {last}"))
}

/// Re-establish a clone session after a step that may leave the radio briefly
/// busy or rebooting. Unlike CHIRP — where download and upload are separate
/// clicks with seconds of human delay between them — we chain read→write→verify
/// automatically, so the radio can still be settling when we try to talk again.
/// Retry the identify sequence over a window of several seconds instead of
/// giving up after a single pass (which was the cause of the spurious
/// "no response to identify" right after a successful read).
pub(crate) fn reident_with_retry(
    p: &mut dyn SerialPort,
    v: &Variant,
) -> Result<(String, Vec<u8>), String> {
    const ATTEMPTS: usize = 5;
    let mut last = String::from("no contact with radio");
    for attempt in 0..ATTEMPTS {
        let _ = p.clear(ClearBuffer::All);
        match ident_radio_with(p, v.idents) {
            Ok(found) => return Ok(found),
            Err(e) => {
                last = e;
                if attempt + 1 < ATTEMPTS {
                    std::thread::sleep(Duration::from_millis(1500));
                }
            }
        }
    }
    Err(format!(
        "radio did not re-enter clone mode after the previous step ({last}). \
         If the radio rebooted out of clone mode, put it back in clone mode and retry."
    ))
}

/// Read one memory block. `first_command` skips the leading-ack read used for
/// the very first block after identify. Also the BTECH UV-5X3's block read
/// (`btech_uv5x3`): CHIRP's `baofeng_common._read_block` is this, byte for byte.
pub(crate) fn read_block(
    p: &mut dyn SerialPort,
    start: u16,
    size: u8,
    first_command: bool,
) -> Result<Vec<u8>, String> {
    let msg = [b'S', (start >> 8) as u8, (start & 0xFF) as u8, size];
    p.write_all(&msg).estr()?;

    if !first_command && read_byte(p)? != Some(0x06) {
        return Err(format!("radio refused block 0x{start:04x} (no ack)"));
    }

    let header = read_exact(p, 4)?;
    let cmd = header[0];
    let addr = u16::from_be_bytes([header[1], header[2]]);
    let length = header[3];
    if cmd != b'X' || addr != start || length != size {
        return Err(format!(
            "bad header for block 0x{start:04x}: cmd={cmd:#04x} addr={addr:#06x} len={length:#04x}"
        ));
    }

    let chunk = read_exact(p, size as usize)?;
    p.write_all(&[0x06]).estr()?;
    std::thread::sleep(Duration::from_millis(50));
    Ok(chunk)
}

/// Faithful port of `_do_download`. Returns the image buffer: ident prefix +
/// main 0x0000..0x1800, then the aux block for a radio that has one.
///
/// A radio without the aux block (CHIRP `_aux_block = False`, the UV-6) gets
/// CHIRP's other opening instead: one discarded read of block 0x0000, then the
/// main block, and no aux read at all. NOT hardware-confirmed for that path.
pub(crate) fn download(p: &mut dyn SerialPort, ident: &[u8], aux_block: bool) -> Result<Vec<u8>, String> {
    let mut data = ident.to_vec();

    if !aux_block {
        let _block0 = read_block(p, 0x0000, 0x40, true)?;
        let mut addr = 0x0000u16;
        while addr < 0x1800 {
            data.extend(read_block(p, addr, 0x40, false)?);
            addr += 0x40;
        }
        return Ok(data);
    }

    // Firmware-version probe (not appended): first read uses first_command=true.
    // block2[15] == 0xFF flags the known "dropped byte" issue, which changes how
    // the tail of the aux block must be read.
    let _block0 = read_block(p, 0x1E80, 0x40, true)?;
    let _block1 = read_block(p, 0x1EC0, 0x40, false)?;
    let block2 = read_block(p, 0x1FC0, 0x40, false)?;
    let dropped = block2.get(15) == Some(&0xFF);

    // Main block.
    let mut addr = 0x0000u16;
    while addr < 0x1800 {
        data.extend(read_block(p, addr, 0x40, false)?);
        addr += 0x40;
    }

    // Aux block.
    if dropped {
        let mut a = 0x1EC0u16;
        while a < 0x1FC0 {
            data.extend(read_block(p, a, 0x40, false)?);
            a += 0x40;
        }
        let mut a = 0x1FC0u16;
        while a < 0x2000 {
            data.extend(read_block(p, a, 0x10, false)?);
            a += 0x10;
        }
    } else {
        let mut a = 0x1EC0u16;
        while a < 0x2000 {
            data.extend(read_block(p, a, 0x40, false)?);
            a += 0x40;
        }
    }

    Ok(data)
}

// ============================================================
// Decoding (read-only sanity sample)
// ============================================================

/// One decoded channel row, shown to the user as a sanity sample after a
/// download or program pass.
#[derive(Serialize, PartialEq)]
pub struct DecodedChannel {
    pub index: usize,
    pub name: String,
    pub rx_mhz: f64,
    /// Human-readable tone summary decoded from the channel bytes, e.g.
    /// "T 88.5", "TSQL 100.0", "DTCS 023 N", "Cross Tone->DTCS", or "—".
    pub tone: String,
    /// "High", "Med" or "Low" (the radio's stored TX power level).
    pub power: String,
}

/// Decode programmed channels from an image for a sanity display. Empty slots
/// (first rxfreq byte 0xFF) are skipped.
#[cfg(test)]
pub(crate) fn decode_channels(image: &[u8]) -> Vec<DecodedChannel> {
    decode_channels_for(&UV5R, image)
}

/// [`decode_channels`] for any family member (power has three levels on some).
pub(crate) fn decode_channels_for(v: &Variant, image: &[u8]) -> Vec<DecodedChannel> {
    let mut out = Vec::new();
    for i in 0..CHANNEL_COUNT {
        let off = CHANNEL_BASE + i * ENTRY_LEN;
        if off + 4 > image.len() {
            break;
        }
        let rx = &image[off..off + 4];
        // Empty is the first byte alone, as both CHIRP drivers test it
        // (`get_raw()[:1] == b"\xff"`). A radio that deletes a memory may set
        // only that byte and leave the rest of the old record: CHIRP's
        // BF-A58S, UV-S9X3 and 5RX images hold `ff 25 89 25 …` in every unused
        // slot. None of Tim's 35 UV-5R backups has a slot like that, so on his
        // radio this is the same test as all four bytes 0xFF.
        if rx[0] == 0xFF {
            continue; // unprogrammed slot
        }
        let rx_mhz = lbcd_to_u32(rx) as f64 * 10.0 / 1_000_000.0;
        let name = decode_name(image, i);
        let rxtone = u16::from_le_bytes([image[off + 8], image[off + 9]]);
        let txtone = u16::from_le_bytes([image[off + 10], image[off + 11]]);
        let tone = decode_tone_summary(rxtone, txtone);
        let power = decode_power(v, image[off + 14]);
        out.push(DecodedChannel {
            index: i,
            name,
            rx_mhz,
            tone,
            power: power.to_string(),
        });
    }
    out
}

fn decode_name(image: &[u8], i: usize) -> String {
    let off = NAME_BASE + i * ENTRY_LEN;
    if off + NAME_LEN > image.len() {
        return String::new();
    }
    image[off..off + NAME_LEN]
        .iter()
        .take_while(|&&b| b != 0xFF && b != 0x00)
        .map(|&b| b as char)
        .collect::<String>()
        .trim_end()
        .to_string()
}

/// Little-endian BCD (CHIRP `lbcd`): byte[0] is the least-significant digit
/// pair; within a byte the high nibble is tens, low nibble is ones.
pub(crate) fn lbcd_to_u32(b: &[u8]) -> u32 {
    let mut v = 0u32;
    let mut mult = 1u32;
    for &byte in b {
        let lo = (byte & 0x0F) as u32;
        let hi = (byte >> 4) as u32;
        v += (hi * 10 + lo) * mult;
        mult *= 100;
    }
    v
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

// ============================================================
// Write / upload
// ============================================================

/// Build a backup `.img` filename like `uv5r-prewrite-weekend-trip-20260619-101530.img`.
/// `label` is a human name (codeplug or profile) slugged to a filesystem-safe,
/// lowercase, dash-separated form; an empty/symbol-only label is omitted so the
/// name falls back to `uv5r-{kind}-{stamp}.img`.
#[cfg(test)]
pub(crate) fn backup_filename(kind: &str, label: &str, stamp: &impl std::fmt::Display) -> String {
    backup_filename_for(&UV5R, kind, label, stamp)
}

/// [`backup_filename`] under the model's own prefix (`uv82-prewrite-….img`).
pub(crate) fn backup_filename_for(
    v: &Variant,
    kind: &str,
    label: &str,
    stamp: &impl std::fmt::Display,
) -> String {
    let prefix = v.file_prefix;
    let mut slug = String::new();
    let mut prev_dash = false;
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let slug: String = slug.trim_end_matches('-').chars().take(40).collect();
    if slug.is_empty() {
        format!("{prefix}-{kind}-{stamp}.img")
    } else {
        format!("{prefix}-{kind}-{slug}-{stamp}.img")
    }
}

/// Re-read the radio and compare the RAW bytes of the ranges this write pushed.
///
/// It used to compare `decode_channels(intended)` against `decode_channels(readback)`,
/// which only ever looked at rx frequency, name, tone and power inside the
/// channel array — so a wrong bandwidth, tx frequency, DTMF entry, power-on
/// message or band limit read back as "verified". `DecodedChannel` has no field
/// for most of those, so the comparison could not see them even in principle.
/// Comparing the written ranges byte-for-byte is the only comparison that can
/// fail for every byte the write claimed to place.
///
/// `written` must be exactly the ranges the caller uploaded: verifying a range
/// this write did NOT push compares the downloaded image against itself, which
/// is the failure this replaced. (#62)
///
/// Non-fatal by contract — every block was ack'd, so a mismatch is reported, not
/// thrown. NOT hardware-confirmed: if a UV-5R firmware massages any byte inside
/// these ranges on save, this will report it as a difference where the old
/// decode-level compare would have shrugged. The note names the address so that
/// case is diagnosable rather than mysterious.
pub(crate) fn verify_after_write(
    p: &mut dyn SerialPort,
    v: &Variant,
    intended: &[u8],
    written: &[WrittenRange],
) -> Result<(bool, Option<String>, Vec<DecodedChannel>), String> {
    std::thread::sleep(Duration::from_secs(1));
    let (_m, ident) = reident_with_retry(p, v)?;
    let readback = download(p, &ident, v.aux_block)?;
    let actual = decode_channels_for(v, &readback);
    let (ok, note) = compare_written(intended, &readback, written);
    Ok((ok, note, actual))
}

/// The pure half of [`verify_after_write`], so the comparison is testable
/// without a radio.
pub(crate) fn compare_written(
    intended: &[u8],
    readback: &[u8],
    written: &[WrittenRange],
) -> (bool, Option<String>) {
    let mut total = 0usize;
    let mut differing = 0usize;
    let mut first: Option<(u16, u8, u8)> = None;
    let mut unreadable: Option<u16> = None;

    for r in written {
        let len = r.len();
        if r.offset + len > intended.len() || r.offset + len > readback.len() {
            // The read-back is short — most often the aux block, which some
            // firmwares do not return. Say so instead of scoring it as a match.
            unreadable.get_or_insert(r.start);
            continue;
        }
        total += len;
        for i in 0..len {
            let (want, got) = (intended[r.offset + i], readback[r.offset + i]);
            if want != got {
                differing += 1;
                first.get_or_insert((r.start + i as u16, want, got));
            }
        }
    }

    if let Some((addr, want, got)) = first {
        return (
            false,
            Some(format!(
                "Read-back differs from what was written: {differing} of {total} bytes, \
                 first at radio address 0x{addr:04X} (wrote 0x{want:02X}, read back \
                 0x{got:02X}). The backup is saved if you need to revert."
            )),
        );
    }
    if let Some(addr) = unreadable {
        return (
            false,
            Some(format!(
                "Every byte the read-back covered matched, but the radio did not return \
                 the block holding radio address 0x{addr:04X}, so that range is \
                 unverified. Power-cycle the radio and use Download to confirm."
            )),
        );
    }
    if total == 0 {
        return (
            false,
            Some("Nothing was compared — no ranges were recorded as written.".to_string()),
        );
    }
    (true, None)
}

/// Overwrite the channel + name regions of `image` so each included channel
/// lands in its preserved slot and every other slot (codeplug gaps from excluded
/// channels, plus trailing memories) is cleared (0xFF = empty). The result makes
/// the radio match the codeplug exactly while keeping channel positions stable.
#[cfg(test)]
pub(crate) fn patch_image(image: &mut [u8], slots: &[SlotChannel]) {
    patch_image_for(&UV5R, &RadioModel::default(), image, slots)
}

/// [`patch_image`] for a family member. A channel the model can hear but not
/// transmit on (`ChannelFit::ReceiveOnly` — the GT-5R outside 144-148 and
/// 420-450) is written with the transmit frequency blank, CHIRP's `duplex =
/// "off"` (`txfreq` all 0xFF), rather than left able to key up out of band.
/// No UV-5R channel is ever receive-only: its seed has no separate RX bands.
pub(crate) fn patch_image_for(v: &Variant, model: &RadioModel, image: &mut [u8], slots: &[SlotChannel]) {
    // Index the included channels by their preserved slot.
    let mut assigned: Vec<Option<&SlotChannel>> = vec![None; CHANNEL_COUNT];
    for s in slots {
        if s.slot < CHANNEL_COUNT {
            assigned[s.slot] = Some(s);
        }
    }

    for (i, slot) in assigned.iter().enumerate() {
        let co = CHANNEL_BASE + i * ENTRY_LEN;
        let no = NAME_BASE + i * ENTRY_LEN;
        if let Some(s) = *slot {
            let rx_only = matches!(
                export::channel_fit(&s.channel, model),
                export::ChannelFit::ReceiveOnly(_)
            );
            image[co..co + ENTRY_LEN].copy_from_slice(&encode_channel_for(v, &s.channel, rx_only));
            // Names: write the 7 char cells; leave the trailing 9 bytes as read
            // (matches CHIRP, which only touches name[0..7]).
            image[no..no + NAME_LEN].copy_from_slice(&name_bytes(&s.name, v.name_len));
        } else {
            image[co..co + ENTRY_LEN].fill(0xFF);
            image[no..no + ENTRY_LEN].fill(0xFF);
        }
    }
}

/// Encode one 16-byte UV-5R channel block. Starts from a zeroed block (as CHIRP
/// does) then sets the defined fields.
#[cfg(test)]
fn encode_channel(c: &Channel) -> [u8; ENTRY_LEN] {
    encode_channel_for(&UV5R, c, false)
}

fn encode_channel_for(v: &Variant, c: &Channel, rx_only: bool) -> [u8; ENTRY_LEN] {
    let mut m = [0u8; ENTRY_LEN];

    m[0..4].copy_from_slice(&freq_to_lbcd(c.rx_freq));
    if rx_only {
        m[4..8].fill(0xFF); // CHIRP duplex "off": no transmit frequency
    } else {
        m[4..8].copy_from_slice(&freq_to_lbcd(export::tx_frequency(c)));
    }

    let (rxtone, txtone) = encode_tones(c);
    m[8..10].copy_from_slice(&rxtone.to_le_bytes());
    m[10..12].copy_from_slice(&txtone.to_le_bytes());

    // byte 12 (unused1:3, isuhf:1, scode:4) and byte 13 stay 0, as CHIRP leaves
    // them for a freshly written channel.

    // byte 14: low 2 bits = lowpower (0 = High/4W, 1 = Low/1W).
    m[14] = encode_power_for(v, c);

    // byte 15: bit6 = wide (FM=1, NFM=0), bit2 = scan (1 = include in scan).
    let wide: u8 = if c.mode.as_deref().map(|s| s.eq_ignore_ascii_case("NFM")) == Some(true) {
        0
    } else {
        1
    };
    m[15] = (wide << 6) | (1 << 2);

    m
}

/// 7-byte name cell: ASCII (uppercased), unused cells padded with 0xFF.
///
/// Upper case on every family member. CHIRP gives the UV-82 family an ASCII
/// charset with lower case, but Baofeng's own UV-82C and UV-82HP programmers
/// show only A-Z and 0-9: they displayed "Simplex" as `S` and an all-lower-case
/// name as blank (#168, the CPS check). Upper case is what both sources agree
/// every radio in the family can show.
///
/// `len` is the model's name length (7, or 6 on the UV-82WP and RT6): CHIRP
/// fills only that many cells, so the seventh of a six-character model is
/// left 0xFF, as on a blank slot.
fn name_bytes(name: &str, len: usize) -> [u8; NAME_LEN] {
    let mut out = [0xFFu8; NAME_LEN];
    for (i, ch) in name.to_uppercase().chars().take(len.min(NAME_LEN)).enumerate() {
        out[i] = if ch.is_ascii() { ch as u8 } else { 0xFF };
    }
    out
}

/// Encode RX/TX frequency (MHz) as the radio's little-endian BCD (freq/10 Hz).
pub(crate) fn freq_to_lbcd(mhz: f64) -> [u8; 4] {
    let mut value = (mhz * 100_000.0).round() as u32; // MHz -> units of 10 Hz
    let mut out = [0u8; 4];
    for b in out.iter_mut() {
        let lo = (value % 10) as u8;
        value /= 10;
        let hi = (value % 10) as u8;
        value /= 10;
        *b = (hi << 4) | lo;
    }
    out
}

/// byte 14 lowpower:2 — 0 = High (max), 1 = Low. The master DB power level is
/// radio-agnostic; for the (two-level) UV-5R only "Low" drops power. "Med" (4 W on
/// tri-power radios) equals the UV-5R's High (4 W), so it maps to High here.
/// Tri-power UV-5R variants (8 W high) aren't handled yet.
#[cfg(test)]
fn encode_power(c: &Channel) -> u8 {
    encode_power_for(&UV5R, c)
}

/// [`encode_power`] for a family member. A tri-power model (CHIRP
/// `UV5R_POWER_LEVELS3`) stores High 0, Med 1, Low 2; an unset or unknown level
/// is High, as on the UV-5R.
///
/// [`Power::HighLowAt2`] (CHIRP `_tri_band`) stores Low as 2 and anything else
/// as High 0, as `baofeng_common.set_memory` does.
fn encode_power_for(v: &Variant, c: &Channel) -> u8 {
    let p = c.power.as_deref().unwrap_or("");
    if p.eq_ignore_ascii_case("Low") {
        match v.power {
            Power::HighLow => 1,
            Power::HighMedLow | Power::HighLowAt2 => 2,
        }
    } else if v.power.has_med()
        && (p.eq_ignore_ascii_case("Med")
            || p.eq_ignore_ascii_case("Medium")
            || p.eq_ignore_ascii_case("Mid"))
    {
        1
    } else {
        0
    }
}

/// The stored `lowpower` bits as the app's power label.
fn decode_power(v: &Variant, byte14: u8) -> &'static str {
    match (byte14 & 0x03, v.power) {
        (0, _) => "High",
        (1, Power::HighMedLow) => "Med",
        (2, Power::HighMedLow | Power::HighLowAt2) => "Low",
        // CHIRP shows an out-of-range level as the first one; say Low for a
        // two-level radio's 1, and High for anything else unexplained.
        (1, Power::HighLow) => "Low",
        _ => "High",
    }
}

/// Encode the CTCSS uplink/downlink (TX/RX) tone as the radio's freq*10 value.
fn ctcss_val(t: Option<f64>) -> u16 {
    (t.unwrap_or(0.0) * 10.0).round() as u16
}

/// Encode a DTCS code string ("023") as the radio's 1-based UV5R_DTCS index
/// (0 if unknown/empty). Reverse polarity adds 0x69 (handled by the caller).
fn dtcs_val(code: &Option<String>) -> u16 {
    code.as_deref()
        .and_then(|s| s.trim().parse::<u16>().ok())
        .and_then(|n| UV5R_DTCS.iter().position(|&c| c == n))
        .map(|i| i as u16 + 1)
        .unwrap_or(0)
}

/// Split a cross-mode string ("DTCS->Tone") into (tx_mode, rx_mode). Empty sides
/// ("->Tone", "DTCS->") are allowed and decode to "".
fn parse_cross(cross_mode: &str) -> (&str, &str) {
    cross_mode.split_once("->").unwrap_or(("", ""))
}

/// (rxtone, txtone) ul16 pair, using the UV-5R tone encoding (ported from CHIRP
/// `uv5r.py`). tone_mode follows CHIRP's universal scheme:
///   off  -> both 0
///   Tone -> TX CTCSS (uplink) only, RX open
///   TSQL -> TX = RX CTCSS (downlink/ctone)
///   DTCS -> TX = RX DTCS (dcs_code), per-side polarity from dcs_polarity
///   Cross-> per-side: each side is Tone (uplink/downlink CTCSS), DTCS
///           (dcs_code TX / dcs_rx_code RX), or empty (open)
/// CTCSS stores freq*10 (>= 0x258); DTCS stores the 1-based index, +0x69 for
/// reverse polarity. Polarity[0] = TX, polarity[1] = RX.
pub(crate) fn encode_tones(c: &Channel) -> (u16, u16) {
    let pol = c.dcs_polarity.as_bytes();
    let tx_rev = pol.first() == Some(&b'R');
    let rx_rev = pol.get(1) == Some(&b'R');
    let rev = |v: u16, reverse: bool| if v != 0 && reverse { v + 0x69 } else { v };

    let mode = c.tone_mode.as_deref().unwrap_or("off");
    if mode.eq_ignore_ascii_case("Tone") {
        (0, ctcss_val(c.ctcss_uplink))
    } else if mode.eq_ignore_ascii_case("TSQL") {
        let t = ctcss_val(c.ctcss_downlink);
        (t, t)
    } else if mode.eq_ignore_ascii_case("DTCS") {
        let v = dtcs_val(&c.dcs_code);
        (rev(v, rx_rev), rev(v, tx_rev))
    } else if mode.eq_ignore_ascii_case("Cross") {
        let (txmode, rxmode) = parse_cross(&c.cross_mode);
        let tx = if txmode.eq_ignore_ascii_case("Tone") {
            ctcss_val(c.ctcss_uplink)
        } else if txmode.eq_ignore_ascii_case("DTCS") {
            rev(dtcs_val(&c.dcs_code), tx_rev)
        } else {
            0
        };
        let rx = if rxmode.eq_ignore_ascii_case("Tone") {
            ctcss_val(c.ctcss_downlink)
        } else if rxmode.eq_ignore_ascii_case("DTCS") {
            rev(dtcs_val(&c.dcs_rx_code), rx_rev)
        } else {
            0
        };
        (rx, tx)
    } else {
        (0, 0)
    }
}

/// Decode a single stored tone field (rxtone or txtone) into a human label.
/// 0/0xFFFF = open; >= 0x258 = CTCSS freq*10; otherwise a 1-based DTCS index
/// (1..=105 normal, 0x6A.. reverse, per CHIRP `uv5r.py`).
fn decode_tone_field(v: u16) -> String {
    if v == 0 || v == 0xFFFF {
        String::new()
    } else if v >= 0x258 {
        format!("{:.1}", v as f64 / 10.0)
    } else if v <= 105 {
        format!("D{:03} N", UV5R_DTCS[(v - 1) as usize])
    } else {
        let idx = (v.saturating_sub(0x6A)) as usize;
        let code = UV5R_DTCS.get(idx).copied().unwrap_or(0);
        format!("D{code:03} R")
    }
}

/// Build the read-back tone summary shown in the program-result table.
pub(crate) fn decode_tone_summary(rxtone: u16, txtone: u16) -> String {
    let tx = decode_tone_field(txtone);
    let rx = decode_tone_field(rxtone);
    match (tx.is_empty(), rx.is_empty()) {
        (true, true) => "—".to_string(),
        // TX CTCSS only -> Tone
        (false, true) if !tx.starts_with('D') => format!("T {tx}"),
        // both equal CTCSS -> TSQL
        (false, false) if tx == rx && !tx.starts_with('D') => format!("TSQL {tx}"),
        // both DTCS, same -> DTCS
        (false, false) if tx == rx && tx.starts_with('D') => format!("DTCS {}", &tx[1..]),
        // anything mixed -> show both sides
        _ => {
            let l = if tx.is_empty() { "off".into() } else { tx };
            let r = if rx.is_empty() { "off".into() } else { rx };
            format!("Cross {l}->{r}")
        }
    }
}

/// Buffer offset of a MAIN-block radio address: the image carries the 8-byte
/// ident prefix ahead of radio address 0x0000.
pub(crate) fn main_offset(addr: u16) -> usize {
    addr as usize + 8
}

/// Buffer offset of an AUX-block radio address. The aux block was read starting
/// at radio [`settings::AUX_RADIO_BASE`] and stored at [`settings::AUX_IMAGE_BASE`],
/// so it is NOT `addr + 8`.
pub(crate) fn aux_offset(addr: u16) -> usize {
    settings::AUX_IMAGE_BASE + (addr - settings::AUX_RADIO_BASE) as usize
}

/// One radio-address range a write actually pushed, paired with where its bytes
/// live in the image buffer. [`verify_after_write`] reads back exactly these and
/// nothing else — the point being that it can only claim to have verified bytes
/// this write put on the wire.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WrittenRange {
    /// Radio address range `[start, end)`, as sent.
    pub start: u16,
    pub end: u16,
    /// Buffer offset of `start` in a downloaded image.
    pub offset: usize,
}

impl WrittenRange {
    pub fn main((start, end): (u16, u16)) -> Self {
        Self { start, end, offset: main_offset(start) }
    }
    pub fn aux((start, end): (u16, u16)) -> Self {
        Self { start, end, offset: aux_offset(start) }
    }
    fn len(&self) -> usize {
        (self.end - self.start) as usize
    }
}

/// Upload one main-block radio-address range [start, end) in 0x10-byte blocks.
pub(crate) fn write_region(
    p: &mut dyn SerialPort,
    image: &[u8],
    start: u16,
    end: u16,
) -> Result<(), String> {
    let mut addr = start;
    while addr < end {
        let off = main_offset(addr);
        send_block(p, addr, &image[off..off + 0x10])?;
        addr += 0x10;
    }
    Ok(())
}

/// Upload one aux-block radio-address range [start, end) in 0x10-byte blocks.
/// The aux block was read starting at radio 0x1EC0 and stored at image 0x1808,
/// so the image offset is `0x1808 + (addr - 0x1EC0)` rather than `addr + 8`.
pub(crate) fn write_aux_region(
    p: &mut dyn SerialPort,
    image: &[u8],
    start: u16,
    end: u16,
) -> Result<(), String> {
    let mut addr = start;
    while addr < end {
        let off = aux_offset(addr);
        if off + 0x10 > image.len() {
            return Err(format!(
                "aux block 0x{addr:04x} is past the downloaded image (no aux data read)"
            ));
        }
        send_block(p, addr, &image[off..off + 0x10])?;
        addr += 0x10;
    }
    Ok(())
}

/// Write a single block: `X` + addr(BE u16) + len + data, then expect ack 0x06.
fn send_block(p: &mut dyn SerialPort, addr: u16, data: &[u8]) -> Result<(), String> {
    let mut msg = vec![b'X', (addr >> 8) as u8, (addr & 0xFF) as u8, data.len() as u8];
    msg.extend_from_slice(data);
    p.write_all(&msg).estr()?;
    std::thread::sleep(Duration::from_millis(50));
    if read_byte(p)? != Some(0x06) {
        return Err(format!("radio refused to accept block 0x{addr:04x}"));
    }
    Ok(())
}

/// Write a full image to an already-identified radio: CHIRP's main ranges
/// (channels, names, DTMF, settings) plus the aux ranges when the image carries
/// the aux block. This is the restore path — everything we ever touch is
/// written straight from the image.
pub(crate) fn upload_full_image(p: &mut dyn SerialPort, image: &[u8], aux: &[Range]) -> Result<(), String> {
    for &(start, end) in settings::SETTINGS_MAIN_RANGES {
        write_region(p, image, start, end)?;
    }
    // Aux ranges (`settings::aux_ranges`: none for a radio without the block,
    // the old band limits' longer range on pre-BFB291 firmware) only if the
    // image actually contains them.
    let aux_end = aux.iter().map(|r| aux_offset(r.1)).max().unwrap_or(0);
    if image.len() >= aux_end {
        for &(start, end) in aux {
            write_aux_region(p, image, start, end)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radios::driver::DriverCapabilities;

    /// #62: the old verification decoded both sides and compared the decode, so
    /// any byte `DecodedChannel` has no field for read back as "verified".
    /// Bandwidth is the plainest case — the struct has no bandwidth field at
    /// all, and `decoded_to_sample` hard-codes `mode: None`.
    #[test]
    fn verification_sees_a_byte_the_decode_cannot() {
        let mut intended = vec![0u8; FULL_IMAGE_LEN];
        // One programmed channel so the decode has something to look at.
        intended[CHANNEL_BASE..CHANNEL_BASE + 4].copy_from_slice(&[0x00, 0x20, 0x65, 0x14]);
        intended[NAME_BASE..NAME_BASE + 7].copy_from_slice(b"SIMPLEX");
        // Byte 15 of the record is `(wide << 6) | (1 << 2)` (see `encode_channel`).
        // Ask for NFM.
        intended[CHANNEL_BASE + 15] = 0x04;

        let mut readback = intended.clone();
        readback[CHANNEL_BASE + 15] = 0x44; // radio kept it wide

        // The decode is blind to it — this is what used to be compared.
        assert!(decode_channels(&intended) == decode_channels(&readback));

        let written = [WrittenRange::main(CHANNEL_ADDR), WrittenRange::main(NAME_ADDR)];
        let (ok, note) = compare_written(&intended, &readback, &written);
        assert!(!ok);
        let note = note.unwrap();
        assert!(note.contains("1 of 4096 bytes"), "{note}");
        // Radio address, not buffer offset: CHANNEL_BASE is 0x0008 in the buffer.
        assert!(note.contains("0x000F"), "{note}");
        assert!(note.contains("wrote 0x04, read back 0x44"), "{note}");
    }

    /// A clean write reports verified, and an unchanged range is not silently
    /// counted as one that was never written.
    #[test]
    fn verification_passes_only_when_every_written_byte_matches() {
        let image = vec![0x5Au8; FULL_IMAGE_LEN];
        let written = [
            WrittenRange::main(CHANNEL_ADDR),
            WrittenRange::main(NAME_ADDR),
            WrittenRange::aux(settings::SETTINGS_AUX_RANGES[0]),
        ];
        assert_eq!(compare_written(&image, &image, &written), (true, None));

        // An aux byte differs — the region the old decode never looked at.
        let mut readback = image.clone();
        let off = aux_offset(settings::SETTINGS_AUX_RANGES[0].0);
        readback[off] = 0x00;
        let (ok, note) = compare_written(&image, &readback, &written);
        assert!(!ok);
        assert!(note.unwrap().contains("0x1EE0"));

        // An aux-less read-back leaves that range unverified rather than passing.
        let short = image[..MIN_IMAGE_LEN].to_vec();
        let (ok, note) = compare_written(&image, &short, &written);
        assert!(!ok);
        assert!(note.unwrap().contains("did not return the block"));

        // And an empty written list never reports success.
        assert!(!compare_written(&image, &image, &[]).0);
    }

    /// #61: the restore path used to accept any file of at least 0x1808 bytes.
    /// `radio-backups/` sits right there in the picker holding TD-H3 images.
    #[test]
    fn restore_refuses_a_file_that_is_not_a_uv5r_image() {
        let ident = |mut v: Vec<u8>| {
            v[7] = IDENT_TERMINATOR;
            v
        };
        // The two real shapes pass.
        assert!(check_restore_image(&ident(vec![0u8; MIN_IMAGE_LEN])).is_ok());
        assert!(check_restore_image(&ident(vec![0u8; FULL_IMAGE_LEN])).is_ok());

        // A TD-H3 backup: 0x2008 bytes. Length is what separates the two — its
        // ident is NOT 0xDD-terminated (all 36 on the machine this was checked
        // on end `ff ff`), so 0xDD alone would not have caught it either way.
        let tdh3 = ident(vec![0u8; 0x2008]);
        let e = check_restore_image(&tdh3).unwrap_err();
        assert!(e.contains("8200 bytes"), "{e}");

        // The old check passed anything LONGER than the minimum, which is every
        // one of these.
        for len in [0x1809, 0x1947, 0x1949, 0x20000] {
            assert!(
                check_restore_image(&ident(vec![0u8; len])).is_err(),
                "0x{len:X} should be refused"
            );
        }
        // Too short, as before.
        assert!(check_restore_image(&[0u8; 16]).is_err());

        // Right length, no ident prefix.
        let e = check_restore_image(&vec![0u8; FULL_IMAGE_LEN]).unwrap_err();
        assert!(e.contains("does not start with a radio ident"), "{e}");
    }

    #[test]
    fn capabilities_derive_image_programmer_and_settings_read_write() {
        let caps = DriverCapabilities::of(&DRIVER);
        assert!(caps.program_image);
        assert!(caps.read_settings);
        // Settings go out inside the image `program_codeplug` uploads AND on
        // their own (s136), so the Program dialog's Profile option exists here
        // as on every cable radio that can write settings.
        assert!(caps.write_settings);
        assert!(!caps.write_channels);
        assert!(!caps.write_callsign_db);
        assert!(!caps.export);
        assert!(!caps.diagnostics);
        assert_eq!(DRIVER.key(), "baofeng_uv5r");
        assert_eq!(DRIVER.baud(), 9600);
    }

    #[test]
    fn build_image_patches_base_without_hardware() {
        let base = vec![0x00u8; MIN_IMAGE_LEN];
        let slots = vec![SlotChannel {
            slot: 0,
            name: "SIMPLEX".to_string(),
            channel: Channel {
                rx_freq: 146.520,
                mode: Some("FM".into()),
                ..Default::default()
            },
        }];
        let model = RadioModel::default();
        let image = DRIVER.build_image(&model, &slots, &base).unwrap();
        let decoded = decode_channels(&image);
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].name, "SIMPLEX");
        // A short base image is rejected, not sliced out of bounds.
        assert!(DRIVER.build_image(&model, &slots, &[0u8; 16]).is_err());
    }

    #[test]
    fn lbcd_decodes_known_frequency() {
        // 146.520 MHz -> freq/10 = 14_652_000 -> lbcd little-endian pairs.
        let bytes = [0x00u8, 0x20, 0x65, 0x14];
        assert_eq!(lbcd_to_u32(&bytes), 14_652_000);
        let mhz = lbcd_to_u32(&bytes) as f64 * 10.0 / 1_000_000.0;
        assert!((mhz - 146.520).abs() < 1e-6);
    }

    #[test]
    fn backup_filename_slugs_label() {
        assert_eq!(
            backup_filename("prewrite", "Weekend Trip!", &"20260619-101530"),
            "uv5r-prewrite-weekend-trip-20260619-101530.img"
        );
        // Collapses runs of symbols/spaces and trims trailing dashes.
        assert_eq!(
            backup_filename("settings", "  UV-5R / Home  ", &"S"),
            "uv5r-settings-uv-5r-home-S.img"
        );
        // Symbol-only label falls back to the unlabeled form.
        assert_eq!(
            backup_filename("prewrite", "!!!", &"S"),
            "uv5r-prewrite-S.img"
        );
    }

    #[test]
    fn empty_slots_are_skipped() {
        // A blank radio reads back as all-0xFF; every channel slot is empty.
        let img = vec![0xFFu8; 0x1808];
        assert!(decode_channels(&img).is_empty());
    }

    #[test]
    fn decodes_one_programmed_channel_with_name() {
        let mut img = vec![0xFFu8; 0x1808];
        // Channel 0 rxfreq = 146.520.
        img[CHANNEL_BASE..CHANNEL_BASE + 4].copy_from_slice(&[0x00, 0x20, 0x65, 0x14]);
        // Name 0 = "SIMPLEX".
        img[NAME_BASE..NAME_BASE + 7].copy_from_slice(b"SIMPLEX");
        let ch = decode_channels(&img);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].index, 0);
        assert_eq!(ch[0].name, "SIMPLEX");
        assert!((ch[0].rx_mhz - 146.520).abs() < 1e-6);
    }

    // ---- encoding ----

    #[test]
    fn freq_encodes_to_known_lbcd() {
        assert_eq!(freq_to_lbcd(146.520), [0x00, 0x20, 0x65, 0x14]);
        // Round-trips through the decoder.
        assert!((lbcd_to_u32(&freq_to_lbcd(446.000)) as f64 * 10.0 / 1e6 - 446.0).abs() < 1e-6);
    }

    #[test]
    fn tone_mode_is_tx_ctcss_only() {
        let c = Channel {
            tone_mode: Some("Tone".into()),
            ctcss_uplink: Some(100.0),
            ctcss_downlink: Some(88.5),
            ..Default::default()
        };
        // Tone: transmit uplink 100.0 (=1000), RX open.
        assert_eq!(encode_tones(&c), (0, 1000));
    }

    #[test]
    fn tsql_sets_both_sides_to_downlink() {
        let c = Channel {
            tone_mode: Some("TSQL".into()),
            ctcss_uplink: Some(100.0),
            ctcss_downlink: Some(88.5),
            ..Default::default()
        };
        // TSQL: both rx and tx use the downlink (ctone) 88.5 (=885).
        assert_eq!(encode_tones(&c), (885, 885));
    }

    #[test]
    fn dtcs_maps_to_code_index_with_polarity() {
        // 023 is the first code in UV5R_DTCS -> index 0 -> stored 1.
        let normal = Channel {
            tone_mode: Some("DTCS".into()),
            dcs_code: Some("023".into()),
            dcs_polarity: "NN".into(),
            ..Default::default()
        };
        assert_eq!(encode_tones(&normal), (1, 1));
        // Reverse polarity adds 0x69 (-> 0x6A) on the reversed side(s).
        let tx_rev = Channel {
            dcs_polarity: "RN".into(),
            ..normal.clone()
        };
        assert_eq!(encode_tones(&tx_rev), (1, 0x6A)); // (rx normal, tx reverse)
        let both_rev = Channel {
            dcs_polarity: "RR".into(),
            ..normal.clone()
        };
        assert_eq!(encode_tones(&both_rev), (0x6A, 0x6A));
    }

    #[test]
    fn cross_mode_picks_per_side_tone_or_dtcs() {
        // DTCS->Tone: TX uses dcs_code (023 -> 1), RX uses downlink CTCSS.
        let c = Channel {
            tone_mode: Some("Cross".into()),
            cross_mode: "DTCS->Tone".into(),
            dcs_code: Some("023".into()),
            dcs_rx_code: Some("025".into()),
            ctcss_uplink: Some(100.0),
            ctcss_downlink: Some(88.5),
            dcs_polarity: "NN".into(),
            ..Default::default()
        };
        // returns (rxtone, txtone): rx = 885 (downlink CTCSS), tx = 1 (DTCS 023).
        assert_eq!(encode_tones(&c), (885, 1));
    }

    #[test]
    fn power_low_sets_lowpower_bit() {
        let high = Channel {
            power: Some("High".into()),
            ..Default::default()
        };
        let low = Channel {
            power: Some("Low".into()),
            ..Default::default()
        };
        let unset = Channel::default();
        assert_eq!(encode_power(&high), 0);
        assert_eq!(encode_power(&low), 1);
        assert_eq!(encode_power(&unset), 0); // default -> High/max
        // "Med" (4W) maps to the UV-5R's High (4W).
        let med = Channel {
            power: Some("Med".into()),
            ..Default::default()
        };
        assert_eq!(encode_power(&med), 0);
    }

    #[test]
    fn tone_field_encode_decode_round_trip() {
        // Each stored value should decode back to a recognizable label.
        assert_eq!(decode_tone_field(0), "");
        assert_eq!(decode_tone_field(885), "88.5"); // CTCSS
        assert_eq!(decode_tone_field(1), "D023 N"); // DTCS normal, first code
        assert_eq!(decode_tone_field(0x6A), "D023 R"); // DTCS reverse, first code
        // Summary reconstruction of the universal modes.
        assert_eq!(decode_tone_summary(0, 1000), "T 100.0");
        assert_eq!(decode_tone_summary(885, 885), "TSQL 88.5");
        assert_eq!(decode_tone_summary(1, 1), "DTCS 023 N");
        assert_eq!(decode_tone_summary(885, 1), "Cross D023 N->88.5");
    }

    #[test]
    fn channel_encodes_freq_offset_and_flags() {
        // 145.310 MHz, -0.6 offset, NFM -> tx 144.710, narrow, scannable.
        let c = Channel {
            rx_freq: 145.310,
            duplex: Some("-".into()),
            offset: Some(0.6),
            mode: Some("NFM".into()),
            ..Default::default()
        };
        let m = encode_channel(&c);
        assert_eq!(&m[0..4], &freq_to_lbcd(145.310));
        assert_eq!(&m[4..8], &freq_to_lbcd(144.710));
        // byte15: wide(bit6)=0 for NFM, scan(bit2)=1 -> 0x04.
        assert_eq!(m[15], 0x04);
        // FM would set the wide bit.
        let fm = Channel {
            mode: Some("FM".into()),
            ..c.clone()
        };
        assert_eq!(encode_channel(&fm)[15], 0x44);
    }

    #[test]
    fn patch_writes_rows_and_clears_the_rest() {
        let mut img = vec![0x00u8; 0x1808];
        let slots = vec![SlotChannel {
            slot: 0,
            name: "SIMPLEX".to_string(),
            channel: Channel {
                rx_freq: 146.520,
                mode: Some("FM".into()),
                ..Default::default()
            },
        }];
        patch_image(&mut img, &slots);
        let decoded = decode_channels(&img);
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].name, "SIMPLEX");
        assert!((decoded[0].rx_mhz - 146.520).abs() < 1e-6);
        // Slot 1 was cleared to 0xFF (empty).
        assert!(img[CHANNEL_BASE + ENTRY_LEN..CHANNEL_BASE + 2 * ENTRY_LEN]
            .iter()
            .all(|&b| b == 0xFF));
    }

    #[test]
    fn patch_honors_slot_indices_and_clears_unassigned() {
        // patch_image writes each channel to its given slot and clears any slot
        // not assigned. (The resolver packs slots contiguously, but patch_image
        // must place channels by index and blank the rest regardless.)
        let mut img = vec![0x00u8; 0x1808];
        let slots = vec![
            SlotChannel {
                slot: 0,
                name: "A".into(),
                channel: Channel {
                    rx_freq: 146.520,
                    mode: Some("FM".into()),
                    ..Default::default()
                },
            },
            SlotChannel {
                slot: 2,
                name: "C".into(),
                channel: Channel {
                    rx_freq: 446.000,
                    mode: Some("FM".into()),
                    ..Default::default()
                },
            },
        ];
        patch_image(&mut img, &slots);
        let decoded = decode_channels(&img);
        assert_eq!(decoded.len(), 2);
        // Positions are preserved: A at memory 0, C at memory 2 (not compacted).
        assert_eq!(decoded[0].index, 0);
        assert_eq!(decoded[0].name, "A");
        assert_eq!(decoded[1].index, 2);
        assert_eq!(decoded[1].name, "C");
        // The gap at slot 1 is cleared to 0xFF (empty).
        assert!(img[CHANNEL_BASE + ENTRY_LEN..CHANNEL_BASE + 2 * ENTRY_LEN]
            .iter()
            .all(|&b| b == 0xFF));
    }

    #[test]
    fn names_uppercase_and_pad() {
        assert_eq!(&name_bytes("Simplex", 7), b"SIMPLEX");
        assert_eq!(name_bytes("CO", 7)[2..], [0xFF; 5]);
    }
    // ---- the Experimental family (#168) ----

    fn ch(power: &str) -> Channel {
        Channel { rx_freq: 146.520, power: Some(power.into()), ..Default::default() }
    }

    /// `baofeng_common`'s `_tri_band` models: High 0, Low 2, and Med (which they
    /// do not have) is High, as CHIRP's `set_memory` writes anything not Low.
    #[test]
    fn tri_band_wp970i_models_store_low_as_2() {
        let s9 = &crate::radios::baofeng_uvs9x3::BAOFENG_UVS9X3;
        assert_eq!(encode_power_for(s9, &ch("High")), 0);
        assert_eq!(encode_power_for(s9, &ch("Med")), 0);
        assert_eq!(encode_power_for(s9, &ch("Low")), 2);
        assert_eq!(decode_power(s9, 0), "High");
        assert_eq!(decode_power(s9, 2), "Low");
        assert_eq!(decode_power(s9, 1), "High");
    }

    /// The WP970I class's two-level models store power as Baofeng's WP970I /
    /// GT-3WP programmers do: High 0, Low 1 (CHIRP would write Low as 2, which
    /// those programmers show as HIGH). Med, which they do not offer, is High;
    /// a stored 2 reads as High, as the programmers show it.
    #[test]
    fn two_level_wp970i_models_store_power_as_the_vendor_cps_does() {
        for v in [
            &crate::radios::baofeng_bfa58::BAOFENG_BFA58,
            &crate::radios::baofeng_uv82wp::BAOFENG_UV82WP,
            &crate::radios::baofeng_gt3wp::BAOFENG_GT3WP,
            &crate::radios::retevis_rt6::RETEVIS_RT6,
            &crate::radios::baofeng_uv9r::BAOFENG_UV9R,
            &crate::radios::baofeng_uv9g::BAOFENG_UV9G,
        ] {
            assert_eq!(encode_power_for(v, &ch("High")), 0, "{}", v.key);
            assert_eq!(encode_power_for(v, &ch("Low")), 1, "{}", v.key);
            assert_eq!(encode_power_for(v, &ch("Med")), 0, "{}", v.key);
            assert_eq!(decode_power(v, 1), "Low", "{}", v.key);
            assert_eq!(decode_power(v, 2), "High", "{}", v.key);
        }
    }

    /// The UV-82WP and RT6 keep six characters, and the seventh cell blank.
    #[test]
    fn six_character_models_leave_the_seventh_cell_blank() {
        let wp = &crate::radios::baofeng_uv82wp::BAOFENG_UV82WP;
        let mut img = vec![0xFFu8; FULL_IMAGE_LEN];
        img[7] = 0xDD;
        let slot = SlotChannel { slot: 0, name: "Simplex".into(), channel: ch("High") };
        patch_image_for(wp, &RadioModel::default(), &mut img, &[slot]);
        assert_eq!(&img[NAME_BASE..NAME_BASE + 7], b"SIMPLE\xFF");
    }

    #[test]
    fn a_slot_is_empty_when_its_first_byte_is_ff() {
        // The pattern CHIRP's BF-A58S image holds in slots 23-127: only byte 0
        // cleared, the old record left behind.
        let mut img = vec![0xFFu8; FULL_IMAGE_LEN];
        img[7] = 0xDD;
        let stale = [0xFF, 0x25, 0x89, 0x25, 0x00, 0x25, 0x89, 0x25, 0, 0, 0, 0, 0, 0, 0, 0x44];
        img[CHANNEL_BASE..CHANNEL_BASE + ENTRY_LEN].copy_from_slice(&stale);
        let live = [0x00, 0x25, 0x21, 0x45, 0x00, 0x25, 0x21, 0x45, 0, 0, 0, 0, 0, 0, 0, 0x44];
        img[CHANNEL_BASE + ENTRY_LEN..CHANNEL_BASE + 2 * ENTRY_LEN].copy_from_slice(&live);
        let ch = decode_channels(&img);
        assert_eq!(ch.len(), 1);
        assert_eq!(ch[0].index, 1);
        assert!((ch[0].rx_mhz - 452.125).abs() < 1e-9);
    }

    /// CHIRP's `UV5R_POWER_LEVELS3` is High, Med, Low = 0, 1, 2; the UV-5R's
    /// two levels are unchanged by the variant plumbing.
    #[test]
    fn tri_power_models_store_high_med_low_as_0_1_2() {
        let hp = &crate::radios::baofeng_uv82hp::BAOFENG_UV82HP;
        assert_eq!(encode_power_for(hp, &ch("High")), 0);
        assert_eq!(encode_power_for(hp, &ch("Med")), 1);
        assert_eq!(encode_power_for(hp, &ch("Mid")), 1);
        assert_eq!(encode_power_for(hp, &ch("Low")), 2);
        assert_eq!(encode_power_for(hp, &Channel::default()), 0);
        for (b, label) in [(0, "High"), (1, "Med"), (2, "Low")] {
            assert_eq!(decode_power(hp, b), label);
        }
        // The two-level radios: Med is the UV-5R's High, as before.
        assert_eq!(encode_power_for(&UV5R, &ch("Med")), 0);
        assert_eq!(encode_power_for(&UV5R, &ch("Low")), 1);
        assert_eq!(decode_power(&UV5R, 1), "Low");
    }

    /// Upper case for every model: the vendor CPS shows nothing else.
    #[test]
    fn names_are_upper_case_on_every_family_member() {
        assert_eq!(&name_bytes("Simplex", 7), b"SIMPLEX");
    }

    /// The GT-5R transmits only on 144-148 / 420-450. A channel it can only
    /// hear goes out as CHIRP's duplex "off" — TX frequency all 0xFF — never as
    /// a memory that keys up out of band.
    #[test]
    fn a_gt5r_channel_outside_its_tx_bands_is_receive_only() {
        let gt = &crate::radios::baofeng_gt5r::BAOFENG_GT5R;
        let model = RadioModel {
            display_name: "Baofeng GT-5R".into(),
            driver_key: Some("baofeng_gt5r".into()),
            analog_capable: true,
            freq_min: Some(130.0),
            freq_max: Some(520.0),
            tx_bands: Some("[[144.0,148.0],[420.0,450.0]]".into()),
            rx_bands: Some("[[130.0,176.0],[400.0,520.0]]".into()),
            ..Default::default()
        };
        let slot = |slot, rx_freq| SlotChannel {
            slot,
            name: "X".into(),
            channel: Channel { rx_freq, mode: Some("FM".into()), ..Default::default() },
        };
        let mut img = vec![0u8; FULL_IMAGE_LEN];
        patch_image_for(gt, &model, &mut img, &[slot(0, 146.52), slot(1, 162.55)]);
        let rec = |i: usize| &img[CHANNEL_BASE + i * ENTRY_LEN..CHANNEL_BASE + (i + 1) * ENTRY_LEN];
        assert_eq!(&rec(0)[4..8], &freq_to_lbcd(146.52), "in band: transmits");
        assert_eq!(&rec(1)[0..4], &freq_to_lbcd(162.55));
        assert_eq!(&rec(1)[4..8], &[0xFF; 4], "NOAA weather: receive only");
    }

    /// A sibling's backup is the same shape as this model's own; its file name
    /// is the one thing that says which radio wrote it.
    #[test]
    fn a_restore_refuses_a_siblings_backup_by_name() {
        let uv82 = &crate::radios::baofeng_uv82::BAOFENG_UV82;
        let hp = &crate::radios::baofeng_uv82hp::BAOFENG_UV82HP;
        assert!(check_restore_file_name_for(uv82, "uv82-prewrite-20261130-101010.img").is_ok());
        let e = check_restore_file_name_for(uv82, "uv82hp-prewrite-20261130-101010.img").unwrap_err();
        assert!(e.contains("UV-82HP"), "{e}");
        assert!(check_restore_file_name_for(hp, "uv82-prewrite-x.img").is_err());
        assert!(check_restore_file_name_for(&UV5R, "uv82x3-settings-x.img").is_err());
        // Not one of ours: a CHIRP image, a renamed file.
        assert!(check_restore_file_name_for(uv82, "Baofeng_UV-82.img").is_ok());
        assert!(check_restore_file_name_for(&UV5R, "uv5r-prewrite-x.img").is_ok());
        // Download and settings-read backups are named by the command layer
        // with the driver key, and are refused the same way.
        let e = check_restore_file_name_for(uv82, "baofeng_uv82hp-20261130-101010.img").unwrap_err();
        assert!(e.contains("UV-82HP"), "{e}");
        assert!(check_restore_file_name_for(uv82, "baofeng_uv82-settings-20261130-101010.img").is_ok());
        assert!(check_restore_file_name_for(hp, "baofeng_uv82hp-20261130-101010.img").is_ok());
        assert!(check_restore_file_name_for(&UV5R, "baofeng_uv5r-20261130-101010.img").is_ok());
        assert!(check_restore_file_name_for(&UV5R, "radioddity_uv5g-20261130-101010.img").is_err());
        assert_eq!(backup_filename_for(hp, "prewrite", "", &"S"), "uv82hp-prewrite-S.img");
    }

    /// Every family member is its own registered driver, Experimental except
    /// the UV-5R, with a unique key and a unique backup prefix.
    #[test]
    fn every_family_member_is_registered_with_its_own_key_and_prefix() {
        let family: Vec<&Variant> = crate::radios::registry::all_drivers()
            .iter()
            .filter_map(|d| FAMILY.iter().find(|v| v.key == d.key()).copied())
            .collect();
        assert_eq!(family.len(), FAMILY.len(), "each variant has a registry entry");
        for v in FAMILY {
            let d = crate::radios::registry::driver_for_key(v.key).unwrap();
            assert_eq!(d.display_name(), v.display_name);
            assert_eq!(d.hardware_verified(), v.key == "baofeng_uv5r", "{}", v.key);
            assert!(FAMILY_PREFIXES.iter().any(|(p, _)| *p == v.file_prefix), "{}", v.key);
            assert!(FAMILY_PREFIXES.iter().any(|(p, _)| *p == v.key), "{}", v.key);
        }
        let mut prefixes: Vec<_> = FAMILY.iter().map(|v| v.file_prefix).collect();
        prefixes.sort();
        prefixes.dedup();
        assert_eq!(prefixes.len(), FAMILY.len());
    }

    const FAMILY: [&Variant; 8] = [
        &UV5R,
        &crate::radios::baofeng_uv82::BAOFENG_UV82,
        &crate::radios::baofeng_uv82hp::BAOFENG_UV82HP,
        &crate::radios::radioddity_uv82x3::RADIODDITY_UV82X3,
        &crate::radios::baofeng_bff8hp::BAOFENG_BFF8HP,
        &crate::radios::baofeng_uv6::BAOFENG_UV6,
        &crate::radios::baofeng_gt5r::BAOFENG_GT5R,
        &crate::radios::radioddity_uv5g::RADIODDITY_UV5G,
    ];
}
