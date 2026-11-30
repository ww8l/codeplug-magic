//! UV-K5 (stock 2.01.x) settings field table — GENERATED, do not edit.
//!
//! Source: `docs/radios/quansheng-uvk5-settings.md`, via
//! `scripts/quansheng_uvk5/gen_settings.py`. The
//! profile schema `src/uvk5_settings_schema.json` comes from the same list, and
//! `settings.rs` asserts the two describe the same fields.
//!
//! Every address is agreed by two independent sources (CHIRP's map and the
//! firmware's own EEPROM decoder) and consistent with the default vector stock
//! 2.01.32 wrote. 30 were then read back off Tim's radio's own screen (ladder 5,
//! 2026-11-29); the settings doc grades each row and lists the 38 that are
//! two-source only.
//! 68 field(s).

use super::settings::{Charset, Kind, SF};

pub(crate) static FIELDS: [SF; 68] = [
    SF { key: "squelch", label: "Squelch", menu: "1 SQL", addr: 0x0E71, kind: Kind::Int { lo: 0, hi: 9, minus1: false } },
    SF { key: "tot", label: "TX Timeout", menu: "TOT", addr: 0x0E72, kind: Kind::Enum(&["OFF", "1 min", "2 min", "3 min", "4 min", "5 min", "6 min", "7 min", "8 min", "9 min", "10 min"]) },
    SF { key: "vox", label: "VOX", menu: "VOX", addr: 0x0E75, kind: Kind::Vox },
    SF { key: "mic-gain", label: "Mic Gain", menu: "MIC", addr: 0x0E77, kind: Kind::Int { lo: 0, hi: 4, minus1: false } },
    SF { key: "cross-band", label: "Cross-Band TX", menu: "WX", addr: 0x0E7A, kind: Kind::Enum(&["OFF", "CHAN A", "CHAN B"]) },
    SF { key: "dual-watch", label: "Dual Watch", menu: "TDR", addr: 0x0E7C, kind: Kind::Enum(&["OFF", "CHAN A", "CHAN B"]) },
    SF { key: "ste", label: "Squelch Tail Elimination", menu: "STE", addr: 0x0E7E, kind: Kind::Bool },
    SF { key: "rp-ste", label: "Repeater Tail Elimination", menu: "RP-STE", addr: 0x0EAA, kind: Kind::Enum(&["OFF", "100 ms", "200 ms", "300 ms", "400 ms", "500 ms", "600 ms", "700 ms", "800 ms", "900 ms", "1000 ms"]) },
    SF { key: "battery-save", label: "Battery Save", menu: "SAVE", addr: 0x0E7B, kind: Kind::Enum(&["OFF", "1:1", "1:2", "1:3", "1:4"]) },
    SF { key: "alarm-mode", label: "Alarm Mode", menu: "AL-MOD", addr: 0x0EA8, kind: Kind::Enum(&["SITE", "TONE"]) },
    SF { key: "channel-display", label: "Channel Display", menu: "MDF", addr: 0x0E79, kind: Kind::Enum(&["FREQ", "CHAN", "NAME"]) },
    SF { key: "backlight", label: "Backlight", menu: "ABR", addr: 0x0E7D, kind: Kind::Enum(&["OFF", "1", "2", "3", "4", "5"]) },
    SF { key: "power-on-display", label: "Power-On Display", menu: "PONMSG", addr: 0x0E97, kind: Kind::Enum(&["FULL", "MSG", "VOL"]) },
    SF { key: "power-on-message-1", label: "Power-On Message 1", menu: "—", addr: 0x0EB0, kind: Kind::Text { len: 16, max: 12, charset: Charset::Ascii } },
    SF { key: "power-on-message-2", label: "Power-On Message 2", menu: "—", addr: 0x0EC0, kind: Kind::Text { len: 16, max: 12, charset: Charset::Ascii } },
    SF { key: "beep", label: "Key Beep", menu: "BEEP", addr: 0x0E90, kind: Kind::Bool },
    SF { key: "voice", label: "Voice Prompt", menu: "VOICE", addr: 0x0EA0, kind: Kind::Enum(&["OFF", "Chinese", "English"]) },
    SF { key: "roger", label: "Roger Beep", menu: "ROGER", addr: 0x0EA9, kind: Kind::Enum(&["OFF", "ROGER", "MDC"]) },
    SF { key: "one-key-call", label: "One-Key Call Memory", menu: "1-CALL", addr: 0x0E70, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "vfo-mode-allowed", label: "VFO Mode Allowed", menu: "—", addr: 0x0E7F, kind: Kind::Bool },
    SF { key: "scan-resume", label: "Scan Resume", menu: "SC-REV", addr: 0x0E95, kind: Kind::Enum(&["TO", "CO", "SE"]) },
    SF { key: "noaa-auto-scan", label: "NOAA Auto Scan", menu: "NOAA_S", addr: 0x0E73, kind: Kind::Bool },
    SF { key: "scan-list", label: "Default Scan List", menu: "S-LIST", addr: 0x0F18, kind: Kind::Enum(&["LIST1", "LIST2"]) },
    SF { key: "scan-list-1-priority", label: "List 1 Priority Scan", menu: "SLIST1", addr: 0x0F19, kind: Kind::Bool },
    SF { key: "scan-list-1-priority-1", label: "List 1 Priority Memory 1", menu: "—", addr: 0x0F1A, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "scan-list-1-priority-2", label: "List 1 Priority Memory 2", menu: "—", addr: 0x0F1B, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "scan-list-2-priority", label: "List 2 Priority Scan", menu: "SLIST2", addr: 0x0F1C, kind: Kind::Bool },
    SF { key: "scan-list-2-priority-1", label: "List 2 Priority Memory 1", menu: "—", addr: 0x0F1D, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "scan-list-2-priority-2", label: "List 2 Priority Memory 2", menu: "—", addr: 0x0F1E, kind: Kind::Int { lo: 1, hi: 200, minus1: true } },
    SF { key: "auto-keypad-lock", label: "Auto Keypad Lock", menu: "AUTOLK", addr: 0x0E96, kind: Kind::Bool },
    SF { key: "side-key-1-short", label: "Side Key 1 Short Press", menu: "—", addr: 0x0E91, kind: Kind::Enum(&["None", "Flashlight", "Power select", "Monitor", "Scan", "VOX", "Alarm", "FM radio", "1750 Hz tone"]) },
    SF { key: "side-key-1-long", label: "Side Key 1 Long Press", menu: "—", addr: 0x0E92, kind: Kind::Enum(&["None", "Flashlight", "Power select", "Monitor", "Scan", "VOX", "Alarm", "FM radio", "1750 Hz tone"]) },
    SF { key: "side-key-2-short", label: "Side Key 2 Short Press", menu: "—", addr: 0x0E93, kind: Kind::Enum(&["None", "Flashlight", "Power select", "Monitor", "Scan", "VOX", "Alarm", "FM radio", "1750 Hz tone"]) },
    SF { key: "side-key-2-long", label: "Side Key 2 Long Press", menu: "—", addr: 0x0E94, kind: Kind::Enum(&["None", "Flashlight", "Power select", "Monitor", "Scan", "VOX", "Alarm", "FM radio", "1750 Hz tone"]) },
    SF { key: "dtmf-side-tone", label: "DTMF Side Tone", menu: "D-ST", addr: 0x0ED0, kind: Kind::Bool },
    SF { key: "dtmf-separator", label: "DTMF Separator Code", menu: "—", addr: 0x0ED1, kind: Kind::Char(&["A", "B", "C", "D", "*", "#"]) },
    SF { key: "dtmf-group-code", label: "DTMF Group Call Code", menu: "—", addr: 0x0ED2, kind: Kind::Char(&["A", "B", "C", "D", "*", "#"]) },
    SF { key: "dtmf-decode-response", label: "DTMF Decode Response", menu: "D-RSP", addr: 0x0ED3, kind: Kind::Enum(&["NULL", "RING", "REPLY", "BOTH"]) },
    SF { key: "dtmf-auto-reset", label: "DTMF Auto Reset (s)", menu: "D-HOLD", addr: 0x0ED4, kind: Kind::Int { lo: 5, hi: 60, minus1: false } },
    SF { key: "dtmf-preload", label: "DTMF Preload (×10 ms)", menu: "D-PRE", addr: 0x0ED5, kind: Kind::Int { lo: 3, hi: 99, minus1: false } },
    SF { key: "dtmf-first-code-persist", label: "DTMF First Code Persist (×10 ms)", menu: "—", addr: 0x0ED6, kind: Kind::Int { lo: 0, hi: 100, minus1: false } },
    SF { key: "dtmf-hash-persist", label: "DTMF # Persist (×10 ms)", menu: "—", addr: 0x0ED7, kind: Kind::Int { lo: 0, hi: 100, minus1: false } },
    SF { key: "dtmf-code-persist", label: "DTMF Code Persist (×10 ms)", menu: "—", addr: 0x0ED8, kind: Kind::Int { lo: 0, hi: 100, minus1: false } },
    SF { key: "dtmf-code-interval", label: "DTMF Code Interval (×10 ms)", menu: "—", addr: 0x0ED9, kind: Kind::Int { lo: 0, hi: 100, minus1: false } },
    SF { key: "dtmf-permit-remote-kill", label: "Permit Remote Kill", menu: "—", addr: 0x0EDA, kind: Kind::Bool },
    SF { key: "dtmf-id", label: "DTMF ID (ANI)", menu: "ANI-ID", addr: 0x0EE0, kind: Kind::Text { len: 8, max: 3, charset: Charset::Dtmf } },
    SF { key: "dtmf-up-code", label: "DTMF Up Code", menu: "UPCODE", addr: 0x0EF8, kind: Kind::Text { len: 16, max: 15, charset: Charset::Dtmf } },
    SF { key: "dtmf-down-code", label: "DTMF Down Code", menu: "DWCODE", addr: 0x0F08, kind: Kind::Text { len: 16, max: 15, charset: Charset::Dtmf } },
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
