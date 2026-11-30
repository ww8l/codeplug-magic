"""Generate the UV-K5 (egzumer) settings table (Rust) and profile schema (JSON) from ONE list.

Sources, per row (see docs/radios/quansheng-uvk5-egzumer.md):
  F = egzumer v0.22 firmware source, tag v0.22 (f85ed94): settings.c
      SETTINGS_InitEEPROM (decoder: address, valid range, fallback) and
      SETTINGS_SaveSettings (encoder), app/menu.c (menu -> field, ranges),
      ui/menu.c (menu names, option text, in stored order), settings.h (enums).
  C = CHIRP uvk5_egzumer.py (MEM_FORMAT + settings code).
Every row is F+C unless marked otherwise. 15 rows were written to Tim's K5
under v0.22 and read back off its screens (ladder L5, 2026-11-30); the rest are
two-source, on bytes and encodings those 15 proved.

Writes:
  src-tauri/src/radios/quansheng_uvk5_egzumer/uvk5_egzumer_settings_table.rs
  src-tauri/src/uvk5_egzumer_settings_schema.json
Run from anywhere: python3 -I scripts/quansheng_uvk5_egzumer/gen_settings.py
"""
import json, os

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'src-tauri', 'src')

# The form follows the v0.22 RELEASE build (egzumer_v0.22.packed.bin, Makefile
# defaults; Tim's radio reported the same BUILD_OPTIONS, 0x1FF0 = 89 13): NOAA,
# VOICE, ALARM and TX1750 are compiled out, so their menus (NOAA-S, Voice,
# AlarmT) are not on the radio and are not offered here (Tim, 2026-11-30), nor
# are the Alarm / 1750 Hz key actions. BLMIN_TMP_OFF is out too.
#
# settings.h ACTION_OPT_t, v0.22: codes 0-13 (ACTION_OPT_LEN 14), labels the stock
# table's / ui/menu.c gSubMenu_SIDEFUNCTIONS. Offered: the ones the release
# build's own menu lists. A radio holding another code reads as blank and is
# never overwritten unless the profile sets the key.
# ⚠ CHIRP lists a 15th, "Spectrum analyzer" (14): added AFTER v0.22, which
# rejects 14 and falls back to the key's default.
ACTIONS = [(0, "None"), (1, "Flashlight"), (2, "Power select"), (3, "Monitor"), (4, "Scan"),
           (5, "VOX"), (7, "FM radio"), (9, "Lock keypad"), (10, "Switch VFO"), (11, "VFO/MR"),
           (12, "Switch demodulation")]
DTMF_CODE = ["A", "B", "C", "D", "*", "#"]
RX_MODES = ["Main only", "Dual RX, respond", "Cross band", "Main TX, dual RX"]  # settings.rs RX_MODES

S = []
def sec(group, label, *fields):
    S.append((group, label, list(fields)))
def f(key, label, menu, addr, kind, **kw):
    return dict(key=key, label=label, menu=menu, addr=addr, kind=kind, **kw)

sec("Transmit & Receive", "Transmit & Receive",
    f("squelch", "Squelch", "Sql", 0x0E71, "int", lo=0, hi=9),
    # gSubMenu_TOT: index 0 is 30 seconds, not OFF, and 10 is 15 min.
    f("tot", "TX Timeout", "TxTOut", 0x0E72, "enum",
      options=["30 sec"] + [f"{n} min" for n in range(1, 10)] + ["15 min"]),
    f("vox", "VOX", "VOX", 0x0E75, "vox"),
    # The screen's own text: gMicGain_dB2 {3,8,16,24,31} printed "+%u.%01udB"
    # of (v/2, v%2) — so 3 shows as +1.1dB, not +1.5.
    f("mic-gain", "Mic Gain", "Mic", 0x0E77, "enum",
      options=["+1.1dB", "+4.0dB", "+8.0dB", "+12.0dB", "+15.1dB"]),
    # One menu, two bytes: cross band 0x0E7A + dual watch 0x0E7C (MENU_TDR).
    f("rx-mode", "RX Mode", "RxMode", 0x0E7A, "rxmode", dual=0x0E7C, tx_vfo=0x0EAB),
    f("ste", "Squelch Tail Elimination", "STE", 0x0E7E, "bool"),
    f("rp-ste", "Repeater Tail Elimination", "RP STE", 0x0EAA, "enum",
      options=["OFF"] + [f"{n*100} ms" for n in range(1, 11)]),
    f("am-fix", "AM Fix", "AM Fix", 0x0F47, "bitbool", bit=5),
)
sec("General", "General",
    f("battery-save", "Battery Save", "BatSav", 0x0E7B, "enum", options=["OFF", "1:1", "1:2", "1:3", "1:4"]),
    # A hidden menu, but only the gauge's scale — not a TX unlock.
    f("battery-type", "Battery Type", "BatTyp", 0x0EAC, "enum", options=["1600 mAh", "2200 mAh"]),
)
sec("Display", "Display",
    f("channel-display", "Channel Display", "ChDisp", 0x0E79, "enum",
      options=["FREQ", "CHANNEL NUMBER", "NAME", "NAME + FREQ"]),
    f("backlight", "Backlight Time", "BackLt", 0x0E7D, "enum",
      options=["OFF", "5 sec", "10 sec", "20 sec", "1 min", "2 min", "4 min", "ON"]),
    # (min << 4) | max. The firmware forces min below max on load; settings.rs
    # validates the pair before a write rather than let it.
    f("backlight-min", "Backlight Minimum", "BLMin", 0x0E78, "nibble", high=True, lo=0, hi=9),
    f("backlight-max", "Backlight Maximum", "BLMax", 0x0E78, "nibble", high=False, lo=1, hi=10),
    f("backlight-tx-rx", "Backlight On TX/RX", "BltTRX", 0x0F47, "bitenum", shift=6, width=2,
      options=["OFF", "TX", "RX", "TX/RX"]),
    f("battery-text", "Battery Text", "BatTxt", 0x0F47, "bitenum", shift=2, width=2,
      options=["NONE", "VOLTAGE", "PERCENT"]),
    f("mic-bar", "Mic Bar", "MicBar", 0x0F47, "bitbool", bit=4),
    f("power-on-display", "Power-On Display", "POnMsg", 0x0E97, "enum",
      options=["FULL", "MESSAGE", "VOLTAGE", "NONE"]),
    f("power-on-message-1", "Power-On Message 1", "—", 0x0EB0, "text", length=16, max=12, charset="ascii"),
    f("power-on-message-2", "Power-On Message 2", "—", 0x0EC0, "text", length=16, max=12, charset="ascii"),
)
sec("Sounds", "Sounds",
    f("beep", "Key Beep", "Beep", 0x0E90, "bitbool", bit=0),
    f("roger", "Roger Beep", "Roger", 0x0EA9, "enum", options=["OFF", "ROGER", "MDC"]),
)
sec("Memory & VFO", "Memory & VFO",
    f("one-key-call", "One-Key Call Memory", "1 Call", 0x0E70, "int", lo=1, hi=200, minus1=True),
    f("vfo-mode-allowed", "VFO Mode Allowed", "—", 0x0E7F, "bool"),
)
sec("Scan", "Scan",
    f("scan-resume", "Scan Resume", "ScnRev", 0x0E95, "enum", options=["TIMEOUT", "CARRIER", "STOP"]),
    f("scan-list", "Default Scan List", "SList", 0x0F18, "enum", options=["LIST1", "LIST2", "ALL"]),
    f("scan-list-1-priority", "List 1 Priority Scan", "SList1", 0x0F19, "bool"),
    f("scan-list-1-priority-1", "List 1 Priority Memory 1", "—", 0x0F1A, "int", lo=1, hi=200, minus1=True),
    f("scan-list-1-priority-2", "List 1 Priority Memory 2", "—", 0x0F1B, "int", lo=1, hi=200, minus1=True),
    f("scan-list-2-priority", "List 2 Priority Scan", "SList2", 0x0F1C, "bool"),
    f("scan-list-2-priority-1", "List 2 Priority Memory 1", "—", 0x0F1D, "int", lo=1, hi=200, minus1=True),
    f("scan-list-2-priority-2", "List 2 Priority Memory 2", "—", 0x0F1E, "int", lo=1, hi=200, minus1=True),
)
sec("Keys", "Keys",
    f("auto-keypad-lock", "Auto Keypad Lock", "KeyLck", 0x0E96, "bool"),
    f("side-key-1-short", "Side Key 1 Short Press", "F1Shrt", 0x0E91, "coded", shift=0, width=8, codes=ACTIONS),
    f("side-key-1-long", "Side Key 1 Long Press", "F1Long", 0x0E92, "coded", shift=0, width=8, codes=ACTIONS),
    f("side-key-2-short", "Side Key 2 Short Press", "F2Shrt", 0x0E93, "coded", shift=0, width=8, codes=ACTIONS),
    f("side-key-2-long", "Side Key 2 Long Press", "F2Long", 0x0E94, "coded", shift=0, width=8, codes=ACTIONS),
    # Bits 7-1 of the beep byte: (Data[0] >> 1).
    f("m-key-long", "M Key Long Press", "M Long", 0x0E90, "coded", shift=1, width=7, codes=ACTIONS),
)
sec("DTMF & Signaling", "DTMF",
    f("dtmf-side-tone", "DTMF Side Tone", "D ST", 0x0ED0, "bool"),
    f("dtmf-separator", "DTMF Separator Code", "—", 0x0ED1, "char", options=DTMF_CODE),
    f("dtmf-group-code", "DTMF Group Call Code", "—", 0x0ED2, "char", options=DTMF_CODE),
    f("dtmf-decode-response", "DTMF Decode Response", "D Resp", 0x0ED3, "enum",
      options=["DO NOTHING", "RING", "REPLY", "BOTH"]),
    f("dtmf-auto-reset", "DTMF Auto Reset (s)", "D Hold", 0x0ED4, "int", lo=5, hi=60),
    f("dtmf-preload", "DTMF Preload (×10 ms)", "D Prel", 0x0ED5, "int", lo=3, hi=99),
    f("dtmf-first-code-persist", "DTMF First Code Persist (×10 ms)", "—", 0x0ED6, "int", lo=0, hi=100),
    f("dtmf-hash-persist", "DTMF # Persist (×10 ms)", "—", 0x0ED7, "int", lo=0, hi=100),
    f("dtmf-code-persist", "DTMF Code Persist (×10 ms)", "—", 0x0ED8, "int", lo=0, hi=100),
    f("dtmf-code-interval", "DTMF Code Interval (×10 ms)", "—", 0x0ED9, "int", lo=0, hi=100),
    f("dtmf-permit-remote-kill", "Permit Remote Kill", "—", 0x0EDA, "bool"),
    f("dtmf-live-decoder", "Live DTMF Decoder", "D Live", 0x0F47, "bitbool", bit=1),
    f("dtmf-id", "DTMF ID (ANI)", "ANI ID", 0x0EE0, "text", length=8, max=3, charset="dtmf"),
    f("dtmf-up-code", "DTMF Up Code", "UPCode", 0x0EF8, "text", length=16, max=15, charset="dtmf"),
    f("dtmf-down-code", "DTMF Down Code", "DWCode", 0x0F08, "text", length=16, max=15, charset="dtmf"),
)
sec("General", "FM Radio",
    *[f(f"fm-preset-{i+1}", f"FM Preset {i+1} (MHz)", "—", 0x0E40 + 2 * i, "fm") for i in range(20)],
)

# ---- emit -------------------------------------------------------------------
fields = [x for _, _, fs in S for x in fs]
keys = [x["key"] for x in fields]
assert len(keys) == len(set(keys)), "duplicate key"
for x in fields:
    # the settings page, plus the packed flag byte 0x0F47; well below 0x1D00
    assert 0x0E40 <= x["addr"] < 0x0F20 or x["addr"] == 0x0F47, x

def rs_str(s): return json.dumps(s, ensure_ascii=False)
def rs_opts(o): return f"&[{', '.join(rs_str(v) for v in o)}]"
def rs_kind(x):
    k = x["kind"]
    if k == "bool": return "Kind::Bool"
    if k == "enum": return f"Kind::Enum({rs_opts(x['options'])})"
    if k == "char": return f"Kind::Char({rs_opts(x['options'])})"
    if k == "int": return f"Kind::Int {{ lo: {x['lo']}, hi: {x['hi']}, minus1: {str(bool(x.get('minus1'))).lower()} }}"
    if k == "vox": return "Kind::Vox"
    if k == "fm": return "Kind::FmPreset"
    if k == "text":
        cs = "Charset::Ascii" if x["charset"] == "ascii" else "Charset::Dtmf"
        return f"Kind::Text {{ len: {x['length']}, max: {x['max']}, charset: {cs} }}"
    if k == "bitbool": return f"Kind::BitBool {{ bit: {x['bit']} }}"
    if k == "bitenum": return f"Kind::BitEnum {{ shift: {x['shift']}, width: {x['width']}, opts: {rs_opts(x['options'])} }}"
    if k == "coded":
        codes = ", ".join(f"({c}, {rs_str(l)})" for c, l in x["codes"])
        return f"Kind::Coded {{ shift: {x['shift']}, width: {x['width']}, codes: &[{codes}] }}"
    if k == "nibble": return f"Kind::Nibble {{ high: {str(x['high']).lower()}, lo: {x['lo']}, hi: {x['hi']} }}"
    if k == "rxmode": return f"Kind::RxMode {{ dual: 0x{x['dual']:04X}, tx_vfo: 0x{x['tx_vfo']:04X} }}"
    raise ValueError(k)

rs = [
    "//! UV-K5 (egzumer v0.22) settings field table — GENERATED, do not edit.",
    "//!",
    "//! Source: `scripts/quansheng_uvk5_egzumer/gen_settings.py`, from egzumer's own",
    "//! v0.22 source (`settings.c` decoder and encoder, `app/menu.c`, `ui/menu.c`)",
    "//! cross-checked with CHIRP's `uvk5_egzumer.py`; see",
    "//! `docs/radios/quansheng-uvk5-egzumer.md`. The profile schema",
    "//! `src/uvk5_egzumer_settings_schema.json` comes from the same list, and the",
    "//! driver's tests assert the two describe the same fields.",
    "//!",
    "//! The form follows the v0.22 release build: NOAA, voice, alarm and 1750 Hz",
    "//! are compiled out of it, so their fields and key actions are not offered.",
    "//!",
    "//! 15 rows written to a K5 under v0.22 and read back off its screens",
    "//! (ladder L5, 2026-11-30); the rest two-source on the same bytes.",
    f"//! {len(fields)} field(s).",
    "",
    "use crate::radios::quansheng_uvk5::settings::{Charset, Kind, SF};",
    "",
    f"pub(crate) static FIELDS: [SF; {len(fields)}] = [",
]
for x in fields:
    rs.append(f"    SF {{ key: {rs_str(x['key'])}, label: {rs_str(x['label'])}, menu: {rs_str(x['menu'])}, addr: 0x{x['addr']:04X}, kind: {rs_kind(x)} }},")
rs.append("];")
open(os.path.join(ROOT, 'radios/quansheng_uvk5_egzumer/uvk5_egzumer_settings_table.rs'), 'w').write("\n".join(rs) + "\n")

schema = []
for group, label, fs in S:
    slug = label.lower().replace(' & ', '-and-').replace(' ', '-')
    schema.append({"key": f"section-{slug}", "label": label, "type": "section", "group": group})
    for x in fs:
        k = x["kind"]
        e = {"key": x["key"], "label": x["label"] if x["menu"] in ("—",) else f"{x['label']} [{x['menu']}]"}
        if k in ("bool", "bitbool"):
            e["type"] = "boolean"
        elif k in ("enum", "char", "bitenum"):
            e["type"] = "select"; e["options"] = x["options"]
        elif k == "coded":
            e["type"] = "select"; e["options"] = [l for _, l in x["codes"]]
        elif k == "rxmode":
            e["type"] = "select"; e["options"] = RX_MODES
        elif k == "vox":
            e["type"] = "select"; e["options"] = ["OFF"] + [str(n) for n in range(1, 11)]
        elif k in ("int", "nibble"):
            e["type"] = "integer"; e["min"] = x["lo"]; e["max"] = x["hi"]
        elif k == "text":
            e["type"] = "text"; e["max_length"] = x["max"]
        elif k == "fm":
            e["type"] = "text"; e["max_length"] = 5
        schema.append(e)
open(os.path.join(ROOT, 'uvk5_egzumer_settings_schema.json'), 'w').write(json.dumps(schema, indent=1, ensure_ascii=False) + "\n")
print(f"{len(fields)} fields, {len(S)} sections")
