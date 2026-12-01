"""CHIRP oracle for the UV-5R family's Experimental models (#168).

For each model directory the Rust harness (`baofeng_uv5r::oracle`) wrote:
  1. load base.bin into CHIRP's class for that model, set the matrix memories,
     and diff the channel + name arrays against ours.bin;
  2. load base.bin again, set every value in settings.json through CHIRP's
     own get_settings()/set_settings(), and diff the WHOLE image against
     settings_ours.bin.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir> [model_key ...]

CHIRP_SRC is a checkout of github.com/kk7ds/chirp; the evidence in
docs/radios/baofeng-uv5r-family.md was taken at b63b38d1 (2026-11-29). Python
3.12; CHIRP's uv5r.py needs nothing beyond the standard library here.

Proves the port matches CHIRP, nothing about the radios.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC')
if not CHIRP_SRC:
    sys.exit('set CHIRP_SRC to a CHIRP checkout (github.com/kk7ds/chirp)')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
from chirp import memmap, chirp_common
from chirp.settings import RadioSetting, RadioSettingValueList, RadioSettingValueBoolean, \
    RadioSettingValueInteger, RadioSettingValueString
from chirp.drivers import uv5r

KEYMAP = {  # ours -> CHIRP setting name
    'limits.vhf.lower': 'limits_new.vhf.lower', 'limits.vhf.upper': 'limits_new.vhf.upper',
    'limits.vhf.enable': 'limits_new.vhf.enable', 'limits.uhf.lower': 'limits_new.uhf.lower',
    'limits.uhf.upper': 'limits_new.uhf.upper', 'limits.uhf.enable': 'limits_new.uhf.enable',
}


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
    out = []
    for i in range(lo, hi):
        if a[i] != b[i]:
            out.append(i)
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
        m = chirp_common.Memory()
        m.number = e['number'] + first
        m.freq = e['freq']; m.duplex = e['duplex']; m.offset = e['offset']
        m.tmode = e['tmode']; m.rtone = e['rtone']; m.ctone = e['ctone']
        m.dtcs = e['dtcs']; m.rx_dtcs = e['rx_dtcs']; m.dtcs_polarity = e['dtcs_polarity']
        m.cross_mode = e['cross_mode']; m.mode = e['mode']
        m.power = levels[e['power']]; m.name = e['name']
        r.set_memory(m)
    theirs = r.get_mmap().get_packed()
    bad = diff(ours, theirs, 0x0008, 0x0808, 'memories') + diff(ours, theirs, 0x1008, 0x1808, 'names')
    # And CHIRP reads our bytes back as the memories it was given.
    rr = radio(cls, ours)
    for e in matrix:
        m = rr.get_memory(e['number'] + first)
        if m.freq != e['freq'] or m.name != e['name'].rstrip():
            bad += 1
            print(f"  readback mem {e['number']}: {m.freq} {m.name!r} != {e['freq']} {e['name']!r}")
    return len(matrix), bad


def anchor(d, cls):
    """Our decode of the radio-authored base vs CHIRP's decode of the same bytes."""
    img = open(os.path.join(d, 'anchor.bin'), 'rb').read()
    ours = {x['n']: x for x in json.load(open(os.path.join(d, 'anchor_ours.json')))}
    r = radio(cls, img)
    first = r.get_features().memory_bounds[0]
    theirs = {}
    for n in range(128):
        m = r.get_memory(n + first)
        if not m.empty:
            theirs[n] = m
    bad = 0
    if set(ours) != set(theirs):
        bad += 1
        print("  anchor: different slots", sorted(set(ours) ^ set(theirs)))
    for n in sorted(set(ours) & set(theirs)):
        o, c = ours[n], theirs[n]
        if round(o['freq'] * 1e6) != c.freq or o['name'] != c.name.rstrip() or o['power'] != str(c.power):
            bad += 1
            print(f"  anchor mem {n}: ours {o} chirp {c.freq} {c.name!r} {c.power}")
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
        name = KEYMAP.get(key, key)
        if name not in by_name and name.startswith('limits_new.'):
            # Pre-BFB291 firmware: CHIRP offers the old band-limit block.
            name = 'limits_old.' + name[len('limits_new.'):]
        s = by_name.get(name)
        if s is None:
            missing.append(key)
            continue
        v = s.value
        if isinstance(v, RadioSettingValueBoolean):
            v.set_value(bool(val))
        elif isinstance(v, RadioSettingValueList):
            v.set_value(val)
        elif isinstance(v, RadioSettingValueInteger):
            v.set_value(int(val))
        else:
            v.set_value(str(val))
        applied += 1
    # A value CHIRP could not load (a real image's service squelch byte out of
    # its range) cannot be written back by CHIRP either; leave it untouched,
    # as our encoder does for anything outside the schema.
    for s in by_name.values():
        if s.value.get_value() is None and s.value.get_mutable():
            s.value.set_mutable(False)
    r.set_settings(groups)
    theirs = r.get_mmap().get_packed()
    bad = diff(ours, theirs, 0, len(ours), 'settings image')
    asked = {KEYMAP.get(k, k) for k in spec['values']}
    asked |= {'limits_old.' + n[len('limits_new.'):] for n in asked if n.startswith('limits_new.')}
    chirp_only = sorted(n for n in by_name if n not in asked and by_name[n].value.get_mutable())
    return applied, missing, chirp_only, bad


def main():
    d = sys.argv[1]
    keys = sys.argv[2:] or sorted(k for k in os.listdir(d) if os.path.isdir(os.path.join(d, k)))
    total_bad = 0
    for key in keys:
        kd = os.path.join(d, key)
        cls = getattr(uv5r, json.load(open(os.path.join(kd, 'settings.json')))['class'])
        print(f"== {key} ({cls.VENDOR} {cls.MODEL})")
        n, bad = channels(kd, cls)
        print(f"  memories: {n}, {bad} differing bytes/readbacks")
        an, abad = anchor(kd, cls)
        print(f"  anchor decode: {an} memories, {abad} differing")
        bad += abad
        applied, missing, chirp_only, sbad = settings(kd, cls)
        print(f"  settings: {applied} applied through CHIRP, {sbad} differing bytes")
        if missing:
            print(f"  ours, not offered by CHIRP for this model: {missing}")
        if chirp_only:
            print(f"  CHIRP offers, not in our schema: {chirp_only}")
        total_bad += bad + sbad + len(missing)
    print("RESULT:", "MATCH" if total_bad == 0 else f"{total_bad} problems")
    sys.exit(0 if total_bad == 0 else 1)


if __name__ == '__main__':
    main()
