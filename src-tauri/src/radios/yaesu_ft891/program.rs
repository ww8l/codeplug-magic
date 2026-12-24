//! Codeplug → target image, and image → the download sanity sample.

use std::collections::HashMap;

use super::image::Ft891Image;
use super::memory::{decode_channel, encode_channel, mode_text, mt_set, pad_tag, Ft891Memory, CHANNEL_COUNT};
use super::options::{self, Choices};
use super::session::tone_answers;
use crate::commands::export::SlotChannel;
use crate::models::RadioModel;
use crate::radios::driver::{DecodedChannelSample, SkippedChannel};

/// Patch `channels` into `base` (a backup read off the radio in this session)
/// and return the image the radio should hold.
///
/// Full replace of memories 001-099: a slot the codeplug does not fill becomes
/// empty in the target. ⚠ CAT cannot erase a memory, so the write reports such
/// slots instead of clearing them. Menus are carried through untouched.
///
/// `choices` are the codeplug's per-channel memory options, by channel id.
///
/// A channel the radio cannot hold — an offset or DCS polarity other than the
/// radio's single setting for it, a split, a shift off 10 m / 6 m — is SKIPPED
/// with its reason and its slot left empty in the target, rather than refusing
/// the whole codeplug (review finding: one 6 m repeater at -0.5 MHz blocked a
/// whole program). Only structural problems (capacity) are errors.
pub(crate) fn build_image(
    model: &RadioModel,
    channels: &[SlotChannel],
    base: &Ft891Image,
    choices: &HashMap<i64, Choices>,
) -> Result<(Ft891Image, Vec<SkippedChannel>), String> {
    let capacity = model
        .memory_channels
        .map(|n| (n as usize).min(CHANNEL_COUNT))
        .unwrap_or(CHANNEL_COUNT);
    if channels.len() > capacity {
        return Err(format!(
            "Codeplug has {} programmable channels, but the radio holds only {capacity}.",
            channels.len()
        ));
    }
    let menus = base.radio_menus();
    let mut skipped = Vec::new();
    let mut out = base.clone();
    for slot in 0..CHANNEL_COUNT {
        out.memories.insert(slot, None);
        out.tones.remove(&slot);
        out.options.remove(&slot);
    }
    let held = (0..CHANNEL_COUNT).map(|s| base.memory(s)).collect::<Result<Vec<_>, _>>()?;
    for sc in channels {
        if sc.slot >= capacity {
            return Err(format!(
                "channel \"{}\" resolved to memory {} — beyond the radio's {capacity}.",
                sc.name,
                sc.slot + 1
            ));
        }
        let m = encode_channel(&sc.channel, &sc.name, memory_before(&held, sc, channels), &menus).and_then(|mut m| {
            if let Some(c) = choices.get(&sc.channel.id) {
                options::apply(&mut m, c)?;
            }
            Ok(m)
        });
        let m = match m {
            Ok(m) => m,
            Err(e) => {
                skipped.push(SkippedChannel {
                    name: sc.name.clone(),
                    reason: format!("{:.4} MHz, memory {:03}: {e}", sc.channel.rx_freq, sc.slot + 1),
                });
                continue;
            }
        };
        out.memories.insert(sc.slot, Some(mt_set(sc.slot, &m)));
        out.tones.insert(sc.slot, tone_answers(&m.tone));
        out.options.insert(sc.slot, m.opts.answers());
    }
    Ok((out, skipped))
}

/// The memory `sc` was in before this write, whose radio-side state it keeps. It
/// may have moved: one channel added at the top shifts every other down a slot.
///
/// Frequency and mode alone do not name a channel (two repeaters share 29.68 FM),
/// so a memory with its tag wins; its own slot under another tag is a rename,
/// unless that tag is another channel's in this codeplug.
fn memory_before<'a>(
    held: &'a [Option<Ft891Memory>],
    sc: &SlotChannel,
    channels: &[SlotChannel],
) -> Option<&'a Ft891Memory> {
    let key = |c: &SlotChannel| {
        let mode = c.channel.mode.as_deref().unwrap_or("FM").to_ascii_uppercase();
        ((c.channel.rx_freq * 1e6).round() as u32, mode, pad_tag(&c.name))
    };
    let (hz, mode, tag) = key(sc);
    let here = held.get(sc.slot).and_then(|m| m.as_ref());
    let tagged = |m: &&Ft891Memory| m.holds(hz, &mode) && m.tag == tag;
    if let Some(m) = here.filter(tagged).or_else(|| held.iter().flatten().find(tagged)) {
        return Some(m);
    }
    here.filter(|m| {
        !m.holds(hz, &mode)
            || !channels.iter().any(|o| {
                let (ohz, omode, otag) = key(o);
                o.slot != sc.slot && m.holds(ohz, &omode) && m.tag == otag
            })
    })
}

/// The memories an image holds, for the "is this read real?" table.
pub(crate) fn decode_sample(img: &Ft891Image) -> Vec<DecodedChannelSample> {
    (0..CHANNEL_COUNT)
        .filter_map(|slot| img.memory(slot).ok().flatten().map(|m| (slot, m)))
        .map(|(slot, m)| {
            let c = decode_channel(&m, img.band_offset_mhz(m.freq_hz));
            let shift = match (m.shift, c.offset) {
                ('1', Some(o)) => format!("+{o:.3}"),
                ('2', Some(o)) => format!("−{o:.3}"),
                ('1', None) => "+".into(),
                ('2', None) => "−".into(),
                _ => String::new(),
            };
            let tone = match c.tone_mode.as_deref() {
                Some("Tone") => format!("T {:.1}", c.ctcss_uplink.unwrap_or(0.0)),
                Some("TSQL") => format!("TSQL {:.1}", c.ctcss_downlink.unwrap_or(0.0)),
                Some("DTCS") => format!("DTCS {}", c.dcs_code.clone().unwrap_or_default()),
                _ => "—".to_string(),
            };
            DecodedChannelSample {
                index: slot + 1,
                name: m.tag.trim_end().to_string(),
                rx_mhz: c.rx_freq,
                shift: Some(shift),
                tone,
                // No per-memory power: RF power is a menu per band and mode (16-01…16-06).
                power: "—".to_string(),
                mode: Some(mode_text(m.mode).to_string()),
            }
        })
        .collect()
}
