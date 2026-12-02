#!/usr/bin/env python3
"""Generate the settings schemas for the UV-5R family's Experimental models (#168).

One source, applied the same way to every model: the UV-5R's own schema (the
hardware-verified one in `src-tauri/src/seed.rs`), edited by exactly the
differences CHIRP's `uv5r.py` (b63b38d1) makes for each model in `_get_settings`:

  * every model here is "not orig" in CHIRP's sense (`_is_orig()` is False for
    the UV-82 family, F8HP and UV-6, and the GT-5R / UV-5G firmware postdates
    BFB291), so the VFO step list is STEP291_LIST, not the UV-5R's STEP_LIST.
    The encoder skips a step field whose list is not the image firmware's, so a
    GT-5R / UV-5G that does report pre-BFB291 firmware is left alone, not
    written with the wrong list;
  * `isinstance(self, BaofengUV82Radio)` (UV-82, UV-82X3): roger beep split into
    TX / RX, plus VFO/MR switching and single PTT;
  * `MODEL == "UV-82HP"`: VFO/MR switching, single PTT, tone-burst frequency;
  * `_tri_power` (UV-82HP, BF-F8HP): VFO power High / Mid / Low (`txpower3`);
  * NOT CHIRP's Power-On Message choice (`ponmsg`): CHIRP lists it Full /
    Message, Baofeng's UV-82C and UV-82HP programmers list the same byte MSG /
    Full. Two sources disagreeing on the index is an encoding nobody has
    settled, so it is not emitted (as the UV-5R's schema never had it);
  * `MODEL == "UV-6"`: no backlight, display modes, LEDs, RESET/menu locks, no
    aux block (power-on message, band limits) and no work-mode group (VFOs, MR
    channels, display side, keypad lock), and no DTMF group (CHIRP returns
    before it for an image without the aux block); the autolk byte is VOX on/off, Dual
    Watch TX Priority is a boolean, plus a dual-watch channel and alarm sound.

The WP970I class (`baofeng_wp970i.py` on `baofeng_common.py`: BF-A58,
UV-82WP, GT-3WP, RT6, BF-A58S, UV-S9X3, 5RX, UV-9R, UV-9G) has the UV-5R's
radio map, and its `get_settings` differs from `uv5r.py`'s as follows:

  * no Busy Channel Lockout, alarm code or band-limit TX enables;
  * backlight timeout is a list, Off / 1-10, not 0-24;
  * the timeout list stops at 600 s (no "Off");
  * when to send the PTT ID (`settings.pttid`, Off / BOT / EOT / Both) and the
    alarm sound;
  * VFO power: CHIRP has `txpower3` (bits 0-1) on every model. Baofeng's
    WP970I and GT-3WP programmers store it in bit 7 instead (High / Low; LOW
    turned 0x41 into 0xC1 on each VFO), which is the UV-5R's own `txpower`
    field, so the six two-level models keep that field (Tim, 2026-12-02:
    follow the CPS). The tri-band models (`_tri_band`), which have no vendor
    programmer to check against, keep CHIRP's High / Low stored as 0 / 2;
  * the tri-band models' 220 band limits (`limits.vhf2`);
  * CHIRP's FM preset is left out (three storage methods, chosen by what the
    byte already holds), as are its service squelch thresholds, the read-only
    firmware messages, and `ponmsg` (unsettled, as above).

Every key it emits must resolve in `baofeng_uv5r/settings.rs`'s `loc()`; the
`family_schemas_only_name_keys_the_encoder_knows` test holds that.

Run from the repo root:  python3 scripts/baofeng_uv5r_family/gen_schemas.py
"""
import copy
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SEED = ROOT / "src-tauri/src/seed.rs"
OUT = ROOT / "src-tauri/src"

STEP291 = ["2.5", "5.0", "6.25", "10.0", "12.5", "20.0", "25.0", "50.0"]
TXPOWER3 = ["High", "Mid", "Low"]
RTONE = ["1000 Hz", "1450 Hz", "1750 Hz", "2100 Hz"]
TDRCH = ["CH%d" % x for x in range(1, 129)]


def uv5r_schema():
    src = SEED.read_text()
    at = src.index('model: "UV-5R",')
    start = src.index('non_channel_settings_schema: r#"', at) + len('non_channel_settings_schema: r#"')
    end = src.index('"#,', start)
    return json.loads(src[start:end])


def idx(schema, key):
    for i, f in enumerate(schema):
        if f["key"] == key:
            return i
    raise KeyError(key)


def field(schema, key):
    return schema[idx(schema, key)]


def insert_after(schema, key, *fields):
    i = idx(schema, key)
    schema[i + 1:i + 1] = list(fields)


def drop(schema, *keys):
    for k in keys:
        del schema[idx(schema, k)]


def drop_empty_sections(schema):
    out = []
    for i, f in enumerate(schema):
        if f["type"] == "section":
            nxt = schema[i + 1] if i + 1 < len(schema) else None
            if nxt is None or nxt["type"] == "section":
                continue
        out.append(f)
    return out


def not_orig(schema):
    for k in ("vfoa.step", "vfob.step"):
        field(schema, k)["options"] = STEP291


def tri_power(schema):
    for side in ("a", "b"):
        f = field(schema, "vfo%s.txpower" % side)
        f["key"] = "vfo%s.txpower3" % side
        f["options"] = TXPOWER3


def uv82_extras(schema):
    field(schema, "roger")["label"] = "Roger Beep (TX)"
    insert_after(schema, "roger", {"key": "rogerrx", "label": "Roger Beep (RX)", "type": "select",
                                   "options": ["Off", "A", "B"]})
    insert_after(schema, "menu",
                 {"key": "vfomrlock", "label": "VFO/MR Switching (UV-82C only)", "type": "boolean"},
                 {"key": "singleptt", "label": "Single PTT (UV-82C only)", "type": "boolean"})


def uv82hp_extras(schema):
    insert_after(schema, "menu",
                 {"key": "vfomrlock", "label": "VFO/MR Switching", "type": "boolean"},
                 {"key": "singleptt", "label": "Single PTT", "type": "boolean"})
    insert_after(schema, "rptrl", {"key": "tdrch", "label": "Tone Burst Frequency", "type": "select",
                                   "options": RTONE})


def uv6(schema):
    drop(schema, "abr", "mdfa", "mdfb", "wtled", "rxled", "txled", "reset", "menu",
         "displayab", "workmode", "keylock", "wmchannel.mrcha", "wmchannel.mrchb",
         "poweron_msg.line1", "poweron_msg.line2",
         "limits.vhf.lower", "limits.vhf.upper", "limits.vhf.enable",
         "limits.uhf.lower", "limits.uhf.upper", "limits.uhf.enable")
    drop(schema, *[f["key"] for f in schema if f["key"].startswith(("vfoa.", "vfob."))])
    # The autolk byte is the UV-6's VOX switch (CHIRP's comment on the struct).
    f = field(schema, "autolk")
    f["label"] = "VOX"
    schema.insert(idx(schema, "vox") + 1, schema.pop(idx(schema, "autolk")))
    f = field(schema, "tdrab")
    f["type"] = "boolean"
    del f["options"]
    insert_after(schema, "tdr", {"key": "tdrch", "label": "Dual Watch Channel", "type": "select",
                                 "options": TDRCH})
    insert_after(schema, "almod", {"key": "alarm", "label": "Alarm Sound", "type": "boolean"})
    # CHIRP returns from _get_settings before the DTMF group for an image
    # without the aux block, which a UV-6's always is: it offers no DTMF.
    drop(schema, *[f["key"] for f in schema
                   if f["key"].startswith(("ani.", "pttid/")) or f["key"] in ("dtmfst", "pttlt")])
    return drop_empty_sections(schema)


TIMEOUT40 = ["%d sec" % x for x in range(15, 615, 15)]
OFF1TO10 = ["Off"] + [str(x) for x in range(1, 11)]
PTTID = ["Off", "BOT", "EOT", "Both"]


def wp970i(schema):
    drop(schema, "bcl", "ani.alarmcode", "limits.vhf.enable", "limits.uhf.enable")
    f = field(schema, "abr")
    f.update({"label": "Backlight Timeout", "type": "select", "options": OFF1TO10})
    del f["min"], f["max"]
    field(schema, "timeout")["options"] = TIMEOUT40
    insert_after(schema, "dtmfst", {"key": "pttid", "label": "When to send PTT ID", "type": "select",
                                    "options": PTTID})
    insert_after(schema, "almod", {"key": "alarm", "label": "Alarm Sound", "type": "boolean"})


def tri_band(schema):
    for side in ("a", "b"):
        f = field(schema, "vfo%s.txpower" % side)
        f["key"] = "vfo%s.txpower_hilo" % side
        f["options"] = ["High", "Low"]
    insert_after(schema, "limits.vhf.upper",
                 {"key": "limits.vhf2.lower", "label": "220 Lower Limit (MHz)", "type": "integer",
                  "min": 1, "max": 1000},
                 {"key": "limits.vhf2.upper", "label": "220 Upper Limit (MHz)", "type": "integer",
                  "min": 1, "max": 1000})


WP970I_2 = [not_orig, wp970i]
WP970I_TRI = [not_orig, wp970i, tri_band]

MODELS = {
    "uv82": [not_orig, uv82_extras],
    "uv82x3": [not_orig, uv82_extras],
    "uv82hp": [not_orig, uv82hp_extras, tri_power],
    "bff8hp": [not_orig, tri_power],
    "gt5r": [not_orig],
    "uv5g": [not_orig],
    "uv6": [not_orig, uv6],
    "bfa58": WP970I_2,
    "uv82wp": WP970I_2,
    "gt3wp": WP970I_2,
    "rt6": WP970I_2,
    "uv9r": WP970I_2,
    "uv9g": WP970I_2,
    "bfa58s": WP970I_TRI,
    "uvs9x3": WP970I_TRI,
    "5rx": WP970I_TRI,
}


def main():
    base = uv5r_schema()
    for name, edits in MODELS.items():
        schema = copy.deepcopy(base)
        for edit in edits:
            schema = edit(schema) or schema
        keys = [f["key"] for f in schema]
        assert len(keys) == len(set(keys)), name
        path = OUT / ("%s_settings_schema.json" % name)
        path.write_text(json.dumps(schema, indent=1, ensure_ascii=False) + "\n")
        fields = sum(1 for f in schema if f["type"] != "section")
        print("%-8s %3d fields -> %s" % (name, fields, path.relative_to(ROOT)))


if __name__ == "__main__":
    main()
