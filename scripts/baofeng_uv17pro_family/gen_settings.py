#!/usr/bin/env python3
"""Generate the UV-17Pro family's settings table and form schemas (#168).

One source for both ends: CHIRP's own `get_settings()` for each class in
`chirp/drivers/baofeng_uv17Pro.py`, run headless. For every RadioSetting it
records the name, label, kind, option list and where its bits sit in the image
(CHIRP's bitwise element), and emits

  * `src-tauri/src/radios/baofeng_uv17pro/settings_table.rs` — every key any
    model offers, with its image offset and how it is encoded. A key that two
    models place differently stops the run;
  * one form schema per distinct settings set,
    `src-tauri/src/uv17pro_family/<first model>.json`, keyed by CHIRP's own
    setting names so the oracle can drive CHIRP with the same keys.

The base image for the dump is CHIRP's radio-authored UV-17ProGPS image for
every class, so which settings exist does not depend on what one image happens
to hold (CHIRP drops Power On Display Type when the byte is out of range, and
the plain UV-17Pro image's bank-name area is not text).

Anything the generator cannot classify stops the run rather than being guessed.

    CHIRP_SRC=<chirp checkout> python3.12 -I scripts/baofeng_uv17pro_family/gen_settings.py

Evidence in docs/radios/baofeng-uv17pro-family.md was taken at CHIRP b63b38d1.
"""
import json, os, sys
from pathlib import Path

CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, bitwise
from chirp.settings import RadioSetting, RadioSettingValueList, RadioSettingValueBoolean, \
    RadioSettingValueString
from chirp.drivers import baofeng_uv17Pro as m
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vendor import vendor_class  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/baofeng_uv17pro/settings_table.rs'
SCHEMAS = ROOT / 'src-tauri/src/uv17pro_family'
BASE = Path(CHIRP_SRC) / 'tests/images/Baofeng_UV-17ProGPS.img'

# (driver_key, CHIRP class), in the family's order.
MODELS = [
    ('baofeng_uv17pro', 'UV17Pro'), ('baofeng_uv21prov2', 'UV21ProV2'), ('baofeng_uv25', 'UV25'),
    ('baofeng_uv17rplus', 'UV17RPlus'), ('baofeng_5rm', 'BF5RM'), ('maxtalker_p15', 'MaxTalkerP15'),
    ('maxtalker_mt5rm', 'MaxTalkerMT5RM'), ('baofeng_k5plus', 'BFK5Plus'), ('baofeng_uv5rh', 'UV5RH'),
    ('baofeng_uv5rmplus', 'BaofengUV5RMPlus'), ('baofeng_uv17progps', 'UV17ProGPS'),
    ('baofeng_uv21progps', 'UV21ProGPS'), ('baofeng_uv28plus', 'UV28Plus'), ('baofeng_uv32', 'UV32'),
]

# Which tab (SETTINGS_GROUPS in src/lib/profiles.ts) each key lands on.
GROUP = {
    'General': ['savemode', 'autolock', 'keylock', 'alarmmode', 'alarmtone', 'fmenable', 'rstmenu',
                'menuquittime', 'voice'],
    'Display': ['backlight', 'chadistype', 'chbdistype', 'powerondistype'],
    'Sounds': ['beep', 'voicesw', 'roger'],
    'Transmit & Receive': ['squelch', 'tot', 'totalarm', 'voxsw', 'vox', 'voxdlytime', 'tailclear',
                           'rpttailclear', 'rpttaildet', 'dualstandby', 'tone'],
    'Scan': ['scanmode', 'ctsdcsscantype'],
    'Keys': ['key2short'],
    'GPS': ['gpsw', 'gpsmode', 'gpstimezone'],
    'Bluetooth': ['bluetooth'],
    'Memory & VFO': ['chaworkmode', 'chbworkmode', 'vfo', 'bank_name'],
    'DTMF & Signaling': ['ani', 'pttid', 'hangup', 'pttdly', 'sidetone'],
}
ORDER = list(GROUP)


def group_of(key):
    tail = key.split('.')[-1] if key.startswith('settings.') else key.split('/')[0].split('.')[0]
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


def resolve(r, name):
    obj = r._memobj
    for bit in name.split('.'):
        if '/' in bit:
            bit, i = bit.split('/', 1)
            obj = getattr(obj, bit)[int(i)]
        else:
            obj = getattr(obj, bit)
    return obj


def label(key, chirp_label):
    if key.startswith('vfo.'):
        return f'VFO {key[4].upper()} {chirp_label}'
    return chirp_label


# Settings CHIRP offers that are deliberately not emitted, with why. Each is a
# field whose ENCODING two credible sources disagree on; writing either guess
# to a radio could store a wrong value. `chirp_oracle.py` reads this list.
WITHHELD = {
    # CHIRP stores a firmware function code (FM 0x07, Scan 0x1C, ...) and the
    # radio-authored GPS-class images hold 0x07 there; Baofeng's own UV-28 Plus /
    # UV-32 programmer (BF-H802 CPS, 2025) reads and writes a plain index (FM 0,
    # Scan 1, Search 2, Vox 3, LAMP 4). Only a radio can settle it.
    'settings.key2short': 'side-key encoding: CHIRP codes vs Baofeng CPS index',
}


def classify(key, s, el):
    """(kind, rust kind expression, offset, length) or exit."""
    v = s.value
    off = el.get_offset()
    if key.startswith('vfo.') and key.endswith('.freq'):
        return 'text', 'Kind::VfoFreq', off, 8
    if key.startswith('vfo.') and key.endswith('.offset'):
        return 'text', 'Kind::VfoOffset', off, 6
    if key == 'ani.code' or (key.startswith('pttid/') and key.endswith('.code')):
        return 'text', 'Kind::Dtmf', off, 5
    if key.startswith('pttid/') and key.endswith('.name'):
        return 'text', 'Kind::Text', off, 10
    if key.startswith('bank_name/'):
        return 'text', 'Kind::Text', off, 16
    if isinstance(el, bitwise.bitDataElement):
        if not isinstance(v, RadioSettingValueList):
            sys.exit(f'{key}: a bit field that is not a list')
        shift = el._shift - el._nbits
        return 'select', f'Kind::Bits {{ shift: {shift}, width: {el._nbits} }}', off, 1
    if el.size() != 8:
        sys.exit(f'{key}: {el.size()} bits, not a byte')
    if isinstance(v, RadioSettingValueBoolean):
        return 'boolean', 'Kind::Bool', off, 1
    if isinstance(v, RadioSettingValueList):
        if s.has_apply_callback():
            sys.exit(f'{key}: a list with an apply callback')
        return 'select', 'Kind::Index', off, 1
    sys.exit(f'{key}: cannot classify {type(v).__name__}')


def main():
    base = BASE.read_bytes()
    table = {}     # key -> (rust kind, off, len)
    per_model = []  # (driver_key, schema list)
    for key_, cls_name in MODELS:
        cls = vendor_class(m, cls_name)
        r = cls(None)
        r._mmap = memmap.MemoryMapBytes(base[:cls.MEM_TOTAL])
        r.process_mmap()
        fields = {g: [] for g in ORDER}
        for s in walk(r.get_settings()):
            key = s.get_name()
            if key in WITHHELD:
                continue
            el = resolve(r, key)
            kind, rust, off, ln = classify(key, s, el)
            if key in table and table[key] != (rust, off, ln):
                sys.exit(f'{key}: {table[key]} on one model, {(rust, off, ln)} on {key_}')
            table[key] = (rust, off, ln)
            f = {'key': key, 'label': label(key, s.get_shortname()), 'type': kind}
            if kind == 'select':
                f['options'] = list(s.value.get_options())
            if kind == 'text':
                f['max_length'] = {'Kind::VfoFreq': 10, 'Kind::VfoOffset': 10}.get(rust, ln)
            fields[group_of(key)].append(f)
        schema = []
        for g in ORDER:
            if fields[g]:
                schema.append({'key': 'section-' + g.lower().replace(' & ', '-').replace(' ', '-'),
                               'label': g, 'type': 'section', 'group': g})
                schema.extend(fields[g])
        per_model.append((key_, schema))

    # One file per distinct schema, named after the first model that has it.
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

    rows = ''.join(f'    Field {{ key: "{k}", at: 0x{off:04X}, len: {ln}, kind: {rust} }},\n'
                   for k, (rust, off, ln) in sorted(table.items(), key=lambda kv: (kv[1][1], kv[0])))
    TABLE.write_text(f'''//! UV-17Pro family settings table — GENERATED by
//! `scripts/baofeng_uv17pro_family/gen_settings.py`, do not edit.
//!
//! Every setting CHIRP's `baofeng_uv17Pro.py` (b63b38d1) offers on any model
//! in the family, with where its bits sit in the image and how they are
//! encoded. The models share one layout, so a key means the same bytes on all
//! of them; which keys a model has, and each select's option list, are in its
//! form schema (`src-tauri/src/uv17pro_family/`), generated in the same run.
//! Withheld, because the sources disagree on the encoding: {', '.join(WITHHELD)}.
//!
//! {len(table)} keys.

/// How a field is stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {{
    /// One byte holding the index into the schema's option list.
    Index,
    /// `width` bits from bit `shift` (0 = least significant) holding the index.
    Bits {{ shift: u8, width: u8 }},
    /// One byte, 0 or 1.
    Bool,
    /// Eight bytes, one decimal digit each, the frequency in units of 10 Hz.
    VfoFreq,
    /// Six bytes, one decimal digit each, the offset in kHz.
    VfoOffset,
    /// DTMF digits as indexes into `0123456789ABCD*#`, padded 0xFF.
    Dtmf,
    /// Text, padded 0xFF.
    Text,
}}

/// One setting.
pub(crate) struct Field {{
    /// CHIRP's setting name, which is also the form schema's key.
    pub key: &'static str,
    /// Image offset.
    pub at: usize,
    /// Bytes.
    pub len: usize,
    pub kind: Kind,
}}

pub(crate) const FIELDS: &[Field] = &[
{rows}];
''')
    print(f'{len(table)} keys; {len(files)} schema file(s):')
    for k, why in WITHHELD.items():
        print(f'  withheld {k}: {why}')
    for text, key_ in files.items():
        n = sum(1 for f in json.loads(text) if f['type'] != 'section')
        print(f'  {key_}.json  {n} fields  <- ' + ', '.join(k for k, v in assign.items() if v == key_))


main()
