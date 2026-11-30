"""Generate the UV-K5 settings table (Rust) and profile schema (JSON) from ONE list.

Every row's address, encoding and grade is in docs/radios/quansheng-uvk5-settings.md.
Writes:
  src-tauri/src/radios/quansheng_uvk5/uvk5_settings_table.rs
  src-tauri/src/uvk5_settings_schema.json
Run from anywhere: python3 -I scripts/quansheng_uvk5/gen_settings.py
"""
import json, os

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..', 'src-tauri', 'src')
OFF_ON = None  # boolean
ACTIONS = ["None", "Flashlight", "Power select", "Monitor", "Scan", "VOX", "Alarm", "FM radio", "1750 Hz tone"]
DTMF_CODE = ["A", "B", "C", "D", "*", "#"]

# (group, section label, [fields]); field = dict(key, label, menu, addr, kind, ...)
# kinds: bool | enum(options) | int(lo,hi,minus1) | vox | char(options) | text(len,max,charset) | fm
S = []
def sec(group, label, *fields):
    S.append((group, label, list(fields)))
def f(key, label, menu, addr, kind, **kw):
    return dict(key=key, label=label, menu=menu, addr=addr, kind=kind, **kw)

sec("Transmit & Receive", "Transmit & Receive",
    f("squelch", "Squelch", "1 SQL", 0x0E71, "int", lo=0, hi=9),
    f("tot", "TX Timeout", "TOT", 0x0E72, "enum", options=["OFF"] + [f"{n} min" for n in range(1, 11)]),
    f("vox", "VOX", "VOX", 0x0E75, "vox"),
    f("mic-gain", "Mic Gain", "MIC", 0x0E77, "int", lo=0, hi=4),
    f("cross-band", "Cross-Band TX", "WX", 0x0E7A, "enum", options=["OFF", "CHAN A", "CHAN B"]),
    f("dual-watch", "Dual Watch", "TDR", 0x0E7C, "enum", options=["OFF", "CHAN A", "CHAN B"]),
    f("ste", "Squelch Tail Elimination", "STE", 0x0E7E, "bool"),
    f("rp-ste", "Repeater Tail Elimination", "RP-STE", 0x0EAA, "enum", options=["OFF"] + [f"{n*100} ms" for n in range(1, 11)]),
)
sec("General", "General",
    f("battery-save", "Battery Save", "SAVE", 0x0E7B, "enum", options=["OFF", "1:1", "1:2", "1:3", "1:4"]),
    f("alarm-mode", "Alarm Mode", "AL-MOD", 0x0EA8, "enum", options=["SITE", "TONE"]),
)
sec("Display", "Display",
    f("channel-display", "Channel Display", "MDF", 0x0E79, "enum", options=["FREQ", "CHAN", "NAME"]),
    f("backlight", "Backlight", "ABR", 0x0E7D, "enum", options=["OFF", "1", "2", "3", "4", "5"]),
    f("power-on-display", "Power-On Display", "PONMSG", 0x0E97, "enum", options=["FULL", "MSG", "VOL"]),
    f("power-on-message-1", "Power-On Message 1", "—", 0x0EB0, "text", length=16, max=12, charset="ascii"),
    f("power-on-message-2", "Power-On Message 2", "—", 0x0EC0, "text", length=16, max=12, charset="ascii"),
)
sec("Sounds", "Sounds",
    f("beep", "Key Beep", "BEEP", 0x0E90, "bool"),
    f("voice", "Voice Prompt", "VOICE", 0x0EA0, "enum", options=["OFF", "Chinese", "English"]),
    f("roger", "Roger Beep", "ROGER", 0x0EA9, "enum", options=["OFF", "ROGER", "MDC"]),
)
sec("Memory & VFO", "Memory & VFO",
    f("one-key-call", "One-Key Call Memory", "1-CALL", 0x0E70, "int", lo=1, hi=200, minus1=True),
    f("vfo-mode-allowed", "VFO Mode Allowed", "—", 0x0E7F, "bool"),
)
sec("Scan", "Scan",
    f("scan-resume", "Scan Resume", "SC-REV", 0x0E95, "enum", options=["TO", "CO", "SE"]),
    f("noaa-auto-scan", "NOAA Auto Scan", "NOAA_S", 0x0E73, "bool"),
    f("scan-list", "Default Scan List", "S-LIST", 0x0F18, "enum", options=["LIST1", "LIST2"]),
    f("scan-list-1-priority", "List 1 Priority Scan", "SLIST1", 0x0F19, "bool"),
    f("scan-list-1-priority-1", "List 1 Priority Memory 1", "—", 0x0F1A, "int", lo=1, hi=200, minus1=True),
    f("scan-list-1-priority-2", "List 1 Priority Memory 2", "—", 0x0F1B, "int", lo=1, hi=200, minus1=True),
    f("scan-list-2-priority", "List 2 Priority Scan", "SLIST2", 0x0F1C, "bool"),
    f("scan-list-2-priority-1", "List 2 Priority Memory 1", "—", 0x0F1D, "int", lo=1, hi=200, minus1=True),
    f("scan-list-2-priority-2", "List 2 Priority Memory 2", "—", 0x0F1E, "int", lo=1, hi=200, minus1=True),
)
sec("Keys", "Keys",
    f("auto-keypad-lock", "Auto Keypad Lock", "AUTOLK", 0x0E96, "bool"),
    f("side-key-1-short", "Side Key 1 Short Press", "—", 0x0E91, "enum", options=ACTIONS),
    f("side-key-1-long", "Side Key 1 Long Press", "—", 0x0E92, "enum", options=ACTIONS),
    f("side-key-2-short", "Side Key 2 Short Press", "—", 0x0E93, "enum", options=ACTIONS),
    f("side-key-2-long", "Side Key 2 Long Press", "—", 0x0E94, "enum", options=ACTIONS),
)
sec("DTMF & Signaling", "DTMF",
    f("dtmf-side-tone", "DTMF Side Tone", "D-ST", 0x0ED0, "bool"),
    f("dtmf-separator", "DTMF Separator Code", "—", 0x0ED1, "char", options=DTMF_CODE),
    f("dtmf-group-code", "DTMF Group Call Code", "—", 0x0ED2, "char", options=DTMF_CODE),
    f("dtmf-decode-response", "DTMF Decode Response", "D-RSP", 0x0ED3, "enum", options=["NULL", "RING", "REPLY", "BOTH"]),
    f("dtmf-auto-reset", "DTMF Auto Reset (s)", "D-HOLD", 0x0ED4, "int", lo=5, hi=60),
    f("dtmf-preload", "DTMF Preload (×10 ms)", "D-PRE", 0x0ED5, "int", lo=3, hi=99),
    f("dtmf-first-code-persist", "DTMF First Code Persist (×10 ms)", "—", 0x0ED6, "int", lo=0, hi=100),
    f("dtmf-hash-persist", "DTMF # Persist (×10 ms)", "—", 0x0ED7, "int", lo=0, hi=100),
    f("dtmf-code-persist", "DTMF Code Persist (×10 ms)", "—", 0x0ED8, "int", lo=0, hi=100),
    f("dtmf-code-interval", "DTMF Code Interval (×10 ms)", "—", 0x0ED9, "int", lo=0, hi=100),
    f("dtmf-permit-remote-kill", "Permit Remote Kill", "—", 0x0EDA, "bool"),
    f("dtmf-id", "DTMF ID (ANI)", "ANI-ID", 0x0EE0, "text", length=8, max=3, charset="dtmf"),
    f("dtmf-up-code", "DTMF Up Code", "UPCODE", 0x0EF8, "text", length=16, max=15, charset="dtmf"),
    f("dtmf-down-code", "DTMF Down Code", "DWCODE", 0x0F08, "text", length=16, max=15, charset="dtmf"),
)
sec("General", "FM Radio",
    *[f(f"fm-preset-{i+1}", f"FM Preset {i+1} (MHz)", "—", 0x0E40 + 2 * i, "fm") for i in range(20)],
)

# ---- emit -------------------------------------------------------------------
fields = [x for _, _, fs in S for x in fs]
keys = [x["key"] for x in fields]
assert len(keys) == len(set(keys)), "duplicate key"
for x in fields:
    assert 0x0E40 <= x["addr"] < 0x0F20, x  # the settings page; well below 0x1D00

def rs_str(s): return json.dumps(s, ensure_ascii=False)
def rs_kind(x):
    k = x["kind"]
    if k == "bool": return "Kind::Bool"
    if k == "enum": return f"Kind::Enum(&[{', '.join(rs_str(o) for o in x['options'])}])"
    if k == "char": return f"Kind::Char(&[{', '.join(rs_str(o) for o in x['options'])}])"
    if k == "int": return f"Kind::Int {{ lo: {x['lo']}, hi: {x['hi']}, minus1: {str(bool(x.get('minus1'))).lower()} }}"
    if k == "vox": return "Kind::Vox"
    if k == "fm": return "Kind::FmPreset"
    if k == "text":
        cs = "Charset::Ascii" if x["charset"] == "ascii" else "Charset::Dtmf"
        return f"Kind::Text {{ len: {x['length']}, max: {x['max']}, charset: {cs} }}"
    raise ValueError(k)

rs = [
    "//! UV-K5 (stock 2.01.x) settings field table — GENERATED, do not edit.",
    "//!",
    "//! Source: `docs/radios/quansheng-uvk5-settings.md`, via",
    "//! `scripts/quansheng_uvk5/gen_settings.py`. The",
    "//! profile schema `src/uvk5_settings_schema.json` comes from the same list, and",
    "//! `settings.rs` asserts the two describe the same fields.",
    "//!",
    "//! Every address is agreed by two independent sources (CHIRP's map and the",
    "//! firmware's own EEPROM decoder) and consistent with the default vector stock",
    "//! 2.01.32 wrote. 30 were then read back off Tim's radio's own screen (ladder 5,",
    "//! 2026-11-29); the settings doc grades each row and lists the 38 that are",
    "//! two-source only.",
    f"//! {len(fields)} field(s).",
    "",
    "use super::settings::{Charset, Kind, SF};",
    "",
    f"pub(crate) static FIELDS: [SF; {len(fields)}] = [",
]
for x in fields:
    rs.append(f"    SF {{ key: {rs_str(x['key'])}, label: {rs_str(x['label'])}, menu: {rs_str(x['menu'])}, addr: 0x{x['addr']:04X}, kind: {rs_kind(x)} }},")
rs.append("];")
open(os.path.join(ROOT, 'radios/quansheng_uvk5/uvk5_settings_table.rs'), 'w').write("\n".join(rs) + "\n")

schema = []
for group, label, fs in S:
    slug = label.lower().replace(' & ', '-and-').replace(' ', '-')
    schema.append({"key": f"section-{slug}", "label": label, "type": "section", "group": group})
    for x in fs:
        k = x["kind"]
        e = {"key": x["key"], "label": x["label"] if x["menu"] in ("—",) else f"{x['label']} [{x['menu']}]"}
        if k == "bool":
            e["type"] = "boolean"
        elif k in ("enum", "char"):
            e["type"] = "select"; e["options"] = x["options"]
        elif k == "vox":
            e["type"] = "select"; e["options"] = ["OFF"] + [str(n) for n in range(1, 11)]
        elif k == "int":
            e["type"] = "integer"; e["min"] = x["lo"]; e["max"] = x["hi"]
        elif k == "text":
            e["type"] = "text"; e["max_length"] = x["max"]
        elif k == "fm":
            e["type"] = "text"; e["max_length"] = 5
        schema.append(e)
open(os.path.join(ROOT, 'uvk5_settings_schema.json'), 'w').write(json.dumps(schema, indent=1, ensure_ascii=False) + "\n")
print(f"{len(fields)} fields, {len(S)} sections")
