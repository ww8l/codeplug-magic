use super::*;
use crate::commands::export::{channel_fit, memory_fit, ChannelFit, CodeplugGroup};
use crate::radios::kenwood_thd75::d75::{D75File, RADIO_BODY_LEN};

fn model() -> RadioModel {
    RadioModel {
        display_name: "Kenwood TH-D75 (OpenD74)".into(),
        driver_key: Some("kenwood_thd75_opend74".into()),
        max_name_length: Some(16),
        analog_capable: true,
        dmr_capable: true,
        dstar_capable: true,
        ysf_capable: true,
        ..RadioModel::default()
    }
}

fn row(name: &str, mode: &str, rx: f64) -> ExpandedChannel {
    ExpandedChannel {
        channel: Channel {
            id: 1,
            name_long: Some(name.into()),
            mode: Some(mode.into()),
            rx_freq: rx,
            ..Channel::default()
        },
        tg_label: None,
        timeslot: None,
        tg_number: None,
        tg_call_type: None,
        tg_inline: false,
    }
}

fn dmr(name: &str, tg: i64, label: &str, slot: i64, cc: Option<i64>) -> ExpandedChannel {
    let mut e = row(name, "DMR", 438.8);
    e.channel.dmr_color_code = cc;
    e.tg_number = Some(tg);
    e.tg_label = Some(label.into());
    e.timeslot = Some(slot);
    e.tg_call_type = Some("Group".into());
    e
}

/// A body the stock parser accepts, filled so an unwritten byte shows.
fn file() -> D75File {
    let mut raw = vec![0xFF; 0x100];
    raw[..6].copy_from_slice(b"TH-D75");
    raw[8..13].copy_from_slice(b"V1.03");
    raw[0x10..0x16].copy_from_slice(b"TH-D75");
    raw[0x20] = 0;
    raw[0x80..0x82].copy_from_slice(b"K2");
    raw.extend(std::iter::repeat_n(0x5A, RADIO_BODY_LEN));
    D75File::parse(&raw).expect("synthetic save")
}

fn write_all(rows: &[ExpandedChannel]) -> (Vec<u8>, Vec<String>) {
    let refs: Vec<&ExpandedChannel> = rows.iter().collect();
    let m = model();
    let groups: [CodeplugGroup; 0] = [];
    let req = ExportRequest {
        channels: &refs,
        groups: &groups,
        model: &m,
        profile_settings: None,
        memory_group: &[],
    };
    let mut f = file();
    let (_, notes) = write(f.body_mut(), &req).expect("write");
    (f.body().to_vec(), notes)
}

fn rec(body: &[u8], slot: usize) -> &[u8] {
    let at = 0x4000 + (slot / 6) * 256 + (slot % 6) * 40;
    &body[at..at + 40]
}

fn text(field: &[u8]) -> String {
    String::from_utf8_lossy(field).trim_end_matches('\0').to_string()
}

fn name(body: &[u8], slot: usize) -> String {
    text(&body[0x10000 + slot * 16..][..16])
}

fn ur(body: &[u8], slot: usize) -> String {
    text(&rec(body, slot)[15..23])
}

#[test]
fn talkgroups_become_the_calls_opend74_reads() {
    for (tg, private, slot, want) in [
        (91, false, 2, "TG91"),
        (91, false, 1, "TG91/1"),
        (9990, true, 2, "PC9990"),
        (310_000, false, 2, "TG310000"),
        (3_100_000, false, 2, "T3100000"),
        (31_000, false, 1, "T31000/1"),
        (1_234_567, true, 2, "P1234567"),
        // `P25…` is P25, so this one has to spell PC out.
        (2501, true, 2, "PC2501"),
    ] {
        let got = dmr_ur(tg, private, slot).expect("fits");
        assert_eq!(got, want);
        assert!(got.len() <= UR_LEN && is_target(&got), "{got}");
    }
}

/// Eight characters is all there is. A call that does not fit must be refused:
/// cut short it is a valid call to somebody else.
#[test]
fn a_call_that_does_not_fit_is_refused_not_shortened() {
    assert!(dmr_ur(310_000, false, 1).is_err());
    assert!(dmr_ur(2_501_234, true, 2).is_err());
    assert!(dmr_ur(0, false, 2).is_err());
    assert!(dmr_ur(91, false, 3).is_err());
}

#[test]
fn target_recognition_follows_urparse() {
    for t in ["TG91", "T91/2", "PC25123", "P25", "P2510", "U1234567", "YSF", "YSF12", "NX202/5", "NXPC41280"] {
        assert!(is_target(t), "{t}");
    }
    for t in ["CQCQCQ", "REF030CL", "/W0QEYB", "", "T", "TG", "TG0", "TG91/3", "TEST", "P25ABC", "YSF100", "NX", "M17ECHO", "WW8L   B"] {
        assert!(!is_target(t), "{t}");
    }
}

/// The cases in OpenD74's own `dmr/test/cc_tag_check.c`.
#[test]
fn color_code_tags_read_as_opend74_reads_them() {
    for (n, want) in [
        ("DMR hs", None),
        ("DMR CC0", Some(0)),
        ("DMR W2XYZ CC3", Some(3)),
        ("cc12 DMR", Some(12)),
        ("DMR CC15 x", Some(15)),
        ("DMR CC16", None),
        ("DMR ACC3", None),
        ("DMR CC", None),
        ("DMR rptr     CC7", Some(7)),
    ] {
        assert_eq!(name_cc(n), want, "{n}");
    }
}

#[test]
fn a_long_name_gives_way_to_its_color_code() {
    let (body, notes) = write_all(&[
        dmr("Longmont North Repeater", 3108, "Colorado Statewide", 2, Some(12)),
        dmr("Longmont North Repeater", 91, "Worldwide", 1, Some(12)),
        dmr("Hotspot", 91, "World", 2, None),
        dmr("CC5 Club", 9, "Local", 2, Some(1)),
        dmr("Zero", 9, "Local", 2, Some(0)),
    ]);
    assert!(notes.is_empty(), "{notes:?}");
    let names: Vec<String> = (0..5).map(|i| name(&body, i)).collect();
    for (n, cc) in names.iter().zip([12, 12, 1, 1, 0]) {
        assert_eq!(name_cc(n).unwrap_or(DEFAULT_CC), cc, "{n}");
        assert!(n.len() <= 16, "{n}");
    }
    assert_ne!(names[0], names[1]);
    assert_eq!(names[2], "Hotspot World");
    assert_eq!((ur(&body, 0), ur(&body, 1)), ("TG3108".into(), "TG91/1".into()));
}

/// The stock writer marks equal names by cutting into their ends, which would take
/// the color code with it and leave the radio transmitting on 1.
#[test]
fn a_name_that_is_already_taken_keeps_its_color_code() {
    let analog = row("Longmont No CC12", "FM", 446.12);
    let (body, _) = write_all(&[analog, dmr("Longmont", 91, "No", 2, Some(12))]);
    assert_eq!(name(&body, 0), "Longmont No CC12");
    let got = name(&body, 1);
    assert_ne!(got, "Longmont No CC12");
    assert_eq!(name_cc(&got), Some(12), "{got}");

    // On the default code, with another code already in a full-length name.
    let (body, _) = write_all(&[
        row("CC1 CC5 Longmont", "FM", 446.12),
        dmr("CC5 Longmont Rpt", 91, "", 2, Some(1)),
    ]);
    let got = name(&body, 1);
    assert_ne!(got, name(&body, 0));
    assert_eq!(name_cc(&got), Some(1), "{got}");
}

/// Writing nothing would empty all 1000 memories.
#[test]
fn a_codeplug_with_nothing_left_in_it_is_refused() {
    let rows = [dmr("Too Long", 310_000, "X", 1, None), row("Bare DMR", "DMR", 438.8)];
    let refs: Vec<&ExpandedChannel> = rows.iter().collect();
    let m = model();
    let mut f = file();
    let before = f.body().to_vec();
    for channels in [&refs[..], &[]] {
        let req = ExportRequest {
            channels,
            groups: &[],
            model: &m,
            profile_settings: None,
            memory_group: &[],
        };
        let e = write(f.body_mut(), &req).expect_err("must be refused");
        assert!(e.contains("nothing was written"), "{e}");
        assert!(f.body() == before);
    }
}

/// The preview asks this, so a talkgroup that cannot be called is listed before the
/// write and not after it.
#[test]
fn a_talkgroup_that_does_not_fit_is_excluded_before_the_write() {
    let m = RadioModel { tx_bands: Some("[[430.0,450.0]]".into()), ..model() };
    for (ec, want) in [
        (dmr("a", 310_000, "X", 1, None), "TG310000"),
        (row("b", "DMR", 438.8), "needs a talkgroup"),
        (dmr("c", 91, "X", 2, Some(16)), "color code 16"),
    ] {
        let ChannelFit::Excluded(why) = memory_fit(&ec, &m) else { panic!("{want}") };
        assert!(why.contains(want), "{why}");
    }
    assert_eq!(memory_fit(&dmr("d", 91, "X", 2, Some(3)), &m), ChannelFit::Included);
}

/// A repeater keeps its shift but is plain DV, and carries no analog tone.
#[test]
fn a_dmr_repeater_is_dv_with_its_shift() {
    let mut e = dmr("Rptr", 3108, "CO", 2, Some(3));
    e.channel.tx_freq = Some(433.8);
    e.channel.offset = Some(5.0);
    e.channel.duplex = Some("-".into());
    e.channel.tone_mode = Some("Tone".into());
    e.channel.ctcss_uplink = Some(100.0);
    let (body, _) = write_all(&[e]);
    let r = rec(&body, 0);
    assert_eq!(u32::from_le_bytes(r[0..4].try_into().unwrap()), 438_800_000);
    assert_eq!(u32::from_le_bytes(r[4..8].try_into().unwrap()), 5_000_000);
    assert_eq!((r[9] >> 4) & 7, 1, "DV, not DR");
    assert_eq!(r[10], 2, "minus shift and no squelch flags");
    assert_eq!((text(&r[23..31]), text(&r[31..39])), ("DIRECT".into(), "DIRECT".into()));
}

#[test]
fn fusion_dstar_and_analog_land_where_they_should() {
    let mut p25 = row("P25 Parrot", "DSTAR", 438.8);
    p25.channel.dstar_ur_call = Some("P2510".into());
    let (body, notes) = write_all(&[
        row("Fusion", "YSF", 438.8),
        row("Reflector", "DSTAR", 438.8),
        p25,
        row("Simplex", "FM", 146.52),
    ]);
    assert!(notes.is_empty(), "{notes:?}");
    assert_eq!(ur(&body, 0), "YSF");
    assert_eq!(ur(&body, 1), "CQCQCQ");
    assert_eq!(ur(&body, 2), "P2510");
    let modes: Vec<u8> = (0..4).map(|i| (rec(&body, i)[9] >> 4) & 7).collect();
    assert_eq!(modes, [1, 1, 1, 0]);
}

#[test]
fn what_is_left_out_or_silenced_is_reported() {
    let mut no_tg = row("Bare DMR", "DMR", 438.8);
    no_tg.channel.id = 2;
    let mut long_ur = row("NXDN Unit", "DSTAR", 438.8);
    long_ur.channel.dstar_ur_call = Some("NXPC41280".into());
    let (body, notes) = write_all(&[
        no_tg,
        dmr("Too Long", 310_000, "X", 1, None),
        long_ur,
        row("DMR Club FM", "FM", 146.52),
    ]);
    assert_eq!(notes.len(), 4, "{notes:?}");
    assert!(notes[0].contains("Bare DMR") && notes[1].contains("TG310000"));
    assert!(notes[2].contains("NXPC41280"), "cut to eight it is a call to unit 4128");
    assert!(notes[3].contains("DMR Club FM"));
    assert_eq!(name(&body, 0), "DMR Club FM", "the ones left out leave no gap");
    assert_eq!(body[0x2000 + 4], 0xFF, "slot 1 is empty");
}

/// OpenD74 keeps the DMR ID and trim in settings bytes the stock radio leaves
/// alone; nothing outside the memory arrays may move.
#[test]
fn everything_but_the_memories_is_untouched() {
    let (body, _) = write_all(&[dmr("Hotspot", 91, "World", 2, None)]);
    assert!(body[..0x2000].iter().all(|&b| b == 0x5A), "settings, 0x10EC-0x10F7 included");
    assert!(body[0x15000..].iter().all(|&b| b == 0x5A));
}

/// With nothing of OpenD74's in it, the codeplug is the stock radio's, byte for byte.
#[test]
fn a_stock_codeplug_is_written_as_the_stock_driver_writes_it() {
    let mut rpt = row("W0QEY", "DSTAR", 446.8);
    rpt.channel.callsign = Some("W0QEY".into());
    rpt.channel.tx_freq = Some(441.8);
    let rows = [row("Simplex", "FM", 146.52), rpt, row("Tower", "AM", 118.4)];
    let refs: Vec<&ExpandedChannel> = rows.iter().collect();
    let mut f = file();
    memory::write_codeplug(&mut f, &refs, &[], &model()).unwrap();
    assert!(write_all(&rows).0 == f.body());
}

#[test]
fn full_rate_fusion_is_excluded_with_a_reason() {
    let m = RadioModel {
        freq_min: Some(144.0),
        freq_max: Some(450.0),
        tx_bands: Some("[[430.0,450.0]]".into()),
        ..model()
    };
    assert!(matches!(channel_fit(&row("a", "YSF", 438.8).channel, &m), ChannelFit::Included));
    let ChannelFit::Excluded(why) = channel_fit(&row("a", "YSF-VW", 438.8).channel, &m) else {
        panic!("VW must not be programmed");
    };
    assert!(why.contains("VW"), "{why}");
}
