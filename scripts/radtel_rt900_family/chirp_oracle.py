"""CHIRP oracle for the RT-900 family's Experimental models (#168).

For each model folder the Rust harness (`radtel_rt900::oracle`) wrote, CHIRP's
own class decodes the same radio image, sets the same memories and sets the same
settings, and the WHOLE image is compared. Settings where Radtel's programmers
overrule CHIRP (`vendor.py`) are set in CHIRP under CHIRP's own label for the
same stored value; the ones CHIRP does not have are checked to be the only
other bytes that moved.

    CHIRP_SRC=<checkout> python3.12 -I chirp_oracle.py <oracle-dir>

Evidence in docs/radios/radtel-rt900-family.md was taken at CHIRP b63b38d1.
Proves the port matches CHIRP, nothing about the radios.
"""
import json, os, sys
from multiprocessing import Pool
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.settings import RadioSetting, RadioSettingValueList, RadioSettingValueBoolean, \
    RadioSettingValueInteger
from chirp.drivers import radtel_rt900 as m
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import vendor  # noqa: E402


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


def diff(a, b, skip=()):
    return [f'0x{i:04X} ours {x:02X} chirp {y:02X}' for i, (x, y) in enumerate(zip(a, b))
            if x != y and i not in skip]


def check(d):
    log, bad = [], 0
    read = lambda n: open(os.path.join(d, n), 'rb').read()
    spec = json.loads(read('spec.json'))
    key, cls = spec['key'], getattr(m, spec['class'])
    base = read('base.bin')

    # 1. The radio's own memories.
    r = radio(cls, base)
    first, last = r.get_features().memory_bounds
    names = ['High', 'Middle', 'Low']
    theirs = {}
    for n in range(first, last + 1):
        mm = r.get_memory(n)
        if not mm.empty:
            theirs[n - first] = (mm.freq, mm.name, names[cls.POWER_LEVELS.index(mm.power)],
                                 mm.mode.replace('NAM', 'AM'))
    ours = {a['n']: (a['hz'], a['name'], a['power'], a['mode']) for a in spec['anchor']}
    if last - first + 1 != spec['channels'] or ours != theirs:
        bad += 1; log.append(f'  anchor differs: {ours} / {theirs}')
    log.append(f'  decode: {len(theirs)} memories in {last}')

    # 2. The channel matrix, every other memory deleted.
    for n in range(first, last + 1):
        mm = chirp_common.Memory(); mm.number = n; mm.empty = True
        r.set_memory(mm)
    for e in spec['matrix']:
        mm = chirp_common.Memory()
        for k, v in e.items():
            setattr(mm, k, cls.POWER_LEVELS[v] if k == 'power' else v)
        r.set_memory(mm)
    out = diff(read('ours.bin'), r.get_mmap().get_packed())
    bad += len(out); log += ['  memories: ' + x for x in out[:12]]
    log.append(f"  memories: {len(spec['matrix'])} set, {len(out)} bytes differ")

    # 3. Every setting.
    r = radio(cls, base)
    groups = r.get_settings()
    by = {}
    for s in walk(groups):
        by.setdefault(s.get_name(), []).append(s)
    extra = {k: range(at, at + ln) for k, _, _, _, at, ln, _, models in vendor.EXTRA if key in models}
    # CHIRP never stores VFO A's voice privacy; Radtel's programmers do.
    known = {0x8011}
    for k in extra:
        known |= set(extra[k])
    applied = 0
    for k, want in spec['settings'].items():
        if k in extra or k == 'vfo.a.voicepri':
            continue
        if k not in by:
            bad += 1; log.append(f'  {k}: ours, not offered by CHIRP'); continue
        for s in by[k]:
            v = s.value
            if isinstance(v, RadioSettingValueBoolean):
                v.set_value(bool(want))
            elif isinstance(v, RadioSettingValueInteger):
                v.set_value(int(want))
            elif isinstance(v, RadioSettingValueList):
                pairs = {str(l): c for l, c in vendor.options(key, k, list(v.get_options()))}
                v.set_value(pairs[want])
            else:
                v.set_value(str(want))
        applied += 1
    r.set_settings(groups)
    theirs, mine = r.get_mmap().get_packed(), read('settings_ours.bin')
    out = diff(mine, theirs, known)
    if (mine[0x8011] ^ theirs[0x8011]) & ~0x30:
        out.append('0x8011: more than voice privacy differs')
    bad += len(out); log += ['  settings: ' + x for x in out[:12]]
    only = sorted(set(by) - set(spec['settings']) - set(vendor.withheld(key)))
    bad += len(only)
    log.append(f'  settings: {applied} set through CHIRP, {len(out)} bytes differ; '
               f'{len(extra)} from Radtel only; withheld {sorted(vendor.withheld(key))}')
    if only:
        log.append(f'  CHIRP offers, not in our form: {only}')
    return key, bad, log


if __name__ == '__main__':
    root = sys.argv[1]
    dirs = sorted(os.path.join(root, k) for k in os.listdir(root) if os.path.isdir(os.path.join(root, k)))
    with Pool(4) as pool:
        results = pool.map(check, dirs)
    for key, bad, log in results:
        print(f'== {key}: {"MATCH" if not bad else f"{bad} problems"}')
        print('\n'.join(log))
    total = sum(b for _, b, _ in results)
    print('RESULT:', 'MATCH' if not total else f'{total} problems')
    sys.exit(bool(total))
