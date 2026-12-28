#!/usr/bin/env python3
"""The CHIRP half of the UV-25X2 / KT8900 family oracle (#168).

`radios/btech_uv25x2/oracle.rs` writes, per model, a base image, our image of a
channel matrix, our image of a settings pass, and our reading of CHIRP's test
image. This drives CHIRP's `chirp/drivers/btech.py` over the same bases and
reports every byte and every value that differs. Exit status 1 on any.

    CHIRP_SRC=<chirp checkout> python3.12 -I chirp_oracle.py <dir> [model ...]

Settings the makers' programmers add or word differently are checked through
`vendor.py`, and listed.
"""
import json, os, sys

CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import chirp_common, memmap
from chirp.settings import RadioSetting, RadioSettingValueBoolean, RadioSettingValueFloat, \
    RadioSettingValueInteger, RadioSettingValueList
from chirp.drivers import btech as m
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vendor  # noqa: E402


def radio(cls, img):
    r = cls(None)
    r.get_features()  # sets the module's power levels, which get_memory reads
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
    out = [i for i in range(len(a)) if a[i] != b[i]]
    if out:
        print(f"  {label}: {len(out)} bytes differ")
        for i in out[:16]:
            print(f"    0x{i:04X} ours {a[i]:02X} chirp {b[i]:02X}")
    return len(out)


def channels(d, cls):
    base = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = open(os.path.join(d, 'ours.bin'), 'rb').read()
    matrix = json.load(open(os.path.join(d, 'matrix.json')))
    r = radio(cls, base)
    levels = {str(p): p for p in r.get_features().valid_power_levels}
    for e in matrix:
        mm = chirp_common.Memory()
        for k in ('number', 'freq', 'duplex', 'offset', 'tmode', 'rtone', 'ctone', 'dtcs', 'rx_dtcs',
                  'dtcs_polarity', 'cross_mode', 'mode', 'name'):
            setattr(mm, k, e[k])
        mm.power = levels[e['power']]
        r.set_memory(mm)
    bad = diff(ours, r.get_mmap().get_packed(), 'memories')
    rr = radio(cls, ours)
    for e in matrix:
        mm = rr.get_memory(e['number'])
        want = (e['freq'], e['name'].rstrip(), e['mode'], e['power'])
        got = (mm.freq, mm.name.rstrip(), mm.mode, str(mm.power))
        if got != want:
            bad += 1
            print(f"  readback mem {e['number']}: {got} != {want}")
    return len(matrix), bad


def anchor(d, cls):
    ours = {x['n']: x for x in json.load(open(os.path.join(d, 'anchor_ours.json')))}
    r = radio(cls, open(os.path.join(d, 'anchor.bin'), 'rb').read())
    theirs = {n: mm for n in range(200) if not (mm := r.get_memory(n)).empty}
    bad = 0
    if set(ours) != set(theirs):
        bad += 1
        print("  anchor: different slots", sorted(set(ours) ^ set(theirs))[:20])
    for n in sorted(set(ours) & set(theirs)):
        o, c = ours[n], theirs[n]
        sign = {'+': 1, '-': -1}
        shift = ('RX-only' if c.duplex == 'off' else
                 '%+.3f' % ((c.offset - c.freq) / 1e6) if c.duplex == 'split' else
                 '%+.3f' % (sign[c.duplex] * c.offset / 1e6) if c.duplex else '')
        got = (round(o['freq'] * 1e6), o['name'], o['power'], o['mode'], o['shift'])
        want = (c.freq, c.name.rstrip(), str(c.power), c.mode, shift)
        if got != want:
            bad += 1
            print(f"  anchor mem {n}: ours {got} chirp {want}")
    return len(theirs), bad


def shown(model, key, s):
    """CHIRP's value for a setting, in this app's wording."""
    v = s.value
    if isinstance(v, RadioSettingValueBoolean):
        return bool(v.get_value())
    if isinstance(v, RadioSettingValueInteger):
        n = int(v.get_value())
        return n if v.get_max() > 30 else str(n)
    if isinstance(v, RadioSettingValueFloat):
        return '%.1f' % v.get_value() if v.get_value() else ''
    if isinstance(v, RadioSettingValueList):
        return {o: l for l, o in vendor.options(model, key, list(v.get_options()))}[str(v.get_value())]
    return str(v.get_value()).rstrip()


def store(model, key, s, val):
    """Set CHIRP's setting to one of this app's values."""
    v = s.value
    if isinstance(v, RadioSettingValueList):
        val = dict(vendor.options(model, key, list(v.get_options())))[val]
    elif isinstance(v, RadioSettingValueInteger):
        val = int(val)
    elif isinstance(v, RadioSettingValueFloat):
        val = float(val)
    v.set_value(val)


def names(model, r):
    """CHIRP's settings by our key, without the ones we take from the programmers."""
    out = {}
    for s in walk(r.get_settings()):
        n = s.get_name()
        if model not in vendor.REPLACED.get(n, ()):
            out[vendor.key(model, n)] = (n, s)
    return out


def anchor_settings(model, d, cls):
    ours = json.load(open(os.path.join(d, 'anchor_settings_ours.json')))
    img = open(os.path.join(d, 'anchor.bin'), 'rb').read()
    by = names(model, radio(cls, img))
    bad, blank = 0, []
    for key, o in ours.items():
        if key not in by:
            continue
        c = shown(model, by[key][0], by[key][1])
        if vendor.chirp_misreads(key, img[0x2AF7]):
            print(f"  as the maker's programmer shows it: {key} {o!r} (CHIRP {c!r})")
        elif o is None:
            blank.append(f"{key} (CHIRP shows {c!r})")
        elif o != c:
            bad += 1
            print(f"  anchor setting {key}: ours {o!r} chirp {c!r}")
    return len(ours), bad, blank


def vendor_bytes(model):
    """The image bytes only a maker's programmer accounts for: (offset, mask)."""
    out = {}
    for k, _, _, _, at, ln, kind, models in vendor.EXTRA:
        if model in models:
            mask = int(kind.split('mask: 0x')[1][:2], 16) if 'mask' in kind else 0xFF
            for i in range(at, at + ln):
                out[i] = out.get(i, 0) | mask
    for _, _, at in vendor.vfo_tones(model):
        out[at] = out[at + 1] = 0xFF
    return out


def settings(model, d, cls):
    base = open(os.path.join(d, 'base.bin'), 'rb').read()
    ours = bytearray(open(os.path.join(d, 'settings_ours.bin'), 'rb').read())
    values = json.load(open(os.path.join(d, 'settings.json')))['values']
    r = radio(cls, base)
    groups = r.get_settings()
    by = {}
    for s in walk(groups):
        n = s.get_name()
        key = vendor.key(model, n)
        # What we never write, CHIRP must not either: set_settings rewrites every
        # mutable setting, and runs an apply callback whatever the mutability.
        if vendor.withheld(model, n) or model in vendor.REPLACED.get(n, ()):
            s.value.set_mutable(False)
            s.set_apply_callback(lambda *a: None)
        else:
            by[key] = (n, s)
    extra, applied = [], 0
    for key, val in values.items():
        if key in by:
            store(model, by[key][0], by[key][1], val)
            applied += 1
        else:
            extra.append(key)
    known = {e[0] for e in vendor.EXTRA if model in e[7]} | {t[0] for t in vendor.vfo_tones(model)}
    missing = sorted(set(extra) - known)
    r.set_settings(groups)
    theirs = bytearray(r.get_mmap().get_packed())
    changed = 0
    for i, mask in vendor_bytes(model).items():
        changed += (ours[i] ^ base[i]) & mask != 0
        ours[i] = (ours[i] & ~mask) | (theirs[i] & mask)
    bad = diff(ours, theirs, 'settings image')
    return applied, extra, missing, sorted(set(by) - set(values)), bad, changed


def main():
    d = sys.argv[1]
    keys = sys.argv[2:] or sorted(k for k in os.listdir(d) if os.path.isdir(os.path.join(d, k)))
    total = 0
    for key in keys:
        kd = os.path.join(d, key)
        cls = getattr(m, json.load(open(os.path.join(kd, 'settings.json')))['class'])
        n, bad = channels(kd, cls)
        an, abad = anchor(kd, cls)
        sn, sbad, blank = anchor_settings(key, kd, cls)
        applied, extra, missing, chirp_only, setbad, changed = settings(key, kd, cls)
        fail = bad + abad + sbad + setbad + len(missing) + len(chirp_only)
        total += fail
        print(f"{'FAIL' if fail else 'ok  '} {key} ({cls.VENDOR} {cls.MODEL}): {n} memories, {an} read, "
              f"{sn} settings read ({len(blank)} blank), {applied} written; "
              f"{len(extra)} more from the maker's programmer ({changed} bytes)")
        for label, items in (('neither CHIRP nor vendor.py has', missing), ('CHIRP offers, we do not', chirp_only)):
            if items:
                print(f"  {label}: {items}")
        for b in blank:
            print(f"  blank here: {b}")
    print('all match' if not total else f'{total} differences')
    sys.exit(1 if total else 0)


if __name__ == '__main__':
    main()
