#!/usr/bin/env python3
"""Generate the TD-H3 Plus's settings table and form, and the TD-H3's missing fields.

Source: Fred Trimble's beta of CHIRP's `tdh8.py` (chirpmyradio.com issue 12216,
attachment 16494, "Ver beta 120926.1"), whose `TDH3_Plus` is based on firmware
1.0.50. CHIRP's release has no TD-H3 Plus. Like the TD-H8 family's generator, the
bytes are MEASURED: each option is set through CHIRP alone and the result diffed,
over several fills of the byte so the bits the setting owns are known.

    CHIRP_SRC=<checkout> TDH8_BETA=<tdh8.py> PLUS_IMG=<0x3148-byte image> \\
        python3.12 -I scripts/tidradio_tdh3_family/gen_settings.py

The TD-H3 fields are measured twice, from the beta and from CHIRP's release, on
CHIRP's own TD-H3 image; a disagreement stops the run unless it is in
`BETA_WINS`, with the evidence.
"""
import builtins, hashlib, importlib.util, json, logging, os, sys
from pathlib import Path

SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC')
BETA = os.environ.get('TDH8_BETA') or sys.exit('set TDH8_BETA')
PLUS = os.environ.get('PLUS_IMG') or sys.exit('set PLUS_IMG')
BETA_SHA = 'e52ab824f28953df12d6c012a80e3849b2a48d09c5108287e070835f26eaf0be'
if hashlib.sha256(Path(BETA).read_bytes()).hexdigest() != BETA_SHA:
    sys.exit('TDH8_BETA is not the beta this was written against')
sys.path.insert(0, SRC)
builtins._ = lambda s: s
logging.disable(logging.CRITICAL)
from chirp import directory, memmap
from chirp.settings import RadioSetting, RadioSettingGroup, RadioSettings, \
    RadioSettingValueBoolean, RadioSettingValueList, RadioSettingValueString

ROOT = Path(__file__).resolve().parents[2]


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


beta = load('tdh8_beta', BETA)
directory.DRV_TO_RADIO.clear()  # the two copies register the same models
directory.RADIO_TO_DRV.clear()
release = load('tdh8_release', f'{SRC}/chirp/drivers/tdh8.py')


def walk(g):
    for e in g:
        if isinstance(e, RadioSetting):
            yield e
        else:
            yield from walk(e)


class Model:
    def __init__(self, cls, data, grouped):
        self.cls, self.data, self.grouped = cls, bytes(data), grouped

    def radio(self, data):
        r = self.cls(None)
        r._mmap = memmap.MemoryMapBytes(bytes(data))
        r.process_mmap()
        return r

    def find(self, r, name):
        return next(s for s in walk(r.get_settings()) if s.get_name() == name)

    def written(self, data, name, value):
        r = self.radio(data)
        s = self.find(r, name)
        s.value.set_value(value)
        r.set_settings(RadioSettings(RadioSettingGroup('g', 'g', s)) if self.grouped else [s])
        return r.get_mmap().get_packed()

    def options(self, name):
        v = self.find(self.radio(self.data), name).value
        if isinstance(v, RadioSettingValueBoolean):
            return [False, True]
        if isinstance(v, RadioSettingValueList):
            return list(dict.fromkeys(v.get_options()))  # a repeated "None" keeps its first index
        sys.exit(f'{name}: {type(v).__name__} is not a choice')

    def choice(self, name, options):
        touched = set()
        for o in options:
            out = self.written(self.data, name, o)
            touched |= {i for i, (a, b) in enumerate(zip(out, self.data)) if a != b}
        if len(touched) != 1:
            sys.exit(f'{name}: touches {[hex(t) for t in touched]}')
        at = touched.pop()
        outs = []
        for flip in [0] + [1 << b for b in range(8)]:
            d = bytearray(self.data)
            d[at] ^= flip
            try:
                outs.append([self.written(d, name, o)[at] for o in options])
            except Exception as e:  # CHIRP cannot show that byte: the bit is the setting's own
                if not flip:
                    raise
                outs.append(None)
        mask = 0
        for b, o in enumerate(outs[1:]):
            # A bit the setting owns comes out the same whether it was flipped or not.
            if o is None or o == outs[0]:
                mask |= 1 << b
        values = [v & mask for v in outs[0]]
        if len(set(values)) != len(values):
            sys.exit(f'{name}: options share a value {values}')
        return at, mask, values

    def text(self, name, probes):
        d = set()
        for p in probes:
            out = self.written(self.data, name, p)
            d |= {i for i, (a, b) in enumerate(zip(out, self.data)) if a != b}
        d = sorted(d)
        if d != list(range(d[0], d[-1] + 1)):
            sys.exit(f'{name}: scattered {d}')
        return d[0], len(d)


def rust_choice(mask, values):
    return f'Kind::Choice {{ mask: 0x{mask:02X}, values: &[' + ', '.join(f'0x{v:02X}' for v in values) + '] }'


def row(key, at, n, kind):
    return f'    Field {{ key: "{key}", at: 0x{at:04X}, len: {n}, kind: {kind} }},\n'


# key on our form -> (beta's setting name, label, group)
G, D, S, T, V, C, K, M = ('General', 'Display', 'Sounds', 'Transmit & Receive', 'Memory & VFO',
                          'Scan', 'Keys', 'DTMF & Signaling')
PLUS_CHOICES = [
    ('save', 'settings_save', 'Power Save', G), ('keyautolock', 'settings_keyautolock', 'Auto Keypad Lock', G),
    ('lang', 'menu_lang', 'Language', G), ('alarm', 'settings_alarm', 'Alarm Mode', G),
    ('bt_on', 'bluetooth_on', 'Bluetooth', G), ('bt_mode', 'bluetooth_mode', 'Bluetooth Mode', G),
    ('bt_odptt', 'bluetooth_odptt', 'Bluetooth OD PTT', G), ('bt_odmode', 'bluetooth_odmode', 'Bluetooth OD Mode', G),
    ('bt_micgain', 'bluetooth_micgain', 'Bluetooth Mic Gain', G),
    ('bt_spkgain', 'bluetooth_spkgain', 'Bluetooth Speaker Gain', G),
    ('ligcon', 'settings_ligcon', 'Backlight Time', D), ('brightness', 'settings_brightness', 'Brightness', D),
    ('display', 'menu_display', 'Display Mode', D), ('menucolor', 'menu_color', 'Menu Color', D),
    ('mdfa', 'settings_mdfa', 'Display Type A', D), ('mdfb', 'settings_mdfb', 'Display Type B', D),
    ('txled', 'settings_txled', 'Screen On While Transmitting', D),
    ('rxled', 'settings_rxled', 'Screen On While Receiving', D),
    ('breathled', 'settings_breathled', 'Breathing LED', D), ('ponmsg', 'settings_ponmsg', 'Power-On Display', D),
    ('voiceprompt', 'settings_voiceprompt', 'Voice Prompt', S), ('btnvoice', 'settings_beep', 'Key Beep', S),
    ('rogerprompt', 'settings_rogerprompt', 'Roger Beep', S),
    ('squelch', 'settings_squelch', 'Squelch Level', T), ('tot', 'settings_tot', 'Time-Out Timer', T),
    ('sync', 'settings_dualwatch', 'Dual Watch', T), ('micgain', 'mic_gain', 'Mic Gain', T),
    ('voxgain', 'settings_voxgain', 'VOX Gain', T), ('voxdelay', 'settings_voxdelay', 'VOX Delay', T),
    ('tonevoice', 'settings_rptrtone', 'Repeater Tone Burst', T),
    ('tailclean', 'settings_tailclean', 'Squelch Tail Elimination', T),
    ('tx220', 'settings_tx200', 'TX 200 MHz Enable', T), ('tx350', 'settings_tx350', 'TX 350 MHz Enable', T),
    ('tx500', 'settings_tx500', 'TX 500 MHz Enable', T),
    ('aworkmode', 'settings_aworkmode', 'VFO A Work Mode', V), ('astep', 'settings_astep', 'VFO A Step', V),
    ('bworkmode', 'settings_bworkmode', 'VFO B Work Mode', V), ('bstep', 'settings_bstep', 'VFO B Step', V),
    ('scanmode', 'settings_scanmode', 'Scan Resume', C), ('hangtime', 'menu_hangtime', 'Scan Hang Time', C),
    ('ssidekey1', 'button_ssidekey1', 'PF1 Short Press', K), ('lsidekey1', 'button_lsidekey1', 'PF1 Long Press', K),
    ('ssidekey2', 'button_ssidekey2', 'PF2 Short Press', K), ('lsidekey2', 'button_lsidekey2', 'PF2 Long Press', K),
    ('gcode', 'group_code', 'Group Code', M), ('dtmfst', 'settings_dtmfst', 'DTMF Side Tone', M),
    ('dtmfdecode', 'settings_dtmfdecode', 'DTMF Decode', M), ('dtmfspeed', 'settings_dtmfspeed', 'DTMF Speed', M),
    ('dtmfautorst', 'settings_dtmfautorst', 'DTMF Auto Reset Time', M),
    ('dtmfdecoderesp', 'settings_dtmfdecoderesp', 'DTMF Decode Response', M),
]
# Offered by the beta and deliberately not on the form.
PLUS_WITHHELD = {
    'settings_mode': 'region lock: it changes the ident the radio answers with',
    'settings_kill': 'may be the killed STATE, not a permission: never written',
    'settings_stun': 'may be the stunned STATE, not a permission: never written',
    'settings_fmworkmode': 'two vendor programmers contradict CHIRP on this bit for the TD-H8',
    'settings_fmrec': 'three sources give this bit three meanings',
    'settings_fmdefch': 'FM presets are channel data',
    'settings_adefchan': 'the channel last tuned, not a preference',
    'settings_bdefchan': 'the channel last tuned, not a preference',
    'menu_ranger_high': 'units not established', 'menu_ranger_low': 'units not established',
    'misc_talkaround': 'above 0x3000', 'misc_callcode': 'above 0x3000', 'misc_pttdelay': 'above 0x3000',
    'sms_on': 'above 0x3000', 'morse_on': 'above 0x3000', 'morse_speed': 'above 0x3000',
    'morse_rxthresh': 'above 0x3000', 'morse_tone': 'above 0x3000',
}
RELABEL = {'lang': ['English', 'Chinese', 'Turkish', 'Russian', 'German', 'Spanish', 'Italian', 'French']}
DROP = {'gcode': {''}, 'lang': {'แบบไทย'}}  # blank is "leave alone" here; Thai is "not implemented yet"
CODES = ([(f'group{i+1}', f'dtmf.{i}.code', f'DTMF Code {i+1}') for i in range(8)]
         + [('scode', 'pttid.bot.code', 'PTT ID Start (BOT)'), ('ecode', 'pttid.eot.code', 'PTT ID End (EOT)'),
            ('stuncode', 'remote.stun.code', 'Stun Code'), ('killcode', 'remote.kill.code', 'Kill Code')])
CODE_PROBES = ('1' * 15, '2' * 14)
MSG_PROBES = ('ABCDEFGHIJKLMNOP', 'QRSTUVWXYZQRSTUV')

# TD-H3 form keys its driver never wrote -> (beta's name, release's name)
H3_EXTRA = {
    'lang': ('settings_lang', 'lang'), 'onlychmode': ('settings_onlychmode', 'onlychmode'),
    'txled': ('settings_txled', 'txled'), 'rxled': ('settings_rxled', 'rxled'),
    'rogerprompt': ('settings_rogerprompt', 'rogerprompt'), 'pritx': ('settings_pritx', 'pritx'),
    'tonevoice': ('settings_rptrtone', 'tonevoice'), 'tailclean': ('settings_tailclean', 'tailclean'),
    'micgain': ('mic_gain', 'micgain'), 'sync': ('settings_dualwatch', 'sync'),
    'astep': ('settings_astep', 'astep'), 'bstep': ('settings_bstep', 'bstep'),
    'aworkmode': ('settings_aworkmode', 'aworkmode'), 'bworkmode': ('settings_bworkmode', 'bworkmode'),
    'scanband': ('settings_scanband', 'scanband'), 'ssidekey1': ('button_ssidekey1', 'ssidekey1'),
    'lsidekey3': ('button_lsidekey1', 'lsidekey3'), 'dtmfst': ('settings_dtmfst', 'dtmfst'),
    'dtmfdecode': ('settings_dtmfdecode', 'dtmfdecode'), 'dtmfspeed': ('settings_dtmfspeed', 'dtmfspeed'),
    'dtmfautorst': ('settings_dtmfautorst', 'dtmfautorst'),
    'dtmfdecoderesp': ('settings_dtmfdecoderesp', 'dtmfdecoderesp'), 'gcode': ('group_code', 'gcode'),
    'fmroad': (None, 'fmroad'), 'bcl': (None, 'bcl'), 'bclb': (None, 'bclb'), 'wide': (None, 'wide'),
    'wideb': (None, 'wideb'), 'specialqta': (None, 'specialqta'), 'specialqtb': (None, 'specialqtb'),
}
BETA_WINS = {
    'gcode': 'release reads 0x1837; the 0xFF (Off) a radio holds is at 0x1831, in 18 of 49 TD-H3 '
             'backups here, CHIRP\'s own 3rd Gen image and the TD-H3 Plus',
}


def main():
    plus = Model(beta.TDH3_Plus, Path(PLUS).read_bytes()[:0x3148], True)
    h3img = (Path(SRC) / 'tests/images/TIDRADIO_TD-H3.img').read_bytes()[:0x2008]
    # CHIRP hides a setting whose byte is out of range, and that image has 0xFF in the
    # DTMF and scan-band bytes. Only what CHIRP changes is measured, so zeros serve.
    h3img = h3img[:0x0CA0] + bytes(5) + h3img[0x0CA5:]
    h3b, h3r = Model(beta.TDH3, h3img, True), Model(release.TDH3, h3img, False)

    offered = {s.get_name() for s in walk(plus.radio(plus.data).get_settings())}
    texts = {'id.code', 'poweron_msg_msg1', 'poweron_msg_msg2', 'poweron_msg_msg3'} | {c[1] for c in CODES}
    stray = offered - {c[1] for c in PLUS_CHOICES} - set(PLUS_WITHHELD) - texts
    if stray:
        sys.exit(f'not classified: {sorted(stray)}')

    rows, fields = [], {g: [] for g in (G, D, S, T, V, C, K, M)}
    for key, name, label, group in PLUS_CHOICES:
        options = [o for o in plus.options(name) if o not in DROP.get(key, ())]
        at, mask, values = plus.choice(name, options)
        if at >= 0x1F88:
            sys.exit(f'{key} is outside the range the driver writes')
        rows.append((at, key, 1, rust_choice(mask, values)))
        f = {'key': key, 'label': label, 'type': 'boolean' if options == [False, True] else 'select'}
        if f['type'] == 'select':
            f['options'] = RELABEL.get(key, options)
            assert len(f['options']) == len(values), key
        fields[group].append(f)
    for i in (1, 2, 3):
        at, n = plus.text(f'poweron_msg_msg{i}', MSG_PROBES)
        rows.append((at, f'poweron_msg.msg{i}', n, 'Kind::Text'))
        fields[D].append({'key': f'poweron_msg.msg{i}', 'label': f'Power-On Message {i}', 'type': 'text',
                          'max_length': n})
    at, n = plus.text('id.code', ('111', '222'))
    rows.append((at, 'icode', n, 'Kind::Dtmf'))
    fields[M].append({'key': 'icode', 'label': 'ID Code', 'type': 'text', 'max_length': n})
    for key, name, label in CODES:
        at, n = plus.text(name, CODE_PROBES)
        assert n == 16, (key, n)
        rows.append((at, key, n, 'Kind::DtmfLen'))
        fields[M].append({'key': key, 'label': label, 'type': 'text', 'max_length': 15})
    schema = []
    for g, fs in fields.items():
        schema.append({'key': 'section-' + g.lower().replace(' & ', '-').replace(' ', '-'), 'label': g,
                       'type': 'section', 'group': g})
        schema += fs
    (ROOT / 'src-tauri/src/tdh3plus/tidradio_tdh3plus.json').write_text(
        json.dumps(schema, indent=1, ensure_ascii=False) + '\n')
    head = ('//! {0} — GENERATED by\n//! `scripts/tidradio_tdh3_family/gen_settings.py`, do not edit.\n'
            '//! Measured by driving CHIRP one option at a time; see the script for the sources.\n\n'
            'use crate::radios::tidradio_tdh8::settings_table::{{Field, Kind}};\n\n')
    (ROOT / 'src-tauri/src/radios/tidradio_tdh3plus/settings_table.rs').write_text(
        head.format('TD-H3 Plus settings') + f'/// {len(rows)} settings.\npub(crate) const FIELDS_H3PLUS: &[Field] = &[\n'
        + ''.join(row(k, a, n, kind) for a, k, n, kind in sorted(rows)) + '];\n')

    rows = []
    for key, (bn, rn) in H3_EXTRA.items():
        options = h3r.options(rn)
        if key == 'gcode':
            options.remove('')
        rel = h3r.choice(rn, options)
        got = rel
        if bn:
            bopts = [o for o in h3b.options(bn) if not (key == 'gcode' and o == '')]
            got = h3b.choice(bn, bopts)
            n = len(options)
            same = (got[0], got[1], got[2][:n]) == rel
            if not same and key not in BETA_WINS:
                sys.exit(f'{key}: beta {got}, release {rel}')
            print(f'  {key:14} beta {"=" if same else "!="} release', '' if same else f'{got} {rel}')
            got = (got[0], got[1], got[2][:n])
        rows.append((got[0], key, 1, rust_choice(got[1], got[2])))
    # Three levels, not CHIRP's two: index 1 is Mid on a TD-H3, measured on the air
    # (the channel encoder's `power_index`).
    rows += [(0x1966, 'lowpower', 1, rust_choice(0x30, [0, 0x10, 0x20])),
             (0x1976, 'lowpowerb', 1, rust_choice(0x30, [0, 0x10, 0x20]))]
    at, n = h3b.text('id.code', ('111', '222'))
    rows.append((at, 'icode', n, 'Kind::Dtmf'))
    for key, name, _ in CODES:
        at, n = h3b.text(name, CODE_PROBES)
        rows.append((at, key, n, 'Kind::DtmfLen'))
    (ROOT / 'src-tauri/src/radios/tidradio_tdh3/settings_table.rs').write_text(
        head.format('TD-H3 settings beyond the hand-written `tdh3_loc`')
        + f'/// {len(rows)} settings.\npub(crate) const FIELDS_TDH3: &[Field] = &[\n'
        + ''.join(row(k, a, n, kind) for a, k, n, kind in sorted(rows)) + '];\n')
    print('plus', sum(len(f) for f in fields.values()), 'h3 extra', len(rows), 'withheld', len(PLUS_WITHHELD))


main()
