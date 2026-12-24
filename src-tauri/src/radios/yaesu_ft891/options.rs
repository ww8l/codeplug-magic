//! What an FT-891 memory holds besides the channel itself: narrow, noise
//! blanker, IPO, attenuator, AGC, the tag-or-frequency display and the radio's
//! own mode variants.
//!
//! Measured on Tim's radio, 2026-12-24 (`scratchpad/yaesu_ft891/memopts/`), by
//! giving memory 099 unusual values, leaving to a memory of the same mode and
//! band, and coming back:
//! - **kept per memory:** `NA0` narrow, `NB0` noise blanker, `PA0` IPO/AMP,
//!   `RA0` attenuator, `GT0` AGC — in LSB, USB, CW, RTTY, DATA and AM alike;
//! - **NOT kept:** width, shift, contour, APF, notch, DNF and DNR are dropped on
//!   leaving; NB level, APF frequency and RF power are shared by every memory.
//!   `AM` (VFO-A to memory) stores no more than this. They are not offered;
//! - like a tone, they are the selected memory's LIVE state, committed when the
//!   radio leaves it, and every `MT` write RESETS them — so a rename loses them
//!   unless they are sent again (see `session::write_memories`);
//! - in AM and FM, narrow IS the mode (`MT` P6 = D / B), FM refuses `NB0`, and
//!   FM's AGC is always FAST whatever is sent;
//! - AGC is SET as 4 (AUTO) but reads back 4, 5 or 6 (AUTO-FAST/-MID/-SLOW).
//!   What a reset memory gets differs by mode (AM: SLOW, not AUTO), so an option
//!   nobody chose is left out of the write rather than sent as a guessed default.

use std::collections::BTreeMap;

use super::memory::Ft891Memory;
use crate::radios::driver::{MemoryOption, MemoryOptionChoice};

/// One channel's choices, option key → value, as the codeplug stores them.
pub(crate) type Choices = BTreeMap<String, String>;

/// The five live options, as the character their CAT command takes. `None` =
/// not known / not asked for / carried by the mode: never sent, never compared.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct MemOptions {
    pub narrow: Option<char>,
    pub nb: Option<char>,
    /// `PA0`: 0 IPO (preamp off), 1 AMP.
    pub preamp: Option<char>,
    pub att: Option<char>,
    /// `GT0` as SET: 0 off, 1 fast, 2 mid, 3 slow, 4 auto.
    pub agc: Option<char>,
}

/// The commands that read them, in the order a backup's `MO` line holds them.
pub(crate) const READS: [&str; 5] = ["NA0", "NB0", "PA0", "RA0", "GT0"];

fn is_fm(mode: char) -> bool {
    matches!(mode, '4' | 'B')
}

fn is_am(mode: char) -> bool {
    matches!(mode, '5' | 'D')
}

impl MemOptions {
    /// Drop what `mode` does not have as an option of its own.
    pub(crate) fn for_mode(mut self, mode: char) -> Self {
        if is_fm(mode) || is_am(mode) {
            self.narrow = None;
        }
        if is_fm(mode) {
            self.nb = None;
            self.agc = None;
        }
        self
    }

    fn values(&self) -> [Option<char>; 5] {
        [self.narrow, self.nb, self.preamp, self.att, self.agc]
    }

    /// Fill what is not known here from `other`.
    pub(crate) fn or(self, other: Self) -> Self {
        Self {
            narrow: self.narrow.or(other.narrow),
            nb: self.nb.or(other.nb),
            preamp: self.preamp.or(other.preamp),
            att: self.att.or(other.att),
            agc: self.agc.or(other.agc),
        }
    }

    /// Whether an option both sides know differs.
    pub(crate) fn differs(&self, other: &Self) -> bool {
        self.values().iter().zip(other.values()).any(|(a, b)| a.is_some() && b.is_some() && *a != b)
    }

    /// The SET commands for the options that are known.
    pub(crate) fn sets(&self) -> Vec<String> {
        READS.iter().zip(self.values()).filter_map(|(cmd, v)| v.map(|v| format!("{cmd}{v};"))).collect()
    }

    /// As the radio would answer the five reads; `?;` for one that is not known.
    pub(crate) fn answers(&self) -> [String; 5] {
        let v = self.values();
        std::array::from_fn(|i| v[i].map_or("?;".to_string(), |v| format!("{}{v};", READS[i])))
    }

    /// The five answers as options. `?;` (noise blanker in FM) is "not known".
    pub(crate) fn parse(answers: &[String; 5]) -> Result<Self, String> {
        let mut v = [None; 5];
        for (i, a) in answers.iter().enumerate() {
            if a == "?;" {
                continue;
            }
            let c = a
                .strip_prefix(READS[i])
                .and_then(|r| r.strip_suffix(';'))
                .filter(|r| r.len() == 1)
                .and_then(|r| r.chars().next())
                .filter(|c| if i == 4 { ('0'..='6').contains(c) } else { matches!(c, '0' | '1') })
                .ok_or_else(|| format!("{} answer {a:?}", READS[i]))?;
            // AUTO-FAST/-MID/-SLOW are all the one AUTO setting.
            v[i] = Some(if i == 4 && matches!(c, '5' | '6') { '4' } else { c });
        }
        Ok(Self { narrow: v[0], nb: v[1], preamp: v[2], att: v[3], agc: v[4] })
    }
}

const fn choice(value: &'static str, label: &'static str) -> MemoryOptionChoice {
    MemoryOptionChoice { value, label, modes: &[] }
}

const fn choice_in(value: &'static str, label: &'static str, modes: &'static [&'static str]) -> MemoryOptionChoice {
    MemoryOptionChoice { value, label, modes }
}

const OFF_ON: &[MemoryOptionChoice] = &[choice("off", "Off"), choice("on", "On")];

/// What the codeplug page offers for each channel. `modes` are the channel
/// library's names; FM's narrow is the channel's own FM / NFM mode.
pub(crate) const OPTIONS: &[MemoryOption] = &[
    MemoryOption {
        key: "display",
        label: "Display",
        modes: &[],
        choices: &[choice("name", "Name"), choice("frequency", "Frequency")],
    },
    MemoryOption {
        key: "variant",
        label: "Mode type",
        modes: &["LSB", "USB", "CW"],
        choices: &[
            choice_in("voice", "SSB", &["LSB", "USB"]),
            choice_in("data", "DATA", &["LSB", "USB"]),
            choice_in("rtty", "RTTY", &["LSB", "USB"]),
            choice_in("cw", "CW", &["CW"]),
            choice_in("cw_r", "CW-R", &["CW"]),
        ],
    },
    MemoryOption { key: "narrow", label: "Narrow", modes: &["LSB", "USB", "CW", "AM"], choices: OFF_ON },
    MemoryOption { key: "nb", label: "Noise blanker", modes: &["LSB", "USB", "CW", "AM"], choices: OFF_ON },
    MemoryOption {
        key: "preamp",
        label: "Preamp",
        modes: &[],
        choices: &[choice("amp", "AMP"), choice("ipo", "IPO")],
    },
    MemoryOption { key: "att", label: "Attenuator", modes: &[], choices: OFF_ON },
    MemoryOption {
        key: "agc",
        label: "AGC",
        modes: &["LSB", "USB", "CW", "AM"],
        choices: &[
            choice("auto", "Auto"),
            choice("fast", "Fast"),
            choice("mid", "Mid"),
            choice("slow", "Slow"),
            choice("off", "Off"),
        ],
    },
];

/// Put the codeplug's choices for a channel on its encoded memory. A choice the
/// channel's mode does not have (its mode was changed since) is passed over; a
/// value this driver does not know is an error, not a guess.
pub(crate) fn apply(m: &mut Ft891Memory, choices: &Choices) -> Result<(), String> {
    for (key, value) in choices {
        let bad = || format!("memory option {key} = {value:?} is not one this radio has");
        let on_off = || match value.as_str() {
            "on" => Ok(Some('1')),
            "off" => Ok(Some('0')),
            _ => Err(bad()),
        };
        match key.as_str() {
            // A memory with no name has only its frequency to show.
            "display" => match value.as_str() {
                "name" => m.tag_on = !m.tag.trim().is_empty(),
                "frequency" => m.tag_on = false,
                _ => return Err(bad()),
            },
            "variant" => {
                if !matches!(value.as_str(), "voice" | "data" | "rtty" | "cw" | "cw_r") {
                    return Err(bad());
                }
                m.mode = match (value.as_str(), m.mode) {
                    ("voice", '1' | '6' | '8') => '1',
                    ("rtty", '1' | '6' | '8') => '6',
                    ("data", '1' | '6' | '8') => '8',
                    ("voice", '2' | '9' | 'C') => '2',
                    ("rtty", '2' | '9' | 'C') => '9',
                    ("data", '2' | '9' | 'C') => 'C',
                    ("cw", '3' | '7') => '3',
                    ("cw_r", '3' | '7') => '7',
                    (_, mode) => mode,
                };
            }
            "narrow" => {
                m.opts.narrow = on_off()?;
                if is_am(m.mode) {
                    m.mode = if value == "on" { 'D' } else { '5' };
                }
            }
            "nb" => m.opts.nb = on_off()?,
            "att" => m.opts.att = on_off()?,
            "preamp" => {
                m.opts.preamp = Some(match value.as_str() {
                    "ipo" => '0',
                    "amp" => '1',
                    _ => return Err(bad()),
                })
            }
            "agc" => {
                m.opts.agc = Some(match value.as_str() {
                    "off" => '0',
                    "fast" => '1',
                    "mid" => '2',
                    "slow" => '3',
                    "auto" => '4',
                    _ => return Err(bad()),
                })
            }
            _ => return Err(format!("this radio has no memory option called {key:?}")),
        }
    }
    m.opts = m.opts.for_mode(m.mode);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::radios::yaesu_ft891::memory::parse_mt;

    fn mem(mode: char) -> Ft891Memory {
        parse_mt(&format!("MT016014200000+000000{mode}10000120M TEST    ;")).unwrap()
    }

    fn with(mode: char, c: &[(&str, &str)]) -> Result<Ft891Memory, String> {
        let mut m = mem(mode);
        apply(&mut m, &c.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())?;
        Ok(m)
    }

    #[test]
    fn every_offered_choice_is_one_the_encoder_takes() {
        for o in OPTIONS {
            for c in o.choices {
                for mode in ['1', '2', '3', '4', '5', 'B'] {
                    with(mode, &[(o.key, c.value)]).unwrap_or_else(|e| panic!("{e}"));
                }
            }
        }
        assert!(with('2', &[("agc", "wild")]).is_err());
        assert!(with('2', &[("width", "on")]).is_err());
    }

    #[test]
    fn choices_become_the_commands_the_radio_was_measured_to_keep() {
        let m = with('2', &[("narrow", "on"), ("nb", "on"), ("preamp", "ipo"), ("att", "on"), ("agc", "mid")]).unwrap();
        assert_eq!(m.opts.sets(), ["NA01;", "NB01;", "PA00;", "RA01;", "GT02;"]);
        // Only what was chosen goes out.
        assert_eq!(with('2', &[("att", "on")]).unwrap().opts.sets(), ["RA01;"]);
        assert!(with('2', &[("display", "frequency")]).unwrap().opts.sets().is_empty());
    }

    #[test]
    fn narrow_is_the_mode_in_am_and_not_an_option_in_fm() {
        let am = with('5', &[("narrow", "on"), ("nb", "on")]).unwrap();
        assert_eq!((am.mode, am.opts.sets()), ('D', vec!["NB01;".to_string()]));
        assert_eq!(with('D', &[("narrow", "off")]).unwrap().mode, '5');
        let fm = with('4', &[("narrow", "on"), ("nb", "on"), ("agc", "slow"), ("att", "on")]).unwrap();
        assert_eq!((fm.mode, fm.opts.sets()), ('4', vec!["RA01;".to_string()]));
    }

    #[test]
    fn a_variant_stays_on_its_sideband_and_passes_over_other_modes() {
        assert_eq!(with('2', &[("variant", "data")]).unwrap().mode, 'C');
        assert_eq!(with('1', &[("variant", "rtty")]).unwrap().mode, '6');
        assert_eq!(with('C', &[("variant", "voice")]).unwrap().mode, '2');
        assert_eq!(with('3', &[("variant", "cw_r")]).unwrap().mode, '7');
        assert_eq!(with('3', &[("variant", "data")]).unwrap().mode, '3');
    }

    #[test]
    fn a_nameless_memory_shows_its_frequency() {
        let mut m = mem('2');
        m.tag = " ".repeat(12);
        apply(&mut m, &Choices::from([("display".into(), "name".into())])).unwrap();
        assert!(!m.tag_on);
    }

    #[test]
    fn auto_agc_reads_back_as_the_auto_it_was_set_to() {
        let a = |g: &str| ["NA00;".into(), "?;".into(), "PA01;".into(), "RA00;".into(), format!("GT0{g};")];
        for g in ["4", "5", "6"] {
            assert_eq!(MemOptions::parse(&a(g)).unwrap().agc, Some('4'));
        }
        let o = MemOptions::parse(&a("3")).unwrap();
        assert_eq!((o.agc, o.nb), (Some('3'), None));
        assert_eq!(MemOptions::parse(&o.answers()).unwrap(), o);
        assert!(MemOptions::parse(&a("9")).is_err());
    }
}
