//! Building an IC-2730 codeplug: the app's channels and lists patched into an
//! image the radio just handed us. Pure — no serial I/O.
//!
//! ## Full replace, of the memory area only
//!
//! All 1000 memories are rewritten: the codeplug's channels at the slots the
//! resolver chose, every other slot emptied, and all 10 bank names rewritten —
//! the codeplug's lists in order, the rest blank (6 spaces, what an unused bank
//! holds in both of CHIRP's images). Nothing outside the record array, the
//! three bitmaps, the bank table and the bank names is touched, so the call
//! channels, the DTMF memories, the program-scan edges and every menu setting
//! go back exactly as they were read.
//!
//! ## Banks
//!
//! Lists become banks A-J in codeplug order. A bank holds 100 memories and a
//! memory carries one bank byte, so a channel in two lists is in the first
//! list's bank, and what does not fit stays programmed but in no bank — the
//! operator is told which.

use crate::commands::export::{ExpandedChannel, SlotBank, SlotChannel};
use crate::models::RadioModel;
use crate::radios::driver::DecodedChannelSample;

use super::layout::{covers, Model, BANK_CAPACITY, BANK_COUNT, CHANNEL_COUNT, IMAGE_LEN};
use super::memory::{clear, decode_memories, encode_channel, is_used, set_bank_name, store, Record, ScanSkip};

pub(crate) struct Built {
    pub image: Vec<u8>,
    pub banks_written: usize,
    pub warnings: Vec<String>,
}

fn ec(sc: &SlotChannel) -> ExpandedChannel {
    ExpandedChannel {
        channel: sc.channel.clone(),
        tg_label: None,
        timeslot: None,
        tg_number: None,
        tg_call_type: None,
        tg_inline: false,
    }
}

pub(crate) fn build_codeplug(
    m: &Model,
    model: &RadioModel,
    channels: &[SlotChannel],
    banks: &[SlotBank],
    base: &[u8],
) -> Result<Built, String> {
    if base.len() != IMAGE_LEN {
        return Err(format!("expected a {IMAGE_LEN}-byte {} image, got {} bytes", m.short, base.len()));
    }
    let capacity = model.memory_channels.map(|n| (n as usize).min(CHANNEL_COUNT)).unwrap_or(CHANNEL_COUNT);
    if channels.len() > capacity {
        return Err(format!(
            "Codeplug has {} programmable channels, but the {} holds only {capacity}.",
            channels.len(),
            m.short
        ));
    }

    // Encode every channel BEFORE touching the image, so one bad channel leaves
    // nothing half-patched.
    let mut records: Vec<(usize, Record)> = Vec::with_capacity(channels.len());
    for sc in channels {
        if sc.slot >= capacity {
            return Err(format!(
                "channel \"{}\" resolved to memory {} — beyond the {}'s {capacity}.",
                sc.name, sc.slot, m.short
            ));
        }
        // ★★ `rx_bands` should have excluded this channel upstream; refusing
        // here as well is what makes that a guarantee (layout::covers).
        let f = sc.channel.rx_freq;
        if !covers(m, f) {
            return Err(format!(
                "channel \"{}\" ({f:.4} MHz) is outside the {}'s receive coverage (118–174 and 375–550 \
                 MHz). Nothing was written: an Icom radio can reject a whole clone over one such memory \
                 and reset itself to factory defaults.",
                sc.name, m.short
            ));
        }
        let rec = encode_channel(&ec(sc), &sc.name)
            .map_err(|e| format!("channel \"{}\" ({:.4} MHz) cannot be programmed: {e}", sc.name, f))?;
        records.push((sc.slot, rec));
    }

    let mut warnings = Vec::new();
    let mut bank_of: Vec<Option<(u8, u8)>> = vec![None; CHANNEL_COUNT];
    let mut names: Vec<&str> = Vec::new();
    for bank in banks.iter().filter(|b| !b.slots.is_empty()) {
        if names.len() == BANK_COUNT {
            warnings.push(format!(
                "List \"{}\" is programmed but in no bank: the {} has {BANK_COUNT} banks and the lists \
                 before it used them all.",
                bank.name, m.short
            ));
            continue;
        }
        let letter = names.len() as u8;
        names.push(&bank.name);
        let mut idx = 0usize;
        for &slot in &bank.slots {
            // First list wins: a memory carries one bank byte.
            if slot < CHANNEL_COUNT && bank_of[slot].is_none() && idx < BANK_CAPACITY {
                bank_of[slot] = Some((letter, idx as u8));
                idx += 1;
            }
        }
        if bank.slots.len() > BANK_CAPACITY {
            warnings.push(format!(
                "List \"{}\" has {} channels; bank {} holds {BANK_CAPACITY}, so the rest are programmed but \
                 in no bank.",
                bank.name,
                bank.slots.len(),
                (b'A' + letter) as char
            ));
        }
    }

    let mut image = base.to_vec();
    let mut occupied = vec![false; CHANNEL_COUNT];
    for (slot, rec) in &records {
        occupied[*slot] = true;
        store(&mut image, *slot, rec, bank_of[*slot]);
    }
    for slot in (0..CHANNEL_COUNT).filter(|&s| !occupied[s] && is_used(base, s)) {
        clear(&mut image, slot);
    }
    for bank in 0..BANK_COUNT {
        set_bank_name(&mut image, bank, names.get(bank).copied().unwrap_or(""));
    }

    Ok(Built { image, banks_written: names.len(), warnings })
}

/// Decode an image's memories for the download sample. `power` is `"—"`: the
/// IC-2730 keeps power per band, not per memory.
pub(crate) fn decode_sample(image: &[u8]) -> Vec<DecodedChannelSample> {
    decode_memories(image)
        .into_iter()
        .map(|m| DecodedChannelSample {
            index: m.slot,
            name: format!(
                "{}{}{}",
                m.name,
                m.bank.map(|(b, i)| format!(" [{b}{i:02}]")).unwrap_or_default(),
                match m.skip {
                    ScanSkip::None => "",
                    ScanSkip::Memory => " (skip)",
                    ScanSkip::Program => " (P-skip)",
                }
            ),
            rx_mhz: m.rx_mhz,
            shift: Some(m.shift),
            tone: m.tone,
            power: "—".into(),
            mode: Some(m.mode),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Channel;
    use crate::radios::icom_ic2730::layout::{BANK_TABLE, IC2730A, IC2730E};
    use crate::radios::icom_ic2730::memory::{bank_name, read_bank, read_record};

    fn model() -> RadioModel {
        RadioModel { display_name: "Icom IC-2730A".into(), memory_channels: Some(1000), ..Default::default() }
    }

    fn base() -> Vec<u8> {
        include_bytes!("testdata/chirp-ic2730e.img")[..IMAGE_LEN].to_vec()
    }

    fn slot(n: usize, name: &str, rx: f64) -> SlotChannel {
        SlotChannel {
            slot: n,
            name: name.into(),
            channel: Channel { id: n as i64, rx_freq: rx, dcs_polarity: "NN".into(), ..Default::default() },
        }
    }

    #[test]
    fn lists_become_named_banks_and_the_rest_is_cleared() {
        let base = base();
        let slots = vec![slot(0, "ONE", 146.94), slot(1, "TWO", 447.275), slot(2, "THREE", 145.3875)];
        let banks = vec![
            SlotBank { name: "Local".into(), slots: vec![0, 2] },
            SlotBank { name: "Empty".into(), slots: vec![] },
            SlotBank { name: "UHF".into(), slots: vec![1, 0] },
        ];
        let built = build_codeplug(&IC2730E, &model(), &slots, &banks, &base).unwrap();
        let image = &built.image;
        assert_eq!(built.banks_written, 2);
        assert!(built.warnings.is_empty());
        assert_eq!(read_bank(image, 0), Some((0, 0)), "first list wins");
        assert_eq!(read_bank(image, 2), Some((0, 1)));
        assert_eq!(read_bank(image, 1), Some((1, 0)));
        assert_eq!(bank_name(image, 0), "Local");
        assert_eq!(bank_name(image, 1), "UHF");
        // The operator's 26 memories past slot 2 are gone.
        assert!((3..26).all(|s| !is_used(image, s)));
        assert_eq!(read_record(image, 1).name(), "TWO");
        // 145.3875 is stored in 6.25 kHz units, and its bank byte says so.
        assert_eq!(image[BANK_TABLE + 4], 0x20);
        // Outside the memory area, nothing moved.
        let changed: Vec<usize> = (0x4C8C..IMAGE_LEN).filter(|&i| image[i] != base[i]).collect();
        assert!(changed.is_empty(), "{changed:x?}");
    }

    #[test]
    fn overflowing_banks_are_programmed_unbanked_and_reported() {
        let slots: Vec<SlotChannel> = (0..130).map(|i| slot(i, "X", 146.0 + i as f64 * 0.01)).collect();
        let mut banks = vec![SlotBank { name: "Big".into(), slots: (0..102).collect() }];
        for i in 102..130 {
            banks.push(SlotBank { name: format!("L{i}"), slots: vec![i] });
        }
        let built = build_codeplug(&IC2730A, &model(), &slots, &banks, &base()).unwrap();
        assert_eq!(built.banks_written, 10);
        assert_eq!(read_bank(&built.image, 99), Some((0, 99)));
        assert_eq!(read_bank(&built.image, 100), None);
        assert!(is_used(&built.image, 100));
        assert_eq!(read_bank(&built.image, 111), None);
        assert!(is_used(&built.image, 129));
        assert_eq!(built.warnings.len(), 1 + 19, "{:#?}", built.warnings);
    }

    #[test]
    fn a_channel_outside_coverage_is_refused_before_anything_is_built() {
        for f in [117.975, 174.005, 300.0, 374.995, 550.005] {
            let Err(e) = build_codeplug(&IC2730A, &model(), &[slot(0, "OUT", f)], &[], &base()) else {
                panic!("{f} MHz was built");
            };
            assert!(e.contains("factory defaults"), "{f}: {e}");
        }
        for f in [118.0, 174.0, 375.0, 550.0] {
            assert!(build_codeplug(&IC2730A, &model(), &[slot(0, "IN", f)], &[], &base()).is_ok(), "{f}");
        }
    }

    /// The seed's `rx_bands` keeps out-of-coverage channels away from this
    /// driver; the driver's guard is the backstop. They must agree.
    #[test]
    fn the_guard_and_the_seed_agree_on_coverage() {
        for m in [&IC2730A, &IC2730E] {
            let seeded = crate::seed::model_rx_bands(m.display_name.trim_start_matches("Icom ")).expect("seeded");
            let seeded: Vec<(f64, f64)> = serde_json::from_str::<Vec<Vec<f64>>>(seeded)
                .unwrap()
                .into_iter()
                .map(|b| (b[0], b[1]))
                .collect();
            assert_eq!(seeded, m.rx.to_vec(), "{}", m.short);
        }
    }

    #[test]
    fn one_bad_channel_leaves_the_image_untouched() {
        let slots = vec![slot(0, "OK", 146.94), slot(1, "ODD", 146.521)];
        assert!(build_codeplug(&IC2730A, &model(), &slots, &[], &base()).is_err());
    }
}
