"""CHIRP oracle for the Kenwood TM-D710G and TM-V71 Experimental models (#168).

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir>

Against the files `kenwood_tmd710::oracle` wrote:
  1. each channel through CHIRP's live driver for the model, comparing the whole
     ME and MN command (a V71 name is compared over the six characters its
     manual allows; CHIRP sends eight);
  2. the TM-D710G image's settings as CHIRP's clone driver reads them;
  3. that image with every one of those settings changed by CHIRP and by us.
     Bytes of fields CHIRP has no setting for are left out, and listed.
Proves the port matches CHIRP, nothing about the radio.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.settings import RadioSetting, RadioSettingValueList, RadioSettingValueInteger
from chirp.drivers import kenwood_live, tmd710

ROOT = sys.argv[1]
SCHEMA = os.path.join(os.path.dirname(os.path.abspath(__file__)), '../../src-tauri/src/%s_settings_schema.json')

# our key -> CHIRP's setting name
NAMES = {
    'power-on-message': 'pmg/0.pwron',
    's-meter-squelch-a': 'pmg/0.asmsql', 's-meter-squelch-b': 'pmg/0.bsmsql',
    'memory-group-link': 'pmg/0.memgrplk', 'repeater-mode': 'block1.rptrmode',
    'repeater-hold': 'block1.rptrhold', 'repeater-id': 'block1a.rptrid',
    'repeater-id-transmit': 'block1.rptridx', 'answer-back': 'block1.ansbck',
    'weather-alert-a': 'pmg/0.wxalerta', 'weather-alert-b': 'pmg/0.wxalertb',
    'weather-alert-scan': 'pmg/0.wxscntm', 'microphone-sensitivity': 'block1.micsens', 'display-contrast': 'pmg/0.bkltcont',
    'display-reversal': 'pmg/0.dsprev', 'scan-time-resume': 'pmg/0.scntot',
    'scan-carrier-resume': 'pmg/0.scncot', 'visual-scan-channels': 'pmg/0.vsmode',
    'sky-commander': 'skycmd.cmdr', 'sky-transporter': 'skycmd.tptr', 'sky-tone': 'skycmd.skytone',
}
for i in range(10):
    NAMES[f'dtmf-{i}-name'] = f'dtmn.id/{i}'
    NAMES[f'dtmf-{i}-code'] = f'dtmc.code/{i}'
MU = ['beepon', 'beepvol', 'extspkr', 'ance', 'lang', 'vcvol', 'vcspd', 'pbkrpt', 'pbkint', 'cntrec',
      'vhfaip', 'uhfaip', 'ssqlhu', 'mutehu', 'beatshft', 'tot', 'recall', 'eclnkspd', 'dtmfhld',
      'dtmfspd', 'dtmfpau', 'dtmflck', 'rptrofst', 'rptr1750', None, 'bright', 'autobri', 'bkltclr',
      'pf1key', 'pf2key', 'micpf1', 'micpf2', 'micpf3', 'micpf4', 'miclck', 'scnrsm', 'apo',
      'extband', 'extbaud', 'sqcsrc', 'autopm', 'dispbar']


def walk(g):
    for el in g:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


class Pipe:
    """Answers CHIRP's live driver and keeps what it sent."""
    baudrate, timeout = 9600, 1
    def __init__(self): self.sent, self.buf = [], b''
    def write(self, b): self.sent.append(b.decode('cp1252').strip('\r')); self.buf += b
    def read(self, n): r, self.buf = self.buf[:n], self.buf[n:]; return r


def wire(d, cls, name_len):
    rows, bad = json.load(open(os.path.join(d, 'wire.json'))), 0
    r = cls(None); r.pipe = Pipe()
    kenwood_live.time.sleep = lambda s: None
    for i, row in enumerate(rows):
        j, m = row['chirp'], chirp_common.Memory()
        m.number, m.freq, m.name, m.mode = i, j['freq'], j['name'][:name_len], j['mode']
        m.duplex, m.offset, m.tmode = j['duplex'], j['offset'], j['tmode']
        m.rtone, m.ctone, m.dtcs, m.tuning_step = j['rtone'], j['ctone'], j['dtcs'], j['step']
        r._memcache[i] = m
        r.pipe.sent.clear()
        r.set_memory(m)
        if r.pipe.sent != [row['me'], row['mn']]:
            print(f'  {i}: CHIRP {r.pipe.sent}\n     ours  {[row["me"], row["mn"]]}'); bad += 1
        # and CHIRP must read our line back as the same memory
        back = r._parse_mem_spec(row['me'].split(' ')[1].split(','))
        for k in ('freq', 'mode', 'duplex', 'offset', 'tmode', 'rtone', 'ctone', 'dtcs'):
            if getattr(back, k) != j[k]:
                print(f'  {i}: CHIRP reads {k} as {getattr(back, k)}, meant {j[k]}'); bad += 1
    print(f'  wire: {len(rows)} memories, {bad} differences')
    return bad


def index(schema, key, val):
    e = schema[key]
    return e['options'].index(val) if e['type'] == 'select' and isinstance(val, str) else val


def norm(v):
    return v.strip() if isinstance(v, str) else v


def ours_as_chirp(schema, key, val, setting):
    """Our form value in the terms of CHIRP's setting."""
    cv = setting.value
    if isinstance(cv, RadioSettingValueList):
        return cv.get_options()[index(schema, key, val)]
    if isinstance(cv, RadioSettingValueInteger):
        return int(val)
    if key.endswith('-code'):
        return val.replace('*', 'E').replace('#', 'F')
    return val


def clone(img):
    r = tmd710.KenwoodTMD710GRadio(None)
    r._mmap = memmap.MemoryMapBytes(img)
    r.process_mmap()
    return r


def settings(d):
    schema = {e['key']: e for e in json.load(open(SCHEMA % 'tmd710g'))}
    fields = json.load(open(os.path.join(d, 'settings.json')))
    raw = open(os.path.join(d, 'anchor.img'), 'rb').read()
    ours = open(os.path.join(d, 'settings_ours.img'), 'rb').read()
    cut = raw.index(b'\x00\xffchirp')
    r, bad = clone(raw[:cut]), 0
    group = r.get_settings()
    by = {s.get_name(): s for s in walk(group)}
    for f in json.load(open(os.path.join(d, 'mu.json'))):
        s = by.get('pmg/0.' + MU[f['mu']])
        if s is None:
            print(f'  MU {f["key"]}: no CHIRP setting'); continue
        e = schema[f['key']]
        if isinstance(s.value, RadioSettingValueList) and e['type'] == 'select':
            n, c = len(e['options']), len(s.value.get_options())
            if n != c:
                print(f'  MU {f["key"]}: {n} options here, {c} in CHIRP')
                bad += f['key'] not in ('pf1-key', 'pf2-key')  # 1750 left out on purpose
    used, mine = 0, []
    for f in fields:
        s = by.get(NAMES.get(f['key']))
        if s is None:
            mine.append(f); continue
        used += 1
        have = ours_as_chirp(schema, f['key'], f['have'], s)
        if norm(s.value.get_value() if not isinstance(s.value, RadioSettingValueList) else str(s.value)) != norm(have):
            print(f'  {f["key"]}: CHIRP reads {str(s.value)!r}, ours {have!r}'); bad += 1
        s.value.set_value(ours_as_chirp(schema, f['key'], f['want'], s))
    r.set_settings(group)
    theirs = bytes(r.get_mmap().get_packed())
    skip = {i for f in mine for i in range(f['at'], f['at'] + f['span'])}
    diff = [i for i in range(cut) if i not in skip and theirs[i] != ours[i]]
    # CHIRP pads these two with spaces. The radio pads with FF: measured on the
    # TM-D710A, not on these two.
    pad = {i for f in fields if f['key'] in ('repeater-id', 'power-on-message')
           for i in range(f['at'] + len(f['want']), f['at'] + f['span'])}
    padded = [i for i in diff if i in pad and (theirs[i], ours[i]) == (0x20, 0xFF)]
    diff = [i for i in diff if i not in padded]
    text = {i: f['key'] for f in fields for i in range(f['at'], f['at'] + f['span'])}
    for i in diff:
        print(f'  0x{i:05X} {text.get(i, "NOT OURS")}: CHIRP {theirs[i]:02X}, ours {ours[i]:02X}')
    print(f'  settings: {used} compared, {len(diff)} bytes differ; '
          f'{len(padded)} padding bytes (space in CHIRP, FF here); no CHIRP setting for {len(mine)}')
    return bad + len(diff)


bad = 0
for key, cls, n in (('kenwood_tmv71', kenwood_live.TMV71Radio, 6), ('kenwood_tmd710g', kenwood_live.TMD710GRadio, 8)):
    d = os.path.join(ROOT, key)
    print(key)
    bad += wire(d, cls, n)
    if os.path.exists(os.path.join(d, 'settings.json')):
        bad += settings(d)
print('PASS' if not bad else f'{bad} DIFFERENCES')
sys.exit(bool(bad))
