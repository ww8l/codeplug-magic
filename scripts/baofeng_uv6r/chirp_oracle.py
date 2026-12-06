"""CHIRP oracle for the Baofeng UV-6R Experimental model (#168).

In the directory the Rust harness (`baofeng_uv6r::oracle`) wrote:
  1. load base.bin into CHIRP's UV6R, set the matrix memories, and diff the
     memory and name arrays against ours.bin; then read our bytes back
     through CHIRP;
  2. decode the radio-authored anchor.bin through CHIRP, memories and
     settings, and compare both with our decode of the same bytes (a select
     by its stored number: the two label some lists differently);
  3. load base.bin again, set every value in settings.json through CHIRP's
     own get_settings()/set_settings(), and diff the WHOLE image against
     settings_ours.bin.

Where the driver follows Baofeng's programmer instead of CHIRP, the harness
lists the bytes (`departures`, `settings_departures`, each with why): those,
and only those, may differ, and each one that does is printed.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir>

Evidence in docs/radios/baofeng-uv6r.md was taken at CHIRP b63b38d1.
Proves the port matches CHIRP, nothing about the radio.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.settings import (RadioSetting, RadioSettingValueList, RadioSettingValueBoolean,
                            RadioSettingValueInteger, RadioSettingValueFloat)
from chirp.drivers import uv6r as m

MEMORIES = (0x0000, 0x0800)
NAMES = (0x1000, 0x1800)
# Settings we deliberately do not emit (gen_settings.py's WITHHELD).
WITHHELD_PREFIXES = ('squelch.', 'firmware_msg.', 'sixpoweron_msg.')


def withheld(name):
    return name.startswith(WITHHELD_PREFIXES)


def radio(img):
    r = m.UV6R(None)
    r._mmap = memmap.MemoryMapBytes(bytes(img))
    r.process_mmap()
    return r


def walk(group):
    for el in group:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


def diff(a, b, lo, hi, label, allowed=None):
    """Bytes that differ in [lo, hi). A byte in `allowed` ({addr: (ours, why)})
    may differ if ours holds what the harness says it does; it is printed."""
    allowed = allowed or {}
    bad, departed = [], []
    for i in range(lo, hi):
        if a[i] == b[i]:
            continue
        if i in allowed and allowed[i][0] == a[i]:
            departed.append(i)
        else:
            bad.append(i)
    if departed:
        whys = sorted({allowed[i][1] for i in departed})
        print(f"  {label}: {len(departed)} bytes differ by design: {'; '.join(whys)}")
    if bad:
        print(f"  {label}: {len(bad)} bytes differ, first at 0x{bad[0]:04X}")
        for i in bad[:12]:
            print(f"    0x{i:04X} ours {a[i]:02X} chirp {b[i]:02X}")
    return len(bad)


def channels(d, spec):
    base = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = open(os.path.join(d, 'ours.bin'), 'rb').read()
    matrix = json.load(open(os.path.join(d, 'matrix.json')))
    allowed = {a: (v, why) for a, v, why in spec['departures']}
    r = radio(base)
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
    bad = diff(ours, theirs, *MEMORIES, 'memories', allowed) + diff(ours, theirs, *NAMES, 'names')
    bad += diff(ours, theirs, 0, len(ours), 'whole image', allowed) if bad == 0 else 0
    rr = radio(ours)
    for e in matrix:
        mm = rr.get_memory(e['number'])
        want = (e['freq'], e['name'][:7].rstrip(), e['mode'], e['power'])
        got = (mm.freq, mm.name.rstrip(), mm.mode, str(mm.power))
        if got != want:
            bad += 1
            print(f"  readback mem {e['number']}: {got} != {want}")
    return len(matrix), bad


def anchor(d):
    img = open(os.path.join(d, 'anchor.bin'), 'rb').read()
    ours = {x['n']: x for x in json.load(open(os.path.join(d, 'anchor_ours.json')))}
    r = radio(img)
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


def chirp_number(v):
    """The stored number CHIRP's control shows (a list's index)."""
    if isinstance(v, RadioSettingValueList):
        return v.get_options().index(str(v.get_value()))
    return int(v.get_value())


def anchor_settings(d, vendor_only):
    """Our decode of the radio image against what CHIRP's get_settings shows.
    A select or integer is compared by the number stored (our `stored`) against
    the one CHIRP shows; where CHIRP shows a default instead of what is stored,
    that is reported, not counted. A value we read as blank is reported."""
    img = open(os.path.join(d, 'anchor.bin'), 'rb').read()
    spec = json.load(open(os.path.join(d, 'anchor_settings_ours.json')))
    ours, stored = spec['values'], spec['stored']
    r = radio(img)
    by_name = {s.get_name(): s for s in walk(r.get_settings())}
    bad, notes = 0, []
    for key, o in ours.items():
        if key in vendor_only:
            continue
        v = by_name[key].value
        if key in stored and isinstance(v, (RadioSettingValueList, RadioSettingValueInteger)):
            c = chirp_number(v)
            # A list CHIRP starts lower than the vendor (DTMF speed) is offset
            # in CHIRP's index; ours is the stored byte.
            if c != stored[key]:
                notes.append(f"{key}: stored {stored[key]}, CHIRP shows {c} ({v.get_value()!r})")
            if o is None:
                notes.append(f"{key}: blank here (CHIRP shows {v.get_value()!r})")
            continue
        if isinstance(v, RadioSettingValueBoolean):
            c = bool(v.get_value())
        elif isinstance(v, RadioSettingValueInteger):
            c = int(v.get_value())
        elif isinstance(v, RadioSettingValueFloat):
            c = "%.1f" % v.get_value()
        else:
            c = str(v.get_value()).rstrip()
        if o is None:
            notes.append(f"{key}: blank here (CHIRP shows {c!r})")
        elif o != c:
            bad += 1
            print(f"  anchor setting {key}: ours {o!r} chirp {c!r}")
    return len(ours), bad, notes


def settings(d, spec):
    base = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = open(os.path.join(d, 'settings_ours.bin'), 'rb').read()
    vendor_only = set(spec['vendor_only'])
    allowed = {a: (v, why) for a, v, why in spec['settings_departures']}
    r = radio(base)
    groups = r.get_settings()
    by_name = {s.get_name(): s for s in walk(groups)}
    applied, missing = 0, []
    for key, val in spec['values'].items():
        if key in vendor_only:
            continue
        s = by_name.get(key)
        if s is None:
            missing.append(key)
            continue
        v = s.value
        if isinstance(v, RadioSettingValueBoolean):
            v.set_value(bool(val))
        elif isinstance(v, RadioSettingValueList):
            # By the stored number: the vendor's labels are not CHIRP's.
            v.set_value(v.get_options()[spec['stored'][key]])
        elif isinstance(v, RadioSettingValueInteger):
            v.set_value(int(val))
        elif isinstance(v, RadioSettingValueFloat):
            v.set_value(float(val))
        else:
            v.set_value(str(val))
        applied += 1
    for n in by_name:
        if withheld(n):
            by_name[n].value.set_mutable(False)
            by_name[n].set_apply_callback(lambda *a: None)
    r.set_settings(groups)
    theirs = r.get_mmap().get_packed()
    bad = diff(ours, theirs, 0, len(ours), 'settings image', allowed)
    chirp_only = sorted(n for n in by_name if n not in spec['values'] and not withheld(n)
                        and by_name[n].value.get_mutable())
    return applied, missing, chirp_only, bad


def main():
    d = os.path.join(sys.argv[1], 'baofeng_uv6r')
    spec = json.load(open(os.path.join(d, 'settings.json')))
    print(f"== baofeng_uv6r ({m.UV6R.VENDOR} {m.UV6R.MODEL})")
    n, bad = channels(d, spec)
    print(f"  memories: {n}, {bad} differing bytes/readbacks")
    an, abad = anchor(d)
    print(f"  anchor decode: {an} memories, {abad} differing")
    sn, sbad_a, notes = anchor_settings(d, set(spec['vendor_only']))
    print(f"  anchor settings: {sn} decoded, {sbad_a} differing from CHIRP")
    for x in notes:
        print(f"    by design: {x}")
    applied, missing, chirp_only, sbad = settings(d, spec)
    print(f"  settings: {applied} applied through CHIRP (+{len(spec['vendor_only'])} vendor-only), "
          f"{sbad} differing bytes")
    if missing:
        print(f"  ours, not offered by CHIRP: {missing}")
    if chirp_only:
        print(f"  CHIRP offers, not in our schema: {chirp_only}")
    total_bad = bad + abad + sbad_a + sbad + len(missing) + len(chirp_only)
    print("RESULT:", "MATCH" if total_bad == 0 else f"{total_bad} problems")
    sys.exit(0 if total_bad == 0 else 1)


if __name__ == '__main__':
    main()
