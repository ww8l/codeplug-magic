//! Codeplug → image, and image → the download sanity sample.

use super::layout::{Layout, CHANNEL_COUNT};
use super::memory::{
    decode_channel, encode_channel, existing_memory, hide_memory, is_visible, mode_text,
    read_memory, store_memory, tag_text,
};
use crate::commands::export::SlotChannel;
use crate::models::RadioModel;
use crate::radios::driver::DecodedChannelSample;

/// Patch `channels` into `base` (an image just read off the radio) and return
/// the image to write.
///
/// Full replace of the 200 regular memories: every slot the codeplug does not
/// fill is hidden, the way the radio erases one (record and filled bit kept).
/// PMS edges, VFOs, HOME, QMB, the 60 m channels and every setting go back
/// exactly as they came.
///
/// Every channel is encoded before a byte changes, so a codeplug with one
/// channel the radio cannot hold is refused whole, naming it, rather than half
/// applied.
pub(crate) fn build_image(
    layout: &Layout,
    model: &RadioModel,
    channels: &[SlotChannel],
    base: &[u8],
) -> Result<Vec<u8>, String> {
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
    // CHIRP: "if you upload an empty image you can brick your radio".
    if !channels.iter().any(|sc| sc.slot == 0) {
        return Err("Memory 1 must hold a channel on this radio; the codeplug leaves it empty."
            .to_string());
    }

    let mut records = Vec::with_capacity(channels.len());
    for sc in channels {
        if sc.slot >= capacity {
            return Err(format!(
                "channel \"{}\" resolved to memory {} — beyond the radio's {capacity}.",
                sc.name,
                sc.slot + 1
            ));
        }
        let m = encode_channel(&sc.channel, &sc.name, existing_memory(layout, base, sc.slot).as_ref())
            .map_err(|e| {
                format!(
                    "channel \"{}\" ({:.4} MHz) cannot be programmed: {e}",
                    sc.name, sc.channel.rx_freq
                )
            })?;
        records.push((sc.slot, m));
    }

    let mut image = base.to_vec();
    let mut taken = [false; CHANNEL_COUNT];
    for (slot, m) in &records {
        taken[*slot] = true;
        store_memory(layout, &mut image, *slot, m);
    }
    for (slot, used) in taken.iter().enumerate() {
        if !used && is_visible(layout, &image, slot) {
            hide_memory(layout, &mut image, slot)?;
        }
    }
    Ok(image)
}

/// The memories the radio shows, for the "is this read real?" table.
pub(crate) fn decode_sample(layout: &Layout, image: &[u8]) -> Vec<DecodedChannelSample> {
    if !layout.accepts_len(image.len()) {
        return Vec::new();
    }
    (0..CHANNEL_COUNT)
        .filter(|&s| is_visible(layout, image, s))
        .map(|slot| {
            let m = read_memory(layout, image, slot);
            let c = decode_channel(&m);
            let shift = match c.duplex.as_deref() {
                Some("+") => format!("+{:.3}", c.offset.unwrap_or(0.0)),
                Some("-") => format!("−{:.3}", c.offset.unwrap_or(0.0)),
                Some("split") => format!("TX {:.4}", c.tx_freq.unwrap_or(0.0)),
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
                name: tag_text(&m),
                rx_mhz: c.rx_freq,
                shift: Some(shift),
                tone,
                // No per-memory power: TX power is one setting for the radio.
                power: "—".to_string(),
                mode: Some(mode_text(&m).to_string()),
            }
        })
        .collect()
}
