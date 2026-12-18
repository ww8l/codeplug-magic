#!/usr/bin/env python3
"""Settings tables and forms for the TM-D710G and TM-V71 (#168, Experimental).

    python3 scripts/kenwood_tmd710_family/gen_settings.py            # check
    python3 scripts/kenwood_tmd710_family/gen_settings.py --write    # rewrite

One parse, both halves: the Rust table and the profile form come from the same
rows, so a form field with no table entry cannot exist. `MU` rows and the APRS
rows start from the TM-D710A's, which were measured on that radio; every other
row is stated here with where it comes from. Nothing here has been measured on
a TM-D710G or a TM-V71.

Grades used in the comments:
  V71map   LA3QMA's memory map and larsks/tm-v71-tools' memory.ksy, both made
           on a TM-V71
  CHIRP    chirp/drivers/tmd710.py's field for the same byte
  MCP      Kenwood's own MCP-2A (TM-V71) or MCP-6A (TM-D710G) shows this setting
           from this byte; found by loading saved files with marked bytes and
           reading the screen. Every other row was then checked the same way.
  default  the byte in a saved image equals the manual's non-trivial default
"""
import json, pathlib, re, sys

ROOT = pathlib.Path(__file__).resolve().parents[2] / "src-tauri" / "src"
DRV = ROOT / "radios" / "kenwood_tmd710"

# ── the TM-D710A's own rows ───────────────────────────────────────────────
def a_mu():
    out = []
    for l in (DRV / "tmd710_settings_table.rs").read_text().splitlines():
        m = re.match(r'\s*TF \{ key: "([^"]+)", label: "([^"]+)", mu: (\d+), menu: Some\("(\d+)"\), kind: (TK::.*?) \},', l)
        if l.strip().startswith("TF {"):
            assert m, l
            out.append((m[1], m[2], int(m[3]), m[4], m[5]))
    assert len(out) == 35
    return out

def a_img():
    out = {}
    for l in (DRV / "tmd710_image_table.rs").read_text().splitlines():
        m = re.match(r'\s*AF \{ key: "([^"]+)", label: "([^"]+)", menu: "(\d+)", win: W::(\w+), off: (0x\w+), kind: (AK::.*?) \},\s+//', l)
        if l.strip().startswith("AF {"):
            assert m, l
            out[m[1]] = (m[2], m[3], m[4], int(m[5], 16), m[6])
    assert len(out) == 60
    return out

# ── menu numbers: the V71's are the A's, the G moved its 5xx to 9xx ───────
G_MENU = {"501": "901", "502": "902", "503": "903", "513": "912", "514": "913",
          "516": "917", "517": "918", "518": "919", "520": "921", "521": "922",
          "527": "928"}

PF = ["WX CH", "Frequency band", "Control", "Monitor", "VGS", "Voice", "Group up", "Menu",
      "Mute", "Shift", "Dual", "Memory to VFO"]
MIC = PF + ["VFO", "MR", "CALL", "MHz", "Tone", "Reverse", "Low", "Lock", "A/B", "Enter", "1750 Hz"]
MIC_G = MIC + ["Message list", "Station list", "New message", "Reply", "Position",
               "Position monitor", "Beacon", "DX", "WXi"]

def labels(names, start=0):
    return "&[" + ", ".join(f'({i + start}, "{n}")' for i, n in enumerate(names)) + "]"

PANEL = labels(PF)[:-1] + ', (22, "1750 Hz")]'

def pf_rows(menus, mic):
    """`MU` p29-p34 are two-digit HEX. LA3QMA's pkeys table, CHIRP's list and the
    factory values of menus 508-511 agree. Front-panel `1750` is 16 in MCP-6A,
    as LA3QMA has it; CHIRP's 0C shows as a blank there."""
    names = [("pf1-key", "PF1 key"), ("pf2-key", "PF2 key"), ("mic-pf1-key", "Microphone PF1 key"),
             ("mic-pf2-key", "Microphone PF2 key"), ("mic-pf3-key", "Microphone PF3 key"),
             ("mic-pf4-key", "Microphone PF4 key")]
    return [(k, l, 28 + i, menus[i], f"TK::Hex {{ labels: {PANEL if i < 2 else labels(mic)} }}")
            for i, (k, l) in enumerate(names)]

def pairs(*p):
    return "AK::Enum { labels: &[" + ", ".join(f'({v}, "{n}")' for v, n in p) + "] }"

def enum(*names):
    return f"AK::Enum {{ labels: {labels(names)} }}"

def text(b, c, pad="FF"):
    return f"AK::Text {{ bytes: {b}, chars: {c}, pad: 0x{pad} }}"

def digits(n, dtmf, exact=False):
    return f"AK::Digits {{ len: {n}, dtmf: {str(dtmf).lower()}, exact: {str(exact).lower()} }}"

# ── image rows: key, label, menu, window, offset, kind, grade ─────────────
def common(g):
    """Global block 0x0000-0x01FF and the PM0 block, the same on both radios."""
    m = {"pwr": "900" if g else "500", "rid": "923" if g else "522", "ans": "924" if g else "523"}
    n = 8 if g else 6
    out = [
        ("power-on-message", "Power-on message", m["pwr"], "Config", 0x0E0, text(8, n), "V71map, CHIRP, default HELLO !!"),
        ("s-meter-squelch-a", "S-meter squelch, band A", "105", "Config", 0x009, "AK::Bool", "V71map, CHIRP"),
        ("s-meter-squelch-b", "S-meter squelch, band B", "105", "Config", 0x015, "AK::Bool", "V71map, CHIRP"),
        ("memory-group-link", "Memory group link", "203", "Config", 0x0F0, digits(10, False), "V71map, CHIRP"),
        ("repeater-mode", "Repeater mode", "403", "Common", 0x1D, enum("Cross band", "Locked TX: A band", "Locked TX: B band"), "CHIRP"),
        ("repeater-hold", "Repeater TX hold", "404", "Common", 0x1E, "AK::Bool", "V71map, CHIRP"),
        ("repeater-id", "Repeater ID", "405", "Common", 0x170, text(12, 12) if g else text(6, 6), "V71map, CHIRP"),
        ("repeater-id-transmit", "Repeater ID transmit", "406", "Common", 0x1F, enum("Off", "Morse", "Voice"), "V71map, CHIRP"),
        ("remote-id", "Remote control ID", m["rid"], "Common", 0x12, digits(3, False, True), "V71map, default 000"),
        ("answer-back", "Remote control answer back", m["ans"], "Common", 0x15, "AK::Bool", "CHIRP, V71 default on"),
    ]
    for i in range(10):
        out.append((f"dtmf-{i}-name", f"DTMF memory {i} name", "301", "Common", 0xD0 + 8 * i, text(8, 8), "V71map, CHIRP"))
        out.append((f"dtmf-{i}-code", f"DTMF memory {i} code", "301", "Common", 0x30 + 16 * i, digits(16, True), "V71map, CHIRP"))
    for i in range(10):
        out.append((f"echolink-{i}-name", f"EchoLink memory {i} name", "204", "Common", 0x120 + 8 * i, text(8, 8), "V71map"))
        out.append((f"echolink-{i}-code", f"EchoLink memory {i} code", "204", "Common", 0x190 + 8 * i, digits(8, True), "V71map"))
    return out

def v71_only():
    return [(f"weather-alert-{b.lower()}", f"Weather alert, band {b}", "110", "Config", o, "AK::Bool", "MCP, CHIRP")
            for b, o in (("A", 0x008), ("B", 0x014))]

def g_mcp():
    """Rows no published source has. All from MCP-6A; labels are its lists."""
    T = lambda n: text(n + 1, n, "00")
    # Hops is the count after WIDE1-1; "none at all" is 7, not 0.
    HOPS = pairs((7, "0"), *((i - 1, str(i)) for i in range(1, 8)))
    zone = lambda q: f"UTC {'-' if q < 0 else '+'}{abs(q) // 4:02}:{abs(q) % 4 * 15:02}"
    A = [
        ("com-port-speed", "COM port speed", "929", 0x601, enum("9600 bps", "19200 bps", "38400 bps", "57600 bps")),
        ("time-zone", "Time zone", "927", 0x600, pairs(*((i, zone(i - 56)) for i in range(113)))),
        ("gps-datum", "GPS datum", "500", 0x500, enum("WGS-84", "Tokyo")),
        ("gps-sbas", "GPS SBAS", "500", 0x501, "AK::Bool"),
        ("gps-pc-output", "GPS data PC output", "500", 0x502, "AK::Bool"),
        *((f"gps-sentence-{n.lower()}", f"NMEA sentence $GP{n}", "501", 0x503, f"AK::Bit {{ bit: {b} }}")
          for n, b in (("GLL", 1), ("GSA", 2), ("GSV", 3), ("VTG", 5), ("ZDA", 6))),
        ("gps-log-overwrite", "Track log overwrite when full", "502", 0x504, "AK::Bool"),
        ("gps-log-method", "Track log record method", "503", 0x505, enum("Time", "Distance", "Beacon")),
        ("gps-log-interval", "Track log interval (seconds)", "503", 0x506, "AK::Uint16 { min: 2, max: 1800 }"),
        ("gps-log-distance", "Track log distance (hundredths of a unit)", "503", 0x508, "AK::Uint16 { min: 1, max: 999 }"),
        ("gps-target-in-use", "Target point in use", "504", 0x569, enum(*"12345")),
    ]
    for i in range(5):
        o = 0x50A + 19 * i
        A += [(f"gps-target-{i + 1}-name", f"Target point {i + 1} name", "504", o, T(8)),
              (f"gps-target-{i + 1}-lat", f"Target point {i + 1} latitude", "504", o + 10, "AK::Target { lon: false }"),
              (f"gps-target-{i + 1}-lon", f"Target point {i + 1} longitude", "504", o + 14, "AK::Target { lon: true }")]
    A += [
        ("aprs-lock", "APRS lock", "600", 0x00B, enum("Off", "Frequency", "Frequency & PTT", "Frequency & TNC", "Frequency & PTT & TNC")),
        ("aprs-com-output", "COM port output", "604", 0x01A, "AK::Bool"),
        ("aprs-position-in-use", "My position channel in use", "605", 0x082, enum(*"12345")),
        ("aprs-status-text-in-use", "Status text in use", "608", 0x08A, enum(*"12345")),
        ("aprs-position-limit", "Position limit (tens of miles or km, 0 is off)", "609", 0x167, "AK::Uint { min: 0, max: 250 }"),
        ("aprs-filter-1way", "Packet filter: 1-way", "609", 0x168, "AK::Bit { bit: 6 }"),
        ("aprs-path-type", "Packet path type", "612", 0x173, enum("New-N Paradigm", "Relay Paradigm", "State / Section / Region", "Others")),
        ("aprs-path-wide11", "New-N path: WIDE1-1", "612", 0x174, "AK::Bool"),
        ("aprs-path-newn-hops", "New-N path: total hops setting", "612", 0x175, HOPS),
        ("aprs-path-relay", "Relay path: RELAY", "612", 0x176, "AK::Bool"),
        ("aprs-path-relay-hops", "Relay path: total hops setting", "612", 0x17D, HOPS),
        ("aprs-path-state", "State path: abbreviation", "612", 0x17E, T(5)),
        ("aprs-path-state-hops", "State path: total hops setting", "612", 0x184, HOPS),
        ("aprs-path-others", "Others path", "612", 0x185, T(79)),
        ("aprs-network", "Network", "613", 0x250, enum("APRS", "ALTNET")),
        ("aprs-altnet", "ALTNET name", "613", 0x251, T(9)),
        ("aprs-digipeat", "Digipeat", "615", 0x263, "AK::Bool"),
        ("aprs-wx-transmit", "Weather station transmit", "616", 0x25F, "AK::Bool"),
        ("aprs-wx-interval", "Weather station transmit interval", "616", 0x260, enum("5 min", "10 min", "30 min", "60 min")),
        ("aprs-uidigi", "UIdigi", "618", 0x267, "AK::Bool"),
        ("aprs-uidigi-aliases", "UIdigi aliases", "618", 0x268, T(39)),
        ("aprs-uiflood", "UIflood", "619", 0x297, "AK::Bool"),
        ("aprs-uiflood-alias", "UIflood alias", "619", 0x298, T(5)),
        ("aprs-uiflood-substitution", "UIflood substitution", "619", 0x29E, enum("ID", "NOID", "FIRST")),
        ("aprs-uitrace", "UItrace", "620", 0x290, "AK::Bool"),
        ("aprs-uitrace-alias", "UItrace alias", "620", 0x291, T(5)),
        *((f"aprs-phrase-{i + 1}", f"User phrase {i + 1}", "621", 0x29F + 33 * i, T(32)) for i in range(8)),
        ("aprs-auto-reply", "Automatic message reply", "622", 0x3A7, enum("Off", "On, no delay", "On, 10 s delay", "On, 30 s delay")),
        ("aprs-auto-reply-text", "Automatic reply text", "622", 0x3A9, T(49)),
        ("aprs-auto-reply-to", "Automatic reply to call sign", "622", 0x3EC, T(9)),
        ("aprs-message-groups", "Message group codes", "623", 0x3F6, T(59)),
        ("aprs-bulletin-groups", "Bulletin group codes", "623", 0x432, T(29)),
        ("aprs-tx-beep", "TX beep", "624", 0x451, "AK::Bool"),
        ("aprs-voice", "APRS voice", "624", 0x452, "AK::Bool"),
        ("aprs-special-call", "Special call", "624", 0x453, T(9)),
        ("aprs-auto-brightness", "Interrupt automatic brightness", "625", 0x45E, "AK::Bool"),
        ("aprs-change-colour", "Interrupt colour change", "625", 0x45F, "AK::Bool"),
        ("aprs-interrupt-time", "Interrupt time", "625", 0x460, pairs((0x80, "3 s"), (0x81, "5 s"), (0x82, "10 s"), (0x83, "Infinite"))),
        ("aprs-speed-unit", "Speed and distance unit", "626", 0x461, enum("mi/h, mile", "km/h, km", "knots, nm")),
        ("aprs-altitude-unit", "Altitude and rain unit", "626", 0x462, enum("feet, inch", "m, mm")),
        ("aprs-position-format", "Position format", "627", 0x464, enum("dd mm.mm", "dd mm ss.s")),
        ("aprs-grid-format", "Grid format", "627", 0x465, enum("Maidenhead Grid", "SAR Grid (CONV)", "SAR Grid (CELL)")),
        ("aprs-navitra-group", "NAVITRA group mode", "628", 0x467, "AK::Bool"),
        ("aprs-navitra-code", "NAVITRA group code", "628", 0x468, text(3, 3, "00")),
        ("aprs-navitra-in-use", "NAVITRA message in use", "629", 0x4D5, enum(*"12345")),
        *((f"aprs-navitra-{i + 1}", f"NAVITRA message {i + 1}", "629", 0x46C + 21 * i, T(20)) for i in range(5)),
        ("aprs-qsy-status", "QSY in status", "632", 0x4E0, "AK::Bool"),
        ("aprs-qsy-tone", "QSY tone and narrow", "632", 0x4E1, "AK::Bool"),
        ("aprs-qsy-shift", "QSY shift and offset", "632", 0x4E2, "AK::Bool"),
    ]
    return [(k, l, m, "AprsG", o, kind, "MCP") for k, l, m, o, kind in A] + [
        ("internal-data-band", "Data band (packet mode)", "930", "Config", 0x17E,
         enum("A band", "B band", "TX A / RX B", "RX A / TX B"), "MCP")]

def g_only():
    out = [
        ("microphone-sensitivity", "Microphone sensitivity", "110", "Common", 0x1A, enum("High", "Medium", "Low"), "CHIRP"),
        ("weather-alert-a", "Weather alert, band A", "111", "Config", 0x008, "AK::Bool", "CHIRP"),
        ("weather-alert-b", "Weather alert, band B", "111", "Config", 0x014, "AK::Bool", "CHIRP"),
        ("weather-alert-scan", "Weather alert scan (minutes)", "112", "Config", 0x17F, enum("Off", "15", "30", "60"), "CHIRP, G manual's list"),
        ("display-contrast", "Display contrast", "904", "Config", 0x17B, enum(*[str(i) for i in range(1, 17)]), "CHIRP"),
        ("display-reversal", "Positive / negative display", "905", "Config", 0x17C, enum("Positive", "Negative"), "CHIRP"),
        ("scan-time-resume", "Time-operated resume time (seconds)", "914", "Config", 0x180, enum(*[str(i) for i in range(1, 11)]), "CHIRP"),
        ("scan-carrier-resume", "Carrier-operated resume time (seconds)", "915", "Config", 0x181, enum(*[str(i) for i in range(1, 11)]), "CHIRP"),
        ("visual-scan-channels", "Visual scan channels", "916", "Config", 0x17D, enum("31", "61", "91", "181"), "CHIRP, G manual's counts"),
    ]
    A = a_img()
    def shift(key, by, menu=None, kind=None, grade="A row, bracketed by default bytes"):
        l, mn, win, off, k = A[key]
        assert win == "Aprs"
        out.append((key, l, menu or mn, "AprsG", off + by, kind or k, grade))
    # The G's block is the A's with bytes inserted. Each group below lies between
    # two bytes of the radio-written image that hold a non-zero factory default
    # at the same shift, so nothing can have been inserted inside it. Rows with
    # no such bracket were placed by reading Kenwood's MCP-6A instead.
    shift("aprs-my-callsign", 0, grade="default NOCALL")
    shift("aprs-beacon-type", 0, grade="MCP")
    for k in ("aprs-data-band", "aprs-data-speed", "aprs-dcd-sense", "aprs-filter-weather",
              "aprs-filter-mobile", "aprs-filter-navitra", "aprs-filter-digi",
              "aprs-filter-object", "aprs-filter-others"):
        shift(k, 1, grade="MCP")
    shift("aprs-rx-beep", 0x100, grade="MCP")
    shift("aprs-tx-delay", 1, grade="default 200 ms")
    shift("aprs-gps-baud", 1, grade="default 4800")
    for k in ("aprs-gps-input", "aprs-gps-output", "aprs-waypoint-format"):
        shift(k, 1)
    shift("aprs-waypoint-name", 1, grade="default 6-char")
    shift("aprs-waypoint-output", 1)
    for i in range(1, 6):
        for p in ("name", "lat", "lon"):
            fine = None if p == "name" else f"AK::FineLatLon {{ lon: {str(p == 'lon').lower()} }}"
            shift(f"aprs-position-{i}-{p}", 1, kind=fine,
                  grade="stride held by the west-longitude default in every record; MCP, ten-thousandths unlike the A")
    shift("aprs-speed-info", 1, grade="default on")
    shift("aprs-altitude-info", 1, grade="default on")
    shift("aprs-position-ambiguity", 1)
    shift("aprs-position-comment", 1)
    for i in range(1, 6):
        shift(f"aprs-status-text-{i}", 1)
        shift(f"aprs-status-text-{i}-rate", 1)
    shift("aprs-station-icon", 1, grade="default \\\\K")
    shift("aprs-beacon-method", 1, kind=enum("Manual", "PTT", "Auto", "SmartBeaconing"), grade="bracketed; index 3 is the one entry the G adds")
    shift("aprs-beacon-interval", 1, grade="default 3 min")
    shift("aprs-decay-algorithm", 1, grade="default on")
    shift("aprs-proportional-pathing", 1, grade="default on")
    shift("aprs-voice-alert", 0x7C, kind=enum("Off", "On", "RX only"), grade="next to the 100.0 Hz default; index 2 is the one entry the G adds")
    shift("aprs-voice-alert-ctcss", 0x7C, grade="default 100.0 Hz")
    shift("aprs-ui-check-time", 0x7C, grade="default 28")
    shift("aprs-interrupt-display-area", 0x101, grade="default Entire always")
    shift("aprs-temperature-unit", 0x101)
    for k, l, off, lo, hi in (
        ("low-speed", "SmartBeaconing low speed", 0x4D8, 2, 30),
        ("high-speed", "SmartBeaconing high speed", 0x4D9, 2, 90),
        ("slow-rate", "SmartBeaconing slow rate (minutes)", 0x4DA, 1, 100),
        ("fast-rate", "SmartBeaconing fast rate (seconds)", 0x4DB, 10, 180)):
        out.append((f"aprs-smart-{k}", l, "630", "AprsG", off, f"AK::Uint {{ min: {lo}, max: {hi} }}", "default 5/70/30/120 in the manual's order"))
    for k, l, off, lo, hi in (
        ("turn-angle", "SmartBeaconing turn angle (degrees)", 0x4DC, 5, 90),
        ("turn-slope", "SmartBeaconing turn slope (10 degrees/speed)", 0x4DD, 1, 255),
        ("turn-time", "SmartBeaconing turn time (seconds)", 0x4DE, 5, 180)):
        out.append((f"aprs-smart-{k}", l, "631", "AprsG", off, f"AK::Uint {{ min: {lo}, max: {hi} }}", "default 28/26/30 in the manual's order"))
    out += [
        ("sky-commander", "Sky Command commander call sign", "700", "AprsG", 0x660, text(10, 9, "00"), "CHIRP, default NOCALL"),
        ("sky-transporter", "Sky Command transporter call sign", "701", "AprsG", 0x66A, text(10, 9, "00"), "CHIRP, default NOCALL"),
        ("sky-tone", "Sky Command tone frequency", "702", "AprsG", 0x674, "AK::Ctcss", "CHIRP, default 88.5 Hz"),
    ]
    return out + g_mcp()

# ── form layout: menu range, heading, group ───────────────────────────────
SECTIONS = [
    ("Audio and Voice", "Sounds", range(0, 10)),
    ("Receive and Transmit", "Transmit & Receive", range(100, 200)),
    ("Memory", "Memory & VFO", [201, 203]),
    ("DTMF", "DTMF & Signaling", range(300, 400)),
    ("EchoLink", "DTMF & Signaling", [204, 205]),
    ("Repeater", "Transmit & Receive", range(400, 500)),
    ("GPS", "GPS", []),
    ("Display", "Display", [500, 501, 502, 503, 527, 900, 901, 902, 903, 904, 905, 928]),
    ("Keys", "Keys", [*range(507, 514), *range(906, 913)]),
    ("Scan", "Scan", [514, 913, 914, 915, 916]),
    ("Auxiliary", "General", [516, 521, 917, 922, 927]),
    ("Data and Remote Control", "Connections", [517, 518, 520, 522, 523, 918, 919, 921, 923, 924, 929, 930]),
    ("APRS Basic", "APRS", [600]),
    ("APRS Internal TNC", "APRS", [601]),
    ("APRS GPS and Waypoints", "APRS", [602, 603, 604]),
    ("APRS My Position", "APRS", [605]),
    ("APRS Beacon Information", "APRS", [606, 607]),
    ("APRS Status Text", "APRS", [608]),
    ("APRS Packet Filter", "APRS", [609]),
    ("APRS Beacon Transmission", "APRS", [610, 611, 612, 613, 632]),
    ("APRS SmartBeaconing", "APRS", [630, 631]),
    ("APRS Voice Alert and Weather Station", "APRS", [614, 616]),
    ("APRS Digipeater", "APRS", [615, 617, 618, 619, 620]),
    ("APRS Messages", "APRS", [621, 622, 623]),
    ("APRS Display and Sound", "APRS", [624, 625, 626, 627]),
    ("APRS NAVITRA", "APRS", [628, 629]),
    ("Sky Command", "APRS", range(700, 704)),
]
PLACEHOLDER = {"lat": "N 40 29.240", "lon": "W 104 55.840", "symbol": "/-"}

def ctcss():
    body = re.search(r"TONES_DHZ: \[u16; 42\] = \[(.*?)\];", (DRV / "tone.rs").read_text(), re.S)[1]
    return [f"{int(x) // 10}.{int(x) % 10} Hz" for x in re.findall(r"\d+", body)]

def control(key, label, menu, kind):
    e = {"key": key, "label": f"{label} (Menu {menu})"}
    name = re.match(r"[AT]K::(\w+)", kind)[1]
    num = lambda f: int(re.search(rf"\b{f}: (\d+)", kind)[1])
    if name in ("Bool", "Bit"):
        e["type"] = "boolean"
    elif name in ("Enum", "Hex"):
        e |= {"type": "select", "options": re.findall(r'\(\d+, "([^"]+)"\)', kind)}
    elif name in ("Uint", "Uint16"):
        e |= {"type": "integer", "min": num("min"), "max": num("max")}
    elif name == "Text":
        e |= {"type": "text", "max_length": num("chars")}
    elif name == "Digits":
        e |= {"type": "text", "max_length": num("len")}
        if "exact: true" in kind:
            e["placeholder"] = "0" * num("len")
    elif name == "Ctcss":
        e |= {"type": "select", "options": ctcss()}
    elif name == "Symbol":
        e |= {"type": "text", "max_length": 2, "placeholder": PLACEHOLDER["symbol"]}
    elif name in ("LatLon", "FineLatLon", "Target"):
        e |= {"type": "text", "max_length": 12 if name == "LatLon" else 13, "placeholder": PLACEHOLDER["lon" if "true" in kind else "lat"]}
    else:
        raise SystemExit(f"{key}: unclassifiable kind {kind}")
    return e

def form(mu, img, g=False):
    rows = [(int(m), control(k, l, m, kind)) for k, l, _, m, kind in mu]
    rows += [(int(m), control(k, l, m, kind)) for k, l, m, _, _, kind, _ in img]
    out, placed = [], 0
    for title, group, menus in SECTIONS:
        if g and title in ("GPS", "Display"):  # the G gave 500-504 to its GPS
            menus = range(500, 505) if title == "GPS" else [m for m in menus if m >= 900]
        hit = sorted((r for r in rows if r[0] in menus), key=lambda r: r[0])
        if hit:
            out.append({"key": "section-" + title.lower().replace(" ", "-"), "label": title,
                        "type": "section", "group": group})
            out += [e for _, e in hit]
            placed += len(hit)
    assert placed == len(rows), "a menu is in no section, or in two"
    keys = [e["key"] for e in out]
    assert len(set(keys)) == len(keys), "duplicate key"
    return out

HEAD = "// GENERATED by scripts/kenwood_tmd710_family/gen_settings.py. Do not edit; the\n" \
       "// grades are explained there. Nothing here was measured on this radio.\n"

def mu_table(name, mu):
    return HEAD + f"pub(crate) const {name}: &[TF] = &[\n" + "".join(
        f'    TF {{ key: "{k}", label: "{l}", mu: {i}, menu: Some("{m}"), kind: {kind} }},\n'
        for k, l, i, m, kind in mu) + "];\n"

def img_table(name, img):
    return HEAD + f"pub(crate) const {name}: &[AF] = &[\n" + "".join(
        f'    AF {{ key: "{k}", label: "{l}", menu: "{m}", win: W::{w}, off: 0x{o:03X}, kind: {kind} }}, // {g}\n'
        for k, l, m, w, o, kind, g in img) + "];\n"

def main():
    A = a_mu()
    v_mu = sorted(A + pf_rows(["507", "508", "509", "510", "511", "512"], MIC), key=lambda r: r[2])
    g_mu = sorted([(k, l, i, G_MENU.get(m, m), kind) for k, l, i, m, kind in A]
                  + pf_rows(["906", "907", "908", "909", "910", "911"], MIC_G), key=lambda r: r[2])
    v_img, g_img = common(False) + v71_only(), common(True) + g_only()
    files = {
        DRV / "tmv71_settings_table.rs": mu_table("TMV71_SETTINGS_FIELDS", v_mu),
        DRV / "tmd710g_settings_table.rs": mu_table("TMD710G_SETTINGS_FIELDS", g_mu),
        DRV / "tmv71_image_table.rs": img_table("TMV71_IMAGE_FIELDS", v_img),
        DRV / "tmd710g_image_table.rs": img_table("TMD710G_IMAGE_FIELDS", g_img),
        ROOT / "tmv71_settings_schema.json": json.dumps(form(v_mu, v_img), indent=2) + "\n",
        ROOT / "tmd710g_settings_schema.json": json.dumps(form(g_mu, g_img, True), indent=2) + "\n",
    }
    bad = []
    for path, body in files.items():
        if "--write" in sys.argv:
            path.write_text(body)
        elif not path.exists() or path.read_text() != body:
            bad.append(path.name)
    print(f"TM-V71 {len(v_mu)} MU + {len(v_img)} image; TM-D710G {len(g_mu)} MU + {len(g_img)} image")
    if bad:
        sys.exit("OUT OF SYNC, rerun with --write: " + ", ".join(bad))

main()
