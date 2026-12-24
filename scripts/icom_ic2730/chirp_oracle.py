"""CHIRP oracle for the Icom IC-2730A and IC-2730E Experimental models (#168).

The Rust harness (`icom_ic2730::oracle`) wrote, per model in <oracle-dir>/<key>:
  1. anchor.bin (CHIRP's radio-written test image) and anchor.json, our decode
     of every memory in use: CHIRP decodes the same bytes, field by field;
  2. base.bin, matrix.json and ours.bin: CHIRP sets every memory, bank mapping
     and bank name in matrix.json on base.bin, and the WHOLE image must equal
     ours.bin except the departures below;
  3. settings.json and settings_ours.bin: CHIRP sets every value through its
     own get_settings()/set_settings() on anchor.bin, and the WHOLE image must
     equal settings_ours.bin.

Departures (the radio's own encodings, where CHIRP's writer differs — see
`radios/icom_ic2730/memory.rs`), counted and listed, not failed:
  * record byte 5 high nibble (tuning step): ours 8, the radio's default;
  * record byte 8: ours FF, the radio's default;
  * a 6.25 kHz memory: ours stores the offset in 6.25 kHz units too (flag
    0x01) and sets bit 5 of the bank byte, as every such memory the radio
    stored does;
  * a memory with a zero offset: CHIRP sets the 8.33 kHz offset flag (0x02),
    because its `offset % 8333 == 0` test is true for 0; ours writes none;
  * an AIR-band memory (118-137 MHz): ours is CS-2730's encoding, 8.33 kHz units
    (flags 12), its step and mode, and bit 6 of the bank byte; CHIRP writes
    5 kHz units;
  * a bank entry: ours writes CS-2730's form (`1F 00` in no bank, the bank
    number with no bit 7), where CHIRP leaves the A image's factory `9F FF`.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir>

Proves the port matches CHIRP, nothing about the radio.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.drivers.ic2730 import IC2730Radio, IC2730ERadio
from chirp.settings import RadioSetting

CLASSES = {'icom_ic2730a': IC2730Radio, 'icom_ic2730e': IC2730ERadio}
REC, BANK = 17, 0x4440


def radio(cls, img):
    r = cls(None)
    r._mmap = memmap.MemoryMapBytes(bytes(img))
    r.process_mmap()
    return r


def walk(group):
    for el in group:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


def classify(i, ours, chirp, sixes, zero_offset, air=()):
    if i < 1000 * REC:
        slot, k = divmod(i, REC)
        if slot in air and k in (0, 1, 2, 5):
            return 'airband as CS-2730 writes it'
        if k == 0 and slot in zero_offset and chirp[i] == ours[i] | 0x08:
            return 'zero offset 8.33 flag'
        if k == 5 and (ours[i] & 0x0F) == (chirp[i] & 0x0F):
            return 'step nibble'
        if k == 8:
            return 'byte 8'
        if slot in sixes and k in (0, 3, 4):
            return '6.25 kHz offset units'
    if BANK <= i < BANK + 2000:
        slot, k = divmod(i - BANK, 2)
        if k == 0 and slot in air and ours[i] & 0x40:
            return 'airband as CS-2730 writes it'
        if k == 0 and chirp[i] & 0x80 and ours[i] == chirp[i] & 0x7F | (ours[i] & 0x60):
            return 'Icom bank form'
        if k == 1 and chirp[i] == 0xFF and ours[i] == 0:
            return 'Icom bank form'
        if k == 0 and slot in sixes and ours[i] == chirp[i] | 0x20:
            return '6.25 kHz bank bit'
    return None


def main():
    root = sys.argv[1]
    fails = 0
    for key, cls in CLASSES.items():
        d = os.path.join(root, key)
        rd = lambda f: open(os.path.join(d, f), 'rb').read()
        print(f'== {key}')

        # 1. The anchor.
        r = radio(cls, rd('anchor.bin'))
        bad = 0
        for m in json.load(open(os.path.join(d, 'anchor.json'))):
            cm = r.get_memory(m['number'])
            got = {
                'freq': cm.freq, 'name': cm.name, 'duplex': cm.duplex, 'offset': cm.offset, 'mode': cm.mode,
                'tmode': cm.tmode, 'rtone': cm.rtone, 'ctone': cm.ctone, 'dtcs': cm.dtcs,
                'dtcs_polarity': cm.dtcs_polarity, 'skip': cm.skip,
            }
            if cm.tmode == 'Cross':
                got['cross_mode'] = cm.cross_mode
            for k, v in got.items():
                want = m[k]
                if want != v and not (k in ('rtone', 'ctone') and abs((want or 0) - v) < 0.05):
                    bad += 1
                    print(f'  anchor memory {m["number"]} {k}: chirp {v!r} ours {want!r}')
        print(f'  anchor: {bad} field differences')
        fails += bad

        # 2. The matrix.
        r = radio(cls, rd('base.bin'))
        mx = json.load(open(os.path.join(d, 'matrix.json')))
        bm = r.get_bank_model()
        banks = bm.get_mappings()
        for i, name in enumerate(mx['bank_names']):
            banks[i].set_name(name)
        sixes, zero_offset, air = set(), set(), set()
        for m in mx['memories']:
            mem = chirp_common.Memory()
            mem.number = m['number']
            mem.name = m['name']
            mem.freq = m['freq']
            mem.duplex = m['duplex']
            mem.offset = m['offset']
            mem.mode = m['mode']
            mem.tmode = m['tmode']
            mem.cross_mode = m['cross_mode']
            mem.rtone = m['rtone']
            mem.ctone = m['ctone']
            mem.dtcs = m['dtcs']
            mem.dtcs_polarity = m['dtcs_polarity']
            mem.tuning_step = 5.0
            r.set_memory(mem)
            if m['freq'] % 5000:
                sixes.add(m['number'])
            if m['offset'] == 0:
                zero_offset.add(m['number'])
            if 118_000_000 <= m['freq'] < 137_000_000:
                air.add(m['number'])
            if m['bank']:
                b, idx = m['bank']
                bm.add_memory_to_mapping(mem, banks[b])
                bm.set_memory_index(mem, banks[b], idx)
        # 446.8125 and 145.3875 are 6.25 kHz; every other matrix entry is 5 kHz.
        chirp = r._mmap.get_packed()
        ours = rd('ours.bin')
        kinds, other = {}, []
        for i in range(len(ours)):
            if ours[i] != chirp[i]:
                k = classify(i, ours, chirp, sixes, zero_offset, air)
                if k:
                    kinds[k] = kinds.get(k, 0) + 1
                else:
                    other.append(i)
        for i in other[:20]:
            print(f'  matrix: 0x{i:04X} chirp {chirp[i]:02X} ours {ours[i]:02X}')
        print(f'  matrix: {len(other)} unexplained bytes; departures {kinds}')
        fails += len(other)

        # 3. Settings.
        r = radio(cls, rd('anchor.bin'))
        st = json.load(open(os.path.join(d, 'settings.json')))
        values, names = st['values'], st['chirp']
        options = {f['key']: f.get('options') for f in st['schema'] if 'key' in f}
        by_name = {s.get_name(): s for s in walk(r.get_settings())}
        links = {}
        for key, v in values.items():
            n = names[key]
            if '#' in n:
                base, letter = n.split('#')
                cur = links.setdefault(base, list(str(by_name[base].value)))
                idx = ord(letter) - 65
                cur[idx] = letter if v else '_'
                continue
            s = by_name[n]
            val = s.value
            if key.startswith('dtmf_') and key != 'dtmf_speed':
                val.set_value(v)
            elif isinstance(v, bool):
                val.set_value(v)
            elif hasattr(val, 'get_options'):
                val.set_index(options[key].index(v))
            elif key == 'beeplv':
                val.set_value(int(v))
            else:
                val.set_value(v)
        for base, cur in links.items():
            by_name[base].value.set_value(''.join(cur))
        # Only what was set: CHIRP's set_settings() re-applying its own
        # program-scan edges is not a no-op on the A image.
        touched = {n.split('#')[0] for n in names.values()}
        r.set_settings(_apply(r, {n: s for n, s in by_name.items() if n in touched}))
        chirp = r._mmap.get_packed()
        ours = rd('settings_ours.bin')
        diff = [i for i in range(len(ours)) if ours[i] != chirp[i]]
        for i in diff[:20]:
            print(f'  settings: 0x{i:04X} chirp {chirp[i]:02X} ours {ours[i]:02X}')
        print(f'  settings: {len(values)} values set, {len(diff)} bytes differ')
        fails += len(diff)
    print('PASS' if fails == 0 else f'FAIL ({fails})')
    sys.exit(1 if fails else 0)


def _apply(r, by_name):
    """CHIRP's set_settings walks a settings tree; rebuild one from ours."""
    from chirp.settings import RadioSettings, RadioSettingGroup
    g = RadioSettingGroup('all', 'all')
    for s in by_name.values():
        g.append(s)
    return RadioSettings(g)


if __name__ == '__main__':
    main()
