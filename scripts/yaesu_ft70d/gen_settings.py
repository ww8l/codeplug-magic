#!/usr/bin/env python3
"""Generate the Yaesu FT-70D settings table and form schema (#168).

One sheet, below, for both ends:

  * `src-tauri/src/radios/yaesu_ft70d/settings_table.rs` — every key, its offset
    and how it is stored;
  * `src-tauri/src/yaesu_ft70d/ft70d.json` — the profile form.

Offsets are clone-image coordinates (CHIRP's). Two sources place every row:
CHIRP's `chirp/drivers/ft70.py` (7dd6b67) and Yaesu's own FT-70D programmer,
ADMS-10 1.0.1.0 (its data is the clone body, so its offsets + 10). Menu
numbers, names and defaults are the FT-70DR/DE Advance Manual's Set Mode table
(pp. 25-27). The option ORDER is the stored index. Rows only one source has say
so (`ONLY`), and where the two disagree:

  * BEP.STB (menu 7): ADMS-10 stores ON as 1; CHIRP lists 0 = On, 1 = Off. The
    manual's default is ON and Yaesu's factory image, shipped inside ADMS-10,
    stores 1. ADMS-10 is followed.
  * DTMF cells 14 and 15 are `*` and `#` (ADMS-10); CHIRP shows them E and F.

    python3 scripts/yaesu_ft70d/gen_settings.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/yaesu_ft70d/settings_table.rs'
SCHEMA = ROOT / 'src-tauri/src/yaesu_ft70d/ft70d.json'

TENTHS = [f'{x / 10:.1f} s' for x in range(1, 10)] + [f'{x / 2:.1f} s' for x in range(2, 21)]
RESUME = [f'{x / 2:.1f} s' for x in range(4, 21)] + ['BUSY', 'HOLD']
RXSAVE = (['OFF'] + [f'{x / 10:.1f} s' for x in range(2, 10)] + [f'{x / 2:.1f} s' for x in range(2, 21)]
          + [f'{x}.0 s' for x in range(15, 61, 5)])
DGID = [f'{x:02d}' for x in range(100)]
PAGER = [f'{x:02d}' for x in range(1, 51)]
LEVELS = lambda a, b: [f'LEVEL {x}' for x in range(a, b + 1)]

# What [F]+[7] (P1) and [F]+[8] (P2) open: ADMS-10's list, and the code its
# ADMStoFT70D_KeyList stores for each. Its P1 / P2 factory values, 12 and 58,
# are the manual's DC VLT and RX MOD.
P_KEYS = [
    ('ANT ATT', 1), ('APO', 2), ('BCLO', 3), ('BEEP', 4), ('BEEP LEVEL', 5), ('BEEP EDGE', 6),
    ('BEEP STANDBY', 7), ('BELL', 8), ('BANK NAME', 9), ('BUSY LED', 10), ('CLOCK SHIFT', 11),
    ('DC VOLT', 12), ('DCS INVERT', 14), ('DIMMER', 15), ('DIGITAL POPUP', 16), ('DIGITAL VW', 17),
    ('DP-ID', 24), ('DTMF DELAY', 26), ('DTMF CODE SET', 27), ('DTMF SPEED', 28), ('DW INTERVAL', 29),
    ('DW RESUME', 30), ('DW REVERT', 31), ('GM RINGER', 33), ('GM INTERVAL', 34), ('HOME/REV', 35),
    ('HOME->VFO', 36), ('LAMP', 37), ('LED LIGHT', 38), ('LOCK', 39), ('MIC GAIN', 40),
    ('MON/T-CALL', 41), ('MEMORY NAME', 42), ('MEM WRITE MODE', 43), ('NAME/FREQ', 44),
    ('OPEN MESSAGE', 45), ('PAGER ANS BACK', 46), ('PAGER RX CODE', 47), ('PAGER TX CODE', 48),
    ('PASSWORD', 49), ('PASSWORD WRITE', 50), ('PTT DELAY', 52), ('RADIO ID', 53), ('RF SQL', 54),
    ('REPEATER ARS', 55), ('REPEATER FREQ', 56), ('RX MODE', 58), ('RX SAVE', 59),
    ('SCAN MEM WIDTH', 60), ('SCAN VFO WIDTH', 61), ('SCAN LAMP', 62), ('SCAN RESUME', 63),
    ('SCAN START', 64), ('SQL EXPAND', 66), ('TEMPERATURE', 69), ('TOT', 71), ('TONE SRCH MUTE', 72),
    ('TONE SRCH SPEED', 73), ('VERSION INFO', 74), ('VFO MODE', 75), ('WX ALERT', 76),
    ('WIDE/NARROW DEV', 77), ('MY CALLSIGN', 78),
]
P_KEY = {'options': [n for n, _ in P_KEYS], 'values': [v for _, v in P_KEYS]}

# (section, group) then rows: key, label, kind, at, shift, width, extra.
# kind: 'select' (options), 'bool', 'map' (options + values), 'text', 'dtmf',
# 'password'. extra: bias (stored = index + bias), mirror (the block's spare
# copy, written too), group (the field's own tab).
SECTIONS = [
    ('Config', 'General', [
        ('apo', 'Auto Power Off (menu 2)', 'select', 0x4BD, 0, 8,
         {'options': ['OFF'] + [f'{x / 2:.1f} h' for x in range(1, 25)]}),
        ('rxsave', 'Receive Battery Saver (menu 48)', 'select', 0x4DB, 0, 8, {'options': RXSAVE}),
        ('passwd', 'Password (menu 40)', 'bool', 0x4EC, 0, 1, {}),
        ('pswdwt', 'Password Digits (menu 41)', 'password', 0x496, 0, 0, {}),
        ('squelch', 'Squelch Level', 'select', 0x49A, 0, 8,
         {'options': LEVELS(0, 15), 'group': 'Transmit & Receive'}),
        ('volume', 'Volume', 'select', 0x6B6, 0, 8,
         {'options': LEVELS(0, 31), 'group': 'Transmit & Receive', 'mirror': 0x736}),
        ('mcgain', 'Mic Gain (menu 31)', 'select', 0x4D7, 0, 8,
         {'options': LEVELS(1, 9), 'group': 'Transmit & Receive'}),
        ('tot', 'Time-Out Timer (menu 56)', 'select', 0x4E4, 0, 8,
         {'options': ['OFF'] + [f'{x / 2:.1f} min' for x in range(1, 21)], 'group': 'Transmit & Receive'}),
        ('ptt_dly', 'PTT Delay (menu 42)', 'select', 0x4DA, 0, 8,
         {'options': ['OFF', '20 ms', '50 ms', '100 ms', '200 ms'], 'group': 'Transmit & Receive'}),
        ('bclo', 'Busy Channel Lock-Out (menu 3)', 'bool', 0x4E9, 4, 1, {'group': 'Transmit & Receive'}),
        ('rpt_ars', 'Automatic Repeater Shift (menu 45)', 'bool', 0x4E8, 3, 1, {'group': 'Transmit & Receive'}),
    ]),
    ('Display', 'Display', [
        ('opn_msg', 'Opening Message (menu 36)', 'select', 0x47F, 0, 8, {'options': ['OFF', 'DC', 'MSG']}),
        ('opn_text', 'Opening Message Text (menu 36)', 'text', 0x482, 0, 0, {'len': 6, 'cells': 16, 'set': 'Name'}),
        ('lamp', 'Lamp (menu 28)', 'select', 0x4D4, 0, 8,
         {'options': [f'{x} s' for x in range(2, 11)] + ['CONT', 'OFF']}),
        ('dimmer', 'Dimmer (menu 14)', 'select', 0x4CE, 0, 8, {'options': LEVELS(1, 6)}),
        ('bsy_led', 'Busy LED (menu 10)', 'bool', 0x4F2, 0, 1, {}),
        ('temp_unit', 'Temperature Unit (for menu 55)', 'select', 0x4EC, 3, 1, {'options': ['°C', '°F']}),
    ]),
    ('Beep / Bell', 'Sounds', [
        ('beep', 'Beep (menu 4)', 'select', 0x4C1, 0, 8, {'options': ['OFF', 'KEY+SC', 'KEY']}),
        ('bep_lvl', 'Beep Level (menu 5)', 'select', 0x4C0, 0, 8, {'options': LEVELS(1, 7)}),
        ('bep_edg', 'Band Edge Beep (menu 6)', 'bool', 0x4E9, 3, 1, {}),
        ('bep_stb', 'Standby Beep (menu 7)', 'select', 0xCF7E, 0, 8, {'options': ['OFF', 'ON']}),
        ('bell', 'Bell Rings (menu 8)', 'select', 0x4BF, 0, 8,
         {'options': [f'{x} T' for x in range(1, 21)] + ['CONT'], 'bias': 1}),
    ]),
    ('Memory / VFO', 'Memory & VFO', [
        ('vfo_mod', 'VFO Dial Range (menu 60)', 'select', 0x4E8, 7, 1, {'options': ['ALL', 'BAND']}),
        ('hm_vfo', 'Home Channel to VFO (menu 27)', 'bool', 0x4ED, 3, 1, {}),
        ('mw_mod', 'Memory Write Mode (menu 34)', 'select', 0x4EB, 0, 1, {'options': ['LOWER', 'NEXT']}),
        ('mem_prot', 'Memory Protect (no menu)', 'bool', 0x4EB, 2, 1, {}),
    ]),
    ('Scan / Dual Receive', 'Scan', [
        ('scn_rsm', 'Scan Resume (menu 52)', 'select', 0x4BA, 0, 8, {'options': RESUME}),
        ('scn_str', 'Scan Restart (menu 53)', 'select', 0x4DC, 0, 8, {'options': TENTHS}),
        ('scn_lmp', 'Scan Lamp (menu 51)', 'bool', 0x4E8, 5, 1, {}),
        ('scm_wth', 'Memory Scan Width (menu 49)', 'select', 0x69B, 0, 8,
         {'options': ['BAND', 'ALL'], 'bias': 3, 'mirror': 0x71B}),
        ('scv_wth', 'VFO Scan Width (menu 50)', 'select', 0x69A, 0, 8,
         {'options': ['BAND', 'ALL'], 'bias': 3, 'mirror': 0x71A}),
        ('dw_int', 'Dual Receive Interval (menu 21)', 'select', 0x4D9, 0, 8, {'options': TENTHS}),
        ('dw_rsm', 'Dual Receive Resume (menu 22)', 'select', 0x4BB, 0, 8, {'options': RESUME}),
        ('dw_rvt', 'Priority Revert (menu 23)', 'bool', 0x4ED, 0, 1, {}),
        ('wx_alt', 'Weather Alert Scan (menu 61, USA)', 'bool', 0x4EC, 4, 1, {}),
    ]),
    ('Switches / Keys', 'Keys', [
        ('p1', '[7] (P1) Key', 'map', 0x4FB, 0, 8, P_KEY),
        ('p2', '[8] (P2) Key', 'map', 0x4FC, 0, 8, P_KEY),
        ('hm_rv', '[HM/RV] Key (menu 26)', 'select', 0x4EA, 1, 1, {'options': ['HOME', 'REV']}),
        ('m_tcl', 'MONI/T-CALL Switch (menu 32)', 'select', 0x4EA, 0, 1, {'options': ['MONI', 'T-CALL']}),
        ('lock', 'Lock (menu 30)', 'select', 0x4D5, 0, 8,
         {'options': ['KEY', 'DIAL', 'K+D', 'PTT', 'K+P', 'D+P', 'ALL']}),
        ('timed_vol', 'Timed [VOL] Key (no menu)', 'bool', 0x4EC, 7, 1, {}),
    ]),
    ('Signaling', 'DTMF & Signaling', [
        ('sql_exp', 'Split Tone Squelch Types (menu 54)', 'bool', 0x4E8, 1, 1, {}),
        ('ts_mut', 'Tone Search Mute (menu 57)', 'bool', 0x4E9, 6, 1, {}),
        ('ts_spd', 'Tone Search Speed (menu 58)', 'select', 0x4E8, 4, 1, {'options': ['FAST', 'SLOW']}),
        ('pag_abk', 'Pager Answer Back (menu 37)', 'bool', 0x4ED, 2, 1, {}),
        ('pag_cdr1', 'Pager Receive Code 1 (menu 38)', 'select', 0x492, 0, 8, {'options': PAGER}),
        ('pag_cdr2', 'Pager Receive Code 2 (menu 38)', 'select', 0x493, 0, 8, {'options': PAGER}),
        ('pag_cdt1', 'Pager Transmit Code 1 (menu 39)', 'select', 0x494, 0, 8, {'options': PAGER}),
        ('pag_cdt2', 'Pager Transmit Code 2 (menu 39)', 'select', 0x495, 0, 8, {'options': PAGER}),
        ('dt_mode', 'DTMF Send Mode', 'select', 0x4E8, 0, 1, {'options': ['MANUAL', 'AUTO']}),
        ('dt_dly', 'DTMF Delay (menu 18)', 'select', 0x4CF, 0, 8,
         {'options': ['50 ms', '250 ms', '450 ms', '750 ms', '1000 ms']}),
        ('dt_spd', 'DTMF Speed (menu 20)', 'select', 0x4E8, 2, 1, {'options': ['50 ms', '100 ms']}),
    ] + [
        # ADMS-10 numbers the rows 1-9 then 0, as CHIRP does.
        (f'dtmf_{(i + 1) % 10}', f'DTMF Memory CH{(i + 1) % 10} (menu 19)', 'dtmf', 0x94A + 16 * i, 0, 0, {})
        for i in range(10)
    ]),
    ('Digital', 'Digital', [
        ('mycall', 'My Call Sign (menu 64)', 'text', 0xCED0, 0, 0, {'len': 10, 'cells': 10, 'set': 'Call'}),
        ('ams_tx', 'AMS Transmit Mode', 'map', 0xCF7C, 0, 8,
         {'options': ['TX AUTO', 'TX FM', 'TX DIGITAL'], 'values': [0, 2, 3]}),
        ('dig_vw', 'VW Mode Selection (menu 16)', 'select', 0xCF84, 0, 8, {'options': ['ON', 'OFF']}),
        ('dgid_rx', 'Receive DG-ID', 'select', 0xCF82, 0, 8, {'options': DGID}),
        ('dgid_tx', 'Transmit DG-ID', 'select', 0xCF83, 0, 8, {'options': DGID}),
        ('w_dgid', 'WIRES-X DG-ID (menu 63)', 'select', 0xCECE, 0, 8, {'options': ['AUTO'] + DGID[1:]}),
        ('dig_pop', 'Call Sign Popup (menu 15)', 'map', 0xCF37, 0, 8,
         {'options': ['OFF', '2 s', '4 s', '6 s', '8 s', '10 s', '20 s', '30 s', '60 s', 'CONT'],
          'values': [0] + list(range(10, 19))}),
        ('gm_rng', 'GM Ringer (menu 24)', 'select', 0x4BE, 0, 8, {'options': ['OFF', 'IN RNG', 'ALWAYS']}),
        ('gm_int', 'GM Interval (menu 25)', 'select', 0x4EB, 4, 2, {'options': ['LONG', 'NORMAL', 'OFF']}),
        ('gm_led', 'GM Status LED', 'bool', 0xCF85, 0, 8, {}),
    ]),
]

# Rows one of the two sources does not have.
ONLY = {
    'p1': 'ADMS-10 only', 'p2': 'ADMS-10 only', 'temp_unit': 'ADMS-10 only', 'gm_led': 'ADMS-10 only',
    'volume': 'CHIRP only', 'w_dgid': 'CHIRP only', 'mem_prot': 'CHIRP only', 'timed_vol': 'CHIRP only',
}


def main():
    schema, rows = [], []
    for title, group, fields in SECTIONS:
        schema.append({'key': 'section-' + title.lower().replace(' / ', '-').replace(' ', '-'),
                       'label': title, 'type': 'section', 'group': group})
        for key, label, kind, at, shift, width, extra in fields:
            f = {'key': key, 'label': label}
            if kind == 'bool':
                f['type'] = 'boolean'
                k = f'Kind::Bits {{ shift: {shift}, width: {width} }}'
            elif kind == 'text':
                f.update(type='text', max_length=extra['len'],
                         placeholder='A-Z, 0-9, - and /' if extra['set'] == 'Call' else 'A-Z, 0-9 and symbols')
                k = f'Kind::Text {{ len: {extra["len"]}, cells: {extra["cells"]}, set: Set::{extra["set"]} }}'
            elif kind == 'dtmf':
                f.update(type='text', max_length=16, placeholder='0-9, A-D, *, # and -')
                k = 'Kind::Dtmf'
            elif kind == 'password':
                f.update(type='text', max_length=4, placeholder='4 digits')
                k = 'Kind::Password'
            else:
                f.update(type='select', options=extra['options'])
                assert len(set(extra['options'])) == len(extra['options']), key
                if kind == 'map':
                    assert len(extra['values']) == len(extra['options']), key
                    k = f'Kind::Map {{ values: &{extra["values"]} }}'
                else:
                    assert len(extra['options']) + extra.get('bias', 0) <= (1 << width), key
                    k = f'Kind::Bits {{ shift: {shift}, width: {width} }}'
            if 'group' in extra:
                f['group'] = extra['group']
            schema.append(f)
            m = extra.get('mirror')
            rows.append((key, at, k, extra.get('bias', 0), f'Some(0x{m:X})' if m else 'None'))
    keys = [r[0] for r in rows]
    assert len(keys) == len(set(keys))
    assert set(ONLY) <= set(keys)

    SCHEMA.parent.mkdir(parents=True, exist_ok=True)
    SCHEMA.write_text(json.dumps(schema, indent=1, ensure_ascii=False) + '\n')

    out = ['//! Yaesu FT-70D settings table — GENERATED by `scripts/yaesu_ft70d/gen_settings.py`,',
           '//! do not edit.',
           '//!',
           '//! Offsets are clone-image coordinates, placed by both CHIRP\'s `ft70.py`',
           '//! (7dd6b67) and Yaesu\'s ADMS-10 except where marked. Options and labels are in',
           '//! the form schema (`src-tauri/src/yaesu_ft70d/ft70d.json`), generated in the same',
           '//! run; the option order is the stored index.',
           '//!',
           f'//! {len(rows)} keys.',
           '',
           '/// The characters a text field takes.',
           '#[derive(Clone, Copy, PartialEq, Eq, Debug)]',
           'pub(crate) enum Set {',
           '    /// Memory-name characters (`memory::NAME_CHARS`).',
           '    Name,',
           '    /// Call-sign characters: A-Z, 0-9, `-` and `/`.',
           '    Call,',
           '}',
           '',
           '/// How a field is stored.',
           '#[derive(Clone, Copy, PartialEq, Eq, Debug)]',
           'pub(crate) enum Kind {',
           '    /// `width` bits from bit `shift` (0 = least significant): a select\'s',
           '    /// index + `bias`, or a boolean.',
           '    Bits { shift: u8, width: u8 },',
           '    /// A whole byte; option `i` is stored as `values[i]`.',
           '    Map { values: &\'static [u8] },',
           '    /// ASCII, `FF` after the last: `cells` stored, `len` of them shown.',
           '    Text { len: usize, cells: usize, set: Set },',
           '    /// A DTMF autodialer memory: 16 cells of `0-9 A-D * # -`, `FF` after',
           '    /// the last.',
           '    Dtmf,',
           '    /// The power-on password: four cells, a digit each.',
           '    Password,',
           '}',
           '',
           'pub(crate) struct Field {',
           '    pub key: &\'static str,',
           '    pub at: usize,',
           '    pub kind: Kind,',
           '    /// Stored = index + bias.',
           '    pub bias: u8,',
           '    /// The same byte in the block\'s spare copy, written with it.',
           '    pub mirror: Option<usize>,',
           '}',
           '',
           'pub(crate) const FIELDS: &[Field] = &[']
    for key, at, kind, bias, mirror in rows:
        note = f' // {ONLY[key]}' if key in ONLY else ''
        out.append(f'    Field {{ key: "{key}", at: 0x{at:X}, kind: {kind}, bias: {bias}, mirror: {mirror} }},{note}')
    out.append('];')
    TABLE.write_text('\n'.join(out) + '\n')
    print(f'{len(rows)} keys')


if __name__ == '__main__':
    main()
