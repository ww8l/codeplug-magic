//! Kenwood TH-D75 running **OpenD74** (`driver_key = "kenwood_thd75_opend74"`) — Experimental.
//!
//! OpenD74 (<https://github.com/arodland/OpenD74>, branch `d75-aprs-kiss`) adds
//! DMR, System Fusion, NXDN and P25 to the TH-D75. The radio and its `.d75` file
//! are the stock ones, so everything here goes through `radios/kenwood_thd75`;
//! this module only turns channels the stock radio has no word for into memories
//! OpenD74 understands.
//!
//! OpenD74 has no DMR memory mode. It reads three things off an ordinary memory
//! (`dmr/arm/urparse.h` and `callerid.c` there):
//!
//! | on the radio | means |
//! |---|---|
//! | mode DV or DR, UR call `TG91`, `T91/1`, `PC9990`, `P1234567` | DMR group / private call, timeslot 2 unless `/1` |
//! | mode DV or DR, UR call `YSF` | System Fusion, V/D mode 2 |
//! | `CCn` as a word in the memory **name** | DMR color code; none means 1 |
//!
//! So a DMR channel becomes one DV memory per talkgroup, which is the expansion
//! the DMR radios already get. A D-STAR channel whose *Your Callsign* is itself a
//! target (`P2510`, `NX202`) works too, which is how NXDN and P25 are reached:
//! the channel library has no talkgroup for either.
//!
//! The codeplug goes out over the radio's own USB port (`usb.rs`) or into a
//! `.d75` on its microSD card; both run the same encoder.
//!
//! What cannot be said in 8 characters is left out and reported, never rounded to
//! a different call.

use crate::commands::export::{expanded_names, ExpandedChannel};
use crate::models::{Channel, RadioModel};
use crate::radios::driver::{
    CardSettingsWriter, CodeplugExporter, CodeplugProgrammer, ExportRequest, ImageReader,
    ImageRestorer, RadioDriver, RadioIdentity, SettingsReader, SettingsWriter,
};
use crate::radios::kenwood_thd75::{self as stock, memory};
use crate::util::pack_dstar_call;

mod settings;
pub(crate) mod usb;

pub(crate) struct KenwoodThd75OpenD74;

pub(crate) static DRIVER: KenwoodThd75OpenD74 = KenwoodThd75OpenD74;

/// The UR field, and so every target, is this long.
const UR_LEN: usize = 8;
/// OpenD74's color code for a memory with no `CCn` in its name.
const DEFAULT_CC: i64 = 1;
/// The largest DMR ID, 24 bits, less the reserved all-ones.
const MAX_DMR_ID: i64 = 16_777_215;
/// An FM memory whose name starts with one of these is digital receive only.
const NAME_PREFIXES: [&str; 5] = ["DMR", "YSF", "NXDN", "M17", "P25"];

impl RadioDriver for KenwoodThd75OpenD74 {
    fn analog_modes(&self) -> &'static [&'static str] {
        stock::DRIVER.analog_modes()
    }

    fn key(&self) -> &'static str {
        "kenwood_thd75_opend74"
    }

    fn display_name(&self) -> &'static str {
        "Kenwood TH-D75 (OpenD74)"
    }

    fn hardware_verified(&self) -> bool {
        false
    }

    fn baud(&self) -> u32 {
        9600
    }

    fn identify(&self, port: &str) -> Result<RadioIdentity, String> {
        usb::connect(port).map(|(_, ident)| ident)
    }

    fn connection_hint(&self) -> Option<&'static str> {
        Some(
            "Use the radio's own USB-C port, with menu 980 (USB Function) set to COM. Leave the \
             cable in until the write has been verified.",
        )
    }

    fn unstorable_channel(&self, channel: &Channel) -> Option<String> {
        channel
            .mode
            .as_deref()
            .is_some_and(|m| m.eq_ignore_ascii_case("YSF-VW"))
            .then(|| "OpenD74 only has Fusion's narrow voice mode (DN), not full-rate VW".into())
    }

    fn as_image_reader(&self) -> Option<&dyn ImageReader> {
        Some(self)
    }

    fn as_image_restorer(&self) -> Option<&dyn ImageRestorer> {
        Some(self)
    }

    fn as_settings_reader(&self) -> Option<&dyn SettingsReader> {
        Some(self)
    }

    fn as_settings_writer(&self) -> Option<&dyn SettingsWriter> {
        Some(self)
    }

    fn as_codeplug_programmer(&self) -> Option<&dyn CodeplugProgrammer> {
        Some(self)
    }

    fn as_codeplug_exporter(&self) -> Option<&dyn CodeplugExporter> {
        Some(self)
    }
}

/// The UR call for a DMR talkgroup, or why there is none.
///
/// The long form (`TG`, `PC`) where it fits, because it is what the operator
/// reads on the radio. OpenD74 also takes a bare `T` and `P`, which buys the
/// character a 7-digit ID needs. `P25…` is P25 rather than a private call, so
/// those IDs have only the long form.
fn dmr_ur(number: i64, private: bool, timeslot: i64) -> Result<String, String> {
    if !(1..=MAX_DMR_ID).contains(&number) {
        return Err(format!("{number} is not a DMR ID"));
    }
    let slot = match timeslot {
        1 => "/1",
        2 => "",
        n => return Err(format!("there is no timeslot {n}")),
    };
    let (long, short) = if private { ("PC", "P") } else { ("TG", "T") };
    [long, short]
        .iter()
        .map(|p| format!("{p}{number}{slot}"))
        .find(|ur| ur.len() <= UR_LEN && !ur.starts_with("P25"))
        .ok_or_else(|| {
            format!(
                "{long}{number} on timeslot {timeslot} does not fit the radio's {UR_LEN}-character \
                 UR call"
            )
        })
}

/// Whether OpenD74 reads this UR call as one of its modes, not as D-STAR.
/// `parse_ur` in its `urparse.h`; M17 is absent because the D75 build has none.
fn is_target(ur: &str) -> bool {
    let number = |s: &str, max: i64| {
        !s.is_empty()
            && s.bytes().all(|b| b.is_ascii_digit())
            && s.parse::<i64>().is_ok_and(|n| n <= max)
    };
    let positive = |s: &str, max: i64| number(s, max) && s.bytes().any(|b| b != b'0');
    if let Some(r) = ur.strip_prefix('U') {
        return positive(r, MAX_DMR_ID);
    }
    if let Some(r) = ur.strip_prefix("P25").filter(|r| !r.is_empty()) {
        return number(r, 65_535);
    }
    if let Some(r) = ur.strip_prefix("YSF") {
        return r.is_empty() || number(r, 99);
    }
    if let Some(r) = ur.strip_prefix("NX") {
        let r = r.strip_prefix("PC").unwrap_or(r);
        let (id, ran) = r.split_once('/').unwrap_or((r, "1"));
        return positive(id, 65_535) && number(ran, 63);
    }
    let Some(r) = ur
        .strip_prefix("TG")
        .or_else(|| ur.strip_prefix("PC"))
        .or_else(|| ur.strip_prefix('T'))
        .or_else(|| ur.strip_prefix('P'))
    else {
        return false;
    };
    let id = r.strip_suffix("/1").or_else(|| r.strip_suffix("/2")).unwrap_or(r);
    positive(id, MAX_DMR_ID)
}

/// The color code OpenD74 finds in a memory name: the first `CC` + 1–2 digits
/// at the start or after a space. Its `name_cc`, quirks included, because a
/// repeater whose own name happens to hold such a word would be keyed up on it.
fn name_cc(name: &str) -> Option<i64> {
    let b = name.as_bytes();
    let digit = |i: usize| b.get(i).filter(|c| c.is_ascii_digit()).map(|c| i64::from(c - b'0'));
    for i in 0..b.len() {
        if (i > 0 && b[i - 1] != b' ') || !b[i..].get(..2).is_some_and(|w| w.eq_ignore_ascii_case(b"CC")) {
            continue;
        }
        let Some(first) = digit(i + 2) else { continue };
        let n = digit(i + 3).map_or(first, |second| first * 10 + second);
        return (n <= 15).then_some(n);
    }
    None
}

/// `name` with the color code in it, within the radio's 16 characters. `name`
/// already leaves room for the tag; see [`translate`].
fn with_cc(name: &str, cc: i64) -> String {
    match name_cc(name) {
        Some(n) if n == cc => name.to_string(),
        None if cc == DEFAULT_CC => name.to_string(),
        None => format!("{name} CC{cc}"),
        // A different code is already there and the first one wins, so go first.
        Some(_) => format!("CC{cc} {name}").chars().take(memory::MAX_NAME).collect(),
    }
}

/// A channel as the stock writer should see it, and whether it is one of
/// OpenD74's modes.
type Memory = (ExpandedChannel, bool);

/// The channels as the stock writer should see them, and a note for everything
/// left out or worth knowing.
fn translate(
    channels: &[&ExpandedChannel],
    model: &RadioModel,
) -> Result<(Vec<Memory>, Vec<String>), String> {
    let mut notes = Vec::new();
    let mut kept: Vec<(&ExpandedChannel, Option<String>)> = Vec::new();
    for &ec in channels {
        let c = &ec.channel;
        let label = c.name_long.as_deref().or(c.name_short.as_deref()).unwrap_or("unnamed channel");
        let ur = match c.mode.as_deref().unwrap_or("FM").to_uppercase().as_str() {
            "DMR" => {
                let Some(tg) = ec.tg_number else {
                    notes.push(format!("{label} (a DMR channel needs a talkgroup)"));
                    continue;
                };
                let private = ec
                    .tg_call_type
                    .as_deref()
                    .is_some_and(|t| t.to_ascii_lowercase().starts_with("private"));
                if let Some(cc) = c.dmr_color_code.filter(|cc| !(0..=15).contains(cc)) {
                    notes.push(format!("{label} (there is no color code {cc})"));
                    continue;
                }
                match dmr_ur(tg, private, ec.timeslot.unwrap_or(2)) {
                    Ok(ur) => Some(ur),
                    Err(why) => {
                        notes.push(format!("{label} ({why})"));
                        continue;
                    }
                }
            }
            "YSF" => Some("YSF".to_string()),
            _ => {
                // Typed by hand, so it can be too long; the stock writer cuts it,
                // and `NXPC41280` cut to eight is a call to unit 4128.
                let typed = c.dstar_ur_call.as_deref().unwrap_or_default().trim();
                if memory::is_dv(ec) && typed.len() > UR_LEN && is_target(&pack_dstar_call(typed)) {
                    notes.push(format!(
                        "{label} ({typed} does not fit the radio's {UR_LEN}-character UR call)"
                    ));
                    continue;
                }
                None
            }
        };
        kept.push((ec, ur));
    }

    // Names are made unique with the tag's room already set aside. Doing it the
    // other way round would let the shortening cut the color code off, and the
    // radio would transmit on 1 without a word.
    let is_dmr = |ec: &ExpandedChannel| ec.tg_number.is_some();
    let room = |ec: &ExpandedChannel| match ec.channel.dmr_color_code {
        Some(cc) if is_dmr(ec) && cc != DEFAULT_CC => memory::MAX_NAME - format!(" CC{cc}").len(),
        _ => memory::MAX_NAME,
    };
    let mut names = vec![String::new(); kept.len()];
    for width in (0..=memory::MAX_NAME).rev() {
        let at: Vec<usize> = (0..kept.len()).filter(|&i| room(kept[i].0) == width).collect();
        let narrow = RadioModel { max_name_length: Some(width as i64), ..model.clone() };
        for (&i, name) in at.iter().zip(expanded_names(at.iter().map(|&i| kept[i].0), &narrow)) {
            names[i] = name;
        }
    }

    let mut out = Vec::with_capacity(kept.len());
    for ((ec, ur), mut name) in kept.into_iter().zip(names) {
        let mut e = ec.clone();
        let mut target = false;
        if let Some(ur) = ur {
            if is_dmr(ec) {
                let cc = ec.channel.dmr_color_code.unwrap_or(DEFAULT_CC);
                name = with_cc(&name, cc);
                if name_cc(&name).unwrap_or(DEFAULT_CC) != cc {
                    return Err(format!("Could not fit color code {cc} into the name {name:?}."));
                }
            }
            target = true;
            e.channel.mode = Some("DSTAR".into());
            // The digital modes have no squelch tone, and a DV memory that is not
            // working a D-STAR repeater carries DIRECT in both.
            e.channel.tone_mode = None;
            e.channel.dstar_ur_call = Some(ur);
            e.channel.dstar_rpt1 = Some("DIRECT".into());
            e.channel.dstar_rpt2 = Some("DIRECT".into());
        } else if memory::is_dv(ec) {
            let ur = pack_dstar_call(ec.channel.dstar_ur_call.as_deref().unwrap_or_default());
            target = is_target(&ur);
        } else if let Some(p) = NAME_PREFIXES.iter().find(|p| {
            name.get(..p.len()).is_some_and(|start| start.eq_ignore_ascii_case(p))
        }) {
            // Legitimate as a receive-only digital memory, so it is not renamed.
            notes.push(format!(
                "analog receive on {name} (OpenD74 reads a name starting with {p} as digital only; \
                 rename it if it is an analog channel)"
            ));
        }
        e.channel.name_long = Some(name.clone());
        e.channel.name_short = Some(name);
        e.tg_label = None;
        out.push((e, target));
    }
    Ok((out, notes))
}

/// Write the codeplug into `body`; the notes are what the operator should hear.
fn write(
    body: &mut [u8],
    req: &ExportRequest,
) -> Result<(usize, Vec<String>), String> {
    let (channels, notes) = translate(req.channels, req.model)?;
    let refs: Vec<&ExpandedChannel> = channels.iter().map(|(e, _)| e).collect();
    let written = memory::write_memories(body, &refs, req.groups, req.model)?;
    for (slot, (_, target)) in channels.iter().enumerate() {
        if *target {
            memory::set_plain_dv(body, slot);
        }
    }
    Ok((written, notes))
}

impl CodeplugExporter for KenwoodThd75OpenD74 {
    fn export_format(&self) -> &'static str {
        "kenwood_thd75_opend74_sd"
    }

    fn target_extensions(&self) -> &'static [&'static str] {
        stock::DRIVER.target_extensions()
    }

    fn resolve_target(&self, path: &str) -> Result<String, String> {
        stock::DRIVER.resolve_target(path)
    }

    fn export(&self, path: &str, req: &ExportRequest) -> Result<usize, String> {
        self.export_noting(path, req).map(|(n, _)| n)
    }

    fn export_noting(&self, path: &str, req: &ExportRequest) -> Result<(usize, Vec<String>), String> {
        let mut notes = Vec::new();
        let written = memory::patch_d75(path, |file| {
            let (written, n) = write(file.body_mut(), req)?;
            notes = n;
            memory::apply_profile(file, req)?;
            Ok(written)
        })?;
        Ok((written, notes))
    }

    fn as_card_settings_writer(&self) -> Option<&dyn CardSettingsWriter> {
        Some(self)
    }
}

impl CardSettingsWriter for KenwoodThd75OpenD74 {
    fn export_settings(
        &self,
        path: &str,
        settings: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<usize, String> {
        stock::DRIVER.export_settings(path, settings)
    }
}

#[cfg(test)]
mod tests;
