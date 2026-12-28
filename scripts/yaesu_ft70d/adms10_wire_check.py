#!/usr/bin/env python3
"""Check adms10_wire.ps1's runs (#168): what ADMS-10 sent, and what its own
memory grid and Set window showed for the images it received.

    python3 -I adms10_wire_check.py <oracle-dir> <wire-dir>

<wire-dir> holds NAME.bin (the image the simulated radio sent) and out/NAME_*.
"""
import json, os, re, sys

D, W = sys.argv[1:3]
SCHEMA = {f['key']: f for f in json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),
          '../../src-tauri/src/yaesu_ft70d/ft70d.json'))) if f['type'] != 'section'}
src = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), 'adms10_check.py')).read()
PROP = eval(src[src.index('PROP = {') + 7:src.index("CHIRP_ONLY = ")])
fails = 0


def fail(*a):
    global fails
    fails += 1
    print('  FAIL', *a)


def habit(at):
    return ('band state' if 0x05CA <= at <= 0x0749 else 'home/VFO' if 0x10CA <= at < 0x13CA else
            'bank order' if 0x154A <= at < 0x280A else 'checksum' if at == 0xFECA else None)


def norm(t):
    t = re.sub(r'(?<=\d) ?SEC', 'S', t.upper().split('(')[0])
    return re.sub(r'[^A-Z0-9.]', '', t)


def screen(n):
    rows, sets, head = {}, {}, None
    for l in open(f'{W}/out/{n}_screen.txt', encoding='utf-8-sig'):
        p = l.rstrip('\r\n').split('\t')
        if p[0] == 'HEAD' and p[1] == 'dgv_Normal':
            head = p[2:]
        elif p[0] == 'ROW' and p[1] == 'dgv_Normal':
            rows[int(p[2])] = p[3:]
        elif p[0] == 'SET':
            sets[p[1].split('_', 1)[1]] = (p[2], int(p[3]))
    return head, rows, sets


for n in sorted(f[:-4] for f in os.listdir(W) if f.endswith('.bin')):
    img, got = open(f'{W}/{n}.bin', 'rb').read(), open(f'{W}/out/{n}_written.bin', 'rb').read()
    print(n, '|', re.findall('window says: (.*)', open(f'{W}/out/{n}_log.txt').read()))
    if n == 'badsum':
        continue
    if open(f'{W}/out/{n}_readsent.bin', 'rb').read() != b'\x06':
        fail('the read sent more than one ACK')
    ev = [(float(a), int(b)) for a, b in (l.split() for l in open(f'{W}/out/{n}_writes.txt', encoding='utf-8-sig'))]
    if [k for _, k in ev] != [10] + [64] * 1019 + [1]:
        fail('write pieces')
    gaps = sorted(b[0] - a[0] for a, b in zip(ev[1:-1], ev[2:-1]))
    print(f'  header, {ev[1][0] - ev[0][0]:.0f} ms, 1019 x 64 bytes {gaps[0]:.1f}/{gaps[len(gaps) // 2]:.1f}/{gaps[-1]:.1f}'
          f' ms apart (min/median/max), checksum {ev[-1][0] - ev[-2][0]:.1f} ms later')
    if len(got) != len(img) or got[:10] != img[:10] or got[-1] != sum(got[:-1]) & 255:
        fail('length, header or checksum of what it wrote', len(got), got[:10].hex())
    odd = {}
    for i, (a, b) in enumerate(zip(img, got)):
        if a != b:
            odd.setdefault(habit(i) or 'UNEXPECTED', []).append(f'{i:04X}:{a:02X}>{b:02X}')
    print('  changed by a read and a write in ADMS-10:', {k: len(v) for k, v in odd.items()})
    # The radio's own memory 1 has AUTO STEP on: ADMS-10 gives it the region's
    # step (5 kHz in the USA, 12.5 here), as the record's first two bytes say.
    left = [x for x in odd.get('UNEXPECTED', []) if x not in ('2D4A:05>00', '2D4B:04>00')]
    if left:
        fail(left[:40])

    head, rows, sets = screen(n)
    if n.startswith(('ours', 'wide')):
        spec = json.load(open(f"{D}/{'matrix' if n.startswith('ours') else n[:6]}.json"))
        H = {h: i for i, h in reversed(list(enumerate(head)))}
        if len(rows) != len(spec['memories']) + 1:
            fail('rows on screen', len(rows))
        for j in spec['memories']:
            r = rows[j['number']]
            c = lambda h: r[H[h]]
            tx = j['freq'] + {'+': 1, '-': -1}.get(j['duplex'], 0) * j['offset']
            if j['duplex'] == 'split':
                tx = j['offset'] // 1000 * 1000
            want = {
                'Name': j['name'], 'Operating Mode': 'AM' if j['mode'] == 'AM' else 'FM',
                'DIG/ANALOG': {'YSF': 'DN', 'YSF-VW': 'VW'}.get(j['mode'], 'ANALOG'),
                'Offset Direction': {'': 'OFF', 'off': 'OFF', '-': '-RPT', '+': '+RPT', 'split': '-/+'}[j['duplex']],
                'Tx Power': j['power'].upper(), 'TAG': str(j['options'].get('display') != 'frequency'),
                'Tone Mode': {'': 'OFF', 'Tone': 'TONE', 'TSQL': 'TONE SQL', 'DTCS': 'DCS'}.get(j['tmode']) or
                             {'DTCS->': 'D CD', 'Tone->DTCS': 'TONE-DCS', 'DTCS->Tone': 'D CD-TONE'}[j['cross_mode']],
            }
            if j['tmode'] in ('Tone', 'TSQL'):
                want['CTCSS Frequency'] = f"{j['rtone']:.1f} Hz"
            if j['tmode'] == 'DTCS' or j['tmode'] == 'Cross':
                want['DCS Code'] = f"{j['dtcs']:03d}"
            for k, v in want.items():
                if c(k).strip() != v:
                    fail(j['number'], j['name'], k, 'asked', v, 'on screen', c(k))
            for k, v in (('Receive Frequency', j['freq']), ('Transmit Frequency', tx)):
                if abs(float(c(k)) * 1e6 - v) > 10.1:
                    fail(j['number'], j['name'], k, 'asked', v, 'on screen', c(k))
        print(f'  grid: {len(spec["memories"])} memories compared')
    if n.startswith('settings'):
        spec, k_seen = json.load(open(f'{D}/settings.json')), 0
        for k, v in spec.items():
            p = PROP.get(k)
            if p not in sets:
                continue
            k_seen += 1
            text, at = sets[p]
            f = SCHEMA[k]
            if f['type'] == 'boolean':
                ok = at == int(v)
            elif k in ('p1', 'p2'):
                ok = norm(text) == norm(v)       # its list is one shorter outside the USA
            elif f['type'] == 'select':
                ok = at == f['options'].index(v)
            else:
                ok = text.rstrip() == v
            if not ok:
                fail(k, 'asked', repr(v), 'on screen', repr(text), at)
        print(f'  Set window: {k_seen} settings compared; not shown there:',
              sorted(k for k in spec if PROP.get(k) not in sets))
a, b = screen('badsum')[1], screen('base')[1]
print('badsum: rows on screen', len(a), '(refused, whatever the window says)' if len(a) < 5 else '')
if len(a) > 5:
    fail('ADMS-10 loaded an image whose checksum is wrong')
print('PASS' if not fails else f'FAIL ({fails})')
sys.exit(bool(fails))
