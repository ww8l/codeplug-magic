"""CHIRP oracle for the FT5D's siblings, FT-1D / FT2D / FT3D (#168), FT5D as control.

For each model directory the Rust harness (`yaesu_ft5d::oracle`) wrote:
  1. read ours_mem.img (our export of a 12-row matrix in two banks, put back
     into CHIRP's clone coordinates) through CHIRP's get_memory and bank model,
     and compare every memory, every empty slot and both banks by value;
  2. have CHIRP set the same memories and banks into base.img itself and diff
     the memory, flag and bank regions byte by byte against ours, by field —
     informational: where the FT5D control differs the same way, the
     difference is our hardware-verified encoder against CHIRP's, not a port;
  3. decode base.img's settings through CHIRP and compare with our decode;
  4. apply every value in spec.json through CHIRP's own set_settings on
     base.img and diff the WHOLE image against ours_set.img, then read
     ours_set.img back through CHIRP and compare each value.

    CHIRP_SRC=<a CHIRP checkout> python3.12 -I chirp_oracle.py <oracle-dir> [model_key ...]

Evidence in docs/radios/yaesu-ft3d-family.md was taken at CHIRP b63b38d1.
Proves the port matches CHIRP, nothing about the radios.
"""
import json, os, sys
CHIRP_SRC = os.environ.get('CHIRP_SRC') or sys.exit('set CHIRP_SRC to a CHIRP checkout')
sys.path.insert(0, CHIRP_SRC)
import builtins; builtins._ = lambda s: s
import logging; logging.disable(logging.CRITICAL)
from chirp import memmap, chirp_common
from chirp.settings import (RadioSetting, RadioSettingValueList, RadioSettingValueBoolean,
                            RadioSettingValueInteger)
from chirp.drivers import ft1d, ft2d

HEADER = 10
# Where we disagree with CHIRP on purpose, and the source that says so. Counted
# and printed, never failed: CHIRP is one source, not the radio.
KNOWN = {
    ('yaesu_ft2d', 'scan-settings-lcd-contrast'):
        "ADMS-8 stores a whole byte, Level 1 = 19; CHIRP reads a 4-bit field",
    ('yaesu_ft1d', 'scan-settings-lcd-contrast'):
        "ADMS-6 stores a whole byte, Level 1 = 17; CHIRP reads a 4-bit field",
    ('yaesu_ft5d', 'scan-settings-lcd-contrast'):
        "the FT5D table stores the level - 1, CHIRP the level; unresolved, FT5D only",
    ('yaesu_ft2d', 'digital-settings-rx-dg-id'):
        "ADMS-8 reads/writes FT2D DG-ID RX at Digital+186, CHIRP at +184",
    ('yaesu_ft2d', 'digital-settings-tx-dg-id'):
        "ADMS-8 reads/writes FT2D DG-ID TX at Digital+187, CHIRP at +185",
    ('yaesu_ft3d', 'digital-settings-vw-mode'):
        "ADMS-11 reads/writes FT3D DIG VW as the whole byte Digital+188 (0 = ON), CHIRP bit 0 of +186",
}
# Bytes ours writes for a KNOWN field above, where CHIRP has no field: left out
# of the whole-image diff (CHIRP never applied that field, so they differ by
# construction).
KNOWN_BYTES = {
    'yaesu_ft2d': [0xCF7A, 0xCF7B],
    'yaesu_ft3d': [0xCF7C],
}

def _tz(i):
    m = -780 + 30 * i
    return '%s%02d:%02d' % ('-' if m <= 0 else '+', abs(m) // 60, abs(m) % 60)


# Labels CHIRP gets wrong, where all three of Yaesu's programmers (ADMS-6, -8,
# -11) agree with each other: our label -> the raw index both sides store.
# Compared by that index, so the byte is still checked against CHIRP.
VENDOR_INDEX = {
    'aprs-set-time-manually': {'GPS': 0, 'manual': 1}.get,       # ADMS 0 AUTO, 1 MANUAL
    'aprs-timezone': {_tz(i): i for i in range(53)}.get,         # ADMS UTC-13:00..+13:00
    'digital-settings-ams-tx-mode': {'TX Auto': 0, 'TX FM': 2, 'TX DIGITAL': 3}.get,
    'opening-message-flag': {'Off': 0, 'DC': 1, 'Message': 2, 'Callsign': 3}.get,
}
VENDOR_WHY = {
    'aprs-set-time-manually': "ADMS-6/-8/-11 read bit 7 as 0 = AUTO (GPS), 1 = MANUAL; CHIRP's list is reversed",
    'aprs-timezone': "ADMS-6/-8/-11 list UTC-13:00..+13:00 in plain half hours; CHIRP's half-hour labels are swapped",
    'digital-settings-ams-tx-mode': "ADMS-8 and ADMS-11 store TX FM = 2, TX DN = 3; CHIRP calls 1 'TX DIGITAL' (ADMS-8's MANUAL)",
    'opening-message-flag': "ADMS-8 and the FT2D manual call option 3 CALLSIGN; CHIRP calls it 'Normal'",
}
# A VENDOR_INDEX field a model keeps CHIRP's labels for, because no Yaesu
# programmer covers it on that model: compared with CHIRP as is.
CHIRP_LABELS = {
    ('yaesu_ft1d', 'digital-settings-ams-tx-mode'),  # ADMS-6 never reads Digital+178
}


def vendor(key, k):
    return k in VENDOR_INDEX and (key, k) not in CHIRP_LABELS


# Ours, at a byte CHIRP has no field for: never applied through CHIRP, its byte
# left out of the whole-image diff. ADMS reads aprs + 24 as the position select.
VENDOR_ONLY = {'aprs-selected-position': 0xBED8}


def vendor_same(k, ours, s):
    # A raw number is a value our table has no label for: compare it as is.
    idx = int(ours) if str(ours).isdigit() else VENDOR_INDEX[k](ours)
    v = s.value
    return idx is not None and v.get_options().index(v.get_value()) == idx


# Encode differences from CHIRP that the radio's own file settles in our favour.
KNOWN_ENCODE = {
    ('yaesu_ft1d', 'bank names'):
        "CHIRP pads FT-1D bank names with its space code (0x24); the FT-1D's own "
        "backup pads its factory names with 0xFF, as we do",
}
MEM, FLAG, BANK, BANK_INFO = 0x2D4A, 0x280A, 0x154A, 0x0EFE   # clone coordinates
MEM_LEN, SLOTS = 32, 900
RECORD_FIELDS = {0: 'byte0 (band nibble / mode_alt)', 1: 'mode/duplex/tune_step',
                 5: 'power/digmode/tone_mode', 6: 'charsetbits', 7: 'charsetbits',
                 0x1B: 'tone', 0x1C: 'dcs', 0x1D: 'unknown7 (+0x1D..1E)', 0x1E: 'unknown7 (+0x1D..1E)',
                 0x1F: 'att/autostep/automode'}


def cls_for(name):
    return getattr(ft2d, name, None) or getattr(ft1d, name)


def radio(cls, img):
    r = cls(None)
    r._mmap = memmap.MemoryMapBytes(bytes(img))
    r.process_mmap()
    return r


def walk(group):
    for el in group:
        if isinstance(el, RadioSetting):
            yield el
        else:
            yield from walk(el)


def norm(name):
    return name.lower().replace('.', '-').replace('_', '-')


def tx_of(m):
    if m.duplex == '+':
        return m.freq + m.offset
    if m.duplex == '-':
        return m.freq - m.offset
    if m.duplex == 'split':
        return m.offset
    return None


def read(d, n):
    return open(os.path.join(d, n), 'rb').read()


def memories(d, cls, spec):
    r = radio(cls, read(d, 'ours_mem.img'))
    bad = 0
    for i, w in enumerate(spec['matrix'], 1):
        m = r.get_memory(i)
        tone = m.rtone if m.tmode == 'Tone' else m.ctone if m.tmode == 'TSQL' else 88.5
        got = {'name': m.name.rstrip(), 'freq': m.freq, 'tx': tx_of(m), 'tmode': m.tmode,
               'tone': tone, 'dtcs': m.dtcs if m.tmode == 'DTCS' else 23,
               'mode': m.mode, 'power': str(m.power)}
        if m.empty or got != w:
            bad += 1
            print(f"  mem {i}: CHIRP reads {'EMPTY ' if m.empty else ''}{got}\n          want {w}")
    live = [n for n in range(len(spec['matrix']) + 1, SLOTS + 1) if not r.get_memory(n).empty]
    if live:
        bad += 1
        print(f"  slots past the matrix not empty: {live[:10]}")
    bm = r.get_bank_model()
    banks = bm.get_mappings()
    for k, (name, members) in enumerate(spec['banks']):
        b = banks[k]
        got = sorted(m.number for m in bm.get_mapping_memories(b))
        if b.get_name().rstrip() != name or got != members:
            bad += 1
            print(f"  bank {k + 1}: CHIRP reads {b.get_name()!r} {got}, want {name!r} {members}")
    for k in range(len(spec['banks']), len(banks)):
        if bm.get_mapping_memories(banks[k]):
            bad += 1
            print(f"  bank {k + 1} should be empty")
    return len(spec['matrix']), bad


def chirp_encode_diff(d, cls, spec):
    """CHIRP sets the same memories; diff record/flag/bank regions, by field."""
    base, ours = read(d, 'base.img'), read(d, 'ours_mem.img')
    r = radio(cls, base)
    levels = {str(p): p for p in r.get_features().valid_power_levels}
    for n in range(1, SLOTS + 1):
        m = chirp_common.Memory()
        m.number = n
        if n > len(spec['matrix']):
            m.empty = True
        else:
            w = spec['matrix'][n - 1]
            m.name, m.freq = w['name'], w['freq']
            if w['tx'] is None:
                m.duplex, m.offset = '', 0
            elif abs(w['tx'] - w['freq']) > 70_000_000:
                m.duplex, m.offset = 'split', w['tx']
            else:
                m.duplex = '+' if w['tx'] > w['freq'] else '-'
                m.offset = abs(w['tx'] - w['freq'])
            m.tmode = w['tmode']
            m.rtone = m.ctone = w['tone']
            m.dtcs = w['dtcs']
            m.mode = w['mode']
            m.power = levels[w['power']]
            m.tuning_step = 5.0
        r.set_memory(m)
    bm = r.get_bank_model()
    banks = bm.get_mappings()
    for k, (name, members) in enumerate(spec['banks']):
        banks[k].set_name(name)
        for n in members:
            bm.add_memory_to_mapping(r.get_memory(n), banks[k])
    theirs = r.get_mmap().get_packed()
    by_field = {}
    # Empty slots: we fill a wiped record with 0xFF (what the FT5D's own
    # backups hold), CHIRP with 0x00 — the flag byte is what hides them, and
    # step 1 already proved CHIRP reads every one as empty. Compare only the
    # programmed records.
    used = len(spec['matrix'])
    for region, lo, hi in (('records', MEM, MEM + used * MEM_LEN), ('flags', FLAG, FLAG + SLOTS),
                           ('banks', BANK, BANK + 24 * 200), ('bank names', BANK_INFO, BANK_INFO + 24 * 18)):
        for i in range(lo, hi):
            if ours[i] != theirs[i]:
                if region == 'records':
                    slot, off = divmod(i - MEM, MEM_LEN)
                    key = f"record {RECORD_FIELDS.get(off, f'+0x{off:02X}')}"
                else:
                    slot, key = None, region
                by_field.setdefault(key, []).append((i, slot, ours[i], theirs[i]))
    if not by_field:
        print("  CHIRP's own encode: identical in records, flags, banks and bank names")
    for key, hits in sorted(by_field.items()):
        slots = sorted({h[1] + 1 for h in hits if h[1] is not None})
        eg = ', '.join(f"0x{i - HEADER:05X} ours {a:02X} chirp {b:02X}" for i, _, a, b in hits[:3])
        print(f"  CHIRP's own encode differs, {key}: {len(hits)} bytes"
              f"{' slots ' + str(slots[:12]) if slots else ''} — e.g. {eg}")
    return by_field


def value_of(s):
    v = s.value
    if isinstance(v, RadioSettingValueBoolean):
        return bool(v.get_value())
    if isinstance(v, RadioSettingValueInteger):
        return int(v.get_value())
    if isinstance(v, RadioSettingValueList):
        return str(v.get_value())
    return str(v.get_value()).rstrip()


def same(ours, s):
    """Our form value against a CHIRP setting. A CHIRP list our schema exposes
    as a number (SSID, the selected-slot pickers) compares by index."""
    v = s.value
    if isinstance(v, RadioSettingValueList) and isinstance(ours, int) and not isinstance(ours, bool):
        return v.get_options().index(v.get_value()) == ours
    theirs = value_of(s)
    if isinstance(theirs, bool) or isinstance(ours, bool):
        return bool(ours) == bool(theirs)
    return str(ours).rstrip() == str(theirs).rstrip()


def set_from(s, val):
    v = s.value
    if isinstance(v, RadioSettingValueBoolean):
        v.set_value(bool(val))
    elif isinstance(v, RadioSettingValueInteger):
        v.set_value(int(val))
    elif isinstance(v, RadioSettingValueList) and isinstance(val, int) and not isinstance(val, bool):
        v.set_value(v.get_options()[val])
    else:
        v.set_value(str(val))


def settings(d, key, cls, spec):
    bad, known = 0, []
    # 3. anchor: our decode of the radio-authored base against CHIRP's.
    r = radio(cls, read(d, 'base.img'))
    by_key = {norm(s.get_name()): s for s in walk(r.get_settings())}
    ours_keys = set(spec['settings'])
    missing = sorted(k for k in ours_keys if k not in by_key)
    anchor_bad = []
    for k, v in spec['decoded_base'].items():
        if k in VENDOR_ONLY:
            continue
        if vendor(key, k) and k in by_key:
            if vendor_same(k, v, by_key[k]):
                if not same(v, by_key[k]):
                    known.append(f"anchor {k}: same byte, ours {v!r} chirp {value_of(by_key[k])!r} — {VENDOR_WHY[k]}")
            else:
                anchor_bad.append(k)
                print(f"  anchor {k}: ours {v!r} chirp {value_of(by_key[k])!r} (by index)")
            continue
        if k in by_key and not same(v, by_key[k]):
            if (key, k) in KNOWN:
                known.append(f"anchor {k}: ours {v!r} chirp {value_of(by_key[k])!r} — {KNOWN[(key, k)]}")
            else:
                anchor_bad.append(k)
                print(f"  anchor {k}: ours {v!r} chirp {value_of(by_key[k])!r}")
    bad += len(anchor_bad) + len(missing)
    if missing:
        print(f"  ours, not offered by CHIRP for this model: {missing}")
    # 4. CHIRP applies the same values; whole-image diff.
    changed = []
    for k, val in spec['settings'].items():
        s = by_key.get(k)
        if s is None or (key, k) in KNOWN or k in VENDOR_ONLY:
            continue
        if vendor(key, k):
            s.value.set_value(s.value.get_options()[VENDOR_INDEX[k](val)])
            changed.append(s)
            continue
        set_from(s, val)
        changed.append(s)
    r.set_settings(changed)
    theirs, ours = r.get_mmap().get_packed(), read(d, 'ours_set.img')
    # A KNOWN field was not applied through CHIRP, so its own byte differs by
    # construction: leave that byte out of the diff.
    skip = {HEADER + int(x) for x in spec.get('known_bytes', {}).values()}
    skip |= {HEADER + at for at in KNOWN_BYTES.get(key, [])}
    for k, at in VENDOR_ONLY.items():
        if k in spec['settings']:
            skip.add(HEADER + at)
            known.append(f"{k}: written at body 0x{at:04X}, which CHIRP has no field for — ADMS-6/-8/-11's position select; "
                         f"CHIRP's own field at 0x{at + 2:04X} is ADMS's beacon-status TX rate")
    if spec.get('checksum_in_body') is not None:
        skip |= {HEADER + spec['checksum_in_body'] + k for k in range(4)}
    # Text fields: we keep the pad byte the radio's own file used (space or
    # 0xFF) and CHIRP imposes its own; a difference that is pad against pad is
    # that policy, not a wrong character.
    pads = set()
    for at, n in spec.get('text_fields', {}).values():
        pads |= {HEADER + at + k for k in range(n)}
    padding = [i for i in range(len(ours)) if i in pads and ours[i] != theirs[i]
               and {ours[i], theirs[i]} <= {0x20, 0xFF}]
    if padding:
        known.append(f"{len(padding)} text pad bytes (ours keeps the file's own pad, CHIRP imposes its own)")
    skip |= set(padding)
    out = [i for i in range(len(ours)) if ours[i] != theirs[i] and i not in skip]
    if out:
        bad += len(out)
        print(f"  settings image: {len(out)} bytes differ")
        for i in out[:12]:
            print(f"    body 0x{i - HEADER:05X} ours {ours[i]:02X} chirp {theirs[i]:02X}")
    # Read ours back through CHIRP.
    rb = radio(cls, ours)
    back = {norm(s.get_name()): s for s in walk(rb.get_settings())}
    rbad = []
    for k, v in spec['settings'].items():
        if k in VENDOR_ONLY:
            continue
        if vendor(key, k) and k in back:
            if not vendor_same(k, v, back[k]):
                rbad.append(k)
                print(f"  readback {k}: wrote {v!r}, CHIRP reads {value_of(back[k])!r} (by index)")
            continue
        if k in back and not same(v, back[k]):
            if (key, k) in KNOWN:
                known.append(f"readback {k}: wrote {v!r}, CHIRP reads {value_of(back[k])!r} — {KNOWN[(key, k)]}")
            else:
                rbad.append(k)
                print(f"  readback {k}: wrote {v!r}, CHIRP reads {value_of(back[k])!r}")
    bad += len(rbad)
    for line in known:
        print(f"  known: {line}")
    chirp_only = sorted(k for k in by_key if k not in ours_keys)
    return len(changed), len(anchor_bad), chirp_only, bad


def main():
    d = sys.argv[1]
    every = ['yaesu_ft1d', 'yaesu_ft2d', 'yaesu_ft3d', 'yaesu_ft5d']
    keys = sys.argv[2:] or every
    absent = [k for k in keys if not os.path.isfile(os.path.join(d, k, 'spec.json'))]
    if absent:
        sys.exit(f"RESULT: nothing to compare for {absent} in {d} "
                 "(run the Rust half first: YAESU_FT_OUT=… cargo test … oracle -- --ignored)")
    total = 0
    encode = {}
    for key in keys:
        kd = os.path.join(d, key)
        spec = json.load(open(os.path.join(kd, 'spec.json')))
        cls = cls_for(spec['class'])
        print(f"== {key} ({cls.VENDOR} {cls.MODEL} {getattr(cls, 'VARIANT', '')})")
        n, bad = memories(kd, cls, spec)
        print(f"  memories + banks read back through CHIRP: {n} memories, {bad} problems")
        encode[key] = chirp_encode_diff(kd, cls, spec)
        applied, anchor_bad, chirp_only, sbad = settings(kd, key, cls, spec)
        print(f"  settings: {applied} applied through CHIRP; anchor decode {anchor_bad} differing; "
              f"{sbad} problems in all")
        print(f"  CHIRP offers, not in our schema: {len(chirp_only)}: {chirp_only}")
        total += bad + sbad
    # An encode difference the hardware-verified FT5D does NOT share is a port bug.
    if 'yaesu_ft5d' in encode:
        control = set(encode['yaesu_ft5d'])
        for key in keys:
            for field in list(encode.get(key, {})):
                if (key, field) in KNOWN_ENCODE:
                    print(f"  {key}: known encode difference, {field}: {KNOWN_ENCODE[(key, field)]}")
            extra = {f for f in encode.get(key, {}) if (key, f) not in KNOWN_ENCODE} - control
            if extra:
                total += len(extra)
                print(f"  {key}: encode differences the FT5D control does not share: {sorted(extra)}")
    print("RESULT:", "MATCH" if total == 0 else f"{total} problems")
    sys.exit(0 if total == 0 else 1)


if __name__ == '__main__':
    main()
