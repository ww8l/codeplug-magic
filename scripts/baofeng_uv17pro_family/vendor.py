"""Vendor overrides of CHIRP classes shared by gen_settings.py and chirp_oracle.py."""

# Where Baofeng's own programmer overrides CHIRP (docs/radios/baofeng-uv17pro-family.md,
# "Baofeng's programmers"): the T6UV programmer gives the UV-25 three power
# levels, as its manual does, stored as the 5RM's are (High 0, Low 1, Medium 2).
# Tim, 2026-12-04: follow Baofeng. Both gen_settings.py and chirp_oracle.py
# take CHIRP's class through this, so the schema and the oracle agree.
def vendor_class(m, name):
    cls = getattr(m, name)
    if name == 'UV25':
        return type('UV25', (cls,), {'POWER_LEVELS': m.BF5RM.POWER_LEVELS})
    return cls
