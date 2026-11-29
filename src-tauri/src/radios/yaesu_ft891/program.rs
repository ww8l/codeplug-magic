//! Codeplug → target image, and image → the download sanity sample.

use super::image::Ft891Image;
use super::memory::{decode_channel, encode_channel, mode_text, mt_set, CHANNEL_COUNT};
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
/// A channel the radio cannot hold — an offset or DCS polarity other than the
/// radio's single setting for it, a split, a shift off 10 m / 6 m — is SKIPPED
/// with its reason and its slot left empty in the target, rather than refusing
/// the whole codeplug (review finding: one 6 m repeater at -0.5 MHz blocked a
/// whole program). Only structural problems (capacity) are errors.
pub(crate) fn build_image(
    model: &RadioModel,
    channels: &[SlotChannel],
    base: &Ft891Image,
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
    }
    for sc in channels {
        if sc.slot >= capacity {
            return Err(format!(
                "channel \"{}\" resolved to memory {} — beyond the radio's {capacity}.",
                sc.name,
                sc.slot + 1
            ));
        }
        let was = base.memory(sc.slot)?;
        let m = match encode_channel(&sc.channel, &sc.name, was.as_ref(), &menus) {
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
    }
    Ok((out, skipped))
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
