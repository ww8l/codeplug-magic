//! The RT-900 family's clone session against a mock radio (#168).
//!
//! [`FakeRt900`] answers the protocol CHIRP and Radtel's programmers speak, over
//! flash that behaves as Radtel's firmware source says it does: writing the
//! first block of a 4 KB sector erases the sector, and a write to a block that
//! is not blank can only clear bits. `E` restarts the radio.
//!
//! ⚠ It proves the sequencing, not the radio: nobody here has put one of these
//! on a cable.

use super::*;
use crate::radios::fake_port::{FakePort, FakeRadio};
use serde_json::json;

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Idle,
    Answered,
    Bands,
    Clone,
}

struct FakeRt900 {
    ident: &'static [u8; 12],
    bands: [u8; 16],
    state: State,
    mem: Vec<u8>,
    reads: Vec<u16>,
    writes: Vec<u16>,
    refuse_write: Option<u16>,
    bad_header_at: Option<u16>,
    ends: usize,
    /// Idents to ignore, as a radio still starting up does.
    deaf: usize,
}

impl FakeRt900 {
    fn new(v: &Variant) -> Self {
        let mut bands = [0u8; 16];
        bands[..8].copy_from_slice(&BANDS_LOW[0]);
        bands[8..].copy_from_slice(&BANDS_HIGH);
        let mut mem = vec![0xFFu8; 0x10000];
        mem[0x9000..0x9040].fill(0);
        mem[0x8000..0x8040].fill(0);
        mem[0xD000] = 0x56;
        mem[0xF000..0xF010].fill(0xFA);
        Self {
            ident: v.ident,
            bands,
            state: State::Idle,
            mem,
            reads: Vec::new(),
            writes: Vec::new(),
            refuse_write: None,
            bad_header_at: None,
            ends: 0,
            deaf: 0,
        }
    }

    fn store(&mut self, addr: usize, data: &[u8]) {
        // The VFO and settings blocks go through a journal of their own.
        if addr == 0x8000 || addr == 0x9000 {
            self.mem[addr..addr + data.len()].copy_from_slice(data);
            return;
        }
        if addr.is_multiple_of(0x1000) {
            self.mem[addr..addr + 0x1000].fill(0xFF);
        }
        for (cell, b) in self.mem[addr..].iter_mut().zip(data) {
            *cell &= b;
        }
    }
}

impl FakeRadio for FakeRt900 {
    fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
        let Some(&first) = req.first() else { return 0 };
        match (self.state, first) {
            (State::Idle, b'P') => {
                if req.len() < 12 {
                    return 0;
                }
                if self.deaf > 0 {
                    self.deaf -= 1;
                } else if &req[..12] == self.ident {
                    out.push(ACK);
                    self.state = State::Answered;
                }
                12
            }
            (State::Answered, b'F') => {
                out.extend_from_slice(&self.bands);
                self.state = State::Bands;
                1
            }
            (State::Bands, b'S') => {
                if req.len() < 25 {
                    return 0;
                }
                assert_eq!(&req[..25], SEND);
                out.push(ACK);
                self.state = State::Clone;
                25
            }
            (State::Bands | State::Clone, b'E') => {
                out.push(ACK);
                self.state = State::Idle;
                self.ends += 1;
                1
            }
            (State::Clone, b'R') => {
                if req.len() < 4 {
                    return 0;
                }
                let addr = u16::from_be_bytes([req[1], req[2]]);
                self.reads.push(addr);
                let at = addr as usize;
                let mut data = self.mem[at..at + req[3] as usize].to_vec();
                if at < 0xF000 {
                    apply_xor(&mut data, b"CO 7");
                }
                let lead = if self.bad_header_at == Some(addr) { 0 } else { b'R' };
                out.extend_from_slice(&[lead, req[1], req[2], req[3]]);
                out.extend_from_slice(&data);
                4
            }
            (State::Clone, b'W') => {
                if req.len() < 68 {
                    return 0;
                }
                let addr = u16::from_be_bytes([req[1], req[2]]);
                if self.refuse_write == Some(addr) {
                    out.push(0x15);
                    return 68;
                }
                let mut data = req[4..68].to_vec();
                apply_xor(&mut data, b"CO 7");
                self.store(addr as usize, &data);
                self.writes.push(addr);
                out.push(ACK);
                68
            }
            (s, b) => panic!("byte 0x{b:02X} in state {s:?}"),
        }
    }
}

fn port(v: &Variant) -> FakePort<FakeRt900> {
    FakePort::new(FakeRt900::new(v))
}

fn slot(slot: usize, name: &str) -> SlotChannel {
    SlotChannel {
        slot,
        name: name.into(),
        channel: Channel { rx_freq: 146.52, mode: Some("FM".into()), ..Default::default() },
    }
}

fn zone(number: usize, name: &str) -> ProgrammedZone {
    ProgrammedZone { number, list_name: name.into(), channels: 1 }
}

fn program(
    p: &mut FakePort<FakeRt900>,
    v: &'static Variant,
    channels: &[SlotChannel],
    zones: &[ProgrammedZone],
    settings: Option<serde_json::Value>,
) -> Result<CodeplugProgramReport, String> {
    // A folder per call: the tests run side by side.
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cpm-rt900-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let model = crate::seed::test_model(v.short);
    let req = ImageProgramRequest {
        model: &model,
        channels,
        settings: settings.as_ref().map(|s| (s, crate::seed::rt900_family_schema(v.key))),
        banks: &[],
        zones,
        memory_options: &Default::default(),
        backup_dir: &dir,
        label: "Test",
    };
    let r = program_on(p, v, &req, Duration::ZERO);
    let backup = r.as_ref().ok().map(|r| std::fs::read(&r.backup_path).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    let (r, backup) = (r?, backup.unwrap());
    assert_eq!(backup.len(), IMAGE_LEN, "the backup is the whole read");
    Ok(r)
}

#[test]
fn download_reads_everything_and_leaves_the_calibration_in_the_clear() {
    for v in family() {
        let mut p = port(v);
        p.radio.mem[..4].copy_from_slice(&[0x00, 0x20, 0x65, 0x14]);
        let hs = handshake(&mut p, v).unwrap();
        let image = download(&mut p, &hs).unwrap();
        assert_eq!(image[..], p.radio.mem[..IMAGE_LEN], "{}", v.key);
        assert_eq!(p.radio.reads.len(), IMAGE_LEN / BLOCK);
        assert_eq!(p.radio.ends, 1);
    }
}

#[test]
fn a_program_writes_whole_regions_and_reads_back_true_on_every_model() {
    for v in family() {
        let mut p = port(v);
        p.radio.mem[0x40..0x60].fill(0x11); // an old channel the erase must clear
        let r = program(&mut p, v, &[slot(0, "One"), slot(v.channels - 1, "Last")], &[], None).unwrap();
        assert_eq!(r.verified, Some(true), "{}: {:?}", v.key, r.note);
        assert_eq!(p.radio.ends, 3, "read, write and read-back each end their session");
        let (a, b) = v.regions[0][0];
        let want: Vec<u16> = (a..b).step_by(BLOCK).map(|x| x as u16).collect();
        assert_eq!(p.radio.writes, want, "{}: the channel area, whole, and nothing else", v.key);
        assert_eq!(r.channels.iter().map(|c| c.index).collect::<Vec<_>>(), vec![0, v.channels - 1]);
        assert_eq!(p.radio.mem[0xD000], 0x56, "the radio mode is not ours to write");
    }
}

#[test]
fn zone_names_go_with_what_shares_their_sector() {
    let v = &crate::radios::radtel_rt920::VARIANT;
    let mut p = port(v);
    p.radio.mem[0xC010..0xC014].copy_from_slice(b"WLW1"); // a broadcast station name
    p.radio.mem[0xC820..0xC823].copy_from_slice(b"OLD"); // zone 3, no longer used
    let zones = [zone(1, "Home"), zone(2, "Skywarn Net 2026")];
    let r = program(&mut p, v, &[slot(0, "A"), slot(99, "B")], &zones, None).unwrap();
    assert_eq!(r.verified, Some(true), "{:?}", r.note);
    assert_eq!(&p.radio.mem[0xC010..0xC014], b"WLW1", "erased with the sector, so written back");
    assert_eq!(&p.radio.mem[0xC800..0xC810], b"Home\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF\xFF");
    assert_eq!(&p.radio.mem[0xC810..0xC820], b"Skywarn Net\xFF\xFF\xFF\xFF\xFF");
    assert_eq!(&p.radio.mem[0xC820..0xC823], b"\xFF\xFF\xFF");

    assert!(r.warnings.is_empty());
    p.radio.mem[0x9028] = 1;
    let r = program(&mut p, v, &[slot(0, "A")], &zones, None).unwrap();
    assert!(r.warnings[0].contains("Full Channel"), "{:?}", r.warnings);

    // The BJ7800 keeps names there too, whatever CHIRP says.
    let v = &crate::radios::bajeton_bj7800::VARIANT;
    let mut p = port(v);
    p.radio.mem[0xC810..0xC816].copy_from_slice(b"Marine");
    program(&mut p, v, &[slot(0, "A"), slot(64, "B")], &[zone(1, "Home"), zone(2, "GMRS")], None).unwrap();
    assert_eq!(&p.radio.mem[0xC810..0xC816], b"GMRS\xFF\xFF");

    let v = &crate::radios::radtel_rt910::VARIANT;
    let mut p = port(v);
    p.radio.mem[0xA020..0xA023].copy_from_slice(&[1, 2, 3]); // a DTMF code
    program(&mut p, v, &[slot(0, "A")], &[zone(1, "Home")], None).unwrap();
    assert_eq!(&p.radio.mem[0xA200..0xA204], b"Home");
    assert_eq!(&p.radio.mem[0xA020..0xA023], &[1, 2, 3], "same sector");
}

#[test]
fn a_settings_change_reaches_only_its_own_region() {
    let v = &RT900;
    let mut p = port(v);
    p.radio.mem[..0x7D00].fill(0xFF);
    let r = program(&mut p, v, &[], &[], Some(json!({"settings_sql": "5"}))).unwrap();
    assert_eq!((r.verified, r.settings_written), (Some(true), Some(1)));
    assert_eq!(p.radio.writes, vec![0x9000]);
    assert_eq!(p.radio.mem[0x9000], 5);
}

#[test]
fn a_radio_that_is_not_the_one_picked_is_refused_unread() {
    let mut p = port(&crate::radios::radtel_rt920::VARIANT);
    let e = handshake(&mut p, &RT900).unwrap_err();
    assert!(e.contains("RT-900"), "{e}");
    let mut p = port(&RT900);
    p.radio.bands[3] = 0x74;
    let e = handshake(&mut p, &RT900).unwrap_err();
    assert!(e.contains("0136017404000520"), "{e}");
    assert!(p.radio.reads.is_empty() && p.radio.writes.is_empty());
}

#[test]
fn a_radio_still_starting_up_is_asked_again() {
    let mut p = port(&RT900);
    p.radio.deaf = 3;
    handshake(&mut p, &RT900).unwrap();
}

#[test]
fn a_refused_block_stops_the_write_and_points_at_the_backup() {
    let v = &RT900;
    let mut p = port(v);
    p.radio.refuse_write = Some(0x0040);
    let e = program(&mut p, v, &[slot(0, "One")], &[], None).unwrap_err();
    assert!(e.contains("0x0040") && e.contains("Restore"), "{e}");
    assert_eq!(p.radio.writes, vec![0x0000], "nothing after the refused block");
    assert_eq!(p.radio.ends, 2, "the failed write still ends its session");
}

#[test]
fn a_reply_out_of_step_stops_the_read() {
    let mut p = port(&RT900);
    p.radio.bad_header_at = Some(0x0080);
    let hs = handshake(&mut p, &RT900).unwrap();
    let e = download(&mut p, &hs).unwrap_err();
    assert!(e.contains("0x0080") && e.contains("out of step"), "{e}");
}

#[test]
fn the_hidden_areas_cannot_be_written() {
    let mut p = port(&RT900);
    let hs = handshake(&mut p, &RT900).unwrap();
    let image = vec![0u8; IMAGE_LEN];
    for bad in [(0xD000, 0xD040), (0xF000, 0xF040)] {
        let region: Region = Box::leak(Box::new([bad]));
        assert!(upload_regions(&mut p, &hs, &image, &[region]).is_err());
        assert!(p.radio.writes.is_empty());
        p.radio.state = State::Clone;
    }
}

#[test]
fn a_restore_puts_back_every_region() {
    for v in family() {
        let mut p = port(v);
        let mut image = p.radio.mem[..IMAGE_LEN].to_vec();
        for &(a, b) in v.regions.iter().flat_map(|r| r.iter()) {
            image[a..b].iter_mut().enumerate().for_each(|(i, x)| *x = (i % 251) as u8);
        }
        let hs = handshake(&mut p, v).unwrap();
        upload_regions(&mut p, &hs, &image, v.regions).unwrap();
        let (ok, note) = verify_after_write(&mut p, v, &image, v.regions).unwrap();
        assert!(ok, "{}: {note:?}", v.key);
    }
}

#[test]
fn a_radio_whose_firmware_may_hold_fewer_channels_is_warned_about() {
    let warned = |v: &'static Variant, last: usize| {
        let r = program(&mut port(v), v, &[slot(last, "Last")], &[], None).unwrap();
        r.warnings.iter().any(|w| w.contains("999-channel firmware"))
    };
    assert!(!warned(&RT900, 255));
    assert!(warned(&RT900, 256));
    assert!(!warned(&crate::radios::radtel_rt920::VARIANT, 600));
}

/// Radtel lists broadcast FM and the air band as receive only, and AM is a receive
/// mode: none of them may reach the radio with a transmit frequency.
#[test]
fn receive_only_channels_carry_no_transmit_frequency() {
    for v in family() {
        let model = crate::seed::test_model(v.short);
        let tx = |mhz: f64, mode: &str| {
            let mut s = slot(0, "X");
            s.channel.rx_freq = mhz;
            s.channel.mode = Some(mode.into());
            assert!(export::exclusion_reason(&s.channel, &model).is_none(), "{mhz}");
            let mut image = vec![0xFF; IMAGE_LEN];
            patch_image(v, &model, &mut image, &[s], &[]);
            assert_eq!(decode_channels(v, &image).len(), 1, "{mhz} became an empty memory");
            image[4..8] != [0xFF; 4]
        };
        for (mhz, mode) in [(98.5, "FM"), (108.0, "AM"), (121.5, "AM"), (27.185, "AM"), (360.0, "AM")] {
            assert!(!tx(mhz, mode), "{}: {mhz} {mode} would transmit", v.key);
        }
        for mhz in [29.6, 52.525, 146.52, 223.5, 446.0, 927.5] {
            assert!(tx(mhz, "FM"), "{}: {mhz}", v.key);
        }
        let mut edge = slot(0, "X").channel;
        edge.rx_freq = 1000.0;
        assert!(export::exclusion_reason(&edge, &model).is_some(), "1000 MHz does not fit the record");
    }
}
