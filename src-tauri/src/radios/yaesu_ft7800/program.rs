//! Codeplug → image, and image → the download sanity sample.
//!
//! Full replace, of the memories and banks only: the codeplug's channels at
//! the slots the resolver chose, every other memory in use cleared (its used
//! bit), the banks rewritten from the codeplug's lists in list order. The PMS
//! edges, VFOs, Home channels and Hyper Memories go back as they were read.
//!
//! The FT-8800 has two memory sets, one per band side, and each side can only
//! recall its own. The codeplug goes to **both**, banks included, so every
//! channel is there on either side (Tim, 2026-12-20).

use super::layout::{fix_checksum, Layout};
use super::memory::{clear_slot, decode_channel, encode_channel, is_used, name_text, power_text, read_record, set_in_bank, store};
use super::Variant;
use crate::commands::export::{SlotBank, SlotChannel};
use crate::models::RadioModel;
use crate::radios::driver::DecodedChannelSample;

pub(crate) struct Built {
    pub image: Vec<u8>,
    pub banks_written: usize,
    pub warnings: Vec<String>,
}

/// Every channel is encoded before a byte changes, so a codeplug with one
/// channel the radio cannot hold is refused whole, naming it.
pub(crate) fn build_image(
    v: &Variant,
    model: &RadioModel,
    channels: &[SlotChannel],
    banks: &[SlotBank],
    base: &[u8],
) -> Result<Built, String> {
    let l = v.layout;
    if base.len() != l.image_len {
        return Err(format!("expected a {}-byte {} image, got {} bytes", l.image_len, v.short, base.len()));
    }
    let capacity = model.memory_channels.map_or(l.slots, |n| (n as usize).min(l.slots));
    if channels.len() > capacity {
        return Err(format!(
            "Codeplug has {} programmable channels, but the radio holds only {capacity}.",
            channels.len()
        ));
    }
    // Every factory save holds a memory 1 (on both sides of the FT-8800), and
    // the FT-60, the same family, must not be left without one.
    if !channels.iter().any(|sc| sc.slot == 0) {
        return Err(format!("Memory 1 must hold a channel on the {}; the codeplug leaves it empty.", v.short));
    }
    let mut image = base.to_vec();
    for side in l.sides {
        let mut taken = vec![false; l.slots];
        let mut records = Vec::with_capacity(channels.len());
        for sc in channels {
            if sc.slot >= capacity {
                return Err(format!(
                    "channel \"{}\" resolved to memory {} — beyond the radio's {capacity}.",
                    sc.name,
                    sc.slot + 1
                ));
            }
            let m = encode_channel(l, &sc.channel, &read_record(base, side, sc.slot)).map_err(|e| {
                format!("channel \"{}\" ({:.4} MHz) cannot be programmed: {e}", sc.name, sc.channel.rx_freq)
            })?;
            taken[sc.slot] = true;
            records.push((sc.slot, m, sc.name.as_str()));
        }
        for (slot, m, name) in &records {
            store(l, &mut image, side, *slot, m, name);
        }
        for (slot, _) in taken.iter().enumerate().filter(|(_, held)| !**held) {
            if is_used(&read_record(&image, side, slot)) {
                clear_slot(&mut image, side, slot);
            }
        }
    }

    let mut warnings = Vec::new();
    let off: Vec<&str> =
        channels.iter().filter(|c| c.channel.duplex.as_deref() == Some("off")).map(|c| c.name.as_str()).collect();
    if !off.is_empty() {
        warnings.push(format!(
            "Written as simplex, because the {} cannot store transmit off: {}. It can transmit on any of them \
             inside its ham bands.",
            v.short,
            off.join(", ")
        ));
    }
    let lists: Vec<&SlotBank> = banks.iter().filter(|b| !b.slots.is_empty()).collect();
    for side in l.sides {
        for bank in 0..l.bank_count {
            for slot in 0..l.slots {
                set_in_bank(l, &mut image, side, bank, slot, false);
            }
            for &slot in lists.get(bank).iter().flat_map(|b| &b.slots).filter(|&&s| s < l.slots) {
                set_in_bank(l, &mut image, side, bank, slot, true);
            }
        }
    }
    if l.bank_count > 0 {
        for list in lists.iter().skip(l.bank_count) {
            warnings.push(format!(
                "List \"{}\" is programmed but in no bank: the {} has {} banks and the lists before it used \
                 them all.",
                list.name, v.short, l.bank_count
            ));
        }
    }
    fix_checksum(l, &mut image);
    Ok(Built { image, banks_written: lists.len().min(l.bank_count), warnings })
}

/// The memories in use, for the "is this read real?" table: the left side's
/// on the FT-8800, then the right side's.
pub(crate) fn decode_sample(l: &Layout, image: &[u8]) -> Vec<DecodedChannelSample> {
    if image.len() != l.image_len {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (i, side) in l.sides.iter().enumerate() {
        for slot in 0..l.slots {
            let m = read_record(image, side, slot);
            if !is_used(&m) {
                continue;
            }
            let c = decode_channel(l, &m);
            let shift = match c.duplex.as_deref() {
                Some("+") => format!("+{:.3}", c.offset.unwrap_or(0.0)),
                Some("-") => format!("−{:.3}", c.offset.unwrap_or(0.0)),
                Some("split") => format!("TX {:.4}", c.tx_freq.unwrap_or(0.0)),
                _ => String::new(),
            };
            let hz = |x: Option<f64>| x.unwrap_or(0.0);
            let code = |x: &Option<String>| x.clone().unwrap_or_default();
            let tone = match c.tone_mode.as_deref() {
                Some("Tone") => format!("T {:.1}", hz(c.ctcss_uplink)),
                Some("TSQL") => format!("TSQL {:.1}", hz(c.ctcss_downlink)),
                Some("TSQL-R") => format!("REV TN {:.1}", hz(c.ctcss_downlink)),
                Some("DTCS") => format!("DTCS {}", code(&c.dcs_code)),
                Some("Cross") => match c.cross_mode.as_str() {
                    "Tone->DTCS" => format!("T {:.1} / D {}", hz(c.ctcss_uplink), code(&c.dcs_rx_code)),
                    "DTCS->Tone" => format!("D {} / T {:.1}", code(&c.dcs_code), hz(c.ctcss_downlink)),
                    _ => format!("D {} TX", code(&c.dcs_code)),
                },
                _ => "—".to_string(),
            };
            out.push(DecodedChannelSample {
                index: i * l.slots + slot + 1,
                name: name_text(l, image, side, slot),
                rx_mhz: c.rx_freq,
                shift: Some(shift),
                tone,
                power: power_text(l, &m).to_string(),
                mode: c.mode.clone(),
            });
        }
    }
    out
}
