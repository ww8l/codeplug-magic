#!/usr/bin/env python3
"""Generate the Icom IC-2730 settings table and form schema (#168).

One sheet, below, for both ends:

  * `src-tauri/src/radios/icom_ic2730/settings_table.rs` — every key, its
    offset and how it is stored;
  * `src-tauri/src/icom_ic2730/ic2730.json` — the profile form.

Where each byte sits, and the option ORDER (it is the stored index), is
CHIRP's (`chirp/drivers/ic2730.py`, its `settings` struct and
`get_settings()`). The names, the EXMENU path in each label and the option
spellings are the IC-2730A/E manual and Icom's "EXMENU items and CI-V
information" reference. The CHIRP oracle (`icom_ic2730::oracle` +
`chirp_oracle.py`) sets every field through CHIRP's own `set_settings()` and
compares the whole image, so a wrong row here fails it.

MEASURED with Icom's CS-2730 Rev 1.10 in the VM (2026-12-21,
`scratchpad/icom_ic2730/vm/measure.py`: each option picked in CS-2730's own
list, the file saved, the bytes diffed). Rows marked [CS] are CS-2730's alone
— CHIRP does not have them — and every one moved exactly one byte (one bit for
the hang-up timer) per option:

  * [CS] Auto Power OFF 0x5002, OFF/30/60/90/120 min = 0-4.
  * [CS] One-Touch PTT (Remote MIC) 0x5005 — CHIRP's `rmtmic`, unexposed by
    its label; the manual's FUNC > PTT.
  * [CS] Remote MIC F-1/F-2 during RX 0x5042/3: CS-2730's 16-entry list,
    stored as the values the table below maps (Monitor = 7, BAND/BANK = 13 …).
  * [CS] Repeater Mode Hang Up Time, bit 1 of 0x505E.
  * [CS] LCD Contrast 0x502C, shown 1-10, stored 0-9. Offered as 1-5: the
    black-background displays take only 1-5 (manual *3) and nothing in the
    image says which display a radio has; a stored 6-10 reads blank.
  * Every mic and headset key list: CS-2730 stores T-CALL as 25 and DTMF DIRECT
    TX as 24. CHIRP's table has the two the other way round — choosing T-Call
    in CHIRP writes DTMF Direct. The Up/Down and headset lists have no DTMF
    DIRECT TX (measured on UP, all 25 entries; T-CALL spot-checked on DN, PLAY,
    FWD and RWD).
  * Auto Repeater 0x5004 OFF/DUP/DUP.TON = 0/1/2, on CS-2730 configured as a
    USA radio (Etc Data version 0); other versions do not show it.

Left out:

  * Priority watch (CHIRP's `aprichn`/`bprichn`, 0x5000/1): CS-2730 has no such
    setting on any page, so it is not stored as one.
  * Program-scan edges and links: CHIRP's step encoding contradicts CS-2730's.

    python3 scripts/icom_ic2730/gen_settings.py
"""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TABLE = ROOT / 'src-tauri/src/radios/icom_ic2730/settings_table.rs'
SCHEMA = ROOT / 'src-tauri/src/icom_ic2730/ic2730.json'

OFF_ON = ['OFF', 'ON']
# CS-2730's own key lists, option -> stored value (measure.py, every entry).
KEYS_UPDN = [('—', 0), ('UP', 1), ('DOWN', 2), ('VOL UP', 3), ('VOL DOWN', 4), ('SQL UP', 5),
             ('SQL DOWN', 6), ('Monitor', 7), ('CALL', 8), ('MR (000 CH)', 9), ('MR (001 CH)', 10),
             ('VFO/MR', 11), ('HOME CH', 12), ('BAND/BANK', 13), ('SCAN', 14), ('Temporary Skip', 15),
             ('MAIN', 16), ('MODE', 17), ('LOW', 18), ('DUP', 19), ('PRIO', 20), ('TONE', 21),
             ('MW', 22), ('MUTE', 23), ('T-CALL', 25)]
KEYS_RMT = [('—', 0), ('Monitor', 7), ('MR (000 CH)', 9), ('MR (001 CH)', 10), ('BAND/BANK', 13),
            ('SCAN', 14), ('Temporary Skip', 15), ('MODE', 17), ('LOW', 18), ('DUP', 19), ('PRIO', 20),
            ('TONE', 21), ('MW', 22), ('MUTE', 23), ('DTMF DIRECT TX', 24), ('T-CALL', 25)]
TX_KEYS = ['—', 'LOW', 'T-CALL']


def mapped(key, label, at, pairs, **kw):
    return dict(key=key, label=label, at=at, kind='map', options=[o for o, _ in pairs],
                values=[v for _, v in pairs], **kw)


def sel(key, label, at, options, **kw):
    return dict(key=key, label=label, at=at, kind='byte', options=options, **kw)


def flag(key, label, at, **kw):
    return dict(key=key, label=label, at=at, kind='bool', **kw)


# (section, group) then rows. kinds: byte (select, index = stored), bool,
# bit (one bit of a byte), hex (CI-V address), dtmf.
SECTIONS = [
    ('Function', 'General', [
        sel('sqltyp', 'Squelch Type (FUNC > SQLTYP)', 0x5012, ['OFF', 'S SQL', 'ATT'],
            group='Transmit & Receive'),
        sel('sql_dl', 'Squelch Delay (FUNC > SQL-DL)', 0x5013, ['SHORT', 'LONG'],
            group='Transmit & Receive'),
        sel('fan', 'Cooling Fan (FUNC > FAN)', 0x5014, ['SLOW', 'MID', 'FAST', 'AUTO'], shift=0, width=4),
        flag('dial_s', 'Dial Speed-Up (FUNC > DIAL S)', 0x500B),
        sel('autorp', 'Auto Repeater (FUNC > AUTORP; USA version)', 0x5004, ['OFF', 'DUP', 'DUP.TON'],
            group='Transmit & Receive'),
        sel('apo', 'Auto Power OFF (FUNC > AP OFF)', 0x5002, ['OFF', '30 min', '60 min', '90 min', '120 min']),
        flag('ot_ptt', 'One-Touch PTT, remote mic (FUNC > PTT: HOLD)', 0x5005, group='Transmit & Receive'),
        dict(key='rpt_hang', label='Repeater Mode Hang Up Time', at=0x505E, kind='bit', shift=1,
             group='Transmit & Receive'),
        flag('ptt_lk', 'PTT Lock (FUNC > PTT LK)', 0x5006, group='Transmit & Receive'),
        flag('lk_out', 'Busy Lockout (FUNC > LK OUT)', 0x5007, group='Transmit & Receive'),
        sel('tot', 'Time-Out Timer (FUNC > TOT)', 0x5008,
            ['OFF', '1 min', '3 min', '5 min', '10 min', '15 min', '30 min'], group='Transmit & Receive'),
        sel('active', 'Active Band (FUNC > ACTIVE)', 0x5009, ['SINGLE', 'ALL', 'HAM'],
            group='Memory & VFO'),
        sel('mic_g', 'Microphone Gain (FUNC > MIC G)', 0x500D, ['1', '2', '3', '4'],
            group='Transmit & Receive'),
        flag('if_exc', 'IF Exchange (FUNC > IF-EXC)', 0x5054, group='Transmit & Receive'),
        flag('tburst', '1750 Hz Tone Burst (DUP.T > TBURST)', 0x500C, group='DTMF & Signaling'),
        sel('vhf_power', 'VHF Output Power', 0x5056, ['LOW', 'MID', 'HIGH'], group='Transmit & Receive'),
        sel('uhf_power', 'UHF Output Power', 0x5057, ['LOW', 'MID', 'HIGH'], group='Transmit & Receive'),
    ]),
    ('CI-V', 'Connections', [
        dict(key='civadr', label='CI-V Address (FUNC > CI-V > CIVADR)', at=0x500F, kind='hex'),
        sel('civbau', 'CI-V Baud Rate (FUNC > CI-V > CIVBAU)', 0x5010,
            ['1200', '2400', '4800', '9600', '19200', 'AUTO']),
        flag('civtrn', 'CI-V Transceive (FUNC > CI-V > CIVTRN)', 0x5011),
    ]),
    ('Display', 'Display', [
        sel('light', 'Backlight (DISP > LIGHT)', 0x5030, ['1', '2', '3', '4']),
        sel('at_dim', 'Auto Dimmer (DISP > AT-DIM)', 0x502E, ['OFF', 'AT-OFF', 'AT-1', 'AT-2', 'AT-3']),
        sel('dim_tm', 'Auto Dimmer Time (DISP > DIM TM)', 0x502D, ['5 sec', '10 sec']),
        sel('cont', 'LCD Contrast (DISP > CONT; 1-5 on every display)', 0x502C, ['1', '2', '3', '4', '5']),
        flag('opn_msg', 'Opening Message (DISP > OPN.MSG)', 0x5033),
        flag('name', 'Memory Name Display (DISP > NAME)', 0x502B),
        sel('air', 'Airband Display (DISP > AIR)', 0x5055, ['CH ID', 'FREQ']),
    ]),
    ('Sounds', 'Sounds', [
        sel('beeplv', 'Beep Level (SOUNDS > BEEPLV)', 0x5034, [str(i) for i in range(10)]),
        flag('key_b', 'Key-Touch Beep (SOUNDS > KEY B)', 0x5035),
        flag('home_b', 'Home CH Beep (SOUNDS > HOME B)', 0x5050),
        flag('edge_b', 'Band Edge Beep (SOUNDS > EDGE B)', 0x5037),
        flag('stop_b', 'Scan Stop Beep (SOUNDS > STOP B)', 0x5036),
        sel('submut', 'Sub Band Mute (SOUNDS > SUBMUT)', 0x5038, ['OFF', 'MUTE', 'BEEP', 'MUT.BP']),
    ]),
    ('Scan', 'Scan', [
        row
        for side, off in (('Left', 0), ('Right', 1))
        for row in [
            sel(f'pause_{side[0].lower()}', f'{side} Band Scan Pause (SCAN > PAUSE)', 0x5021 + off,
                ['2 sec', '4 sec', '6 sec', '8 sec', '10 sec', '12 sec', '14 sec', '16 sec', '18 sec',
                 '20 sec', 'HOLD']),
            sel(f'resume_{side[0].lower()}', f'{side} Band Scan Resume (SCAN > RESUME)', 0x5023 + off,
                ['0 sec', '1 sec', '2 sec', '3 sec', '4 sec', '5 sec', 'HOLD']),
            sel(f'temp_{side[0].lower()}', f'{side} Band Temporary Skip Time (SCAN > TEMP)', 0x5039 + off,
                ['5 min', '10 min', '15 min']),
            flag(f'p_skip_{side[0].lower()}', f'{side} Band Program Skip (SCAN > P-SKIP)', 0x5029 + off),
            flag(f'wx_alt_{side[0].lower()}', f'{side} Band Weather Alert (SCAN > WX-ALT)', 0x5027 + off),
            sel(f'wx_ch_{side[0].lower()}', f'{side} Band Weather Channel', 0x523E + off,
                [f'WX{i:02}' for i in range(1, 11)]),
        ] + [
            dict(key=f'b_link_{side[0].lower()}_{chr(65 + b)}',
                 label=f'{side} Band Bank Link: Bank {chr(65 + b)} (SCAN > B-LINK)',
                 at=(0x5250 if side == 'Left' else 0x5254) + b // 8, kind='bit', shift=b % 8)
            for b in range(10)
        ]
    ]),
    ('Microphone Keys', 'Keys', [
        mapped('rmtmic_rx_f1', 'F-1 Key, receiving (FUNC > RMTMIC > RX > F-1)', 0x5042, KEYS_RMT),
        mapped('rmtmic_rx_f2', 'F-2 Key, receiving (FUNC > RMTMIC > RX > F-2)', 0x5043, KEYS_RMT),
        mapped('udmic_rx_up', 'Up Key, receiving (FUNC > UDMIC > RX > UP)', 0x5044, KEYS_UPDN),
        mapped('udmic_rx_dn', 'Down Key, receiving (FUNC > UDMIC > RX > DN)', 0x5045, KEYS_UPDN),
        sel('udmic_tx_up', 'Up Key, transmitting (FUNC > UDMIC > TX > UP)', 0x504B, TX_KEYS),
        sel('udmic_tx_dn', 'Down Key, transmitting (FUNC > UDMIC > TX > DN)', 0x504C, TX_KEYS),
        sel('rmtmic_tx_f1', 'F-1 Key, transmitting (FUNC > RMTMIC > TX > F-1)', 0x5049, TX_KEYS),
        sel('rmtmic_tx_f2', 'F-2 Key, transmitting (FUNC > RMTMIC > TX > F-2)', 0x504A, TX_KEYS),
    ]),
    ('Bluetooth', 'Bluetooth', [
        flag('bt', 'Bluetooth (BT SET > BT)', 0x501A),
        flag('at_con', 'Auto Connect (BT SET > AT CON)', 0x501B),
        sel('af_out', 'Headset AF Output (HS SET > AF OUT)', 0x501C, ['HS', 'HS+SP']),
        sel('hsfunc', 'Headset Function (HS SET > HSFUNC)', 0x5051, ['NORMAL', 'MIC', 'P-AMAN', 'P-ACON']),
        flag('vox', 'VOX (HS SET > VOX > VOX)', 0x5016),
        sel('vox_lv', 'VOX Level (HS SET > VOX > VOX LV)', 0x5017, ['OFF'] + [str(i) for i in range(1, 11)]),
        sel('vox_dly', 'VOX Delay (HS SET > VOX > VOX.DLY)', 0x5018,
            ['0.5 sec', '1.0 sec', '1.5 sec', '2.0 sec', '2.5 sec', '3.0 sec']),
        sel('vox_tot', 'VOX Time-Out Timer (HS SET > VOX > VOX.TOT)', 0x5019,
            ['OFF', '1 min', '2 min', '3 min', '4 min', '5 min', '10 min', '15 min']),
        flag('posave', 'Icom Headset Power Save (ICOMHS > PoSAVE)', 0x501D),
        flag('hs_ptt', 'Icom Headset One-Touch PTT (ICOMHS > PTT: HOLD)', 0x501E),
        flag('ptt_b', 'Icom Headset PTT Beep (ICOMHS > PTT B)', 0x501F),
        flag('cust_b', 'Icom Headset Custom Key Beep (ICOMHS > CUST B)', 0x5020),
        mapped('cust_play', 'Icom Headset Custom Key PLAY (ICOMHS > CUST K)', 0x5046, KEYS_UPDN),
        mapped('cust_fwd', 'Icom Headset Custom Key FWD (ICOMHS > CUST K)', 0x5047, KEYS_UPDN),
        mapped('cust_rwd', 'Icom Headset Custom Key RWD (ICOMHS > CUST K)', 0x5048, KEYS_UPDN),
    ]),
    ('DTMF', 'DTMF & Signaling', [
        sel('dtmf_speed', 'DTMF Speed', 0x5025, ['100 ms', '200 ms', '300 ms', '500 ms']),
    ] + [
        dict(key=f'dtmf_{i:x}', label=f'DTMF Memory d{i:X}', at=0x4CC8 + 24 * i, kind='dtmf')
        for i in range(16)
    ]),
]

# CHIRP's spellings for the same options, by key — what the oracle sets through
# CHIRP's own set_settings(). Only where they differ from the sheet's.
CHIRP_NAME = {
    'sqltyp': 'settings.sqlatt', 'sql_dl': 'settings.sqldly', 'fan': 'settings.fanspeed',
    'dial_s': 'settings.dialspdup', 'autorp': 'settings.autorptr', 'ptt_lk': 'settings.pttlock',
    'lk_out': 'settings.bcl', 'tot': 'settings.tot', 'active': 'settings.actband', 'mic_g': 'settings.micgain',
    'if_exc': 'settings.ifxchg', 'tburst': 'settings.toneburst', 'vhf_power': 'settings.vhfpower',
    'uhf_power': 'settings.uhfpower', 'civadr': 'settings.civaddr', 'civbau': 'settings.civbaud',
    'civtrn': 'settings.civtcvr', 'light': 'settings.backlight', 'at_dim': 'settings.autodim',
    'dim_tm': 'settings.autodimtot', 'opn_msg': 'settings.openmsg', 'name': 'settings.memname',
    'air': 'settings.airbandch', 'beeplv': 'settings.beeplvl', 'key_b': 'settings.keybeep',
    'home_b': 'settings.homebeep', 'edge_b': 'settings.bandedgbeep', 'stop_b': 'settings.scanstpbeep',
    'submut': 'settings.subandmute', 'udmic_rx_up': 'settings.mickyrxup', 'udmic_rx_dn': 'settings.mickyrxdn',
    'udmic_tx_up': 'settings.mickytxup', 'rmtmic_rx_f1': 'settings.mickyrxf1', 'rmtmic_rx_f2': 'settings.mickyrxf2',
    # CS-2730 only: CHIRP has no setting for these.
    'apo': '', 'ot_ptt': '', 'cont': '', 'rpt_hang': 'settings.rpthangup', 'udmic_tx_dn': 'settings.mickytxdn',
    'rmtmic_tx_f1': 'settings.mickytxf1', 'rmtmic_tx_f2': 'settings.mickytxf2', 'bt': 'settings.btoothon',
    'at_con': 'settings.btoothauto', 'af_out': 'settings.bthdset', 'hsfunc': 'settings.bthfctn',
    'vox': 'settings.bthvox', 'vox_lv': 'settings.bthvoxlvl', 'vox_dly': 'settings.bthvoxdly',
    'vox_tot': 'settings.bthvoxtot', 'posave': 'settings.bthhdpsav', 'hs_ptt': 'settings.bth1ptt',
    'ptt_b': 'settings.bthpttbeep', 'cust_b': 'settings.bthcustbeep', 'cust_play': 'settings.bthplaykey',
    'cust_fwd': 'settings.bthfwdkey', 'cust_rwd': 'settings.bthrwdkey', 'dtmf_speed': 'settings.dtmfspd',
}
for s, c in (('l', 'a'), ('r', 'b')):
    CHIRP_NAME.update({
        f'pause_{s}': f'settings.{c}scanpause',
        f'resume_{s}': f'settings.{c}scanresume', f'temp_{s}': f'settings.{c}tmpskiptym',
        f'p_skip_{s}': f'settings.{c}prgskpscn', f'wx_alt_{s}': f'settings.{c}wxalert',
        f'wx_ch_{s}': f'abwx.{c}wxchan',
    })
    # One CHIRP string of ten letters per side; '#X' names the letter.
    CHIRP_NAME.update({f'b_link_{s}_{chr(65 + b)}': f'banklink.{c}lnk#{chr(65 + b)}' for b in range(10)})
for i in range(16):
    CHIRP_NAME[f'dtmf_{i:x}'] = f'dtmfcode/{i}.codes'


def rust_kind(r):
    k = r['kind']
    if k in ('byte', 'bool'):
        if 'width' in r:
            return f"Kind::Bits {{ shift: {r['shift']}, width: {r['width']} }}"
        return 'Kind::Byte'
    if k == 'bit':
        return f"Kind::Bits {{ shift: {r['shift']}, width: 1 }}"
    if k == 'map':
        return f"Kind::Map {{ values: &{r['values']} }}"
    if k == 'hex':
        return 'Kind::CivAddress'
    if k == 'dtmf':
        return 'Kind::Dtmf'
    raise SystemExit(f'unknown kind {k}')


def main():
    rows, schema = [], []
    for section, group, srows in SECTIONS:
        schema.append({'key': 'section-' + section.lower().replace(' ', '-').replace('/', ''),
                       'label': section, 'type': 'section', 'group': group})
        for r in srows:
            rows.append(r)
            f = {'key': r['key'], 'label': r['label']}
            if r['kind'] in ('bool', 'bit'):
                f['type'] = 'boolean'
            elif r['kind'] in ('byte', 'map'):
                f['type'] = 'select'
                f['options'] = r['options']
            elif r['kind'] == 'hex':
                f.update(type='text', max_length=2, placeholder='01-DF (hex)')
            elif r['kind'] == 'dtmf':
                f.update(type='text', max_length=24, placeholder='0-9, A-D, * and #')
            if r.get('group'):
                f['group'] = r['group']
            schema.append(f)
    keys = [r['key'] for r in rows]
    assert len(keys) == len(set(keys)), 'duplicate key'
    assert set(keys) == set(CHIRP_NAME), set(keys) ^ set(CHIRP_NAME)

    lines = [
        '//! Icom IC-2730 settings table — GENERATED by `scripts/icom_ic2730/gen_settings.py`,',
        '//! do not edit.',
        '//!',
        "//! Offsets and option order are CHIRP's `ic2730.py`; names and EXMENU paths are the",
        "//! manual's. Options and labels are in the form schema",
        '//! (`src-tauri/src/icom_ic2730/ic2730.json`), generated in the same run; a select\'s',
        '//! option order is its stored value.',
        '',
        '/// How a field is stored.',
        '#[derive(Clone, Copy, PartialEq, Eq, Debug)]',
        'pub(crate) enum Kind {',
        '    /// The whole byte: a select\'s index, or a boolean 0/1.',
        '    Byte,',
        '    /// `width` bits from bit `shift` (0 = least significant).',
        '    Bits { shift: u8, width: u8 },',
        '    /// A select whose option `i` is stored as `values[i]`.',
        '    Map { values: &\'static [u8] },',
        '    /// The CI-V address, shown as two hex digits.',
        '    CivAddress,',
        '    /// A DTMF memory: 24 cells of 0-9, A-D, E (`*`), F (`#`), `FF` after the last.',
        '    Dtmf,',
        '}',
        '',
        'pub(crate) struct Field {',
        '    pub key: &\'static str,',
        '    pub at: usize,',
        '    pub kind: Kind,',
        '    /// The name CHIRP\'s `get_settings()` gives the same field (oracle only).',
        '    #[allow(dead_code)]',
        '    pub chirp: &\'static str,',
        '}',
        '',
        f'/// {len(rows)} fields.',
        'pub(crate) const FIELDS: &[Field] = &[',
    ]
    for r in rows:
        lines.append(f"    Field {{ key: \"{r['key']}\", at: 0x{r['at']:04X}, kind: {rust_kind(r)}, "
                     f"chirp: \"{CHIRP_NAME[r['key']]}\" }},")
    lines += ['];', '']
    TABLE.write_text('\n'.join(lines))
    SCHEMA.parent.mkdir(parents=True, exist_ok=True)
    SCHEMA.write_text(json.dumps(schema, indent=1) + '\n')
    print(f'{len(rows)} fields -> {TABLE.relative_to(ROOT)}, {SCHEMA.relative_to(ROOT)}')


if __name__ == '__main__':
    main()
