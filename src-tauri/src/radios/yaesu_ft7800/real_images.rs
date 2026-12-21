//! The codec against bytes these radios wrote, and against what G4HFQ's
//! programmers showed for images built to tell one reading from another.

use serde_json::json;

use super::layout::{check_image, Layout, FT7800 as L78, FT8800 as L88, FT8900 as L89};
use super::memory::*;
use super::settings::{apply_settings, decode_settings, parse_schema};
use super::*;
use crate::commands::export::{SlotBank, SlotChannel};
use crate::models::Channel;

pub(crate) fn img(name: &str) -> Vec<u8> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/radios/yaesu_ft7800/testdata").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Each model with CHIRP's radio-written image and its form. The FT-7800 and
/// FT-7900 share both.
pub(crate) fn cases() -> [(&'static Variant, Vec<u8>, &'static str); 4] {
    [
        (&FT7800, img("chirp-ft7800.img"), crate::seed::YAESU_FT7800_SCHEMA),
        (&FT7900, img("chirp-ft7800.img"), crate::seed::YAESU_FT7800_SCHEMA),
        (&FT8800, img("chirp-ft8800.img"), crate::seed::YAESU_FT8800_SCHEMA),
        (&FT8900, img("chirp-ft8900.img"), crate::seed::YAESU_FT8900_SCHEMA),
    ]
}

pub(crate) fn fm(rx: f64, tx: f64) -> Channel {
    Channel {
        rx_freq: rx,
        tx_freq: Some(tx),
        mode: Some("FM".into()),
        dcs_polarity: "NN".into(),
        cross_mode: "Tone->Tone".into(),
        ..Default::default()
    }
}

fn fresh(l: &Layout, c: &Channel) -> Rec {
    encode_channel(l, c, &[0; 16]).unwrap()
}

/// The anchor: every memory in use, decoded and written back over itself, name
/// and skips included — byte for byte, on every side.
#[test]
fn the_radio_written_images_re_encode_to_themselves() {
    for (v, image, _) in cases() {
        let l = v.layout;
        check_image(l, v.short, &image).unwrap();
        let mut again = image.clone();
        let mut used = Vec::new();
        for side in l.sides {
            used.push(0);
            for slot in (0..l.slots).filter(|&s| is_used(&read_record(&image, side, s))) {
                let m = read_record(&image, side, slot);
                let out = encode_channel(l, &decode_channel(l, &m), &m).unwrap();
                assert_eq!(out, m, "{} memory {}", v.short, slot + 1);
                store(l, &mut again, side, slot, &out, &name_text(l, &image, side, slot));
                *used.last_mut().unwrap() += 1;
            }
        }
        assert!(again == image, "{}", v.short);
        let want: &[usize] = match v.short {
            "FT-8800" => &[34, 36],
            _ => &[12],
        };
        assert_eq!(used, want, "{}", v.short);
    }
}

/// The FT-7800 image rebuilt whole from its channels and its two banks. A
/// memory in both banks stays in both.
#[test]
fn the_ft7800_image_rebuilds_from_its_channels_and_banks() {
    let (v, image, _) = cases().into_iter().next().unwrap();
    let side = &L78.sides[0];
    let channels: Vec<SlotChannel> = (0..L78.slots)
        .filter(|&s| is_used(&read_record(&image, side, s)))
        .map(|slot| SlotChannel {
            slot,
            name: name_text(&L78, &image, side, slot),
            channel: decode_channel(&L78, &read_record(&image, side, slot)),
        })
        .collect();
    let banks: Vec<SlotBank> = (0..2)
        .map(|b| SlotBank {
            name: format!("{b}"),
            slots: (0..L78.slots).filter(|&s| in_bank(&L78, &image, side, b, s)).collect(),
        })
        .collect();
    // CHIRP reads the same two banks: 1-5, and 1 with 6-12.
    assert_eq!(banks[0].slots, [0, 1, 2, 3, 4]);
    assert_eq!(banks[1].slots, [0, 5, 6, 7, 8, 9, 10, 11]);
    let model = crate::seed::test_model("FT-7800");
    let built = program::build_image(v, &model, &channels, &banks, &image).unwrap();
    assert!(built.image == image && built.warnings.is_empty());
}

/// The settings block (0x32-0x47) of the factory saves G4HFQ ships. Every menu
/// reads as its manual's default — the check CHIRP's own reading fails for the
/// FT-7800's scan resume (it says HOLD) and ARTS interval (it says 15 sec).
#[test]
fn the_factory_blocks_read_as_the_manuals_defaults() {
    let block = |base: &[u8], hex: &str| {
        let mut b = base.to_vec();
        for (i, x) in hex.split(' ').enumerate() {
            b[0x32 + i] = u8::from_str_radix(x, 16).unwrap();
        }
        b
    };
    let [(v78, i78, s78), _, (v88, i88, s88), (v89, i89, s89)] = cases();
    let d = decode_settings(v78.fields, &block(&i78, "00 00 23 00 00 00 51 00 00 06 60 20 21 1c 1b 00 10 11 a0 03 39 aa"), s78).unwrap();
    for (k, want) in [
        ("apo", json!("OFF")), ("ar_bep", json!("IN RANGE")), ("ar_int", json!("25 sec")), ("ars", json!(true)),
        ("beep", json!("KEY+SC")), ("cwid_on", json!(false)), ("dcs_nr", json!("T/RX N")), ("dimmer", json!("DIM 1")),
        ("dt_dly", json!("450 ms")), ("dt_spd", json!("50 ms")), ("edg_bep", json!(false)), ("hm_rev", json!("REV")),
        ("hyper", json!("1-AUTO")), ("inet", json!("INT.COD")), ("int_cd", json!("CODE 1")), ("int_mr", json!("d1")),
        ("mic", json!("MH-48")), ("pkt_mic", json!(false)), ("pkt_spd", json!("1200 bps")), ("prg_pnl", json!("WX")),
        ("prg_p1", json!("BAND")), ("prg_p2", json!("V/M")), ("prg_p3", json!("TONE")), ("prg_p4", json!("LOW")),
        ("rf_sql", json!("OFF")), ("pri_rvt", json!(false)), ("rx_auto", json!(true)), ("ssrch", json!("SINGLE")),
        ("resume", json!("BUSY")), ("scn_md", json!("MEM")), ("split", json!(false)), ("tot", json!("6 min")),
        ("vfo_bnd", json!("BND ON")), ("wx_alt", json!(false)),
    ] {
        assert_eq!(d[k], want, "FT-7900 {k}");
    }
    let common = [
        ("apo", json!("OFF")), ("arts", json!("IN RANGE")), ("beep", json!(true)), ("cwid_on", json!(false)),
        ("dimmer", json!("DIM 1")), ("dt_dly", json!("450 ms")), ("dt_spd", json!("50 ms")), ("hyper", json!("MANUAL")),
        ("inet", json!("INT.COD")), ("int_cd", json!("CODE 1")), ("int_mr", json!("d1")), ("key_mod", json!("KEY 1")),
        ("lock", json!(false)), ("lockt", json!("OFF")), ("mute", json!("OFF")), ("prg_p1", json!("BAND")),
        ("prg_p2", json!("VFO/MR")), ("prg_p3", json!("TONE")), ("prg_p4", json!("LOW")), ("rf_sql_l", json!("OFF")),
        ("rf_sql_r", json!("OFF")), ("resume", json!("TIME")), ("spcont_l", json!("EXT")), ("spcont_r", json!("EXT")),
        ("tot", json!("6 min")),
    ];
    let main = [
        ("ars", json!(true)), ("vfo_bnd", json!("BND ON")), ("dsp_sub", json!("FREQ")), ("pckt_s", json!("1200 bps")),
        ("pckt_b", json!("MAIN")), ("scan_m_l", json!("MEM")), ("scan_m_r", json!("MEM")), ("vfo_tr", json!(false)),
        ("aut_am", json!(true)),
    ];
    let d = decode_settings(v88.fields, &block(&i88, "00 30 00 00 00 00 41 00 00 06 00 21 22 1d 1c 00 10 01 20 02 3a aa"), s88).unwrap();
    for (k, want) in common.iter().chain(&main) {
        assert_eq!(&d[*k], want, "FT-8800 {k}");
    }
    let d = decode_settings(v89.fields, &block(&i89, "00 b0 00 00 00 00 81 01 00 06 00 21 22 1d 1c 00 10 01 60 02 7a aa"), s89).unwrap();
    for (k, want) in &common {
        assert_eq!(&d[*k], want, "FT-8900 {k}");
    }
}

#[test]
fn every_form_field_has_a_table_row_and_the_images_round_trip() {
    for (v, image, schema) in cases() {
        let mut keys: Vec<String> = parse_schema(schema).unwrap().into_iter().map(|f| f.key).collect();
        let mut rows: Vec<String> = v.fields.iter().map(|f| f.key.to_string()).collect();
        keys.sort();
        rows.sort();
        assert_eq!(keys, rows, "{}", v.short);
        assert_eq!(keys.len(), match v.short { "FT-8800" => 52, "FT-8900" => 43, _ => 54 });
        let d = decode_settings(v.fields, &image, schema).unwrap();
        let mut again = image.clone();
        let (_, notes) = apply_settings(v.fields, &mut again, schema, &d).unwrap();
        assert!(notes.is_empty() && again == image, "{}: {notes:?}", v.short);
    }
    let (v, image, schema) = cases().into_iter().nth(2).unwrap();
    assert_eq!(decode_settings(v.fields, &image, schema).unwrap()["cwid"], json!("N0MOR1"));
}

/// Values where G4HFQ's programmers put them, including the ones CHIRP does
/// not offer, and refusals.
#[test]
fn settings_land_where_the_programmers_put_them() {
    let [(v78, mut a, s78), _, (v88, mut b, s88), (v89, mut c, s89)] = cases();
    let set = |v: &Variant, i: &mut Vec<u8>, s, j: Value| apply_settings(v.fields, i, s, &j).unwrap();
    let (n, notes) = set(v78, &mut a, s78, json!({
        "rf_sql": "S-FULL", "int_cd": "CODE F", "int_mr": "d16", "hyper": "AUTO", "beep": "KEY+SC", "cwid": "w8abc",
        "dtmf_15": "123a*#", "prg_p1": "WX", "lock": "ALL", "resume": "TIME", "ar_int": "15 sec"}));
    assert_eq!((n, notes.len()), (11, 0), "{notes:?}");
    assert_eq!((a[0x41], a[0x42], a[0x43] >> 3 & 3, a[0x44] & 0xA0), (9, 0xFF, 1, 0xA0));
    assert_eq!((a[0x3C] >> 4, a[0x3D], a[0x46] >> 2 & 3), (0xF, 41, 0));
    assert_eq!(&a[0x218..0x21E], &[32, 8, 10, 11, 12, 0xFF]);
    assert_eq!(&a[0xC8 + 240..0xC8 + 247], &[1, 2, 3, 10, 14, 15, 0xFF]);
    set(v88, &mut b, s88, json!({"rf_sql_l": "S-9", "rf_sql_r": "S-FULL", "arts": "ALWAYS", "pckt_b": "L-FIX"}));
    assert_eq!((b[0x41], b[0x3C] >> 4 & 1, b[0x32] >> 6), (0x98, 1, 2));
    set(v89, &mut c, s89, json!({"arts": "ALWAYS", "cwid": "K1", "dtmf_0": "9"}));
    assert_eq!((c[0x44] >> 7, c[0x3C] & 0x10, &c[0xE8..0xEB], c[0x108]), (1, 0, &[20u8, 1, 0xFF][..], 9));
    // RPTR's stored value is disputed (25 or 42): neither is named or touched.
    for raw in [25, 42] {
        a[0x3E] = raw;
        assert!(decode_settings(v78.fields, &a, s78).unwrap()["prg_p2"].is_null());
    }
    let before = a.clone();
    let (n, notes) = set(v78, &mut a, s78, json!({
        "rf_sql": "S-1", "cwid": "TOOLONG", "dtmf_0": "12G", "ars": "yes", "apo": null, "dtmf_1": " "}));
    assert_eq!((n, notes.len()), (0, 4), "{notes:?}");
    assert!(a == before);
}

/// The probes FTB8800, FTB8900 and FTB7800 read back: the shift's twelve bits,
/// both sides' banks, and each side's six skip tables.
#[test]
fn memories_sit_where_the_programmers_read_them() {
    // 52.00 MHz: 0.80 with the low spare bit of name cell 1 set.
    let mut c = fm(146.12, 146.12 + 52.0);
    for l in [&L88, &L89] {
        let m = fresh(l, &c);
        assert_eq!(m[10..16].iter().map(|b| b >> 6).collect::<Vec<_>>(), [1, 0, 0, 1, 0, 0], "{:?}", l.record);
        assert_eq!(decode_channel(l, &m).offset, Some(52.0));
    }
    // 13.40 MHz on the FT-7800 needs the byte CHIRP leaves out.
    c.tx_freq = Some(146.12 + 13.4);
    assert_eq!(fresh(&L78, &c)[11..13], [1, 12]);

    let mut image = img("chirp-ft8800.img");
    let (left, right) = (&L88.sides[0], &L88.sides[1]);
    set_in_bank(&L88, &mut image, right, 0, 10, true);
    assert_eq!(image[0x4BC8 + 10 * 64 + 1], 0x20, "right bank 1 is the eleventh table");
    // Hyper 1: table 0 left, table 1 right; the anchor's one skip is Hyper 2's.
    assert_eq!(skips(&L88, &image, left, 45), [0, 1, 0, 0, 0, 0]);
    image[0x50C8 + 128] = 0x40;
    assert_eq!(skips(&L88, &image, right, 0), [1, 0, 0, 0, 0, 0]);
}

#[test]
fn modes_power_steps_and_tones() {
    let mut c = fm(446.0, 446.0);
    c.mode = Some("NFM".into());
    c.power = Some("Low".into());
    let (a, b, d) = (fresh(&L78, &c), fresh(&L88, &c), fresh(&L89, &c));
    assert_eq!((a[0], a[8] >> 6, b[0], b[4] >> 2 & 3, d[4] >> 6, d[4] >> 2 & 3), (0xA0, 3, 0xA0, 3, 1, 3));
    c.mode = Some("AM".into());
    c.power = Some("Med".into());
    let (a, b, d) = (fresh(&L78, &c), fresh(&L88, &c), fresh(&L89, &c));
    assert_eq!((a[0], a[8] >> 6, b[0], b[4] >> 2 & 3, d[4] >> 6), (0x90, 1, 0x90, 1, 2));
    // The FT-8900's right band stops at 480 MHz and starts at 108.
    assert_eq!((d[0] & 0x10, fresh(&L89, &fm(29.6, 29.6))[0] & 0x10), (0x10, 0));
    // No 5 kHz step above 700 MHz.
    assert_eq!(fresh(&L78, &fm(851.0125, 851.0125))[4] >> 4, 2);
    assert_eq!(fresh(&L88, &fm(852.04, 852.04))[4] >> 4, 1);

    let mut c = fm(146.0, 146.6);
    c.tone_mode = Some("Cross".into());
    c.cross_mode = "Tone->DTCS".into();
    c.ctcss_uplink = Some(123.0);
    c.dcs_rx_code = Some("754".into());
    assert_eq!(fresh(&L78, &c)[4] & 7, 6, "the FT-7800's split tone");
    let m = fresh(&L88, &c);
    assert_eq!((m[4] & 3, m[8] & 0x3F), (1, 18), "the TX half is kept");
    c.cross_mode = "DTCS->Tone".into();
    c.dcs_code = Some("023".into());
    c.ctcss_downlink = Some(88.5);
    for l in [&L88, &L89] {
        assert!(encode_channel(l, &c, &[0; 16]).unwrap_err().contains("mutes the receiver"));
    }
    assert_eq!(fresh(&L78, &c)[4] & 7, 7);
}

#[test]
fn another_channel_in_a_slot_inherits_nothing() {
    for (v, mut image, _) in cases() {
        let l = v.layout;
        let side = &l.sides[0];
        let at = side.memory;
        for t in side.skips {
            image[*t] |= 0x40;
        }
        if v.short == "FT-8900" {
            image[at] |= 0x20;
        }
        let old = read_record(&image, side, 0);
        let same = encode_channel(l, &decode_channel(l, &old), &old).unwrap();
        let name = name_text(l, &image, side, 0);
        store(l, &mut image, side, 0, &same, &name);
        assert!(skips(l, &image, side, 0).iter().all(|&s| s == 1), "{} keeps its skips", v.short);
        let new = encode_channel(l, &fm(147.0, 147.0), &old).unwrap();
        store(l, &mut image, side, 0, &new, "new~1");
        assert!(skips(l, &image, side, 0).iter().all(|&s| s == 0), "{}", v.short);
        assert_eq!(name_text(l, &image, side, 0), "NEW1");
        store(l, &mut image, side, 0, &new, "");
        assert_eq!(name_text(l, &image, side, 0), "");
    }
}

/// What the encoder refuses is left out before the radio is touched, with the
/// reason, and the rest of the codeplug goes ahead.
#[test]
fn a_channel_the_radio_cannot_store_is_excluded_up_front() {
    use crate::commands::export::exclusion_reason;
    let mut two_tones = fm(146.94, 146.34);
    two_tones.tone_mode = Some("TSQL".into());
    two_tones.ctcss_uplink = Some(100.0);
    two_tones.ctcss_downlink = Some(123.0);
    let off_step = fm(146.0, 146.00625);
    let mut dcs_only = fm(146.94, 146.34);
    dcs_only.tone_mode = Some("Cross".into());
    dcs_only.cross_mode = "DTCS->".into();
    dcs_only.dcs_code = Some("023".into());
    for name in ["FT-60", "FT-7800", "FT-7900", "FT-8800", "FT-8900"] {
        let model = crate::seed::test_model(name);
        assert_eq!(exclusion_reason(&fm(146.94, 146.34), &model), None, "{name}");
        let why = exclusion_reason(&two_tones, &model).unwrap();
        assert!(why.contains(name) && why.contains("one tone for both"), "{why}");
        assert!(exclusion_reason(&off_step, &model).unwrap().contains("step"), "{name}");
        let dcs = exclusion_reason(&dcs_only, &model);
        assert_eq!(dcs.is_some(), name.starts_with("FT-88") || name.starts_with("FT-89"), "{name}: {dcs:?}");
    }
}

/// One codeplug, both sides of the FT-8800, banks and all; "off" is simplex
/// and said so; a codeplug with nothing in memory 1 is refused.
#[test]
fn the_ft8800_gets_the_codeplug_on_both_sides() {
    let (v, image, _) = cases().into_iter().nth(2).unwrap();
    let model = crate::seed::test_model("FT-8800");
    let mut wx = fm(162.55, 162.55);
    wx.duplex = Some("off".into());
    let chs = vec![
        SlotChannel { slot: 0, name: "CALL".into(), channel: fm(146.52, 146.52) },
        SlotChannel { slot: 1, name: "WX".into(), channel: wx },
    ];
    let banks: Vec<SlotBank> = (0..11).map(|i| SlotBank { name: format!("L{i}"), slots: vec![1] }).collect();
    let built = program::build_image(v, &model, &chs, &banks, &image).unwrap();
    check_image(&L88, v.short, &built.image).unwrap();
    for side in L88.sides {
        assert_eq!((0..512).filter(|&s| is_used(&read_record(&built.image, side, s))).count(), 2);
        assert_eq!(name_text(&L88, &built.image, side, 1), "WX");
        assert!(in_bank(&L88, &built.image, side, 9, 1) && !in_bank(&L88, &built.image, side, 0, 0));
    }
    assert_eq!((built.banks_written, built.warnings.len()), (10, 2), "{:?}", built.warnings);
    assert!(built.warnings[0].contains("WX") && built.warnings[1].contains("\"L10\""));
    let e = program::build_image(v, &model, &chs[1..], &[], &image).err().unwrap();
    assert!(e.contains("Memory 1"), "{e}");
}
