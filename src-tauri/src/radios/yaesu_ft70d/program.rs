//! Codeplug → image, and image → the download sanity sample.
//!
//! ## Full replace, of the memories and banks only
//!
//! All 900 memories: the codeplug's channels at the slots the resolver chose,
//! every other memory cleared (its flag; the record stays). The 24 banks are
//! rewritten from the codeplug's lists, in list order; a bank no list fills is
//! emptied of memories and named `BANK n` again. A bank may also hold weather
//! channels, which belong to the radio: one that no list needs keeps them, and
//! its name.
//!
//! What follows from that is put right as the radio, CHIRP or ADMS-10 would:
//! each bank's current-member offset, VFO A's current bank (the radio enters
//! bank mode only from a bank with members), and a priority channel whose
//! memory is gone. The skip-search and PMS memories, the VFOs, the home channels and
//! every setting go back as read, and the checksums are recomputed.

use std::collections::HashMap;

use super::layout::*;
use super::memory::{
    clear_slot, decode_channel, duplex, encode_channel, filter_name, has_digital, is_used, mode_text, name_cells, name_text, power_text,
    read_record, rx_hz, squelch_type, store, Choices, Record, DUPLEX_SPLIT, SQL_DCS_ENC,
};
use crate::commands::export::{self, SlotBank, SlotChannel};
use crate::models::RadioModel;
use crate::radios::driver::DecodedChannelSample;

const FREE: u16 = 0xFFFF;
/// A bank member's type, bits 11-14: 0 is a memory.
const MEMBER_TYPE: u16 = 0x7800;

#[derive(Debug)]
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
    options: &HashMap<i64, Choices>,
) -> Result<Built, String> {
    check_image(base)?;
    let capacity = model.memory_channels.map_or(CHANNEL_COUNT, |n| (n as usize).min(CHANNEL_COUNT));
    if channels.len() > capacity {
        return Err(format!(
            "Codeplug has {} programmable channels, but the radio holds only {capacity}.",
            channels.len()
        ));
    }
    // The Operating Manual, p. 26: "Data on memory channel One … may not be
    // cleared". Every image seen has it.
    if !channels.iter().any(|sc| sc.slot == 0) {
        return Err("Memory 1 must hold a channel on the FT-70D; the codeplug leaves it empty.".to_string());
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
        let held = is_used(base, sc.slot).then_some(&old);
        let m = encode_channel(&sc.channel, &sc.name, held, options.get(&sc.channel.id)).map_err(|e| {
            format!("channel \"{}\" ({:.4} MHz) cannot be programmed: {e}", sc.name, sc.channel.rx_freq)
        })?;
        records.push((sc.slot, m));
    }

    let mut image = base.to_vec();
    let mut taken = [false; CHANNEL_COUNT];
    for (slot, m) in &records {
        taken[*slot] = true;
        store(&mut image, *slot, m);
    }
    for (slot, _) in taken.iter().enumerate().filter(|(_, &t)| !t) {
        clear_slot(&mut image, slot);
    }

    // The priority channel: none, once its memory is gone or is another channel.
    for at in PRIORITY_AT {
        let p = get_u16(base, at) as usize;
        if p < CHANNEL_COUNT
            && !(is_used(&image, p) && rx_hz(&read_record(&image, p)) == rx_hz(&read_record(base, p)))
        {
            put_u16(&mut image, at, FREE);
        }
    }

    let mut warnings = Vec::new();
    let banks_written = write_banks(&mut image, banks, &mut warnings);

    // A split's transmit frequency has no step of its own: ADMS-10 reads one
    // back in whole kHz, and nobody has asked a radio.
    for sc in channels {
        let tx = export::tx_frequency(&sc.channel) * 1e6;
        if duplex(&read_record(&image, sc.slot)) == DUPLEX_SPLIT && !(tx.round() as u64).is_multiple_of(1000) {
            warnings.push(format!(
                "\"{}\" transmits on {:.4} MHz by a split, which the FT-70D stores in whole kHz: it may transmit \
                 on {:.3} MHz.",
                sc.name,
                tx / 1e6,
                (tx / 1e3).floor() / 1e3
            ));
        }
    }
    for sc in channels {
        let ams = options.get(&sc.channel.id).and_then(|o| o.get("ams")).is_some_and(|v| v == "on");
        if ams && !has_digital(rx_hz(&read_record(&image, sc.slot))) {
            warnings.push(format!(
                "\"{}\": AMS was left off; the FT-70D has it only on 137-174 and 420-470 MHz.",
                sc.name
            ));
        }
    }
    fix_checksums(&mut image);
    Ok(Built { image, banks_written, warnings })
}

/// What the memories in `image` need from a menu that is off. Asked of the
/// finished image, since the profile's settings may turn the menu on.
pub(crate) fn menu_warnings(image: &[u8]) -> Vec<String> {
    let count = |want: fn(&Record) -> bool| {
        (0..CHANNEL_COUNT).filter(|&s| is_used(image, s) && want(&read_record(image, s))).count()
    };
    let mut out = Vec::new();
    let split = count(|m| squelch_type(m) >= SQL_DCS_ENC);
    if split > 0 && image[SQL_EXP_AT] & 0x02 == 0 {
        out.push(format!(
            "{split} channel{} a different tone type each way. The radio offers those squelch types only with \
             menu 54 SQL.EXP on, and it is off.",
            if split == 1 { " uses" } else { "s use" }
        ));
    }
    let vw = count(|m| mode_text(m) == "YSF-VW");
    if vw > 0 && image[DIG_VW_AT] != DIG_VW_ON {
        out.push(format!(
            "{vw} channel{} C4FM VW (Voice FR). The radio offers that mode only with menu 16 DIG VW on, and it is off.",
            if vw == 1 { " uses" } else { "s use" }
        ));
    }
    out
}

fn members_at(bank: usize) -> usize {
    BANK_MEMBERS_AT + bank * BANK_SLOTS * 2
}

/// The name the radio gives a bank nobody named.
fn default_name(bank: usize) -> String {
    format!("BANK{:>2}", bank + 1)
}

fn write_banks(image: &mut [u8], banks: &[SlotBank], warnings: &mut Vec<String>) -> usize {
    let lists: Vec<&SlotBank> = banks.iter().filter(|b| !b.slots.is_empty()).collect();
    for bank in 0..BANK_COUNT {
        let had: Vec<u16> = (0..BANK_SLOTS).map(|i| get_u16(image, members_at(bank) + i * 2)).collect();
        let (members, name): (Vec<u16>, Option<String>) = match lists.get(bank) {
            Some(list) => {
                if list.slots.len() > BANK_SLOTS {
                    warnings.push(format!(
                        "List \"{}\" has {} channels and an FT-70D bank holds {BANK_SLOTS}: all are programmed, \
                         the first {BANK_SLOTS} are in the bank.",
                        list.name,
                        list.slots.len()
                    ));
                }
                (list.slots.iter().take(BANK_SLOTS).map(|&s| s as u16).collect(), Some(list.name.clone()))
            }
            None => {
                let own: Vec<u16> = had.iter().copied().filter(|&m| m != FREE && m & MEMBER_TYPE != 0).collect();
                let name = own.is_empty().then(|| default_name(bank));
                (own, name)
            }
        };
        for i in 0..BANK_SLOTS {
            put_u16(image, members_at(bank) + i * 2, members.get(i).copied().unwrap_or(FREE));
        }
        // Packed from slot 0, so the current member is at offset 0. VFO B's
        // table is left out of it unless the radio had the bank in there.
        let offset = if members.is_empty() { FREE } else { 0 };
        put_u16(image, BANK_USED_A + bank * 2, offset);
        if get_u16(image, BANK_USED_B + bank * 2) != FREE {
            put_u16(image, BANK_USED_B + bank * 2, offset);
        }
        if let Some(name) = name {
            // A list name with no character the radio has: `BANK n`, not the
            // name the last codeplug left there.
            let name = Some(filter_name(&name)).filter(|n| !n.is_empty()).unwrap_or_else(|| default_name(bank));
            let at = BANK_NAMES_AT + bank * BANK_NAME_ENTRY;
            image[at..at + 2].fill(0);
            image[at + 2..at + BANK_NAME_ENTRY].copy_from_slice(&name_cells(&name));
        }
    }
    for list in lists.iter().skip(BANK_COUNT) {
        warnings.push(format!(
            "List \"{}\" is programmed but in no bank: the FT-70D has {BANK_COUNT} banks and the lists before it \
             used them all.",
            list.name
        ));
    }

    // VFO A's current bank: kept while it has members, else the first that
    // does (CHIRP `_fix_current_bank`), else none (ADMS-10).
    let in_use = |image: &[u8], b: usize| b < BANK_COUNT && get_u16(image, BANK_USED_A + b * 2) != FREE;
    let current = get_u16(image, CURRENT_BANK_AT[0]) as usize;
    let pick = if in_use(image, current) { Some(current) } else { (0..BANK_COUNT).find(|&b| in_use(image, b)) };
    for at in CURRENT_BANK_AT {
        put_u16(image, at, pick.map_or(FREE, |b| b as u16));
        put_u16(image, at + 2, if pick.is_some() { 0 } else { FREE });
    }
    lists.len().min(BANK_COUNT)
}

/// The memories in use, for the "is this read real?" table.
pub(crate) fn decode_sample(image: &[u8]) -> Vec<DecodedChannelSample> {
    if image.len() != IMAGE_LEN {
        return Vec::new();
    }
    (0..CHANNEL_COUNT)
        .filter(|&slot| is_used(image, slot))
        .map(|slot| {
            let m = read_record(image, slot);
            let c = decode_channel(&m);
            let shift = match c.duplex.as_deref() {
                Some("+") => format!("+{:.3}", c.offset.unwrap_or(0.0)),
                Some("-") => format!("−{:.3}", c.offset.unwrap_or(0.0)),
                Some("split") => format!("TX {:.4}", c.tx_freq.unwrap_or(0.0)),
                _ => String::new(),
            };
            let hz = |t: Option<f64>| t.map_or("?".to_string(), |t| format!("{t:.1}"));
            let code = |d: &Option<String>| d.clone().unwrap_or_else(|| "?".into());
            let tone = match (c.tone_mode.as_deref(), c.cross_mode.as_str()) {
                (Some("Tone"), _) => format!("T {}", hz(c.ctcss_uplink)),
                (Some("TSQL"), _) => format!("TSQL {}", hz(c.ctcss_downlink)),
                (Some("DTCS"), _) => format!("DTCS {}", code(&c.dcs_code)),
                (Some("Cross"), "Tone->DTCS") => format!("T {} / D {}", hz(c.ctcss_uplink), code(&c.dcs_rx_code)),
                (Some("Cross"), "DTCS->Tone") => format!("D {} / T {}", code(&c.dcs_code), hz(c.ctcss_downlink)),
                (Some("Cross"), _) => format!("D {} TX", code(&c.dcs_code)),
                _ => "—".to_string(),
            };
            DecodedChannelSample {
                index: slot + 1,
                name: name_text(&m),
                rx_mhz: c.rx_freq,
                shift: Some(shift),
                tone,
                power: power_text(&m).to_string(),
                mode: Some(mode_text(&m).to_string()),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::settings::tests::img;
    use super::*;
    use crate::models::Channel;

    fn sc(slot: usize, rx: f64, name: &str) -> SlotChannel {
        SlotChannel {
            slot,
            name: name.into(),
            channel: Channel { id: slot as i64 + 1, rx_freq: rx, dcs_polarity: "NN".into(), ..Default::default() },
        }
    }

    fn build(chs: &[SlotChannel], banks: &[SlotBank], base: &[u8]) -> Built {
        build_image(&crate::seed::test_model("FT-70D"), chs, banks, base, &HashMap::new()).unwrap()
    }

    fn bank(name: &str, slots: Vec<usize>) -> SlotBank {
        SlotBank { name: name.into(), slots }
    }

    /// The anchor: the one memory CHIRP's radio-written image holds, written
    /// back over itself — the whole image, byte for byte.
    #[test]
    fn the_radio_written_image_re_encodes_to_itself() {
        let image = img();
        check_image(&image).unwrap();
        for (from, at) in BLOCK_SUMS {
            assert_eq!(image[from..at].iter().fold(0u8, |a, b| a.wrapping_add(*b)), image[at], "block {from:04X}");
        }
        let m = read_record(&image, 0);
        let one = SlotChannel { slot: 0, name: name_text(&m), channel: decode_channel(&m) };
        let mut built = build(&[one], &[], &image).image;
        // The radio-written image has no bank in use yet a current bank of 0;
        // with nothing to point at, that becomes "none", as ADMS-10 writes it.
        for at in CURRENT_BANK_AT {
            put_u16(&mut built, at, get_u16(&image, at));
            put_u16(&mut built, at + 2, get_u16(&image, at + 2));
        }
        fix_checksums(&mut built);
        assert!(built == image);
        assert_eq!(decode_sample(&image).len(), 1);
    }

    #[test]
    fn banks_are_packed_named_and_the_current_one_has_members() {
        let chs = [sc(0, 146.52, "A"), sc(1, 446.0, "B"), sc(2, 145.0, "C")];
        let lists = [bank("empty", vec![]), bank("Local rpt", vec![2, 0]), bank("UHF", vec![1])];
        let b = build(&chs, &lists, &img());
        assert_eq!((b.banks_written, b.warnings.len()), (2, 0), "{:?}", b.warnings);
        let i = &b.image;
        check_image(i).unwrap();
        assert_eq!([0, 2, 4].map(|o| get_u16(i, members_at(0) + o)), [2, 0, FREE]);
        assert_eq!(get_u16(i, members_at(1)), 1);
        assert_eq!([0, 1, 2].map(|k| get_u16(i, BANK_USED_A + k * 2)), [0, 0, FREE]);
        assert_eq!(get_u16(i, BANK_USED_B), FREE, "VFO B's table is not started");
        assert_eq!(&i[BANK_NAMES_AT..BANK_NAMES_AT + 9], b"\0\0LOCAL\xFF\xFF");
        assert_eq!(&i[BANK_NAMES_AT + 9 * 18 + 2..BANK_NAMES_AT + 9 * 18 + 8], b"BANK10");
        for at in CURRENT_BANK_AT {
            assert_eq!((get_u16(i, at), get_u16(i, at + 2)), (0, 0));
        }
        for (from, at) in BLOCK_SUMS {
            assert_eq!(i[from..at].iter().fold(0u8, |a, b| a.wrapping_add(*b)), i[at]);
        }
        // The next codeplug has no lists: the banks are emptied, not left
        // pointing at other channels.
        let again = build(&chs, &[], i).image;
        assert_eq!((get_u16(&again, members_at(0)), get_u16(&again, BANK_USED_A)), (FREE, FREE));
        assert_eq!(&again[BANK_NAMES_AT + 2..BANK_NAMES_AT + 8], b"BANK 1");
    }

    #[test]
    fn a_list_name_the_radio_cannot_show_does_not_leave_the_old_one() {
        let chs = [sc(0, 146.52, "A")];
        let old = build(&chs, &[bank("LOCAL", vec![0])], &img()).image;
        let name = |i: &[u8]| i[BANK_NAMES_AT + 2..BANK_NAMES_AT + 8].to_vec();
        assert_eq!(name(&old), b"LOCAL\xFF");
        for unshowable in ["日本", "###", ""] {
            let i = build(&chs, &[bank(unshowable, vec![0])], &old).image;
            assert_eq!(name(&i), b"BANK 1", "{unshowable:?}");
            assert_eq!(get_u16(&i, members_at(0)), 0);
        }
    }

    #[test]
    fn a_weather_bank_no_list_needs_is_kept() {
        let mut base = img();
        put_u16(&mut base, members_at(5), 5);
        put_u16(&mut base, members_at(5) + 2, 3 << 11 | 4);
        put_u16(&mut base, BANK_USED_A + 10, 2);
        base[BANK_NAMES_AT + 5 * 18 + 2..BANK_NAMES_AT + 5 * 18 + 8].copy_from_slice(b"WX    ");
        fix_checksums(&mut base);
        let i = build(&[sc(0, 146.52, "A")], &[bank("ONE", vec![0])], &base).image;
        assert_eq!([0, 2].map(|o| get_u16(&i, members_at(5) + o)), [3 << 11 | 4, FREE]);
        assert_eq!(get_u16(&i, BANK_USED_A + 10), 0);
        assert_eq!(&i[BANK_NAMES_AT + 5 * 18 + 2..BANK_NAMES_AT + 5 * 18 + 4], b"WX");
    }

    #[test]
    fn a_full_replace_clears_the_rest_and_a_priority_channel_that_is_gone() {
        let first = build(&[sc(0, 146.52, "A"), sc(1, 446.0, "B"), sc(2, 145.0, "C")], &[], &img()).image;
        let with = |p: u16| {
            let mut b = first.clone();
            for at in PRIORITY_AT {
                put_u16(&mut b, at, p);
            }
            fix_checksums(&mut b);
            b
        };
        let now = [sc(0, 146.52, "A"), sc(1, 440.0, "NEW")];
        for (held, want) in [(0, 0), (1, FREE), (2, FREE), (1003, 1003), (FREE, FREE)] {
            let i = build(&now, &[], &with(held)).image;
            assert_eq!(PRIORITY_AT.map(|at| get_u16(&i, at)), [want; 2], "{held}");
        }
        let i = build(&now, &[], &with(1003)).image;
        assert_eq!(decode_sample(&i).len(), 2);
        assert!(i[SPECIALS_AT..CHECKSUM_AT] == first[SPECIALS_AT..CHECKSUM_AT]);
    }

    #[test]
    fn what_does_not_fit_is_said() {
        let model = crate::seed::test_model("FT-70D");
        let none = HashMap::new();
        let e = build_image(&model, &[sc(1, 146.52, "A")], &[], &img(), &none).unwrap_err();
        assert!(e.contains("Memory 1"), "{e}");
        let chs: Vec<SlotChannel> = (0..101).map(|i| sc(i, 146.0 + i as f64 * 0.01, "N")).collect();
        let mut lists: Vec<SlotBank> = (0..25).map(|i| bank(&format!("L{i}"), vec![0])).collect();
        lists[0].slots = (0..101).collect();
        let b = build(&chs, &lists, &img());
        assert_eq!(b.warnings.len(), 2, "{:?}", b.warnings);
        assert!(b.warnings[0].contains("\"L0\"") && b.warnings[1].contains("\"L24\""));

        let mut x = sc(0, 146.52, "X");
        x.channel.tone_mode = Some("Cross".into());
        x.channel.cross_mode = "DTCS->".into();
        x.channel.dcs_code = Some("023".into());
        let mut image = build(&[x, sc(1, 446.0, "VW")], &[], &img()).image;
        image[SQL_EXP_AT] &= !2;
        image[DIG_VW_AT] = 1;
        let w = menu_warnings(&image);
        assert!(w.len() == 1 && w[0].contains("SQL.EXP"), "{w:?}");
        image[SQL_EXP_AT] |= 2;
        assert!(menu_warnings(&image).is_empty());

        let mut x = sc(0, 446.0, "X");
        x.channel.mode = Some("YSF-VW".into());
        let mut image = build(&[x], &[], &img()).image;
        image[DIG_VW_AT] = 1;
        assert!(menu_warnings(&image)[0].contains("DIG VW"));
        image[DIG_VW_AT] = DIG_VW_ON;
        assert!(menu_warnings(&image).is_empty());

        // AMS off the two digital bands: left off, and said.
        for (mhz, warned) in [(446.0, 0), (136.0, 1), (222.0, 1), (470.0, 1)] {
            let x = sc(0, mhz, "X");
            let on = HashMap::from([(x.channel.id, Choices::from([("ams".to_string(), "on".to_string())]))]);
            let b = build_image(&model, &[x], &[], &img(), &on).unwrap();
            assert_eq!(b.warnings.len(), warned, "{mhz} {:?}", b.warnings);
        }

        for (tx, warned) in [(446.0125, 1), (446.0, 0)] {
            let mut x = sc(0, 146.0, "X");
            x.channel.tx_freq = Some(tx);
            x.channel.duplex = Some("split".into());
            let w = build(&[x], &[], &img()).warnings;
            assert_eq!(w.len(), warned, "{w:?}");
            assert!(w.iter().all(|w| w.contains("446.0125") && w.contains("446.012 MHz")), "{w:?}");
        }
    }
}
