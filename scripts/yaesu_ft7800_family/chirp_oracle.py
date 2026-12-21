"""CHIRP oracle for the Yaesu FT-7800 family (#168).

The Rust harness (`yaesu_ft7800::oracle`) wrote <oracle-dir>/{ft7800,ft8800,ft8900}.
CHIRP decodes the anchor, sets the same matrix, banks and settings on the same
bases, and the WHOLE image must equal ours except for the departures printed
here, each of which G4HFQ's programmers contradict CHIRP on
(docs/radios/yaesu-ft7800-family.md).

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir>

Proves the port matches CHIRP, nothing about the radio.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.drivers import ft7800 as F

CLASS = {'ft7800': F.FT7800Radio, 'ft8800': F.FT8800Radio, 'ft8900': F.FT8900Radio}
POWER = {'High': 'Hi'}
# our key -> (CHIRP's struct field, stored value from the form's value)
CHIRP = {
    'ft7800': dict(apo='apo', tot='tot', dimmer='dimmer', mic='microphone_type', dcs_nr='dcs_polarity', rf_sql='rf_sql',
                   hyper='hyper_write', mem_only='memory_only', ar_bep='arts_mode', cwid_on='arts_cwid_enable',
                   pri_rvt='priority_revert', ssrch='smart_search', edg_bep='beep_edge', lock='lock', hm_rev='prog_tone_vm',
                   prg_pnl='prog_panel_acc', dt_dly='dtmf_delay', dt_spd='dtmf_speed', inet='inet_mode',
                   prg_p1='prog_p1', prg_p2='prog_p2', prg_p3='prog_p3', prg_p4='prog_p4', ar_int='arts_interval'),
    'ft8800': dict(apo='apo', beep='beep', dimmer='backlight', vfo_bnd='vfo_band_edge', key_mod='key_mod', lock='lock',
                   lockt='lockt', mute='mute', mic='mic', arts='arts_mode', cwid_on='arts_cwid_enable',
                   prg_p1='prog_p1', prg_p2='prog_p2', prg_p3='prog_p3', prg_p4='prog_p4'),
    'ft8900': {},
}


def diff(a, b, label, allow=()):
    bad = [i for i in range(max(len(a), len(b))) if i >= len(a) or i >= len(b) or a[i] != b[i]]
    out = [i for i in bad if not any(lo <= i < hi for lo, hi, _ in allow)]
    for i in out[:20]:
        print(f'  {label}: 0x{i:04X} chirp {a[i]:02X} ours {b[i]:02X}')
    for lo, hi, why in allow:
        n = sum(lo <= i < hi for i in bad)
        if n:
            print(f'  {label}: {n} bytes at 0x{lo:04X}-0x{hi - 1:04X}: {why}')
    return len(out)


def main():
    root = sys.argv[1]
    repo = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../src-tauri/src/yaesu_ft7800')
    total = 0
    for name, cls in CLASS.items():
        d = os.path.join(root, name)
        rd = lambda f: open(os.path.join(d, f), 'rb').read()
        js = lambda f: json.load(open(os.path.join(d, f)))
        fails = 0

        def radio(img):
            r = cls(None)
            r._mmap = memmap.MemoryMapBytes(bytes(img))
            r.process_mmap()
            return r, (r.get_sub_devices() if name == 'ft8800' else [r])

        # 1. The anchor.
        _, sides = radio(rd('anchor.bin'))
        ours = {(m['side'], m['number']): m for m in js('anchor.json')}
        seen = 0
        for s, sub in enumerate(sides):
            lo, hi = sub.get_features().memory_bounds
            for n in range(lo, hi + 1):
                c = sub.get_memory(n)
                o = ours.get((s, n))
                if c.empty or o is None:
                    fails += (not c.empty) or o is not None
                    continue
                seen += 1
                want = dict(freq=c.freq, name=c.name, mode=c.mode, tmode=c.tmode, duplex=c.duplex)
                want['power'] = {'Hi': 'High'}.get(str(c.power), str(c.power))
                if c.duplex:
                    want['offset'] = c.offset
                if c.tmode in ('Tone', 'TSQL'):
                    want['rtone'] = c.rtone
                if c.tmode == 'DTCS':
                    want['dtcs'] = c.dtcs
                got = {k: o[k] for k in want}
                if got != want:
                    print(f'  side {s} memory {n}: CHIRP {want}\n    ours {got}')
                    fails += 1
        print(f'{name}: anchor, {seen} memories compared')

        # 2. The matrix and the banks, on every side.
        r, sides = radio(rd('base.bin'))
        spec = js('matrix.json')
        for sub in sides:
            for j in spec['memories']:
                m = chirp_common.Memory()
                m.number, m.freq, m.duplex, m.offset = j['number'], j['freq'], j['duplex'], j['offset']
                m.mode, m.tmode, m.rtone, m.dtcs = j['mode'], j['tmode'], j['rtone'], j['dtcs']
                m.power = [p for p in F.FTx800Radio.POWER_LEVELS_VHF if str(p) == POWER.get(j['power'], j['power'])][0]
                m.tuning_step, m.name = j['step'], j['name']
                sub.set_memory(m)
        allow = []
        if name != 'ft8900':
            bm = sides[0].get_bank_model()
            maps = bm.get_mappings()
            blank = sides[0]._memobj.bank_channels
            for b in range(len(maps)):
                for w in range(len(blank[b].bitmap)):
                    blank[b].bitmap[w] = 0
            for i, members in enumerate(spec['banks']):
                for n in members:
                    bm.add_memory_to_mapping(sides[0].get_memory(n), maps[i])
        if name == 'ft8800':
            allow = [(0x4E48, 0x50C8, "the right side's own banks, which CHIRP does not write"),
                     (0x56C8, 0x56C9, 'the checksum, over those')]
        r.update_checksums()
        n = diff(bytes(r._mmap.get_packed()), rd('ours.bin'), 'matrix', allow)
        print(f'  matrix: {len(spec["memories"])} memories on {len(sides)} side(s), {n} bytes differ')
        fails += n

        # 3. The settings CHIRP also has, by the value it stores.
        schema = {f['key']: f for f in json.load(open(os.path.join(repo, name + '.json')))}
        want, image, mine = js('settings.json'), rd('settings_ours.bin'), rd('anchor.bin')
        r, _ = radio(mine)
        ours_r, _ = radio(image)
        bad = 0
        for key, attr in CHIRP[name].items():
            f, val = schema[key], want[key]
            stored = int(val) if f['type'] == 'boolean' else f['options'].index(val) + (26 if key.startswith('prg_p') and key != 'prg_pnl' else 0)
            setattr(r._memobj.settings, attr, stored)
            got = int(getattr(ours_r._memobj.settings, attr))
            if got != stored:
                print(f'  {key}: CHIRP reads {got}, we meant {stored}')
                bad += 1
        # Everything CHIRP has no field for, or reads otherwise, comes from ours;
        # the bits it does have must then be the whole of the difference.
        if CHIRP[name]:
            packed = bytes(r._mmap.get_packed())
            known = [int(a) ^ int(b) for a, b in zip(packed, mine)]
            for i, bits in enumerate(known):
                if bits & (packed[i] ^ image[i]):
                    print(f'  settings: 0x{i:04X} chirp {packed[i]:02X} ours {image[i]:02X}')
                    bad += 1
        print(f'  settings: {len(CHIRP[name])} CHIRP has, {bad} differ')
        fails += bad
        print(f'{name}: {"PASS" if not fails else "FAIL %d" % fails}')
        total += fails
    sys.exit(bool(total))


if __name__ == '__main__':
    main()
