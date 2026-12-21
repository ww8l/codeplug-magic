# Baofeng UV-17Pro family — the Experimental models (#168)

Fourteen radios on one memory map, each a model of its own on one driver
(`src-tauri/src/radios/baofeng_uv17pro`), which speaks the hardware-verified
BT-9000's clone protocol. **All fourteen are Experimental**: ported from CHIRP's
`chirp/drivers/baofeng_uv17Pro.py` (b63b38d1, 2026-11-29; GPLv2-or-later) with
no radio on the desk. Nothing about any of them has been confirmed on hardware.
The app labels them and warns before every write.

| Model | `driver_key` | CHIRP class | Ident | Keystream row | Power | Bands (MHz) | AM | Settings |
|---|---|---|---|---|---|---|---|---|
| Baofeng UV-17Pro | `baofeng_uv17pro` | `UV17Pro` | `PROGRAMBFNORMALU` | 1 | High / Low | 136–174, 200–260, 400–520 | no | 89 |
| Baofeng UV-21Pro V2 | `baofeng_uv21prov2` | `UV21ProV2` | `PROGRAMBFNORMALU` | 1 | High / Low | TX 136–174, 220–260, 400–480; RX also 108–136, 350–390, 480–520 | yes | 89 |
| Baofeng UV-25 | `baofeng_uv25` | `UV25` | `PROGRAMBFNORMALU` | 1 | **High / Medium / Low** | 136–174, 200–260, 400–520 | no | 89 |
| Baofeng UV-17R Plus | `baofeng_uv17rplus` | `UV17RPlus` | `PROGRAMBFNORMALU` | 1 | High / Low | TX 136–174, 200–260, 400–520; RX also 108–136, 350–390 | yes | 89 |
| Baofeng 5RM | `baofeng_5rm` | `BF5RM` | `PROGRAMBFNORMALU` | 1 | High / Medium / Low | as the UV-17R Plus | yes | 79 |
| MaxTalker P15 | `maxtalker_p15` | `MaxTalkerP15` | `PROGRAMBFNORMALU` | 1 | High / Medium / Low | as the UV-17R Plus | yes | 79 |
| MaxTalker MT-5RM | `maxtalker_mt5rm` | `MaxTalkerMT5RM` | `PROGRAMBFNORMALU` | 1 | High / Medium / Low | as the UV-17R Plus | yes | 79 |
| Baofeng K5-Plus | `baofeng_k5plus` | `BFK5Plus` | `PROGRAMBFNORMALU` | 1 | High / Medium / Low | as the UV-17R Plus | yes | 79 |
| Baofeng UV-5RH | `baofeng_uv5rh` | `UV5RH` | `PROGRAMBFNORMALU` | 1 | High / Medium / Low | as the UV-17R Plus | yes | 79 |
| Baofeng UV-5RM Plus | `baofeng_uv5rmplus` | `BaofengUV5RMPlus` | `PROGRAMBFNORMALU` | **13** | High / Medium / Low | as the UV-17R Plus | yes | 81 |
| Baofeng UV-17Pro GPS | `baofeng_uv17progps` | `UV17ProGPS` | `PROGRAMCOLORPROU` | 1 | High / Low | as the UV-17R Plus | yes | 104 |
| Baofeng UV-21Pro GPS | `baofeng_uv21progps` | `UV21ProGPS` | `PROGRAMCOLORPROU` | 1 | High / Low | as the UV-21Pro V2 | yes | 104 |
| Baofeng UV-28Plus | `baofeng_uv28plus` | `UV28Plus` | `PROGRAMCOLORPROU` | 1 | High / Medium / Low | as the UV-21Pro V2 | yes | 105 |
| Baofeng UV-32 | `baofeng_uv32` | `UV32` | `PROGRAMCOLORPROU` | 1 | High / Medium / Low | as the UV-17R Plus | yes | 104 |

Bands are CHIRP's `valid_bands` with the transmit split CHIRP's own
`_check_txfreq` applies; they are not the manufacturers' spec sheets. A
channel in a receive-only band is programmed receive-only (TX `FF FF FF FF`),
as CHIRP does.

**Deferred** to a second pass, because each changes more than flags on this
layout: the BF-F8HP-PRO, the K6, and the UV-5R Mini / UV-5G Mini. **Not
offered**: the GMRS classes (GM-30 Plus/Pro, GM-21, GM-5RH, UV-5G Plus).

## Protocol

The BT-9000's session, which is hardware-verified here, with a different map:

1. 115200 baud. Send the 16-byte ident; the radio answers `06`. A radio that
   does not answer this model's ident is refused before anything is read, so
   a GPS-class radio cannot be read as a UV-17Pro, nor the reverse.
2. `F` → 16 bytes; `M` → 15 bytes (7 on the `PROGRAMCOLORPROU` class).
3. A 25-byte `SEND` frame chooses a row of the BT-9000's keystream table. The
   BT-9000's own `key_for_frame` derivation, now shared, gives CHIRP's
   `_encrsym` for both frames this family uses: row 1, and row 13 for the
   UV-5RM Plus. Every block is XORed with that row under the BT-9000's skip rule.
4. Blocks of 0x40: `R hi lo 40` → a 4-byte header and 64 bytes;
   `W hi lo 40 <64 bytes>` → `06`. A refused block stops the write, and the
   session is still ended with `E`. A read reply whose first byte is not `R`
   stops the read: Baofeng's T6UV and UV-28 programmers make the same check
   (and, like them, the echoed address is not compared). CHIRP checks neither.

**Departure from CHIRP: `E` ends every session.** CHIRP's `baofeng_uv17Pro.py`
never sends it, so the radio is left in clone mode until power-cycled — fine
for CHIRP, which opens one session per operation, but our programmer reads a
backup, writes and reads back, three sessions in one go. The BT-9000 driver
here and CHIRP's RT-900 driver both send `E`, on the same protocol. Without it
a second ident lands inside the first session. Whether these radios honour `E`
is unverified until one is on a cable.

### Image

CHIRP's `.img` body, 0x8380 bytes, from four radio segments:

| Radio | Length | Image offset | Holds |
|---|---|---|---|
| 0x0000 | 0x8040 | 0x0000 | 1000 channels × 32 bytes (0x7D00), then VFO A / B at 0x8000 / 0x8020 |
| 0x9000 | 0x40 | 0x8040 | the settings struct |
| 0xA000 | 0x2C0 | 0x8080 | ANI at 0x8080, 20 PTT-ID codes at 0x80A0, ten zone names at 0x8280 |
| 0xD000 | 0x40 | 0x8340 | the rest of CHIRP's read (left as read) |

A write sends only the segments that changed, whole (a channel program sends
segment 0 alone; a settings-only change usually only 0x9000), then reads every
segment back and compares. A restore writes all four. CHIRP writes all four
every time.

### Channel record (32 bytes)

| Bytes | Field |
|---|---|
| 0–3 | RX frequency, lbcd, 10 Hz |
| 4–7 | TX frequency, lbcd; `FF FF FF FF` = receive-only |
| 8–9 / 10–11 | RX / TX tone, ul16 (CTCSS ×10, DCS `0x8000` / `0xC000` for N / R), as the UV-5R |
| 12 | `scode` |
| 13 | PTT-ID |
| 14 bits 0–1 | power: High 0, Low 1, Medium 2. A Medium channel sent to a two-level model is stored Low, not High |
| 15 bit 6 | CHIRP's `wide` — **set for NFM** (CHIRP's own name for it is backwards) |
| 15 bit 2 | scan add |
| 16–19 | `FF` |
| 20–31 | name, 12 bytes, padded `FF`; CHIRP's character set, lower case allowed |

A slot whose first byte is `FF` is empty; an empty record is 32 × `FF`. AM is
not stored: on the models CHIRP gives AM, a channel in 108–136 MHz is AM.

## Settings (generated)

`scripts/baofeng_uv17pro_family/gen_settings.py` walks CHIRP's own
`get_settings()` for each class on a radio-authored image and emits the Rust
field table (`settings_table.rs`, 106 keys across the family) and the six
form schemas (`src-tauri/src/uv17pro_family/*.json`). The keys are CHIRP's
setting names, so the oracle can set the same field on both sides by name.
Field kinds: list index, bit field, boolean, VFO frequency
(8 BCD digits, refused outside the model's bands), VFO offset, DTMF code
(`0-9 A-D * #`, padded `FF`) and text.

A blank text field, or an option the table does not know, leaves the radio's
bytes alone. So does text still reading as the form showed it: the factory
DTMF names are Chinese ("成员1", GB2312) and the form shows only the "1".
Until 2026-12-21 writing such a profile back replaced the name with that "1".

| Schema | Models | Fields |
|---|---|---|
| `baofeng_uv17pro.json` | UV-17Pro, UV-21Pro V2, UV-17R Plus | 89 |
| `baofeng_uv25.json` | UV-25 | 89 (the UV-17Pro's, with Medium in the VFO power lists) |
| `baofeng_5rm.json` | 5RM, P15, MT-5RM, K5-Plus, UV-5RH | 79 (15 PTT-ID codes, not 20) |
| `baofeng_uv5rmplus.json` | UV-5RM Plus | 81 (the 5RM's + pilot tone, PTT-ID send delay) |
| `baofeng_uv17progps.json` | UV-17Pro GPS, UV-21Pro GPS | 104 |
| `baofeng_uv28plus.json` | UV-28Plus | 105 (+ Bluetooth) |
| `baofeng_uv32.json` | UV-32 | 104 |

### Menu census (2026-12-04)

From Baofeng's own manuals (FCC exhibits and Baofeng's download bucket; notes
in `scratchpad/baofeng_uv17pro/manuals/`, gitignored). One flat 47-item menu
(0–46) is printed, word for word, in the manuals for the 5RM, UV-5RH, K5M,
UV-5RM Plus, K5 Plus, UV-17R Plus and UV-25 (UV25M). Against the 5RM schema:

- **7 are actions or read-only**, not settings: scan CTCSS / DCS (14, 15),
  store and delete channel (30, 31), reset (42), stopwatch (44), version (46).
- **29 of the other 40 are reached** (31 on the UV-5RM Plus): squelch, step,
  VFO power and bandwidth, battery save, VOX, backlight, dual watch, beep, TOT,
  QT save mode, voice, language, DTMF side tone, signal code, scan resume,
  both display modes, auto lock, shift and offset, alarm mode, both tail
  eliminations, repeater tail delay, roger, menu exit time, VOX delay and the
  power-on display.
- **11 are not**: the VFO's four tone menus (10–13), PTT-ID (22) and BCL (26) —
  VFO-only in this radio, per the manual's §6.1, and on channels they are
  carried by each memory; and 23 PTT-LT and 37 TONE (both on the UV-5RM Plus
  schema, as CHIRP's "Send ID Delay" and "Pilot Tone", not on the 5RM's),
  41 VOICEPRI, 43 POWER ON PWD and 45 SCRAMBLE. CHIRP offers none of the
  last three for any of these classes and their bytes are not known.
  Not inferred.

The UV-28 Plus manual prints 52 menus and the UV-32's 53, in a hierarchical
menu with Bluetooth and GPS; no manual was found for the UV-21Pro V2,
UV-21Pro GPS or either MaxTalker, and the UV-17Pro and UV-17Pro GPS manuals
found are only candidates (the UV-17R(HD) manual under the FCC ID Radioddity
gives for the UV-17Pro; the UV-17H(GPS)). Nothing found confirms the MaxTalkers
are rebadged 5RMs; CHIRP says they are.

**Where the manuals and CHIRP disagree** (Tim, 2026-12-04: the UV-5RH and
K5 Plus items stay as CHIRP until an owner reports; the UV-25 follows Baofeng):

- **UV-25 power: High / Medium / Low.** Its manual's TXP is HIGH / MIDDLE / LOW
  and Baofeng's T6UV programmer gives "UV25" three levels; CHIRP's `UV25`
  inherits the UV-17Pro's High / Low. Medium is stored as 2, as on the 5RM:
  that comes from the T6UV programmer's own code, which decodes every
  three-level model that way (see below).
- **UV-5RH receive.** Its FCC manual receives 136–174 and 400–520 only; CHIRP
  gives it the air band, 220 and 350–390. A channel outside the real receiver
  becomes an empty slot on the radio.
- **K5 Plus.** Its manual allows the air band and 350–399 in VFO mode only
  ("prohibit use in channel mode"); CHIRP programs them into channels.
- The manuals that print AM for 108–136 are the retail copies; the FCC copies
  say "108-136" with no AM. "UV-25" also names two other radios (UV-25 Plus,
  55 menus; UV-25 Pro, 56) with GPS, which are not this class.

**Zones are not programmed.** CHIRP models the GPS class's ten 100-channel
banks (`StaticBankModel`); the app does not yet declare zones for these models,
so channels go into slots 1–1000 and only the zone *names* are settings.

## Baofeng's programmers (2026-12-04)

Baofeng's download page (baofengradio.com/pages/download) links seven
programmers for this family; they are three programs. The 5RM, UV-5RM Plus,
K5 Plus, UV-17R and UV-25 downloads are one installer, "T6UV Series EN CPS"
(answers `PROGRAMBFNORMALU`); the UV-28 Plus and UV-32 downloads are one
program, "BF-H802 CPS" (`PROGRAMCOLORPROU`). Both are .NET, so in the Windows
VM their own routines were called through reflection on our images, and their
IL was read for everything else. A `.dat` they save is their objects
serialised, not radio bytes, so it is not a byte oracle on its own.

**Agrees with us:**

- The session: the ident, `F`, `M`, the 25-byte `SEND` frame and the keystream
  row it selects (the same rule as the BT-9000 and our mock radio), `R`/`W`
  blocks of 0x40, and the same four segments (0x0000–0x8040, 0x9000, 0xA000–0xA2C0,
  0xD000). The **`E` after a read is theirs too** — both programmers send it.
  Neither sends `E` after a write; we do (as on the BT-9000), and the read-back
  that follows opens a new session.
- Channels: every field at the same bits; byte 15 bit 6 set = N(arrow), as we
  write it. On the GPS class the 1000 channels are ten zones of 100
  (`ChannelList[n / 100][n % 100]`), as CHIRP's bank model says.
- VFO A and B: our settings image's VFOs (frequency, shift, offset, step,
  power, bandwidth, signal code) decoded as set and re-encoded byte-identical
  by both programmers' `SetVFOxInfos` / `GetVFOxInfos`.
- Settings: every field both read sits at the same offset in the 0x9000 block,
  with the same index meanings where both offer a value.
- Power levels: the BF-H802 programmer gives the UV-17Pro GPS and UV-21Pro GPS
  two, the UV-28 and UV-32 three.

**Disagrees, and what the app does:**

- **Side key (+52, GPS class): withheld.** CHIRP (since its first UV-17Pro
  driver) stores a function code, FM = `0x07`, and all three radio-authored
  GPS-class images hold `0x07`; the BF-H802 programmer reads and writes a plain
  index (FM 0, Scan 1, Search 2, Vox 3, LAMP 4 on the UV-28). One of them is
  wrong for some firmware, and a wrong guess stores a wrong function. The field
  is not offered (`gen_settings.py`'s `WITHHELD`); the byte is left as the radio
  has it.
- **UV-25 power: High / Medium / Low, following Baofeng** (Tim, 2026-12-04).
  The T6UV programmer gives "UV25" three levels, as its manual does; CHIRP gives
  two. The oracle compares the UV-25 against CHIRP's `UV25` with the 5RM's power
  list (`scripts/baofeng_uv17pro_family/vendor.py`), so everything else about it
  is still held to CHIRP's bytes.
- Option lists where CHIRP offers more than the T6UV programmer: squelch 0–9
  against its 0–5 (the manual says 0–9), battery save four levels against
  Off / On (the manual lists five), beep Off / Beep / Voice / Both against
  Off / On (the manual says Off / On), the VFO signal code 1–15 against its
  0–19. The shared values mean the same; left as CHIRP.
- Fields the programmers have and CHIRP does not, so the app does not offer
  them yet: the VFO's own PTT-ID (+11) and BCL (+15), and the VFO scan range
  (+44–47). The 0xD000 segment holds two power-on message lines (gb2312).
- The BF-H802 programmer has no Bluetooth or GPS time-zone field; CHIRP's are
  the only source for those two.

## Evidence

| Check | Result |
|---|---|
| CHIRP oracle, memories: a 13–14-memory matrix per model (simplex, ±, split, Tone, TSQL, DTCS N/R, cross with 645, NFM, every power level, a 12-character name, lower case, NOAA, 223.5; 121.5 AM and 360 on the AM models; 500 MHz receive-only on the UV-21 class), on five radio-authored bases: CHIRP's `Baofeng_UV-17Pro.img`, `Baofeng_UV-17ProGPS.img`, `Baofeng_5RM.img`, `Baofeng_UV-5RM_Plus.img` and `Baofeng_UV-28Plus.img` | byte-identical channel arrays, all 14 models, every base; CHIRP reads ours back as the same memories |
| CHIRP oracle, settings: every schema field set to a value the base does not hold, through CHIRP's own `get_settings` / `set_settings` | whole image byte-identical, all 14 models, every base; no field of ours CHIRP lacks, none of CHIRP's we lack |
| Anchor decode: our decode of each radio-authored image against CHIRP's | 78, 22, 130 and 236 memories on the four images that carry any, all equal under every model |
| Sabotage: one settings byte and one memory byte flipped in our output | the oracle reports 3 problems — it can fail |
| Mock radio (`baofeng_uv17pro/fake_tests.rs`): every segment read and un-keyed; a sibling ident refused before any read; a settings change writing only 0x9000 and verifying, three sessions each ended; a channel program writing segment 0 whole and reading back; a refused block stopping the write; the UV-5RM Plus's row 13 | pass |
| Baofeng's own programmers (from baofengradio.com's download page, run in a Windows VM; see below): our channel records decoded and re-encoded by their own `SetChannelInfos` / `GetChannelInfos`, called through .NET reflection | every matrix record read as intended (frequency, offset, split, CTCSS, DCS both polarities, both cross directions, power, bandwidth, scan, names) and re-encoded **byte-identical**, under the T6UV programmer (5RM / UV-5RM Plus / K5 Plus / UV-17R / UV-25) and the BF-H802 programmer (UV-28 Plus / UV-32); likewise every channel on the five radio-authored images (one power byte of `0x30` loses its upper bits in their encoder, read as High by both) |
| Hardware ladder | **skipped: nobody here owns one** |

The oracle proves the port matches CHIRP. It cannot show that CHIRP's map is
right for any of these radios, and the mock radio replays what CHIRP believes.
The handshake, the `E` session end, and the connector are unverified.

Run it:

```sh
UV17_BASE=$CHIRP_SRC/tests/images/Baofeng_UV-17Pro.img UV17_OUT=/tmp/uv17-oracle \
  cargo test --lib baofeng_uv17pro::oracle -- --ignored --nocapture
CHIRP_SRC=… python3.12 -I scripts/baofeng_uv17pro_family/chirp_oracle.py /tmp/uv17-oracle
```
