"""CHIRP oracle for the BTECH UV-5X3 and MTC UV-5R-3 Experimental models (#168).

For each model directory the Rust harness (`btech_uv5x3::oracle`) wrote:
  1. load base.bin into CHIRP's class for that model, set the matrix memories,
     and diff the memory and name arrays against ours.bin; then read our bytes
     back through CHIRP;
  2. decode the radio-authored anchor.bin through CHIRP, memories and
     settings, and compare both with our decode of the same bytes;
  3. load base.bin again, set every value in settings.json through CHIRP's
     own get_settings()/set_settings(), and diff the WHOLE image against
     settings_ours.bin.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir> [model_key ...]

Evidence in docs/radios/btech-uv5x3.md was taken at CHIRP b63b38d1.
Proves the port matches CHIRP, nothing about the radios.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.settings import (RadioSetting, RadioSettingValueList, RadioSettingValueBoolean,
                            RadioSettingValueInteger, RadioSettingValueFloat)
from chirp.drivers import uv5x3 as m

MEMORIES = (0x0000, 0x0800)
NAMES = (0x1000, 0x1800)
# Settings we deliberately do not emit (gen_settings.py's WITHHELD): CHIRP
# offering one is expected, not a gap.
WITHHELD_PREFIXES = ('squelch.', 'firmware_msg.', 'sixpoweron_msg.', 'subvfo')

# Where our decode departs from CHIRP's on purpose (docs/radios/btech-uv5x3.md):
# a stored value CHIRP replaces with a default reads as blank here.
def withheld(name):
    return name.startswith(WITHHELD_PREFIXES)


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
        print(f"  {label}: {len(out)} bytes differ, first at 0x{out[0]:04X}")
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
    for e in matrix:
        mm = chirp_common.Memory()
        mm.number = e['number']
        mm.freq = e['freq']; mm.duplex = e['duplex']; mm.offset = e['offset']
        mm.tmode = e['tmode']; mm.rtone = e['rtone']; mm.ctone = e['ctone']
        mm.dtcs = e['dtcs']; mm.rx_dtcs = e['rx_dtcs']; mm.dtcs_polarity = e['dtcs_polarity']
        mm.cross_mode = e['cross_mode']; mm.mode = e['mode']
        mm.power = levels[e['power']]; mm.name = e['name']
        r.set_memory(mm)
    theirs = r.get_mmap().get_packed()
    bad = diff(ours, theirs, *MEMORIES, 'memories') + diff(ours, theirs, *NAMES, 'names')
    bad += diff(ours, theirs, 0, len(ours), 'whole image') if bad == 0 else 0
    rr = radio(cls, ours)
    for e in matrix:
        mm = rr.get_memory(e['number'])
        want = (e['freq'], e['name'][:7].rstrip(), e['mode'], e['power'])
        got = (mm.freq, mm.name.rstrip(), mm.mode, str(mm.power))
        if got != want:
            bad += 1
            print(f"  readback mem {e['number']}: {got} != {want}")
    return len(matrix), bad


def anchor(d, cls):
    img = open(os.path.join(d, 'anchor.bin'), 'rb').read()
    ours = {x['n']: x for x in json.load(open(os.path.join(d, 'anchor_ours.json')))}
    r = radio(cls, img)
    theirs = {}
    for n in range(128):
        mm = r.get_memory(n)
        if not mm.empty:
            theirs[n] = mm
    bad = 0
    if set(ours) != set(theirs):
        bad += 1
        print("  anchor: different slots", sorted(set(ours) ^ set(theirs))[:20])
    for n in sorted(set(ours) & set(theirs)):
        o, c = ours[n], theirs[n]
        tx = None if c.duplex == 'off' else (
            c.offset if c.duplex == 'split' else
            c.freq + c.offset if c.duplex == '+' else
            c.freq - c.offset if c.duplex == '-' else c.freq)
        otx = None if o['tx'] is None else round(o['tx'] * 1e6)
        if (round(o['freq'] * 1e6) != c.freq or o['name'] != c.name.rstrip()
                or o['power'] != str(c.power) or o['mode'] != c.mode or otx != tx):
            bad += 1
            print(f"  anchor mem {n}: ours {o} chirp {c.freq} {tx} {c.name!r} {c.power} {c.mode}")
    return len(theirs), bad


def anchor_settings(d, cls):
    """Our decode of the radio image against what CHIRP's get_settings shows.
    A value we read as blank where CHIRP shows a default is reported, not
    counted: that is a documented departure, and the report lists each."""
    img = open(os.path.join(d, 'anchor.bin'), 'rb').read()
    ours = json.load(open(os.path.join(d, 'anchor_settings_ours.json')))
    r = radio(cls, img)
    by_name = {s.get_name(): s for s in walk(r.get_settings())}
    bad, blank = 0, []
    for key, o in ours.items():
        v = by_name[key].value
        if isinstance(v, RadioSettingValueBoolean):
            c = bool(v.get_value())
        elif isinstance(v, RadioSettingValueInteger):
            c = int(v.get_value())
        elif isinstance(v, RadioSettingValueFloat):
            c = "%.1f" % v.get_value()
        else:
            c = str(v.get_value())
            if not isinstance(v, RadioSettingValueList):
                c = c.rstrip()
        if o is None:
            blank.append(f"{key} (CHIRP shows {c!r})")
        elif o != c:
            bad += 1
            print(f"  anchor setting {key}: ours {o!r} chirp {c!r}")
    return len(ours), bad, blank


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
        elif isinstance(v, RadioSettingValueInteger):
            v.set_value(int(val))
        elif isinstance(v, RadioSettingValueFloat):
            v.set_value(float(val))
        elif isinstance(v, RadioSettingValueList):
            v.set_value(val)
        else:
            v.set_value(str(val))
        applied += 1
    # A withheld setting is one we never write; CHIRP must not write it either
    # (set_settings rewrites every mutable setting, and runs an apply callback
    # whatever the mutability), so both go.
    for n in by_name:
        if withheld(n):
            by_name[n].value.set_mutable(False)
            by_name[n].set_apply_callback(lambda *a: None)
    r.set_settings(groups)
    theirs = r.get_mmap().get_packed()
    bad = diff(ours, theirs, 0, len(ours), 'settings image')
    chirp_only = sorted(n for n in by_name if n not in spec['values'] and not withheld(n)
                        and by_name[n].value.get_mutable())
    return applied, missing, chirp_only, bad


def main():
    d = sys.argv[1]
    keys = sys.argv[2:] or sorted(k for k in os.listdir(d) if os.path.isdir(os.path.join(d, k)))
    total_bad = 0
    for key in keys:
        kd = os.path.join(d, key)
        spec = json.load(open(os.path.join(kd, 'settings.json')))
        cls = getattr(m, spec['class'])
        print(f"== {key} ({cls.VENDOR} {cls.MODEL})")
        n, bad = channels(kd, cls)
        print(f"  memories: {n}, {bad} differing bytes/readbacks")
        an, abad = anchor(kd, cls)
        print(f"  anchor decode: {an} memories, {abad} differing")
        sn, sbad_a, blank = anchor_settings(kd, cls)
        print(f"  anchor settings: {sn} decoded, {sbad_a} differing from CHIRP")
        for b in blank:
            print(f"    blank here, by design: {b}")
        applied, missing, chirp_only, sbad = settings(kd, cls)
        print(f"  settings: {applied} applied through CHIRP, {sbad} differing bytes")
        if missing:
            print(f"  ours, not offered by CHIRP for this model: {missing}")
        if chirp_only:
            print(f"  CHIRP offers, not in our schema: {chirp_only}")
        total_bad += bad + abad + sbad_a + sbad + len(missing) + len(chirp_only)
    print("RESULT:", "MATCH" if total_bad == 0 else f"{total_bad} problems")
    sys.exit(0 if total_bad == 0 else 1)


if __name__ == '__main__':
    main()
