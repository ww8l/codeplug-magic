//! The gate: Tim's own FT-891, read over CAT, re-encoded through this driver.
//!
//! `tim_dump_01.txt` is `scratchpad/yaesu_ft891/captures/dump-01.txt` (2026-11-28)
//! in the backup format: every MT and EX answer exactly as the radio sent it.
//! Keyer memories are left out (they hold the operator's own text).
//! TN lines: 001/027/028/029 from `tone-probe-01.txt`; the other 64 are
//! `CT00;CN00000;CN01000;`, which the driver's own full read then measured
//! (`captures/rust-read-01.txt`, ladder rung A).

use super::image::Ft891Image;
use super::memory::{decode_channel, encode_channel, mt_set, parse_mt, CHANNEL_COUNT};
use super::program::{build_image, decode_sample};
use crate::commands::export::SlotChannel;

const DUMP: &str = include_str!("tim_dump_01.txt");

fn dump() -> Ft891Image {
    Ft891Image::parse(DUMP.as_bytes()).expect("Tim's dump parses")
}

#[test]
fn every_real_memory_re_encodes_to_the_radios_own_answer() {
    let img = dump();
    let mut n = 0;
    for slot in 0..CHANNEL_COUNT {
        let Some(Some(answer)) = img.memories.get(&slot) else { continue };
        let m = img.memory(slot).unwrap().unwrap();
        let c = decode_channel(&m, img.band_offset_mhz(m.freq_hz));
        let back = encode_channel(&c, m.tag.trim_end(), Some(&m), &img.radio_menus())
            .unwrap_or_else(|e| panic!("memory {:03}: {e}", slot + 1));
        assert_eq!(back, m, "memory {:03}", slot + 1);
        // The set command is the radio's answer with the asked-for channel in
        // place of the echoed one and the book's P7 = 0 in place of the 2 it reads.
        let mut want = answer.clone();
        want.replace_range(2..5, &format!("{:03}", slot + 1));
        want.replace_range(22..23, "0");
        assert_eq!(mt_set(slot, &back), want, "memory {:03}", slot + 1);
        n += 1;
    }
    assert_eq!(n, 68, "Tim's radio holds 68 memories");
}

#[test]
fn programming_the_radios_own_memories_back_changes_nothing() {
    let img = dump();
    let model = crate::seed::test_model("FT-891");
    let channels: Vec<SlotChannel> = (0..CHANNEL_COUNT)
        .filter_map(|s| img.memory(s).unwrap().map(|m| (s, m)))
        .map(|(slot, m)| SlotChannel {
            slot,
            name: m.tag.trim_end().to_string(),
            channel: decode_channel(&m, img.band_offset_mhz(m.freq_hz)),
        })
        .collect();
    let (built, skipped) = build_image(&model, &channels, &img, &Default::default()).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    for slot in 0..CHANNEL_COUNT {
        let (a, b) = (img.memory(slot).unwrap(), built.memory(slot).unwrap());
        match (a, b) {
            (Some(a), Some(b)) => assert_eq!(mt_set(slot, &a), mt_set(slot, &b), "memory {:03}", slot + 1),
            (None, None) => {}
            other => panic!("memory {:03}: {other:?}", slot + 1),
        }
    }
    assert_eq!(built.menus, img.menus, "menus ride through untouched");
}

#[test]
fn the_real_tone_and_offsets_decode_as_the_repeaters_publish_them() {
    let img = dump();
    let s = decode_sample(&img);
    assert_eq!(s.len(), 68);
    // KQ2H 29.620 −0.100 146.2 (RepeaterBook), W0TX 53.09 −1.000 (library).
    let k = s.iter().find(|c| c.index == 29).unwrap();
    assert_eq!((k.shift.as_deref(), k.tone.as_str()), (Some("−0.100"), "T 146.2"));
    let w = s.iter().find(|c| c.index == 28).unwrap();
    assert_eq!((w.shift.as_deref(), w.tone.as_str()), (Some("−1.000"), "—"));
    assert!(parse_mt(img.memories[&0].as_ref().unwrap()).is_ok());
    assert_eq!(img.menus.len(), 158);
}

/// Every memory on Tim's radio has to survive the app's own channel-fit check
/// for the seeded model — programmed or receive-only, never dropped. The seed
/// once said `covers_vhf: false`, which silently dropped every 6 m channel.
#[test]
fn every_real_memory_fits_the_seeded_model() {
    use crate::commands::export::{channel_fit, ChannelFit};
    let img = dump();
    let model = crate::seed::test_model("FT-891");
    let mut rx_only = 0;
    for slot in 0..CHANNEL_COUNT {
        let Some(m) = img.memory(slot).unwrap() else { continue };
        let c = decode_channel(&m, img.band_offset_mhz(m.freq_hz));
        match channel_fit(&c, &model) {
            ChannelFit::Included => {}
            ChannelFit::ReceiveOnly(_) => rx_only += 1,
            ChannelFit::Excluded(why) => {
                panic!("memory {:03} ({:.4} MHz) dropped: {why}", slot + 1, c.rx_freq)
            }
        }
    }
    assert_eq!(rx_only, 40, "the 40 CB channels are receive-only on a ham radio");
}

/// Review finding: one channel the radio cannot hold used to refuse the whole
/// codeplug. A 6 m repeater at -0.5 MHz (Tim's 09-05 is 1000 kHz) is skipped
/// with its reason; every other channel still programs.
#[test]
fn an_unholdable_channel_is_skipped_not_fatal() {
    let img = dump();
    let model = crate::seed::test_model("FT-891");
    let mut channels: Vec<SlotChannel> = (0..CHANNEL_COUNT)
        .filter_map(|s| img.memory(s).unwrap().map(|m| (s, m)))
        .map(|(slot, m)| SlotChannel {
            slot,
            name: m.tag.trim_end().to_string(),
            channel: decode_channel(&m, img.band_offset_mhz(m.freq_hz)),
        })
        .collect();
    let bad = crate::models::Channel {
        rx_freq: 53.5,
        tx_freq: Some(53.0),
        duplex: Some("-".into()),
        mode: Some("FM".into()),
        dcs_polarity: "NN".into(),
        cross_mode: "Tone->Tone".into(),
        ..Default::default()
    };
    channels.push(SlotChannel { slot: 25, name: "6M -500".into(), channel: bad });
    let (built, skipped) = build_image(&model, &channels, &img, &Default::default()).unwrap();
    assert_eq!(skipped.len(), 1);
    assert!(skipped[0].reason.contains("0.500") && skipped[0].reason.contains("09-05"), "{skipped:?}");
    assert!(built.memory(25).unwrap().is_none(), "the skipped slot is left empty");
    assert_eq!((0..CHANNEL_COUNT).filter(|s| built.memory(*s).unwrap().is_some()).count(), 68);
}

/// The codeplug's choices reach the memory they were made for, and only it; a
/// channel with none keeps what the slot held, unless the slot changed hands.
#[test]
fn a_codeplugs_memory_options_land_on_their_own_channel() {
    use std::collections::{BTreeMap, HashMap};
    let mut img = dump();
    let model = crate::seed::test_model("FT-891");
    // Memory 002 has the attenuator on, set on the radio.
    img.options.insert(1, ["NA00;", "NB00;", "PA01;", "RA01;", "GT06;"].map(String::from));
    let ch = |slot: usize, id: i64| {
        let m = img.memory(slot).unwrap().unwrap();
        let mut c = decode_channel(&m, img.band_offset_mhz(m.freq_hz));
        c.id = id;
        (m.tag.trim_end().to_string(), c)
    };
    let place = |order: [(usize, i64); 3]| -> Vec<SlotChannel> {
        order
            .iter()
            .enumerate()
            .map(|(slot, &(from, id))| {
                let (name, channel) = ch(from, id);
                SlotChannel { slot, name, channel }
            })
            .collect()
    };
    let pick = |k: &str, v: &str| (k.to_string(), v.to_string());
    let choices = HashMap::from([(
        13,
        BTreeMap::from([pick("display", "name"), pick("narrow", "on"), pick("agc", "slow")]),
    )]);
    let (built, skipped) = build_image(&model, &place([(0, 11), (1, 12), (2, 13)]), &img, &choices).unwrap();
    assert!(skipped.is_empty(), "{skipped:?}");
    assert!(!img.memory(2).unwrap().unwrap().tag_on, "off on the radio");
    let m3 = built.memory(2).unwrap().unwrap();
    assert!(m3.tag_on);
    assert_eq!(m3.opts.sets(), ["NA01;", "GT03;"]);
    assert_eq!(built.memory(1).unwrap().unwrap().opts.att, Some('1'), "kept");
    assert!(!built.memory(0).unwrap().unwrap().tag_on, "no choice, nothing changed");

    // Another channel moves into 002: it does not inherit the attenuator.
    let (built, _) = build_image(&model, &place([(1, 12), (0, 11), (2, 13)]), &img, &choices).unwrap();
    assert_eq!(built.memory(1).unwrap().unwrap().opts.att, None);
    assert_eq!(super::image::Ft891Image::parse(&built.to_bytes()).unwrap(), built);
}

/// A channel's radio-side state follows it to another slot, and stays off the
/// channel that takes its place, even one on the same frequency and mode.
#[test]
fn a_moved_channel_takes_its_own_state_with_it() {
    let mut img = dump();
    let model = crate::seed::test_model("FT-891");
    let set = |img: &mut super::image::Ft891Image, slot: usize, f: &dyn Fn(&mut super::memory::Ft891Memory)| {
        let mut m = img.memory(slot).unwrap().unwrap();
        f(&mut m);
        img.memories.insert(slot, Some(super::memory::mt_set(slot, &m)));
        img.options.insert(slot, m.opts.answers());
    };
    let att = |m: &mut super::memory::Ft891Memory| m.opts.att = Some('1');
    // 001-003: two USB channels on one frequency, and a third elsewhere.
    set(&mut img, 0, &|m| {
        (m.freq_hz, m.mode, m.tag_on, m.tone_mode, m.shift) = (14_225_000, 'C', false, '0', '0');
        (m.clar_hz, m.clar_on, m.tag) = (120, true, "FIRST       ".into());
        att(m)
    });
    set(&mut img, 1, &|m| {
        (m.freq_hz, m.mode, m.tag_on, m.tone_mode, m.shift) = (14_225_000, '2', true, '0', '0');
        m.tag = "SECOND      ".into();
        m.opts = Default::default()
    });
    for s in [0, 1] {
        img.tones.remove(&s);
    }
    let chan = |slot: usize, name: &str, mhz: f64| SlotChannel {
        slot,
        name: name.into(),
        channel: crate::models::Channel { rx_freq: mhz, mode: Some("USB".into()), ..Default::default() },
    };
    let build = |ch: &[SlotChannel]| build_image(&model, ch, &img, &Default::default()).unwrap().0;

    // Something new at the top pushes both down.
    let b = build(&[chan(0, "NEW", 21.275), chan(1, "FIRST", 14.225), chan(2, "SECOND", 14.225)]);
    let m = |slot: usize| b.memory(slot).unwrap().unwrap();
    assert_eq!((m(0).mode, m(0).tag_on, m(0).clar_on, m(0).opts), ('2', true, false, Default::default()));
    assert_eq!((m(1).mode, m(1).tag_on, m(1).clar_hz, m(1).opts.att), ('C', false, 120, Some('1')));
    assert_eq!((m(2).mode, m(2).tag_on, m(2).opts.att), ('2', true, None));

    // New on the very frequency and mode of the one it displaces.
    let b = build(&[chan(0, "NEW", 14.225), chan(1, "FIRST", 14.225)]);
    assert_eq!(b.memory(0).unwrap().unwrap().mode, '2');
    assert_eq!(b.memory(1).unwrap().unwrap().mode, 'C');
    // A rename in place is still the same channel.
    let b = build(&[chan(0, "RENAMED", 14.225)]);
    assert_eq!((b.memory(0).unwrap().unwrap().mode, b.memory(0).unwrap().unwrap().opts.att), ('C', Some('1')));
}
