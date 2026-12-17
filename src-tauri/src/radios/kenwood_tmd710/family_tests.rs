//! The TM-D710G and TM-V71 through the whole driver, against a fake radio (#168).
//!
//! What this proves: the framing, speeds and addresses sent are the ones CHIRP
//! sends, nothing outside a setting's own bytes is written, and both tables
//! match their forms. What it cannot prove: that a real radio agrees. Nobody
//! here has had either on a cable.

use serde_json::{json, Map, Value};

use super::image_settings::{self as imgset, AF, AK, W};
use super::memory::{Menu, MENU_FIELDS};
use super::settings::{TF, TK};
use super::{find_radio, image::Wire, program, KenwoodTmD710, Variant, TMD710};
use crate::commands::export::ExpandedChannel;
use crate::models::{Channel, RadioModel};
use crate::radios::driver::{CodeplugPayload, CodeplugProgrammer};
use crate::radios::fake_port::{FakePort, FakeRadio};

const V71: &Variant = &crate::radios::kenwood_tmv71::VARIANT;
const G: &Variant = &crate::radios::kenwood_tmd710g::VARIANT;

const MU: &str = "MU 1,4,0,1,0,4,1,0,10,0,0,0,0,0,0,2,0,0,0,0,2,0,1,0,0,8,0,0,00,02,14,0D,0C,0E,0,0,0,1,0,4,1,1";

/// One radio: live mode at its own speed, program mode at `Wire`'s.
struct FakeFamily {
    v: &'static Variant,
    /// What the PC port's menu is set to.
    menu_baud: u32,
    host: u32,
    prog: bool,
    mem: Vec<u8>,
    mu: String,
    slots: std::collections::BTreeMap<u16, String>,
    names: std::collections::BTreeMap<u16, String>,
    live: Vec<String>,
    prog_log: Vec<String>,
    /// Image bytes that are acknowledged and not kept.
    stubborn: std::ops::Range<usize>,
    /// Bytes that arrived while the host was at another speed.
    noise: usize,
}

impl FakeFamily {
    fn new(v: &'static Variant, menu_baud: u32) -> Self {
        let mut mem = vec![0xFFu8; 0x2_0000];
        mem[..4].copy_from_slice(&[0x03, 0x4B, 0x01, 0x32]);
        mem[0x12..0x15].copy_from_slice(b"000");
        mem[0x2E0..0x2E8].copy_from_slice(b"HELLO !!");
        mem[0x1_0100..0x1_0800].fill(0);
        mem[0x1_0100..0x1_0106].copy_from_slice(b"NOCALL");
        Self {
            v,
            menu_baud,
            host: 0,
            prog: false,
            mem,
            mu: MU.into(),
            slots: Default::default(),
            names: Default::default(),
            live: Vec::new(),
            prog_log: Vec::new(),
            stubborn: 0..0,
            noise: 0,
        }
    }
    fn radio_baud(&self) -> u32 {
        if self.prog && self.v.wire == Wire::Long { 57_600 } else { self.menu_baud }
    }
    fn live_reply(&mut self, cmd: &str) -> String {
        if cmd == "ID" {
            return format!("ID {}", self.v.model);
        }
        if cmd == "0M PROGRAM" {
            self.prog = true;
            return "0M".into();
        }
        if cmd == "MU" {
            return self.mu.clone();
        }
        if cmd.starts_with("MU ") {
            self.mu = cmd.into();
            return cmd.into();
        }
        let (kind, rest) = cmd.split_at(3);
        let slot: u16 = rest[..3].parse().expect("a slot");
        let map = if kind == "ME " { &mut self.slots } else { &mut self.names };
        if rest.ends_with(",C") {
            map.remove(&slot);
            return cmd.into();
        }
        if rest.contains(',') {
            map.insert(slot, cmd.into());
            return cmd.into();
        }
        map.get(&slot).cloned().unwrap_or_else(|| "N".into())
    }
}

impl FakeRadio for FakeFamily {
    fn host_baud(&mut self, baud: u32) {
        self.host = baud;
    }
    fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
        // At the wrong speed a command is noise, and draws nothing.
        if self.host != self.radio_baud() {
            self.noise += req.len();
            return req.len();
        }
        if !self.prog {
            let Some(end) = req.iter().position(|&b| b == b'\r') else { return 0 };
            let cmd = String::from_utf8_lossy(&req[..end]).into_owned();
            self.live.push(cmd.clone());
            let r = self.live_reply(&cmd);
            out.extend_from_slice(r.as_bytes());
            out.push(b'\r');
            // The "trailing byte" CHIRP's G driver discards.
            if self.prog && self.v.wire == Wire::Long {
                out.push(0x00);
            }
            return end + 1;
        }
        let head = if self.v.wire == Wire::Long { 5 } else { 4 };
        match req.first() {
            None => 0,
            Some(b'E') => {
                self.prog_log.push("E".into());
                out.extend_from_slice(&[0x06, 0x0D, 0x00]);
                self.prog = false;
                // The host is still at program mode's speed until it says otherwise.
                1
            }
            Some(0x06) => {
                assert_eq!(self.v.wire, Wire::Word, "the G's host does not acknowledge a read");
                out.push(0x06);
                1
            }
            Some(&c @ (b'R' | b'W')) => {
                if req.len() < head {
                    return 0;
                }
                let addr = req[1..head - 1].iter().fold(0usize, |a, b| a << 8 | *b as usize);
                let n = if req[head - 1] == 0 { 256 } else { req[head - 1] as usize };
                if c == b'R' {
                    out.push(b'W');
                    out.extend_from_slice(&req[1..head]);
                    out.extend_from_slice(&self.mem[addr..addr + n]);
                    return head;
                }
                if req.len() < head + n {
                    return 0;
                }
                self.prog_log.push(format!("W {addr:05X} {n}"));
                for i in (0..n).filter(|i| !self.stubborn.contains(&(addr + i))) {
                    self.mem[addr + i] = req[head + i];
                }
                out.push(0x06);
                head + n
            }
            Some(o) => panic!("the fake cannot classify {o:02X} in program mode"),
        }
    }
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("cpm_kenwood_{name}_{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn the_radio_is_found_at_whatever_speed_its_menu_holds() {
    // Each wrong speed costs real reply timeouts, so the last one tried stands
    // for the others on the V71.
    for (v, baud) in [(V71, 38_400), (G, 9_600)] {
        let mut port = FakePort::new(FakeFamily::new(v, baud));
        assert_eq!(find_radio(&mut port, v).unwrap(), format!("ID {}", v.model));
        assert_eq!(port.radio.host, baud);
    }
    let err = find_radio(&mut FakePort::new(FakeFamily::new(V71, 4_800)), V71).unwrap_err();
    assert!(err.contains("PC port"), "{err}");
}

#[test]
fn each_sibling_is_refused_by_name_as_the_others() {
    for (want, on_cable) in [(V71, G), (G, V71), (&TMD710, G), (&TMD710, V71)] {
        let err = super::check_model(&format!("ID {}", on_cable.model), want).unwrap_err();
        assert!(err.contains(on_cable.display_name) && err.contains("Nothing was written"), "{err}");
    }
}

fn model(v: &Variant, name_len: i64) -> RadioModel {
    serde_json::from_value(json!({
        "id": 1, "manufacturer": "Kenwood", "model": v.model, "display_name": v.display_name,
        "analog_capable": true, "dmr_capable": false, "dstar_capable": false,
        "ysf_capable": false, "nxdn_capable": false, "p25_capable": false, "m17_capable": false,
        "aprs_capable": false, "covers_hf": false, "covers_vhf": true, "covers_uhf": true,
        "covers_220": true, "covers_900": false, "freq_min": 144.0, "freq_max": 450.0,
        "tx_bands": "[[144.0,148.0],[430.0,450.0]]", "rx_bands": "[[118.0,523.995]]",
        "memory_channels": 1000, "zones_supported": false, "scan_lists_supported": false,
        "banks_supported": false, "max_name_length": name_len, "export_format": "chirp_csv",
        "connection_type": "Serial cable", "non_channel_settings_schema": "[]",
        "driver_key": v.key, "programming_ui": "generic"
    }))
    .expect("model")
}

fn ec(rx: f64, name: &str) -> ExpandedChannel {
    ExpandedChannel {
        channel: Channel {
            rx_freq: rx,
            name_short: Some(name.into()),
            mode: Some("FM".into()),
            ..Default::default()
        },
        tg_label: None,
        timeslot: None,
        tg_number: None,
        tg_call_type: None,
        tg_inline: false,
    }
}

/// A codeplug goes out as `ME`/`MN` lines, a leftover slot is cleared, and the
/// V71's names are six capitals with no false "shortened" warning about case.
#[test]
fn a_codeplug_programs_both_radios() {
    for (v, n, names) in [(V71, 6, ["SIMPLE", "W0TLM"]), (G, 8, ["Simplex", "W0tlm"])] {
        let m = model(v, n);
        let chans = [ec(146.52, "Simplex"), ec(447.275, "W0tlm")];
        let payload = CodeplugPayload {
            model: &m,
            groups: &[],
            channels: &chans,
            scan_lists: &[],
            scan_list_overrides: &[],
            contact_users: &[],
        };
        let plan = program::plan(&payload, v).unwrap();
        let mut port = FakePort::new(FakeFamily::new(v, 9_600));
        find_radio(&mut port, v).unwrap();
        let old = "ME 007,0447275000,0,2,0,0,1,0,12,12,000,05000000,0,0000000000,0,0";
        port.radio.slots.insert(7, old.into());
        let dir = tmp(v.key);
        let r = KenwoodTmD710(v).program_over(&mut port, &plan, &dir).unwrap();
        assert_eq!((r.channels_written, r.slots_cleared), (2, 1));
        assert!(std::fs::read_to_string(&r.backup_path).unwrap().contains(old));
        assert!(r.backup_path.contains(v.key));
        for (i, want) in names.iter().enumerate() {
            assert_eq!(port.radio.names[&(i as u16)], format!("MN {i:03},{want}"));
        }
        assert_eq!(port.radio.slots.len(), 2);
        let _ = std::fs::remove_dir_all(dir);
    }
    // Case alone is not a shortened name.
    let m = model(V71, 6);
    let chans = [ec(146.52, "W0tlm")];
    let payload = CodeplugPayload {
        model: &m,
        groups: &[],
        channels: &chans,
        scan_lists: &[],
        scan_list_overrides: &[],
        contact_users: &[],
    };
    let w = KenwoodTmD710(V71).preview(&payload).unwrap().warnings;
    assert!(!w.iter().any(|w| w.contains("shortened")), "{w:?}");
}

/// Both transports, at a 9600 menu speed, and only the asked-for bytes move.
#[test]
fn a_settings_write_touches_only_its_own_bytes() {
    for v in [V71, G] {
        let mut port = FakePort::new(FakeFamily::new(v, 9_600));
        find_radio(&mut port, v).unwrap();
        let before = port.radio.mem.clone();
        let drv = KenwoodTmD710(v);
        let cap = drv.read_settings_over(&mut port).unwrap();
        assert_eq!(cap.settings["power-on-message"], json!("HELLO !!"));
        assert_eq!(cap.settings["mic-pf2-key"], json!("MR"), "0D is hex");
        assert_eq!(cap.settings["remote-id"], json!("000"));
        assert_eq!(port.radio.prog_log, ["E"], "a read writes nothing");

        let mut want = json!({
            "key-beep": false, "mic-pf1-key": "Enter", "dtmf-3-code": "*12a#",
            "memory-group-link": "0123",
        });
        let mut expect = vec![(0x060, b"E12AF".to_vec()), (0x2F0, b"0123".to_vec())];
        if v.wire == Wire::Long {
            want["aprs-my-callsign"] = json!("N0CALL-9");
            want["sky-tone"] = json!("100.0 Hz");
            expect.push((0x1_0100, b"N0CALL-9".to_vec()));
            expect.push((0x1_0774, vec![12]));
        }
        let dir = tmp(&format!("{}_set", v.key));
        let r = drv.write_settings_over(&mut port, &want, &dir).unwrap();
        assert_eq!(r.verified, Some(true), "{:?}", r.note);
        assert_eq!(r.fields_written, want.as_object().unwrap().len());
        let mut after = before.clone();
        for (at, b) in expect {
            after[at..at + b.len()].copy_from_slice(&b);
        }
        assert!(port.radio.mem == after, "a byte outside the settings moved");
        let mu = Menu::parse(&port.radio.mu).unwrap();
        assert_eq!(mu.field(1).unwrap(), "0");
        assert_eq!(mu.field(31).unwrap(), "15", "Enter is 0x15");
        assert_eq!(port.radio.host, 9_600, "left at the menu's speed");
        let _ = std::fs::remove_dir_all(dir);
    }
}

fn labels(l: &[(u8, &str)]) -> Value {
    json!(l.iter().map(|(_, s)| *s).collect::<Vec<_>>())
}

/// One sheet, both halves: every table row has its form control, every control
/// has its row, and no two rows share a byte.
#[test]
fn both_tables_match_their_forms() {
    for (v, schema) in
        [(V71, crate::seed::TMV71_SETTINGS_SCHEMA), (G, crate::seed::TMD710G_SETTINGS_SCHEMA)]
    {
        let schema: Vec<Value> = serde_json::from_str(schema).unwrap();
        let entry = |k: &str| {
            schema.iter().find(|e| e["key"] == k).unwrap_or_else(|| panic!("{k} has no control"))
        };
        let controls = schema.iter().filter(|e| e["type"] != "section").count();
        assert_eq!(controls, v.menu_fields.len() + v.image_fields.len());

        let mut mus = std::collections::HashSet::new();
        for f in v.menu_fields {
            let f: &TF = f;
            assert!(f.mu < MENU_FIELDS && mus.insert(f.mu), "{}", f.key);
            let e = entry(f.key);
            match &f.kind {
                TK::Bool => assert_eq!(e["type"], "boolean"),
                TK::Uint { min, max } => assert_eq!((&e["min"], &e["max"]), (&json!(min), &json!(max))),
                TK::Enum { labels: l } | TK::Hex { labels: l } => assert_eq!(e["options"], labels(l)),
            }
            assert_eq!(matches!(f.kind, TK::Hex { .. }), (28..34).contains(&f.mu), "{}", f.key);
        }
        let mut owned = std::collections::HashMap::new();
        for f in v.image_fields {
            let f: &AF = f;
            assert_eq!(entry(f.key)["label"], json!(f.display()));
            assert!(v.windows.contains(&f.win), "{}: its window is never read", f.key);
            assert!(f.off + f.span() <= f.win.len(), "{}", f.key);
            for at in f.win.base() as usize + f.off..f.win.base() as usize + f.off + f.span() {
                assert!(at >= 0x10, "{} reaches the image header", f.key);
                // Operating state on the D710A: see `nothing_reaches_the_volatile…`.
                assert!(![0x216, 0x222, 0x224, 0x228, 0x22E].contains(&at), "{}", f.key);
                // Bits of one mask byte are separate fields; nothing else shares.
                let bit = match f.kind {
                    AK::Bit { bit } => 1u8 << bit,
                    _ => 0xFF,
                };
                let used = owned.entry(at).or_insert(0u8);
                if *used & bit != 0 {
                    panic!("{} claims 0x{at:05X}, which another field has", f.key);
                }
                *used |= bit;
            }
            match &f.kind {
                AK::Enum { labels: l } => assert_eq!(entry(f.key)["options"], labels(l)),
                AK::Text { chars, .. } => assert_eq!(entry(f.key)["max_length"], json!(chars)),
                AK::Digits { len, .. } => assert_eq!(entry(f.key)["max_length"], json!(len)),
                AK::Uint16 { min, max } => {
                    assert_eq!((&entry(f.key)["min"], &entry(f.key)["max"]), (&json!(min), &json!(max)))
                }
                AK::Target { .. } | AK::FineLatLon { .. } => assert_eq!(entry(f.key)["max_length"], json!(13)),
                _ => {}
            }
        }
    }
}

/// Settings read off a radio and written straight back change nothing and are
/// never refused, whatever the radio held: values off the end of a table, text
/// longer than the form takes, records nobody has written.
#[test]
fn settings_read_from_a_radio_can_always_be_written_back() {
    let noise = |seed: u32| {
        let mut x = seed;
        move |_: usize| {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (x >> 24) as u8
        }
    };
    for v in [&TMD710, V71, G] {
        let mut fills: Vec<Box<dyn FnMut(usize) -> u8>> =
            vec![Box::new(|_| 0x00), Box::new(|_| 0xFF), Box::new(|_| b' '), Box::new(|_| b'z')];
        fills.extend((1..20).map(|n| Box::new(noise(n)) as Box<dyn FnMut(usize) -> u8>));
        for mut fill in fills {
            let wins: Vec<(W, Vec<u8>)> =
                v.windows.iter().map(|w| (*w, (0..w.len()).map(&mut fill).collect())).collect();
            let mut m = Map::new();
            imgset::decode(&wins, &mut m, v.image_fields);
            let (out, changed) = imgset::patch(&wins, &Value::Object(m), v.image_fields).unwrap();
            assert_eq!(changed, 0, "{}", v.model);
            assert!(out == wins, "{}: a byte moved", v.model);
        }
    }
    // And through the driver, with the V71's own default message: eight
    // characters on a radio that shows six.
    for v in [V71, G] {
        let mut port = FakePort::new(FakeFamily::new(v, 57_600));
        port.radio.mem[0x2F0..0x2FA].fill(b' ');
        // p9, the playback interval, past the 60 its table allows.
        port.radio.mu = MU.replacen(",10,", ",99,", 1);
        find_radio(&mut port, v).unwrap();
        let before = port.radio.mem.clone();
        let drv = KenwoodTmD710(v);
        let cap = drv.read_settings_over(&mut port).unwrap();
        assert_eq!(cap.settings["memory-group-link"], json!(""));
        let dir = tmp(&format!("{}_same", v.key));
        let r = drv.write_settings_over(&mut port, &cap.settings, &dir).unwrap();
        assert_eq!((r.fields_written, r.verified), (0, Some(true)), "{:?}", r.note);
        assert!(port.radio.mem == before);
        assert!(port.radio.mu.contains(",99,"));
        let _ = std::fs::remove_dir_all(dir);
    }
    // An edit is still held to what the radio can show.
    let wins = vec![(W::Common, vec![0xFF; 0x200]), (W::Config, vec![0xFF; 0x200])];
    let long = json!({"power-on-message": "HELLO !!"});
    assert!(imgset::patch(&wins, &long, V71.image_fields).unwrap_err().contains("holds 6"));
}

/// A write the radio acknowledges and drops is blamed on the setting it was.
#[test]
fn a_dropped_write_names_the_setting() {
    let mut port = FakePort::new(FakeFamily::new(V71, 57_600));
    find_radio(&mut port, V71).unwrap();
    port.radio.stubborn = 0x0D0..0x0D8;
    let dir = tmp("v71_dropped");
    let want = json!({"dtmf-0-name": "CLUB", "dtmf-5-name": "HOME"});
    let r = KenwoodTmD710(V71).write_settings_over(&mut port, &want, &dir).unwrap();
    assert_eq!(r.verified, Some(false));
    let note = r.note.unwrap();
    assert!(note.contains("DTMF memory 0 name"), "{note}");
    assert!(!note.contains("DTMF memory 5 name") && !note.contains("600"), "{note}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Found once, the radio is asked again at the speed it was found at.
#[test]
fn finding_the_radio_again_does_not_send_noise() {
    let mut port = FakePort::new(FakeFamily::new(V71, 9_600));
    find_radio(&mut port, V71).unwrap();
    let first = port.radio.noise;
    assert!(first > 0, "57600 was tried first");
    find_radio(&mut port, V71).unwrap();
    assert_eq!(port.radio.noise, first);
}

/// Names that differ only in case would be the same name on a V71, and a name
/// cut to fit is said to be, on every model.
#[test]
fn v71_names_stay_distinct_and_cuts_are_reported() {
    let warned = |p: &program::Plan| p.warnings.iter().any(|w| w.contains("shortened"));
    let run = |v: &Variant, chans: &[ExpandedChannel]| {
        let m = model(v, v.name_len as i64);
        let payload = CodeplugPayload {
            model: &m,
            groups: &[],
            channels: chans,
            scan_lists: &[],
            scan_list_overrides: &[],
            contact_users: &[],
        };
        program::plan(&payload, v).unwrap()
    };
    let p = run(V71, &[ec(146.94, "Denver"), ec(447.275, "DENVER")]);
    assert_ne!(p.memories[0].1.text, p.memories[1].1.text);
    assert!(p.memories.iter().all(|(_, n)| n.text == n.text.to_ascii_uppercase()));
    let p = run(G, &[ec(146.94, "Denver"), ec(447.275, "DENVER")]);
    assert_eq!((p.memories[0].1.text.as_str(), p.memories[1].1.text.as_str()), ("Denver", "DENVER"));

    assert!(warned(&run(V71, &[ec(146.52, "Simplex")])));
    assert!(!warned(&run(V71, &[ec(146.52, "Simple")])));
    for v in [G, &TMD710] {
        assert!(!warned(&run(v, &[ec(146.52, "SIMPLEX8")])));
        assert!(warned(&run(v, &[ec(146.52, "SIMPLEX89")])));
    }
    // A short name used in place of a long one that does not fit is not a cut.
    let mut c = ec(146.52, "BLDR");
    c.channel.name_long = Some("Boulder Repeater".into());
    assert!(!warned(&run(V71, &[c])));
}

#[test]
fn digit_fields_refuse_what_the_radio_cannot_store() {
    let wins = vec![(W::Common, vec![0xFF; W::Common.len()]), (W::Config, vec![0xFF; 0x200])];
    let try_ = |k: &str, v: &str| imgset::patch(&wins, &json!({ k: v }), V71.image_fields);
    assert!(try_("memory-group-link", "12A").unwrap_err().contains("digits 0-9"));
    assert!(try_("dtmf-0-code", "12E").unwrap_err().contains("A-D, * and #"));
    assert!(try_("remote-id", "1234").unwrap_err().contains("holds 3"));
    assert!(try_("remote-id", "5").unwrap_err().contains("always 3 digits"));
    assert!(try_("remote-id", "005").is_ok());
    let (out, n) = try_("dtmf-0-code", "0*#d").unwrap();
    assert_eq!(n, 1);
    let mut m = Map::new();
    imgset::decode(&out, &mut m, V71.image_fields);
    assert_eq!(m["dtmf-0-code"], json!("0*#D"));
}

#[test]
fn a_cross_that_transmits_dcs_is_skipped_not_given_a_tone() {
    let mut c = ec(146.94, "X").channel;
    c.tone_mode = Some("Cross".into());
    c.cross_mode = "DTCS->Tone".into();
    c.dcs_code = Some("023".into());
    c.ctcss_downlink = Some(100.0);
    assert!(super::encode::encode_channel(0, &c).unwrap_err().contains("DCS"));
    c.cross_mode = "Tone->DTCS".into();
    c.ctcss_uplink = Some(100.0);
    assert_eq!(super::encode::encode_channel(0, &c).unwrap().tone_on, "1");
}

/// The bytes and the reading are MCP-6A's: `[12][34][7B 11]` showed as
/// `12 34.44'`, and the last byte's bits 2 and 3 alone flipped N/S and E/W.
#[test]
fn a_target_point_keeps_the_bits_it_shares_a_byte_with() {
    let mut block = vec![0u8; W::AprsG.len()];
    block[0x50A + 18] = 0xEB; // what an unused slot holds
    let read = |b: &[u8]| {
        let mut m = serde_json::Map::new();
        imgset::decode(&[(W::AprsG, b.to_vec())], &mut m, G.image_fields);
        m
    };
    assert_eq!(read(&block)["gps-target-1-lat"], json!(""));
    let set = json!({"gps-target-1-lat": "S 12 34.4475", "gps-target-1-lon": "E 056 45.6699", "gps-log-interval": 1800});
    let (out, n) = imgset::patch(&[(W::AprsG, block)], &set, G.image_fields).unwrap();
    let b = &out[0].1;
    assert_eq!(n, 3);
    assert_eq!(b[0x50A + 10..0x50A + 19], [12, 34, 0x7B, 0x11, 56, 45, 0x2B, 0x1A, 0xE7]);
    assert_eq!(b[0x506..0x508], [0x08, 0x07]);
    let back = read(b);
    for (k, v) in set.as_object().unwrap() {
        assert_eq!(&back[k], v);
    }
}

/// Typed into MCP-6A as 12 34.56 N, 98 12.65 W; these are the bytes it saved.
/// The TM-D710A stores thousandths here, so its encoding must not be reused.
#[test]
fn the_g_stores_my_position_in_ten_thousandths_of_a_minute() {
    let set = json!({"aprs-position-1-lat": "N 12 34.56", "aprs-position-1-lon": "W 098 12.65"});
    let block = vec![0u8; W::AprsG.len()];
    let (out, _) = imgset::patch(&[(W::AprsG, block)], &set, G.image_fields).unwrap();
    let at = G.image_fields.iter().find(|f| f.key == "aprs-position-1-lat").unwrap().off;
    assert_eq!(out[0].1[at..at + 10], [0x0C, 0x22, 0xE0, 0x15, 0, 0x62, 0x0C, 0x64, 0x19, 1]);
}
