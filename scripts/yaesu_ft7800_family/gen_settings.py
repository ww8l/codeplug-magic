#!/usr/bin/env python3
"""Generate the Yaesu FT-7800 family's settings tables and form schemas (#168).

One sheet, below, for both ends: `radios/yaesu_ft7800/settings_table.rs` (where
each value sits) and `src-tauri/src/yaesu_ft7800/{ft7800,ft8800,ft8900}.json`
(the forms; the FT-7900 uses the FT-7800's).

Every row was MEASURED with G4HFQ's programmers (FTB7800 1.4.8, FTB7900 1.0.7,
FTB8800 1.5.4, FTB8900 1.5.2) in the VM, 2026-12-20: images with random settings
bytes opened in each, the bits solved from what its Configuration page showed
(scratchpad/yaesu_ft7800/vm: par.py, solve.py). The factory saves he ships read
as the manuals' defaults through this sheet. CHIRP (`ft7800.py` b63b38d1) offers
part of it and `yaesuconf` most of the FT-7800's; where they differ from the
measurement the row says so. Menu numbers, names and options are the manuals'.

    python3 scripts/yaesu_ft7800_family/gen_settings.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/yaesu_ft7800/settings_table.rs'
SCHEMAS = ROOT / 'src-tauri/src/yaesu_ft7800'

HALF_HOURS = ['OFF'] + [f'{x * 0.5:.1f} h' for x in range(1, 25)]
MINUTES = ['OFF'] + [f'{x} min' for x in range(1, 31)]
CODES = [f'CODE {d}' for d in '0123456789ABCDEF']
MEMS = [f'd{d}' for d in range(1, 17)]
DIM = ['OFF', 'DIM 1', 'DIM 2', 'DIM 3']
MIC = ['MH-42', 'MH-48']
TX, DTMF, SCAN, KEYS, SND, DSP, MEM, GEN = ('Transmit & Receive', 'DTMF & Signaling', 'Scan', 'Keys', 'Sounds',
                                             'Display', 'Memory & VFO', 'General')
# The microphone keys, stored from 26 up. The FT-7800's list leaves RPTR out:
# CHIRP and yaesuconf store it as 42, FTB7800 reads 25 as RPTR and shows
# nothing for 42. Only a radio can say; a stored one reads blank and is kept.
P78 = ['PRI', 'LOW', 'TONE', 'MHz', 'REV', 'HOME', 'BAND', 'V/M', 'SCAN', 'SQL OFF', 'T-CALL', 'SSCH', 'ARTS',
       'TN FRQ', 'DCSC', 'WX']
P88 = ['RPTR', 'PRI', 'LOW', 'TONE', 'MHz', 'REV', 'HOME', 'BAND', 'VFO/MR', 'SCAN', 'SQL OFF', 'T-CALL']


def sel(key, label, at, shift, width, options, **x):
    return (key, label, 'select', at, shift, width, dict(options=options, **x))


def yes(key, label, at, shift, **x):
    return (key, label, 'bool', at, shift, 1, x)


def dtmf_rows(menu, at):
    return [(f'dtmf_{i}', f'DTMF Memory d{i + 1} (menu {menu})', 'dtmf', at + 16 * i, 0, 0, {}) for i in range(16)]


def pkeys(menu, options):
    names = ['P1 / ACC', 'P2 / P', 'P3 / P1', 'P4 / P2']
    return [sel(f'prg_p{i + 1}', f'Microphone Key {n} (menu {menu + i})', 0x3D + i, 0, 8, options, bias=26)
            for i, n in enumerate(names)]


FT7800 = [
    ('General', GEN, [
        sel('apo', 'Auto Power Off (menu 1)', 0x3A, 0, 5, HALF_HOURS),
        sel('tot', 'Time-Out Timer (menu 45)', 0x3B, 0, 5, MINUTES, group=TX),
        sel('dimmer', 'Display Brightness (menu 11)', 0x43, 0, 2, DIM, group=DSP),
        sel('mic', 'Microphone Type (menu 22)', 0x46, 4, 1, MIC, group=KEYS),
        sel('pkt_spd', 'Packet Speed (menu 26)', 0x34, 6, 1, ['1200 bps', '9600 bps'], group=TX),
        yes('pkt_mic', 'Microphone During Packet (menu 25)', 0x34, 4, group=TX),
    ]),
    ('Transmit & Receive', TX, [
        yes('ars', 'Automatic Repeater Shift (menu 4)', 0x34, 5),
        sel('dcs_nr', 'DCS Inversion (menu 10)', 0x45, 6, 2, ['T/RX N', 'RX R', 'TX R', 'T/RX R'], group=DTMF),
        yes('split', 'Split CTCSS/DCS Coding (menu 41)', 0x45, 3, group=DTMF),
        sel('rf_sql', 'RF Squelch (menu 32)', 0x41, 0, 4, ['OFF'] + [f'S-{n}' for n in range(2, 10)] + ['S-FULL']),
        yes('rx_auto', 'Automatic Receive Mode (menu 35)', 0x34, 1),
        yes('step_auto', 'Automatic Tuning Step (menu 43)', 0x34, 0, group=MEM),
        sel('vfo_bnd', 'VFO Band Edge (menu 46)', 0x34, 2, 1, ['BND ON', 'BND OFF'], group=MEM),
        sel('hyper', 'Hyper Memory Writing (menu 17)', 0x43, 3, 2, ['MANUAL', 'AUTO', '1-AUTO'], group=MEM),
        yes('mem_only', 'Memory Only Mode', 0x43, 2, group=MEM),
    ]),
    ('ARTS', TX, [
        sel('ar_bep', 'ARTS Beep (menu 2)', 0x46, 0, 2, ['OFF', 'IN RANGE', 'ALWAYS'], group=SND),
        sel('ar_int', 'ARTS Polling Interval (menu 3)', 0x3C, 4, 1, ['25 sec', '15 sec']),
        yes('cwid_on', 'CW Identifier (menu 7)', 0x43, 7),
        ('cwid', 'CW Identifier Text (menu 8)', 'cwid', 0x218, 0, 0, {}),
    ]),
    ('Scan', SCAN, [
        sel('resume', 'Scan Resume (menu 37)', 0x46, 2, 2, ['TIME', 'HOLD', 'BUSY']),
        sel('scn_md', 'Memory Scan Mode (menu 38)', 0x35, 1, 1, ['MEM', 'ONLY']),
        yes('pri_rvt', 'Priority Revert (menu 34)', 0x45, 4),
        sel('ssrch', 'Smart Search (menu 36)', 0x45, 5, 1, ['SINGLE', 'CONT']),
        yes('wx_alt', 'Weather Alert Scan (menu 48)', 0x33, 7),
    ]),
    ('Sounds', SND, [
        ('beep', 'Beep (menu 5)', 'beep', 0x44, 0, 0, dict(options=['OFF', 'KEY', 'KEY+SC'])),
        yes('edg_bep', 'Band Edge Beep (menu 15)', 0x44, 6),
    ]),
    ('Keys', KEYS, [
        sel('lock', 'Lock (menu 21)', 0x3C, 5, 3,
            ['OFF', 'KEY', 'DIAL', 'KEY + DIAL', 'PTT', 'PTT + KEY', 'PTT + DIAL', 'ALL']),
        sel('hm_rev', '[TONE(HM/RV)] and [V/M] Keys (menu 16)', 0x43, 6, 1, ['REV', 'HOME']),
        sel('prg_pnl', 'Panel [LOW(ACC)] Key (menu 27)', 0x3C, 0, 3, ['WX', 'REV', 'RPTR', 'SQL OFF', 'LOCK', 'DIM']),
    ] + pkeys(28, P78)),
    ('DTMF', DTMF, [
        sel('dt_dly', 'DTMF Delay (menu 12)', 0x45, 0, 3, ['50 ms', '100 ms', '250 ms', '450 ms', '750 ms', '1000 ms']),
        sel('dt_spd', 'DTMF Speed (menu 13)', 0x44, 0, 2, ['50 ms', '75 ms', '100 ms']),
        sel('inet', 'Internet Link (menu 18)', 0x44, 3, 1, ['INT.COD', 'INT.MEM']),
        sel('int_cd', 'WiRES Access Code (menu 19)', 0x42, 4, 4, CODES),
        sel('int_mr', 'Internet Link DTMF Memory (menu 20)', 0x42, 0, 4, MEMS),
    ] + dtmf_rows(14, 0xC8)),
]


def dual(arts, dtmf_at, cwid_at, tot, spcont, main_area):
    """The FT-8800 (main_area) and FT-8900: one block, two differences."""
    m = main_area
    return [
        ('General', GEN, [
            sel('apo', 'Auto Power Off (menu 1)', 0x3A, 0, 5, HALF_HOURS),
            sel('tot', f'Time-Out Timer (menu {tot})', 0x3B, 0, 5, MINUTES, group=TX),
            sel('dimmer', 'Display Brightness (menu 9)', 0x43, 0, 2, DIM, group=DSP),
        ] + ([sel('dsp_sub', 'Sub Band Display (menu 12)', 0x33, 0, 2, ['FREQ', 'CWID', 'DC-IN', 'OFF'], group=DSP)] if m else []) + [
            sel('mic', 'Microphone Type (menu 23)', 0x46, 4, 1, MIC, group=KEYS),
            sel('spcont_l', f'Left External Speaker (menu {spcont})', 0x46, 2, 2, ['INT.EXT', 'INT', 'EXT', 'OFF'], group=SND),
            sel('spcont_r', f'Right External Speaker (menu {spcont})', 0x46, 0, 2, ['INT.EXT', 'INT', 'EXT', 'OFF'], group=SND),
        ]),
        ('Transmit & Receive', TX, ([yes('ars', 'Automatic Repeater Shift (menu 2)', 0x33, 5)] if m else []) + [
            ('rf_sql_l', 'Left RF Squelch (menu 32)', 'map', 0x41, 0, 4,
             dict(options=['OFF', 'S-2', 'S-5', 'S-9', 'S-FULL'], values=[0, 1, 4, 8, 9])),
            ('rf_sql_r', 'Right RF Squelch (menu 32)', 'map', 0x41, 4, 4,
             dict(options=['OFF', 'S-2', 'S-5', 'S-9', 'S-FULL'], values=[0, 1, 4, 8, 9])),
            sel('hyper', 'Hyper Memory Writing (menu 16)', 0x43, 3, 1, ['MANUAL', 'AUTO'], group=MEM),
        ] + ([
            yes('aut_am', 'Automatic AM (menu 47)', 0x33, 4),
            sel('vfo_bnd', 'VFO Band Edge (menu 4)', 0x33, 2, 1, ['BND ON', 'BND OFF'], group=MEM),
            yes('vfo_tr', 'VFO Tracking (menu 43)', 0x33, 3, group=MEM),
            sel('pckt_s', 'Packet Speed (menu 26)', 0x33, 6, 1, ['1200 bps', '9600 bps']),
            sel('pckt_b', 'Packet Band (menu 27)', 0x32, 6, 2, ['MAIN', 'R-FIX', 'L-FIX']),
        ] if m else [])),
        ('ARTS', TX, [
            sel('arts', 'ARTS Beep (menu 3)', *arts, 1, ['IN RANGE', 'ALWAYS'], group=SND),
            yes('cwid_on', 'CW Identifier (menu 7)', 0x43, 7),
            ('cwid', 'CW Identifier Text (menu 8)', 'cwid', cwid_at, 0, 0, {}),
        ]),
        ('Scan', SCAN, [sel('resume', 'Scan Resume (menu 34)', 0x43, 4, 1, ['TIME', 'BUSY'])] + ([
            sel('scan_m_l', 'Left Memory Scan (menu 35)', 0x34, 1, 1, ['MEM', 'MSM']),
            sel('scan_m_r', 'Right Memory Scan (menu 35)', 0x35, 1, 1, ['MEM', 'MSM']),
        ] if m else [])),
        ('Sounds', SND, [
            yes('beep', 'Beep (menu 5)', 0x44, 5),
            sel('mute', 'Audio Mute (menu 24)', 0x45, 3, 2, ['OFF', 'TX', 'RX', 'TX/RX']),
        ]),
        ('Keys', KEYS, [
            sel('key_mod', 'Right Band Keys (menu 20)', 0x44, 3, 1, ['KEY 1', 'KEY 2']),
            yes('lock', 'Key Lock (menu 21)', 0x43, 6),
            sel('lockt', 'PTT Lock (menu 22)', 0x3C, 0, 2, ['OFF', 'BAND R', 'BAND L', 'BOTH']),
        ] + pkeys(28, P88)),
        ('DTMF', DTMF, [
            sel('dt_dly', 'DTMF Delay (menu 13)', 0x45, 0, 3, ['50 ms', '250 ms', '450 ms', '750 ms', '1000 ms']),
            sel('dt_spd', 'DTMF Speed (menu 14)', 0x44, 0, 2, ['50 ms', '75 ms', '100 ms']),
            sel('inet', 'Internet Link (menu 17)', 0x3C, 5, 1, ['INT.COD', 'INT.MEM']),
            sel('int_cd', 'WiRES Access Code (menu 18)', 0x42, 4, 4, CODES),
            sel('int_mr', 'Internet Link DTMF Memory (menu 19)', 0x42, 0, 4, MEMS),
        ] + dtmf_rows(15, dtmf_at)),
    ]


MODELS = {
    'ft7800': FT7800,
    'ft8800': dual((0x3C, 4), 0x148, 0x48, 42, 39, True),
    'ft8900': dual((0x44, 7), 0x108, 0xE8, 41, 38, False),
}

KIND = {
    'select': 'Kind::Bits {{ shift: {shift}, width: {width} }}',
    'bool': 'Kind::Bits {{ shift: {shift}, width: {width} }}',
    'beep': 'Kind::Beep',
    'dtmf': 'Kind::Dtmf',
    'cwid': 'Kind::Cwid',
    'map': 'Kind::Map {{ shift: {shift}, width: {width}, values: &{values} }}',
}


def schema_and_rows(sections):
    schema, rows, bits = [], [], set()
    for title, group, fields in sections:
        schema.append({'key': 'section-' + title.lower().replace(' & ', '-').replace(' ', '-'),
                       'label': title, 'type': 'section', 'group': group})
        for key, label, kind, at, shift, width, extra in fields:
            f = {'key': key, 'label': label}
            if kind == 'bool':
                f['type'] = 'boolean'
            elif kind == 'dtmf':
                f.update(type='text', max_length=16, placeholder='0-9, A-D, * and #')
            elif kind == 'cwid':
                f.update(type='text', max_length=6, placeholder='Your call sign')
            else:
                f.update(type='select', options=extra['options'])
                if kind == 'select':
                    assert len(extra['options']) + extra.get('bias', 0) <= 1 << width, key
            if 'group' in extra:
                f['group'] = extra['group']
            for b in range(shift, shift + width):  # no two fields share a bit
                assert (at, b) not in bits, (key, hex(at), b)
                bits.add((at, b))
            schema.append(f)
            values = '[' + ', '.join(map(str, extra.get('values', []))) + ']'
            rows.append((key, at, KIND[kind].format(shift=shift, width=width, values=values), extra.get('bias', 0)))
    assert len({r[0] for r in rows}) == len(rows)
    return schema, rows


HEAD = """//! Yaesu FT-7800 family settings tables — GENERATED by
//! `scripts/yaesu_ft7800_family/gen_settings.py`, do not edit.
//!
//! Measured with G4HFQ's FTB7800, FTB7900, FTB8800 and FTB8900. Options and
//! labels are in the form schemas (`src-tauri/src/yaesu_ft7800/`), generated in
//! the same run; a select's option order is its stored index.

/// How a field is stored.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    /// `width` bits from bit `shift` (0 = least significant): a select's
    /// index + `bias`, or a boolean.
    Bits { shift: u8, width: u8 },
    /// As `Bits`; option `i` is stored as `values[i]`.
    Map { shift: u8, width: u8, values: &'static [u8] },
    /// The FT-7800's menu 5: key beep (bit 5) and scan beep (bit 7) of 0x44.
    Beep,
    /// A DTMF memory: 16 cells of `0-9 A-D * #`, `FF` after the last.
    Dtmf,
    /// The CW identifier: six name cells, `FF` after the last.
    Cwid,
}

pub(crate) struct Field {
    pub key: &'static str,
    pub at: usize,
    pub kind: Kind,
    pub bias: u8,
}
"""


def main():
    SCHEMAS.mkdir(parents=True, exist_ok=True)
    out = [HEAD]
    for name, sections in MODELS.items():
        schema, rows = schema_and_rows(sections)
        (SCHEMAS / f'{name}.json').write_text(json.dumps(schema, indent=1) + '\n')
        out.append(f'/// {len(rows)} fields.\npub(crate) const {name.upper()}: &[Field] = &[')
        out += [f'    Field {{ key: "{k}", at: 0x{a:02X}, kind: {kind}, bias: {bias} }},' for k, a, kind, bias in rows]
        out.append('];\n')
        print(name, len(rows), 'fields')
    TABLE.write_text('\n'.join(out).rstrip() + '\n')


if __name__ == '__main__':
    main()
