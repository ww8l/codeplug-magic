//! UV-K5 (egzumer v0.22) settings field table — GENERATED, do not edit.
//!
//! Source: `scripts/quansheng_uvk5_egzumer/gen_settings.py`, from egzumer's own
//! v0.22 source (`settings.c` decoder and encoder, `app/menu.c`, `ui/menu.c`)
//! cross-checked with CHIRP's `uvk5_egzumer.py`; see
//! `docs/radios/quansheng-uvk5-egzumer.md`. The profile schema
//! `src/uvk5_egzumer_settings_schema.json` comes from the same list, and the
//! driver's tests assert the two describe the same fields.
//!
//! The form follows the v0.22 release build: NOAA, voice, alarm and 1750 Hz
//! are compiled out of it, so their fields and key actions are not offered.
//!
//! 15 rows written to a K5 under v0.22 and read back off its screens
//! (ladder L5, 2026-11-30); the rest two-source on the same bytes.
//! 73 field(s).

use crate::radios::quansheng_uvk5::settings::{Charset, Kind, SF};

pub(crate) static FIELDS: [SF; 73] = [
    SF { key: "squelch", label: "Squelch", menu: "Sql", addr: 0x0E71, kind: Kind::Int { lo: 0, hi: 9, minus1: false } },
    SF { key: "tot", label: "TX Timeout", menu: "TxTOut", addr: 0x0E72, kind: Kind::Enum(&["30 sec", "1 min", "2 min", "3 min", "4 min", "5 min", "6 min", "7 min", "8 min", "9 min", "15 min"]) },
    SF { key: "vox", label: "VOX", menu: "VOX", addr: 0x0E75, kind: Kind::Vox },
    SF { key: "mic-gain", label: "Mic Gain", menu: "Mic", addr: 0x0E77, kind: Kind::Enum(&["+1.1dB", "+4.0dB", "+8.0dB", "+12.0dB", "+15.1dB"]) },
    SF { key: "rx-mode", label: "RX Mode", menu: "RxMode", addr: 0x0E7A, kind: Kind::RxMode { dual: 0x0E7C, tx_vfo: 0x0EAB } },
    SF { key: "ste", label: "Squelch Tail Elimination", menu: "STE", addr: 0x0E7E, kind: Kind::Bool },
    SF { key: "rp-ste", label: "Repeater Tail Elimination", menu: "RP STE", addr: 0x0EAA, kind: Kind::Enum(&["OFF", "100 ms", "200 ms", "300 ms", "400 ms", "500 ms", "600 ms", "700 ms", "800 ms", "900 ms", "1000 ms"]) },
    SF { key: "am-fix", label: "AM Fix", menu: "AM Fix", addr: 0x0F47, kind: Kind::BitBool { bit: 5 } },
    SF { key: "battery-save", label: "Battery Save", menu: "BatSav", addr: 0x0E7B, kind: Kind::Enum(&["OFF", "1:1", "1:2", "1:3", "1:4"]) },
    SF { key: "battery-type", label: "Battery Type", menu: "BatTyp", addr: 0x0EAC, kind: Kind::Enum(&["1600 mAh", "2200 mAh"]) },
    SF { key: "channel-display", label: "Channel Display", menu: "ChDisp", addr: 0x0E79, kind: Kind::Enum(&["FREQ", "CHANNEL NUMBER", "NAME", "NAME + FREQ"]) },
    SF { key: "backlight", label: "Backlight Time", menu: "BackLt", addr: 0x0E7D, kind: Kind::Enum(&["OFF", "5 sec", "10 sec", "20 sec", "1 min", "2 min", "4 min", "ON"]) },
    SF { key: "backlight-min", label: "Backlight Minimum", menu: "BLMin", addr: 0x0E78, kind: Kind::Nibble { high: true, lo: 0, hi: 9 } },
    SF { key: "backlight-max", label: "Backlight Maximum", menu: "BLMax", addr: 0x0E78, kind: Kind::Nibble { high: false, lo: 1, hi: 10 } },
    SF { key: "backlight-tx-rx", label: "Backlight On TX/RX", menu: "BltTRX", addr: 0x0F47, kind: Kind::BitEnum { shift: 6, width: 2, opts: &["OFF", "TX", "RX", "TX/RX"] } },
    SF { key: "battery-text", label: "Battery Text", menu: "BatTxt", addr: 0x0F47, kind: Kind::BitEnum { shift: 2, width: 2, opts: &["NONE", "VOLTAGE", "PERCENT"] } },
    SF { key: "mic-bar", label: "Mic Bar", menu: "MicBar", addr: 0x0F47, kind: Kind::BitBool { bit: 4 } },
    SF { key: "power-on-display", label: "Power-On Display", menu: "POnMsg", addr: 0x0E97, kind: Kind::Enum(&["FULL", "MESSAGE", "VOLTAGE", "NONE"]) },
    SF { key: "power-on-message-1", label: "Power-On Message 1", menu: "—", addr: 0x0EB0, kind: Kind::Text { len: 16, max: 12, charset: Charset::Ascii } },
    SF { key: "power-on-message-2", label: "Power-On Message 2", menu: "—", addr: 0x0EC0, kind: Kind::Text { len: 16, max: 12, charset: Charset::Ascii } },
    SF { key: "beep", label: "Key Beep", menu: "Beep", addr: 0x0E90, kind: Kind::BitBool { bit: 0 } },
    SF { key: "roger", label: "Roger Beep", menu: "Roger", addr: 0x0EA9, kind: Kind::Enum(&["OFF", "ROGER", "MDC"]) },
    SF { key: "one-key-call", label: "One-Key Call Memory", menu: "1 Call", addr: 0x0E70, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "vfo-mode-allowed", label: "VFO Mode Allowed", menu: "—", addr: 0x0E7F, kind: Kind::Bool },
    SF { key: "scan-resume", label: "Scan Resume", menu: "ScnRev", addr: 0x0E95, kind: Kind::Enum(&["TIMEOUT", "CARRIER", "STOP"]) },
    SF { key: "scan-list", label: "Default Scan List", menu: "SList", addr: 0x0F18, kind: Kind::Enum(&["LIST1", "LIST2", "ALL"]) },
    SF { key: "scan-list-1-priority", label: "List 1 Priority Scan", menu: "SList1", addr: 0x0F19, kind: Kind::Bool },
    SF { key: "scan-list-1-priority-1", label: "List 1 Priority Memory 1", menu: "—", addr: 0x0F1A, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "scan-list-1-priority-2", label: "List 1 Priority Memory 2", menu: "—", addr: 0x0F1B, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "scan-list-2-priority", label: "List 2 Priority Scan", menu: "SList2", addr: 0x0F1C, kind: Kind::Bool },
    SF { key: "scan-list-2-priority-1", label: "List 2 Priority Memory 1", menu: "—", addr: 0x0F1D, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "scan-list-2-priority-2", label: "List 2 Priority Memory 2", menu: "—", addr: 0x0F1E, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "auto-keypad-lock", label: "Auto Keypad Lock", menu: "KeyLck", addr: 0x0E96, kind: Kind::Bool },
    SF { key: "side-key-1-short", label: "Side Key 1 Short Press", menu: "F1Shrt", addr: 0x0E91, kind: Kind::Coded { shift: 0, width: 8, codes: &[(0, "None"), (1, "Flashlight"), (2, "Power select"), (3, "Monitor"), (4, "Scan"), (5, "VOX"), (7, "FM radio"), (9, "Lock keypad"), (10, "Switch VFO"), (11, "VFO/MR"), (12, "Switch demodulation")] } },
    SF { key: "side-key-1-long", label: "Side Key 1 Long Press", menu: "F1Long", addr: 0x0E92, kind: Kind::Coded { shift: 0, width: 8, codes: &[(0, "None"), (1, "Flashlight"), (2, "Power select"), (3, "Monitor"), (4, "Scan"), (5, "VOX"), (7, "FM radio"), (9, "Lock keypad"), (10, "Switch VFO"), (11, "VFO/MR"), (12, "Switch demodulation")] } },
    SF { key: "side-key-2-short", label: "Side Key 2 Short Press", menu: "F2Shrt", addr: 0x0E93, kind: Kind::Coded { shift: 0, width: 8, codes: &[(0, "None"), (1, "Flashlight"), (2, "Power select"), (3, "Monitor"), (4, "Scan"), (5, "VOX"), (7, "FM radio"), (9, "Lock keypad"), (10, "Switch VFO"), (11, "VFO/MR"), (12, "Switch demodulation")] } },
    SF { key: "side-key-2-long", label: "Side Key 2 Long Press", menu: "F2Long", addr: 0x0E94, kind: Kind::Coded { shift: 0, width: 8, codes: &[(0, "None"), (1, "Flashlight"), (2, "Power select"), (3, "Monitor"), (4, "Scan"), (5, "VOX"), (7, "FM radio"), (9, "Lock keypad"), (10, "Switch VFO"), (11, "VFO/MR"), (12, "Switch demodulation")] } },
    SF { key: "m-key-long", label: "M Key Long Press", menu: "M Long", addr: 0x0E90, kind: Kind::Coded { shift: 1, width: 7, codes: &[(0, "None"), (1, "Flashlight"), (2, "Power select"), (3, "Monitor"), (4, "Scan"), (5, "VOX"), (7, "FM radio"), (9, "Lock keypad"), (10, "Switch VFO"), (11, "VFO/MR"), (12, "Switch demodulation")] } },
    SF { key: "dtmf-side-tone", label: "DTMF Side Tone", menu: "D ST", addr: 0x0ED0, kind: Kind::Bool },
    SF { key: "dtmf-separator", label: "DTMF Separator Code", menu: "—", addr: 0x0ED1, kind: Kind::Char(&["A", "B", "C", "D", "*", "#"]) },
    SF { key: "dtmf-group-code", label: "DTMF Group Call Code", menu: "—", addr: 0x0ED2, kind: Kind::Char(&["A", "B", "C", "D", "*", "#"]) },
    SF { key: "dtmf-decode-response", label: "DTMF Decode Response", menu: "D Resp", addr: 0x0ED3, kind: Kind::Enum(&["DO NOTHING", "RING", "REPLY", "BOTH"]) },
    SF { key: "dtmf-auto-reset", label: "DTMF Auto Reset (s)", menu: "D Hold", addr: 0x0ED4, kind: Kind::Int { lo: 5, hi: 60, minus1: false } },
    SF { key: "dtmf-preload", label: "DTMF Preload (×10 ms)", menu: "D Prel", addr: 0x0ED5, kind: Kind::Int { lo: 3, hi: 99, minus1: false } },
    SF { key: "dtmf-first-code-persist", label: "DTMF First Code Persist (×10 ms)", menu: "—", addr: 0x0ED6, kind: Kind::Int { lo: 0, hi: 100, minus1: false } },
    SF { key: "dtmf-hash-persist", label: "DTMF # Persist (×10 ms)", menu: "—", addr: 0x0ED7, kind: Kind::Int { lo: 0, hi: 100, minus1: false } },
    SF { key: "dtmf-code-persist", label: "DTMF Code Persist (×10 ms)", menu: "—", addr: 0x0ED8, kind: Kind::Int { lo: 0, hi: 100, minus1: false } },
    SF { key: "dtmf-code-interval", label: "DTMF Code Interval (×10 ms)", menu: "—", addr: 0x0ED9, kind: Kind::Int { lo: 0, hi: 100, minus1: false } },
    SF { key: "dtmf-permit-remote-kill", label: "Permit Remote Kill", menu: "—", addr: 0x0EDA, kind: Kind::Bool },
    SF { key: "dtmf-live-decoder", label: "Live DTMF Decoder", menu: "D Live", addr: 0x0F47, kind: Kind::BitBool { bit: 1 } },
    SF { key: "dtmf-id", label: "DTMF ID (ANI)", menu: "ANI ID", addr: 0x0EE0, kind: Kind::Text { len: 8, max: 3, charset: Charset::Dtmf } },
    SF { key: "dtmf-up-code", label: "DTMF Up Code", menu: "UPCode", addr: 0x0EF8, kind: Kind::Text { len: 16, max: 15, charset: Charset::Dtmf } },
    SF { key: "dtmf-down-code", label: "DTMF Down Code", menu: "DWCode", addr: 0x0F08, kind: Kind::Text { len: 16, max: 15, charset: Charset::Dtmf } },
    SF { key: "fm-preset-1", label: "FM Preset 1 (MHz)", menu: "—", addr: 0x0E40, kind: Kind::FmPreset },
    SF { key: "fm-preset-2", label: "FM Preset 2 (MHz)", menu: "—", addr: 0x0E42, kind: Kind::FmPreset },
    SF { key: "fm-preset-3", label: "FM Preset 3 (MHz)", menu: "—", addr: 0x0E44, kind: Kind::FmPreset },
    SF { key: "fm-preset-4", label: "FM Preset 4 (MHz)", menu: "—", addr: 0x0E46, kind: Kind::FmPreset },
    SF { key: "fm-preset-5", label: "FM Preset 5 (MHz)", menu: "—", addr: 0x0E48, kind: Kind::FmPreset },
    SF { key: "fm-preset-6", label: "FM Preset 6 (MHz)", menu: "—", addr: 0x0E4A, kind: Kind::FmPreset },
    SF { key: "fm-preset-7", label: "FM Preset 7 (MHz)", menu: "—", addr: 0x0E4C, kind: Kind::FmPreset },
    SF { key: "fm-preset-8", label: "FM Preset 8 (MHz)", menu: "—", addr: 0x0E4E, kind: Kind::FmPreset },
    SF { key: "fm-preset-9", label: "FM Preset 9 (MHz)", menu: "—", addr: 0x0E50, kind: Kind::FmPreset },
    SF { key: "fm-preset-10", label: "FM Preset 10 (MHz)", menu: "—", addr: 0x0E52, kind: Kind::FmPreset },
    SF { key: "fm-preset-11", label: "FM Preset 11 (MHz)", menu: "—", addr: 0x0E54, kind: Kind::FmPreset },
    SF { key: "fm-preset-12", label: "FM Preset 12 (MHz)", menu: "—", addr: 0x0E56, kind: Kind::FmPreset },
    SF { key: "fm-preset-13", label: "FM Preset 13 (MHz)", menu: "—", addr: 0x0E58, kind: Kind::FmPreset },
    SF { key: "fm-preset-14", label: "FM Preset 14 (MHz)", menu: "—", addr: 0x0E5A, kind: Kind::FmPreset },
    SF { key: "fm-preset-15", label: "FM Preset 15 (MHz)", menu: "—", addr: 0x0E5C, kind: Kind::FmPreset },
    SF { key: "fm-preset-16", label: "FM Preset 16 (MHz)", menu: "—", addr: 0x0E5E, kind: Kind::FmPreset },
    SF { key: "fm-preset-17", label: "FM Preset 17 (MHz)", menu: "—", addr: 0x0E60, kind: Kind::FmPreset },
    SF { key: "fm-preset-18", label: "FM Preset 18 (MHz)", menu: "—", addr: 0x0E62, kind: Kind::FmPreset },
    SF { key: "fm-preset-19", label: "FM Preset 19 (MHz)", menu: "—", addr: 0x0E64, kind: Kind::FmPreset },
    SF { key: "fm-preset-20", label: "FM Preset 20 (MHz)", menu: "—", addr: 0x0E66, kind: Kind::FmPreset },
];
