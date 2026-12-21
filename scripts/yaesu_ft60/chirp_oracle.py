"""CHIRP oracle for the Yaesu FT-60 Experimental model (#168).

The Rust harness (`yaesu_ft60::oracle`) wrote, in <oracle-dir>/ft60:
  1. anchor.bin (CHIRP's radio-written test image) and anchor.json, our decode
     of every memory in use: CHIRP decodes the same bytes, field by field;
  2. base.bin, matrix.json and ours.bin: CHIRP sets every memory and bank
     mapping in matrix.json on base.bin, updates the checksum, and the WHOLE
     image must equal ours.bin;
  3. settings.json and settings_ours.bin: CHIRP sets every value through its
     own get_settings()/set_settings() on anchor.bin, and the WHOLE image must
     equal settings_ours.bin.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir>

Proves the port matches CHIRP, nothing about the radio.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.drivers.ft60 import FT60Radio
from chirp.settings import RadioSetting


def radio(img):
    r = FT60Radio(None)
    r._mmap = memmap.MemoryMapBytes(bytes(img))
    r.process_mmap()
    return r


def walk(group):
    for el in group:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


def diff(a, b, label):
    bad = [i for i in range(max(len(a), len(b))) if i >= len(a) or i >= len(b) or a[i] != b[i]]
    for i in bad[:20]:
        print(f'  {label}: 0x{i:04X} chirp {a[i]:02X} ours {b[i]:02X}')
    return len(bad)


def main():
    d = os.path.join(sys.argv[1], 'ft60')
    rd = lambda f: open(os.path.join(d, f), 'rb').read()
    fails = 0

    # 1. The anchor.
    anchor = rd('anchor.bin')
    r = radio(anchor)
    ours = {m['number']: m for m in json.load(open(os.path.join(d, 'anchor.json')))}
    shown = 0
    for n in range(1, 1001):
        cm = r.get_memory(n)
        if cm.empty:
            if n in ours:
                print(f'  memory {n}: CHIRP empty, ours {ours[n]}'); fails += 1
            continue
        shown += 1
        o = ours.get(n)
        if o is None:
            print(f'  memory {n}: ours empty'); fails += 1; continue
        tm = cm.tmode
        c = {'freq': cm.freq, 'duplex': cm.duplex,
             'offset': cm.offset if cm.duplex in ('+', '-', 'split') else 0,
             'mode': cm.mode, 'tmode': tm, 'power': str(cm.power), 'name': cm.name, 'skip': cm.skip}
        if tm == 'Cross':
            c['cross_mode'] = cm.cross_mode
        if tm in ('Tone', 'TSQL', 'TSQL-R') or (tm == 'Cross' and 'Tone' in cm.cross_mode):
            c['rtone'] = cm.rtone
        if tm == 'DTCS' or tm == 'Cross':
            c['dtcs'] = cm.dtcs
        oo = {k: o.get(k) for k in c}
        if c != oo:
            print(f'  memory {n}: CHIRP {c}\n             ours  {oo}'); fails += 1
    print(f'  anchor: {shown} memories compared')

    # 2. The matrix and banks on the emptied base.
    r = radio(rd('base.bin'))
    spec = json.load(open(os.path.join(d, 'matrix.json')))
    for j in spec['memories']:
        m = chirp_common.Memory()
        m.number = j['number']
        m.freq, m.duplex, m.offset = j['freq'], j['duplex'], j['offset']
        m.mode, m.tmode, m.rtone, m.dtcs = j['mode'], j['tmode'], j['rtone'], j['dtcs']
        m.cross_mode = j['cross_mode']
        m.power = [p for p in r.get_features().valid_power_levels if str(p) == j['power']][0]
        m.skip, m.tuning_step = j['skip'], j['tuning_step']
        m.name = r.filter_name(j['name'])
        msgs = r.validate_memory(m)
        if msgs:
            print(f'  matrix {m.number}: CHIRP says {msgs}')
        r.set_memory(m)
    bm = r.get_bank_model()
    banks = bm.get_mappings()
    for i, members in enumerate(spec['banks']):
        for n in members:
            bm.add_memory_to_mapping(r.get_memory(n), banks[i])
    # The one departure: byte 10 of a fresh record is 0F (the radio holds 0F
    # in all 1000 records of its own image, and FT-60 Commander writes 0F);
    # CHIRP zero-fills it. Put ours in CHIRP's image there, then compare all.
    ours = rd('ours.bin')
    mm = r.get_mmap()
    allowed = 0
    for j in spec['memories']:
        at = 0x248 + (j['number'] - 1) * 16 + 10
        if mm[at][0] == 0 and ours[at] == 0x0F:
            mm[at] = b'\x0f'
            allowed += 1
    r.update_checksums()
    n = diff(bytes(mm.get_packed()), ours, 'matrix')
    print(f'  matrix: {len(spec["memories"])} memories, {len(spec["banks"])} banks, {n} bytes differ '
          f'(+ {allowed} fresh records with byte 10 = 0F where CHIRP writes 00)')
    fails += n

    # 3. Every setting.
    r = radio(anchor)
    want = json.load(open(os.path.join(d, 'settings.json')))
    group = r.get_settings()
    seen = set()
    for s in walk(group):
        k = s.get_name()
        if k not in want:
            continue
        w = want[k]
        if 'index' in w:
            s.value.set_value(s.value.get_options()[w['index']])
        else:
            s.value.set_value(w['text'])
        seen.add(k)
    missing = set(want) - seen
    if missing:
        print(f'  settings CHIRP does not offer: {sorted(missing)}'); fails += len(missing)
    r.set_settings(group)
    r.update_checksums()
    n = diff(bytes(r.get_mmap().get_packed()), rd('settings_ours.bin'), 'settings')
    print(f'  settings: {len(seen)} set, {n} bytes differ'); fails += n

    print('PASS' if fails == 0 else f'FAIL ({fails})')
    sys.exit(1 if fails else 0)


if __name__ == '__main__':
    main()
