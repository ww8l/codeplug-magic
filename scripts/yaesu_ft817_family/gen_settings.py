#!/usr/bin/env python3
"""Generate the FT-817 / FT-817ND / FT-818ND settings table and form schemas (#168).

One source for both ends: CHIRP's own `get_settings()` (`ft817.FT817NDUSRadio`,
the class that offers every setting, EMERGENCY included), run headless, for
which settings exist and where their bits sit (CHIRP's bitwise elements). Then
the corrections the second sources settle (FIX) and the settings withheld
(WITHHELD), each with its evidence — docs/radios/yaesu-ft817-family.md,
"Settings". It emits

  * `src-tauri/src/radios/yaesu_ft817/settings_table.rs` — every key, its
    offset and how it is stored;
  * the form schemas, `src-tauri/src/yaesu_ft817/ft817.json` (the original
    FT-817: two colours, no EMERGENCY) and `ft817nd.json` (FT-817ND and
    FT-818ND), keyed by CHIRP's own setting names so the oracle can drive CHIRP
    with the same keys.

The settings block (0x04-0x29) is at the same address in all three layouts;
the CW ID call sign is not, so its row carries the layout's offset at run time.

Second sources: KA7OEI's and FT817COMM's CAT EEPROM maps (clone offset =
EEPROM address - 0x53 up to the VFOs), the FT-817ND and FT-818ND operating
manuals' menu tables, and the manual defaults against the settings blocks of
the nine radio-written images (CHIRP's four, FTBasicMMO's five samples).
Anything the generator cannot classify stops the run rather than being guessed.

    CHIRP_SRC=<chirp checkout> python3.12 -I scripts/yaesu_ft817_family/gen_settings.py

Evidence was taken at CHIRP b63b38d1.
"""
import json, os, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/yaesu_ft817/settings_table.rs'
SCHEMA_DIR = ROOT / 'src-tauri/src/yaesu_ft817'

# Settings CHIRP offers that are not emitted, and why.
WITHHELD = {
    'dig_shift': 'menu 27: byte order disputed — CHIRP reads `il16` (low byte first), KA7OEI and '
                 'FT817COMM both read the high byte first; every image holds 0, which cannot tell',
    'dig_disp': 'menu 24: the same byte-order dispute as DIG SHIFT',
    'pri': 'panel PRI: KA7OEI and FT817COMM put it at bit 4, CHIRP at bit 3 (DW the other way '
           'round); the images cannot tell',
    'dw': 'panel DW: see PRI',
    'scn_mode': 'panel scan: KA7OEI and FT817COMM code up/down as 10/11, CHIRP as 1/2 (and a '
                'fourth, PMS); and it is the scan the radio is running, not a setting',
    'spl': 'panel SPL: the VFO split the [A/B] keys toggle — operating state, not a setting',
    'fst': 'panel FST: the fast-tuning key\'s state — operating state, not a setting',
    'lock': 'panel LOCK: the lock key\'s state — operating state, not a setting',
}

# Corrections to CHIRP, each settled by a second source.
FIX = {
    # Menu 51 VOX GAIN: 1 ~ 100 in both manuals and KA7OEI. CHIRP takes 0.
    'vox_gain': {'min': 1},
}

# Menu numbers and the manuals' names (FT-817ND/FT-818ND operating manuals,
# "Menu Mode" tables; the original FT-817's numbering is the same by KA7OEI's
# map). Panel functions carry no menu number.
MENU = {
    'ars_144': (1, '144 MHz ARS'), 'ars_430': (2, '430 MHz ARS'),
    'pkt9600_mic': (3, '9600 Mic Level'), 'disable_amfm_dial': (4, 'AM&FM Dial'),
    'am_mic': (5, 'AM Mic Level'),
    'hf_antenna': (7, 'HF Antenna'), 'sixm_antenna': (7, '6 m Antenna'),
    'bc_antenna': (7, 'FM Broadcast Antenna'), 'air_antenna': (7, 'Air Band Antenna'),
    'vhf_antenna': (7, 'VHF Antenna'), 'uhf_antenna': (7, 'UHF Antenna'),
    'apo_time': (8, 'Auto Power Off'), 'arts_beep': (9, 'ARTS Beep'),
    'backlight': (10, 'Backlight'), 'batt_chg': (11, 'Battery Charge Time'),
    'beep_freq': (12, 'Beep Frequency'), 'beep_volume': (13, 'Beep Volume'),
    'cat_rate': (14, 'CAT Rate'), 'color': (15, 'Display Colour'),
    'contrast': (16, 'Contrast'), 'cw_delay': (17, 'CW Delay (x10 ms)'),
    'cw_id': (18, 'CW ID (ARTS)'), 'cw_paddle': (19, 'CW Paddle'), 'cw_pitch': (20, 'CW Pitch'),
    'cw_speed': (21, 'CW Speed'), 'cw_weight': (22, 'CW Weight'),
    'dig_mic': (25, 'DIG Mic Level'), 'dig_mode': (26, 'DIG Mode'),
    'emergency': (28, 'Emergency (Alaska channel, US radios)'), 'fm_mic': (29, 'FM Mic Level'),
    'callsign': (31, 'CW ID Call Sign'), 'lock_mode': (32, 'Lock Mode'),
    'main_step': (33, 'Main Dial Step'), 'mem_group': (34, 'Memory Groups'),
    'mic_key': (36, 'Mic Key (CW)'), 'mic_scan': (37, 'Mic Scan'),
    'op_filter': (38, 'Optional Filter'), 'pkt_mic': (39, 'Packet Mic Level'),
    'pkt_rate': (40, 'Packet Rate'), 'resume_scan': (41, 'Scan Resume'), 'scope': (43, 'Scope'),
    'sidetone': (44, 'CW Sidetone Volume'), 'sql_rf_gain': (45, 'SQL/RF-Gain Knob'),
    'ssb_mic': (46, 'SSB Mic Level'), 'tot_time': (49, 'Time-Out Timer (min)'),
    'vox_delay': (50, 'VOX Delay (x100 ms)'), 'vox_gain': (51, 'VOX Gain'),
    'extended_menu': (52, 'Extended Menus'), 'dcs_inv': (53, 'DCS Inversion'),
    'r_lsb_car': (54, 'RX LSB Carrier (x10 Hz)'), 'r_usb_car': (55, 'RX USB Carrier (x10 Hz)'),
    't_lsb_car': (56, 'TX LSB Carrier (x10 Hz)'), 't_usb_car': (57, 'TX USB Carrier (x10 Hz)'),
    'tx_power': (None, 'TX Power'), 'vox': (None, 'VOX'), 'bk': (None, 'CW Semi Break-In (BK)'),
    'kyr': (None, 'CW Keyer (KYR)'), 'agc': (None, 'AGC'), 'nb': (None, 'Noise Blanker'),
    'pwr_meter_mode': (None, 'Meter'), 'art': (None, 'ARTS'),
}

GROUP = {
    'General': ['apo_time', 'batt_chg', 'cat_rate', 'lock_mode', 'mic_scan', 'mic_key',
                'disable_amfm_dial', 'sql_rf_gain', 'main_step', 'extended_menu', 'emergency'],
    'Display': ['backlight', 'color', 'contrast', 'scope', 'pwr_meter_mode'],
    'Sounds': ['beep_freq', 'beep_volume', 'arts_beep', 'sidetone'],
    'Transmit & Receive': ['tx_power', 'ssb_mic', 'am_mic', 'fm_mic', 'vox', 'vox_gain', 'vox_delay',
                           'tot_time', 'agc', 'nb', 'op_filter', 'ars_144', 'ars_430', 'dcs_inv',
                           'r_lsb_car', 'r_usb_car', 't_lsb_car', 't_usb_car', 'art', 'cw_id',
                           'callsign'],
    'Memory & VFO': ['mem_group'],
    'Scan': ['resume_scan'],
    'Keys': ['cw_paddle', 'cw_pitch', 'cw_speed', 'cw_weight', 'cw_delay', 'bk', 'kyr'],
    'Digital': ['dig_mode', 'dig_mic', 'pkt_mic', 'pkt9600_mic', 'pkt_rate'],
    'Connections': ['hf_antenna', 'sixm_antenna', 'bc_antenna', 'air_antenna', 'vhf_antenna',
                    'uhf_antenna'],
}
ORDER = list(GROUP)

# The original FT-817 has two colours (KA7OEI, FT817COMM: one bit, Blue/Amber)
# and no US form, so no EMERGENCY to write.
FT817_ONLY_OPTIONS = {'color': ['Blue', 'Amber']}
FT817_SKIP = {'emergency'}


def group_of(key):
    for g, names in GROUP.items():
        if key in names:
            return g
    sys.exit(f'no group for {key}')


def walk(g):
    from chirp.settings import RadioSetting
    for el in g:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


def classify(key, s, el):
    """(schema extras, rust kind, offset, bias) or exit."""
    from chirp import bitwise
    from chirp.settings import (RadioSettingValueList, RadioSettingValueBoolean,
                                RadioSettingValueString, RadioSettingValueInteger)
    v = s.value
    if key == 'callsign':
        if not isinstance(v, RadioSettingValueString):
            sys.exit('callsign: not a string')
        return {'type': 'text', 'max_length': 7}, 'Kind::Callsign', 0, 0
    off = el.get_offset()
    if not 0x04 <= off < 0x2A:
        sys.exit(f'{key}: at 0x{off:X}, outside the settings block')
    if isinstance(el, bitwise.bitDataElement):
        shift = el._shift - el._nbits
        kind = f'Kind::Bits {{ shift: {shift}, width: {el._nbits} }}'
        if isinstance(v, RadioSettingValueList):
            if len(v.get_options()) > (1 << el._nbits):
                sys.exit(f'{key}: {len(v.get_options())} options in {el._nbits} bits')
            return {'type': 'select', 'options': list(v.get_options())}, kind, off, 0
        if isinstance(v, RadioSettingValueBoolean):
            if el._nbits != 1:
                sys.exit(f'{key}: a boolean of {el._nbits} bits')
            return {'type': 'boolean'}, kind, off, 0
        if isinstance(v, RadioSettingValueInteger):
            # CHIRP shows contrast as stored - 1 (and writes shown + 1); KA7OEI
            # ("0010 = 1") and FT817COMM agree, and the manual default 5 is
            # stored as 6 in eight of the nine images.
            bias = 1 if key == 'contrast' else 0
            if v.get_max() + bias >= (1 << el._nbits):
                sys.exit(f'{key}: {v.get_max()} does not fit {el._nbits} bits')
            return {'type': 'integer', 'min': v.get_min(), 'max': v.get_max()}, kind, off, bias
        sys.exit(f'{key}: a bit field of {type(v).__name__}')
    if el.size() != 8:
        sys.exit(f'{key}: {el.size()} bits, not a byte')
    if isinstance(v, RadioSettingValueInteger):
        if v.get_min() < 0:
            # i8 carrier points: two's complement (CHIRP i8; FT817COMM 256 - n).
            return {'type': 'integer', 'min': v.get_min(), 'max': v.get_max()}, 'Kind::Signed', off, 0
        # A whole byte holding the shown value (CW DELAY).
        return {'type': 'integer', 'min': v.get_min(), 'max': v.get_max()}, \
            'Kind::Bits { shift: 0, width: 8 }', off, 0
    sys.exit(f'{key}: cannot classify {type(v).__name__}')


def main():
    chirp_src = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
    sys.path.insert(0, chirp_src)
    import builtins; builtins._ = lambda s: s
    import logging; logging.disable(logging.CRITICAL)
    from chirp import memmap
    from chirp.drivers import ft817

    cls = ft817.FT817NDUSRadio
    base = (Path(chirp_src) / 'tests/images/Yaesu_FT-817ND_US.img').read_bytes()[:cls._memsize]
    r = cls(None)
    r._mmap = memmap.MemoryMapBytes(base)
    r.process_mmap()

    table = {}
    fields = {g: [] for g in ORDER}
    seen_withheld = set()
    for s in walk(r.get_settings()):
        key = s.get_name()
        if key in WITHHELD:
            seen_withheld.add(key)
            continue
        if key not in MENU:
            sys.exit(f'{key}: CHIRP offers it and MENU does not name it')
        el = None if key == 'callsign' else getattr(r._memobj.settings, key)
        extra, rust, off, bias = classify(key, s, el)
        extra.update(FIX.get(key, {}))
        table[key] = (rust, off, bias)
        menu, label = MENU[key]
        f = {'key': key, 'label': f'{label} (menu {menu:02d})' if menu else label}
        f.update(extra)
        fields[group_of(key)].append(f)
    for missing in set(WITHHELD) - seen_withheld:
        sys.exit(f'WITHHELD names {missing}, which CHIRP does not offer')
    for missing in set(MENU) - set(table):
        sys.exit(f'MENU names {missing}, which CHIRP does not offer')

    def schema(options=None, skip=()):
        out = []
        for g in ORDER:
            fs = []
            for f in fields[g]:
                if f['key'] in skip:
                    continue
                f = dict(f)
                if options and f['key'] in options:
                    f['options'] = options[f['key']]
                fs.append(f)
            if fs:
                out.append({'key': 'section-' + g.lower().replace(' & ', '-').replace(' ', '-'),
                            'label': g, 'type': 'section', 'group': g})
                out.extend(fs)
        return out

    SCHEMA_DIR.mkdir(exist_ok=True)
    (SCHEMA_DIR / 'ft817nd.json').write_text(json.dumps(schema(), indent=1) + '\n')
    (SCHEMA_DIR / 'ft817.json').write_text(
        json.dumps(schema(FT817_ONLY_OPTIONS, FT817_SKIP), indent=1) + '\n')

    rows = ''.join(
        f'    Field {{ key: "{k}", at: 0x{off:02X}, kind: {rust}, bias: {bias} }},\n'
        for k, (rust, off, bias) in sorted(table.items(), key=lambda kv: (kv[1][1], kv[0])))
    withheld_doc = ''.join(f'//! - `{k}`: {why}\n' for k, why in WITHHELD.items())
    fix_doc = ''.join(f'//! - `{k}`: {v}\n' for k, v in FIX.items())
    TABLE.write_text(f'''//! FT-817 / FT-817ND / FT-818ND settings table — GENERATED by
//! `scripts/yaesu_ft817_family/gen_settings.py`, do not edit.
//!
//! Every setting CHIRP's `ft817.py` (b63b38d1) offers, less those withheld,
//! with where its bits sit. The settings block is at 0x04-0x29 in all three
//! layouts; the CW ID call sign's offset is the layout's. Options and ranges
//! are in the form schemas (`src-tauri/src/yaesu_ft817/`), generated in the
//! same run. Corrections to CHIRP's ranges, settled by a second source:
//!
{fix_doc}//!
//! CHIRP offers these too, and they are withheld:
//!
{withheld_doc}//!
//! {len(table)} keys.

/// How a field is stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {{
    /// `width` bits from bit `shift` (0 = least significant): a select's
    /// index, a boolean, or an integer stored as shown + `bias`.
    Bits {{ shift: u8, width: u8 }},
    /// One byte, two's complement (the carrier points).
    Signed,
    /// The 7-cell CW ID call sign at the layout's offset, one index each into
    /// `0-9 A-Z space`.
    Callsign,
}}

pub(crate) struct Field {{
    pub key: &'static str,
    /// Image offset (the settings block); 0 for the call sign.
    pub at: usize,
    pub kind: Kind,
    /// Stored = shown + bias (CONTRAST).
    pub bias: u8,
}}

pub(crate) const FIELDS: &[Field] = &[
{rows}];
''')
    print(f'{len(table)} keys; withheld {sorted(WITHHELD)}')


if __name__ == '__main__':
    main()
