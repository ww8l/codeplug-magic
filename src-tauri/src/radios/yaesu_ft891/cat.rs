//! The FT-891's CAT link: ASCII `CMD params;` over the radio's own USB port.
//!
//! Measured on Tim's radio (FINDINGS.md): the CP2105's **Enhanced** COM port is
//! CAT; the Standard one carries the PTT/keying lines and is never opened. 8N1,
//! no flow control, RTS and DTR held LOW (some of the radio's PTT SELECT menus
//! map RTS/DTR to transmit). The rate is the radio's menu 05-06 CAT RATE — this
//! one was set to 9600, not the 4800 default — so it is probed, and only an
//! `ID0650;` answer counts: a wrong rate gives framing garbage, never `?;`.

use std::time::{Duration, Instant};

use serialport::SerialPort;

use super::image::ID_ANSWER;

/// Menu 05-06's four rates, in the order they are tried.
pub(crate) const RATES: [u32; 4] = [4800, 9600, 19200, 38400];
const ANSWER_PATIENCE: Duration = Duration::from_millis(800);

pub(crate) fn open_at(port: &str, baud: u32) -> Result<Box<dyn SerialPort>, String> {
    let mut p = serialport::new(port, baud)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(Duration::from_millis(50))
        .open()
        .map_err(|e| format!("could not open {port}: {e}"))?;
    let _ = p.write_request_to_send(false);
    let _ = p.write_data_terminal_ready(false);
    Ok(p)
}

/// Find the rate the radio is set to and return the open port at it.
pub(crate) fn open(port: &str) -> Result<(Box<dyn SerialPort>, u32), String> {
    // The radio's other COM port is its PTT/keying line; opening it can key
    // the transmitter on a radio whose PTT SELECT is RTS/DTR. Refuse unopened.
    if let Some(why) = crate::radios::usb_ports::refuse_ptt_port(port) {
        return Err(why);
    }
    for baud in RATES {
        let mut p = open_at(port, baud)?;
        // The first command after an open can be eaten (measured); ask twice.
        for _ in 0..2 {
            if query(&mut *p, "ID;").ok().as_deref() == Some(ID_ANSWER) {
                return Ok((p, baud));
            }
        }
    }
    Err("The FT-891 did not answer over CAT at 4800, 9600, 19200 or 38400. Check the radio is \
         on, that the USB cable is in the radio's rear USB jack, and that the port picked is the \
         \"Enhanced COM Port\" (the \"Standard\" one is the PTT line)."
        .to_string())
}

fn read_answer(p: &mut dyn SerialPort) -> Result<String, String> {
    let deadline = Instant::now() + ANSWER_PATIENCE;
    let mut got = Vec::new();
    let mut byte = [0u8; 1];
    while Instant::now() < deadline {
        match p.read(&mut byte) {
            Ok(1) => {
                got.push(byte[0]);
                if byte[0] == b';' {
                    return String::from_utf8(got)
                        .map_err(|_| "the radio answered with non-text bytes".to_string());
                }
            }
            Ok(_) => std::thread::sleep(Duration::from_millis(2)),
            Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
            Err(e) => return Err(format!("serial read failed: {e}")),
        }
    }
    Err(if got.is_empty() {
        "the radio did not answer".to_string()
    } else {
        format!("the radio's answer stopped short: {:?}", String::from_utf8_lossy(&got))
    })
}

/// Send a READ command and return the radio's answer, `?;` included.
pub(crate) fn query(p: &mut dyn SerialPort, cmd: &str) -> Result<String, String> {
    let _ = p.clear(serialport::ClearBuffer::Input);
    p.write_all(cmd.as_bytes()).map_err(|e| format!("serial write failed: {e}"))?;
    read_answer(p)
}

/// Send a SET command. A set has no answer when it is accepted and `?;` when it
/// is refused, so an `ID;` follows it: the reply is then `ID0650;` alone for an
/// accepted set, or `?;ID0650;` for a refused one — never a silent timeout.
pub(crate) fn set(p: &mut dyn SerialPort, cmd: &str) -> Result<(), String> {
    let _ = p.clear(serialport::ClearBuffer::Input);
    p.write_all(cmd.as_bytes()).map_err(|e| format!("serial write failed: {e}"))?;
    p.write_all(b"ID;").map_err(|e| format!("serial write failed: {e}"))?;
    let first = read_answer(p)?;
    if first == ID_ANSWER {
        return Ok(());
    }
    if first == "?;" {
        let _ = read_answer(p);
        return Err(format!("the radio refused {cmd}"));
    }
    Err(format!("unexpected answer {first:?} to {cmd}"))
}

#[cfg(test)]
pub(crate) mod fake {
    //! A CAT radio for tests, modelled on what the ladder MEASURED on Tim's
    //! FT-891 (FINDINGS.md, 2026-11-28): an `MT` write selects the slot and
    //! wipes its tone; `CN`/`CT` change only the selected memory's LIVE state,
    //! committed when the radio leaves the channel; `MT` reads echo the selected
    //! channel and report P8 from the COMMITTED tone; an `MT` with P8 = 3 is
    //! refused. It still replays this module's belief about the wire format, so
    //! (2026-12-24: the five memory options behave as the tone does.) So
    //! it proves the sequencing of a session, never the format (see `fake_port.rs`).

    use std::collections::BTreeMap;

    use crate::radios::fake_port::FakeRadio;

    pub(crate) type Tone = [String; 3];
    pub(crate) type Opts = [String; 5];

    /// What an MT write leaves (USB shown; AM's AGC resets to SLOW).
    fn reset(mode: &str) -> Opts {
        let fm = matches!(mode, "4" | "B");
        let agc = match mode {
            "4" | "B" => "1",
            "5" | "D" => "3",
            "3" | "7" => "4",
            _ => "6",
        };
        let narrow = if matches!(mode, "B" | "D") { "1" } else { "0" };
        [
            format!("NA0{narrow};"),
            if fm { "?;".into() } else { "NB00;".into() },
            "PA01;".into(),
            "RA00;".into(),
            format!("GT0{agc};"),
        ]
    }

    fn no_tone() -> Tone {
        ["CT00;".into(), "CN00000;".into(), "CN01000;".into()]
    }

    pub(crate) struct FakeFt891 {
        /// Read answers by command, e.g. `"MT001;"` → `"MT016…;"`, `"EX0101;"`.
        pub answers: BTreeMap<String, String>,
        /// Committed tone per programmed channel ("029" → CT/CN00/CN01 answers).
        pub tones: BTreeMap<String, Tone>,
        pub live: Tone,
        /// Committed / live options (`options::READS` answers), as the tone.
        pub options: BTreeMap<String, Opts>,
        pub live_options: Opts,
        pub selected: String,
        /// Every command received, in order.
        pub log: Vec<String>,
        /// Commands to refuse with `?;` (prefix match).
        pub refuse: Vec<String>,
    }

    impl FakeFt891 {
        pub(crate) fn new(answers: BTreeMap<String, String>) -> Self {
            Self {
                answers,
                tones: BTreeMap::new(),
                live: no_tone(),
                options: BTreeMap::new(),
                live_options: reset("2"),
                selected: "016".into(),
                log: Vec::new(),
                refuse: Vec::new(),
            }
        }

        pub(crate) fn tone(&self, ch: &str) -> Tone {
            self.tones.get(ch).cloned().unwrap_or_else(no_tone)
        }

        fn mode(&self, ch: &str) -> String {
            self.answers.get(&format!("MT{ch};")).filter(|a| a.len() == 41).map_or("2".into(), |a| a[21..22].into())
        }

        pub(crate) fn option(&self, ch: &str) -> Opts {
            self.options.get(ch).cloned().unwrap_or_else(|| reset(&self.mode(ch)))
        }

        fn programmed(&self, ch: &str) -> bool {
            self.answers.get(&format!("MT{ch};")).is_some_and(|a| a != "?;")
        }

        /// Select `ch`, committing the live tone of the channel being left.
        fn select(&mut self, ch: &str) {
            if ch != self.selected {
                let left = self.selected.clone();
                if self.programmed(&left) {
                    self.tones.insert(left.clone(), self.live.clone());
                    self.options.insert(left, self.live_options.clone());
                }
                self.selected = ch.to_string();
                self.live = self.tone(ch);
                self.live_options = self.option(ch);
            }
        }
    }

    impl FakeRadio for FakeFt891 {
        fn step(&mut self, req: &[u8], out: &mut Vec<u8>) -> usize {
            let Some(end) = req.iter().position(|&b| b == b';') else { return 0 };
            let cmd = String::from_utf8(req[..=end].to_vec()).expect("ascii command");
            self.log.push(cmd.clone());
            let body = cmd[2..cmd.len() - 1].to_string();
            let refused = self.refuse.iter().any(|r| cmd.starts_with(r.as_str()))
                || (cmd.starts_with("MT") && cmd.len() == 41 && &cmd[23..24] == "3");
            if refused {
                out.extend_from_slice(b"?;");
                return end + 1;
            }
            match &cmd[..2] {
                "ID" => out.extend_from_slice(b"ID0650;"),
                "MC" if !body.is_empty() => {
                    if self.programmed(&body) {
                        self.select(&body);
                    } else {
                        out.extend_from_slice(b"?;");
                    }
                }
                "MT" if body.len() == 3 => match self.answers.get(&cmd).cloned() {
                    Some(a) if a.len() == 41 => {
                        // Echo the SELECTED channel; P7 = 1 (memory); P8 = committed CT.
                        let ct = self.tone(&body)[0][3..4].to_string();
                        let mut a = format!("MT{}{}", self.selected, &a[5..]);
                        a.replace_range(22..24, &format!("1{ct}"));
                        out.extend_from_slice(a.as_bytes());
                    }
                    _ => out.extend_from_slice(b"?;"),
                },
                "MT" => {
                    let ch = body[..3].to_string();
                    self.answers.insert(format!("MT{ch};"), cmd.clone());
                    // The write selects the slot and wipes its tone.
                    self.select(&ch);
                    self.tones.insert(ch.clone(), no_tone());
                    self.live = no_tone();
                    self.live_options = reset(&self.mode(&ch));
                    self.options.insert(ch, self.live_options.clone());
                }
                "CT" if body.len() == 1 => out.extend_from_slice(self.live[0].as_bytes()),
                "CN" if body == "00" => out.extend_from_slice(self.live[1].as_bytes()),
                "CN" if body == "01" => out.extend_from_slice(self.live[2].as_bytes()),
                "CT" => self.live[0] = cmd.clone(),
                "CN" if body.starts_with("00") => self.live[1] = cmd.clone(),
                "CN" => self.live[2] = cmd.clone(),
                "NA" | "NB" | "PA" | "RA" | "GT" => {
                    let i = ["NA", "NB", "PA", "RA", "GT"].iter().position(|c| *c == &cmd[..2]).unwrap();
                    let fm = matches!(self.mode(&self.selected).as_str(), "4" | "B");
                    if body.len() == 1 {
                        out.extend_from_slice(self.live_options[i].as_bytes());
                    } else if fm && i == 1 {
                        out.extend_from_slice(b"?;");
                    } else if !(fm && i == 4) {
                        self.live_options[i] = cmd.replace("GT04", "GT06");
                    }
                }
                _ => {
                    let a = self.answers.get(&cmd).cloned().unwrap_or_else(|| "?;".into());
                    out.extend_from_slice(a.as_bytes());
                }
            }
            end + 1
        }
    }
}
