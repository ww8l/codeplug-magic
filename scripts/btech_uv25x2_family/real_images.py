#!/usr/bin/env python3
"""Whole radios for the UV-25X2 / KT8900 family (#168), in two halves around
`oracle.rs`'s `encode_files`:

    CHIRP_SRC=<checkout> python3.12 -I real_images.py make <dir> <images dir>...
    UV25X2_FILES=<dir> cargo test --lib btech_uv25x2::oracle::encode_files -- --ignored --nocapture
    CHIRP_SRC=<checkout> python3.12 -I real_images.py check <dir>

`make` takes every image of these models it finds (CHIRP's test images, dumps
owners attached to CHIRP's issues), and adds a random codeplug of all 200
memories for each model. `check` wants each real memory re-encoded to its own 16
bytes, but for the flags this app does not carry; the random codeplugs equal to
CHIRP's; and every image's settings read as CHIRP reads them and written back
without a change.
"""
import json, os, random, sys, warnings

warnings.simplefilter('ignore')
HERE = os.path.dirname(os.path.abspath(__file__))
sys.argv, args = [sys.argv[0]], sys.argv[1:]
sys.path.insert(0, HERE)
import chirp_oracle as co  # noqa: E402
import vendor  # noqa: E402
from chirp import chirp_common  # noqa: E402

KEYS = {'UV25X2': 'btech_uv25x2', 'UV25X2_G2': 'btech_uv25x2g2', 'UV25X4': 'btech_uv25x4',
        'UV25X4_G2': 'btech_uv25x4g2', 'UV50X2': 'btech_uv50x2', 'UV50X2_G2': 'btech_uv50x2g2',
        'KT7900D': 'qyt_kt7900d', 'KT8900D': 'qyt_kt8900d', 'KT9800': 'qyt_kt8900',
        'MINI8900': 'waccom_mini8900'}
RANDOM_ON = {'UV25X2': 'BTECH_UV-25X2', 'UV25X2_G2': 'BTECH_UV-25X2_G2', 'UV25X4': 'BTECH_UV-25X4',
             'UV25X4_G2': 'BTECH_UV-25X4_G2', 'UV50X2': 'BTECH_UV-50X2', 'UV50X2_G2': 'BTECH_UV-50X2_G2',
             'KT7900D': 'QYT_KT7900D', 'KT8900D': 'QYT_KT8900D', 'KT9800': 'WACCOM_MINI-8900',
             'MINI8900': 'WACCOM_MINI-8900'}


def channel(m):
    """A CHIRP memory in this app's terms (models::Channel)."""
    c = {'rx_freq': m.freq / 1e6, 'mode': m.mode, 'power': str(m.power), 'dcs_polarity': m.dtcs_polarity,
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


def models_of(img):
    fp = bytes(img[0x3F70:0x3F76])
    return [c for c in KEYS if fp in getattr(co.m, c)._fileid]


def make(d, dirs):
    n = 0
    for f in sorted(os.path.join(x, f) for x in dirs for f in os.listdir(x) if f.endswith('.img')):
        img = open(f, 'rb').read()[:0x4000]
        if len(img) < 0x4000:
            continue
        for cls in models_of(img):
            # One fingerprint, two generations: the file name says which.
            if cls.startswith('UV50X2') and ('_G2' in cls) != ('_G2' in f):
                continue
            r = co.radio(getattr(co.m, cls), img)
            mems = []
            for i in range(200):
                m = r.get_memory(i)
                if not m.empty and m.duplex != 'off':
                    mems.append({'slot': i, 'name': m.name, 'channel': channel(m)})
            write(d, os.path.basename(f)[:-4] + '-' + cls, KEYS[cls], img, mems, any_band=True, real=cls)
            n += 1
    for cls, image in RANDOM_ON.items():
        rnd = random.Random(cls)
        img = bytearray(open(os.path.join(co.CHIRP_SRC, 'tests/images', image + '.img'), 'rb').read()[:0x4000])
        if cls == 'KT9800':
            img[0x3F70:0x3F76] = co.m.KT9800._fileid[0]
        tones, features = chirp_common.TONES, getattr(co.m, cls)(None).get_features()
        mems, chirp = [], []
        for i in range(200):
            m = chirp_common.Memory()
            m.number = i
            lo, hi = rnd.choice([(144, 148), (430, 450)])
            m.freq = rnd.randrange(lo * 200, hi * 200) * 5000 if rnd.random() < .7 else \
                rnd.randrange(lo * 160, hi * 160) * 6250
            m.mode = rnd.choice(['FM', 'NFM'])
            m.power = rnd.choice(features.valid_power_levels)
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
            m.name = ''.join(rnd.choice('ABCXYZ0189 +-') for _ in range(rnd.randint(0, features.valid_name_length))).rstrip()
            mems.append({'slot': i, 'name': m.name, 'channel': channel(m)})
            chirp.append(m)
        r = co.radio(getattr(co.m, cls), blank(img))
        for m in chirp:
            r.set_memory(m)
        name = 'random-' + cls
        write(d, name, KEYS[cls], blank(img), mems, any_band=False)
        open(os.path.join(d, name, 'chirp.bin'), 'wb').write(r.get_mmap().get_packed())
        n += 1
    print(n, 'images')


def blank(img):
    b = bytearray(img)
    b[:0xC80] = b'\xff' * 0xC80
    b[0x1000:0x1C80] = b'\xff' * 0xC80
    return bytes(b)


# Byte 12 signal code, 13 PTT-ID and signaling, 15's scramble, lockout and scan
# bits, 14's PTT-ID bits: a codeplug carries none of them.
# Radios also store "no tone" as FFFF, where a new memory gets 0000.
def owned(rec):
    rec = bytearray(rec)
    for i in (8, 10):
        if rec[i:i + 2] == b'\xff\xff':
            rec[i:i + 2] = b'\0\0'
    return bytes(rec[:12]) + bytes([rec[14] & 0x03, rec[15] & 0x40])


def check(d):
    total = 0
    for name in sorted(os.listdir(d)):
        at = os.path.join(d, name)
        if not os.path.exists(os.path.join(at, 'in.json')):
            continue
        info = json.load(open(os.path.join(at, 'in.json')))
        base, ours, sett = (open(os.path.join(at, f), 'rb').read() for f in ('base.bin', 'ours.bin', 'settings.bin'))
        bad = 0
        if 'real' in info:
            for m in info['memories']:
                i = m['slot'] * 16
                if owned(ours[i:i + 16]) != owned(base[i:i + 16]):
                    bad += 1
                    print(f"  {name} mem {m['slot']}: ours {ours[i:i+16].hex(' ')} radio {base[i:i+16].hex(' ')} {m['channel']}")
                # QYT's programmer stores a space inside a name as FF.
                a, b = (x[0x1000 + i:0x1008 + i].replace(b'\xff', b' ').rstrip() for x in (ours, base))
                if a != b:
                    bad += 1
                    print(f"  {name} name {m['slot']}: ours {a} radio {b}")
        else:
            bad += co.diff(ours, open(os.path.join(at, 'chirp.bin'), 'rb').read(), name)
        chg = [i for i in range(0x4000) if sett[i] != base[i]]
        if chg:
            bad += len(chg)
            print(f"  {name} settings written back change", [f'0x{i:04X} {base[i]:02X}->{sett[i]:02X}' for i in chg[:12]])
        cls = info.get('real') or name[7:]
        by = co.names(info['key'], co.radio(getattr(co.m, cls), base))
        got = json.load(open(os.path.join(at, 'settings.json')))
        for k, o in got.items():
            if k in by:
                try:
                    c = co.shown(info['key'], by[k][0], by[k][1])
                except KeyError as e:
                    c = f'?{e}'
                if o != c and not vendor.chirp_misreads(k, base[0x2AF7]):
                    # CHIRP shows nothing for a VFO parked on a band's last frequency.
                    if c == 'None':
                        continue
                    bad += o is not None
                    print(f"  {name} {k}: ours {o!r} chirp {c!r}")
        total += bad
        print('FAIL' if bad else 'ok  ', name, len(info['memories']), 'memories')
    print('all match' if not total else f'{total} differences')
    sys.exit(1 if total else 0)


if __name__ == '__main__':
    make(args[1], args[2:]) if args[0] == 'make' else check(args[1])
