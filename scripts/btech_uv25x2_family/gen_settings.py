#!/usr/bin/env python3
"""Generate the UV-25X2 / KT8900 family's settings tables and form schemas (#168).

One source for both ends: CHIRP's `chirp/drivers/btech.py`, run headless and
MEASURED rather than read. Every list, switch and number is set through CHIRP one
option at a time with its byte filled 0x00 and then 0xFF; the bits that do not
depend on the fill are the setting's own, and their value is what the option
stores. Text and frequency fields are located the same way. `vendor.py` then
applies what the makers' programmers say differently. Anything that cannot be
classified stops the run.

    CHIRP_SRC=<chirp checkout> python3.12 -I scripts/btech_uv25x2_family/gen_settings.py

Emits src-tauri/src/radios/btech_uv25x2/settings_table.rs and
src-tauri/src/btech_uv25x2/<first model>.json. Evidence in
docs/radios/btech-uv25x2-family.md was taken at CHIRP 7dd6b67.
"""
import json, multiprocessing, os, re, sys
from pathlib import Path

CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap
from chirp.settings import RadioSetting, RadioSettingGroup, RadioSettings, RadioSettingValueList, \
    RadioSettingValueBoolean, RadioSettingValueInteger, RadioSettingValueString, RadioSettingValueFloat
from chirp.drivers import btech as m
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vendor  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/btech_uv25x2/settings_table.rs'
SCHEMAS = ROOT / 'src-tauri/src/btech_uv25x2'
IMAGES = Path(CHIRP_SRC) / 'tests/images'
IMAGE_LEN = 0x4000
UPLOAD_END = 0x3100

# CHIRP has no KT8900 image; the MINI-8900 has the same map (CHIRP's own class).
MODELS = [
    ('btech_uv25x2', 'UV25X2', 'BTECH_UV-25X2.img'),
    ('btech_uv25x2g2', 'UV25X2_G2', 'BTECH_UV-25X2_G2.img'),
    ('btech_uv25x4', 'UV25X4', 'BTECH_UV-25X4.img'),
    ('btech_uv25x4g2', 'UV25X4_G2', 'BTECH_UV-25X4_G2.img'),
    ('btech_uv50x2', 'UV50X2', 'BTECH_UV-50X2.img'),
    ('btech_uv50x2g2', 'UV50X2_G2', 'BTECH_UV-50X2_G2.img'),
    ('qyt_kt7900d', 'KT7900D', 'QYT_KT7900D.img'),
    ('qyt_kt8900d', 'KT8900D', 'QYT_KT8900D.img'),
    ('qyt_kt8900', 'KT9800', 'WACCOM_MINI-8900.img'),
    ('waccom_mini8900', 'MINI8900', 'WACCOM_MINI-8900.img'),
]

# section key -> (heading, SETTINGS_GROUPS tab)
SECTIONS = {
    'general': ('General', 'General'),
    'display': ('Display', 'Display'),
    'colors': ('Colors', 'Display'),
    'message': ('Power-On Message', 'Display'),
    'sounds': ('Sounds', 'Sounds'),
    'fm': ('FM Radio Presets', 'Sounds'),
    'txrx': ('Transmit & Receive', 'Transmit & Receive'),
    'memory': ('Memory & VFO', 'Memory & VFO'),
    'vfoa': ('VFO A', 'Memory & VFO'),
    'vfob': ('VFO B', 'Memory & VFO'),
    'vfoc': ('VFO C', 'Memory & VFO'),
    'vfod': ('VFO D', 'Memory & VFO'),
    'scan': ('Scan', 'Scan'),
    'signal': ('Signaling', 'DTMF & Signaling'),
    'codes': ('DTMF Codes', 'DTMF & Signaling'),
    'control': ('DTMF Remote Control', 'DTMF & Signaling'),
    'keys': ('Keys', 'Keys'),
}

# setting (without its CHIRP struct) -> (section, label); label None = CHIRP's.
FORM = {
    'apo': ('general', 'Auto Power Off'), 'langua': ('general', 'Language'),
    'emctp': ('general', 'Alarm Type'), 'emcch': ('general', 'Alarm Channel'),
    'abr': ('display', 'Backlight Time'), 'camdf': ('display', 'Display A Shows'),
    'cbmdf': ('display', 'Display B Shows'), 'ccmdf': ('display', 'Display C Shows'),
    'cdmdf': ('display', 'Display D Shows'), 'txdisp': ('display', 'Transmit Display'),
    'wtled': ('display', 'Standby Backlight Color'), 'rxled': ('display', 'Receive Backlight Color'),
    'txled': ('display', 'Transmit Backlight Color'), 'ponmsg': ('display', 'Power-On Display'),
    'mainfc': ('colors', 'Main Text'), 'mainbc': ('colors', 'Main Background'),
    'menufc': ('colors', 'Menu Text'), 'menubc': ('colors', 'Menu Background'),
    'stafc': ('colors', 'Top Status Text'), 'stabc': ('colors', 'Top Status Background'),
    'sigfc': ('colors', 'Bottom Status Text'), 'sigbc': ('colors', 'Bottom Status Background'),
    'rxfc': ('colors', 'Receiving Text'), 'txfc': ('colors', 'Transmitting Text'),
    'beep': ('sounds', 'Key Beep'), 'earpho': ('sounds', 'Earphone Output'),
    'tmr': ('txrx', 'Multi-Receive (TMR)'), 'tmr15': ('txrx', 'Multi-Receive (TMR)'), 'tmrmr': ('txrx', 'TMR Return Time'),
    'tmrtx': ('txrx', 'Transmit in TMR'), 'tdr': ('txrx', 'Dual Watch (TDR)'),
    'tdrab': ('txrx', 'TDR Return Time'), 'sql': ('txrx', 'Squelch'), 'tot': ('txrx', 'Time-Out Timer'),
    'bcl': ('txrx', None), 'mgain': ('txrx', 'Microphone Gain'), 'skiptx': ('txrx', 'Skip TX'),
    'ste': ('txrx', 'Squelch Tail Elimination'), 'rpste': ('txrx', 'Repeater Tail Elimination'),
    'rptdl': ('txrx', 'Repeater Tail Delay'), 'reps': ('txrx', 'Repeater Tone Burst'),
    'repm': ('txrx', 'Relay Condition'),
    'sync': ('memory', 'Display Sync'), 'dispab': ('memory', 'Selected Display'),
    'vfomr': ('memory', 'Work Mode'),
    'vfomra': ('vfoa', 'Display A Work Mode'), 'vfomrb': ('vfob', 'Display B Work Mode'),
    'vfomrc': ('vfoc', 'Display C Work Mode'), 'vfomrd': ('vfod', 'Display D Work Mode'),
    'mrcha': ('vfoa', 'Display A Channel'), 'mrchb': ('vfob', 'Display B Channel'),
    'mrchc': ('vfoc', 'Display C Channel'), 'mrchd': ('vfod', 'Display D Channel'),
    'screv': ('scan', 'Scan Resume'), 'scmode': ('scan', 'Scan Mode'), 'scadd': ('scan', None),
    'prisc': ('scan', 'Priority Scan'), 'prich': ('scan', 'Priority Channel'),
    'dtmfst': ('signal', 'DTMF Sidetone'), 'pttid': ('signal', 'PTT-ID'), 'pttlt': ('signal', 'PTT-ID Delay'),
    'sigbp': ('signal', 'Signal Beep'), 'ringt': ('signal', 'Ring Time'), 'anil': ('signal', 'ANI ID Length'),
    'dtmfg': ('signal', 'DTMF Gain'), 'dtmfspeed_on': ('signal', 'DTMF On Time'),
    'dtmfspeed_off': ('signal', 'DTMF Off Time'),
    'ani': ('signal', None), 'bot': ('signal', None), 'eot': ('signal', None),
    'keylock': ('keys', 'Keypad Lock'), 'autolk': ('keys', None), 'autolk4': ('keys', None),
    'menuen': ('keys', None), 'reseten': ('keys', None), 'vfomren': ('keys', None), 'fmen': ('keys', None),
    'mastervice': ('control', 'Accept Vice ID Too'), 'masterid': ('control', 'Master ID'),
    'viceid': ('control', 'Vice ID'),
    'minspection': ('control', 'Master May Inspect'), 'mmonitor': ('control', 'Master May Monitor'),
    'mstun': ('control', 'Master May Stun'), 'mkill': ('control', 'Master May Kill'),
    'mrevive': ('control', 'Master May Revive'),
    'vinspection': ('control', 'Vice May Inspect'), 'vmonitor': ('control', 'Vice May Monitor'),
    'vstun': ('control', 'Vice May Stun'), 'vkill': ('control', 'Vice May Kill'),
    'vrevive': ('control', 'Vice May Revive'),
    'inspection': ('control', 'Inspection Code'), 'alarmcode': ('control', 'Alarm Code'),
    'kill': ('control', 'Kill Code'), 'monitor': ('control', 'Monitor Code'), 'stun': ('control', 'Stun Code'),
    'revive': ('control', 'Revive Code'), 'groupcode': ('control', 'Group Code'),
    'spacecode': ('control', 'Separator Code'), 'resettime': ('control', 'Decoder Reset Time'),
    'delayproctime': ('control', 'Response Delay'),
}
# One byte, another meaning: (setting, models, label, section).
RELABEL = [
    ('settings.apo', vendor.MONO, 'Time-Out Warning', 'txrx'),
    ('settings.langua', vendor.GEN2, 'VOX', 'txrx'),
]
VFO_LABEL = {'freq': 'Frequency', 'shiftd': 'Shift', 'offset': 'Offset', 'power': 'Power', 'wide': 'Bandwidth',
             'step': 'Step', 'optsig': 'Optional Signal', 'spmute': 'Speaker Opens On', 'scode': 'PTT-ID Code',
             'scramble': 'Scrambler', 'rxtone': 'RX Tone', 'txtone': 'TX Tone'}
VFO_ORDER = ['vfomr', 'mrch', 'freq', 'shiftd', 'offset', 'rxtone', 'txtone', 'power', 'wide', 'step', 'scode',
             'optsig', 'spmute', 'scramble']


def place(model, key, own_label=None):
    """(section, label) of a setting."""
    for k, models, label, section in RELABEL:
        if key == k and model in models:
            return section, label
    if mt := re.fullmatch(r'vfo\.([a-d])\.(\w+)', key):
        return 'vfo' + mt[1], f'VFO {mt[1].upper()} {VFO_LABEL[mt[2]]}'
    if mt := re.fullmatch(r'poweron_msg\.line(\d)', key):
        return 'message', 'Standby Text' if mt[1] == '8' else f'Line {mt[1]}'
    if mt := re.fullmatch(r'fm_presets_(\d+)(_freq)?', key):
        return 'fm', f'Preset {mt[1]} (MHz)' if mt[2] else f'Preset {mt[1]} Name'
    if mt := re.fullmatch(r'dtmf_code_(\d+)_code', key):
        return 'codes', f'Code {mt[1]}'
    section, label = FORM.get(key.split('.')[-1]) or sys.exit(f'no place on the form for {key}')
    return section, label or own_label or sys.exit(f'no label for {key}')


def walk(g):
    for el in g:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


def radio(cls, data):
    r = cls(None)
    r._mmap = memmap.MemoryMapBytes(bytes(data))
    r.process_mmap()
    return r


def written(r, data, s, value):
    """The image after CHIRP stores `value` for setting `s`, alone, over `data`."""
    r._mmap[0] = bytes(data)
    s.value.set_value(value)
    r.set_settings(RadioSettings(RadioSettingGroup('one', 'one', s)))
    return r.get_mmap().get_packed()


def touched(r, base, s, values):
    """Every byte some value changes over a copy with all CHIRP uploads 0x00, or 0xFF.
    What is above (the band limits, which CHIRP checks a VFO against) stays."""
    out = set()
    for fill in (0x00, 0xFF):
        b = bytes([fill]) * UPLOAD_END + bytes(base[UPLOAD_END:])
        for v in values:
            out |= {j for j, (x, y) in enumerate(zip(written(r, b, s, v), b)) if x != y}
    r._mmap[0] = bytes(base)
    return out


def measure(r, base, name, s, options):
    at = touched(r, base, s, options)
    if len(at) != 1:
        sys.exit(f'{name}: touches {[hex(t) for t in sorted(at)]}, not one byte')
    at = at.pop()
    res = []
    for fill in (0x00, 0xFF):
        b = bytearray(base)
        b[at] = fill
        res.append([written(r, b, s, o)[at] for o in options])
    r._mmap[0] = bytes(base)
    mask = 0xFF
    for a, b in zip(*res):
        mask &= ~(a ^ b) & 0xFF
    values = [v & mask for v in res[0]]
    if len(set(values)) != len(values):
        sys.exit(f'{name}: options share a stored value {values}')
    return at, mask, values


def span(r, base, name, s, value, length):
    """Where a text or number field sits: `length` consecutive bytes."""
    at = sorted(touched(r, base, s, [value]))
    if at != list(range(at[0], at[0] + length)):
        sys.exit(f'{name}: touches {[hex(t) for t in at]}, not {length} bytes in a row')
    if at[-1] >= UPLOAD_END:
        sys.exit(f'{name}: 0x{at[0]:04X} is past what CHIRP uploads')
    return at[0]


def tone_options():
    return (['Off'] + [f'{t}Hz' for t in m.TONES]
            + [f'D{c:03d}N' for c in m.DTCS] + [f'D{c:03d}I' for c in m.DTCS])


def hexes(values):
    return ', '.join(f'0x{x:02X}' for x in values)


def measure_model(args):
    """One model's table entries, select labels, withheld settings and form."""
    model, cls_name, img = args
    layout = 'COLOR' if model in vendor.COLOR else 'MONO'
    entries, labels, withheld = [], [], []

    def put(key, entry):
        entries.append((key, entry))

    cls = getattr(m, cls_name)
    base = (IMAGES / img).read_bytes()[:IMAGE_LEN]
    fields = {s: [] for s in SECTIONS}
    r = radio(cls, base)

    def add(key, f, label=None):
        section, label = place(model, key, label)
        fields[section].append({'key': key, 'label': label} | f)

    for s in walk(r.get_settings()):
        name, v = s.get_name(), s.value
        if why := vendor.withheld(model, name):
            withheld.append((why, name))
            continue
        if model in vendor.REPLACED.get(name, ()):
            continue
        if name.endswith('.freq') and name.startswith('vfo.'):
            put(name, ('Kind::VfoFreq', span(r, base, name, s, '146.52', 8), 8))
            add(name, {'type': 'text', 'max_length': 10, 'placeholder': '146.52'})
        elif name.endswith('.offset'):
            put(name, ('Kind::VfoOffset', span(r, base, name, s, '0.6', 6), 6))
            add(name, {'type': 'text', 'max_length': 10, 'placeholder': '0.6'})
        elif name.startswith('fm_presets') and isinstance(v, RadioSettingValueFloat):
            put(name, ('Kind::FmFreq', span(r, base, name, s, 101.1, 8), 8))
            add(name, {'type': 'text', 'max_length': 6, 'placeholder': '101.1'})
        elif name.startswith(('fm_presets', 'poweron_msg')):
            n = v.maxlength
            put(name, ('Kind::Text', span(r, base, name, s, 'ABCDEFGH'[:n], n), n))
            add(name, {'type': 'text', 'max_length': n})
        elif isinstance(v, RadioSettingValueString):  # what is left is DTMF
            if v.maxlength != 16:
                sys.exit(f'{name}: a {v.maxlength}-character text of no known kind')
            at = span(r, base, name, s, '1', 16)
            got = written(r, base, s, '0123456789ABCD*#')[at:at + 16]
            if got != bytes([0x0A, 1, 2, 3, 4, 5, 6, 7, 8, 9, 0x0D, 0x0E, 0x0F, 0, 0x0B, 0x0C]):
                sys.exit(f'{name}: digits stored as {got.hex()}')
            r._mmap[0] = base
            put(name, ('Kind::Dtmf', at, 16))
            add(name, {'type': 'text', 'max_length': 16})
        elif isinstance(v, RadioSettingValueBoolean):
            at, mask, values = measure(r, base, name, s, [False, True])
            put(name, (f'Kind::Choice {{ mask: 0x{mask:02X}, values: &[{hexes(values)}] }}', at, 1))
            add(name, {'type': 'boolean'})
        elif isinstance(v, RadioSettingValueInteger) and v.get_max() > 30:
            lo, hi = v.get_min(), v.get_max()
            at, mask, values = measure(r, base, name, s, list(range(lo, hi + 1)))
            if mask != 0xFF or values != list(range(lo, hi + 1)):
                sys.exit(f'{name}: not a plain number')
            put(name, (f'Kind::Number {{ min: {lo}, max: {hi} }}', at, 1))
            add(name, {'type': 'integer', 'min': lo, 'max': hi})
        else:
            if isinstance(v, RadioSettingValueInteger):
                opts = list(range(v.get_min(), v.get_max() + 1))
            elif isinstance(v, RadioSettingValueList):
                opts = list(v.get_options())
            else:
                sys.exit(f'{model}: {name} ({type(v).__name__}) cannot be classified')
            at, mask, values = measure(r, base, name, s, opts)
            pairs = [(str(l), o) for l, o in vendor.options(model, name, opts)]
            if len({l for l, _ in pairs}) != len(opts):
                sys.exit(f'{name}: {len(opts)} options, {pairs}')
            stored = dict(zip(opts, values))
            key = vendor.key(model, name)
            labels.append((key, at, mask, [(l, stored[o]) for l, o in pairs]))
            add(key, {'type': 'select', 'options': [l for l, _ in pairs]})

    for k, label, typ, opts, at, ln, kind, models in vendor.EXTRA:
        if model not in models:
            continue
        put(k, (kind, at, ln))
        f = {'type': typ}
        if opts:
            f['options'] = opts
        if typ == 'text':
            f['max_length'] = ln
        add(k, f, label)
    for k, label, at in vendor.vfo_tones(model):
        put(k, ('Kind::Tone', at, 2))
        add(k, {'type': 'select', 'options': tone_options()})
    for letter in 'abcd':
        fields['vfo' + letter].sort(key=lambda f: VFO_ORDER.index(
            f['key'].split('.')[-1] if f['key'].startswith('vfo.') else f['key'].split('.')[-1][:-1]))
    schema = []
    for sec, (heading, group) in SECTIONS.items():
        if fields[sec]:
            schema.append({'key': f'section-{sec}', 'label': heading, 'type': 'section', 'group': group})
            schema.extend(fields[sec])
    return layout, entries, labels, withheld, schema


def main():
    tables, labels, per_model = {'COLOR': {}, 'MONO': {}}, {'COLOR': {}, 'MONO': {}}, []
    withheld = {}
    # Models are independent of each other; half the cores keeps the machine usable.
    with multiprocessing.get_context('fork').Pool(max(1, (os.cpu_count() or 2) // 2)) as pool:
        results = pool.map(measure_model, MODELS, chunksize=1)
    for (model, _, _), (layout, entries, selects, held, schema) in zip(MODELS, results):
        per_model.append((model, schema))
        for key, entry in entries:
            # One entry per key and map: models may offer fewer options, never other bits.
            if tables[layout].setdefault(key, entry) != entry:
                sys.exit(f'{key}: {tables[layout][key]} on one model, {entry} on {model}')
        for key, at, mask, pairs in selects:
            row = labels[layout].setdefault(key, (at, mask, {}))
            if row[:2] != (at, mask):
                sys.exit(f'{key}: 0x{at:04X}/{mask:02X} on {model}, {row[:2]} elsewhere')
            for l, x in pairs:
                if row[2].setdefault(l, x) != x:
                    sys.exit(f'{key}: "{l}" stores two values')
        for why, name in held:
            withheld.setdefault(why, {}).setdefault(model, []).append(name)

    # A select's stored values go in the table BY LABEL, so a model that offers
    # fewer or relabelled options cannot shift another's indexes.
    for layout, rows in labels.items():
        for name, (at, mask, by) in rows.items():
            pairs = ', '.join(f'({json.dumps(l)}, 0x{x:02X})' for l, x in
                              sorted(by.items(), key=lambda p: (p[1], p[0])))
            tables[layout][name] = (f'Kind::Label {{ mask: 0x{mask:02X}, values: &[{pairs}] }}', at, 1)

    SCHEMAS.mkdir(exist_ok=True)
    files = {}
    for model, schema in per_model:
        files.setdefault(json.dumps(schema, indent=1) + '\n', model)
    for old in SCHEMAS.glob('*.json'):
        old.unlink()
    for text, model in files.items():
        (SCHEMAS / f'{model}.json').write_text(text)

    def rows(layout):
        return ''.join(f'    Field {{ key: "{k}", at: 0x{at:04X}, len: {ln}, kind: {rust} }},\n'
                       for k, (rust, at, ln) in sorted(tables[layout].items(), key=lambda kv: (kv[1][1], kv[0])))

    TABLE.parent.mkdir(exist_ok=True)
    TABLE.write_text(f'''//! UV-25X2 / KT8900 family settings tables — GENERATED by
//! `scripts/btech_uv25x2_family/gen_settings.py`, do not edit.
//!
//! Every setting any model in the family offers, measured by driving CHIRP's
//! `btech.py` (7dd6b67) one option at a time, then corrected from the makers' own
//! programmers (`vendor.py`). The color and mono radios number their menus
//! differently, so each has its own table. Which keys a model has, and each
//! select's options, are in its form schema (`src-tauri/src/btech_uv25x2/`),
//! generated in the same run.
//!
//! {len(tables['COLOR'])} keys on the color map, {len(tables['MONO'])} on the mono one.

/// How a field is stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {{
    /// One byte; the bits in `mask` hold `values[i]` for option `i` (a switch
    /// is options false, true). Every other bit is left as read.
    Choice {{ mask: u8, values: &'static [u8] }},
    /// One byte; the bits in `mask` hold the value paired with the option's label.
    Label {{ mask: u8, values: &'static [(&'static str, u8)] }},
    /// One byte holding the number itself.
    Number {{ min: u8, max: u8 }},
    /// Eight bytes, one decimal digit each, the frequency in units of 10 Hz.
    VfoFreq,
    /// Six bytes, one decimal digit each, the offset in kHz.
    VfoOffset,
    /// As `VfoFreq`, for a broadcast station; all zero is an empty preset.
    FmFreq,
    /// Two bytes, little-endian: a memory's CTCSS / DCS code.
    Tone,
    /// DTMF digits, padded 0xFF.
    Dtmf,
    /// Characters, padded with spaces.
    Text,
}}

/// One setting.
pub(crate) struct Field {{
    /// CHIRP's setting name, which is also the form schema's key.
    pub key: &'static str,
    /// Image offset, which is the radio address.
    pub at: usize,
    /// Bytes.
    pub len: usize,
    pub kind: Kind,
}}

/// The color radios: UV-25X2, UV-25X4, UV-50X2, KT7900D and KT8900D.
pub(crate) const COLOR: &[Field] = &[
{rows('COLOR')}];

/// The mono radios: KT8900 and MINI-8900.
pub(crate) const MONO: &[Field] = &[
{rows('MONO')}];
''')
    for text, k in files.items():
        users = [a for a, s in per_model if json.dumps(s, indent=1) + '\n' == text]
        print(f"  {k}.json {sum(f['type'] != 'section' for f in json.loads(text))} fields <- {', '.join(users)}")
    print('withheld:')
    for why, by in withheld.items():
        print(f"  {why}: " + ', '.join(f'{a} {len(b)}' for a, b in by.items()))


if __name__ == '__main__':
    main()
