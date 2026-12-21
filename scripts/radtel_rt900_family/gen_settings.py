#!/usr/bin/env python3
"""Generate the RT-900 family's settings table and form schemas (#168).

One source for both ends: CHIRP's `chirp/drivers/radtel_rt900.py`, run headless
and MEASURED rather than read. Every list and switch is set through CHIRP one
option at a time with its byte filled 0x00 and then 0xFF; the bits that do not
depend on the fill are the setting's own, and their value is what the option
stores. `vendor.py` then applies what Radtel's own programmers say differently.
Anything that cannot be classified stops the run.

    CHIRP_SRC=<chirp checkout> python3.12 -I scripts/radtel_rt900_family/gen_settings.py

Emits src-tauri/src/radios/radtel_rt900/settings_table.rs and
src-tauri/src/rt900_family/<first model>.json. Evidence in
docs/radios/radtel-rt900-family.md was taken at CHIRP b63b38d1.
"""
import json, os, sys
from pathlib import Path

CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap
from chirp.settings import RadioSetting, RadioSettingGroup, RadioSettings, RadioSettingValueList, \
    RadioSettingValueBoolean, RadioSettingValueInteger, RadioSettingValueString
from chirp.drivers import radtel_rt900 as m
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vendor  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/radtel_rt900/settings_table.rs'
SCHEMAS = ROOT / 'src-tauri/src/rt900_family'
IMAGES = Path(CHIRP_SRC) / 'tests/images'
IMAGE_LEN = 0xF280

MODELS = [
    ('radtel_rt900', 'RT900', 'Radtel_RT-900.img'),
    ('radtel_rt900bt', 'RT900BT', 'Radtel_RT-900_BT.img'),
    ('radtel_rt910', 'RT910', 'Radtel_RT-910.img'),
    ('radtel_rt910bt', 'RT910BT', 'Radtel_RT-910_BT.img'),
    ('radtel_rt920', 'RT920', 'Radtel_RT-920.img'),
    ('radioddity_gs10b', 'RadioddityGS10B', 'Radioddity_GS-10B.img'),
    ('bajeton_bj7800', 'BJ7800', 'Bajeton_BJ7800.img'),
]

LABEL = {
    'settings_abr': 'Backlight Time', 'settings_mdfa': 'Display Mode A', 'settings_mdfb': 'Display Mode B',
    'settings_ste': 'Tail Elimination', 'settings_rpste': 'Repeater Tail Elimination',
    'settings_rptrl': 'Repeater Tail Delay', 'settings_kblock': 'Keypad Lock',
    'settings_autolk': 'Auto Keypad Lock', 'settings_menuquit': 'Menu Exit Time',
    'settings_qtsave': 'CTCSS/DCS Save To', 'settings_tdr': 'Dual Watch', 'settings_busy_lock': 'Busy Lock',
    'settings_dualtx': 'Dual Watch TX Band', 'settings_pttid': 'PTT-ID', 'settings_pttlt': 'PTT-ID Delay',
    'settings_tone': 'Repeater Tone', 'settings_single_mode': 'Single Display',
    'settings_vfomra': 'VFO A Work Mode', 'settings_vfomrb': 'VFO B Work Mode', 'settings_roger': 'Roger Beep',
    'settings_beep': 'Key Beep', 'settings_voice': 'Voice Prompts', 'ssb_settings_workmode': 'HF Work Mode',
    'ssb_modulation': 'HF Modulation', 'ssb_am_rxgain': 'AM RX Gain', 'stepfreq_ssb': 'SSB Step',
    'stepfreq_ssb_rxgain': 'SSB RX Gain', 'dtmf_dtmfon': 'DTMF On Time', 'dtmf_dtmfoff': 'DTMF Off Time',
    'settings_zone_or_channel': 'Zone or Channel Mode',
}
GROUP = {
    'General': ['save', 'language', 'menuquit', 'autolk', 'kblock', 'alarmsound', 'almode', 'weather'],
    'Display': ['abr', 'mdfa', 'mdfb', 'ponmsg', 'single_mode'],
    'Sounds': ['beep', 'voice', 'roger', 'fmradio', 'fm_interrupt'],
    'Transmit & Receive': ['sql', 'tot', 'vox', 'voxd', 'tdr', 'dualtx', 'busy_lock', 'ste', 'rpste', 'rptrl',
                           'tone', 'qtsave', 'noise_reduction', 'am_mode', 'mic_gain', 'workmode', 'modulation',
                           'am_rxgain', 'ssb', 'ssb_rxgain'],
    'Scan': ['screv'],
    'Keys': ['skey2_sp0', 'skey2_sp1', 'skey2_lp', 'skey3_sp'],
    'Bluetooth': ['bluetooth'],
    'Memory & VFO': ['vfomra', 'vfomrb', 'zone_or_channel', 'vfo'],
    'DTMF & Signaling': ['pttid', 'pttlt', 'dtmfst', 'dtmfon', 'dtmfoff', 'ani'],
}
ORDER = list(GROUP)


def group_of(key):
    if key.startswith('vfo'):
        return 'Memory & VFO'
    if key.startswith('pttid/'):
        return 'DTMF & Signaling'
    tail = key
    for p in ('ssb_settings_', 'settings_', 'dtmf_', 'stepfreq_', 'ssb_'):
        if key.startswith(p):
            tail = key[len(p):]
            break
    for g, names in GROUP.items():
        if tail in names:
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


def settings_of(r):
    out = {}
    for s in walk(r.get_settings()):
        out.setdefault(s.get_name(), s)  # settings_pttid is listed twice
    return out


def written(r, data, s, value):
    """The image after CHIRP stores `value` for setting `s`, alone, over `data`."""
    r._mmap[0] = bytes(data)
    s.value.set_value(value)
    r.set_settings(RadioSettings(RadioSettingGroup('one', 'one', s)))
    return r.get_mmap().get_packed()


def measure(r, base, name, s, options):
    touched = set()
    for o in options:
        out = written(r, base, s, o)
        touched |= {j for j, (x, y) in enumerate(zip(out, base)) if x != y}
    if len(touched) != 1:
        sys.exit(f'{name}: touches {[hex(t) for t in sorted(touched)]}, not one byte')
    at = touched.pop()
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


def vfo_label(key, short):
    return f"VFO {key[4].upper()} {short.replace(' (MHz)', '').replace(' - Subtone Encryption', '')}"


def main():
    table, per_model = {}, []

    def put(key, entry, who):
        """One entry per key: models may offer fewer options, never other bits."""
        old = table.get(key)
        if old and old != entry:
            sys.exit(f'{key}: {old} on one model, {entry} on {who}')
        table[key] = entry

    raw = {}
    for key_, cls_name, img in MODELS:
        cls = getattr(m, cls_name)
        base = (IMAGES / img).read_bytes()[:IMAGE_LEN]
        fields = {g: [] for g in ORDER}
        skip = vendor.withheld(key_)
        r = radio(cls, base)
        for name, s in settings_of(r).items():
            if name in skip:
                continue
            v = s.value
            label = LABEL.get(name, s.get_shortname())
            if name.startswith('vfo'):
                label = vfo_label(name, s.get_shortname())
            f = {'key': name, 'label': label}
            if name.endswith('.freq'):
                put(name, ('Kind::VfoFreq', 0x8000 if '.a.' in name else 0x8020, 8), key_)
                f |= {'type': 'text', 'max_length': 10}
            elif name.endswith('.offset'):
                put(name, ('Kind::VfoOffset', 0x8014 if '.a.' in name else 0x8034, 6), key_)
                f |= {'type': 'text', 'max_length': 10}
            elif name.endswith('tone') and name.startswith('vfo.'):
                at = (0x8000 if '.a.' in name else 0x8020) + (8 if 'rx' in name else 10)
                put(name, ('Kind::Tone', at, 2), key_)
                f |= {'type': 'select', 'options': list(v.get_options())}
            elif name.startswith('pttid/'):
                n = int(name[6:].split('.')[0])
                put(name, ('Kind::Dtmf', 0xA020 + 16 * n, 6), key_)
                f |= {'type': 'text', 'max_length': 5}  # the radio reads five; the sixth byte is padding
            elif name == 'vfo.a.voicepri':
                # CHIRP shows this one and never writes it (no apply callback);
                # VFO B's is written. Radtel's programmers write both, at +17.
                f |= {'type': 'select', 'options': list(v.get_options())}
                raw.setdefault(name, []).append((key_, 0x8011, 0x30, [0x00, 0x10, 0x20, 0x30], f['options']))
            else:
                boolean = isinstance(v, RadioSettingValueBoolean)
                if boolean:
                    opts = [False, True]
                elif isinstance(v, RadioSettingValueInteger):
                    opts = list(range(v.get_min(), v.get_max() + 1))
                elif isinstance(v, RadioSettingValueList):
                    opts = list(v.get_options())
                else:
                    sys.exit(f'{key_}: {name} ({type(v).__name__}) cannot be classified')
                at, mask, values = measure(r, base, name, s, opts)
                if boolean:
                    put(name, (f'Kind::Choice {{ mask: 0x{mask:02X}, values: &['
                               + ', '.join(f'0x{x:02X}' for x in values) + '] }', at, 1), key_)
                    f |= {'type': 'boolean'}
                else:
                    pairs = vendor.options(key_, name, opts)
                    stored = dict(zip(opts, values))
                    raw.setdefault(name, []).append(
                        (key_, at, mask, [stored[c] for _, c in pairs], [str(l) for l, _ in pairs]))
                    f |= {'type': 'select', 'options': [str(l) for l, _ in pairs]}
            fields[group_of(name)].append(f)
        for k, label, typ, opts, at, ln, kind, models in vendor.EXTRA:
            if key_ not in models:
                continue
            put(k, (kind, at, ln), key_)
            f = {'key': k, 'label': label, 'type': typ}
            if opts:
                f['options'] = opts
            if typ == 'text':
                f['max_length'] = ln
            fields[group_of(k)].append(f)
        schema = []
        for g in ORDER:
            if fields[g]:
                schema.append({'key': 'section-' + g.lower().replace(' & ', '-').replace(' ', '-'),
                               'label': g, 'type': 'section', 'group': g})
                schema.extend(fields[g])
        per_model.append((key_, schema))

    # A select's stored values go in the table BY LABEL, so a model that offers
    # fewer or relabelled options cannot shift another's indexes.
    for name, rows in raw.items():
        ats = {(at, mask) for _, at, mask, _, _ in rows}
        if len(ats) != 1:
            sys.exit(f'{name}: {ats}')
        at, mask = ats.pop()
        by, clash = {}, False
        for _, _, _, values, labels in rows:
            for l, x in zip(labels, values):
                clash |= by.setdefault(l, x) != x
        if clash:
            # One label, two stored values (the RT-900's time-out list is not the
            # RT-910's): only safe by position, and only when no model skips one.
            longest = max((v for _, _, _, v, _ in rows), key=len)
            if any(v != longest[:len(v)] for _, _, _, v, _ in rows):
                sys.exit(f'{name}: labels clash and positions differ')
            put(name, (f'Kind::Choice {{ mask: 0x{mask:02X}, values: &['
                       + ', '.join(f'0x{x:02X}' for x in longest) + '] }', at, 1), 'all')
            continue
        pairs = ', '.join(f'({json.dumps(l)}, 0x{x:02X})' for l, x in sorted(by.items(), key=lambda p: (p[1], p[0])))
        put(name, (f'Kind::Label {{ mask: 0x{mask:02X}, values: &[{pairs}] }}', at, 1), 'all')

    SCHEMAS.mkdir(exist_ok=True)
    files = {}
    for key_, schema in per_model:
        text = json.dumps(schema, indent=1) + '\n'
        files.setdefault(text, key_)
    for old in SCHEMAS.glob('*.json'):
        old.unlink()
    for text, key_ in files.items():
        (SCHEMAS / f'{key_}.json').write_text(text)
    rows = ''.join(f'    Field {{ key: "{k}", at: 0x{at:04X}, len: {ln}, kind: {rust} }},\n'
                   for k, (rust, at, ln) in sorted(table.items(), key=lambda kv: (kv[1][1], kv[0])))
    TABLE.write_text(f'''//! RT-900 family settings table — GENERATED by
//! `scripts/radtel_rt900_family/gen_settings.py`, do not edit.
//!
//! Every setting any model in the family offers, measured by driving CHIRP's
//! `radtel_rt900.py` (b63b38d1) one option at a time, then corrected from
//! Radtel's own programmers (`vendor.py`). A key means the same bytes on every
//! model; which keys a model has, and each select's options, are in its form
//! schema (`src-tauri/src/rt900_family/`), generated in the same run.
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
    /// Six bytes, one decimal digit each, the offset in kHz.
    VfoOffset,
    /// Two bytes, little-endian: a channel record's CTCSS / DCS code.
    Tone,
    /// DTMF digits as indexes into `0123456789ABCD*#`, padded 0xFF.
    Dtmf,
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

pub(crate) const FIELDS: &[Field] = &[
{rows}];
''')
    print(f'{len(table)} keys; schemas:')
    for text, k in files.items():
        users = [a for a, s in per_model if json.dumps(s, indent=1) + '\n' == text]
        print(f"  {k}.json {sum(f['type'] != 'section' for f in json.loads(text))} fields <- {', '.join(users)}")


main()
