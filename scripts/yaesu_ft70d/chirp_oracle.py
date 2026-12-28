#!/usr/bin/env python3
"""CHIRP oracle for the Yaesu FT-70D Experimental model (#168).

The Rust harness (`yaesu_ft70d::oracle`) wrote, in <oracle-dir>:
  1. base.bin (CHIRP's radio-written test image), matrix.json and ours.bin:
     CHIRP sets every memory, memory option, bank name and bank mapping in
     matrix.json on base.bin, and the whole image is compared with ours.bin.
     Then CHIRP reads ours.bin, and every memory must come back as asked;
  2. settings.json and settings_ours.bin: CHIRP sets every value it has through
     its own get_settings()/set_settings(), and the whole images are compared.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir>

Every place we do not do as CHIRP does is in ALLOWED, by name, and is counted;
any other byte fails. Proves the port, nothing about the radio.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.drivers import ft70
from chirp.settings import (RadioSetting, RadioSettingGroup, RadioSettingValueBoolean,
                            RadioSettingValueList)

POWER = {'High': 'Hi', 'Mid': 'Mid', 'Low': 'Low'}
POL = {'NN': 0, 'NR': 1, 'RN': 3, 'RR': 4}
STEPS = ft70.STEPS
# (setting key, CHIRP's name, how its value is given)
SETTINGS = {
    'apo': 'first_settings.apo', 'rxsave': 'scan_settings.rx_save', 'passwd': 'scan_settings.password',
    'pswdwt': 'password_digits', 'squelch': 'squelch_settings.squelch', 'volume': 'scan_settings_2.volume',
    'mcgain': 'scan_settings.mic_gain', 'tot': 'scan_settings.tot', 'ptt_dly': 'scan_settings.ptt_delay',
    'bclo': 'scan_settings.bclo', 'rpt_ars': 'scan_settings.ars', 'opn_msg': 'opening_message.flag',
    'opn_text': 'opening_message.text', 'lamp': 'scan_settings.lamp', 'dimmer': 'scan_settings.lcd_dimmer',
    'bsy_led': 'scan_settings.busy_led', 'beep': 'beep_settings.beep_select', 'bep_lvl': 'beep_settings.beep_level',
    'bep_edg': 'scan_settings.beep_edge', 'bep_stb': 'digital_settings.standby_beep',
    'bell': 'first_settings.bell_rings', 'vfo_mod': 'scan_settings.vfo_mode', 'hm_vfo': 'scan_settings.home_vfo',
    'mw_mod': 'scan_settings.mw_mode', 'mem_prot': 'scan_settings.memory_protect',
    'scn_rsm': 'first_settings.scan_resume', 'scn_str': 'scan_settings.scan_restart',
    'scn_lmp': 'scan_settings.scan_lamp', 'scm_wth': 'memory_scan_width', 'scv_wth': 'vfo_scan_width',
    'dw_int': 'scan_settings.dw_interval', 'dw_rsm': 'first_settings.dw_resume_interval',
    'dw_rvt': 'scan_settings.dw_rt', 'wx_alt': 'scan_settings.wx_alert', 'hm_rv': 'scan_settings.home_rev',
    'm_tcl': 'scan_settings.moni', 'lock': 'scan_settings.lock', 'timed_vol': 'scan_settings.timed_vol',
    'sql_exp': 'scan_settings.sql_exp', 'ts_mut': 'scan_settings.ts_mute', 'ts_spd': 'scan_settings.ts_speed',
    'pag_abk': 'scan_settings.pager_answer_back', 'dt_mode': 'scan_settings.dtmf_mode',
    'dt_dly': 'scan_settings.dtmf_delay', 'dt_spd': 'scan_settings.dtmf_speed', 'mycall': 'mycall.callsign',
    'ams_tx': 'digital_settings.ams_tx_mode', 'dig_vw': 'digital_settings.vw_mode',
    'dgid_rx': 'digital_settings.rx_dg_id', 'dgid_tx': 'digital_settings.tx_dg_id', 'w_dgid': 'wires.dg_id',
    'dig_pop': 'digital_settings_more.digital_popup', 'gm_rng': 'first_settings.gm_ring',
    'gm_int': 'scan_settings.gm_interval',
    **{f'dtmf_{i}': f'dtmf_{i:02d}' for i in range(10)},
}
# ADMS-10 has them and CHIRP does not.
ADMS_ONLY = {'p1': 0x4FB, 'p2': 0x4FC, 'temp_unit': 0x4EC, 'gm_led': 0xCF85}


def radio(img):
    r = ft70.FT70Radio(None)
    r._mmap = memmap.MemoryMapBytes(bytes(img))
    r.process_mmap()
    return r


def walk(group):
    for el in group:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


def packed(r):
    r._fix_bank_offsets()
    r._fix_current_bank()
    r.update_checksums()
    return bytes(r.get_mmap().get_packed())


def sums(b):
    for a, z in ((0x5CA, 0x609), (0x60A, 0x649), (0x64A, 0x6C9), (0x6CA, 0x749)):
        b[z] = sum(b[a:z]) & 0xFF
    b[0xFECA] = sum(b[:0xFECA]) & 0xFF


def compare(chirp, ours, label, allowed):
    """Put our byte in CHIRP's image at each allowed offset whose two values are
    the expected ones, redo the checksums, and count what still differs."""
    c, used = bytearray(chirp), {}
    for at, (cv, ov, why) in allowed.items():
        if c[at] != ours[at]:
            if (c[at], ours[at]) == (cv, ov):
                c[at] = ov
                used[why] = used.get(why, 0) + 1
            else:
                print(f'  {label}: 0x{at:04X} ({why}) chirp {c[at]:02X} ours {ours[at]:02X}, not as expected')
    sums(c)
    bad = [i for i in range(len(c)) if c[i] != ours[i]]
    for i in bad[:24]:
        where = f' (memory {(i - 0x2D4A) // 32 + 1} byte {(i - 0x2D4A) % 32})' if 0x2D4A <= i < 0x9DCA else ''
        print(f'  {label}: 0x{i:04X}{where} chirp {c[i]:02X} ours {ours[i]:02X}')
    print(f'  {label}: {len(bad)} bytes differ; allowed: {used or "none"}')
    return len(bad)


def extra(j):
    o = j['options']
    g = RadioSettingGroup('extra', 'extra')
    flag = lambda n, v: g.append(RadioSetting(n, n, RadioSettingValueBoolean(v)))
    pick = lambda n, l, i: g.append(RadioSetting(n, n, RadioSettingValueList(l, current_index=i)))
    pick('rf_squelch', ft70.RFSQUELCH, int(o['rf_squelch'][1:]) if 'rf_squelch' in o else 0)
    pick('dcs_inv', ft70.DCS_INV, POL[j['pol']])
    pick('clock_shift', ft70.CLOCK_SHIFT, int(o.get('clock_shift') == 'on'))
    flag('att', o.get('att') == 'on')
    flag('bell', o.get('bell') == 'on')
    flag('display_tag', o.get('display') != 'frequency')
    flag('ysf_ams', o.get('ams') == 'on')
    flag('ysf_vw', j['mode'] == 'YSF-VW')
    return g


def main():
    d = sys.argv[1]
    rd = lambda f: open(os.path.join(d, f), 'rb').read()
    fails = 0

    # 1. The matrix, and the full radios.
    for spec_file, image in [('matrix', 'ours.bin')] + [(f'wide_{i}', f'wide_{i}.bin') for i in range(4)]:
        r = radio(rd('base.bin'))
        spec = json.load(open(os.path.join(d, f'{spec_file}.json')))
        ours = rd(image)
        allowed = {}
        for j in spec['memories']:
            m = chirp_common.Memory()
            m.number = j['number']
            m.freq, m.offset, m.tmode, m.rtone, m.dtcs = j['freq'], j['offset'], j['tmode'], j['rtone'], j['dtcs']
            m.duplex = '' if j['duplex'] == 'off' else j['duplex']
            m.mode = 'DN' if j['mode'].startswith('YSF') else j['mode']
            m.cross_mode = j['cross_mode']
            m.power = [p for p in r.get_features().valid_power_levels if str(p) == POWER[j['power']]][0]
            m.tuning_step = j['tuning_step']
            m.name = j['name']
            m.extra = extra(j)
            for msg in r.validate_memory(m):
                print(f'  {spec_file} {m.number}: CHIRP says {msg}')
            r.set_memory(m)
            # Byte 0's low nibble: CHIRP writes 5 in every new record; ours follows
            # ADMS-10's get_RefFreq, by step.
            at = 0x2D4A + (j['number'] - 1) * 32
            allowed[at] = (r.get_mmap()[at][0], r.get_mmap()[at][0] & 0xF0 | {5.0: 0, 8.33: 0xF}.get(j['tuning_step'], 5),
                           "ref_freq as ADMS-10's")
        bm = r.get_bank_model()
        for bank, b in zip(bm.get_mappings(), spec['banks']):
            bank.set_name(b['name'])
            for n in b['members']:
                bm.add_memory_to_mapping(r.get_memory(n), bank)
        fails += compare(packed(r), ours, spec_file, allowed)

        # CHIRP reads what we wrote.
        r = radio(ours)
        for j in spec['memories']:
            cm = r.get_memory(j['number'])
            want = dict(freq=j['freq'], duplex='' if j['duplex'] == 'off' else j['duplex'], tmode=j['tmode'],
                        name=j['name'], power=POWER[j['power']],
                        mode='DN' if j['mode'].startswith('YSF') else j['mode'])
            got = dict(freq=cm.freq, duplex=cm.duplex, tmode=cm.tmode, name=cm.name.rstrip(), power=str(cm.power),
                       mode=cm.mode)
            # 8.33 kHz frequencies are written to the nearest hertz on both sides.
            if abs(got['freq'] - want['freq']) <= 1:
                got['freq'] = want['freq']
            if got != want:
                print(f'  memory {j["number"]}: asked {want}\n              CHIRP {got}'); fails += 1
        print(f'  {spec_file}: {len(spec["memories"])} memories, {len(spec["banks"])} banks read back by CHIRP')

    # 2. Every setting CHIRP has.
    r = radio(rd('base.bin'))
    want = json.load(open(os.path.join(d, 'settings.json')))
    ours = rd('settings_ours.bin')
    schema = {f['key']: f for f in json.load(open(os.path.join(
        os.path.dirname(os.path.abspath(__file__)), '../../src-tauri/src/yaesu_ft70d/ft70d.json')))}
    group = r.get_settings()
    by_name = {s.get_name(): s for s in walk(group)}
    done = set()
    for key, v in want.items():
        if key in ADMS_ONLY:
            continue
        if key.startswith('pag_cd'):
            s = by_name['pager_rx' if key[6] == 'r' else 'pager_tx']
            s.value.set_value(f'{want[key[:-1] + "1"]} {want[key[:-1] + "2"]}')
            done.add(key)
            continue
        s = by_name[SETTINGS[key]]
        kind = schema[key]['type']
        if kind == 'text':
            s.value.set_value(v.replace('*', 'E').replace('#', 'F') if key.startswith('dtmf') else v)
        elif hasattr(s.value, 'get_options'):
            s.value.set_value(s.value.get_options()[int(v) if kind == 'boolean' else schema[key]['options'].index(v)])
        else:
            s.value.set_value(v)
        done.add(key)
    r.set_settings(group)
    chirp = packed(r)
    allowed = {0xCF7E: (0, 1, "standby beep, 1 = ON as ADMS-10's")} if want['bep_stb'] == 'ON' else \
              {0xCF7E: (0, 0, "standby beep, 1 = ON as ADMS-10's")}
    for key, at in ADMS_ONLY.items():
        # The temperature unit shares its byte with settings CHIRP does set.
        ov = chirp[at] ^ 0x08 if key == 'temp_unit' else ours[at]
        allowed[at] = (chirp[at], ov, 'settings CHIRP lacks')
    fails += compare(chirp, ours, 'settings', allowed)
    print(f'  settings: {len(done)} set in CHIRP, {len(ADMS_ONLY)} it lacks; missing: '
          f'{sorted(set(want) - done - set(ADMS_ONLY)) or "none"}')

    print('PASS' if fails == 0 else f'FAIL ({fails})')
    sys.exit(1 if fails else 0)


if __name__ == '__main__':
    main()
