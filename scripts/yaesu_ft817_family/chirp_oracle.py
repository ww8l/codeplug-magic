"""CHIRP oracle for the Yaesu FT-817 / FT-817ND / FT-818ND Experimental models (#168).

In each case directory the Rust harness (`yaesu_ft817::oracle`) wrote:
  1. decode anchor.bin (a radio-written CHIRP test image) through CHIRP and
     compare every visible memory with anchor.json, our decode of the same
     bytes. The memories `meta.json` lists as departures (FT-817ND 42/58/84:
     FTBasicMMO reads + 1.6 MHz, CHIRP simplex) may differ in duplex/offset
     only, and are printed;
  2. load base.bin, set every memory in matrix.json, and diff the WHOLE image
     against ours.bin;
  3. load anchor.bin, set every value in settings.json through CHIRP's own
     get_settings()/set_settings(), and diff the WHOLE image against
     settings_ours.bin.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir>

Evidence in docs/radios/yaesu-ft817-family.md was taken at CHIRP b63b38d1.
Proves the port matches CHIRP, nothing about the radio.
"""
import importlib, json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.settings import RadioSetting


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


def diff(a, b, label):
    bad = [i for i in range(max(len(a), len(b))) if i >= len(a) or i >= len(b) or a[i] != b[i]]
    for i in bad[:20]:
        print(f'  {label}: 0x{i:04X} chirp {a[i]:02X} ours {b[i]:02X}')
    return len(bad)


def case(d):
    meta = json.load(open(os.path.join(d, 'meta.json')))
    mod, name = meta['class'].split('.')
    cls = getattr(importlib.import_module('chirp.drivers.' + mod), name)
    rd = lambda f: open(os.path.join(d, f), 'rb').read()
    fails = 0

    # 1. The anchor's memories, decoded by both.
    anchor = rd('anchor.bin')[:cls._memsize]
    r = radio(cls, anchor)
    ours = {m['number']: m for m in json.load(open(os.path.join(d, 'anchor.json')))}
    shown = 0
    for n in range(1, 201):
        cm = r.get_memory(n)
        if cm.empty:
            if n in ours:
                print(f'  memory {n}: CHIRP empty, ours {ours[n]}'); fails += 1
            continue
        shown += 1
        o = ours.get(n)
        if o is None:
            print(f'  memory {n}: ours empty'); fails += 1; continue
        c = {'freq': cm.freq, 'duplex': cm.duplex, 'offset': cm.offset if cm.duplex else 0,
             'mode': cm.mode, 'tmode': cm.tmode, 'name': cm.name}
        oo = {k: o[k] for k in c}
        if c != oo:
            if n in meta['departures'] and \
                    {k: v for k, v in c.items() if k not in ('duplex', 'offset')} == \
                    {k: v for k, v in oo.items() if k not in ('duplex', 'offset')}:
                print(f'  departure, memory {n}: CHIRP {c["duplex"]!r} {c["offset"]}, '
                      f'ours {oo["duplex"]!r} {oo["offset"]} (FTBasicMMO\'s reading)')
            else:
                print(f'  memory {n}: CHIRP {c} ours {oo}'); fails += 1
    print(f'  anchor: {shown} memories compared')

    # 2. The channel matrix on the emptied base.
    r = radio(cls, rd('base.bin'))
    for j in json.load(open(os.path.join(d, 'matrix.json'))):
        m = chirp_common.Memory()
        m.number = j['number']
        m.freq, m.duplex, m.offset = j['freq'], j['duplex'], j['offset']
        m.mode, m.tmode, m.rtone, m.dtcs = j['mode'], j['tmode'], j['rtone'], j['dtcs']
        m.name = j['name']
        msgs = r.validate_memory(m)
        if msgs:
            print(f'  matrix {m.number}: CHIRP says {msgs}')
        r.set_memory(m)
    n = diff(bytes(r.get_mmap().get_packed()), rd('ours.bin'), 'matrix')
    print(f'  matrix: {n} bytes differ'); fails += n

    # 3. Every setting.
    r = radio(cls, anchor)
    want = json.load(open(os.path.join(d, 'settings.json')))
    group = r.get_settings()
    seen = set()
    for s in walk(group):
        k = s.get_name()
        if k in want:
            s.value.set_value(want[k])
            seen.add(k)
    missing = set(want) - seen
    if missing:
        print(f'  settings CHIRP does not offer: {sorted(missing)}'); fails += len(missing)
    r.set_settings(group)
    n = diff(bytes(r.get_mmap().get_packed()), rd('settings_ours.bin'), 'settings')
    print(f'  settings: {len(seen)} set, {n} bytes differ'); fails += n
    return fails


def main():
    root = sys.argv[1]
    total = 0
    for c in sorted(os.listdir(root)):
        print(c)
        total += case(os.path.join(root, c))
    print('PASS' if total == 0 else f'FAIL ({total})')
    sys.exit(1 if total else 0)


if __name__ == '__main__':
    main()
