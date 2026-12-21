//! Codeplug → image, and image → the download sanity sample.
//!
//! ## Full replace, of the memories and banks only
//!
//! All 1000 memories: the codeplug's channels at the slots the resolver chose,
//! every other memory in use cleared the way CHIRP clears one (its used bit;
//! record, name and skip stay). The ten banks are rewritten from the
//! codeplug's lists, in list order. The radio keeps one bit per memory per
//! bank and could hold a memory in several, but the lists arrive from
//! `export::banks_for_slots`, which gives a channel in two lists to the first
//! one only — so each memory is in at most one bank. The PMS edges, the VFOs, the DTMF memories and every setting go
//! back exactly as they were read; the checksum is recomputed.

use super::layout::{fix_checksum, BANK_COUNT, CHANNEL_COUNT, IMAGE_LEN};
use super::memory::{
    clear_slot, decode_channel, encode_channel, is_used, mode_text, name_text, power_text,
    read_name_entry, read_record, set_in_bank, store,
};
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
    model: &RadioModel,
    channels: &[SlotChannel],
    banks: &[SlotBank],
    base: &[u8],
) -> Result<Built, String> {
    if base.len() != IMAGE_LEN {
        return Err(format!("expected a {IMAGE_LEN}-byte FT-60 image, got {} bytes", base.len()));
    }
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
    // FT-60 Commander 0.0.7: "Added code to prevent Memory #1 from being
    // empty". Its author found the radio needs one; so does CHIRP's FT-817
    // ("if you upload an empty image you can brick your radio").
    if !channels.iter().any(|sc| sc.slot == 0) {
        return Err("Memory 1 must hold a channel on the FT-60; the codeplug leaves it empty.".to_string());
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
        let old = read_record(base, sc.slot);
        let m = encode_channel(&sc.channel, is_used(&old).then_some(&old)).map_err(|e| {
            format!("channel \"{}\" ({:.4} MHz) cannot be programmed: {e}", sc.name, sc.channel.rx_freq)
        })?;
        records.push((sc.slot, m, sc.name.as_str()));
    }

    let mut image = base.to_vec();
    let mut taken = vec![false; CHANNEL_COUNT];
    for (slot, m, name) in &records {
        taken[*slot] = true;
        store(&mut image, *slot, m, name);
    }
    for (slot, &held) in taken.iter().enumerate() {
        if !held && is_used(&read_record(&image, slot)) {
            clear_slot(&mut image, slot);
        }
    }

    let mut warnings = Vec::new();
    let lists: Vec<&SlotBank> = banks.iter().filter(|b| !b.slots.is_empty()).collect();
    for bank in 0..BANK_COUNT {
        for slot in 0..CHANNEL_COUNT {
            set_in_bank(&mut image, bank, slot, false);
        }
        if let Some(list) = lists.get(bank) {
            for &slot in list.slots.iter().filter(|&&s| s < CHANNEL_COUNT) {
                set_in_bank(&mut image, bank, slot, true);
            }
        }
    }
    for list in lists.iter().skip(BANK_COUNT) {
        warnings.push(format!(
            "List \"{}\" is programmed but in no bank: the FT-60 has {BANK_COUNT} banks and the \
             lists before it used them all.",
            list.name
        ));
    }
    fix_checksum(&mut image);
    Ok(Built { image, banks_written: lists.len().min(BANK_COUNT), warnings })
}

/// The memories in use, for the "is this read real?" table.
pub(crate) fn decode_sample(image: &[u8]) -> Vec<DecodedChannelSample> {
    if image.len() != IMAGE_LEN {
        return Vec::new();
    }
    (0..CHANNEL_COUNT)
        .filter_map(|slot| {
            let m = read_record(image, slot);
            if !is_used(&m) {
                return None;
            }
            let c = decode_channel(&m);
            let shift = match c.duplex.as_deref() {
                Some("+") => format!("+{:.3}", c.offset.unwrap_or(0.0)),
                Some("-") => format!("−{:.3}", c.offset.unwrap_or(0.0)),
                Some("split") => format!("TX {:.4}", c.tx_freq.unwrap_or(0.0)),
                Some("off") => "TX off".to_string(),
                _ => String::new(),
            };
            let tone = match c.tone_mode.as_deref() {
                Some("Tone") => format!("T {:.1}", c.ctcss_uplink.unwrap_or(0.0)),
                Some("TSQL") => format!("TSQL {:.1}", c.ctcss_downlink.unwrap_or(0.0)),
                Some("TSQL-R") => format!("REV TN {:.1}", c.ctcss_downlink.unwrap_or(0.0)),
                Some("DTCS") => format!("DTCS {}", c.dcs_code.clone().unwrap_or_default()),
                Some("Cross") => match c.cross_mode.as_str() {
                    "Tone->DTCS" => format!(
                        "T {:.1} / D {}",
                        c.ctcss_uplink.unwrap_or(0.0),
                        c.dcs_rx_code.clone().unwrap_or_default()
                    ),
                    "DTCS->Tone" => format!(
                        "D {} / T {:.1}",
                        c.dcs_code.clone().unwrap_or_default(),
                        c.ctcss_downlink.unwrap_or(0.0)
                    ),
                    _ => format!("D {} TX", c.dcs_code.clone().unwrap_or_default()),
                },
                _ => "—".to_string(),
            };
            Some(DecodedChannelSample {
                index: slot + 1,
                name: name_text(&read_name_entry(image, slot)),
                rx_mhz: c.rx_freq,
                shift: Some(shift),
                tone,
                power: power_text(&m).to_string(),
                mode: Some(mode_text(&m).to_string()),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::layout::check_image;
    use super::super::memory::encode_name;
    use super::super::settings::tests::img;
    use super::*;

    /// The anchor: every memory CHIRP's radio-written image holds, decoded
    /// and written back over itself, record and name, and the whole image
    /// rebuilt from those channels — byte for byte.
    #[test]
    fn the_radio_written_image_re_encodes_to_itself() {
        let image = img("chirp-ft60.img");
        check_image(&image).unwrap();
        let mut channels = Vec::new();
        for slot in 0..CHANNEL_COUNT {
            let m = read_record(&image, slot);
            if !is_used(&m) {
                continue;
            }
            let c = decode_channel(&m);
            assert_eq!(encode_channel(&c, Some(&m)).unwrap(), m, "memory {}", slot + 1);
            let entry = read_name_entry(&image, slot);
            let name = name_text(&entry);
            assert_eq!(encode_name(&entry, &name), entry, "memory {} name {name:?}", slot + 1);
            channels.push(SlotChannel { slot, name, channel: c });
        }
        assert_eq!(channels.len(), 64);
        assert!(channels.iter().all(|c| !c.name.is_empty()), "every memory is named");
        let model = crate::seed::test_model("FT-60");
        let built = build_image(&model, &channels, &[], &image).unwrap();
        assert!(built.image == image, "the rebuilt image differs");
        assert_eq!(decode_sample(&image).len(), 64);
    }

    #[test]
    fn more_than_ten_lists_are_named_and_a_full_replace_clears_the_rest() {
        let image = img("chirp-ft60.img");
        let model = crate::seed::test_model("FT-60");
        let c = decode_channel(&read_record(&image, 0));
        let chs = vec![SlotChannel { slot: 0, name: "ONE".into(), channel: c }];
        let banks: Vec<SlotBank> = (0..11).map(|i| SlotBank { name: format!("L{i}"), slots: vec![0] }).collect();
        let built = build_image(&model, &chs, &banks, &image).unwrap();
        assert_eq!(built.banks_written, 10);
        // Nothing in memory 1: refused, as FT-60 Commander refuses it.
        let moved = vec![SlotChannel { slot: 1, name: "ONE".into(), channel: decode_channel(&read_record(&image, 0)) }];
        let e = build_image(&model, &moved, &[], &image).err().unwrap();
        assert!(e.contains("Memory 1"), "{e}");
        assert!(build_image(&model, &[], &[], &image).is_err());
        assert_eq!(built.warnings.len(), 1);
        assert!(built.warnings[0].contains("\"L10\""));
        check_image(&built.image).unwrap();
        assert_eq!(decode_sample(&built.image).len(), 1);
    }
}
