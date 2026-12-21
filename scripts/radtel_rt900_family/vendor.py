"""Where Radtel's own programmers overrule CHIRP for the RT-900 family (#168).

Shared by gen_settings.py and chirp_oracle.py. Read out of RT900_999_EnCPS
v1.0.2, RT910_EnCPS v1.0.3 and RT-920_EnCPS v1.2.4 (.NET; their own pack and
unpack routines and option lists), Radtel's published RT-900 firmware source
(2025-03-05) and the GS-10B manual. Evidence: docs/radios/radtel-rt900-family.md.
"""

RT900S = ('radtel_rt900', 'radtel_rt900bt')
RT910S = ('radtel_rt910', 'radtel_rt910bt')
RADTEL = RT900S + RT910S + ('radtel_rt920',)
ALL = RADTEL + ('radioddity_gs10b', 'bajeton_bj7800')

# (keys, models, why): settings CHIRP offers that are not emitted.
WITHHELD = [
    (('opmode_radio_mode',), ALL,
     'a hidden mode that unlocks transmit bands; never written by this app'),
    (('settings_noise_reduction',),
     ('radtel_rt900bt', 'radtel_rt920', 'radioddity_gs10b', 'bajeton_bj7800'),
     'CHIRP writes 0x9031, Radtel\'s RT-900 and RT-920 programmers 0x9032'),
    (('settings_single_mode',), ('radtel_rt920',),
     'CHIRP calls 0x9024 Single Mode, Radtel\'s RT-920 programmer Remote Kill'),
    (('stepfreq_am',), ('radtel_rt920', 'bajeton_bj7800'),
     'CHIRP lists 1/5/9/10/100K, Radtel 1/5/10/100K: the indexes disagree'),
]


def withheld(model):
    return {k: why for keys, models, why in WITHHELD if model in models for k in keys}


TOT_VENDOR = ['Off', '30 seconds', '60 seconds', '120 seconds', '240 seconds', '480 seconds']


def options(model, key, opts):
    """[(label, CHIRP option)] to offer: relabelled or cut where Radtel differs."""
    pairs = [(o, o) for o in opts]
    if key == 'settings_tot':
        if model in RT900S + ('radioddity_gs10b',):
            return list(zip(TOT_VENDOR, opts))
        return [(o if o == 'Off' else o[:-1] + ' seconds', o) for o in opts]
    if key == 'settings_language' and model in RT910S + ('radtel_rt920',):
        return list(zip(['English', 'Russian'], opts))
    if key.startswith('settings_skey'):
        # Option 5 is SOS to CHIRP and Torch to Radtel's RT-900 programmer, and
        # CHIRP's Flashlight 6 has no counterpart: neither is offered.
        if model == 'radtel_rt900':
            return pairs[:5]
        if model == 'radtel_rt900bt':
            return pairs[:5] + pairs[6:]
        # The GS-10B manual's list ends SOS, PTT B; CHIRP's 6 and 7 differ.
        if model == 'radioddity_gs10b':
            return pairs[:6]
    return pairs


# Radtel's programmers read and write these; CHIRP does not offer them.
# key, label, type, options, at, len, rust kind, models
ONOFF = 'Kind::Choice { mask: 0xFF, values: &[0x00, 0x01] }'
EXTRA = [
    ('settings_am_mode', 'AM Mode', 'boolean', None, 0x9030, 1, ONOFF, RT910S),
    ('settings_mic_gain', 'Mic Gain', 'select', ['Low', 'Middle', 'High'], 0x9032, 1,
     'Kind::Choice { mask: 0xFF, values: &[0x00, 0x01, 0x02] }', RT910S),
    ('settings_weather', 'Weather Channel', 'select', [str(n) for n in range(1, 11)], 0x9027, 1,
     'Kind::Choice { mask: 0xFF, values: &[' + ', '.join(f'0x{n:02X}' for n in range(10)) + '] }',
     ('radtel_rt920',)),
    ('dtmf_ani', 'Own DTMF ID', 'text', None, 0xA000, 5, 'Kind::Dtmf', RADTEL),
    ('dtmf_pttid', 'Own DTMF ID Sent On', 'select', ['Off', 'BOT', 'EOT', 'Both'], 0xA006, 1,
     'Kind::Choice { mask: 0xFF, values: &[0x00, 0x01, 0x02, 0x03] }', RADTEL),
]
