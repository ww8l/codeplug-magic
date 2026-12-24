//! The FT-891 "image": a canonical text record of everything CAT read.
//!
//! The radio has no clone mode and no memory image, so the app's backup is made
//! of the radio's own CAT answers, one per line, in a fixed order:
//!
//! ```text
//! FT891-CAT 1
//! ID → ID0650;
//! MT001 → MT016050000000+00000032000006CW 50.0    ;
//! TN001 → CT02;CN00023;CN01000;
//! MO001 → NA00;NB00;PA01;RA00;GT04;
//! MT026 → ?;
//! EX0101 → EX01010300;
//! ```
//!
//! (`→` is a tab.) `MT` lines carry the answer exactly as the radio sent it (including its
//! echo of the SELECTED channel, not the asked-for one), `?;` for an empty slot.
//! `TN` lines exist only for programmed slots and carry what `CT0;`, `CN00;`
//! and `CN01;` answered with that memory selected. `MO` lines are the same for
//! the memory's options (`options.rs`); a backup from before 2026-12-24 has none,
//! and its options read as not known. `EX` lines are every menu.
//! Text rather than bytes because it is the radio's own words — a backup is
//! readable, and two of them `diff` meaningfully.

use std::collections::BTreeMap;

use super::memory::{parse_mt, Ft891Memory, ToneValue, CHANNEL_COUNT};
use super::options::MemOptions;

pub(crate) const HEADER: &str = "FT891-CAT 1";
pub(crate) const ID_ANSWER: &str = "ID0650;";

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Ft891Image {
    /// `MT<nnn>` answers, keyed by the 0-based slot asked for. `None` = `?;`.
    pub memories: BTreeMap<usize, Option<String>>,
    /// `TN<nnn>` — the raw `CT`/`CN00`/`CN01` answers for a programmed slot.
    pub tones: BTreeMap<usize, [String; 3]>,
    /// `MO<nnn>` — the raw answers to `options::READS` for a programmed slot.
    pub options: BTreeMap<usize, [String; 5]>,
    /// `EX<nnnn>` answers keyed by the 4-digit menu number.
    pub menus: BTreeMap<String, String>,
    /// `KM<n>` answers, the five CW keyer memory texts, keyed 1-5.
    pub keyer: BTreeMap<u8, String>,
}

impl Ft891Image {
    /// The memory in `slot`, tone value included, or `None` for an empty slot.
    pub(crate) fn memory(&self, slot: usize) -> Result<Option<Ft891Memory>, String> {
        let Some(Some(answer)) = self.memories.get(&slot) else { return Ok(None) };
        let mut m = parse_mt(answer).map_err(|e| format!("memory {:03}: {e}", slot + 1))?;
        if let Some(t) = self.tones.get(&slot) {
            m.tone = parse_tone(t).map_err(|e| format!("memory {:03} tone: {e}", slot + 1))?;
            // P8 mirrors the committed CT, and DCS (3) cannot be written in an
            // MT line — a built image carries it as 0 — so the tone line says it.
            if m.tone.ct == '3' {
                m.tone_mode = '3';
            }
        }
        if let Some(o) = self.options.get(&slot) {
            let o = MemOptions::parse(o).map_err(|e| format!("memory {:03} options: {e}", slot + 1))?;
            m.opts = o.for_mode(m.mode);
        }
        Ok(Some(m))
    }

    /// A menu's P2 as the radio sent it (`EX0904` → `"0100"`).
    pub(crate) fn menu_value(&self, menu: &str) -> Option<&str> {
        let a = self.menus.get(menu)?;
        a.strip_prefix("EX")?.strip_prefix(menu)?.strip_suffix(';')
    }

    /// Menus 09-04 / 09-05 as MHz. Their P2 is kHz, NOT the book's "10 kHz
    /// steps": `0100` is the 100 kHz 10 m offset and `1000` the 1 MHz 6 m one,
    /// both anchored on real repeaters (FINDINGS.md).
    pub(crate) fn band_offset_mhz(&self, rx_hz: u32) -> Option<f64> {
        let (menu, _) = super::memory::offset_menu(rx_hz)?;
        let khz: u32 = self.menu_value(menu)?.parse().ok()?;
        Some(khz as f64 / 1000.0)
    }

    /// The radio-wide menus a memory is checked against (09-04/09-05/09-06).
    pub(crate) fn radio_menus(&self) -> super::memory::RadioMenus {
        super::memory::RadioMenus {
            offset_28_mhz: self.band_offset_mhz(28_000_000),
            offset_50_mhz: self.band_offset_mhz(50_000_000),
            dcs_polarity: self.menu_value("0906").and_then(|v| v.chars().next()),
        }
    }

    pub(crate) fn to_text(&self) -> String {
        let mut s = format!("{HEADER}\nID\t{ID_ANSWER}\n");
        for (slot, a) in &self.memories {
            s.push_str(&format!("MT{:03}\t{}\n", slot + 1, a.as_deref().unwrap_or("?;")));
            if let Some(t) = self.tones.get(slot) {
                s.push_str(&format!("TN{:03}\t{}{}{}\n", slot + 1, t[0], t[1], t[2]));
            }
            if let Some(o) = self.options.get(slot) {
                s.push_str(&format!("MO{:03}\t{}\n", slot + 1, o.concat()));
            }
        }
        for (n, a) in &self.menus {
            s.push_str(&format!("EX{n}\t{a}\n"));
        }
        for (n, a) in &self.keyer {
            s.push_str(&format!("KM{n}\t{a}\n"));
        }
        s
    }

    pub(crate) fn to_bytes(&self) -> Vec<u8> {
        self.to_text().into_bytes()
    }

    /// Parse and check a backup. Refuses anything that is not an FT-891 CAT
    /// record, so a file from another radio in `radio-backups/` is turned away
    /// before a single command goes out.
    pub(crate) fn parse(bytes: &[u8]) -> Result<Self, String> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "not an FT-891 backup (not text — this is another radio's image)".to_string())?;
        let mut lines = text.lines();
        if lines.next().map(str::trim_end) != Some(HEADER) {
            return Err(format!("not an FT-891 backup (the first line is not \"{HEADER}\")"));
        }
        let mut img = Ft891Image::default();
        let mut saw_id = false;
        for (i, line) in lines.enumerate() {
            let line = line.trim_end_matches('\r');
            if line.is_empty() {
                continue;
            }
            let (key, val) = line
                .split_once('\t')
                .ok_or_else(|| format!("FT-891 backup line {}: no tab", i + 2))?;
            let bad = || format!("FT-891 backup line {}: {line:?}", i + 2);
            if key == "ID" {
                if val != ID_ANSWER {
                    return Err(format!("this backup came from a radio that answered {val}, not an FT-891"));
                }
                saw_id = true;
            } else if let Some(n) = key.strip_prefix("MT") {
                let slot = slot_of(n).ok_or_else(bad)?;
                let v = if val == "?;" {
                    None
                } else {
                    parse_mt(val).map_err(|e| format!("{}: {e}", bad()))?;
                    Some(val.to_string())
                };
                img.memories.insert(slot, v);
            } else if let Some(n) = key.strip_prefix("TN") {
                let slot = slot_of(n).ok_or_else(bad)?;
                let parts = split_answers(val);
                let t: [String; 3] = parts.try_into().map_err(|_| bad())?;
                parse_tone(&t).map_err(|e| format!("{}: {e}", bad()))?;
                img.tones.insert(slot, t);
            } else if let Some(n) = key.strip_prefix("MO") {
                let slot = slot_of(n).ok_or_else(bad)?;
                let o: [String; 5] = split_answers(val).try_into().map_err(|_| bad())?;
                MemOptions::parse(&o).map_err(|e| format!("{}: {e}", bad()))?;
                img.options.insert(slot, o);
            } else if let Some(n) = key.strip_prefix("KM") {
                let n: u8 = n.parse().ok().filter(|n| (1..=5).contains(n)).ok_or_else(bad)?;
                if !val.starts_with(&format!("KM{n}")) || !val.ends_with(';') {
                    return Err(bad());
                }
                img.keyer.insert(n, val.to_string());
            } else if let Some(n) = key.strip_prefix("EX") {
                if n.len() != 4 || !n.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(bad());
                }
                img.menus.insert(n.to_string(), val.to_string());
            } else {
                return Err(bad());
            }
        }
        if !saw_id {
            return Err("FT-891 backup has no ID line".into());
        }
        if img.memories.len() != CHANNEL_COUNT {
            return Err(format!(
                "FT-891 backup holds {} memory lines, not {CHANNEL_COUNT} — it is incomplete",
                img.memories.len()
            ));
        }
        Ok(img)
    }
}

fn slot_of(n: &str) -> Option<usize> {
    let v: usize = n.parse().ok()?;
    (n.len() == 3 && (1..=CHANNEL_COUNT).contains(&v)).then(|| v - 1)
}

/// `"CT02;CN00023;CN01000;"` → the three answers, terminators kept.
pub(crate) fn split_answers(s: &str) -> Vec<String> {
    s.split_inclusive(';').map(str::to_string).collect()
}

/// The three tone answers (`CT0x;`, `CN00xxx;`, `CN01xxx;`) as a value.
pub(crate) fn parse_tone(t: &[String; 3]) -> Result<ToneValue, String> {
    let ct = t[0].strip_prefix("CT0").and_then(|r| r.strip_suffix(';')).filter(|r| r.len() == 1);
    let ct = ct.and_then(|r| r.chars().next()).filter(|c| ('0'..='3').contains(c));
    let ct = ct.ok_or_else(|| format!("CT answer {:?}", t[0]))?;
    let num = |a: &str, p: &str, max: u8| -> Result<u8, String> {
        a.strip_prefix(p)
            .and_then(|r| r.strip_suffix(';'))
            .filter(|r| r.len() == 3)
            .and_then(|r| r.parse::<u8>().ok())
            .filter(|&n| n <= max)
            .ok_or_else(|| format!("{p} answer {a:?}"))
    };
    Ok(ToneValue { ct, ctcss_idx: num(&t[1], "CN00", 49)?, dcs_idx: num(&t[2], "CN01", 103)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn tiny() -> Ft891Image {
        let mut img = Ft891Image::default();
        for s in 0..CHANNEL_COUNT {
            img.memories.insert(s, None);
        }
        img.memories.insert(28, Some("MT016029620000+0000004220021K2QH 10M    ;".into()));
        img.tones.insert(28, ["CT02;".into(), "CN00023;".into(), "CN01000;".into()]);
        img.menus.insert("0904".into(), "EX09040100;".into());
        img.menus.insert("0905".into(), "EX09051000;".into());
        img
    }

    #[test]
    fn a_backup_round_trips_through_its_own_text() {
        let img = tiny();
        let back = Ft891Image::parse(&img.to_bytes()).unwrap();
        assert_eq!(back, img);
        assert_eq!(back.to_bytes(), img.to_bytes());
        let m = back.memory(28).unwrap().unwrap();
        assert_eq!(m.tone, ToneValue { ct: '2', ctcss_idx: 23, dcs_idx: 0 });
        assert_eq!(back.band_offset_mhz(29_620_000), Some(0.1));
        assert_eq!(back.band_offset_mhz(53_090_000), Some(1.0));
        assert_eq!(back.band_offset_mhz(14_000_000), None);
    }

    #[test]
    fn another_radios_file_is_refused_before_anything_is_sent() {
        assert!(Ft891Image::parse(&[0xFF, 0x00, 0x12]).unwrap_err().contains("not an FT-891"));
        assert!(Ft891Image::parse(b"FT857 image\n").unwrap_err().contains("first line"));
        let mut t = tiny().to_text();
        t = t.replace("ID0650;", "ID0670;");
        assert!(Ft891Image::parse(t.as_bytes()).unwrap_err().contains("ID0670"));
        let short: String = tiny()
            .to_text()
            .lines()
            .filter(|l| !l.starts_with("MT099"))
            .map(|l| format!("{l}\n"))
            .collect();
        assert!(Ft891Image::parse(short.as_bytes()).unwrap_err().contains("incomplete"));
    }
}
