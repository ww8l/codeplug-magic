#!/usr/bin/env python3
"""Whole radios for the RT-470 family (#168), in two halves around `oracle.rs`'s
`encode_files`:

    CHIRP_SRC=<checkout> python3.12 -I real_images.py make <dir> <images dir>...
    RT470_FILES=<dir> cargo test --lib radtel_rt470::oracle::encode_files -- --ignored --nocapture
    CHIRP_SRC=<checkout> python3.12 -I real_images.py check <dir>

`make` takes every image of these models it finds (CHIRP's test images, dumps
owners attached to CHIRP's issues), and adds three random codeplugs of every
memory and setting for each model. `check` wants each real memory re-encoded to its own 32 bytes,
but for the flags this app does not carry; the random codeplugs equal to
CHIRP's; and every image's settings read as CHIRP reads them and written back
without a change.
"""
import base64, json, os, random, sys, warnings

warnings.simplefilter('ignore')
sys.argv, args = [sys.argv[0]], sys.argv[1:]
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import chirp_oracle as co  # noqa: E402
import vendor  # noqa: E402
from gen_settings import MODELS  # noqa: E402
from chirp import chirp_common  # noqa: E402
from chirp.settings import RadioSettingValueBoolean, RadioSettingValueList  # noqa: E402

CLASS = {k: getattr(co.m, c) for k, c, _ in MODELS}
IMAGE = {k: i for k, _, i in MODELS}
NAMED = {c.MODEL: k for k, c in CLASS.items()}
LEN = {k: 0xB300 if k in vendor.RT470S else 0xB740 if k in vendor.RT630S else 0xB440 for k in CLASS}


def level(p, levels):
    """CHIRP's power as this app names it; the lists run from high to low."""
    return p and (['High', 'Medium', 'Low'] if len(levels) == 3 else ['High', 'Low'])[levels.index(p)]


def channel(m, levels):
    """A CHIRP memory in this app's terms (models::Channel)."""
    c = {'rx_freq': m.freq / 1e6, 'mode': m.mode, 'power': level(m.power, levels), 'dcs_polarity': m.dtcs_polarity,
         'cross_mode': m.cross_mode, 'duplex': None}
    if m.duplex in ('+', '-'):
        c.update(duplex=m.duplex, offset=m.offset / 1e6)
    elif m.duplex == 'split':
        c.update(duplex='split', tx_freq=m.offset / 1e6)
    code = '%03d'
    c['tone_mode'] = m.tmode or None
    if m.tmode == 'Tone':
        c['ctcss_uplink'] = m.rtone
    elif m.tmode == 'TSQL':
        c['ctcss_downlink'] = m.ctone
    elif m.tmode == 'DTCS':
        c['dcs_code'] = code % m.dtcs
    elif m.tmode == 'Cross':
        tx, rx = m.cross_mode.split('->')
        if tx == 'Tone': c['ctcss_uplink'] = m.rtone
        if tx == 'DTCS': c['dcs_code'] = code % m.dtcs
        if rx == 'Tone': c['ctcss_downlink'] = m.ctone
        if rx == 'DTCS': c['dcs_rx_code'] = code % m.rx_dtcs
    return c


def write(d, name, key, base, mems, **more):
    at = os.path.join(d, name)
    os.makedirs(at, exist_ok=True)
    open(os.path.join(at, 'base.bin'), 'wb').write(base)
    json.dump({'key': key, 'memories': mems, **more}, open(os.path.join(at, 'in.json'), 'w'))


def load(f):
    """(image body, driver key) of a CHIRP image, or None for a stranger's."""
    b = open(f, 'rb').read()
    i = b.find(b'\x00\xffchirp')
    try:
        meta = json.loads(base64.b64decode(b[b.index(b'eyJ', i):])) if i > 0 else {}
    except ValueError:
        meta = {}
    key = NAMED.get(meta.get('model'))
    return (b[:LEN[key]], key) if key and i >= LEN[key] else None


def random_settings(key, rnd):
    """A value for every field on the model's form."""
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../src-tauri/src/rt470_family')
    same = {'radtel_rt470l': 'radtel_rt470', 'radtel_rt470x': 'radtel_rt470',
            'hiroyasu_hi8811': 'radtel_rt470', 'radtel_rt495': 'radtel_rt630',
            'abbree_ar730': 'anysecu_uva37'}
    out = {}
    for f in json.load(open(os.path.join(root, same.get(key, key) + '.json'))):
        k, n = f['key'], f.get('max_length')
        text = lambda chars, lo: ''.join(rnd.choice(chars) for _ in range(rnd.randint(lo, n)))
        if f['type'] == 'boolean':
            out[k] = rnd.random() < .5
        elif f['type'] == 'select':
            out[k] = rnd.choice(f['options'])
        elif k.endswith('_freq'):
            out[k] = '%.5f' % rnd.choice([rnd.randrange(28800, 29600) / 200, rnd.randrange(86000, 90000) / 200])
        elif k.endswith('_offset'):
            out[k] = '%.4f' % (rnd.randrange(0, 100000) / 10000)
        elif k.endswith('name'):
            out[k] = text('ABCxyz0189', 1)
        elif f['type'] == 'text':
            out[k] = text('0123456789', 1)
    return out


def make(d, dirs):
    n = 0
    for f in sorted(os.path.join(x, f) for x in dirs for f in os.listdir(x) if '.img' in f):
        got = load(f)
        if not got:
            print('  not one of these:', os.path.basename(f))
            continue
        img, key = got
        r, mems = co.radio(CLASS[key], img), []
        for i in range(1, r.get_features().memory_bounds[1] + 1):
            m = r.get_memory(i)
            if not m.empty and m.duplex != 'off':  # this app has no such channel
                c = channel(m, CLASS[key].POWER_LEVELS)
                c['mode'] = co.air(m.freq, m.mode)
                mems.append({'slot': i - 1, 'name': m.name, 'channel': c})
        write(d, os.path.basename(f)[:-4], key, img, mems, any_band=True, real=True)
        n += 1
    for key, cls, turn in ((k, c, t) for k, c in CLASS.items() for t in range(3)):
        rnd, name = random.Random(f'{key}{turn}'), f'random-{key}-{turn}'
        img = open(os.path.join(co.CHIRP_SRC, 'tests/images', IMAGE[key] + '.img'), 'rb').read()[:LEN[key]]
        count = 512 if key in vendor.A36S else 256
        img = b'\xff' * (32 * count) + img[32 * count:]
        features, tones = cls(None).get_features(), chirp_common.TONES
        mems, chirp, middle = [], [], []
        for i in range(count):
            m = chirp_common.Memory()
            m.number = i + 1
            lo, hi = rnd.choice([(144, 148), (430, 450)])
            m.freq = rnd.randrange(lo * 200, hi * 200) * 5000 if rnd.random() < .7 else \
                rnd.randrange(lo * 160, hi * 160) * 6250
            m.mode = rnd.choice(['FM', 'NFM'])
            m.power = rnd.choice(cls.POWER_LEVELS)
            m.duplex = rnd.choice(['', '', '+', '-', 'split'])
            m.offset = {'': 0, 'split': rnd.randrange(lo * 200, hi * 200) * 5000}.get(
                m.duplex, rnd.choice([600000, 1600000 if lo > 200 else 100000, 5000000 if lo > 200 else 1000000]))
            if m.duplex in ('+', '-') and not lo * 1e6 <= m.freq + (m.offset if m.duplex == '+' else -m.offset) < hi * 1e6:
                m.duplex, m.offset = '', 0
            m.tmode = rnd.choice(['', 'Tone', 'TSQL', 'DTCS', 'Cross'])
            m.rtone, m.ctone = rnd.choice(tones), rnd.choice(tones)
            m.dtcs, m.rx_dtcs = (rnd.choice(chirp_common.DTCS_CODES) for _ in 'ab')
            if m.tmode == 'DTCS':
                m.rx_dtcs = m.dtcs
            m.dtcs_polarity = rnd.choice(['NN', 'NR', 'RN', 'RR'])
            m.cross_mode = rnd.choice(features.valid_cross_modes)
            m.name = ''.join(rnd.choice('ABCxyz0189 +-') for _ in range(rnd.randint(0, 12))).strip()
            mems.append({'slot': i, 'name': m.name, 'channel': channel(m, cls.POWER_LEVELS)})
            chirp.append(m)
            if key in vendor.W8 and rnd.random() < .3:  # the level CHIRP lacks on it
                mems[-1]['channel']['power'] = 'Medium'
                m.power = cls.POWER_LEVELS[0]
                middle.append(i)
        r = co.radio(cls, img)
        for m in chirp:
            r.set_memory(m)
        done = bytearray(r.get_mmap().get_packed())
        for i in middle:
            done[i * 32 + 14] |= 2
        write(d, name, key, img, mems, any_band=False, settings=random_settings(key, rnd))
        open(os.path.join(d, name, 'chirp.bin'), 'wb').write(done)
        n += 1
    print(n, 'images')


def owned(rec, middle):
    """What a codeplug carries: frequencies, tones, power, width. Not the S-code (12),
    PTT-ID (13), scramble (14) nor encryption, busy lock and scan (15). Radios also
    store "no tone" as FFFF, where a new memory gets 0000, and one 5/1 W radio has
    a memory at the middle level it lacks, which is written High."""
    rec = bytearray(rec)
    rec[14] = 0 if rec[14] & 3 == 2 and not middle else rec[14]
    for i in (8, 10):
        if rec[i:i + 2] == b'\xff\xff':
            rec[i:i + 2] = b'\0\0'
    return bytes(rec[:12]) + bytes([rec[14] & 0x03, rec[15] & 0x40])


def shown(key, s):
    """CHIRP's value for a setting, in this app's wording."""
    v = s.value
    if isinstance(v, RadioSettingValueBoolean):
        return bool(v.get_value())
    if isinstance(v, RadioSettingValueList):
        return {o: str(l) for l, o in vendor.options(key, s.get_name(), list(v.get_options()))}.get(v.get_value())
    return str(v.get_value()).rstrip(' \0')


def check(d):
    total, moved, blanks = 0, 0, {}
    for name in sorted(os.listdir(d)):
        at = os.path.join(d, name)
        info = json.load(open(os.path.join(at, 'in.json')))
        base, ours, sett = (open(os.path.join(at, f), 'rb').read() for f in ('base.bin', 'ours.bin', 'settings.bin'))
        key, bad = info['key'], 0
        middle = key in vendor.MIDDLE
        if 'real' in info:
            for m in info['memories']:
                i = m['slot'] * 32
                a, b = ours[i:i + 32], base[i:i + 32]
                if m['channel']['mode'] == 'AM' and a[4:8] == b'\xff' * 4:
                    b = b[:4] + a[4:8] + b[8:]  # the air band is receive only here
                if owned(a, middle) != owned(b, middle):
                    bad += 1
                    print(f"  mem {m['slot']}: ours {a[:16].hex(' ')} radio {b[:16].hex(' ')}")
                a, b = (x[20:].replace(b'\xff', b' ').replace(b'\0', b' ').rstrip() for x in (a, b))
                if a != b and b.isascii():
                    bad += 1
                    print(f"  name {m['slot']}: ours {a} radio {b}")
        else:
            out = co.diff(ours, open(os.path.join(at, 'chirp.bin'), 'rb').read())
            full = open(os.path.join(at, 'full.bin'), 'rb').read()
            theirs, known, _, n, extra, unknown = co.set_all(key, CLASS[key], ours, info['settings'])
            out += co.diff(full, theirs, known) + unknown
            bad += len(out)
            print('\n'.join(out[:12]), end='\n' if out else '')
            print(f"  {n} random settings through CHIRP, {len(extra)} only the makers' programs have")
        chg = [f'0x{i:04X} {x:02X}->{y:02X}' for i, (x, y) in enumerate(zip(base, sett)) if x != y]
        if chg:
            bad += len(chg)
            print('  settings written back change', chg[:12])
        got = json.load(open(os.path.join(at, 'settings.json')))
        try:
            by = {s.get_name(): s for s in co.walk(co.radio(CLASS[key], base).get_settings())}
        except Exception as e:  # a byte off CHIRP's list closes its whole settings page
            print('  CHIRP cannot open these settings:', repr(e)[:90])
            by = {}
        seen = 0
        for k, o in got.items():
            s = by.get('rxendtail' if k == 'tailphase' else k)
            if s is None:
                continue
            seen += 1
            c = shown(key, s)
            if o is None:
                blanks.setdefault(k, set()).add(c if c is None or str(c).isascii() else 'Chinese')
            elif o != c and not (k.startswith(('pttid/', 'anicodes/')) and o == c.strip()):
                bad += 1
                print(f'  {k}: ours {o!r} chirp {c!r}')
        total += bad
        moved += len(info['memories'])
        print('FAIL' if bad else 'ok  ', name, key, len(info['memories']), 'memories,', seen, 'settings against CHIRP')
    print('blank in our form (what CHIRP shows):', {k: sorted(map(str, v)) for k, v in sorted(blanks.items())})
    print(len(os.listdir(d)), 'images,', moved, 'memories;', 'all match' if not total else f'{total} differences')
    sys.exit(1 if total else 0)


if __name__ == '__main__':
    make(args[1], args[2:]) if args[0] == 'make' else check(args[1])
