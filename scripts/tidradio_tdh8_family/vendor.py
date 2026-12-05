"""Vendor overrides of CHIRP classes shared by gen_settings.py and chirp_oracle.py.

Where Radtel's own RT-730 programmer (RT-730_setup231113, from radtels.com's
software page; docs/radios/tidradio-tdh8-family.md, "Radtel's programmer")
disagrees with CHIRP's `RT730`, the app follows Radtel. Each row below was
measured in that programmer, one control changed per save, the saved file
diffed:

  * FM work mode (0x0CAA bit 7): Radtel stores CH as 0 and VFO as 1; CHIRP's
    list says the reverse. Same bit, labels swapped.
  * FM receive (0x0CAA bit 3): Radtel calls a set bit "Forbid Receive"; CHIRP
    calls it "Allow Receive". Same bit, meaning inverted.
  * FM channel (0x0CAE): Radtel offers channels 1-25 stored as 0-24; CHIRP
    offers "0".."25", one past the last preset. Same bytes, labels shifted.
  * Priority TX (0x0CA8 bit 0, Edit 0 / Busy 1): Radtel's programmer has it,
    as does the manual (menu 30, TX-SEL); CHIRP's map marks the bit unused.

TIDRADIO's own programmer for the 2nd-generation TD-H8 HAM
(TIDRADIO_H8(HAM)_setup230912, a dealer's copy; docs, "TIDRADIO's
programmer") was measured the same way. Where it disagrees with CHIRP's
`TDH8_HAM`, the app follows TIDRADIO:

  * FM work mode (0x0CAA bit 7) and FM receive (bit 3): as on the RT-730, CH is
    0 and VFO 1, and a set bit is "Forbid Receive". FM channel is NOT the
    RT-730's case: TIDRADIO stores channels 1-25 as 1-25, so CHIRP's labels are
    right (CHIRP also offers a "0" TIDRADIO does not; kept).
  * Power-On Display (0x0CAB bits 7-6): TIDRADIO calls 0 "Full", CHIRP "Off".
  * VFO A step (0x0CB0 bits 7-4): TIDRADIO's one step control adds 50.00K,
    stored 6 (measured, as was 12.50K = 4); CHIRP stops at 25.0. Its list is
    otherwise CHIRP's. VFO B's step is not in TIDRADIO's programmer and keeps
    CHIRP's list.
  * Power save (0x0CB4): TIDRADIO's list, like the manual's, stops at 1:4
    (stored 4, measured); CHIRP adds 1:8. The HAM's list drops it, which keeps
    the other options' values, so the shared table is unchanged.
  * Time-Out Timer (0x0CB2, OFF/30S..210S stored 0-7; OFF, 30S and 210S
    measured) and Language (0x0CB3 bit 1 alone: TIDRADIO shows a byte of 1 as
    Chinese and 3 as English): TIDRADIO's programmer has both; CHIRP offers
    neither on the TD-H8.

Only `TDH8_HAM` takes all of these. TIDRADIO's programmers for the plain TD-H8
and the 3rd Gen are sent by email only and have not been run.

The FM radio's work mode and receive labels alone are carried to the plain
TD-H8 and both 3rd Gen models (Tim, 2026-12-04). This is NOT measured on
them: two vendor programmers, Radtel's and TIDRADIO's, measured independently,
both contradict CHIRP's labels on the same bits, and all of these classes run
CHIRP's one FM settings code. Nothing else is carried over.

Both scripts take CHIRP's class through `vendor_class`, so the schema the
generator emits and the bytes the oracle compares agree.
"""
from chirp.settings import RadioSetting, RadioSettingGroup, RadioSettingValueList

PRITX_AT = 0x0CA8  # image offset (the image starts with the 8-byte ident)

TOT_AT = 0x0CB2
LANG_AT = 0x0CB3
LANG_BIT = 0x02

# Labels the schema shows where CHIRP's are wrong for the model.
RT730_LABEL = {'fmrec': 'Forbid FM Radio Receive', 'pritx': 'Priority TX'}
FM_LABEL = {'fmrec': 'Forbid FM Radio Receive'}
TDH8_HAM_LABEL = {'fmrec': 'Forbid FM Radio Receive', 'tot': 'Time-Out Timer',
                  'lang': 'Language'}


def _replace(group, name, make):
    """Swap the setting called `name`, wherever it sits, for make(old)."""
    if not hasattr(group, '_elements'):  # the top-level RadioSettings list
        return any(_replace(g, name, make) for g in group)
    for key, el in list(group._elements.items()):
        if isinstance(el, RadioSetting) and el.get_name() == name:
            group._elements[key] = make(el)
            return True
        if isinstance(el, RadioSettingGroup) and not isinstance(el, RadioSetting):
            if _replace(el, name, make):
                return True
    return False


def _flatten(settings):
    for el in settings:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from _flatten(el)


def _fm_work_mode(top, s):
    _replace(top, 'fmworkmode', lambda old: RadioSetting(
        'fmworkmode', old.get_shortname(),
        RadioSettingValueList(['CH', 'VFO'], current_index=int(s.fmworkmode))))


def vendor_class(m, name):
    cls = getattr(m, name)
    if name == 'TDH8_HAM':
        return _tdh8_ham(cls)
    if name in ('TDH8', 'TDH8_3rd_Gen', 'TDH8_3rd_Gen_HAM'):
        return _fm_only(cls)
    if name != 'RT730':
        return cls

    class RT730(cls):
        VENDOR_LABEL = RT730_LABEL

        def get_settings(self):
            top = super().get_settings()
            s = self._memobj.settings
            _fm_work_mode(top, s)
            _replace(top, 'fmroad', lambda old: RadioSetting(
                'fmroad', old.get_shortname(),
                RadioSettingValueList([str(i) for i in range(1, 26)],
                                      current_index=min(int(s.fmroad), 24))))
            first = next(iter(top))
            first.append(RadioSetting(
                'pritx', 'Priority TX',
                RadioSettingValueList(['Edit', 'Busy'],
                                      current_index=self._mmap[PRITX_AT][0] & 1)))
            return top

        def set_settings(self, settings):
            rest = []
            for el in _flatten(settings):
                if el.get_name() == 'pritx':
                    old = self._mmap[PRITX_AT][0]
                    self._mmap[PRITX_AT] = bytes([(old & 0xFE) | int(el.value)])
                else:
                    rest.append(el)
            super().set_settings(rest)

    return RT730


def _tdh8_ham(cls):
    class TDH8_HAM(cls):
        VENDOR_LABEL = TDH8_HAM_LABEL

        def get_settings(self):
            top = super().get_settings()
            s = self._memobj.settings
            _fm_work_mode(top, s)
            _replace(top, 'ponmsg', lambda old: RadioSetting(
                'ponmsg', old.get_shortname(),
                RadioSettingValueList(['Full', 'Msg', 'Icon'],
                                      current_index=min(int(s.ponmsg), 2))))
            _replace(top, 'astep', lambda old: RadioSetting(
                'astep', old.get_shortname(),
                RadioSettingValueList(list(old.value.get_options()) + ['50.0'],
                                      current_index=min(int(s.astep), 6))))
            _replace(top, 'save', lambda old: RadioSetting(
                'save', old.get_shortname(),
                RadioSettingValueList(list(old.value.get_options())[:5],
                                      current_index=min(int(s.save), 4))))
            first = next(iter(top))
            first.append(RadioSetting(
                'tot', 'Time-Out Timer',
                RadioSettingValueList(['OFF', '30S', '60S', '90S', '120S', '150S', '180S', '210S'],
                                      current_index=min(self._mmap[TOT_AT][0], 7))))
            first.append(RadioSetting(
                'lang', 'Language',
                RadioSettingValueList(['Chinese', 'English'],
                                      current_index=int(bool(self._mmap[LANG_AT][0] & LANG_BIT)))))
            return top

        def set_settings(self, settings):
            rest = []
            for el in _flatten(settings):
                if el.get_name() == 'tot':
                    self._mmap[TOT_AT] = bytes([int(el.value)])
                elif el.get_name() == 'lang':
                    old = self._mmap[LANG_AT][0]
                    self._mmap[LANG_AT] = bytes([(old & ~LANG_BIT & 0xFF) | (LANG_BIT * int(el.value))])
                else:
                    rest.append(el)
            super().set_settings(rest)

    return TDH8_HAM


def _fm_only(cls):
    """The FM radio's work mode and receive labels, and nothing else."""
    class FmFixed(cls):
        VENDOR_LABEL = FM_LABEL

        def get_settings(self):
            top = super().get_settings()
            _fm_work_mode(top, self._memobj.settings)
            return top

    FmFixed.__name__ = cls.__name__
    return FmFixed
