//! The RT-470 family's clone session against a mock radio (#168).
//!
//! [`FakeRt470`] answers the protocol CHIRP and the makers' programmers speak,
//! over flash that behaves as the RT-900's firmware source says and the recorded
//! A36plus's timing suggests: writing the first block of a 4 KB sector erases the
//! sector, and a write to a block that is not blank can only clear bits.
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
    Clone,
}

pub(super) struct FakeRt470 {
    ident: &'static [u8; 12],
    fingerprint: [u8; 8],
    state: State,
    pub mem: Vec<u8>,
    pub reads: Vec<u16>,
    pub writes: Vec<u16>,
    refuse_write: Option<u16>,
    bad_header_at: Option<u16>,
    /// Lose the last byte of this block's reply.
    drops_at: Option<u16>,
    /// Lose the last byte of the `F` answer.
    drops_f: bool,
    pub ends: usize,
    /// Idents to ignore, as a radio still starting up does.
    deaf: usize,
}

impl FakeRt470 {
    pub fn new(v: &Variant) -> Self {
        let mut mem = vec![0xFFu8; 0x10000];
        mem[0x9000..0x9040].fill(0);
        mem[0x8000..0x8040].fill(0);
        mem[0x4000..0x7D00].fill(0x5A); // a 999-channel radio's other half
        Self {
            ident: v.ident,
            fingerprint: v.fingerprints[0],
            state: State::Idle,
            mem,
            reads: Vec::new(),
            writes: Vec::new(),
            refuse_write: None,
            bad_header_at: None,
            drops_at: None,
            drops_f: false,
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

impl FakeRadio for FakeRt470 {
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
                out.extend_from_slice(&self.fingerprint[..8 - usize::from(self.drops_f)]);
                self.state = State::Clone;
                1
            }
            (State::Clone, b'E') => {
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
                let lead = if self.bad_header_at == Some(addr) { 0 } else { b'R' };
                out.extend_from_slice(&[lead, req[1], req[2], req[3]]);
                out.extend_from_slice(&self.mem[at..at + req[3] as usize]);
                if self.drops_at == Some(addr) {
                    out.pop();
                }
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
                self.store(addr as usize, &req[4..68]);
                self.writes.push(addr);
                out.push(ACK);
                68
            }
            (s, b) => panic!("byte 0x{b:02X} in state {s:?}"),
        }
    }
}

fn port(v: &Variant) -> FakePort<FakeRt470> {
    FakePort::new(FakeRt470::new(v))
}

fn slot(slot: usize, name: &str) -> SlotChannel {
    SlotChannel {
        slot,
        name: name.into(),
        channel: Channel { rx_freq: 146.52, mode: Some("FM".into()), ..Default::default() },
    }
}

fn program(
    p: &mut FakePort<FakeRt470>,
    v: &'static Variant,
    channels: &[SlotChannel],
    settings: Option<serde_json::Value>,
) -> Result<CodeplugProgramReport, String> {
    // A folder per call: the tests run side by side.
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("cpm-rt470-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let model = crate::seed::test_model(v.short);
    let req = ImageProgramRequest {
        model: &model,
        channels,
        settings: settings.as_ref().map(|s| (s, crate::seed::rt470_family_schema(v.key))),
        banks: &[],
        zones: &[],
        memory_options: &Default::default(),
        backup_dir: &dir,
        label: "Test",
    };
    let r = program_on(p, v, &req, Duration::ZERO);
    let backup = r.as_ref().ok().map(|r| std::fs::read(&r.backup_path).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    let (r, backup) = (r?, backup.unwrap());
    assert_eq!(backup.len(), v.image_len, "the backup is the whole read");
    Ok(r)
}

#[test]
fn download_reads_everything_and_ends_the_session() {
    for v in FAMILY {
        for f in v.fingerprints {
            let mut p = port(v);
            p.radio.fingerprint = *f;
            assert_eq!(handshake(&mut p, v).unwrap().fingerprint, f);
            let image = download(&mut p, v).unwrap();
            assert_eq!(image[..], p.radio.mem[..v.image_len], "{}", v.key);
            assert_eq!(p.radio.reads.len(), v.image_len / BLOCK);
            assert_eq!(p.radio.ends, 1);
        }
    }
}

#[test]
fn a_program_writes_whole_sectors_and_reads_back_true_on_every_model() {
    for v in FAMILY {
        let mut p = port(v);
        p.radio.mem[0x40..0x60].fill(0x11); // an old channel the erase must clear
        let last = v.channels - 1;
        let r = program(&mut p, v, &[slot(0, "One"), slot(last, "Last")], None).unwrap();
        assert_eq!(r.verified, Some(true), "{}: {:?}", v.key, r.note);
        assert_eq!(p.radio.ends, 3, "read, write and read-back each end their session");
        // The sectors of the first and the last channel, and nothing between.
        let end = v.channels * ENTRY_LEN;
        let want: Vec<u16> =
            (0..0x1000).chain(end - 0x1000..end).step_by(BLOCK).map(|x| x as u16).collect();
        assert_eq!(p.radio.writes, want, "{}", v.key);
        assert_eq!(r.channels.iter().map(|c| c.index).collect::<Vec<_>>(), vec![1, last + 1]);
    }
}

#[test]
fn settings_go_with_what_shares_their_sector() {
    for v in FAMILY {
        let mut p = port(v);
        p.radio.mem[0xA007] = 0;
        p.radio.mem[0xA020..0xA023].copy_from_slice(&[1, 2, 3]); // a PTT-ID code
        p.radio.mem[0xB000..0xB003].copy_from_slice(&[4, 5, 6]); // an ANI code
        let set = json!({"sql": "5", "dtmf.dtmfon": "300 ms", "aninames/1.name": "BASE"});
        let r = program(&mut p, v, &[], Some(set)).unwrap();
        assert_eq!((r.verified, r.settings_written), (Some(true), Some(3)), "{}", v.key);
        assert_eq!(p.radio.mem[0x9000], 5);
        assert_eq!(p.radio.mem[0xA007], 3);
        assert_eq!(&p.radio.mem[0xB0D0..0xB0DA], b"BASE\0\0\0\0\0\0");
        assert_eq!(&p.radio.mem[0xA020..0xA023], &[1, 2, 3], "erased with its sector, so written back");
        assert_eq!(&p.radio.mem[0xB000..0xB003], &[4, 5, 6], "erased with its sector, so written back");
        assert!(p.radio.writes.iter().all(|&a| a >= 0x9000), "{}: channels untouched", v.key);
    }
}

#[test]
fn a_settings_change_reaches_only_its_own_region() {
    let mut p = port(&VARIANT);
    let r = program(&mut p, &VARIANT, &[], Some(json!({"sql": "5"}))).unwrap();
    assert_eq!((r.verified, r.settings_written), (Some(true), Some(1)));
    assert_eq!(p.radio.writes, vec![0x9000]);
}

#[test]
fn a_radio_that_is_not_the_one_picked_is_refused_unread() {
    let bt = &crate::radios::radtel_rt470xbt::VARIANT;
    // The other ident: no answer at all.
    let e = handshake(&mut port(&crate::radios::talkpod_a36plus::VARIANT), &VARIANT).unwrap_err();
    assert!(e.contains("RT-470"), "{e}");
    // The same ident, another answer: refused, and the sibling is named.
    let mut p = port(bt);
    let e = handshake(&mut p, &VARIANT).unwrap_err();
    assert!(e.contains("0136018004000520") && e.contains("Radtel RT-470X BT"), "{e}");
    assert!(p.radio.reads.is_empty() && p.radio.writes.is_empty());
    assert_eq!(p.radio.ends, 1, "and let go again");
    let mut p = port(&VARIANT);
    p.radio.fingerprint[3] = 0x99;
    assert!(handshake(&mut p, &VARIANT).unwrap_err().contains("newer firmware"));
}

#[test]
fn a_radio_still_starting_up_is_asked_again() {
    let mut p = port(&VARIANT);
    p.radio.deaf = 3;
    handshake(&mut p, &VARIANT).unwrap();
}

#[test]
fn a_refused_block_stops_the_write_and_points_at_the_backup() {
    let v = &VARIANT;
    let mut p = port(v);
    p.radio.refuse_write = Some(0x0040);
    let e = program(&mut p, v, &[slot(0, "One")], None).unwrap_err();
    assert!(e.contains("0x0040") && e.contains("Restore"), "{e}");
    assert_eq!(p.radio.writes, vec![0x0000], "nothing after the refused block");
    assert_eq!(p.radio.ends, 2, "the failed write still ends its session");
}

#[test]
fn a_reply_out_of_step_stops_the_read() {
    let mut p = port(&VARIANT);
    p.radio.bad_header_at = Some(0x0080);
    handshake(&mut p, &VARIANT).unwrap();
    let e = download(&mut p, &VARIANT).unwrap_err();
    assert!(e.contains("0x0080") && e.contains("out of step"), "{e}");
}

#[test]
fn a_lost_byte_ends_the_session_and_says_what_to_do() {
    let mut p = port(&VARIANT);
    p.radio.drops_at = Some(0x0400);
    handshake(&mut p, &VARIANT).unwrap();
    let e = download(&mut p, &VARIANT).unwrap_err();
    assert!(e.contains("0x0400") && e.contains("Power-cycle"), "{e}");
    assert_eq!((p.radio.ends, p.radio.state), (1, State::Idle));
    p.radio.drops_at = None;
    p.radio.drops_f = true;
    let e = handshake(&mut p, &VARIANT).unwrap_err();
    assert!(e.contains("Power-cycle"), "{e}");
    assert_eq!((p.radio.ends, p.radio.state), (2, State::Idle));
    p.radio.drops_f = false;
    handshake(&mut p, &VARIANT).unwrap();
}

/// V1.17-V1.19 firmware reads thirty channel names from 0xB500, in the sector an
/// ANI change erases and past the end of a CHIRP image.
#[test]
fn channel_names_beside_the_ani_list_survive() {
    use crate::radios::{hiroyasu_hi8811, radtel_rt470l, radtel_rt470x};
    for v in [&radtel_rt470l::VARIANT, &radtel_rt470x::VARIANT, &hiroyasu_hi8811::VARIANT] {
        let mut p = port(v);
        p.radio.mem[0xB500..0xB6E0].fill(b'N');
        let r = program(&mut p, v, &[], Some(json!({"anicodes/0.code": "123"}))).unwrap();
        assert_eq!(r.verified, Some(true), "{}", v.key);
        assert!(p.radio.mem[0xB500..0xB6E0].iter().all(|&b| b == b'N'), "{}: program", v.key);

        // A CHIRP image, with and without its trailer.
        let chirp = vec![0u8; v.chirp_len];
        assert!(check_restore_file_for(v, &chirp).is_ok());
        assert!(check_restore_image_for(v, &chirp).is_err(), "too short to be written as it is");
        handshake(&mut p, v).unwrap();
        let image = whole_image(&mut p, v, &chirp, Duration::ZERO).unwrap();
        upload_regions(&mut p, &image, v.regions).unwrap();
        assert!(p.radio.mem[0xB000..0xB300].iter().all(|&b| b == 0), "{}", v.key);
        assert!(p.radio.mem[0xB500..0xB6E0].iter().all(|&b| b == b'N'), "{}: restore", v.key);
    }
}

#[test]
fn a_restore_puts_back_every_region() {
    for v in FAMILY {
        let mut p = port(v);
        let mut image = p.radio.mem[..v.image_len].to_vec();
        for &(a, b) in v.regions.iter().flat_map(|r| r.iter()) {
            image[a..b].iter_mut().enumerate().for_each(|(i, x)| *x = (i % 251) as u8);
        }
        handshake(&mut p, v).unwrap();
        upload_regions(&mut p, &image, v.regions).unwrap();
        let (ok, note) = verify_after_write(&mut p, v, &image, v.regions).unwrap();
        assert!(ok, "{}: {note:?}", v.key);
        assert!(p.radio.mem[0x4000..0x7D00].iter().all(|&b| b == 0x5A), "{}: channels 513-999", v.key);
    }
}

#[test]
fn a_radio_whose_firmware_may_hold_fewer_channels_is_warned_about() {
    let warned = |v: &'static Variant, last: usize| {
        let r = program(&mut port(v), v, &[slot(last, "Last")], None).unwrap();
        r.warnings.iter().any(|w| w.contains("firmware V1.22"))
    };
    let a36 = &crate::radios::talkpod_a36plus::VARIANT;
    assert!(!warned(a36, 255));
    assert!(warned(a36, 256));
    assert!(!warned(&crate::radios::talkpod_a36plus8w::VARIANT, 511));
}

/// Broadcast FM and the air band are receive only: neither may reach the radio
/// with a transmit frequency, and a channel the radio cannot tune is turned away.
#[test]
fn receive_only_channels_carry_no_transmit_frequency() {
    for v in FAMILY {
        let model = crate::seed::test_model(v.short);
        let mut taken = 0;
        for (mhz, mode, sends) in [
            (17.0, "FM", true), (29.6, "FM", true), (52.525, "FM", true), (98.5, "FM", false),
            (108.0, "AM", false), (121.5, "AM", false), (135.9875, "AM", false), (146.52, "FM", true),
            (178.0, "FM", true), (223.5, "FM", true), (360.0, "FM", true), (446.0, "FM", true),
            (519.0, "NFM", true), (640.0, "FM", true), (700.0, "FM", true), (927.5, "FM", true),
        ] {
            let mut s = slot(0, "X");
            s.channel.rx_freq = mhz;
            s.channel.mode = Some(mode.into());
            let tunes = v.bands.iter().any(|&(lo, hi)| (lo..=hi).contains(&mhz));
            assert_eq!(export::exclusion_reason(&s.channel, &model).is_none(), tunes, "{} {mhz}", v.key);
            if !tunes {
                continue;
            }
            taken += 1;
            let mut image = vec![0xFF; v.image_len];
            patch_image(v, &model, &mut image, &[s]);
            let back = decode_channels(v, &image);
            assert_eq!((back.len(), back[0].mode.as_str()), (1, mode), "{} {mhz}", v.key);
            assert_eq!(image[4..8] != [0xFF; 4], sends, "{} {mhz}", v.key);
        }
        assert!(taken >= 7, "{}", v.key);
        let mut edge = slot(0, "X").channel;
        edge.rx_freq = 1000.0;
        assert!(export::exclusion_reason(&edge, &model).is_some(), "1000 MHz does not fit the record");
    }
}
