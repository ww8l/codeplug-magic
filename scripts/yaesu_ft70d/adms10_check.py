#!/usr/bin/env python3
"""Compare what Yaesu's ADMS-10 decoded with what we were asked to write (#168).

    python3 -I adms10_check.py <oracle-dir> <adms10_oracle.ps1 output> [vm/res.txt]

- settings_ours.bin and every sweep image: each of ADMS-10's settings must hold
  the option INDEX (or the text) the profile asked for;
- ours.bin: each memory and bank as the matrix asked;
- every image: ADMS-10's own Encode() of what it decoded may change only the
  places own_habit() names.
With res.txt (ADMS-10's option lists, dumped from its resources), every option
label is compared too, after the spelling differences in `norm`.
"""
import json, os, re, sys

D = sys.argv[1]
OUT = [json.loads(l) for l in open(sys.argv[2], encoding='utf-8-sig') if l.strip()]
SCHEMA = {f['key']: f for f in json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),
          '../../src-tauri/src/yaesu_ft70d/ft70d.json'))) if f['type'] != 'section'}
PROP = {
    'apo': 'Config_Apo', 'rxsave': 'Config_SaveRx', 'passwd': 'Config_PasswordSel', 'pswdwt': 'Config_PasswordTxt',
    'squelch': 'Signaling_SqlLevel', 'mcgain': 'TxRx_MicGain', 'tot': 'Config_Tot', 'ptt_dly': 'Config_PttDelay',
    'bclo': 'Config_Bclo', 'rpt_ars': 'Config_RptArs', 'opn_msg': 'Display_OpeningMessageSel',
    'opn_text': 'Display_OpeningMessageTxt', 'lamp': 'Display_Lamp', 'dimmer': 'Display_LcdDimmer',
    'bsy_led': 'Config_BusyLed', 'temp_unit': 'Display_TempUnit', 'beep': 'Config_BeepSelect',
    'bep_lvl': 'Config_BeepLevel', 'bep_edg': 'Config_BeepEdge', 'bep_stb': 'Digital_StandbyBeep',
    'bell': 'Signaling_Bell', 'vfo_mod': 'Config_VfoMode', 'hm_vfo': 'Config_HomeVfo', 'mw_mod': 'Memory_WriteMode',
    'scn_rsm': 'ScanResume_Scan', 'scn_str': 'Scan_ReStart', 'scn_lmp': 'Scan_Lamp', 'scm_wth': 'ScanWidth_Memory',
    'scv_wth': 'ScanWidth_Vfo', 'dw_int': 'Scan_DwTime', 'dw_rsm': 'ScanResume_Dw', 'dw_rvt': 'Config_DwRvt',
    'wx_alt': 'Signaling_WxAlart', 'p1': 'Config_P1', 'p2': 'Config_P2', 'hm_rv': 'Config_HomeRev',
    'm_tcl': 'Config_MonTcall', 'lock': 'Config_Lock', 'sql_exp': 'Signaling_SqlExpansion',
    'ts_mut': 'Signaling_ToneSarchMute', 'ts_spd': 'Signaling_ToneSarchSpeed', 'pag_abk': 'Signaling_PagerAnserBack',
    'pag_cdr1': 'Signaling_PagerRxCode1', 'pag_cdr2': 'Signaling_PagerRxCode2', 'pag_cdt1': 'Signaling_PagerTxCode1',
    'pag_cdt2': 'Signaling_PagerTxCode2', 'dt_mode': 'Signaling_DtmfTxMode', 'dt_dly': 'Signaling_DtmfTxDelay',
    'dt_spd': 'Signaling_DtmfTxSpeed', 'mycall': 'Digital_MyCallSign', 'ams_tx': 'Digital_AmsTxMode',
    'dig_vw': 'Digital_VwMode', 'dgid_rx': 'Digital_SplitDgIdRxCode', 'dgid_tx': 'Digital_SplitDgIdTxCode',
    'dig_pop': 'Digital_Popup', 'gm_rng': 'Gm_Ringer', 'gm_int': 'Gm_Interval', 'gm_led': 'Gm_StatusLed',
    **{f'dtmf_{(i + 1) % 10}': f'Dtmf{i}' for i in range(10)},
}
CHIRP_ONLY = {'volume', 'w_dgid', 'mem_prot', 'timed_vol'}
fails = 0


def fail(*a):
    global fails
    fails += 1
    if fails < 60:
        print('  ', *a)


def settings(want, got, where):
    for k, v in want.items():
        if k in CHIRP_ONLY:
            continue
        g, f = got[PROP[k]], SCHEMA[k]
        w = int(v) if f['type'] == 'boolean' else f['options'].index(v) if f['type'] == 'select' else v
        if (g.rstrip() if isinstance(g, str) else g) != w:
            fail(where, k, 'asked', repr(v), w, 'ADMS-10', repr(g))


by = {o['file']: o for o in OUT}
for o in OUT:
    if o['header'] is not True or o['decode'] != 'ok' or o['encode'] != 'ok':
        fail(o['file'], o['header'], o['decode'][:200], o['encode'][:200])
missing = set(SCHEMA) - set(PROP) - CHIRP_ONLY
assert not missing, missing

settings(json.load(open(f'{D}/settings.json')), by['settings_ours.bin']['settings'], 'settings')
sweep = json.load(open(f'{D}/sweep.json'))
for i, want in enumerate(sweep):
    settings(want, by[f'sweep_{i:02d}.bin']['settings'], f'sweep {i}')
# On an export radio the P1 / P2 lists lack WX ALERT, and the rest move up one.
keys = SCHEMA['p1']['options']
short = [k for k in keys if k != 'WX ALERT']
for i, want in enumerate(sweep):
    o = by[f'sweep_{i:02d}.bin']
    raw = open(f'{D}/sweep/{i:02d}.bin', 'rb').read()[0x4FB:0x4FD]
    for n, k in enumerate(('p1', 'p2')):
        if want[k] != 'WX ALERT' and (short.index(want[k]) != o['export_p'][n] or raw[n] != o['export_p_bytes'][n]):
            fail(f'sweep {i} as an export radio', k, want[k], o['export_p'][n], raw[n], o['export_p_bytes'][n])
print(f'  settings: {len(PROP)} fields, {len(sweep)} sweep images; not in ADMS-10: {sorted(CHIRP_ONLY)}')

# The matrix.
SQL = {'': 0, 'Tone': 1, 'TSQL': 2, 'DTCS': 3}
CROSS = {'DTCS->': 9, 'Tone->DTCS': 10, 'DTCS->Tone': 11}
TONES = [67.0, 69.3, 71.9, 74.4, 77.0, 79.7, 82.5, 85.4, 88.5, 91.5, 94.8, 97.4, 100.0, 103.5, 107.2, 110.9, 114.8,
         118.8, 123.0, 127.3, 131.8, 136.5, 141.3, 146.2, 151.4, 156.7, 159.8, 162.2, 165.5, 167.9, 171.3, 173.8,
         177.3, 179.9, 183.5, 186.2, 189.9, 192.8, 196.6, 199.5, 203.5, 206.5, 210.7, 218.1, 225.7, 229.1, 233.6,
         241.8, 250.3, 254.1]
for name, image in [('matrix', 'ours.bin')] + [(f'wide_{i}', f'wide_{i}.bin') for i in range(4)]:
    spec = json.load(open(f'{D}/{name}.json'))
    mems = {m['number']: m for m in by[image]['memories']}
    if len(mems) != len(spec['memories']) + 1:
        fail(name, 'memories in use:', len(mems))
    in_bank = {}
    for b, k in enumerate(spec['banks']):
        for n in k['members']:
            in_bank.setdefault(n, []).append(str(b + 1))
        if by[image]['banks'][b].split('|')[0].rstrip() != k['name']:
            fail(name, 'bank', b + 1, by[image]['banks'][b], k['name'])
    for j in spec['memories']:
        m, o = mems[j['number']], j['options']
        rx = float(m['RxFrq'])
        want = {
            'ShiftDir': {'': 0, 'off': 0, '-': 1, '+': 2, 'split': 3}[j['duplex']],
            'Mode': 1 if j['mode'] == 'AM' else 0, 'HarfDev': j['mode'] == 'NFM',
            'DigAnalog': {'YSF': 1, 'YSF-VW': 2}.get(j['mode'], 0), 'Ams': int(o.get('ams') == 'on'),
            'MemName': j['name'], 'SqlType': CROSS[j['cross_mode']] if j['tmode'] == 'Cross' else SQL[j['tmode']],
            'TxOut': {'Low': 0, 'Mid': 1, 'High': 2}[j['power']], 'Skip': 0, 'AutoMode': False, 'AutoStep': False,
            'Step': [5, 6.25, 8.33, 10, 12.5].index(j['tuning_step']), 'DcsDim': {'NN': 0, 'NR': 1, 'RN': 3, 'RR': 4}[j['pol']],
            'Tag': o.get('display') != 'frequency', 'Att': o.get('att') == 'on', 'ClockShift': o.get('clock_shift') == 'on',
            'Smeter': int(o['rf_squelch'][1:]) if 'rf_squelch' in o else 0, 'Bell': int(o.get('bell') == 'on'),
            'MemDel': True, 'MemUse': False, 'Banks': ','.join(in_bank.get(j['number'], [])),
        }
        if j['tmode'] in ('Tone', 'TSQL') or 'Tone' in j['cross_mode'] and j['tmode'] == 'Cross':
            want['ToneFrq'] = TONES.index(j['rtone'])
        got = {k: (m[k].rstrip() if isinstance(m[k], str) else m[k]) for k in want}
        for k in want:
            if want[k] != got[k]:
                fail(name, 'memory', j['number'], j['name'], k, 'asked', want[k], 'ADMS-10', got[k])
        # ADMS-10 keeps five decimals and cuts the 8.33 kHz grid (118.00833, .01666).
        if abs(rx - j['freq'] / 1e6) > 0.0000101:
            fail(name, 'memory', j['number'], 'RxFrq', j['freq'], m['RxFrq'])
        # ADMS-10 reads a split's transmit frequency as the whole kHz it stores.
        if j['duplex'] == 'split' and abs(float(m['TxFrq']) - j['offset'] // 1000 / 1e3) > 1e-6:
            fail(name, 'memory', j['number'], j['name'], 'split TX', j['offset'], 'ADMS-10', m['TxFrq'])
        if j['duplex'] in ('+', '-') and abs(float(m['ShiftFrq']) - j['offset'] / 1e6) > 1e-6:
            fail(name, 'memory', j['number'], 'ShiftFrq', j['offset'], m['ShiftFrq'])
    print(f'  {name}: {len(spec["memories"])} memories, {len(spec["banks"])} banks')

# Re-encode: what ADMS-10 writes of its own accord, and nothing else.
def own_habit(at):
    if 0x05CA <= at <= 0x0749:
        return 'band state, its sums and the current bank'
    if 0x10CA <= at < 0x13CA:
        return 'home and VFO records, which we send back as read'
    if 0x154A <= at < 0x280A:
        return 'bank members in memory order'
    return None


habits = {}
for o in OUT:
    d = o['diff'] if isinstance(o['diff'], list) else [o['diff']] if o['diff'] else []
    if o['diffs'] > len(d):
        fail(o['file'], 'changes', o['diffs'], 'bytes, more than were listed')
    for x in d:
        why = own_habit(int(x[:4], 16))
        if why is None:
            fail(o['file'], 'ADMS-10 would change', x)
        else:
            habits.setdefault(why, set()).add(x)
for why, xs in habits.items():
    print(f'  re-encode, {why}: {len(xs)} different byte changes over {len(OUT)} images')

if len(sys.argv) > 3:
    norm = lambda t: re.sub(r'[^A-Z0-9.]', '', re.sub(r'(?<=\d) ?SEC', 'S', t.upper().split('(')[0]))
    lists = {}
    for l in open(sys.argv[3], encoding='utf-8-sig'):
        p = l.rstrip('\n').split(' | ')
        if p[0].startswith('cmb_') and len(p) > 3:
            lists[p[0][4:]] = [x.strip() for x in p[-1].split(' ; ')]
    n = 0
    for k, f in SCHEMA.items():
        if f['type'] != 'select' or k in CHIRP_ONLY:
            continue
        theirs = lists.get(PROP[k])
        if not theirs or len(theirs) != len(f['options']):
            fail(k, 'options', len(f['options']), 'ADMS-10', theirs and len(theirs)); continue
        n += 1
        odd = [(a, b) for a, b in zip(f['options'], theirs) if norm(a) != norm(b)]
        if odd:
            print(f'    {k}: {odd[:5]}{" …" if len(odd) > 5 else ""}')
    print(f'  labels: {n} option lists the same length; spellings above')
print('PASS' if not fails else f'FAIL ({fails})')
sys.exit(1 if fails else 0)
