#!/usr/bin/env python3
"""Generate the BTECH UV-5X3 / MTC UV-5R-3 settings table and form schemas (#168).

One source for both ends: CHIRP's own `get_settings()` for both classes in
`chirp/drivers/uv5x3.py`, run headless. For every RadioSetting it records the
name, label, kind, option list or range, and where its bits sit in the image
(CHIRP's bitwise element), and emits

  * `src-tauri/src/radios/btech_uv5x3/settings_table.rs` — every key either
    model offers, with its image offset and how it is encoded;
  * one form schema per model, `src-tauri/src/btech_uv5x3/<driver_key>.json`,
    keyed by CHIRP's own setting names so the oracle can drive CHIRP with the
    same keys.

Anything the generator cannot classify stops the run rather than being guessed.
Settings CHIRP offers that are not emitted are listed in WITHHELD, with why.

    CHIRP_SRC=<chirp checkout> python3.12 -I scripts/btech_uv5x3/gen_settings.py

Evidence in docs/radios/btech-uv5x3.md was taken at CHIRP b63b38d1.
"""
import json, os, sys
from pathlib import Path

CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, bitwise
from chirp.settings import RadioSetting, RadioSettingValueList, RadioSettingValueBoolean, \
    RadioSettingValueString, RadioSettingValueInteger, RadioSettingValueFloat
from chirp.drivers import uv5x3 as m

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/btech_uv5x3/settings_table.rs'
SCHEMAS = ROOT / 'src-tauri/src/btech_uv5x3'
# CHIRP's image, for the STRUCTURE of get_settings() only (which keys exist and
# where they sit). Its saved-VFO and FM bytes were hand-edited by CHIRP in
# 3ccfa651; nothing here reads a value from it.
BASE = Path(CHIRP_SRC) / 'tests/images/BTECH_UV-5X3.img'
IMAGE_LEN = 0x200E

MODELS = [('btech_uv5x3', 'UV5X3'), ('mtc_uv5r3', 'MTCUV5R3Radio')]

# Settings CHIRP offers that are deliberately not emitted. `chirp_oracle.py`
# reads this list (by prefix).
WITHHELD = {
    'squelch.': 'service menu: the factory squelch calibration for each band, not an operator '
                'setting; CHIRP itself marks level 0 read-only',
    'firmware_msg.': 'read-only in CHIRP (the firmware string)',
    'sixpoweron_msg.': 'read-only in CHIRP',
    'subvfo': 'saved VFOs: the radio-authored image (before CHIRP edited it in 3ccfa651) holds '
              '470.625 MHz in the slot CHIRP labels VHF2, so which slot is which band is unproven',
}

# Band-limit ranges per model, as integers in MHz. CHIRP picks them by the
# firmware string; a schema is per model, so the UV-5X3's is the union of its
# three firmwares' and the encoder checks the image's own firmware (see
# `settings.rs`). The MTC's are what CHIRP intended for 5R31709 — its test
# `== ("UVVG302" or "5R31709")` only ever matches UVVG302, so CHIRP actually
# offers 130-179 there; 136-174 is the narrower of the two and its own
# VALID_BANDS.
LIMITS = {
    'btech_uv5x3': {'vhf': (130, 179), 'vhf2': (200, 230), 'uhf': (400, 520)},
    'mtc_uv5r3': {'vhf': (136, 174), 'vhf2': (200, 260), 'uhf': (400, 520)},
}

# Which tab (SETTINGS_GROUPS in src/lib/profiles.ts) each key lands on, by its
# last name part (or whole key for the odd ones).
GROUP = {
    'General': ['save', 'voice', 'almod', 'alarm', 'fmradio', 'reset', 'menu', 'keylock',
                'poweron_msg.line1', 'poweron_msg.line2', 'ponmsg'],
    'Display': ['abr', 'mdfa', 'mdfb', 'sync', 'wtled', 'rxled', 'txled', 'displayab'],
    'Sounds': ['beep', 'roger'],
    'Transmit & Receive': ['squelch', 'vox', 'tdr', 'timeout', 'tdrab', 'ste', 'rpste', 'rptrl',
                           'limits.vhf.lower', 'limits.vhf.upper', 'limits.vhf2.lower',
                           'limits.vhf2.upper', 'limits.uhf.lower', 'limits.uhf.upper',
                           'fm_presets'],
    'Memory & VFO': ['workmode', 'mrcha', 'mrchb', 'vfo.a.freq', 'vfo.b.freq', 'vfo.a.sftd',
                     'vfo.b.sftd', 'vfo.a.offset', 'vfo.b.offset', 'vfo.a.txpower', 'vfo.b.txpower',
                     'vfo.a.widenarr', 'vfo.b.widenarr', 'vfo.a.scode', 'vfo.b.scode',
                     'vfo.a.step', 'vfo.b.step'],
    'Scan': ['screv'],
    'DTMF & Signaling': ['dtmfst', 'pttid', 'pttlt', 'dani', 'dtmfg'],
}
ORDER = list(GROUP)


def group_of(key):
    if key.startswith('pttid/') or key.startswith('ani.'):
        return 'DTMF & Signaling'
    for g, names in GROUP.items():
        if key in names or key.split('.')[-1] in names:
            return g
    sys.exit(f'no group for {key}')


def withheld(key):
    return next((why for p, why in WITHHELD.items() if key.startswith(p)), None)


def walk(g):
    for el in g:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


# A setting whose name is not the path to its bytes (CHIRP names it one thing
# and stores it in another).
ELEMENT = {'pttlt': 'settings.pttlt', 'ani.alarm': 'ani.alarmcode'}


def resolve(r, name):
    obj = r._memobj
    for bit in ELEMENT.get(name, name).split('.'):
        if '/' in bit:
            bit, i = bit.split('/', 1)
            obj = getattr(obj, bit)[int(i)]
        else:
            obj = getattr(obj, bit)
    return obj


def classify(key, s, el):
    """(schema extras, rust kind expression, offset, length) or exit."""
    v = s.value
    off = el.get_offset()
    if key.endswith('.freq') and key.startswith('vfo.'):
        return {'type': 'text', 'max_length': 10}, 'Kind::VfoFreq', off, 8
    if key.endswith('.offset') and key.startswith('vfo.'):
        return {'type': 'text', 'max_length': 10}, 'Kind::VfoOffset', off, 6
    if key == 'fm_presets':
        return {'type': 'text', 'max_length': 5}, 'Kind::FmPreset', off, 2
    if key.startswith('poweron_msg.'):
        return {'type': 'text', 'max_length': 7}, 'Kind::Text', off, 7
    if key.startswith('limits.'):
        return None, 'Kind::Bbcd2', off, 2
    if key in ('ani.groupcode', 'ani.spacecode'):
        return ({'type': 'select', 'options': list(v.get_options())}, 'Kind::DtmfSpecial', off, 1)
    if isinstance(v, RadioSettingValueString):
        n = len(el)
        if key.startswith('pttid/'):
            # CHIRP allows 16; the manual: "programmed with software and are up
            # to 5 digits each" (menu 17). Same bytes as CHIRP for <= 5.
            return {'type': 'text', 'max_length': 5}, f'Kind::Dtmf {{ max: 5 }}', off, n
        return {'type': 'text', 'max_length': n}, f'Kind::Dtmf {{ max: {n} }}', off, n
    if s.has_apply_callback():
        sys.exit(f'{key}: an apply callback the generator does not know')
    if isinstance(el, bitwise.bitDataElement):
        shift = el._shift - el._nbits
        bits = f'shift: {shift}, width: {el._nbits}'
        if isinstance(v, RadioSettingValueList):
            return {'type': 'select', 'options': list(v.get_options())}, f'Kind::Bits {{ {bits} }}', off, 1
        if isinstance(v, RadioSettingValueBoolean):
            if el._nbits != 1:
                sys.exit(f'{key}: a boolean of {el._nbits} bits')
            return {'type': 'boolean'}, f'Kind::Bits {{ {bits} }}', off, 1
        if isinstance(v, RadioSettingValueInteger):
            return ({'type': 'integer', 'min': v.get_min(), 'max': v.get_max()},
                    f'Kind::Bits {{ {bits} }}', off, 1)
        sys.exit(f'{key}: a bit field of {type(v).__name__}')
    if el.size() != 8:
        sys.exit(f'{key}: {el.size()} bits, not a byte')
    if isinstance(v, RadioSettingValueList):
        return {'type': 'select', 'options': list(v.get_options())}, 'Kind::Index', off, 1
    if isinstance(v, RadioSettingValueBoolean):
        return {'type': 'boolean'}, 'Kind::Bits { shift: 0, width: 8 }', off, 1
    if isinstance(v, RadioSettingValueInteger):
        return ({'type': 'integer', 'min': v.get_min(), 'max': v.get_max()}, 'Kind::Index', off, 1)
    sys.exit(f'{key}: cannot classify {type(v).__name__}')


def label(key, chirp_label):
    return {
        'pttlt': 'PTT ID Delay (ms)',
        'fm_presets': 'FM Preset (MHz)',
        'settings.reset': 'RESET Menu Enabled',
        'settings.menu': 'All Menus Enabled',
    }.get(key, chirp_label)


def main():
    base = BASE.read_bytes()[:IMAGE_LEN]
    table = {}
    withheld_seen = {}
    files = {}
    for key_, cls_name in MODELS:
        cls = getattr(m, cls_name)
        r = cls(None)
        r._mmap = memmap.MemoryMapBytes(base)
        r.process_mmap()
        fields = {g: [] for g in ORDER}
        for s in walk(r.get_settings()):
            key = s.get_name()
            why = withheld(key)
            if why:
                withheld_seen.setdefault(key.split('.')[0].split('/')[0], why)
                continue
            el = resolve(r, key)
            extra, rust, off, ln = classify(key, s, el)
            if key.startswith('limits.'):
                band = key.split('.')[1]
                lo, hi = LIMITS[key_][band]
                extra = {'type': 'integer', 'min': lo, 'max': hi}
            if key in table and table[key] != (rust, off, ln):
                sys.exit(f'{key}: {table[key]} on one model, {(rust, off, ln)} on {key_}')
            table[key] = (rust, off, ln)
            f = {'key': key, 'label': label(key, s.get_shortname())}
            f.update(extra)
            fields[group_of(key)].append(f)
        schema = []
        for g in ORDER:
            if fields[g]:
                schema.append({'key': 'section-' + g.lower().replace(' & ', '-').replace(' ', '-'),
                               'label': g, 'type': 'section', 'group': g})
                schema.extend(fields[g])
        files[key_] = schema

    SCHEMAS.mkdir(exist_ok=True)
    for old in SCHEMAS.glob('*.json'):
        old.unlink()
    for key_, schema in files.items():
        (SCHEMAS / f'{key_}.json').write_text(json.dumps(schema, indent=1) + '\n')

    rows = ''.join(f'    Field {{ key: "{k}", at: 0x{off:04X}, len: {ln}, kind: {rust} }},\n'
                   for k, (rust, off, ln) in sorted(table.items(), key=lambda kv: (kv[1][1], kv[0])))
    withheld_doc = ''.join(f'//! - `{k}…`: {why}\n' for k, why in WITHHELD.items())
    TABLE.write_text(f'''//! BTECH UV-5X3 / MTC UV-5R-3 settings table — GENERATED by
//! `scripts/btech_uv5x3/gen_settings.py`, do not edit.
//!
//! Every setting CHIRP's `uv5x3.py` (b63b38d1) offers on either model, with
//! where its bits sit in the image (radio address = image offset) and how
//! they are encoded. Which keys a model has, each select's options and each
//! integer's range are in its form schema (`src-tauri/src/btech_uv5x3/`),
//! generated in the same run. CHIRP offers these too, and they are withheld:
//!
{withheld_doc}//!
//! {len(table)} keys.

/// How a field is stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {{
    /// One byte holding the value (a select's index, or an integer).
    Index,
    /// `width` bits from bit `shift` (0 = least significant): a select's
    /// index, a boolean, or an integer.
    Bits {{ shift: u8, width: u8 }},
    /// Eight bytes, one decimal digit each, the frequency in units of 10 Hz.
    VfoFreq,
    /// Six bytes, one decimal digit each, the offset in kHz.
    VfoOffset,
    /// DTMF digits as indexes into ` 1234567890*#ABCD` (CHIRP's `DTMF_CHARS`),
    /// padded 0xFF to the cell's length; at most `max` digits.
    Dtmf {{ max: usize }},
    /// One byte holding a DTMF digit's code: * 0x0B, # 0x0C, A 0x0D, B 0x0E,
    /// C 0x0F, D 0x00 (CHIRP `LIST_DTMF_SPECIAL_VALUES`).
    DtmfSpecial,
    /// Big-endian u16 holding the broadcast FM preset in 100 kHz units, either
    /// absolute or less 65 MHz, whichever the stored value already uses.
    FmPreset,
    /// Two bytes of big-endian BCD, a whole number of MHz.
    Bbcd2,
    /// Text, padded 0xFF.
    Text,
}}

/// One setting.
pub(crate) struct Field {{
    /// CHIRP's setting name, which is also the form schema's key.
    pub key: &'static str,
    /// Image offset (= radio address).
    pub at: usize,
    /// Bytes.
    pub len: usize,
    pub kind: Kind,
}}

pub(crate) const FIELDS: &[Field] = &[
{rows}];
''')
    print(f'{len(table)} keys')
    for k, why in withheld_seen.items():
        print(f'  withheld {k}…: {why}')
    for key_, schema in files.items():
        n = sum(1 for f in schema if f['type'] != 'section')
        print(f'  {key_}.json  {n} fields')


main()
