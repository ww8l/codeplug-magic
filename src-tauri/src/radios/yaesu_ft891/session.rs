//! Whole-radio operations over one open CAT link: read everything into an
//! [`Ft891Image`], and write the memories that differ between two of them.

use serialport::SerialPort;

use super::cat::{query, set};
use super::image::{parse_tone, split_answers, Ft891Image};
use super::memory::{mt_set, Ft891Memory, ToneValue, CHANNEL_COUNT};

/// Items per menu group 01..18 — the CAT book's table, and exactly what the
/// radio answered when every number 01-01 … 20-30 was probed (FINDINGS.md).
pub(crate) const MENU_GROUPS: [u8; 18] = [3, 7, 2, 11, 20, 7, 13, 12, 6, 11, 9, 4, 2, 7, 18, 23, 1, 3];

/// 17-01 is RESET — an action, not a value. It does not answer a read, and it
/// is never written.
pub(crate) const RESET_MENU: &str = "1701";

pub(crate) fn menu_numbers() -> impl Iterator<Item = String> {
    MENU_GROUPS
        .iter()
        .enumerate()
        .flat_map(|(g, &n)| (1..=n).map(move |i| format!("{:02}{:02}", g + 1, i)))
        .filter(|m| m != RESET_MENU)
}

/// What the operator was on before a session moved the radio: reading a tone
/// needs `MC` through every memory, and an `MT` write selects its slot.
///
/// Review finding: only the channel was kept and `MC` sent back, so a backup
/// taken in VFO mode left the radio on a memory channel with the VFO frequency
/// gone. Measured restore (`ladder/h-state-restore.txt`): `MC<ch>` puts the
/// memory back; `FA<hz>` then lands in VFO at that frequency and `MD0<m>` sets
/// the mode. Memory-TUNE cannot be re-entered over CAT, so it comes back as VFO
/// on the same channel, frequency and mode — the closest the radio allows.
pub(crate) struct OperatingState {
    channel: Option<String>,
    /// IF P7: 0 VFO, 1 memory, 2 memory tune (others: PMS etc.).
    kind: char,
    freq: String,
    mode: char,
}

/// `IF;` → the state to put back. `None` when the answer does not parse.
pub(crate) fn operating_state(p: &mut dyn SerialPort) -> Option<OperatingState> {
    let a = query(p, "IF;").ok()?;
    let b = a.strip_prefix("IF")?.strip_suffix(';')?;
    if b.len() != 25 {
        return None;
    }
    let ch = &b[0..3];
    let channel = ch
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=CHANNEL_COUNT).contains(n))
        .map(|_| ch.to_string());
    let freq = b[3..12].to_string();
    freq.bytes().all(|c| c.is_ascii_digit()).then_some(())?;
    Some(OperatingState { channel, kind: b.as_bytes()[20] as char, freq, mode: b.as_bytes()[19] as char })
}

/// Best effort: every step is a plain front-panel action, and a radio that
/// refuses one is still on a working channel.
pub(crate) fn restore_state(p: &mut dyn SerialPort, st: Option<OperatingState>) {
    let Some(st) = st else { return };
    if let Some(ch) = &st.channel {
        let _ = set(p, &format!("MC{ch};"));
    }
    if st.kind != '1' {
        let _ = set(p, &format!("FA{};", st.freq));
        let _ = set(p, &format!("MD0{};", st.mode));
    }
}

fn read_tone(p: &mut dyn SerialPort, slot: usize) -> Result<[String; 3], String> {
    set(p, &format!("MC{:03};", slot + 1))
        .map_err(|e| format!("could not select memory {:03} to read its tone: {e}", slot + 1))?;
    let t = [query(p, "CT0;")?, query(p, "CN00;")?, query(p, "CN01;")?];
    parse_tone(&t).map_err(|e| format!("memory {:03}: {e}", slot + 1))?;
    Ok(t)
}

/// Read every memory, its tone, and every menu. Leaves the radio on the
/// channel it was on (selecting each memory to read its tone moves it).
pub(crate) fn read_image(
    p: &mut dyn SerialPort,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Ft891Image, String> {
    let was = operating_state(p);
    let menus: Vec<String> = menu_numbers().collect();
    let total = CHANNEL_COUNT * 2 + menus.len() + 5;
    let mut img = Ft891Image::default();
    let r = (|| {
        for slot in 0..CHANNEL_COUNT {
            let a = query(p, &format!("MT{:03};", slot + 1))?;
            let v = if a == "?;" {
                None
            } else {
                super::memory::parse_mt(&a).map_err(|e| format!("memory {:03}: {e}", slot + 1))?;
                Some(a)
            };
            img.memories.insert(slot, v);
            progress(slot + 1, total);
        }
        let programmed: Vec<usize> =
            img.memories.iter().filter(|(_, v)| v.is_some()).map(|(s, _)| *s).collect();
        for slot in programmed {
            img.tones.insert(slot, read_tone(p, slot)?);
            progress(CHANNEL_COUNT + slot + 1, total);
        }
        for (i, m) in menus.iter().enumerate() {
            let a = query(p, &format!("EX{m};"))?;
            if !a.starts_with(&format!("EX{m}")) {
                return Err(format!("menu {}-{} answered {a:?}", &m[..2], &m[2..]));
            }
            img.menus.insert(m.clone(), a);
            progress(CHANNEL_COUNT * 2 + i + 1, total);
        }
        for n in 1..=5u8 {
            let a = query(p, &format!("KM{n};"))?;
            if !a.starts_with(&format!("KM{n}")) {
                return Err(format!("keyer memory {n} answered {a:?}"));
            }
            img.keyer.insert(n, a);
            progress(CHANNEL_COUNT * 2 + menus.len() + n as usize, total);
        }
        Ok(())
    })();
    restore_state(p, was);
    r.map(|()| img)
}

/// What [`write_memories`] did.
#[derive(Debug, Default)]
pub(crate) struct WriteOutcome {
    pub written: Vec<usize>,
    /// Slots the target leaves empty that the radio still holds: CAT has no
    /// command that erases a memory.
    pub not_cleared: Vec<usize>,
    /// Written slots whose read-back differs, with what differs.
    pub mismatched: Vec<String>,
}

fn tone_differs(a: &ToneValue, b: &ToneValue) -> bool {
    a.ct != b.ct
        || (matches!(a.ct, '1' | '2') && a.ctcss_idx != b.ctcss_idx)
        || (a.ct == '3' && a.dcs_idx != b.dcs_idx)
}

fn same(a: &Ft891Memory, b: &Ft891Memory) -> bool {
    a.tone_mode == b.tone_mode && mt_set(0, a) == mt_set(0, b) && !tone_differs(&a.tone, &b.tone)
}

/// Write every memory that differs between `current` (what the radio holds,
/// read in this session) and `target`, then read each one back.
///
/// The sequence is the one the ladder measured (FINDINGS.md, rungs B-D3):
/// `MT` writes the record, selects the slot, and WIPES its tone — so a memory
/// with a tone always gets `MC` + `CN` + `CT` after its `MT`, changed or not.
/// `CN`/`CT` change the selected memory's live state, which the radio commits
/// to the memory only when it LEAVES the channel, so each tone write ends by
/// selecting another programmed memory. Reading back before that commit shows
/// the old tone mode — the false mismatch rung D1 reported.
pub(crate) fn write_memories(
    p: &mut dyn SerialPort,
    current: &Ft891Image,
    target: &Ft891Image,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<WriteOutcome, String> {
    let was = operating_state(p);
    let mut out = WriteOutcome::default();
    let mut plan = Vec::new();
    for slot in 0..CHANNEL_COUNT {
        match (current.memory(slot)?, target.memory(slot)?) {
            (Some(_), None) => out.not_cleared.push(slot),
            (cur, Some(t)) if cur.as_ref().is_none_or(|c| !same(c, &t)) => plan.push((slot, t)),
            _ => {}
        }
    }
    // Memories the radio holds before this write — the places a tone write can
    // step off to so the radio commits it. CAT cannot erase one, so they stay
    // programmed throughout; slots written so far join them below.
    let mut on_radio: Vec<usize> =
        (0..CHANNEL_COUNT).filter(|s| current.memories.get(s).is_some_and(|v| v.is_some())).collect();
    let total = plan.len();
    let r = (|| {
        for (i, (slot, t)) in plan.iter().enumerate() {
            let n = slot + 1;
            set(p, &mt_set(*slot, t)).map_err(|e| format!("memory {n:03}: {e}"))?;
            if t.tone.ct != '0' {
                let away = on_radio.iter().find(|&&s| s != *slot).copied().ok_or_else(|| {
                    format!(
                        "memory {n:03}: the radio commits a tone only when it leaves the channel, \
                         and it holds no other memory to leave to"
                    )
                })?;
                let tone = |p: &mut dyn SerialPort, cmd: String| {
                    set(p, &cmd).map_err(|e| format!("memory {n:03} tone: {e}"))
                };
                tone(p, format!("MC{n:03};"))?;
                match t.tone.ct {
                    '3' => tone(p, format!("CN01{:03};", t.tone.dcs_idx))?,
                    _ => tone(p, format!("CN00{:03};", t.tone.ctcss_idx))?,
                }
                tone(p, format!("CT0{};", t.tone.ct))?;
                tone(p, format!("MC{:03};", away + 1))?;
            }
            out.written.push(*slot);
            if !on_radio.contains(slot) {
                on_radio.push(*slot);
            }
            progress(i + 1, total);
        }
        // Read back every slot written, tone included.
        for &slot in &out.written {
            let n = slot + 1;
            let a = query(p, &format!("MT{n:03};"))?;
            let want = target.memory(slot)?.expect("planned from Some");
            let got = match super::memory::parse_mt(&a) {
                Ok(mut m) => {
                    m.tone = parse_tone(&read_tone(p, slot)?)?;
                    m
                }
                Err(_) => {
                    out.mismatched.push(format!("memory {n:03} reads back {a:?}"));
                    continue;
                }
            };
            if !same(&got, &want) {
                out.mismatched.push(format!(
                    "memory {n:03}: wrote {} with tone {:?}, reads back {} with tone {:?}",
                    mt_set(slot, &want),
                    want.tone,
                    mt_set(slot, &got),
                    got.tone
                ));
            }
        }
        Ok(())
    })();
    restore_state(p, was);
    r.map(|()| out)
}

/// The three `TN` answers a target tone value would read back as.
pub(crate) fn tone_answers(t: &ToneValue) -> [String; 3] {
    let v = split_answers(&format!("CT0{};CN00{:03};CN01{:03};", t.ct, t.ctcss_idx, t.dcs_idx));
    v.try_into().expect("three answers")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use crate::radios::fake_port::FakePort;
    use crate::radios::yaesu_ft891::cat::fake::FakeFt891;

    fn radio() -> FakeFt891 {
        let mut a = BTreeMap::new();
        a.insert("IF;".into(), "IF016014031700+000000120000;".into());
        a.insert("MT001;".into(), "MT016050000000+00000032000006CW 50.0    ;".into());
        a.insert("MT016;".into(), "MT016014025000+000000320000020CW 14.025 ;".into());
        a.insert("MT029;".into(), "MT016029620000+0000004220021K2QH 10M    ;".into());
        for m in menu_numbers() {
            a.insert(format!("EX{m};"), format!("EX{m}0;"));
        }
        a.insert("EX0904;".into(), "EX09040100;".into());
        for n in 1..=5 {
            a.insert(format!("KM{n};"), format!("KM{n}}};"));
        }
        let mut r = FakeFt891::new(a);
        r.tones.insert("029".into(), ["CT02;".into(), "CN00023;".into(), "CN01000;".into()]);
        r
    }

    #[test]
    fn a_read_takes_every_memory_tone_and_menu_and_puts_the_radio_back() {
        let mut p = FakePort::new(radio());
        let img = read_image(&mut p, &mut |_, _| {}).unwrap();
        assert_eq!(img.memories.len(), 99);
        assert_eq!(img.memories.values().filter(|v| v.is_some()).count(), 3);
        assert_eq!(img.menus.len(), 158, "159 menus less RESET");
        assert_eq!(img.keyer.len(), 5);
        assert!(!img.menus.contains_key("1701"));
        assert_eq!(img.memory(28).unwrap().unwrap().tone.ctcss_idx, 23);
        assert_eq!(p.radio.selected, "016", "left on the channel it was on");
        assert!(!p.radio.log.iter().any(|c| c.starts_with("EX1701")), "never touches RESET");
        let back = Ft891Image::parse(&img.to_bytes()).unwrap();
        assert_eq!(back, img);
    }

    /// Review finding: a read used to leave a VFO operator on a memory channel.
    #[test]
    fn a_read_taken_in_vfo_mode_puts_the_vfo_back() {
        let mut r = radio();
        // VFO (P7 = 0) on 14.0317 MHz, CW (P6 = 3), channel 016 selected.
        r.answers.insert("IF;".into(), "IF016014031700+000000300000;".into());
        let mut p = FakePort::new(r);
        read_image(&mut p, &mut |_, _| {}).unwrap();
        let tail: Vec<&String> = p.radio.log.iter().rev().take(6).collect();
        assert!(tail.iter().any(|c| *c == "FA014031700;"), "{tail:?}");
        assert!(tail.iter().any(|c| *c == "MD03;"), "{tail:?}");
    }

    #[test]
    fn a_read_taken_on_a_memory_only_reselects_it() {
        let mut p = FakePort::new(radio());
        // radio(): IF says memory-tune; make it plain memory (P7 = 1).
        p.radio.answers.insert("IF;".into(), "IF016014025000+000000310000;".into());
        read_image(&mut p, &mut |_, _| {}).unwrap();
        assert_eq!(p.radio.selected, "016");
        assert!(!p.radio.log.iter().any(|c| c.starts_with("FA")), "no VFO change for a memory operator");
    }

    #[test]
    fn a_write_sends_only_what_changed_and_reads_it_back() {
        let mut p = FakePort::new(radio());
        let cur = read_image(&mut p, &mut |_, _| {}).unwrap();
        let mut target = cur.clone();
        // Rename 001; put a 100.0 Hz tone on 029; leave 016 out of the codeplug.
        let mut m = target.memory(0).unwrap().unwrap();
        m.tag = "NEW NAME    ".into();
        target.memories.insert(0, Some(mt_set(0, &m)));
        let mut k = target.memory(28).unwrap().unwrap();
        k.tone.ctcss_idx = 12;
        target.memories.insert(28, Some(mt_set(28, &k)));
        target.tones.insert(28, tone_answers(&k.tone));
        target.memories.insert(15, None);
        target.tones.remove(&15);

        p.radio.log.clear();
        let out = write_memories(&mut p, &cur, &target, &mut |_, _| {}).unwrap();
        assert_eq!(out.written, vec![0, 28]);
        assert_eq!(out.not_cleared, vec![15], "CAT cannot erase 016");
        assert!(out.mismatched.is_empty(), "{:?}", out.mismatched);
        let sets: Vec<&String> =
            p.radio
                .log
                .iter()
                .filter(|c| c.len() > 6 && (c.starts_with("MT") || c.starts_with("CN")))
                .collect();
        assert_eq!(sets.len(), 3, "{sets:?}");
        assert!(p.radio.log.contains(&"CN00012;".to_string()));
        assert!(!p.radio.log.iter().any(|c| c.starts_with("EX") && c.len() > 7), "no menu writes");
        assert_eq!(p.radio.selected, "016");
    }

    /// The bug the ladder caught: an `MT` write wipes the slot's tone, so a
    /// RENAME of a tone memory (Tim's 029, 146.2 Hz) must put the tone back
    /// even though the tone did not change.
    #[test]
    fn renaming_a_tone_memory_keeps_its_tone() {
        let mut p = FakePort::new(radio());
        let cur = read_image(&mut p, &mut |_, _| {}).unwrap();
        let mut target = cur.clone();
        let mut k = target.memory(28).unwrap().unwrap();
        k.tag = "KQ2H 10M    ".into();
        target.memories.insert(28, Some(mt_set(28, &k)));
        let out = write_memories(&mut p, &cur, &target, &mut |_, _| {}).unwrap();
        assert_eq!(out.written, vec![28]);
        assert!(out.mismatched.is_empty(), "{:?}", out.mismatched);
        assert_eq!(p.radio.tone("029")[1], "CN00023;", "146.2 Hz survives the rename");
        assert_eq!(p.radio.tone("029")[0], "CT02;");
    }

    #[test]
    fn a_dcs_memory_goes_out_as_p8_zero_and_arrives_through_ct03() {
        let mut p = FakePort::new(radio());
        let cur = read_image(&mut p, &mut |_, _| {}).unwrap();
        let mut target = cur.clone();
        let c = crate::models::Channel {
            rx_freq: 29.6,
            tx_freq: Some(29.6),
            mode: Some("FM".into()),
            tone_mode: Some("DTCS".into()),
            dcs_code: Some("023".into()),
            ..Default::default()
        };
        let menus = super::super::memory::RadioMenus { dcs_polarity: Some('0'), ..Default::default() };
        let m = super::super::memory::encode_channel(&c, "DCS TEST", None, &menus).unwrap();
        assert_eq!(m.tone_mode, '3');
        target.memories.insert(98, Some(mt_set(98, &m)));
        target.tones.insert(98, tone_answers(&m.tone));
        let out = write_memories(&mut p, &cur, &target, &mut |_, _| {}).unwrap();
        assert!(out.mismatched.is_empty(), "{:?}", out.mismatched);
        let mt = p.radio.log.iter().find(|c| c.starts_with("MT099") && c.len() == 41).unwrap();
        assert_eq!(&mt[23..24], "0", "P8 = 3 is refused by the radio");
        assert_eq!(p.radio.tone("099"), ["CT03;", "CN00000;", "CN01000;"]);
    }

    #[test]
    fn a_refused_write_stops_and_names_the_memory() {
        let mut p = FakePort::new(radio());
        let cur = read_image(&mut p, &mut |_, _| {}).unwrap();
        let mut target = cur.clone();
        let mut m = target.memory(0).unwrap().unwrap();
        m.freq_hz = 50_100_000;
        target.memories.insert(0, Some(mt_set(0, &m)));
        p.radio.refuse.push("MT001050100000".into());
        let e = write_memories(&mut p, &cur, &target, &mut |_, _| {}).unwrap_err();
        assert!(e.contains("memory 001") && e.contains("refused"), "{e}");
    }
}
