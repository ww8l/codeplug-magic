use super::*;
use crate::commands::export::CodeplugGroup;
use crate::models::{Channel, RadioModel};
use crate::radios::driver::RadioDriver;
use crate::radios::fake_port::{FakePort, FakeRadio};
use crate::radios::kenwood_thd75_opend74::DRIVER;

/// Speaks `usb.rs`'s own idea of the protocol, so it proves the order of things
/// and what happens when one goes wrong, not the frames; a radio did those.
pub(in super::super) struct FakeD75 {
    pub image: Vec<u8>,
    id: &'static str,
    pub fv: &'static str,
    /// Goes into program mode without saying so.
    mute_entry: bool,
    /// Answers the first `ID` with a late `?`.
    late: bool,
    program: bool,
    pub ended: bool,
    pub writes: Vec<usize>,
    /// A block's frame arrived in pieces.
    split: bool,
    pub refuse: Option<usize>,
    /// Acknowledges this block and does not store it.
    pub forget: Option<usize>,
}

impl FakeD75 {
    pub fn port(image: Vec<u8>) -> FakePort<Self> {
        FakePort::new(Self {
            image,
            id: "ID TH-D75",
            fv: "FV 1.03",
            mute_entry: false,
            late: false,
            program: false,
            ended: false,
            writes: Vec::new(),
            split: false,
            refuse: None,
            forget: None,
        })
    }
}

impl FakeRadio for FakeD75 {
    fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
        if !self.program {
            let Some(end) = req.iter().position(|&b| b == b'\r') else { return 0 };
            out.extend_from_slice(match &req[..end] {
                b"ID" if std::mem::take(&mut self.late) => b"?",
                b"ID" => self.id.as_bytes(),
                b"FV" => self.fv.as_bytes(),
                b"0M PROGRAM" => {
                    self.program = true;
                    if self.mute_entry {
                        return end + 1;
                    }
                    b"0M"
                }
                _ => b"?",
            });
            out.push(b'\r');
            return end + 1;
        }
        let block = |r: &[u8]| usize::from(u16::from_be_bytes([r[1], r[2]]));
        match req.first() {
            Some(b'R') if req.len() >= 5 => {
                let b = block(req);
                out.extend_from_slice(&header(b'W', b));
                out.extend_from_slice(block_of(&self.image, b));
                5
            }
            Some(b'W') if req.len() >= 5 + BLOCK_LEN => {
                let b = block(req);
                if self.refuse == Some(b) {
                    out.push(0x15);
                } else {
                    self.writes.push(b);
                    if self.forget != Some(b) {
                        self.image[b * BLOCK_LEN..][..BLOCK_LEN].copy_from_slice(&req[5..][..BLOCK_LEN]);
                    }
                    out.push(ACK);
                }
                5 + BLOCK_LEN
            }
            Some(&ACK) => {
                out.push(ACK);
                1
            }
            Some(b'E') => {
                self.program = false;
                self.ended = true;
                1
            }
            Some(b'W') => {
                self.split = true;
                0
            }
            _ => 0,
        }
    }
}

/// A radio's image: every byte distinct enough that a stray write shows, flags
/// well-formed, two memories in use.
pub(in super::super) fn image() -> Vec<u8> {
    let mut v: Vec<u8> = (0..IMAGE_LEN).map(|i| (i.wrapping_mul(31) ^ 0xA5) as u8).collect();
    for k in 0..1200 {
        v[0x2000 + k * 4..][..4].copy_from_slice(&[if k < 2 { 0 } else { 0xFF }, 0, 0, 0xFF]);
    }
    // The ten weather channels, as the radio has them.
    for k in 1101..1111 {
        v[0x2000 + k * 4..][..4].copy_from_slice(&[0, 0, 0x20, 0xC0]);
    }
    v
}

fn with_id(mut v: Vec<u8>) -> Vec<u8> {
    let id = 1_234_567u32;
    v[DMR_ID_AT..][..4].copy_from_slice(&id.to_le_bytes());
    v[DMR_ID_AT + 4..][..4].copy_from_slice(&(!id).to_le_bytes());
    v
}

fn model() -> RadioModel {
    RadioModel {
        display_name: "Kenwood TH-D75 (OpenD74)".into(),
        driver_key: Some("kenwood_thd75_opend74".into()),
        max_name_length: Some(16),
        analog_capable: true,
        dmr_capable: true,
        tx_bands: Some("[[144.0,148.0],[430.0,450.0]]".into()),
        ..RadioModel::default()
    }
}

fn row(name: &str, mode: &str, rx: f64, tg: Option<i64>) -> ExpandedChannel {
    ExpandedChannel {
        channel: Channel {
            id: 1,
            name_long: Some(name.into()),
            mode: Some(mode.into()),
            rx_freq: rx,
            ..Channel::default()
        },
        tg_label: None,
        timeslot: tg.map(|_| 2),
        tg_number: tg,
        tg_call_type: None,
        tg_inline: false,
    }
}

fn rows() -> Vec<ExpandedChannel> {
    vec![
        row("Simplex", "FM", 146.52, None),
        row("Hotspot", "DMR", 438.8, Some(91)),
        row("Sideband", "USB", 144.2, None),
    ]
}

struct Files(std::path::PathBuf);

impl Files {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("opend74-usb-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
    fn backup(&self) -> std::path::PathBuf {
        self.0.join("b.img")
    }
    fn run(&self, p: &mut FakePort<FakeD75>, rows: &[ExpandedChannel]) -> Result<ProgramReport, String> {
        let m = model();
        let groups: [CodeplugGroup; 0] = [];
        let payload = CodeplugPayload {
            model: &m,
            groups: &groups,
            channels: rows,
            scan_lists: &[],
            scan_list_overrides: &[],
            contact_users: &[],
        };
        program_on(p, &payload, &self.backup(), &self.0.join("e.img"))
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_program_backs_up_writes_only_memories_and_verifies() {
    let before = with_id(image());
    let mut p = FakeD75::port(before.clone());
    let f = Files::new("ok");
    let r = f.run(&mut p, &rows()).expect("program");

    assert_eq!((r.verified, r.channels_written, r.slots_cleared), (Some(true), 2, 0));
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.skipped.len(), 1, "sideband is not one of this radio's analog modes");
    assert_eq!(r.channels.len(), 2);
    assert_eq!(r.channels[1].mode.as_deref(), Some("DV TG91"));
    assert!(p.radio.ended, "the radio must be taken out of program mode");
    assert!(!p.radio.split, "each block must go out in one piece");
    assert!(std::fs::read(f.backup()).unwrap() == before, "the backup is the radio as it was");
    let same = |r: std::ops::Range<usize>| p.radio.image[r.clone()] == before[r];
    assert!(same(0..0x2000) && same(0x15000..IMAGE_LEN));
}

#[test]
fn a_second_program_of_the_same_codeplug_writes_nothing() {
    let mut p = FakeD75::port(with_id(image()));
    let f = Files::new("again");
    f.run(&mut p, &rows()).unwrap();
    p.radio.writes.clear();
    let r = f.run(&mut p, &rows()).unwrap();
    assert!(p.radio.writes.is_empty());
    assert_eq!(r.verified, Some(true));
}

#[test]
fn a_refused_block_stops_names_the_backup_and_leaves_program_mode() {
    let mut p = FakeD75::port(with_id(image()));
    p.radio.refuse = Some(0x40);
    let f = Files::new("refused");
    let e = f.run(&mut p, &rows()).expect_err("must fail");
    assert!(e.contains("0x40") && e.contains("b.img"), "{e}");
    assert!(p.radio.ended);
    assert!(p.radio.writes.iter().all(|&b| b < 0x40), "nothing after the refusal");
}

#[test]
fn a_block_that_did_not_stick_is_not_called_verified() {
    let mut p = FakeD75::port(with_id(image()));
    p.radio.forget = Some(0x40);
    let r = Files::new("forgot").run(&mut p, &rows()).unwrap();
    assert_eq!(r.verified, Some(false));
    assert!(r.note.contains("read back differently"), "{}", r.note);
}

#[test]
fn another_radio_is_never_put_in_program_mode() {
    let mut p = FakeD75::port(image());
    p.radio.id = "ID TH-D74";
    let e = Files::new("other").run(&mut p, &rows()).expect_err("must fail");
    assert!(e.contains("TH-D74"), "{e}");
    assert!(!p.radio.program && !p.radio.ended);
}

#[test]
fn a_late_reply_to_the_wake_up_is_not_another_radio() {
    let mut p = FakeD75::port(image());
    p.radio.late = true;
    let id = identify(&mut p).unwrap();
    assert_eq!(id.ident_ascii.as_deref(), Some("TH-D75 FV 1.03"));
}

#[test]
fn a_radio_that_enters_program_mode_silently_is_taken_out_again() {
    let mut p = FakeD75::port(image());
    p.radio.mute_entry = true;
    let e = Files::new("mute").run(&mut p, &rows()).expect_err("must fail");
    assert!(e.contains("switch it off and on"), "{e}");
    assert!(p.radio.ended && !p.radio.program && p.radio.writes.is_empty());
}

/// Stock firmware gives the same `ID` and `FV`, and would take a DMR memory for a
/// D-STAR call.
#[test]
fn without_a_dmr_id_only_stock_channels_are_written() {
    let f = Files::new("noid");
    let mut typed = row("P25 Parrot", "DSTAR", 438.8, None);
    typed.channel.dstar_ur_call = Some("P2510".into());
    let m = RadioModel { dstar_capable: true, ysf_capable: true, ..model() };
    for special in [rows().remove(1), typed, row("Fusion", "YSF", 438.8, None)] {
        let rows = [row("Simplex", "FM", 146.52, None), special];
        let payload = CodeplugPayload {
            model: &m,
            groups: &[],
            channels: &rows,
            scan_lists: &[],
            scan_list_overrides: &[],
            contact_users: &[],
        };
        let mut p = FakeD75::port(image());
        let e = program_on(&mut p, &payload, &f.backup(), &f.0.join("e.img"))
            .expect_err("must be refused");
        assert!(e.contains("993"), "{e}");
        assert!(p.radio.writes.is_empty() && p.radio.ended);
    }
    let r = f.run(&mut FakeD75::port(image()), &rows()[..1]).unwrap();
    assert_eq!((r.verified, r.channels_written), (Some(true), 1));
}

#[test]
fn a_codeplug_of_calls_that_do_not_fit_leaves_the_radio_alone() {
    let mut p = FakeD75::port(with_id(image()));
    let mut ec = row("Too Long", "DMR", 438.8, Some(310_000));
    ec.timeslot = Some(1);
    let e = Files::new("nofit").run(&mut p, &[ec]).expect_err("must be refused");
    assert!(e.contains("not touched"), "{e}");
    assert!(p.radio.writes.is_empty() && !p.radio.program && !p.radio.ended);
}

#[test]
fn a_restore_undoes_a_program() {
    let before = with_id(image());
    let mut p = FakeD75::port(before.clone());
    Files::new("undo").run(&mut p, &rows()).unwrap();
    assert!(p.radio.image != before);
    restore_on(&mut p, &before).unwrap();
    assert!(p.radio.image == before);
}

#[test]
fn only_a_whole_usb_backup_can_be_restored() {
    let r = DRIVER.as_image_restorer().unwrap();
    assert!(r.check_restore_image(&image()).is_ok());
    assert!(r.check_restore_image(&image()[..RADIO_BODY_LEN]).is_err());
    assert!(r.check_restore_image(&vec![0; IMAGE_LEN]).is_err());
}

/// Changes memory 999 on a real radio and puts it back. Keep the cable in.
///
/// `D75_PORT=/dev/cu.usbmodem101 D75_BACKUP=<file> cargo test hw_opend74_usb -- --ignored --nocapture`
#[test]
#[ignore = "needs a TH-D75 on D75_PORT"]
fn hw_opend74_usb() {
    let port = std::env::var("D75_PORT").expect("D75_PORT");
    let reader = DRIVER.as_image_reader().unwrap();
    let restorer = DRIVER.as_image_restorer().unwrap();
    let again = || reader.download_image(&port).expect("read back").1;

    let (ident, before) = reader.download_image(&port).expect("download");
    println!("{:?}, {} memories in use", ident.ident_ascii, memory::used_slots(&before));
    std::fs::write(std::env::var("D75_BACKUP").expect("D75_BACKUP"), &before).unwrap();

    let name = 0x10000 + 999 * 16;
    let mut changed = before.clone();
    changed[name..name + 8].copy_from_slice(b"USB TEST");
    restorer.restore_image(&port, &changed).expect("write");
    assert_eq!(&again()[name..name + 8], b"USB TEST");
    restorer.restore_image(&port, &before).expect("put back");
    let after = again();
    assert!(after[0x2000..0x15000] == before[0x2000..0x15000], "the memories are not as they were");
    println!("written, verified and put back");
}

/// Reads the whole radio `D75_READS` times (3 by default) and writes nothing.
#[test]
#[ignore = "needs a TH-D75 on D75_PORT"]
fn hw_opend74_usb_read_only() {
    let port = std::env::var("D75_PORT").expect("D75_PORT");
    let reads = std::env::var("D75_READS").ok().and_then(|n| n.parse().ok()).unwrap_or(3);
    for n in 0..reads {
        let start = Instant::now();
        let (_, image) = DRIVER.as_image_reader().unwrap().download_image(&port).expect("download");
        println!("read {n}: {} memories, {:?}", memory::used_slots(&image), start.elapsed());
    }
}

/// Programs a real codeplug the way the app does: its first channels alone, so
/// that the radio really changes, then all of it. `D75_DB` is a COPY of the
/// library and `D75_DIR` takes the backups.
#[tokio::test]
#[ignore = "needs a TH-D75 on D75_PORT and a library in D75_DB; replaces the radio's memories"]
async fn hw_opend74_usb_program() {
    let var = |n: &str| std::env::var(n).unwrap_or_else(|_| panic!("{n}"));
    let (port, dir) = (var("D75_PORT"), std::path::PathBuf::from(var("D75_DIR")));
    let pool = sqlx::SqlitePool::connect(&format!("sqlite:{}", var("D75_DB"))).await.unwrap();
    let id = std::env::var("D75_CODEPLUG").map_or(1, |n| n.parse().unwrap());
    let resolved = crate::commands::export::resolve_codeplug_payload(&pool, id).await.unwrap();
    let programmer = DRIVER.as_codeplug_programmer().unwrap();

    let all = resolved.payload();
    let few = CodeplugPayload { channels: &all.channels[..5], ..resolved.payload() };
    for payload in [&few, &all, &all] {
        let start = Instant::now();
        let r = programmer.program(&port, payload, &dir).expect("program");
        println!(
            "{} written, {} cleared, {} skipped, {} blocks, verified {:?}, {:?}, {:?}",
            r.channels_written, r.slots_cleared, r.skipped.len(), r.windows_written.len(),
            r.verified, r.warnings, start.elapsed()
        );
        assert_eq!(r.verified, Some(true));
    }
}
