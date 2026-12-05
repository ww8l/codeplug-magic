"""CHIRP oracle for the UV-17Pro family's Experimental models (#168).

For each model directory the Rust harness (`baofeng_uv17pro::oracle`) wrote:
  1. load base.bin into CHIRP's class for that model, set the matrix memories,
     and diff the channel array against ours.bin; then read our bytes back
     through CHIRP;
  2. decode the radio-authored anchor.bin through CHIRP and compare it with
     our decode of the same bytes;
  3. load base.bin again, set every value in settings.json through CHIRP's
     own get_settings()/set_settings(), and diff the WHOLE image against
     settings_ours.bin.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir> [model_key ...]

Evidence in docs/radios/baofeng-uv17pro-family.md was taken at CHIRP b63b38d1.
Proves the port matches CHIRP, nothing about the radios.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.settings import RadioSetting, RadioSettingValueList, RadioSettingValueBoolean
from chirp.drivers import baofeng_uv17Pro as m
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from vendor import vendor_class  # noqa: E402

CHANNELS = 0x7D00  # 1000 × 32
# Settings we deliberately do not emit (gen_settings.py's WITHHELD): CHIRP
# offering one is expected, not a gap.
WITHHELD = {'settings.key2short'}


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


def diff(a, b, lo, hi, label):
    out = [i for i in range(lo, hi) if a[i] != b[i]]
    if out:
        print(f"  {label}: {len(out)} bytes differ, first at image 0x{out[0]:04X}")
        for i in out[:12]:
            print(f"    0x{i:04X} ours {a[i]:02X} chirp {b[i]:02X}")
    return len(out)


def channels(d, cls):
    base = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = open(os.path.join(d, 'ours.bin'), 'rb').read()
    matrix = json.load(open(os.path.join(d, 'matrix.json')))
    r = radio(cls, base)
    rf = r.get_features()
    levels = {str(p): p for p in rf.valid_power_levels}
    first = rf.memory_bounds[0]
    for e in matrix:
        mm = chirp_common.Memory()
        mm.number = e['number'] + first
        mm.freq = e['freq']; mm.duplex = e['duplex']; mm.offset = e['offset']
        mm.tmode = e['tmode']; mm.rtone = e['rtone']; mm.ctone = e['ctone']
        mm.dtcs = e['dtcs']; mm.rx_dtcs = e['rx_dtcs']; mm.dtcs_polarity = e['dtcs_polarity']
        mm.cross_mode = e['cross_mode']; mm.mode = e['mode']
        mm.power = levels[e['power']]; mm.name = e['name']
        r.set_memory(mm)
    theirs = r.get_mmap().get_packed()
    bad = diff(ours, theirs, 0, CHANNELS, 'memories')
    rr = radio(cls, ours)
    for e in matrix:
        mm = rr.get_memory(e['number'] + first)
        want = (e['freq'], e['name'], e['mode'], e['power'])
        got = (mm.freq, mm.name, mm.mode, str(mm.power))
        if got != want:
            bad += 1
            print(f"  readback mem {e['number']}: {got} != {want}")
    return len(matrix), bad


def anchor(d, cls):
    img = open(os.path.join(d, 'anchor.bin'), 'rb').read()
    ours = {x['n']: x for x in json.load(open(os.path.join(d, 'anchor_ours.json')))}
    r = radio(cls, img)
    first = r.get_features().memory_bounds[0]
    theirs = {}
    for n in range(1000):
        mm = r.get_memory(n + first)
        if not mm.empty:
            theirs[n] = mm
    bad = 0
    if set(ours) != set(theirs):
        bad += 1
        print("  anchor: different slots", sorted(set(ours) ^ set(theirs))[:20])
    for n in sorted(set(ours) & set(theirs)):
        o, c = ours[n], theirs[n]
        if (round(o['freq'] * 1e6) != c.freq or o['name'] != c.name.rstrip()
                or o['power'] != str(c.power) or o['mode'] != c.mode):
            bad += 1
            print(f"  anchor mem {n}: ours {o} chirp {c.freq} {c.name!r} {c.power} {c.mode}")
    return len(theirs), bad


def settings(d, cls):
    base = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = open(os.path.join(d, 'settings_ours.bin'), 'rb').read()
    spec = json.load(open(os.path.join(d, 'settings.json')))
    r = radio(cls, base)
    groups = r.get_settings()
    by_name = {s.get_name(): s for s in walk(groups)}
    applied, missing = 0, []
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
        applied += 1
    # A value CHIRP could not load cannot be written back by CHIRP either.
    for s in by_name.values():
        if s.value.get_value() is None and s.value.get_mutable():
            s.value.set_mutable(False)
    # A withheld setting is one we never write; CHIRP must not write it either
    # (its apply callback would rewrite a byte it cannot map, even unchanged).
    # set_settings runs an apply callback whatever the mutability, so both go.
    for n in WITHHELD & set(by_name):
        by_name[n].value.set_mutable(False)
        by_name[n].set_apply_callback(lambda *a: None)
    r.set_settings(groups)
    theirs = r.get_mmap().get_packed()
    bad = diff(ours, theirs, 0, len(ours), 'settings image')
    chirp_only = sorted(n for n in by_name if n not in spec['values'] and n not in WITHHELD
                        and by_name[n].value.get_mutable())
    return applied, missing, chirp_only, bad


def main():
    d = sys.argv[1]
    keys = sys.argv[2:] or sorted(k for k in os.listdir(d) if os.path.isdir(os.path.join(d, k)))
    total_bad = 0
    for key in keys:
        kd = os.path.join(d, key)
        spec = json.load(open(os.path.join(kd, 'settings.json')))
        cls = vendor_class(m, spec['class'])
        print(f"== {key} ({cls.VENDOR} {cls.MODEL})")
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
