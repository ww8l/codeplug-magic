//! The anchors: CHIRP's four FT-817-family test images, every one written by
//! a radio (their unknown bits are set in ways no encoder here or in CHIRP
//! produces; first committed 2012 and 2018 and never edited since). The
//! FT-818's memories were written by CHIRP and its settings by the radio.
//!
//! Each image's own memories are decoded and re-encoded through the channel
//! model and must come back byte-identical, and a program of a radio's own
//! channels into its own image changes nothing.
//!
//! The one departure from CHIRP is memories 42, 58 and 84 of the FT-817ND
//! image: `duplex` + with `is_duplex` clear. CHIRP reads them as simplex;
//! FTBasicMMO reads them as + 1.6 MHz, and this driver follows it
//! (`memory.rs`). They still re-encode to the radio's bytes.

use super::layout::{Layout, CHANNEL_COUNT, ENTRY_LEN, FT817, FT817ND, FT818, PMS_COUNT};
use super::memory::{
    decode_channel, decode_memory, encode_channel, encode_memory, existing_memory, is_visible, mode_text,
    read_memory, tag_text,
};
use super::program::{build_image, decode_sample};
use super::settings::tests::{ft818_us, img};
use crate::commands::export::SlotChannel;

fn anchors() -> Vec<(&'static str, &'static Layout, Vec<u8>)> {
    vec![
        ("chirp-ft817.img", &FT817, img("chirp-ft817.img")),
        ("chirp-ft817nd.img", &FT817ND, img("chirp-ft817nd.img")),
        ("chirp-ft817nd-us.img", &FT817ND, img("chirp-ft817nd-us.img")),
        ("chirp-ft818nd.img", &FT818, img("chirp-ft818nd.img")),
        ("ft818 US (synthetic)", &FT818, ft818_us()),
    ]
}

#[test]
fn every_record_of_every_anchor_re_encodes_byte_identically() {
    for (name, l, image) in anchors() {
        assert!(l.accepts_len(image.len()), "{name}: {} bytes", image.len());
        for slot in 0..CHANNEL_COUNT + PMS_COUNT {
            let at = l.memory_offset(slot);
            let raw: [u8; ENTRY_LEN] = image[at..at + ENTRY_LEN].try_into().unwrap();
            assert_eq!(encode_memory(&decode_memory(&raw)), raw, "{name} slot {slot}");
        }
    }
}

/// Every memory the channel library can carry re-encodes through it to the
/// radio's own bytes, and programming them back into the image changes
/// nothing but the visible bits of the ones it cannot (DIG, PKT and CWR
/// memories, which a program replaces like any other slot the codeplug does
/// not fill).
#[test]
fn writing_a_radios_own_channels_back_changes_nothing() {
    let model = crate::seed::test_model("FT-817ND");
    let (mut total, mut digital) = (0, Vec::new());
    for (name, l, image) in anchors() {
        let mut slots = Vec::new();
        let mut skipped = Vec::new();
        for slot in 0..CHANNEL_COUNT {
            if !is_visible(l, &image, slot) {
                continue;
            }
            let base = existing_memory(l, &image, slot).expect("a visible memory is filled");
            let channel = decode_channel(&base);
            match encode_channel(&channel, &tag_text(&base), Some(&base)) {
                Ok(m) => assert_eq!(encode_memory(&m), encode_memory(&base), "{name} memory {}", slot + 1),
                Err(e) => {
                    assert!(
                        ["DIG", "PKT", "CWR"].contains(&mode_text(&base)),
                        "{name} memory {}: {e}",
                        slot + 1
                    );
                    skipped.push(slot);
                    continue;
                }
            }
            slots.push(SlotChannel { slot, name: tag_text(&base), channel });
        }
        total += slots.len() + skipped.len();
        let built = build_image(l, &model, &slots, &image).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut want = image.clone();
        for &slot in &skipped {
            want[l.visible + slot / 8] &= !(1 << (slot % 8));
        }
        assert!(built == want, "{name}: programming its own channels changed the image");
        digital.push((name, skipped.len()));
    }
    assert_eq!(total, 2 + 102 + 8 + 200 + 200, "CHIRP's four images hold 312 visible memories, the synthetic US one 200 more");
    println!("memories the channel library cannot carry: {digital:?}");
}

#[test]
fn the_three_switched_off_shifts_decode_as_ftbasicmmo_reads_them() {
    let image = img("chirp-ft817nd.img");
    for mem in [42, 58, 84] {
        let m = read_memory(&FT817ND, &image, mem - 1);
        assert!(!m.is_duplex, "memory {mem}");
        let c = decode_channel(&m);
        assert_eq!(c.duplex.as_deref(), Some("+"), "memory {mem}");
        assert!((c.offset.unwrap() - 1.6).abs() < 1e-9, "memory {mem}");
    }
    let sample = decode_sample(&FT817ND, &image);
    let s42 = sample.iter().find(|s| s.index == 42).unwrap();
    assert_eq!(s42.shift.as_deref(), Some("+1.600"));
}
