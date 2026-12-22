//! The two radio-written images CHIRP ships (`tests/images/Icom_IC-2730A.img`
//! and `Icom_IC-2730E.img`), decoded and rebuilt.
//!
//! The rebuild gate: every memory decoded to an app channel and programmed
//! back through `build_codeplug` onto the same image gives the same bytes. Only
//! three things may differ, each because the app's channel has no field for it
//! and the encoder writes the radio's default instead:
//!
//! - the tuning-step nibble (the encoder writes 8; see `memory::STEP_DEFAULT`),
//! - byte 8 (the encoder writes `FF`; see `memory::BYTE8_DEFAULT`),
//! - a tone index the memory's tone mode does not use.
//!
//! Bank names are blank in both images and both have no banked memory, so the
//! bank half of the gate is the program tests'.

use super::layout::{BANK_TABLE, CHANNEL_COUNT, EMPTY_BITMAP, IMAGE_LEN, NAME_LEN, REC_LEN};
use super::memory::{decode_channel, is_used, read_record, Record, TMODE_OFF};
use super::program::build_codeplug;
use super::*;
use crate::commands::export::SlotChannel;

pub(crate) fn chirp_a() -> Vec<u8> {
    include_bytes!("testdata/chirp-ic2730a.img").to_vec()
}

pub(crate) fn chirp_e() -> Vec<u8> {
    include_bytes!("testdata/chirp-ic2730e.img").to_vec()
}

fn model() -> RadioModel {
    RadioModel { memory_channels: Some(1000), ..Default::default() }
}

/// Which tone indices a memory's tone mode reads.
fn tones_used(rec: &Record) -> (bool, bool) {
    match rec.tmode {
        TMODE_OFF => (false, false),
        1 => (true, false),
        3 | 6 => (false, true),
        8 | 5 | 7 => (false, false),
        9 => (true, false),
        10 => (false, true),
        _ => (true, true),
    }
}

/// The record as the encoder would write it, given what the app cannot carry.
fn expected(original: &Record, rebuilt: &Record) -> Record {
    let (rt, ct) = tones_used(original);
    Record {
        step: rebuilt.step,
        byte8: rebuilt.byte8,
        rtone: if rt { original.rtone } else { rebuilt.rtone },
        ctone: if ct { original.ctone } else { rebuilt.ctone },
        ..original.clone()
    }
}

fn rebuild(m: &'static Model, image: &[u8]) -> Vec<u8> {
    let slots: Vec<SlotChannel> = (0..CHANNEL_COUNT)
        .filter(|&s| is_used(image, s))
        .map(|s| {
            let rec = read_record(image, s);
            SlotChannel { slot: s, name: rec.name(), channel: decode_channel(&rec) }
        })
        .collect();
    build_codeplug(m, &model(), &slots, &[], image).unwrap().image
}

#[test]
fn both_images_decode_every_used_memory_sensibly() {
    for (m, image, used) in [(&IC2730A, chirp_a(), 4), (&IC2730E, chirp_e(), 26)] {
        let image = restore_image(m, &image).unwrap().to_vec();
        let mems = memory::decode_memories(&image);
        assert_eq!(mems.len(), used, "{}", m.short);
        for d in &mems {
            assert!(layout::covers(m, d.rx_mhz), "{} memory {} at {}", m.short, d.slot, d.rx_mhz);
            assert!(d.name.chars().all(|c| c.is_ascii_graphic() || c == ' '), "{:?}", d.name);
        }
    }
    // Spot values, CHIRP's own decode of the same bytes.
    let e = chirp_e();
    let m2 = decode_channel(&read_record(&e, 2));
    assert_eq!((m2.rx_freq, m2.duplex.as_deref(), m2.offset), (145.7875, Some("-"), Some(1.0)));
    let m0 = decode_channel(&read_record(&e, 0));
    assert_eq!((m0.mode.as_deref(), m0.tone_mode.as_deref(), m0.ctcss_uplink), (Some("NFM"), Some("Tone"), Some(123.0)));
}

#[test]
fn rebuilding_each_image_from_its_own_memories_changes_only_what_the_app_cannot_carry() {
    for (m, file) in [(&IC2730A, chirp_a()), (&IC2730E, chirp_e())] {
        let image = restore_image(m, &file).unwrap().to_vec();
        let out = rebuild(m, &image);
        for s in (0..CHANNEL_COUNT).filter(|&s| is_used(&image, s)) {
            let (a, b) = (read_record(&image, s), read_record(&out, s));
            assert_eq!(b, expected(&a, &b), "{} memory {s}", m.short);
        }
        // Outside the used records, the only bytes that may move are the A
        // image's bank entries of used memories: its factory `9F FF` becomes
        // `1F 00`, the form CS-2730 rewrites every entry to. The E image's bank
        // table — with its measured 6.25 kHz bits — and both bitmaps come back
        // exactly.
        let record_of = |i: usize| (i < CHANNEL_COUNT * REC_LEN).then_some(i / REC_LEN);
        let entry_of = |i: usize| (BANK_TABLE..BANK_TABLE + 2 * CHANNEL_COUNT).contains(&i).then(|| (i - BANK_TABLE) / 2);
        let moved: Vec<usize> = (0..IMAGE_LEN)
            .filter(|&i| image[i] != out[i])
            .filter(|&i| !record_of(i).is_some_and(|s| is_used(&image, s)))
            .filter(|&i| !(m.short == "IC-2730A" && entry_of(i).is_some_and(|s| is_used(&image, s))))
            .collect();
        assert!(moved.is_empty(), "{}: {moved:x?}", m.short);
        if m.short == "IC-2730E" {
            assert_eq!(&out[BANK_TABLE..BANK_TABLE + 2 * CHANNEL_COUNT], &image[BANK_TABLE..BANK_TABLE + 2 * CHANNEL_COUNT]);
        }
        assert_eq!(&out[EMPTY_BITMAP..EMPTY_BITMAP + 125], &image[EMPTY_BITMAP..EMPTY_BITMAP + 125]);
    }
}

#[test]
fn names_are_six_characters_space_padded() {
    let e = chirp_e();
    assert_eq!(read_record(&e, 6).name, *b"A47JBH");
    assert_eq!(read_record(&e, 2).name, *b"A62A  ");
    assert_eq!(NAME_LEN, 6);
}

#[test]
fn chirps_metadata_is_dropped_and_checked() {
    let e = chirp_e();
    assert!(e.len() > IMAGE_LEN);
    assert_eq!(restore_image(&IC2730E, &e).unwrap().len(), IMAGE_LEN);
    let err = restore_image(&IC2730A, &e).unwrap_err();
    assert!(err.contains("IC-2730E"), "{err}");
    // The A image is raw: no metadata, accepted for either model.
    assert!(restore_image(&IC2730E, &chirp_a()).is_ok());
}
