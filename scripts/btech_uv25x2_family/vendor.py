"""What the makers' own programmers and manuals say beyond, or against, CHIRP for
the BTECH UV-25X2 / QYT KT8900 family (#168).

Shared by gen_settings.py and chirp_oracle.py. Measured in a Windows VM from
BTECH's Gen 1 and Gen 2 programmers, QYT's KT8900 and four-band programmers and
the JT-6188 programmer (the MINI-8900's twin): each settings byte was given a
binary code across a set of save files, and every control on their settings
forms read back. On both maps a setting's address is 0xE00 plus its menu number
in the manual, for every menu that both sources have. Evidence:
docs/radios/btech-uv25x2-family.md.
"""

GEN1 = ('btech_uv25x2', 'btech_uv25x4', 'btech_uv50x2')
GEN2 = ('btech_uv25x2g2', 'btech_uv25x4g2', 'btech_uv50x2g2')
BTECH = GEN1 + GEN2
QYT_COLOR = ('qyt_kt7900d', 'qyt_kt8900d')
COLOR = BTECH + QYT_COLOR
MONO = ('qyt_kt8900', 'waccom_mini8900')
ALL = COLOR + MONO

# (test on the CHIRP name, models, why): settings CHIRP offers that are not emitted.
WITHHELD = [
    (lambda n: n.startswith(('ranges.', 'fingerprint.')), ALL,
     'the band limits and the model fingerprint: never written by this app'),
    (lambda n: n in ('dtmf_settings.txdisable', 'dtmf_settings.rxdisable'), ALL,
     'the stunned / killed state: set, it silences the radio'),
    (lambda n: n == 'settings.emctp', BTECH,
     'CHIRP stores Off, Alarm, ANI, Both as 0-3; BTECH\'s programmers Alarm, ANI, Both as 0-2'),
    (lambda n: n.startswith('vfo.') and n.endswith('.step'), MONO,
     'CHIRP stores 2.5 kHz as 0; both makers\' programmers have no 2.5 and store 5 kHz as 0'),
    (lambda n: '5tone' in n or '2tone' in n, ALL,
     'the 5-tone and 2-tone paging tables: kept in every backup, not offered'),
]


def withheld(model, name):
    return next((why for test, models, why in WITHHELD if model in models and test(name)), None)


def options(model, key, opts):
    """[(label, CHIRP option)] to offer: CHIRP's options in this app's wording."""
    if key == 'settings.rptdl':
        # CHIRP's "1 ms" to "10 ms" cannot be milliseconds, and neither the manuals
        # nor the programmers give the step.
        return [(o.removesuffix(' ms'), o) for o in opts]
    if key.endswith('.spmute'):
        return list(zip(['Tone', 'Tone and signal', 'Tone or signal'], opts))
    if key.endswith('.optsig'):
        return list(zip(['Off', 'DTMF', '2-tone', '5-tone'], opts))
    if key == 'settings.pttid':
        return list(zip(['Off', 'Start', 'End', 'Both'], opts))
    if key == 'settings.screv':
        return list(zip(['Time', 'Carrier', 'Search'], opts))
    if key == 'settings.emctp':
        return list(zip(['Alarm Sound', 'ANI', 'Both'], opts))
    if key == 'settings.scmode':
        return list(zip(['Off', 'PTT', 'Memory', 'Power On'], opts))
    out = []
    for o in opts:
        l = str(o)
        if l == 'OFF':
            l = 'Off'
        elif l.endswith(' sec'):
            l += 'onds'
        elif l == '1 seconds':
            l = '1 second'
        elif key.endswith('.step'):
            l += ' kHz'
        out.append((l, o))
    return out


def choice(*values):
    return 'Kind::Choice { mask: 0x%02X, values: &[%s] }' % (
        values[0], ', '.join('0x%02X' % v for v in values[1:]))


ONOFF = choice(0xFF, 0, 1)


def seconds(n):
    return ['Off', '1 second'] + ['%d seconds' % i for i in range(2, n + 1)]



# The programmers read and write these; CHIRP does not offer them, or offers
# less. key, label, type, options, at, len, rust kind, models
EXTRA = [
    ('settings.bcl', 'Busy Channel Lockout', 'boolean', None, 0xE0F, 1, ONOFF, ALL),
    ('settings.scadd', 'Add to Scan', 'boolean', None, 0xE10, 1, ONOFF, ALL),
    # Menu 4 on Gen 2, 32 on the QYT colour radios, 31 on the mono ones.
    ('settings.autolk4', 'Auto Keypad Lock', 'boolean', None, 0xE04, 1, ONOFF, GEN2),
    ('settings.autolk', 'Auto Keypad Lock', 'boolean', None, 0xE20, 1, ONOFF, QYT_COLOR),
    ('settings.autolk', 'Auto Keypad Lock', 'boolean', None, 0xE1F, 1, ONOFF, MONO),
    # Menu 25 on the QYT color radios is left to CHIRP: QYT's programmer calls it a
    # ring time of 0-10 seconds, but owners report SIG-BP, off / on, in the radio's
    # own menu, as its manual prints (CHIRP issue 4269).
    # Menus 44-47. CHIRP offers them on BTECH's mono radios; QYT's KT8900 programmer
    # has them too, and the JT-6188 programmer (the MINI-8900's) does not.
    ('settings.tdrab', 'TDR Return Time', 'select', seconds(50), 0xE2C, 1,
     choice(0xFF, *range(51)), ('qyt_kt8900',)),
    ('settings.ste', 'Squelch Tail Elimination', 'boolean', None, 0xE2D, 1, ONOFF, ('qyt_kt8900',)),
    ('settings.rpste', 'Repeater Tail Elimination', 'select', seconds(10), 0xE2E, 1,
     choice(0xFF, *range(11)), ('qyt_kt8900',)),
    ('settings.rptdl', 'Repeater Tail Delay', 'select', ['Off'] + [str(i) for i in range(1, 11)], 0xE2F, 1,
     choice(0xFF, *range(11)), ('qyt_kt8900',)),
    ('settings2.menuen', 'Menu Allowed', 'boolean', None, 0xE84, 1, choice(0x01, 0, 0x01), BTECH),
    ('settings2.reseten', 'Reset Allowed', 'boolean', None, 0xE84, 1, choice(0x02, 0, 0x02), BTECH),
    ('settings2.vfomren', 'VFO / Channel Switch Allowed', 'boolean', None, 0xE84, 1,
     choice(0x08, 0, 0x08), BTECH),
    ('settings2.fmen', 'FM Radio Allowed', 'boolean', None, 0xE84, 1, choice(0x80, 0, 0x80), BTECH),
    ('dtmf.ani', 'Own ANI ID', 'text', None, 0xED0, 5, 'Kind::Dtmf', ALL),
    ('dtmf.bot', 'Code Sent on PTT Press', 'text', None, 0xEE0, 6, 'Kind::Dtmf', ALL),
    ('dtmf.eot', 'Code Sent on PTT Release', 'text', None, 0xEF0, 6, 'Kind::Dtmf', ALL),
]
def chirp_misreads(key, raw):
    """A stored value CHIRP shows as another. Its decoder reset time runs to 20 s on
    the color radios, and anything past 10 s comes up as "8000 ms"; BTECH's and
    QYT's programmers show the 16 s in the Gen 2 test images as 16 s."""
    return key == 'dtmf_settings.resettime' and raw > 0x63


# One CHIRP name that stores other values on other models: the QYT list has no
# M+A+B+D, so three of its labels sit one lower.
def key(model, name):
    return 'settings.tmr15' if name == 'settings.tmr' and model in QYT_COLOR else name


# CHIRP names EXTRA replaces on some models.
REPLACED = {}


def vfo_tones(model):
    """The VFO records' tone words: CHIRP maps them and offers no setting. Every
    programmer shows them, receive first, in a memory's own coding."""
    for i, letter in enumerate('abcd' if model in COLOR else 'ab'):
        for j, (tail, label) in enumerate((('rxtone', 'RX Tone'), ('txtone', 'TX Tone'))):
            yield f'vfo.{letter}.{tail}', f'VFO {letter.upper()} {label}', 0xF10 + 0x20 * i + 2 * j
