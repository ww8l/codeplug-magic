#!/usr/bin/env python3
"""Generate the TD-H8 family's settings tables and form schemas (#168).

One source for both ends: CHIRP's own `chirp/drivers/tdh8.py`, run headless,
and MEASURED rather than read. Where Radtel's own programmer disagrees with
CHIRP about the RT-730, `vendor.py` corrects CHIRP's class first, and the
generator measures the corrected class. CHIRP's `set_settings` for this driver is a
long chain of special cases (inverted `sync`, a mapped group code, codes
written digit by digit), so instead of reading the bitwise element behind each
name, every list and switch is driven through CHIRP one option at a time and
the bytes it writes are recorded:

  * the base image's byte under the setting is forced to 0x00 and then 0xFF,
    and each option is set through `set_settings([that one setting])`;
  * the bits whose result does not depend on the base are the bits CHIRP owns
    (the mask), and their value for each option is that option's stored value;
  * a setting that touches more than one byte, or whose options do not land
    on distinct values, stops the run.

Text settings (power-on messages, DTMF codes) are classified by name, and the
oracle (`chirp_oracle.py`) proves their encoding byte for byte. Anything the
generator cannot classify stops the run rather than being guessed. Settings
deliberately not emitted are listed in WITHHELD with why.

Emits:
  * `src-tauri/src/radios/tidradio_tdh8/settings_table.rs` — one table per
    memory layout (H8, H3, RT-730), every key any model on it offers;
  * one form schema per distinct settings set,
    `src-tauri/src/tdh8_family/<first model>.json`, plus `models.json`.

    CHIRP_SRC=<chirp checkout> python3.12 -I scripts/tidradio_tdh8_family/gen_settings.py

Evidence in docs/radios/tidradio-tdh8-family.md was taken at CHIRP b63b38d1.
"""
import json, os, sys
from pathlib import Path

CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap
from chirp.settings import RadioSetting, RadioSettingValueList, RadioSettingValueBoolean, \
    RadioSettingValueString
from chirp.drivers import tdh8 as m
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vendor import vendor_class  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/tidradio_tdh8/settings_table.rs'
SCHEMAS = ROOT / 'src-tauri/src/tdh8_family'
IMAGES = Path(CHIRP_SRC) / 'tests/images'

# (driver_key, CHIRP class, layout, radio-authored base image), family order.
MODELS = [
    ('tidradio_tdh8', 'TDH8', 'H8', 'TIDRADIO_TD-H8.img'),
    ('tidradio_tdh8ham', 'TDH8_HAM', 'H8', 'TIDRADIO_TD-H8-HAM.img'),
    ('tidradio_tdh8g3', 'TDH8_3rd_Gen', 'H3', 'TIDRADIO_TD-H8-HAM_G3.img'),
    ('tidradio_tdh8g3ham', 'TDH8_3rd_Gen_HAM', 'H3', 'TIDRADIO_TD-H8-HAM_G3.img'),
    ('radtel_rt730', 'RT730', 'RT730', 'Radtel_RT-730.img'),
]

# Settings CHIRP offers that are deliberately not emitted, with why.
# `chirp_oracle.py` reads this list.
WITHHELD = {
    'rxfreqa': 'VFO frequency: not ported in this pass (CHIRP range-checks it against bands of its own)',
    'rxfreqb': 'VFO frequency: not ported in this pass (CHIRP pads the B frequency with ljust)',
    'a': 'VFO offset: an apply callback; not ported in this pass',
    'b': 'VFO offset: an apply callback; not ported in this pass',
    'dira': 'VFO offset direction: its callback recomputes the VFO TX frequency',
    'dirb': 'VFO offset direction: its callback recomputes the VFO TX frequency',
    'fmvfo': 'FM broadcast VFO: not ported in this pass',
}
# The 25 FM broadcast presets (block00..block24): channel-like data, as on the TD-H3.
WITHHELD_PREFIX = ('block',)

# Labels where CHIRP's short name says little on its own.
LABEL = {
    'ligcon': 'Backlight Time', 'keyautolock': 'Auto Keypad Lock', 'mdfa': 'Display Mode A',
    'mdfb': 'Display Mode B', 'sync': 'A/B Sync', 'dbrx': 'Dual Receive', 'btnvoice': 'Key Beep',
    'rogerprompt': 'Roger Beep', 'press.rogerprompt': 'Roger Beep', 'txled': 'Display LCD on TX',
    'rxled': 'Display LCD on RX', 'onlychmode': 'Channel Mode Only', 'ssidekey1': 'PF1 Short Press',
    'lsidekey3': 'PF1 Long Press', 'stopkey1': 'Top Key Short Press', 'ltopkey2': 'Top Key Long Press',
    'ssidekey2': 'PF2 Short Press', 'lsidekey4': 'PF2 Long Press', 'press.ssidekey1': 'PF1 Short Press',
    'press.lsidekey1': 'PF1 Long Press', 'press.ssidekey2': 'PF2 Short Press',
    'press.lsidekey2': 'PF2 Long Press', 'breathled': 'Breathing LED', 'ponmsg': 'Power-On Display',
    'lowpower': 'VFO A TX Power', 'wide': 'VFO A Bandwidth', 'bcl': 'VFO A Busy Lock',
    'specialqta': 'VFO A Special QT/DQT', 'aworkmode': 'VFO A Work Mode', 'lowpowerb': 'VFO B TX Power',
    'wideb': 'VFO B Bandwidth', 'bclb': 'VFO B Busy Lock', 'specialqtb': 'VFO B Special QT/DQT',
    'bworkmode': 'VFO B Work Mode', 'astep': 'VFO A Step (kHz)', 'bstep': 'VFO B Step (kHz)',
    'fmworkmode': 'FM Radio Work Mode', 'fmroad': 'FM Radio Channel', 'fmrec': 'FM Radio Receive',
    'group1': 'Group Call 1', 'group2': 'Group Call 2', 'group3': 'Group Call 3',
    'group4': 'Group Call 4', 'group5': 'Group Call 5', 'group6': 'Group Call 6',
    'group7': 'Group Call 7', 'group8': 'Group Call 8', 'scode': 'PTT ID Start (BOT)',
    'ecode': 'PTT ID End (EOT)', 'tailclean': 'QT/DQT Tail Elimination', 'hoptype': 'Hop Type',
}

# Which tab (SETTINGS_GROUPS in src/lib/profiles.ts) each key lands on.
GROUP = {
    'General': ['save', 'keyautolock', 'onlychmode', 'lang', 'sync', 'pritx'],
    'Display': ['ligcon', 'mdfa', 'mdfb', 'txled', 'rxled', 'breathled', 'ponmsg',
                'poweron_msg.msg1', 'poweron_msg.msg2', 'poweron_msg.msg3', 'poweron_msg.msg4'],
    'Sounds': ['voiceprompt', 'btnvoice', 'rogerprompt', 'press.rogerprompt'],
    'Transmit & Receive': ['squelch', 'dbrx', 'voxgain', 'voxdelay', 'tot', 'tailclean', 'hoptype'],
    'Memory & VFO': ['lowpower', 'wide', 'bcl', 'specialqta', 'aworkmode', 'astep', 'lowpowerb',
                     'wideb', 'bclb', 'specialqtb', 'bworkmode', 'bstep', 'fmworkmode', 'fmroad',
                     'fmrec'],
    'Scan': ['scanmode'],
    'Keys': ['ssidekey1', 'lsidekey3', 'stopkey1', 'ltopkey2', 'ssidekey2', 'lsidekey4',
             'press.ssidekey1', 'press.lsidekey1', 'press.ssidekey2', 'press.lsidekey2'],
    'DTMF & Signaling': ['gcode', 'icode', 'group1', 'group2', 'group3', 'group4', 'group5',
                         'group6', 'group7', 'group8', 'scode', 'ecode', 'dtmfst'],
}
ORDER = list(GROUP)

# Text settings, by name: (kind, image offset per layout, length).
TEXT = {
    'poweron_msg.msg1': 'Text', 'poweron_msg.msg2': 'Text', 'poweron_msg.msg3': 'Text',
    'poweron_msg.msg4': 'Text', 'icode': 'Dtmf', 'group1': 'Dtmf', 'group2': 'Dtmf',
    'group3': 'Dtmf', 'group4': 'Dtmf', 'group5': 'Dtmf', 'group6': 'Dtmf', 'group7': 'Dtmf',
    'group8': 'Dtmf', 'scode': 'Dtmf', 'ecode': 'Dtmf',
}


def group_of(key):
    for g, names in GROUP.items():
        if key in names:
            return g
    sys.exit(f'no group for {key}')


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


def find(r, name):
    for s in walk(r.get_settings()):
        if s.get_name() == name:
            return s
    return None


def written(cls, data, name, value):
    """The image after CHIRP sets `name` to `value`, alone."""
    r = radio(cls, data)
    s = find(r, name)
    if s is None:
        return None
    s.value.set_value(value)
    r.set_settings([s])
    return r.get_mmap().get_packed()


def measure_choice(cls, base, name, options):
    """(offset, mask, values) for a list or switch, or exit."""
    touched = set()
    for o in options:
        out = written(cls, base, name, o)
        touched |= {j for j in range(len(base)) if out[j] != base[j]}
    # An option equal to what the base holds writes nothing: probe the byte
    # with both fills so the setting's byte is found even then.
    if not touched:
        sys.exit(f'{name}: no option changes the image')
    if len(touched) != 1:
        sys.exit(f'{name}: touches {sorted(hex(t) for t in touched)}, not one byte')
    at = touched.pop()
    res = {}
    for fill in (0x00, 0xFF):
        b = bytearray(base)
        b[at] = fill
        outs = []
        for o in options:
            out = written(cls, b, name, o)
            if out is None:
                outs = None
                break
            other = [j for j in range(len(b)) if j != at and out[j] != b[j]]
            if other:
                sys.exit(f'{name}: with 0x{fill:02X} under it, also wrote {other[:4]}')
            outs.append(out[at])
        res[fill] = outs
    if res[0x00] is None or res[0xFF] is None:
        sys.exit(f'{name}: CHIRP cannot show it with the byte filled')
    mask = 0xFF
    for a, b in zip(res[0x00], res[0xFF]):
        mask &= ~(a ^ b) & 0xFF
    values = [a & mask for a in res[0x00]]
    if len(set(values)) != len(values):
        sys.exit(f'{name}: options share a stored value {values} (mask 0x{mask:02X})')
    return at, mask, values


def measure_text(cls, base, name, kind):
    """(offset, length) of a text setting: where CHIRP writes a full-length value."""
    # Two full-length probes that differ in every position: whatever the base
    # holds, each byte of the field differs from it under one of them.
    probes = (('ABCDEFGHIJKLMNOP', 'QRSTUVWXYZQRSTUV') if kind == 'Text'
              else ('1111111111111111', '2222222222222222'))
    r = radio(cls, base)
    s = find(r, name)
    n = s.value._maxlength
    d = set()
    for probe in probes:
        out = written(cls, base, name, probe[:n])
        d |= {j for j in range(len(base)) if out[j] != base[j]}
    d = sorted(d)
    if d and d != list(range(d[0], d[-1] + 1)):
        sys.exit(f'{name}: wrote a scattered span {d}')
    if not d:
        sys.exit(f'{name}: writing it changed nothing')
    at, end = d[0], d[-1] + 1
    if end - at > n:
        sys.exit(f'{name}: wrote {end - at} bytes for a {n}-character value')
    return at, n


def main():
    tables = {}     # layout -> key -> (rust kind, at, len)
    per_model = []  # (driver_key, schema)
    for key_, cls_name, layout, img in MODELS:
        cls = vendor_class(m, cls_name)
        base = (IMAGES / img).read_bytes()[:cls._memsize + 8]
        r = radio(cls, base)
        table = tables.setdefault(layout, {})
        fields = {g: [] for g in ORDER}
        for s in walk(r.get_settings()):
            name = s.get_name()
            if name in WITHHELD or name.startswith(WITHHELD_PREFIX):
                continue
            v = s.value
            label = getattr(cls, 'VENDOR_LABEL', {}).get(name) or LABEL.get(name, s.get_shortname())
            if isinstance(v, (RadioSettingValueList, RadioSettingValueBoolean)):
                boolean = isinstance(v, RadioSettingValueBoolean)
                options = [False, True] if boolean else list(v.get_options())
                at, mask, values = measure_choice(cls, base, name, options)
                rust = (f'Kind::Choice {{ mask: 0x{mask:02X}, values: &['
                        + ', '.join(f'0x{x:02X}' for x in values) + '] }')
                entry = (rust, at, 1)
                f = {'key': name, 'label': label, 'type': 'boolean' if boolean else 'select'}
                if not boolean:
                    f['options'] = options
            elif isinstance(v, RadioSettingValueString) and name in TEXT:
                at, n = measure_text(cls, base, name, TEXT[name])
                entry = (f'Kind::{TEXT[name]}', at, n)
                f = {'key': name, 'label': label, 'type': 'text', 'max_length': n}
            else:
                sys.exit(f'{key_}: {name} ({type(v).__name__}) cannot be classified')
            if name in table and table[name] != entry:
                # Same key, same layout, different bytes: only a list that grew
                # on one model may differ, and then only in its value list.
                old = table[name]
                if old[1:] != entry[1:] or not (old[0].rstrip('] }') in entry[0] or
                                                entry[0].rstrip('] }') in old[0]):
                    sys.exit(f'{name}: {old} on one {layout} model, {entry} on {key_}')
                entry = max(old, entry, key=lambda e: len(e[0]))
            table[name] = entry
            fields[group_of(name)].append(f)
        schema = []
        for g in ORDER:
            if fields[g]:
                schema.append({'key': 'section-' + g.lower().replace(' & ', '-').replace(' ', '-'),
                               'label': g, 'type': 'section', 'group': g})
                schema.extend(fields[g])
        per_model.append((key_, schema))

    SCHEMAS.mkdir(exist_ok=True)
    for old in SCHEMAS.glob('*.json'):
        old.unlink()
    files = {}
    for key_, schema in per_model:
        text = json.dumps(schema, indent=1) + '\n'
        if text not in files:
            files[text] = key_
            (SCHEMAS / f'{key_}.json').write_text(text)
    assign = {key_: files[json.dumps(schema, indent=1) + '\n'] for key_, schema in per_model}
    (SCHEMAS / 'models.json').write_text(json.dumps(assign, indent=1) + '\n')

    blocks = ''
    for layout in ('H8', 'H3', 'RT730'):
        rows = ''.join(f'    Field {{ key: "{k}", at: 0x{at:04X}, len: {ln}, kind: {rust} }},\n'
                       for k, (rust, at, ln) in sorted(tables[layout].items(),
                                                        key=lambda kv: (kv[1][1], kv[0])))
        blocks += (f'\n/// The {layout} layout: {len(tables[layout])} keys.\n'
                   f'pub(crate) const FIELDS_{layout}: &[Field] = &[\n{rows}];\n')
    withheld = ', '.join(list(WITHHELD) + ['block00..block24'])
    TABLE.write_text(f'''//! TD-H8 family settings tables — GENERATED by
//! `scripts/tidradio_tdh8_family/gen_settings.py`, do not edit.
//!
//! Every setting CHIRP's `tdh8.py` (b63b38d1) offers on any model in the
//! family, measured by driving CHIRP's own `set_settings` one setting and one
//! option at a time: where it writes, which bits it owns, and the value each
//! option stores. One table per memory layout — a key names different bytes on
//! each. Which keys a model has, and each select's option list, are in its form
//! schema (`src-tauri/src/tdh8_family/`), generated in the same run.
//! Not emitted: {withheld}.

/// How a field is stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {{
    /// One byte; the bits in `mask` hold `values[i]` for option `i` (a switch
    /// is options false, true). Every other bit is left as read.
    Choice {{ mask: u8, values: &'static [u8] }},
    /// DTMF digits 0-9 and A-D, one per byte as its value, padded 0xFF.
    Dtmf,
    /// 15 DTMF cells (digits as [`Kind::Dtmf`], then `*` 0x0E and `#` 0x0F), padded
    /// 0xFF, then how many are used. The TD-H3 and TD-H3 Plus only.
    DtmfLen,
    /// ASCII text, padded with spaces.
    Text,
}}

/// One setting.
pub(crate) struct Field {{
    /// CHIRP's setting name, which is also the form schema's key.
    pub key: &'static str,
    /// Image offset (the image starts with the 8-byte ident).
    pub at: usize,
    /// Bytes.
    pub len: usize,
    pub kind: Kind,
}}
{blocks}''')
    for layout, t in tables.items():
        print(f'{layout}: {len(t)} keys')
    for text, key_ in files.items():
        n = sum(1 for f in json.loads(text) if f['type'] != 'section')
        print(f'  {key_}.json  {n} fields  <- ' + ', '.join(k for k, v in assign.items() if v == key_))


main()
