#!/usr/bin/env python3
"""Generate the Yaesu FT-60 settings table and form schema (#168).

One sheet, below, for both ends:

  * `src-tauri/src/radios/yaesu_ft60/settings_table.rs` — every key, its offset
    and how it is stored;
  * `src-tauri/src/yaesu_ft60/ft60.json` — the profile form.

Where each bit sits is CHIRP's (`chirp/drivers/ft60.py` b63b38d1, its
`settings` struct and `get_settings()`); the menu numbers, names and defaults
are the FT-60R Operating Manual's Set Mode table (pp. 66-78). The option ORDER
is CHIRP's — it is the stored index — and the CHIRP oracle
(`yaesu_ft60::oracle` + `chirp_oracle.py`) sets every field through CHIRP's own
`set_settings()` and compares the whole image, so a wrong row here fails it.

Second source: KC8UNJ's FT-60 Commander 1.0.0, driven in the VM against a
mock radio serving the app's own images (docs/radios/yaesu-ft60.md). Where it
and CHIRP disagree, it is followed when a second source agrees with it:

  * RF SQL (menu 37) has nine values, OFF, S-1 .. S-7, S-FULL — S-FULL is
    stored 8 (FT-60 Commander; the manual also lists nine). CHIRP lists ten
    and writes S-FULL as 9, which FT-60 Commander shows as no value.
  * I.NET (menu 21): OFF is stored 0, COD 2, MEM 3 (FT-60 Commander's writes;
    the radio-written image holds 0, the manual's default INT.OFF). CHIRP
    writes OFF as 1. A stored 1 reads blank.
  * INT CD (menu 22): CODE 0-F, as CHIRP and FT-60 Commander both offer; the
    manual lists 0-9.
  * BEEP is two bits CHIRP combines (`beep_key` + `beep_sc`); the one pairing
    it cannot name (SC without KEY) reads blank.
  * LOCK is stored as shown + 1 (CHIRP; FT-60 Commander reads the anchor's
    stored 3 as LK K+D too). A stored 0 reads blank.

    python3 scripts/yaesu_ft60/gen_settings.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/yaesu_ft60/settings_table.rs'
SCHEMA = ROOT / 'src-tauri/src/yaesu_ft60/ft60.json'

OFF_ON = ['OFF', 'ON']

# (section, group) then rows: key, label, kind, at, shift, width, extra.
# kind: 'select' (options), 'bool', 'beep', 'dtmf', 'mbs'.
SECTIONS = [
    ('Repeater', 'Transmit & Receive', [
        ('ars', 'Automatic Repeater Shift (menu 4)', 'bool', 0x39, 4, 1, {}),
    ]),
    ('CTCSS / DCS / DTMF', 'DTMF & Signaling', [
        ('bell', 'Bell (menu 7)', 'select', 0x30, 0, 3,
         {'options': ['OFF', '1T', '3T', '5T', '8T', 'CONT']}),
        ('dcs_nr', 'DCS Inversion (menu 14)', 'select', 0x39, 1, 2,
         {'options': ['T/RX N', 'RX R', 'TX R', 'T/RX R']}),
        ('dt_dly', 'DTMF Delay (menu 15)', 'select', 0x2C, 0, 3,
         {'options': ['50 ms', '100 ms', '250 ms', '450 ms', '750 ms', '1000 ms']}),
        ('dt_spd', 'DTMF Speed (menu 16)', 'select', 0x2D, 0, 1, {'options': ['50 ms', '100 ms']}),
    ] + [
        (f'dtmf_{i}', f'DTMF Memory d{i + 1} (menu 17)', 'dtmf', 0xC8 + 16 * i, 0, 0, {})
        for i in range(9)
    ]),
    ('ARTS', 'Transmit & Receive', [
        ('ar_bep', 'ARTS Beep (menu 2)', 'select', 0x2E, 0, 8,
         {'options': ['OFF', 'INRANG', 'ALWAYS'], 'group': 'Sounds'}),
        ('ar_int', 'ARTS Polling Interval (menu 3)', 'select', 0x38, 3, 1,
         {'options': ['25 sec', '15 sec']}),
    ]),
    ('Scan', 'Scan', [
        ('resume', 'Scan Resume (menu 35)', 'select', 0x3C, 2, 2, {'options': ['TIME', 'HOLD', 'BUSY']}),
        ('pri_rvt', 'Priority Revert (menu 39)', 'bool', 0x3A, 7, 1, {}),
        ('scn_md', 'Memory Scan Mode (menu 43)', 'select', 0x3B, 2, 1, {'options': ['MEM', 'ONLY']}),
        ('scn_lmp', 'Scan Lamp (menu 44)', 'bool', 0x3D, 6, 1, {}),
        ('wx_alt', 'Weather Alert Scan (menu 56)', 'bool', 0x38, 7, 1, {}),
    ] + [
        (f'mbs{i}', f'Bank {i + 1} in Bank Link Scan', 'mbs', 0x9E + i // 8, i % 8, 1, {})
        for i in range(10)
    ]),
    ('Power Saver', 'General', [
        ('rxsave', 'Receive Battery Saver (menu 41)', 'select', 0x31, 0, 3,
         {'options': ['OFF', '200 ms', '300 ms', '500 ms', '1 s', '2 s']}),
        ('txsave', 'Transmit Battery Saver (menu 53)', 'bool', 0x3C, 1, 1, {}),
    ]),
    ('WIRES', 'DTMF & Signaling', [
        ('inet', 'Internet Link (menu 21)', 'map', 0x3A, 1, 2,
         {'options': ['OFF', 'COD', 'MEM'], 'values': [0, 2, 3]}),
        ('int_cd', 'WIRES Access Code (menu 22)', 'select', 0x29, 0, 4,
         {'options': [f'CODE {d}' for d in '0123456789ABCDEF']}),
        ('int_mr', 'Non-WIRES Access Memory (menu 23)', 'select', 0x2A, 0, 4,
         {'options': [f'd{d}' for d in range(1, 10)]}),
        ('pag_abk', 'Paging Answer Back (menu 30)', 'bool', 0x3C, 0, 1, {}),
    ]),
    ('Switch / Knob', 'Keys', [
        ('beep', 'Beep (menu 6)', 'beep', 0x3A, 0, 0,
         {'options': ['OFF', 'KEY', 'KEY+SC'], 'group': 'Sounds'}),
        ('lamp', 'Lamp (menu 24)', 'select', 0x2F, 0, 2,
         {'options': ['KEY', '5SEC', 'TOGGLE'], 'group': 'Display'}),
        ('lock', 'Lock (menu 25)', 'select', 0x2B, 0, 3,
         {'options': ['LK KEY', 'LKDIAL', 'LK K+D', 'LK PTT', 'LK P+K', 'LK P+D', 'LK ALL'], 'bias': 1}),
        ('mt_cl', 'MONI Switch (menu 26)', 'select', 0x3C, 4, 1, {'options': ['MONI', 'T-CALL']}),
        ('rev_hm', '[HM/RV] Key (menu 36)', 'select', 0x3C, 5, 1, {'options': ['REV', 'HOME']}),
    ]),
    ('Miscellaneous', 'General', [
        ('apo', 'Auto Power Off (menu 1)', 'select', 0x24, 0, 8,
         {'options': ['OFF'] + [f'{x * 0.5:.1f} h' for x in range(1, 25)]}),
        ('bsy_led', 'Busy LED (menu 8)', 'select', 0x3D, 4, 1, {'options': ['ON', 'OFF'], 'group': 'Display'}),
        ('edg_bep', 'Band Edge Beep (menu 19)', 'bool', 0x3A, 4, 1, {'group': 'Sounds'}),
        ('rf_sql', 'RF Squelch (menu 37)', 'select', 0x28, 0, 4,
         {'options': ['OFF', 'S-1', 'S-2', 'S-3', 'S-4', 'S-5', 'S-6', 'S-7', 'S-FULL'],
          'group': 'Transmit & Receive'}),
        ('ssrch', 'Smart Search (menu 42)', 'select', 0x39, 0, 1, {'options': ['SINGLE', 'CONT'], 'group': 'Scan'}),
        ('tot', 'Time-Out Timer (menu 51)', 'select', 0x25, 0, 5,
         {'options': ['OFF'] + [f'{x} min' for x in range(1, 31)], 'group': 'Transmit & Receive'}),
        ('tx_led', 'TX LED (menu 52)', 'select', 0x3D, 2, 1, {'options': ['ON', 'OFF'], 'group': 'Display'}),
        ('vfo_bnd', 'VFO Band Edge (menu 54)', 'select', 0x39, 3, 1,
         {'options': ['BAND', 'ALL'], 'group': 'Memory & VFO'}),
    ]),
]

KIND = {
    'select': 'Kind::Bits {{ shift: {shift}, width: {width} }}',
    'bool': 'Kind::Bits {{ shift: {shift}, width: {width} }}',
    'mbs': 'Kind::Bits {{ shift: {shift}, width: {width} }}',
    'beep': 'Kind::Beep',
    'dtmf': 'Kind::Dtmf',
    'map': 'Kind::Map {{ shift: {shift}, width: {width}, values: &{values} }}',
}

# Offered by CHIRP and not emitted, with why.
WITHHELD = {
    'bclo': 'menu 5: CHIRP puts it at 0x3E bit 5; FT-60 Commander 1.0.0 reads and writes it at '
            '0x3D bit 5 (measured both ways in the VM, 2026-12-20). Only a radio can say which',
}


def main():
    schema, rows = [], []
    for title, group, fields in SECTIONS:
        schema.append({'key': 'section-' + title.lower().replace(' / ', '-').replace(' ', '-'),
                       'label': title, 'type': 'section', 'group': group})
        for key, label, kind, at, shift, width, extra in fields:
            f = {'key': key, 'label': label}
            if kind in ('bool', 'mbs'):
                f['type'] = 'boolean'
            elif kind == 'dtmf':
                f['type'] = 'text'
                f['max_length'] = 16
                f['placeholder'] = '0-9, A-D, * and #'
            else:
                f['type'] = 'select'
                f['options'] = extra['options']
                if kind == 'select':
                    assert len(extra['options']) + extra.get('bias', 0) <= (1 << width), key
            if 'group' in extra:
                f['group'] = extra['group']
            schema.append(f)
            rows.append((key, at, KIND[kind].format(shift=shift, width=width,
                                                    values='[' + ', '.join(map(str, extra.get('values', []))) + ']'),
                         extra.get('bias', 0)))
    keys = [r[0] for r in rows]
    assert len(keys) == len(set(keys))

    SCHEMA.parent.mkdir(parents=True, exist_ok=True)
    SCHEMA.write_text(json.dumps(schema, indent=1) + '\n')

    out = ['//! Yaesu FT-60 settings table — GENERATED by `scripts/yaesu_ft60/gen_settings.py`,',
           '//! do not edit.',
           '//!',
           "//! Every setting CHIRP's `ft60.py` (b63b38d1) offers, where its bits sit. Options",
           '//! and labels are in the form schema (`src-tauri/src/yaesu_ft60/ft60.json`),',
           '//! generated in the same run; the option order is the stored index.',
           '//!',
           '//!',
           "//! CHIRP offers these too, and they are withheld:",
           '//!',
           *[f'//! - `{k}`: {v}' for k, v in WITHHELD.items()],
           '//!',
           f'//! {len(rows)} keys.',
           '',
           '/// How a field is stored.',
           '#[derive(Clone, Copy, PartialEq, Eq, Debug)]',
           'pub(crate) enum Kind {',
           '    /// `width` bits from bit `shift` (0 = least significant): a select\'s',
           '    /// index + `bias`, or a boolean.',
           '    Bits { shift: u8, width: u8 },',
           '    /// Menu 6: `beep_key` (bit 3) and `beep_sc` (bit 5) of 0x3A, read as',
           '    /// their sum (OFF, KEY, KEY+SC).',
           '    Beep,',
           '    /// A DTMF autodialer memory: 16 cells of `0-9 A-D * #`, `FF` after',
           '    /// the last.',
           '    Dtmf,',
           '    /// `width` bits from bit `shift`; option `i` is stored as `values[i]`.',
           '    Map { shift: u8, width: u8, values: &\'static [u8] },',
           '}',
           '',
           'pub(crate) struct Field {',
           '    pub key: &\'static str,',
           '    pub at: usize,',
           '    pub kind: Kind,',
           '    /// Stored = index + bias (I.NET, LOCK).',
           '    pub bias: u8,',
           '}',
           '',
           'pub(crate) const FIELDS: &[Field] = &[']
    for key, at, kind, bias in rows:
        out.append(f'    Field {{ key: "{key}", at: 0x{at:02X}, kind: {kind}, bias: {bias} }},')
    out.append('];')
    TABLE.write_text('\n'.join(out) + '\n')
    print(f'{len(rows)} keys')


if __name__ == '__main__':
    main()
