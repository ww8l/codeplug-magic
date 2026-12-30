"""Where the makers' own programs and owners' radios overrule CHIRP for the
RT-470 family (#168).

Shared by gen_settings.py and chirp_oracle.py. Measured by letting each program
(RT-470, RT-470L, RT-470X, RT-495, RT-630, A36plus 256-, 512- and 999-channel)
read and write a simulated radio, read from the dumps and menu lists owners
posted on CHIRP's tracker, and taken from the menu code of the makers' published
firmware, run in an emulator. Evidence: docs/radios/radtel-rt470-family.md.
"""

RT470S = ('radtel_rt470', 'radtel_rt470l', 'radtel_rt470x', 'radtel_rt470xbt', 'hiroyasu_hi8811')
RT630S = ('radtel_rt630', 'radtel_rt495')
A37S = ('anysecu_uva37', 'abbree_ar730')
A36S = ('talkpod_a36plus', 'talkpod_a36plus8w')
ALL = RT470S + RT630S + A37S + A36S
BT = ('radtel_rt470xbt',)
W8 = ('talkpod_a36plus8w',)

# (keys, models, why): settings CHIRP offers that are not emitted.
WITHHELD = [
    # CHIRP calls it RX End Tail on both. The 5 W radio's is `gstart` below.
    (('skey3_lp',), A36S,
     'on the 8W the firmware keeps its own ANI name on the same byte'),
    (('unlock_sw_ch', 'single_mode', 'dis_s_table'), ('talkpod_a36plus',),
     'menus of the 8W only: not in the 5 W radio\'s menu list'),
    (tuple(f'aninames/{i}.name' for i in range(10, 30)), A37S,
     'ten names only, for codes 51-60; CHIRP\'s 21-30 are the first ten channel names'),
]


# Settings whose menu stores a whole byte (every firmware below, and CHIRP only
# replaces the low bits). Radios hold values off the list: 0xFF for a menu the
# firmware does not have yet, 8 for the time-out from the programs' longer list.
# Those must read as unknown, and be replaced whole.
WHOLE_BYTE = {
    'sql', 'save', 'vox', 'abr', 'tdr', 'tot', 'beep', 'voice', 'language', 'dtmfst', 'screv', 'pttid', 'pttlt',
    'mdfa', 'mdfb', 'autolk', 'almode', 'dualtx', 'ste', 'rpste', 'rptrl', 'roger', 'tone', 'voxd', 'menuquit',
    'tailcode', 'qtsave', 'rxendtail', 'tailphase',
}

# (key, label, stored value, goes before, models): choices the firmware's menu
# has and CHIRP's list does not.
MORE = [(k, 'SOS', 0x03, 'PTT B', RT630S) for k in ('skey2_sp', 'skey2_lp', 'skey3_sp', 'skey3_lp')] + \
    [('topkey_sp', 'Reverse', 0x0B, None, A36S)]


def more(model, key, pairs):
    """`pairs` [(label, stored)] with the firmware's further choices."""
    for k, label_, value, before, models in MORE:
        if k == key and model in models:
            at = next((i for i, (l, _) in enumerate(pairs) if l == before), len(pairs))
            pairs = pairs[:at] + [(label_, value)] + pairs[at:]
    return pairs


def beyond(model, key, value):
    """The byte (address, stored) for a choice of `MORE`, or None."""
    at = {'skey2_sp': 0x902B, 'skey2_lp': 0x902C, 'skey3_sp': 0x902D, 'topkey_sp': 0x902E, 'skey3_lp': 0x9030}
    return next(((at[k], x) for k, l, x, _, models in MORE if (k, l) == (key, value) and model in models), None)


def withheld(model):
    return {k: why for keys, models, why in WITHHELD if model in models for k in keys}


def options(model, key, opts):
    """[(label, CHIRP option)] to offer: cut where the radio has fewer."""
    if key == 'topkey_sp' and model in RT630S:
        # CHIRP forgets to trim this one list. Radtel's own list:
        keep = ('OFF', 'FM Radio', 'TX Power Level', 'Scan', 'Search', 'NOAA Weather', 'Monitor')
        return [(o, o) for o in opts if o in keep]
    if key in ('skey2_lp', 'skey3_sp', 'skey3_lp') and model in RT630S:
        return [(o, o) for o in opts if o != 'PTT B']
    return [(o, o) for o in opts]


def ani_name_label(model, i):
    """CHIRP numbers every model's names from 31 but the A36plus's from 51."""
    return f'ANI Name {(51 if model in A37S + A36S else 31) + i}'


ONOFF = 'Kind::Choice { mask: 0xFF, values: &[0x00, 0x01] }'


def label(mask, pairs):
    return f'Kind::Label {{ mask: 0x{mask:02X}, values: &[' + \
        ', '.join(f'("{l}", 0x{x:02X})' for l, x in pairs) + '] }'


STEPS = ['2.5 K', '5.0 K', '6.25 K', '10.0 K', '12.5 K', '20.0 K', '25.0 K', '50.0 K', '8.33 K']
# 8.33 K came with V2.13A on the RT-470s; older firmware of those has no such
# entry, and nothing tells the form which is in the radio.
FINE_STEP = BT + RT630S
MIDDLE = RT470S + RT630S + W8
POWER = [('High', 0), ('Low', 1), ('Middle', 2)]


def extras(tones):
    """Settings the programs read and write and CHIRP does not offer:
    (key, label, type, options, at, len, rust kind, models)."""
    out = [
        ('busy_lock', 'Busy Lock', 'boolean', None, 0x900F, 1, ONOFF, ALL),
        ('dtmf_ani', 'Own DTMF ID', 'text', None, 0xA000, 5, 'Kind::Dtmf', ALL),
        ('dtmf_pttid', 'Own DTMF ID Sent On', 'select', ['Off', 'BOT', 'EOT', 'Both'], 0xA006, 1,
         'Kind::Choice { mask: 0xFF, values: &[0x00, 0x01, 0x02, 0x03] }', ALL),
        ('ani_switch', 'ANI Function', 'boolean', None, 0x9038, 1, ONOFF, W8),
        ('ani_own_name', 'Own ANI Name', 'text', None, 0x9030, 8, 'Kind::Text', W8),
        ('gstart', 'RX End Tail', 'select', ['Off', 'GSTART'], 0x9030, 1,
         label(0xFF, [('Off', 0), ('GSTART', 1)]), ('talkpod_a36plus',)),
        ('bluetooth', 'Bluetooth', 'boolean', None, 0x901D, 1, ONOFF, BT),
        # CHIRP has these two, and leaves them off these models.
        ('tailcode', 'Tail Frequency', 'select', ['55 Hz', '62.5 Hz'], 0x9022, 1,
         label(0xFF, [('55 Hz', 0), ('62.5 Hz', 1)]), ('radtel_rt470',)),
        ('pttid', 'PTT-ID', 'select', ['Off', 'BOT', 'EOT', 'Both'], 0x900B, 1,
         label(0xFF, [('Off', 0), ('BOT', 1), ('EOT', 2), ('Both', 3)]), BT),
    ]
    for ab, base in (('a', 0x8000), ('b', 0x8020)):
        def add(name, text, typ, opts, at, ln, kind, models=ALL):
            out.append((f'vfo_{ab}_{name}', f'VFO {ab.upper()} {text}', typ, opts, base + at, ln, kind, models))
        add('freq', 'Frequency', 'text', None, 0, 8, 'Kind::VfoFreq')
        add('rxtone', 'RX CTCSS/DCS', 'select', tones, 8, 2, 'Kind::Tone')
        add('txtone', 'TX CTCSS/DCS', 'select', tones, 10, 2, 'Kind::Tone')
        # Stored High 0, Low 1, Middle 2. The 5/1 W radios have no Middle; the 8W
        # has one, in its manual and its firmware, and CHIRP does not offer it.
        power = label(0x03, POWER)
        add('txpower', 'TX Power', 'select', ['High', 'Middle', 'Low'], 16, 1, power,
            MIDDLE)
        add('txpower', 'TX Power', 'select', ['High', 'Low'], 16, 1, power, tuple(m for m in ALL if m not in MIDDLE))
        add('widenarr', 'Bandwidth', 'select', ['Wide (25 KHz)', 'Narrow (12.5 KHz)'], 17, 1,
            label(0x40, [('Wide (25 KHz)', 0), ('Narrow (12.5 KHz)', 0x40)]))
        steps = label(0xFF, list(zip(STEPS, range(9))))
        add('step', 'Step', 'select', STEPS, 19, 1, steps, FINE_STEP)
        add('step', 'Step', 'select', STEPS[:8], 19, 1, steps, tuple(m for m in ALL if m not in FINE_STEP))
        add('offset', 'Offset', 'text', None, 20, 7, 'Kind::VfoOffset')
        add('sftd', 'Shift Direction', 'select', ['Off', '+', '-'], 14, 1,
            label(0x30, [('Off', 0), ('+', 0x10), ('-', 0x20)]))
        add('scode', 'S-Code', 'select', [str(n) for n in range(1, 16)], 14, 1,
            label(0x0F, [(str(n + 1), n) for n in range(15)]))
        add('scramble', 'Scramble', 'select', ['Off', 'SCRAM1', 'SCRAM2'], 16, 1,
            label(0xFC, [('Off', 0), ('SCRAM1', 0x10), ('SCRAM2', 0x20)]))
        add('voicepri', 'Voice Privacy', 'select', ['Off', 'ENCRY1', 'ENCRY2', 'ENCRY3'], 17, 1,
            label(0x30, [('Off', 0), ('ENCRY1', 0x10), ('ENCRY2', 0x20), ('ENCRY3', 0x30)]))
    # The radio's CH-NAME menu picks from this list. CHIRP has it for the A36plus only.
    for i in range(30):
        for at, models in ((0xB500, RT630S), (0xB200, A37S)):
            out.append((f'customnames/{i}.name' if at == 0xB200 else f'channames/{i}.name',
                        f'Channel Name {i + 1}', 'text', None, at + 16 * i, 10, 'Kind::Text', models))
    return out
