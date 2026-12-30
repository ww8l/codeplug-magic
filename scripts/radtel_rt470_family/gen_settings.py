#!/usr/bin/env python3
"""Generate the RT-470 family's settings table and form schemas (#168).

One source for both ends: CHIRP's `chirp/drivers/mml_jc8810.py`, run headless
and MEASURED rather than read. Every list and switch is set through CHIRP one
option at a time, then again with each bit of its byte turned over first; the
bits CHIRP puts right are the setting's own, and their value is what the option
stores. `vendor.py` then applies what the makers' own programs say differently
and adds what only they have. Anything that cannot be classified stops the run.

    CHIRP_SRC=<chirp checkout> python3.12 -I scripts/radtel_rt470_family/gen_settings.py

Emits src-tauri/src/radios/radtel_rt470/settings_table.rs and
src-tauri/src/rt470_family/<first model>.json. Evidence in
docs/radios/radtel-rt470-family.md was taken at CHIRP 6b872c1.
"""
import json, os, sys
from multiprocessing import Pool
from pathlib import Path

CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import chirp_common, memmap
from chirp.settings import RadioSetting, RadioSettingGroup, RadioSettings, RadioSettingValueList, \
    RadioSettingValueBoolean, RadioSettingValueInteger, RadioSettingValueString
from chirp.drivers import mml_jc8810 as m
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vendor  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/radtel_rt470/settings_table.rs'
SCHEMAS = ROOT / 'src-tauri/src/rt470_family'
IMAGES = Path(CHIRP_SRC) / 'tests/images'

MODELS = [
    ('radtel_rt470', 'RT470Radio', 'Radtel_RT-470'),
    ('radtel_rt470l', 'RT470LRadio', 'Radtel_RT-470L'),
    ('radtel_rt470x', 'RT470XRadio', 'Radtel_RT-470X'),
    ('radtel_rt470xbt', 'RT470XPlusRadio', 'Radtel_RT-470X_BT'),
    ('hiroyasu_hi8811', 'HI8811Radio', 'Hiroyasu_HI-8811'),
    ('radtel_rt630', 'RT630Radio', 'Radtel_RT-630'),
    ('radtel_rt495', 'RT495Radio', 'Radtel_RT-495'),
    ('anysecu_uva37', 'UVA37Radio', 'Anysecu_UV-A37'),
    ('abbree_ar730', 'AR730Radio', 'Abbree_AR-730'),
    ('talkpod_a36plus', 'A36plusRadio', 'Talkpod_A36plus'),
    ('talkpod_a36plus8w', 'A36plus8wRadio', 'Talkpod_A36plus_8w'),
]

LABEL = {
    'abr': 'Backlight Time', 'mdfa': 'Display Mode A', 'mdfb': 'Display Mode B', 'ste': 'Tail Elimination',
    'rpste': 'Repeater Tail Elimination', 'rptrl': 'Repeater Tail Delay', 'kblock': 'Keypad Lock',
    'autolk': 'Auto Keypad Lock', 'menuquit': 'Menu Exit Time', 'qtsave': 'CTCSS/DCS Save To',
    'tdr': 'Dual Watch', 'dualtx': 'Dual Watch TX Band', 'pttid': 'PTT-ID', 'pttlt': 'PTT-ID Delay',
    'tone': 'Repeater Tone', 'single_mode': 'Single Display', 'vfomra': 'VFO A Work Mode',
    'vfomrb': 'VFO B Work Mode', 'roger': 'Roger Beep', 'beep': 'Key Beep', 'language': 'Language',
    'dtmf.dtmfon': 'DTMF On Time', 'dtmf.dtmfoff': 'DTMF Off Time', 'tailcode': 'Tail Frequency',
    'dtmfst': 'DTMF Side Tone', 'unlock_sw_ch': 'Change Channel While Locked', 'dis_s_table': 'S-Meter',
    'ani': 'ANI Name Number',
}
# (section, tab, settings) in form order.
SECTIONS = [
    ('General', 'General', ['save', 'language', 'menuquit', 'autolk', 'kblock', 'unlock_sw_ch', 'bluetooth', 'alarmsound', 'almode']),
    ('Display', 'Display', ['abr', 'mdfa', 'mdfb', 'ponmsg', 'single_mode', 'dis_s_table']),
    ('Sounds', 'Sounds', ['beep', 'voice', 'roger', 'fmradio']),
    ('Transmit & Receive', 'Transmit & Receive', [
        'sql', 'tot', 'vox', 'voxd', 'tdr', 'dualtx', 'busy_lock', 'ste', 'tailcode', 'rxendtail', 'gstart', 'tailphase',
        'rpste', 'rptrl', 'tone', 'qtsave']),
    ('Scan', 'Scan', ['screv']),
    ('Keys', 'Keys', ['skey2_sp', 'skey2_lp', 'skey3_sp', 'skey3_lp', 'topkey_sp']),
    ('VFO', 'Memory & VFO', ['vfomra', 'vfomrb', 'vfo_']),
    ('Channel Names', 'Memory & VFO', ['channames/', 'customnames/']),
    ('DTMF & Signaling', 'DTMF & Signaling', [
        'pttid', 'pttlt', 'dtmfst', 'dtmf.dtmfon', 'dtmf.dtmfoff', 'ani', 'ani_switch', 'ani_own_name',
        'dtmf_ani', 'dtmf_pttid', 'pttid/']),
    ('ANI Codes', 'DTMF & Signaling', ['anicodes/', 'aninames/']),
]


def section_of(key):
    for i, (_, _, names) in enumerate(SECTIONS):
        for j, n in enumerate(names):
            if key == n or (n[-1] in '/_' and key.startswith(n)):
                return i, j
    sys.exit(f'no section for {key}')


def walk(g):
    for el in g:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


def load(name):
    b = (IMAGES / f'{name}.img').read_bytes()
    return b[:b.index(b'\x00\xffchirp')]


def radio(cls, data):
    r = cls(None)
    r._mmap = memmap.MemoryMapBytes(bytes(data))
    r.process_mmap()
    return r


def written(r, data, name, value):
    """The image after CHIRP stores `value` for setting `name`, alone, over `data`.
    CHIRP builds the setting from the image each time, so it is asked again."""
    r._mmap = memmap.MemoryMapBytes(bytes(data))
    r.process_mmap()
    s = next(s for s in walk(r.get_settings()) if s.get_name() == name)
    s.value.set_value(value)
    r.set_settings(RadioSettings(RadioSettingGroup('one', 'one', s)))
    return r.get_mmap().get_packed()


def measure(r, base, name, options):
    touched = set()
    for o in options:
        out = written(r, base, name, o)
        touched |= {j for j, (x, y) in enumerate(zip(out, base)) if x != y}
    if len(touched) != 1:
        sys.exit(f'{name}: touches {[hex(t) for t in sorted(touched)]}, not one byte')
    at = touched.pop()
    seen = [written(r, base, name, o)[at] for o in options]
    mask, some = 0, {0, 1, len(options) - 1}
    for bit in range(8):
        b = bytearray(base)
        b[at] ^= 1 << bit
        try:
            kept = [written(r, b, name, options[i])[at] ^ seen[i] for i in some]
        except Exception:
            mask |= 1 << bit  # off the list: one of the setting's own bits
            continue
        if any(k not in (0, 1 << bit) for k in kept) or len(set(kept)) != 1:
            sys.exit(f'{name}: bit {bit} is neither kept nor replaced {kept}')
        if kept[0] == 0:
            mask |= 1 << bit
    values = [x & mask for x in seen]
    if len(set(values)) != len(values):
        sys.exit(f'{name}: options share a stored value {values}')
    return at, mask, values


def options_of(v):
    if isinstance(v, RadioSettingValueBoolean):
        return [False, True]
    if isinstance(v, RadioSettingValueInteger):
        return list(range(v.get_min(), v.get_max() + 1))
    if isinstance(v, RadioSettingValueList):
        return list(v.get_options())
    sys.exit(f'{type(v).__name__} cannot be classified')


# Extras that other models have from CHIRP: checked against its entry at the end.
SHARED = ('tailcode', 'pttid')
TEXTS = ('pttid/', 'anicodes/', 'aninames/', 'customnames/')


def measured(model):
    """{setting: (address, mask, values)} for one model's lists and switches."""
    cls = getattr(m, model[1])
    # The memories are parsed again for every option set: one is enough here.
    r = radio(type(model[1], (cls,), {'_mem_params': (1, cls._aninames)}), load(model[2]))
    base, out = load(model[2]), {}
    for s in list(walk(r.get_settings())):
        if not s.get_name().startswith(TEXTS) and s.get_name() not in vendor.withheld(model[0]):
            out[s.get_name()] = measure(r, base, s.get_name(), options_of(s.value))
    return out


def main():
    table, per_model, raw = {}, [], {}

    def put(key, entry, who):
        """One entry per key: models may offer fewer options, never other bits."""
        old = table.get(key)
        if old and old != entry:
            sys.exit(f'{key}: {old} on one model, {entry} on {who}')
        table[key] = entry

    tones = ['Off'] + [f'{t:.1f}Hz' for t in chirp_common.TONES] + \
        [f'D{c:03d}{p}' for p in 'NI' for c in m.DTCS]
    with Pool() as pool:
        results = pool.map(measured, MODELS, 1)
    for (key_, cls_name, img), found in zip(MODELS, results):
        r = radio(getattr(m, cls_name), load(img))
        fields, skip, seen = [], vendor.withheld(key_), set()
        for s in list(walk(r.get_settings())):
            name, v = s.get_name(), s.value
            if name in seen:
                sys.exit(f'{key_}: {name} listed twice')
            seen.add(name)
            if name in skip:
                continue
            f = {'key': name, 'label': LABEL.get(name, s.get_shortname())}
            index = int(name.split('/')[1].split('.')[0]) if '/' in name else 0
            if name.startswith('pttid/'):
                put(name, ('Kind::Dtmf', 0xA020 + 16 * index, 5), key_)
                f |= {'label': f'PTT-ID Code {index + 1}', 'type': 'text', 'max_length': 5}
            elif name.startswith('anicodes/'):
                put(name, ('Kind::Dtmf', 0xB000 + 3 * index, 3), key_)
                f |= {'label': f'ANI Code {index + 1}', 'type': 'text', 'max_length': 3}
            elif name.startswith(('aninames/', 'customnames/')):
                ani = name[0] == 'a'
                put(name, ('Kind::Text', (0xB0C0 if ani else 0xB200) + 16 * index, 10), key_)
                f |= {'label': vendor.ani_name_label(key_, index) if ani else f'Channel Name {index + 1}',
                      'type': 'text', 'max_length': 10}
            else:
                boolean, opts = isinstance(v, RadioSettingValueBoolean), options_of(v)
                at, mask, values = found[name]
                if name in vendor.WHOLE_BYTE:
                    mask = 0xFF
                if name == 'rxendtail' and key_ in vendor.A36S:
                    name = f['key'] = 'tailphase'  # CHIRP's other name for 0x902F
                if boolean:
                    put(name, (f'Kind::Choice {{ mask: 0x{mask:02X}, values: &['
                               + ', '.join(f'0x{x:02X}' for x in values) + '] }', at, 1), key_)
                    f |= {'type': 'boolean'}
                else:
                    stored = dict(zip(opts, values))
                    pairs = vendor.more(key_, name, [(str(l), stored[c]) for l, c in vendor.options(key_, name, opts)])
                    raw.setdefault(name, []).append((at, mask, pairs))
                    f |= {'type': 'select', 'options': [l for l, _ in pairs]}
            fields.append(f)
        missing = set(skip) - seen
        if missing:
            sys.exit(f'{key_}: withheld but not offered {missing}')
        for k, label, typ, opts, at, ln, kind, models in vendor.extras(tones):
            if key_ not in models:
                continue
            if k not in SHARED:
                put(k, (kind, at, ln), key_)
            f = {'key': k, 'label': label, 'type': typ}
            if opts:
                f['options'] = opts
            if typ == 'text':
                f['max_length'] = 10 if kind.startswith('Kind::Vfo') else ln
            fields.append(f)
        schema = []
        for i, (label, tab, _) in enumerate(SECTIONS):
            mine = sorted((f for f in fields if section_of(f['key'])[0] == i),
                          key=lambda f: section_of(f['key'])[1])
            if label == 'ANI Codes':  # each name under its code
                names = {f['label'][9:]: f for f in mine if f['key'].startswith('aninames/')}
                mine = [x for f in mine if f['key'].startswith('anicodes/')
                        for x in (f, names.get(f['label'][9:])) if x]
            if mine:
                schema.append({'key': 'section-' + label.lower().replace(' & ', '-').replace(' ', '-'),
                               'label': label, 'type': 'section', 'group': tab})
                schema.extend(mine)
        if sum(f['type'] != 'section' for f in schema) != len(fields):
            sys.exit(f'{key_}: a field fell out of the form')
        per_model.append((key_, schema))

    # Stored values go in the table BY LABEL, so a model that offers fewer
    # options cannot shift another's indexes.
    for name, rows in raw.items():
        ats, by = {(at, mask) for at, mask, _ in rows}, {}
        if len(ats) != 1:
            sys.exit(f'{name}: {ats}')
        at, mask = ats.pop()
        for _, _, pairs in rows:
            for l, x in pairs:
                if by.setdefault(l, x) != x:
                    sys.exit(f'{name}: {l} is stored two ways')
        put(name, (vendor.label(mask, sorted(by.items(), key=lambda p: (p[1], p[0]))), at, 1), 'all')

    for k, _, _, _, at, ln, kind, _ in vendor.extras(tones):
        if table.get(k) != (kind, at, ln):
            sys.exit(f'{k}: {table.get(k)} from CHIRP, {(kind, at, ln)} in vendor.py')

    SCHEMAS.mkdir(exist_ok=True)
    files = {}
    for key_, schema in per_model:
        files.setdefault(json.dumps(schema, indent=1) + '\n', key_)
    for old in SCHEMAS.glob('*.json'):
        old.unlink()
    for text, key_ in files.items():
        (SCHEMAS / f'{key_}.json').write_text(text)
    rows = ''.join(f'    Field {{ key: "{k}", at: 0x{at:04X}, len: {ln}, kind: {rust} }},\n'
                   for k, (rust, at, ln) in sorted(table.items(), key=lambda kv: (kv[1][1], kv[0])))
    TABLE.write_text(f'''//! RT-470 family settings table — GENERATED by
//! `scripts/radtel_rt470_family/gen_settings.py`, do not edit.
//!
//! Every setting any model in the family offers, measured by driving CHIRP's
//! `mml_jc8810.py` (6b872c1) one option at a time, then corrected and completed
//! from the makers' own programs (`vendor.py`). A key means the same bytes on
//! every model; which keys a model has, and each select's options, are in its
//! form schema (`src-tauri/src/rt470_family/`), generated in the same run.
//!
//! {len(table)} keys.

/// How a field is stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {{
    /// One byte; the bits in `mask` hold `values[i]` for option `i` (a switch
    /// is options false, true). Every other bit is left as read.
    Choice {{ mask: u8, values: &'static [u8] }},
    /// One byte; the bits in `mask` hold the value paired with the option's label.
    Label {{ mask: u8, values: &'static [(&'static str, u8)] }},
    /// Eight bytes, one decimal digit each, the frequency in units of 10 Hz.
    VfoFreq,
    /// Seven bytes, one decimal digit each, the offset in units of 100 Hz.
    VfoOffset,
    /// Two bytes, little-endian: a channel record's CTCSS / DCS code.
    Tone,
    /// DTMF digits as indexes into `0123456789ABCD*#`, padded 0xFF.
    Dtmf,
    /// Text, padded 0x00. The radios ship with some of it in Chinese (GB 2312).
    Text,
}}

/// One setting.
pub(crate) struct Field {{
    /// The form schema's key; CHIRP's setting name where CHIRP has the setting.
    pub key: &'static str,
    /// Image offset, which is the radio address.
    pub at: usize,
    /// Bytes.
    pub len: usize,
    pub kind: Kind,
}}

pub(crate) const FIELDS: &[Field] = &[
{rows}];
''')
    print(f'{len(table)} keys; schemas:')
    for text, k in files.items():
        users = [a for a, s in per_model if json.dumps(s, indent=1) + '\n' == text]
        print(f"  {k}.json {sum(f['type'] != 'section' for f in json.loads(text))} fields <- {', '.join(users)}")


if __name__ == '__main__':
    main()
