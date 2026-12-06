#!/usr/bin/env python3
"""Generate the Baofeng UV-6R settings table and form schema (#168).

One source for both ends: CHIRP's own `get_settings()` for `uv6r.UV6R`, run
headless, for which settings exist and where their bits sit (CHIRP's bitwise
element), then the vendor programmer's corrections (VENDOR) and the settings
only the vendor programmer offers (VENDOR_ONLY). Every correction names the
measurement it comes from (docs/radios/baofeng-uv6r.md, "Findings"). It emits

  * `src-tauri/src/radios/baofeng_uv6r/settings_table.rs` — every key, with its
    image offset and how it is encoded;
  * the form schema, `src-tauri/src/baofeng_uv6r/baofeng_uv6r.json`, keyed by
    CHIRP's own setting names (and, for a vendor-only setting, a name in the
    same style) so the oracle can drive CHIRP with the same keys.

Anything the generator cannot classify stops the run rather than being guessed.
Settings CHIRP offers that are not emitted are listed in WITHHELD, with why.

    CHIRP_SRC=<chirp checkout> python3.12 -I scripts/baofeng_uv6r/gen_settings.py

Evidence was taken at CHIRP b63b38d1 and Baofeng's UV6R.exe 1.10.
"""
import json, os, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/baofeng_uv6r/settings_table.rs'
SCHEMA = ROOT / 'src-tauri/src/baofeng_uv6r/baofeng_uv6r.json'
IMAGE_LEN = 0x2008

# Settings CHIRP offers that are deliberately not emitted. `chirp_oracle.py`
# reads this list (by prefix).
WITHHELD = {
    'squelch.': 'service menu: the factory squelch calibration for each level, not an operator '
                'setting; CHIRP itself marks level 0 read-only, and the vendor programmer never '
                'writes 0x1F40',
    'firmware_msg.': 'read-only in CHIRP (the firmware string)',
    'sixpoweron_msg.': 'read-only in CHIRP (the model and firmware date the radio identifies by)',
}

# Where the vendor programmer (UV6R.exe 1.10, measured in the VM) says other
# than CHIRP, the vendor's list or range. Same bytes, same bits: only what the
# form offers changes. `first` = the stored value of the first option.
STEDELAY = ['Off'] + ['%d ms' % x for x in range(100, 1100, 100)]
VENDOR = {
    # Optional dialog "Squelch Level": 0-9 (and the manual's menu 0).
    'settings.squelch': {'options': [str(i) for i in range(10)]},
    # "VOX": OFF, 0..10, stored 0..11 (manual menu 4: OFF/0-10). CHIRP offers
    # Off/1-10 and so labels every stored level one too high.
    'settings.vox': {'options': ['Off'] + [str(i) for i in range(11)]},
    # "ABR": OFF/1-5 (manual menu 6: OFF/1/2/3/4/5s). CHIRP offers 1-10.
    'settings.abr': {'options': ['Off', '1 s', '2 s', '3 s', '4 s', '5 s']},
    # "PTT_Delay": 0-30 (manual menu 20: 0,...,30ms). CHIRP takes 50.
    'pttlt': {'type': 'integer', 'min': 0, 'max': 30},
    # "A/B Channel Disp Way": the vendor's names for CHIRP's same three.
    'settings.mdfa': {'options': ['Channel', 'Channel+Name', 'Channel+Frequency']},
    'settings.mdfb': {'options': ['Channel', 'Channel+Name', 'Channel+Frequency']},
    # "Pass Rpert noise": OFF/100..1000 like "Pass Repeat noise(ms)". CHIRP
    # labels this one Off/1-10.
    'settings.rpste': {'options': STEDELAY},
    # DTMF Speed (On/Off Time): 80..2000 ms, stored from 3 (CHIRP: from 50).
    'ani.dtmfon': {'options': ['%d ms' % x for x in range(80, 2010, 10)], 'first': 3},
    'ani.dtmfoff': {'options': ['%d ms' % x for x in range(80, 2010, 10)], 'first': 3},
    # "DTMF" (tone burst, manual menu 34): OFF/1000/1450/1750/2100 Hz, and the
    # vendor stores 2100 as 4 — the whole byte, not CHIRP's `tcall:2`, which
    # cannot hold the fifth option CHIRP itself offers.
    'settings.tcall': {'rust': 'Kind::Index'},
}

# Settings only the vendor programmer offers, each measured with a unique
# old -> new pair (docs/radios/baofeng-uv6r.md). (key, label, at, len, kind,
# schema extra)
def _tones():
    from chirp import chirp_common
    from chirp.drivers import uv6r
    dcs = uv6r.UV6R.DTCS_CODES
    return (['Off'] + ['%.1f' % t for t in chirp_common.TONES]
            + ['D%03dN' % c for c in dcs] + ['D%03dI' % c for c in dcs])


VENDOR_ONLY = [
    # Optional dialog "BCL" checkbox (manual menu 23, VFO mode): 0x0E37 bit 0,
    # CHIRP's unknown05.
    ('settings.bcl', 'Busy Channel Lockout (VFO)', 0x0E37, 1, 'Kind::Bits { shift: 0, width: 1 }',
     {'type': 'boolean'}),
    # Optional dialog RX/TX QT/DQT per VFO (manual menus 10-13), at CHIRP's own
    # vfo rxtone/txtone: CTCSS x10, DCS index+1, inverted +0x69.
    ('vfo.a.rxtone', 'VFO A RX Tone', 0x0F16, 2, 'Kind::VfoTone', 'tones'),
    ('vfo.a.txtone', 'VFO A TX Tone', 0x0F18, 2, 'Kind::VfoTone', 'tones'),
    ('vfo.b.rxtone', 'VFO B RX Tone', 0x0F36, 2, 'Kind::VfoTone', 'tones'),
    ('vfo.b.txtone', 'VFO B TX Tone', 0x0F38, 2, 'Kind::VfoTone', 'tones'),
    # DTMF dialog "Group Code": 1-9, *, #, A-D stored as the list index.
    ('ani.groupcode', 'DTMF Group Code', 0x0C8A, 1, 'Kind::Index',
     {'type': 'select', 'options': list('123456789*#ABCD')}),
]

# Which tab (SETTINGS_GROUPS in src/lib/profiles.ts) each key lands on, by its
# last name part (or whole key for the odd ones).
GROUP = {
    'General': ['save', 'voice', 'almod', 'alarm', 'fmradio', 'reset', 'menu', 'keylock', 'autolk',
                'poweron_msg.line1', 'poweron_msg.line2', 'ponmsg'],
    'Display': ['abr', 'mdfa', 'mdfb', 'wtled', 'rxled', 'txled', 'displayab'],
    'Sounds': ['beep', 'roger'],
    'Transmit & Receive': ['squelch', 'vox', 'tdr', 'timeout', 'tcall', 'ste', 'rpste', 'rptrl',
                           'limits.vhf.lower', 'limits.vhf.upper', 'limits.uhf.lower',
                           'limits.uhf.upper', 'fm_presets'],
    'Memory & VFO': ['workmode', 'mrcha', 'mrchb', 'bcl', 'vfo.a.freq', 'vfo.b.freq', 'vfo.a.sftd',
                     'vfo.b.sftd', 'vfo.a.offset', 'vfo.b.offset', 'vfo.a.txpower', 'vfo.b.txpower',
                     'vfo.a.widenarr', 'vfo.b.widenarr', 'vfo.a.scode', 'vfo.b.scode',
                     'vfo.a.step', 'vfo.b.step', 'vfo.a.rxtone', 'vfo.a.txtone', 'vfo.b.rxtone',
                     'vfo.b.txtone'],
    'Scan': ['screv'],
    'DTMF & Signaling': ['dtmfst', 'pttid', 'pttlt'],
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
    from chirp.settings import RadioSetting
    for el in g:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


# A setting whose name is not the path to its bytes.
ELEMENT = {'pttlt': 'settings.pttlt'}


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
    from chirp import bitwise
    from chirp.settings import (RadioSettingValueList, RadioSettingValueBoolean,
                                RadioSettingValueString, RadioSettingValueInteger)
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
        return ({'type': 'integer', 'min': v.get_min(), 'max': v.get_max()}, 'Kind::Bbcd2', off, 2)
    if isinstance(v, RadioSettingValueString):
        # PTT-ID and ANI codes: 5 cells (CHIRP and the vendor's DTMF dialog).
        if key.startswith('pttid/') or key == 'ani.code':
            return {'type': 'text', 'max_length': 5}, 'Kind::Dtmf { max: 5 }', off, 5
        sys.exit(f'{key}: a text field the generator does not know')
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
    if isinstance(v, RadioSettingValueInteger):
        return ({'type': 'integer', 'min': v.get_min(), 'max': v.get_max()}, 'Kind::Index', off, 1)
    sys.exit(f'{key}: cannot classify {type(v).__name__}')


def label(key, chirp_label):
    # A DTMF code takes digits and `*` only (docs, finding 1): say so on the
    # field, since a code with anything else is not written.
    if key.startswith('pttid/') or key == 'ani.code':
        return f'{chirp_label} (0-9, *)'
    return {
        'pttlt': 'PTT ID Delay (ms)',
        'fm_presets': 'FM Preset (MHz)',
        'settings.reset': 'RESET Menu Enabled',
        'settings.menu': 'All Menus Enabled',
        'settings.abr': 'Backlight Timeout',
    }.get(key, chirp_label)


def vendorize(key, extra, rust):
    """Apply VENDOR to one CHIRP-derived field."""
    fix = VENDOR.get(key)
    if not fix:
        return extra, rust
    extra = dict(extra)
    if 'options' in fix:
        if extra.get('type') != 'select':
            sys.exit(f'{key}: vendor options for a {extra.get("type")}')
        extra['options'] = fix['options']
        if 'first' in fix:
            if rust != 'Kind::Index':
                sys.exit(f'{key}: an offset list on {rust}')
            rust = f'Kind::IndexFrom {{ first: {fix["first"]} }}'
        elif rust.startswith('Kind::Bits'):
            width = int(rust.split('width: ')[1].rstrip(' }'))
            if len(fix['options']) > (1 << width):
                sys.exit(f'{key}: {len(fix["options"])} options in {width} bits')
    if 'rust' in fix:
        if not rust.startswith('Kind::Bits { shift: 0,'):
            sys.exit(f'{key}: widening {rust}')
        rust = fix['rust']
    if fix.get('type') == 'integer':
        extra = {'type': 'integer', 'min': fix['min'], 'max': fix['max']}
    return extra, rust


def main():
    chirp_src = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
    sys.path.insert(0, chirp_src)
    import builtins; builtins._ = lambda s: s
    import logging; logging.disable(logging.CRITICAL)
    from chirp import memmap
    from chirp.drivers import uv6r

    # CHIRP's radio-authored image, for the STRUCTURE of get_settings() only.
    base = (Path(chirp_src) / 'tests/images/Baofeng_UV-6R.img').read_bytes()[:IMAGE_LEN]
    r = uv6r.UV6R(None)
    r._mmap = memmap.MemoryMapBytes(base)
    r.process_mmap()
    table = {}
    withheld_seen = {}
    fields = {g: [] for g in ORDER}
    for s in walk(r.get_settings()):
        key = s.get_name()
        why = withheld(key)
        if why:
            withheld_seen.setdefault(key.split('.')[0], why)
            continue
        el = resolve(r, key)
        extra, rust, off, ln = classify(key, s, el)
        extra, rust = vendorize(key, extra, rust)
        table[key] = (rust, off, ln)
        f = {'key': key, 'label': label(key, s.get_shortname())}
        f.update(extra)
        fields[group_of(key)].append(f)
    unused = set(VENDOR) - set(table)
    if unused:
        sys.exit(f'VENDOR names settings CHIRP does not offer: {sorted(unused)}')
    tones = _tones()
    for key, lab, off, ln, rust, extra in VENDOR_ONLY:
        if key in table:
            sys.exit(f'{key}: vendor-only, but CHIRP offers it')
        if extra == 'tones':
            extra = {'type': 'select', 'options': tones}
        table[key] = (rust, off, ln)
        f = {'key': key, 'label': lab}
        f.update(extra)
        fields[group_of(key)].append(f)

    schema = []
    for g in ORDER:
        if fields[g]:
            schema.append({'key': 'section-' + g.lower().replace(' & ', '-').replace(' ', '-'),
                           'label': g, 'type': 'section', 'group': g})
            schema.extend(fields[g])
    SCHEMA.parent.mkdir(exist_ok=True)
    SCHEMA.write_text(json.dumps(schema, indent=1) + '\n')

    rows = ''.join(f'    Field {{ key: "{k}", at: 0x{off:04X}, len: {ln}, kind: {rust} }},\n'
                   for k, (rust, off, ln) in sorted(table.items(), key=lambda kv: (kv[1][1], kv[0])))
    withheld_doc = ''.join(f'//! - `{k}…`: {why}\n' for k, why in WITHHELD.items())
    vendor_doc = ''.join(f'//! - `{k}`\n' for k in sorted(VENDOR))
    only_doc = ''.join(f'//! - `{k}`\n' for k, *_ in VENDOR_ONLY)
    TABLE.write_text(f'''//! Baofeng UV-6R settings table — GENERATED by
//! `scripts/baofeng_uv6r/gen_settings.py`, do not edit.
//!
//! Every setting CHIRP's `uv6r.py` (b63b38d1) offers, with where its bits sit
//! in the image (radio address = image offset) and how they are encoded, and
//! the settings only Baofeng's programmer (UV6R.exe 1.10) offers. The options
//! and ranges are in the form schema (`src-tauri/src/baofeng_uv6r/`),
//! generated in the same run. These take the vendor programmer's list or range
//! over CHIRP's (same bytes):
//!
{vendor_doc}//!
//! These are the vendor programmer's alone, each measured in it:
//!
{only_doc}//!
//! CHIRP offers these too, and they are withheld:
//!
{withheld_doc}//!
//! {len(table)} keys.

/// How a field is stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {{
    /// One byte holding the value (a select's index, or an integer).
    Index,
    /// One byte holding a select's index plus `first` (the vendor's list
    /// starts part-way into the radio's).
    IndexFrom {{ first: u8 }},
    /// `width` bits from bit `shift` (0 = least significant): a select's
    /// index, a boolean, or an integer.
    Bits {{ shift: u8, width: u8 }},
    /// Eight bytes, one decimal digit each, the frequency in units of 10 Hz.
    VfoFreq,
    /// Six bytes, one decimal digit each, the offset in kHz.
    VfoOffset,
    /// Little-endian u16: 0 off, CHIRP's tone x10, or a DCS code's index + 1
    /// (+0x69 inverted) — the channel encoding, at the VFO.
    VfoTone,
    /// A DTMF code of 0-9 and `*` (0x0E), as the vendor programmer writes and
    /// reads them; padded 0xFF; at most `max` digits. A-D and `#` are not
    /// offered: the programmer's writer and reader disagree on them.
    Dtmf {{ max: usize }},
    /// Big-endian u16 holding the broadcast FM preset in 100 kHz units, either
    /// absolute or less 65 MHz, whichever the stored value already uses.
    FmPreset,
    /// Two bytes of big-endian BCD, a whole number of MHz.
    Bbcd2,
    /// Text, padded with spaces.
    Text,
}}

/// One setting.
pub(crate) struct Field {{
    /// CHIRP's setting name (or the vendor-only key), which is also the form
    /// schema's key.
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
    n = sum(1 for f in schema if f['type'] != 'section')
    print(f'{len(table)} keys, {n} form fields')
    for k, why in withheld_seen.items():
        print(f'  withheld {k}…: {why}')


if __name__ == '__main__':
    main()
