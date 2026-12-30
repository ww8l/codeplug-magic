"""CHIRP oracle for the RT-470 family's Experimental models (#168).

For each model folder the Rust harness (`radtel_rt470::oracle`) wrote, CHIRP's
own class decodes the same radio image, sets the same memories and sets the same
settings, and the WHOLE image is compared. Settings where the makers' programmers
overrule CHIRP (`vendor.py`) are set in CHIRP under CHIRP's own label for the
same stored value; the ones CHIRP does not have are checked to be the only
other bytes that moved. Names are padded 0x00 as the makers' programmers do,
where CHIRP pads with spaces.

    CHIRP_SRC=<checkout> python3.12 -I chirp_oracle.py <oracle-dir>

Evidence in docs/radios/radtel-rt470-family.md was taken at CHIRP 6b872c1.
Proves the port matches CHIRP, nothing about the radios.
"""
import json, os, sys, warnings
warnings.simplefilter('ignore')
from multiprocessing import Pool
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.settings import RadioSetting, RadioSettingValueList, RadioSettingValueBoolean, \
    RadioSettingValueInteger
from chirp.drivers import mml_jc8810 as m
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


def air(hz, mode):
    """Only the RT-470X's CHIRP class says AM; every model receives it there."""
    return 'AM' if 108e6 <= hz < 136e6 else mode


def padded(b, texts):
    """CHIRP's spaces after a name as the 0x00 the makers' programmers write."""
    b = bytearray(b)
    for at, n in texts:
        t = bytes(b[at:at + n]).rstrip(b' ')
        b[at:at + n] = t.ljust(n, b'\0')
    return bytes(b)


def diff(a, b, skip=()):
    return [f'0x{i:04X} ours {x:02X} chirp {y:02X}' for i, (x, y) in enumerate(zip(a, b))
            if x != y and i not in skip]


def strip(group, names):
    for el in list(group):
        if isinstance(el, RadioSetting):
            if el.get_name() in names:
                del group._elements[el.get_name()]
                group._element_order.remove(el.get_name())
        else:
            strip(el, names)


def set_all(key, cls, base, settings):
    """CHIRP's image with every one of our settings it has, set. With it: the bytes
    only the makers' programs know, CHIRP's settings, how many were set, the ones
    CHIRP does not have, and any that nobody has."""
    r = radio(cls, base)
    groups, by, applied, unknown, by_hand = r.get_settings(), {}, 0, [], []
    for s in walk(groups):
        by.setdefault(s.get_name(), []).append(s)
    extra = {e[0]: range(e[4], e[4] + e[5]) for e in vendor.extras([]) if key in e[7]}
    known = {i for at in extra.values() for i in at}
    for k, want in settings.items():
        name = 'rxendtail' if k == 'tailphase' else k
        if name not in by:
            if k not in extra:
                unknown.append(k)
            continue
        if vendor.beyond(key, k, want):
            by_hand.append(vendor.beyond(key, k, want))
            continue
        for s in by[name]:
            v = s.value
            if isinstance(v, RadioSettingValueBoolean):
                v.set_value(bool(want))
            elif isinstance(v, RadioSettingValueInteger):
                v.set_value(int(want))
            elif isinstance(v, RadioSettingValueList):
                pairs = {str(l): c for l, c in vendor.options(key, name, list(v.get_options()))}
                v.set_value(pairs[want])
            else:
                v.set_value(str(want))
        applied += 1
    withheld = set(vendor.withheld(key))
    for g in groups:  # CHIRP would store what is withheld back again, changed
        strip(g, withheld)
    r.set_settings(groups)
    texts = [(0xB0C0 + 16 * i, 10) for i in range(30)]
    if key in vendor.A36S + vendor.A37S:
        texts = [(0xB0C0 + 16 * i, 10) for i in range(10)] + [(0xB200 + 16 * i, 10) for i in range(30)]
    theirs = padded(r.get_mmap().get_packed(), [t for t in texts if t[0] not in known])
    theirs = bytearray(theirs)
    for at, x in by_hand:
        theirs[at] = x
    theirs = bytes(theirs)
    return theirs, known, by, applied, extra, unknown


def check(d):
    log, bad = [], 0
    read = lambda n: open(os.path.join(d, n), 'rb').read()
    spec = json.loads(read('spec.json'))
    key, cls = spec['key'], getattr(m, spec['class'])
    base = read('base.bin')

    # 1. The radio's own memories.
    r = radio(cls, base)
    first, last = r.get_features().memory_bounds
    names = ['High', 'Middle', 'Low'] if len(cls.POWER_LEVELS) == 3 else ['High', 'Low']
    theirs = {}
    for n in range(first, last + 1):
        mm = r.get_memory(n)
        if not mm.empty:
            theirs[n - first] = (mm.freq, mm.name, mm.power and names[cls.POWER_LEVELS.index(mm.power)],
                                 air(mm.freq, mm.mode))
    ours = {a['n']: (a['hz'], a['name'], a['power'], a['mode']) for a in spec['anchor']}
    for n, t in theirs.items():
        if t[2] is None and n in ours:  # a level CHIRP does not know has no name there
            ours[n] = ours[n][:2] + (None,) + ours[n][3:]
        # Chinese names: blanks here, Latin-1 in CHIRP.
        theirs[n] = (t[0], ''.join(c if c.isascii() else ' ' for c in t[1]).rstrip()) + t[2:]
    if last - first + 1 != spec['channels'] or ours != theirs:
        bad += 1; log.append('  decode differs: ' + str([(n, ours.get(n), theirs.get(n)) for n in
                                                          sorted(set(ours) | set(theirs)) if ours.get(n) != theirs.get(n)]))
    log.append(f'  decode: {len(theirs)} memories in {last}')

    # 2. The channel matrix, every other memory deleted.
    for n in range(first, last + 1):
        mm = chirp_common.Memory(); mm.number = n; mm.empty = True
        r.set_memory(mm)
    middle = []
    for e in spec['matrix']:
        mm = chirp_common.Memory()
        for k, v in e.items():
            if k == 'power' and key in vendor.W8:
                middle += [e['number'] - first] * (v == 1)
                v //= 2
            setattr(mm, k, cls.POWER_LEVELS[v] if k == 'power' else v)
        r.set_memory(mm)
    made = bytearray(r.get_mmap().get_packed())
    for n in middle:
        made[n * 32 + 14] |= 2
    out = diff(read('ours.bin'), made)
    bad += len(out); log += ['  memories: ' + x for x in out[:12]]
    log.append(f"  memories: {len(spec['matrix'])} set, {len(out)} bytes differ")

    # 3. Every setting.
    theirs, known, by, applied, extra, unknown = set_all(key, cls, base, spec['settings'])
    bad += len(unknown); log += [f'  {k}: ours, not offered by CHIRP' for k in unknown]
    withheld = set(vendor.withheld(key))
    out = diff(read('settings_ours.bin'), theirs, known)
    bad += len(out); log += ['  settings: ' + x for x in out[:12]]
    only = sorted(set(by) - set(spec['settings']) - withheld - ({'rxendtail'} if 'tailphase' in spec['settings'] else set()))
    bad += len(only)
    log.append(f'  settings: {applied} set through CHIRP, {len(out)} bytes differ; '
               f'{len(extra)} from the programs only; withheld {len(withheld)}')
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
