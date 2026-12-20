use serde_json::json;

use super::VARIANT;
use crate::commands::export::{channel_fit, ChannelFit, SlotChannel};
use crate::models::Channel;
use crate::radios::tidradio_tdh8::fake_tests::FakeTdh8;
use crate::radios::tidradio_tdh8::settings::{apply_profile_settings_for, decode_settings_from_image, rejected_settings};
use crate::radios::tidradio_tdh8::{decode_channels, download, ident, patch_image, restore_write, IDENT_OPEN};
use crate::radios::fake_port::FakePort;
use crate::seed::TIDRADIO_TDH3PLUS_SCHEMA as SCHEMA;

fn slot(slot: usize, rx: f64, mode: &str) -> SlotChannel {
    SlotChannel {
        slot,
        name: format!("CH{}", slot + 1),
        channel: Channel {
            rx_freq: rx,
            mode: Some(mode.into()),
            dcs_polarity: "NN".into(),
            ..Default::default()
        },
    }
}

#[test]
fn am_is_a_bit_of_the_channel_and_is_receive_only() {
    let model = crate::seed::test_model("TD-H3 Plus");
    let mut image = vec![0xFFu8; VARIANT.layout.image_len()];
    let slots = [slot(0, 121.5, "AM"), slot(1, 243.0, "AM"), slot(2, 146.52, "FM"), slot(3, 146.55, "NFM")];
    patch_image(&VARIANT, &model, &mut image, &slots);
    let d = decode_channels(&VARIANT, &image);
    let got: Vec<_> = d.iter().map(|c| (c.mode.as_str(), c.tx_mhz.is_some())).collect();
    assert_eq!(got, [("AM", false), ("AM", false), ("FM", true), ("NFM", true)]);
    // Channel 1's record: not narrow, AM bit set.
    assert_eq!(image[8 + 16 + 14] & 0x08, 0);
    assert_eq!(image[8 + 16 + 15], 1);
    assert!(image[VARIANT.layout.written_len()..].iter().all(|&b| b == 0xFF));
}

/// Seen on a real one's screen: 0 Low, 1 High, and 2 (left by the TD-H3 driver) High.
#[test]
fn stored_power_reads_as_the_radio_shows_it() {
    let model = crate::seed::test_model("TD-H3 Plus");
    let mut image = vec![0xFFu8; VARIANT.layout.image_len()];
    patch_image(&VARIANT, &model, &mut image, &[slot(0, 146.52, "FM")]);
    for (stored, shown) in [(0u8, "Low"), (1, "High"), (2, "High")] {
        image[8 + 16 + 14] = stored << 4;
        assert_eq!(decode_channels(&VARIANT, &image)[0].power, shown);
    }
}

/// A radio with the TD-H3's calibration and nothing above 0x3000 is refused; a
/// Plus, calibration blank, is not; nor is one with both.
#[test]
fn a_plain_td_h3_is_refused() {
    let read = |tune: u8, ext: u8| {
        let mut r = FakeTdh8::new(&VARIANT, IDENT_OPEN);
        r.mem[0x1F50..0x1F70].fill(tune);
        r.mem[0x3000..0x3140].fill(ext);
        let mut p = FakePort::new(r);
        let id = ident(&mut p, &VARIANT).unwrap();
        download(&mut p, &VARIANT, &id)
    };
    assert!(read(0x32, 0xFF).unwrap_err().contains("Pick the TD-H3 model"));
    assert!(read(0xFF, 0x00).is_ok());
    assert!(read(0xFF, 0xFF).is_ok());
    assert!(read(0x32, 0x00).is_ok());
}

/// The Plus's own restore must not land on a TD-H3, whose ident is the same.
#[test]
fn a_plus_backup_is_not_written_to_a_td_h3() {
    let run = |tune: u8| {
        let mut r = FakeTdh8::new(&VARIANT, IDENT_OPEN);
        r.mem[0x1F50..0x1F70].fill(tune);
        let mut p = FakePort::new(r);
        let mut image = vec![0u8; VARIANT.layout.image_len()];
        image[0x1F58..0x1F78].fill(0xFF);
        (restore_write(&mut p, &VARIANT, &image), p.radio)
    };
    let (res, radio) = run(0x32);
    assert!(res.unwrap_err().contains("erase the radio's calibration"));
    assert!(radio.writes.is_empty());
    let (res, radio) = run(0xFF);
    res.unwrap();
    assert_eq!(radio.writes, (0..0x1F80).step_by(0x20).collect::<Vec<u16>>());
    assert_eq!(radio.ends, 1);
}

#[test]
fn only_the_plus_carries_the_power_cycle_tip() {
    use crate::radios::driver::RadioDriver;
    assert!(super::DRIVER.connection_hint().unwrap().contains("off and on"));
    assert!(crate::radios::tidradio_tdh8::DRIVER.connection_hint().is_none());
}

/// AM inside a transmit band: the preview has to say what the write does.
#[test]
fn the_preview_says_am_is_receive_only() {
    let model = crate::seed::test_model("TD-H3 Plus");
    let fit = |rx: f64, mode: &str| channel_fit(&slot(0, rx, mode).channel, &model);
    assert!(matches!(fit(243.0, "AM"), ChannelFit::ReceiveOnly(r) if r.contains("does not transmit AM")));
    assert!(matches!(fit(121.5, "AM"), ChannelFit::ReceiveOnly(_)));
    assert!(matches!(fit(243.0, "FM"), ChannelFit::Included));
}

#[test]
fn a_message_the_radio_cannot_hold_is_named() {
    let image = vec![0xFFu8; VARIANT.layout.image_len()];
    let settings = json!({"poweron_msg.msg1": "CAFÉ", "poweron_msg.msg2": "OK", "group1": ""});
    let r = rejected_settings(SCHEMA, &settings, |one| {
        apply_profile_settings_for(&VARIANT, &mut image.clone(), SCHEMA, one)
    })
    .unwrap();
    assert_eq!(r.len(), 1);
    assert!(r[0].starts_with("Power-On Message 1 (\"CAFÉ\""), "{r:?}");
}

#[test]
fn every_setting_is_inside_the_written_range() {
    for f in VARIANT.layout.fields {
        assert!(f.at + f.len <= VARIANT.layout.written_len(), "{}", f.key);
    }
}

/// `TDH3PLUS_IMG`: a whole download of a real Plus (gitignored, so not in CI).
#[test]
fn a_real_plus_image_decodes_and_reencodes_unchanged() {
    let Ok(path) = std::env::var("TDH3PLUS_IMG") else { return };
    let image = std::fs::read(path).unwrap();
    assert_eq!(image.len(), VARIANT.layout.image_len());
    assert_eq!(decode_channels(&VARIANT, &image).len(), 58);
    let s = decode_settings_from_image(&VARIANT, &image, SCHEMA).unwrap();
    assert_eq!(s["poweron_msg.msg1"], json!("WW8L"));
    let blank: Vec<_> = s.as_object().unwrap().iter().filter(|(_, v)| v.is_null()).collect();
    assert!(blank.is_empty(), "{blank:?}");
    assert_eq!((&s["display"], &s["hangtime"], &s["lang"]), (&json!("Dual"), &json!("3.0s"), &json!("English")));
    let mut again = image.clone();
    apply_profile_settings_for(&VARIANT, &mut again, SCHEMA, &s.to_string()).unwrap();
    assert!(again == image, "re-encoding its own settings changed the image");
}
