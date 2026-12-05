"""CHIRP oracle for the TD-H8 family's Experimental models (#168).

For each model directory the Rust harness (`tidradio_tdh8::oracle`) wrote:
  1. load base.bin into CHIRP's class for that model, set the matrix memories
     into channels 1..N and empty every other channel 1-199 through CHIRP's
     own set_memory, and diff the WHOLE image against ours.bin; then read our
     memories back through CHIRP;
  2. decode base.bin (radio-authored, from CHIRP's tests/images) through CHIRP
     and compare it with our decode of the same bytes;
  3. load base.bin again, set every value in settings.json through CHIRP's
     own get_settings()/set_settings() — the changed settings only, so CHIRP
     re-applying a setting it cannot round-trip does not count against us —
     and diff the WHOLE image against settings_ours.bin.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir> [model_key ...]

Evidence in docs/radios/tidradio-tdh8-family.md was taken at CHIRP b63b38d1.
Proves the port matches CHIRP, nothing about the radios.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.settings import RadioSetting, RadioSettingValueList, RadioSettingValueBoolean
from chirp.drivers import tdh8 as m
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vendor import vendor_class  # noqa: E402

# gen_settings.py's WITHHELD, plus the FM presets: CHIRP offering one is
# expected, not a gap.
WITHHELD = {'rxfreqa', 'rxfreqb', 'a', 'b', 'dira', 'dirb', 'fmvfo'}


def withheld(name):
    return name in WITHHELD or name.startswith('block')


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
    if len(a) != len(b):
        print(f"  {label}: lengths {len(a)} vs {len(b)}")
        return 1
    out = [i for i in range(len(a)) if a[i] != b[i]]
    if out:
        print(f"  {label}: {len(out)} bytes differ, first at image 0x{out[0]:04X}")
        for i in out[:12]:
            print(f"    0x{i:04X} ours {a[i]:02X} chirp {b[i]:02X}")
    return len(out)


def channels(d, cls):
    base = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = open(os.path.join(d, 'ours.bin'), 'rb').read()
    matrix = {e['number']: e for e in json.load(open(os.path.join(d, 'matrix.json')))}
    r = radio(cls, base)
    levels = {str(p): p for p in r.get_features().valid_power_levels}
    lo, hi = r.get_features().memory_bounds
    for n in range(lo, hi + 1):
        mm = chirp_common.Memory()
        mm.number = n
        e = matrix.get(n)
        if e is None:
            mm.empty = True
        else:
            mm.freq = e['freq']; mm.duplex = e['duplex']; mm.offset = e['offset']
            mm.tmode = e['tmode']; mm.rtone = e['rtone']; mm.ctone = e['ctone']
            mm.dtcs = e['dtcs']; mm.rx_dtcs = e['rx_dtcs']; mm.dtcs_polarity = e['dtcs_polarity']
            mm.cross_mode = e['cross_mode']; mm.mode = e['mode']
            mm.power = levels[e['power']]; mm.name = e['name']
        r.set_memory(mm)
    theirs = r.get_mmap().get_packed()
    bad = diff(ours, theirs, 'memories (whole image)')
    rr = radio(cls, ours)
    for n, e in matrix.items():
        mm = rr.get_memory(n)
        want = (e['freq'], e['name'][:8].rstrip(), e['mode'], e['power'])
        got = (mm.freq, mm.name, mm.mode, str(mm.power))
        if got != want:
            bad += 1
            print(f"  readback mem {n}: {got} != {want}")
    return len(matrix), bad


def anchor(d, cls):
    img = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = {x['n']: x for x in json.load(open(os.path.join(d, 'anchor_ours.json')))}
    r = radio(cls, img)
    lo, hi = r.get_features().memory_bounds
    theirs = {}
    for n in range(lo, hi + 1):
        mm = r.get_memory(n)
        if not mm.empty:
            theirs[n] = mm
    bad = 0
    if set(ours) != set(theirs):
        bad += 1
        print("  anchor: different slots", sorted(set(ours) ^ set(theirs))[:20])
    names = {'Low': 'Low', 'Mid': 'Med', 'High': 'High'}
    shown_off = []
    for n in sorted(set(ours) & set(theirs)):
        o, c = ours[n], theirs[n]
        tx = None if c.duplex == 'off' else (
            c.freq + c.offset if c.duplex == '+' else c.freq - c.offset if c.duplex == '-'
            else c.offset if c.duplex == 'split' else c.freq)
        otx = None if o['tx'] is None else round(o['tx'] * 1e6)
        # CHIRP's get_memory DISPLAYS a memory outside the model's TX bands as
        # duplex "off" whatever the record holds (the HAM image's NOAA channels
        # store TX = RX). Ours decodes the record; compare with the record.
        if c.duplex == 'off' and not chirp_common.in_range(c.freq, r.get_tx_bands()):
            raw = r._memobj.memory[n].txfreq
            tx = None if raw.get_raw() == b'\xff\xff\xff\xff' else int(raw) * 10
            shown_off.append(n)
        if (round(o['freq'] * 1e6) != c.freq or o['name'] != c.name.rstrip()
                or o['power'] != names[str(c.power)] or o['mode'] != c.mode or otx != tx):
            bad += 1
            print(f"  anchor mem {n}: ours {o} chirp {c.freq} {tx} {c.name!r} {c.power} {c.mode}")
    if shown_off:
        print(f"  ({len(shown_off)} memories CHIRP shows as duplex off, off the TX bands, "
              f"compared by their record: {shown_off})")
    return len(theirs), bad


def settings(d, cls):
    base = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = open(os.path.join(d, 'settings_ours.bin'), 'rb').read()
    spec = json.load(open(os.path.join(d, 'settings.json')))
    r = radio(cls, base)
    by_name = {s.get_name(): s for s in walk(r.get_settings())}
    applied, missing, changed = 0, [], []
    for key, val in spec['values'].items():
        s = by_name.get(key)
        if s is None:
            missing.append(key)
            continue
        v = s.value
        if isinstance(v, RadioSettingValueBoolean):
            v.set_value(bool(val))
        elif isinstance(v, RadioSettingValueList):
            v.set_value(val)
        else:
            v.set_value(str(val))
        changed.append(s)
        applied += 1
    r.set_settings(changed)
    theirs = r.get_mmap().get_packed()
    bad = diff(ours, theirs, 'settings image')
    chirp_only = sorted(n for n in by_name if n not in spec['values'] and not withheld(n))
    return applied, missing, chirp_only, bad


def main():
    d = sys.argv[1]
    keys = sys.argv[2:] or sorted(k for k in os.listdir(d) if os.path.isdir(os.path.join(d, k)))
    # Comparing nothing is not a match: an empty output directory (the Rust half
    # failed, or wrote elsewhere) must fail, as must a run missing a model.
    every = json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', '..',
                                        'src-tauri', 'src', 'tdh8_family', 'models.json')))
    absent = [k for k in (sys.argv[2:] or every) if not os.path.isfile(os.path.join(d, k, 'settings.json'))]
    if not keys or absent:
        sys.exit(f"RESULT: nothing to compare for {absent or 'any model'} in {d} "
                 "(run the Rust half first: TDH8_OUT=… cargo test … oracle -- --ignored)")
    total_bad = 0
    for key in keys:
        kd = os.path.join(d, key)
        spec = json.load(open(os.path.join(kd, 'settings.json')))
        cls = vendor_class(m, spec['class'])
        print(f"== {key} ({cls.VENDOR} {cls.MODEL} {getattr(cls, 'VARIANT', '')})")
        n, bad = channels(kd, cls)
        print(f"  memories: {n}, {bad} differing bytes/readbacks")
        an, abad = anchor(kd, cls)
        print(f"  anchor decode: {an} memories, {abad} differing")
        applied, missing, chirp_only, sbad = settings(kd, cls)
        print(f"  settings: {applied} applied through CHIRP, {sbad} differing bytes")
        if missing:
            print(f"  ours, not offered by CHIRP for this model: {missing}")
        if chirp_only:
            print(f"  CHIRP offers, not in our schema: {chirp_only}")
        total_bad += bad + abad + sbad + len(missing) + len(chirp_only)
    print("RESULT:", "MATCH" if total_bad == 0 else f"{total_bad} problems")
    sys.exit(0 if total_bad == 0 else 1)


if __name__ == '__main__':
    main()
