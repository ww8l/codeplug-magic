#!/usr/bin/env python3
"""What our files look like in Kenwood's own programmer (#168).

    python3 scripts/kenwood_tmd710_family/vendor_compare.py v71|g DIR

DIR holds the files `write_the_vendor_cases` (oracle.rs) wrote, each with a
`.json` of the value every setting was given, and a `.txt` of the controls MCP-2A
or MCP-6A showed after opening it: `PAGE name`, then one window per line as
`handle|parent|class|x,y,w,h|text`, combo boxes with `sel=i/n items=a~b`,
buttons with `role=44 on=0/1`. Kenwood's programs are only opened and read.

A list setting passes when our labels and theirs pair off one to one over every
file; the pairs are printed so the meaning can be read too. Everything else has
to be equal.
"""
import json, pathlib, re, sys

# page -> the control's label -> our key. A list is for a label the page repeats,
# in reading order; "edits" is every text box of a page in reading order, for
# boxes whose caption is above them instead of beside them.
def g_map():
    R, A = (lambda n: f"Radio:{n}"), (lambda n: f"APRS:{n}")
    m = {
        R(0): {"Display Reverse Mode": "display-reversal", "Display Partition Bar": "display-partition-bar",
               "Backlight Color": "backlight-colour", "Automatic Brightness": "automatic-brightness",
               "Brightness": "display-brightness", "Contrast": "display-contrast", "Message": "power-on-message"},
        R(1): {"Beep": "key-beep", "Volume": ["beep-volume", "voice-volume"], "External Speaker": "external-speaker-mode",
               "Announce": "announce", "Language": "language", "Speed": "announce-speed",
               "Playback Repeat": "playback-repeat", "Playback Interval Time [s]": "playback-repeat-interval",
               "Continuous Recording": "continuous-recording"},
        R(2): {"Time Zone": "time-zone", "ID": "remote-id", "Answerback": "answer-back",
               "COM Port Speed [bps]": "com-port-speed", "Internal Data Band": "internal-data-band",
               "Visual Scan": "visual-scan-channels", "Carrier Operate Time [s]": "scan-carrier-resume",
               "Time Operate Time [s]": "scan-time-resume", "Scan Resume": "scan-resume-method",
               "Automatic Power-off [min]": "auto-power-off", "Automatic PM Store": "auto-pm-store",
               "Data Band": "external-data-band", "Speed [bps]": "external-data-speed", "Source": "sqc-output-source",
               "Microphone Key Lock (16-key Keypad)": "microphone-key-lock"},
        R(3): {"Scan Time [min]": "weather-alert-scan", "Microphone Sensitivity": "microphone-sensitivity",
               "B:A-Band": "weather-alert-a", "B:B-Band": "weather-alert-b",
               "VHF Band AIP": "vhf-aip", "UHF Band AIP": "uhf-aip", "Beat Shift": "beat-shift",
               "S-Meter SQL Hangup Time [ms]": "squelch-hang-up-time", "Mute Hangup Time [ms]": "mute-hang-up-time",
               "Time-out Timer [min]": "time-out-timer",
               "A-Band S-Meter SQL": "s-meter-squelch-a", "B-Band S-Meter SQL": "s-meter-squelch-b"},
        R(4): {"Group Link": "memory-group-link", "Memory Recall Method": "memory-recall-method",
               "EchoLink Speed": "echolink-speed"},
        R(5): {"DTMF Speed": "dtmf-speed", "DTMF Microphone Key Lock": "dtmf-key-lock",
               "Pause Code Time [ms]": "dtmf-pause", "DTMF Hold": "dtmf-hold"},
        R(6): {"Repeater Mode": "repeater-mode", "Repeater ID Transmit": "repeater-id-transmit",
               "Repeater ID": "repeater-id", "Repeater Transmit Hold": "repeater-hold",
               "Automatic Repeater Offset": "automatic-repeater-offset", "1750 Hz Transmit Hold": "1750-hz-tx-hold"},
        R(7): {"PF1": "pf1-key", "PF2": "pf2-key", "PF1 (PF)": "mic-pf1-key", "PF2 (MR)": "mic-pf2-key",
               "PF3 (VFO)": "mic-pf3-key", "PF4 (Call)": "mic-pf4-key"},
        "Sky": {"Commander Callsign": "sky-commander", "Transporter Callsign": "sky-transporter",
                "Tone Frequency [Hz]": "sky-tone"},
        "GPS": {"Wrap when Full": "gps-log-overwrite", "SBAS": "gps-sbas", "PC Output": "gps-pc-output",
                "Datum": "gps-datum", "Distance [mile]": "gps-log-distance", "Interval [s]": "gps-log-interval",
                "Record Method": "gps-log-method", "Target Point": "gps-target-in-use",
                **{f"$GP{s}": f"gps-sentence-{s.lower()}" for s in ("GLL", "GSA", "GSV", "VTG", "ZDA")}},
        A(0): {"Tx Beep": "aprs-tx-beep", "APRS Voice": "aprs-voice", "Special Call": "aprs-special-call",
               "Rx Beep": "aprs-rx-beep", "Proportional Pathing": "aprs-proportional-pathing",
               "Decay Algorithm": "aprs-decay-algorithm", "Initial Interval [min]": "aprs-beacon-interval",
               "Method": "aprs-beacon-method", "Position Ambiguity": "aprs-position-ambiguity",
               "Altitude": "aprs-altitude-info", "Speed": "aprs-speed-info", "Beacon Type": "aprs-beacon-type",
               "APRS Lock": "aprs-lock", "My Callsign": "aprs-my-callsign", "Table": "aprs-station-icon/0",
               "Symbol": "aprs-station-icon/1"},
        A(1): {"ALTNET": "aprs-altnet", "Network": "aprs-network", "WIDE1-1": "aprs-path-wide11",
               "RELAY": "aprs-path-relay", "Total Hops": "hops", "Type": "aprs-path-type", "Path": "aprs-path-others",
               "ABBR": "aprs-path-state", "Position Limit [mile]": "aprs-position-limit", "1-Way": "aprs-filter-1way",
               "Others": "aprs-filter-others", "NAVITRA": "aprs-filter-navitra", "Object": "aprs-filter-object",
               "Mobile": "aprs-filter-mobile", "Digipeater": "aprs-filter-digi", "Weather": "aprs-filter-weather"},
        A(2): {"CTCSS Frequency [Hz]": "aprs-voice-alert-ctcss", "Voice Alert": "aprs-voice-alert",
               "Tx Delay [ms]": "aprs-tx-delay", "DCD Sense": "aprs-dcd-sense", "C:Data Speed [bps]": "aprs-data-speed",
               "Data Band": "aprs-data-band", "edits": ["aprs-message-groups", "aprs-bulletin-groups"]},
        A(3): {"PC Output": "aprs-com-output", "Channel in Use": "aprs-position-in-use",
               "WX Station Tx": "aprs-wx-transmit", "WX Tx Interval [min]": "aprs-wx-interval",
               "Length": "aprs-waypoint-name", "Format": "aprs-waypoint-format", "Input": "aprs-gps-input",
               "Baud Rate [bps]": "aprs-gps-baud", "Output": ["aprs-gps-output", "aprs-waypoint-output"]},
        A(4): {"Shift/ Offset": "aprs-qsy-shift", "Tone/ Narrow": "aprs-qsy-tone", "QSY in Status": "aprs-qsy-status",
               "Reply": "reply-on", "Delay Time [ms]": "reply-delay", "edits": ["aprs-auto-reply-text", "aprs-auto-reply-to"], "C:?": "aprs-position-comment",
               "Channel in Use": "aprs-status-text-in-use"},
        A(5): {"Aliases": "aprs-uidigi-aliases", "UIdigi": "aprs-uidigi", "UItrace": "aprs-uitrace",
               "Time [s]": "aprs-ui-check-time", "Substitution": "aprs-uiflood-substitution",
               "UIflood": "aprs-uiflood", "Digipeat": "aprs-digipeat",
               "Alias": ["aprs-uiflood-alias", "aprs-uitrace-alias"]},
        A(6): {"Position": "aprs-position-format", "Grid Format": "aprs-grid-format", "Temperature": "aprs-temperature-unit",
               "Altitude, Rain": "aprs-altitude-unit", "Speed, Distance": "aprs-speed-unit",
               "Change Color": "aprs-change-colour", "Auto Brightness": "aprs-auto-brightness",
               "Time [s]": "aprs-interrupt-time", "Display Area": "aprs-interrupt-display-area"},
        A(7): {"High Speed [mi/h]": "aprs-smart-high-speed", "Low Speed [mi/h]": "aprs-smart-low-speed",
               "Slow Rate [min]": "aprs-smart-slow-rate", "Fast Rate [s]": "aprs-smart-fast-rate",
               "Turn Angle [degree]": "aprs-smart-turn-angle", "Turn Slope [10degree/speed]": "aprs-smart-turn-slope",
               "Turn Time [s]": "aprs-smart-turn-time"},
        A(8): {"Channel in Use": "aprs-navitra-in-use", "Group Code": "aprs-navitra-code",
               "Group Mode": "aprs-navitra-group"},
    }
    return m

def v71_map():
    """MCP-2A. "R:" is a group of round option buttons, named by its box;
    "B:label@box" is a check box in the box of that name."""
    return {
        "Audio": {"Beep": "key-beep", "Volume": ["beep-volume", "voice-volume"], "R:External Speaker": "external-speaker-mode",
                  "Announce": "announce", "R:Language": "language", "Speed": "announce-speed",
                  "Playback Repeat": "playback-repeat", "Playback Interval Time [s]": "playback-repeat-interval",
                  "Continuous Recording": "continuous-recording"},
        "TXRX": {"B:A-Band@Weather Alert": "weather-alert-a", "B:B-Band@Weather Alert": "weather-alert-b",
                 "VHF Band AIP": "vhf-aip", "UHF Band AIP": "uhf-aip", "Beat Shift": "beat-shift",
                 "S-Meter SQL Hangup Time [ms]": "squelch-hang-up-time", "Mute Hangup Time [ms]": "mute-hang-up-time",
                 "Time-out Timer [min]": "time-out-timer", "R:Microphone Sensitivity": "microphone-sensitivity",
                 "A-Band S-Meter SQL": "s-meter-squelch-a", "B-Band S-Meter SQL": "s-meter-squelch-b"},
        "Memory": {"Group Link": "memory-group-link", "R:Memory Recall Method": "memory-recall-method"},
        "DTMF": {"R:DTMF Speed": "dtmf-speed", "R:EchoLink Speed": "echolink-speed", "Pause Code Time [ms]": "dtmf-pause",
                 "DTMF Microphone Key Lock": "dtmf-key-lock", "DTMF Hold": "dtmf-hold"},
        "Repeater": {"ID": "remote-id", "Answer back": "answer-back", "Repeater Transmit Hold": "repeater-hold",
                     "Repeater ID": "repeater-id", "Repeater ID Transmit": "repeater-id-transmit",
                     "R:Repeater Mode": "repeater-mode", "Automatic Repeater Offset": "automatic-repeater-offset",
                     "1750 Hz Transmit Hold": "1750-hz-tx-hold"},
        "Aux": {"SQC Output Source": "sqc-output-source", "Automatic PM Store": "auto-pm-store",
                "Scan Resume": "scan-resume-method", "Automatic Power-off [min]": "auto-power-off",
                "PC Port Speed [bps]": "com-port-speed", "Mic Key Lock (16-key Pad)": "microphone-key-lock",
                "Data Speed [bps]": "external-data-speed", "Data Band": "external-data-band",
                "Display Partition Bar": "display-partition-bar", "Backlight Color": "backlight-colour",
                "Automatic Brightness": "automatic-brightness", "Brightness": "display-brightness",
                "Power-on Message": "power-on-message"},
        "PFKey": {"PF1": "pf1-key", "PF2": "pf2-key", "PF1(PF)": "mic-pf1-key", "PF2(MR)": "mic-pf2-key",
                  "PF3(VFO)": "mic-pf3-key", "PF4(CALL)": "mic-pf4-key"},
    }

def controls(txt):
    """page -> [(kind, x, y, value, label, the box it sits in)]"""
    page, raw = None, {}
    for l in txt.splitlines():
        if l.startswith("PAGE "):
            page = l[5:].strip().rstrip(":"); raw[page] = []; continue
        m = re.match(r"(\d+)\|(\d+)\|([^|]*)\|(-?\d+),(-?\d+),(-?\d+),(-?\d+)\|(.*)$", l)
        if m and page:
            raw[page].append((m[3], int(m[4]), int(m[5]), m[8], m[1], m[2]))
    out = {}
    for page, rows in raw.items():
        stat = [(x, y, t.replace(" DIS", "")) for c, x, y, t, *_ in rows if c == "STATIC"]
        box = {h: t.replace(" DIS", "") for c, x, y, t, h, _ in rows if c == "Window"}
        got = out[page] = []
        for c, x, y, t, _, up in rows:
            near = max((s for s in stat if abs(s[1] - y) < 12 and s[0] < x), default=(0, 0, "?"))[2]
            if c == "COMBOBOX":
                q = re.match(r"(.*) sel=(-?\d+)/\d+ items=(.*?)( DIS)?$", t)
                got.append(("C", x, y, q[3].split("~")[int(q[2])] if int(q[2]) >= 0 else None, near, box.get(up, "")))
            elif c == "BUTTON":
                q = re.match(r"(.*?)( DIS)? role=44 on=(\d)", t)
                if q:
                    got.append(("B", x, y, q[3] == "1", q[1], box.get(up, "")))
                q = re.match(r"(.*?)( DIS)? role=45 on=1", t)
                if q:
                    got.append(("R", x, y, q[1], box.get(up, ""), ""))
            elif c == "EDIT":
                got.append(("E", x, y, t.replace(" DIS", ""), near, box.get(up, "")))
    return out

def matched(page, names):
    """our key -> what the page shows for it"""
    rows = sorted(page, key=lambda r: (r[2] // 6, r[1]))
    for name, keys in names.items():
        if name == "edits":
            hit = [r for r in rows if r[0] == "E"]
        else:
            kind, _, plain = name.rpartition(":") if name[1:2] == ":" else ("", "", name)
            plain, _, inside = plain.partition("@")
            hit = [r for r in rows if r[4] == plain and (not kind or r[0] == kind) and (not inside or r[5] == inside)]
        for key, r in zip([keys] if isinstance(keys, str) else keys, hit):
            yield key, r[0], r[3]

def wanted(key, want):
    """Our value as the named control should show it, or None if it has no say."""
    if key == "reply-on":
        return want["aprs-auto-reply"] != "Off"
    if key == "reply-delay":
        v = want["aprs-auto-reply"]
        return None if v == "Off" else v
    if key == "hops":
        return want.get({"New-N Paradigm": "aprs-path-newn-hops", "Relay Paradigm": "aprs-path-relay-hops",
                         "State / Section / Region": "aprs-path-state-hops"}.get(want["aprs-path-type"]))
    if key.startswith("aprs-station-icon/"):
        return want["aprs-station-icon"][int(key[-1])]
    return want.get(key)

def mcp_zone(ours):
    """Our zone as MCP-6A reads it: negative whole hours come out one hour off,
    though it saves the same byte for them that we do."""
    sign, h, m = re.match(r"UTC ([+-])(\d+):(\d+)", ours).groups()
    h = int(h)
    if sign == "-" and m == "00" and h != 14:
        h -= 1
    return f"UTC {sign}{h}", m

def same(key, ours, theirs):
    if isinstance(ours, bool):
        return ours == theirs
    if key == "aprs-position-limit":
        return theirs == (str(ours * 10) if ours else "Off")
    if key == "gps-log-distance":
        return theirs == f"{ours / 100:.2f}"
    return str(ours) == str(theirs)

def main():
    which, d = sys.argv[1], pathlib.Path(sys.argv[2])
    stem = {"g": "kenwood_tmd710g", "v71": "kenwood_tmv71"}[which]
    table = g_map() if which == "g" else v71_map()
    lists, seen, bad, files = {}, {}, [], 0
    for txt in sorted(d.glob(stem + "_[0-9]*.txt")):
        files += 1
        want, pages = json.loads(txt.with_suffix(".json").read_text()), controls(txt.read_text())
        for page, names in table.items():
            for key, kind, shown in matched(pages.get(page, []), names):
                ours = wanted(key, want)
                if ours is None:
                    continue
                seen[key] = seen.get(key, 0) + 1
                if key == "time-zone":
                    minutes = next(r[3] for r in pages[page] if r[4] == "[h]")
                    if (shown, minutes) != mcp_zone(ours):
                        bad.append((txt.stem[-2:], key, ours, f"{shown} {minutes}"))
                elif kind in "CR":
                    lists.setdefault(key, {}).setdefault(str(ours), set()).add(shown)
                elif not same(key, ours, shown):
                    bad.append((txt.stem[-2:], key, ours, shown))
    for key, pairs in lists.items():
        theirs = [t for v in pairs.values() for t in v]
        if None in theirs or len(set(theirs)) != len(theirs) or any(len(v) != 1 for v in pairs.values()):
            bad.append(("list", key, {k: sorted(map(str, v)) for k, v in pairs.items()}, ""))
        if "-v" in sys.argv:
            print(key, "; ".join(f"{k} = {'/'.join(map(str, v))}" for k, v in pairs.items()))
    have = set(want)
    never = sorted(have - set(seen) - {"aprs-auto-reply", "aprs-station-icon", "aprs-path-newn-hops", "aprs-path-relay-hops", "aprs-path-state-hops"})
    print(f"{files} files, {len(seen)} controls compared, {len(bad)} mismatches")
    for b in bad:
        print("  MISMATCH", *b)
    print(len(never), "settings only shown in a grid or window this does not read:", " ".join(never))
    sys.exit(bool(bad))

main()
