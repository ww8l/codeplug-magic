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
from chirp.drivers import uv5r, baofeng_wp970i

MODULES = {'uv5r': uv5r, 'baofeng_wp970i': baofeng_wp970i}

KEYMAP = {  # ours -> CHIRP setting name
    'limits.vhf.lower': 'limits_new.vhf.lower', 'limits.vhf.upper': 'limits_new.vhf.upper',
    'limits.vhf.enable': 'limits_new.vhf.enable', 'limits.uhf.lower': 'limits_new.uhf.lower',
    'limits.uhf.upper': 'limits_new.uhf.upper', 'limits.uhf.enable': 'limits_new.uhf.enable',
}


# The WP970I class's CHIRP image is radio 0x0000-0x2000 followed by the ident;
# ours is the ident, the main block, then the aux block from 0x1EC0 (the same
# bytes uv5r.py keeps). Neither driver maps 0x1800-0x1EC0, so it is filled.
def wp(cls):
    return issubclass(cls, baofeng_wp970i.WP970I)


def to_chirp(cls, img):
    if not wp(cls):
        return bytes(img)
    radio_ = bytearray(b'\xff' * 0x2000)
    radio_[0:0x1800] = img[8:0x1808]
    radio_[0x1EC0:0x2000] = img[0x1808:0x1948]
    return bytes(radio_) + bytes(img[0:8])


def from_chirp(cls, data):
    if not wp(cls):
        return data
    return data[0x2000:0x2008] + data[0:0x1800] + data[0x1EC0:0x2000]


def radio(cls, img):
    r = cls(None)
    r._mmap = memmap.MemoryMapBytes(to_chirp(cls, img))
    r.process_mmap()
    return r


def packed(cls, r):
    return from_chirp(cls, r.get_mmap().get_packed())


def chirp_name(key, by_name):
    """Our key as CHIRP names it: uv5r.py mostly bare, wp970i under `settings.`
    and `vfo.a.`."""
    alt = key.replace('vfoa.', 'vfo.a.').replace('vfob.', 'vfo.b.').replace('txpower_hilo', 'txpower3')
    for n in (KEYMAP.get(key, key), 'settings.' + key, alt):
        if n in by_name:
            return n
    return KEYMAP.get(key, key)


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


# Where we follow Baofeng's WP970I / GT-3WP programmers instead of CHIRP
# (`cps_power`, Tim 2026-12-02): they have two channel levels with LOW stored
# as 1, which CHIRP calls Med, and a 2 shows as HIGH; and VFO power is bit 7 of
# VFO+0x17 (CHIRP's `unused5`), not `txpower3`. The oracle translates those two
# and compares every other byte with CHIRP as before.
OURS_TO_CHIRP = {'High': 'High', 'Low': 'Med'}
CHIRP_TO_OURS = {'High': 'High', 'Med': 'Low', 'Low': 'High'}


def cps_power(d):
    return json.load(open(os.path.join(d, 'settings.json'))).get('cps_power', False)


def channels(d, cls):
    base = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = open(os.path.join(d, 'ours.bin'), 'rb').read()
    matrix = json.load(open(os.path.join(d, 'matrix.json')))
    r = radio(cls, base)
    rf = r.get_features()
    levels = {str(p): p for p in rf.valid_power_levels}
    if cps_power(d):
        levels = {o: levels[c] for o, c in OURS_TO_CHIRP.items()}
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
    theirs = packed(cls, r)
    bad = diff(ours, theirs, 0x0008, 0x0808, 'memories') + diff(ours, theirs, 0x1008, 0x1808, 'names')
    # And CHIRP reads our bytes back as the memories it was given.
    rr = radio(cls, ours)
    for e in matrix:
        m = rr.get_memory(e['number'] + first)
        want = e['name'][:getattr(cls, 'LENGTH_NAME', 7)].rstrip()
        if m.freq != e['freq'] or m.name != want:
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
    undecodable = []
    for n in range(128):
        try:
            m = r.get_memory(n + first)
        except Exception as e:  # CHIRP's own error path can fail (bad power level)
            undecodable.append(n)
            continue
        if not m.empty:
            if cps_power(d):
                m.power = CHIRP_TO_OURS[str(m.power)]
            theirs[n] = m
    if undecodable:
        print(f"  anchor: CHIRP could not decode slots {undecodable} under this class; skipped")
        for n in undecodable:
            ours.pop(n, None)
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
        name = chirp_name(key, by_name)
        if name not in by_name and name.startswith('limits_new.'):
            # Pre-BFB291 firmware: CHIRP offers the old band-limit block.
            name = 'limits_old.' + name[len('limits_new.'):]
        s = by_name.get(name)
        if cps_power(d) and key in ('vfoa.txpower', 'vfob.txpower'):
            continue  # bit 7, set below; CHIRP has no such setting here
        if s is None:
            missing.append(key)
            continue
        v = s.value
        if isinstance(v, RadioSettingValueBoolean):
            v.set_value(bool(val))
        elif isinstance(v, RadioSettingValueList) and isinstance(val, int):
            v.set_index(val)  # ours an integer, CHIRP's an Off/1-9 list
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
    # Under cps_power we do not offer CHIRP's `txpower3` (bits 0-1), so we
    # leave those bits as read; CHIRP would rewrite a 3 it cannot show as 2.
    if cps_power(d):
        for n in ('vfo.a.txpower3', 'vfo.b.txpower3'):
            if n in by_name:
                by_name[n].value.set_mutable(False)
    r.set_settings(groups)
    if wp(cls):
        # The one place we leave CHIRP on purpose: baofeng_wp970i's apply_freq
        # writes a VFO's digits and leaves its band bit as read. The radio-
        # authored images (BF-A58S, 5RX, UV-S9X3, UV-9G: VFO B on UHF, band 1)
        # and the vendor WP970I / GT-3WP CPS set it with the band, as uv5r.py
        # does; so do we, and so does this oracle.
        for vfo in (r._memobj.vfo.a, r._memobj.vfo.b):
            vfo.band = int(''.join(str(int(x)) for x in vfo.freq)) >= 40000000
    if cps_power(d):
        for side, vfo in (('a', r._memobj.vfo.a), ('b', r._memobj.vfo.b)):
            want = spec['values'].get('vfo%s.txpower' % side)
            if want is not None:
                vfo.unused5 = want == 'Low'
            applied += want is not None
    theirs = packed(cls, r)
    bad = diff(ours, theirs, 0, len(ours), 'settings image')
    asked = {chirp_name(k, by_name) for k in spec['values']}
    asked |= {'limits_old.' + n[len('limits_new.'):] for n in asked if n.startswith('limits_new.')}
    chirp_only = sorted(n for n in by_name if n not in asked and by_name[n].value.get_mutable())
    return applied, missing, chirp_only, bad


def main():
    d = sys.argv[1]
    keys = sys.argv[2:] or sorted(k for k in os.listdir(d) if os.path.isdir(os.path.join(d, k)))
    total_bad = 0
    for key in keys:
        kd = os.path.join(d, key)
        spec = json.load(open(os.path.join(kd, 'settings.json')))
        cls = getattr(MODULES[spec.get('module', 'uv5r')], spec['class'])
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
