# UV-K5 egzumer v0.22 — memory map, settings sheet and census

The UV-K5 running egzumer custom firmware v0.22, programmed as its own model
(`quansheng_uvk5_egzumer`) on the stock driver's session code. **Hardware
verified**: Tim ran the ladder below on his K5 under v0.22 on 2026-11-30.

## Sources

| Code | Source |
|---|---|
| **F** | egzumer's own firmware source at tag `v0.22` (`f85ed94`, github.com/egzumer/uv-k5-firmware-custom): `settings.c` SETTINGS_InitEEPROM (decoder: address, valid range, fallback) and SETTINGS_SaveSettings (encoder), `app/menu.c` (menu → field, ranges), `ui/menu.c` (menu list, option text in stored order), `settings.h` (enums), `radio.c` RADIO_ConfigureChannel (memory load), `frequencies.c` (bands), `misc.h` (attribute bits) |
| **C** | CHIRP `uvk5_egzumer.py` — an independent map, and the oracle for the encoder |
| **A** | The anchor: CHIRP's read of Tim's K5 under egzumer v0.22 (2026-11-29), before it was flashed to stock. Kept outside the repo; its power-on message holds personal data |

⚠ egzumer `main` is 10 commits past v0.22 and changes `settings.c` (a 15th
side-key action, Spectrum). The model accepts the hello string `EGZUMER v0.22`
only; other egzumer versions are refused rather than assumed to share the map.

Every settings row below is **two-source (F + C)** unless noted. F is the
firmware's own decoder *and* encoder, so it is the stronger source for meanings;
where C differs, F wins and the row says so.

## Memory map — differences from stock

| What | Stock 2.01.x | egzumer v0.22 | Source |
|---|---|---|---|
| Record 0x0B | bit 4 AM, bits 1-0 shift | high nibble modulation (0 FM, 1 AM, 2 USB, 3 BYP, 4 RAW), low nibble shift | F `radio.c`, C |
| Record 0x0D | bits 2-1 PTT-ID | bits 3-1 PTT-ID (adds Apollo Quindar) | F, C — written 0 either way |
| Attribute byte | bit 3 is_free, bits 2-0 band | bits 3-0 band; **empty when band > 6** (FF, or CHIRP's 0F) | F `misc.h`, `RADIO_CheckValidChannel` |
| Band 1 / 2 boundary | 136.0 MHz | **137.0 MHz** | F `frequencies.c` (C agrees) |
| Name cell | spaces to 10, then 00 (CHIRP) | 00-padded (`SETTINGS_SaveChannelName`) | F; C pads with spaces, and both firmwares trim either |
| Steps | 6 | 24 (index 5 = 25 kHz in both) | F, C |

FM and AM records are byte-identical between the two (AM = 0x10 either way).
On load egzumer re-derives the band from the frequency and clamps into it, so a
frequency outside every band (76-108, above 600) is not storable; a WIDE_RX build
(BUILD_OPTIONS bit at 0x1FF1) widens bands 0 and 6 to 18-108 and 470-1300 MHz.
**The model keeps the standard table** — the export filter is per model, and
refusing a memory the radio might hold is the safe direction.

### Encoder gate (2026-11-30)

- **CHIRP oracle:** the stock oracle's 18-memory matrix plus USB, 136.5,
  136.99 and 137.0 MHz, encoded by us and by CHIRP's `uvk5_egzumer.py` onto the
  anchor: **0 differing record or attribute bytes** in 23 memories; names differ
  only in the padding above, asserted as exactly that.
- **Anchor decode:** our decoder and CHIRP's agree on frequency, name, mode,
  power and shift for **all 29** of the anchor's memories.

This proves the port matches CHIRP and the firmware source; the ladder below
proves the radio reads it that way.

## Menu census (F `ui/menu.c` MenuList): 73 entries

| Class | Count | Menus | Here |
|---|---|---|---|
| Per-memory | 17 | Step TxPwr RxDCS RxCTCS TxDCS TxCTCS TxODir TxOffs W/N Scramb BusyCL Compnd Demodu ScAdd1 ScAdd2 PTT ID D Decd | memory encoder |
| Actions / displays / calibration | 8 | ChSave ChDele ChName D List BatVol BatCal FrCali Reset | nothing to store |
| Global settings | 41 (38 in the release build) | the rest | **all 38 of the release build's exposed**; NOAA-S, Voice and AlarmT are compiled out of it and not offered |
| Hidden | 7 | F Lock, Tx 200, Tx 350, Tx 500, 350 En, ScraEn, BatTyp | BatTyp exposed; **the six TX/band unlocks are not** (0x0F40-0x0F46), as on stock |

**39 of the release build's 45 settings menus exposed**; the 6 missing are the
TX-unlock hidden menus, left to the radio on purpose.

The form follows the v0.22 **release build** (`egzumer_v0.22.packed.bin`, the
Makefile defaults; Tim's radio reported the same BUILD_OPTIONS, 0x1FF0 =
`89 13`): NOAA, voice, alarm, 1750 Hz and backlight-min-temp-off are compiled
out, so their menus and key actions are not offered (Tim, 2026-11-30). A
custom build with them on still reads and writes correctly; those fields are
simply left as the radio has them. Plus programmer-only settings: power-on
message ×2, DTMF separator / group code / persist times / remote kill, scan-list
priority memories, VFO open, 20 FM presets — 73 fields in all.

Not exposed, deliberately: power-on password 0x0E98 (can lock the operator out),
kill / revive codes, S0/S9 meter levels 0x0EA1-2 (RSSI calibration), TX VFO
0x0EAB / key lock 0x0E74 / the 0x0E80 screen journal (radio-owned state), DTMF
contacts 0x1C00 (a gap on stock too), calibration ≥ 0x1E00, BUILD_OPTIONS
0x1FF0 (the firmware writes it at boot).

## Settings — where egzumer differs from stock

| Field | Address | egzumer | Note |
|---|---|---|---|
| TX Timeout | 0x0E72 | 30 sec, 1-9 min, 15 min | index 0 is 30 s, not OFF |
| Mic Gain | 0x0E77 | +1.1 / +4.0 / +8.0 / +12.0 / +15.1 dB | the screen's own text (`gMicGain_dB2` printed as v/2 "." v%2) |
| RX Mode | 0x0E7A + 0x0E7C | Main only / Dual RX, respond / Cross band / Main TX, dual RX | ONE menu, TWO bytes: each off or TX VFO + 1 (`MENU_TDR`). Replaces stock's separate TDR and WX |
| Backlight min / max | 0x0E78 | high nibble 0-9 / low nibble 1-10 | firmware zeroes min unless below max — the app refuses such a pair instead |
| Channel Display | 0x0E79 | + NAME + FREQ | 4 options |
| Backlight Time | 0x0E7D | OFF, 5/10/20 s, 1/2/4 min, ON | 8 options |
| Beep / M Long | 0x0E90 | bit 0 / bits 7-1 | one byte |
| Side keys, M Long | 0x0E91-94 | 11 of the 14 action codes: the release build's own list (no Alarm 6, 1750 Hz 8, BL min temp off 13) | stored codes kept across the gaps; a code not offered reads blank and is left alone. ⚠ C lists a 15th (Spectrum) — post-v0.22; v0.22 rejects it |
| Power-On Display | 0x0E97 | FULL / MESSAGE / VOLTAGE / NONE | |
| Battery Type | 0x0EAC | 1600 / 2200 mAh | hidden menu, gauge scale only |
| Default Scan List | 0x0F18 | LIST1 / LIST2 / ALL | |
| Flags | 0x0F47 | bits 7-6 backlight on TX/RX, 5 AM fix, 4 mic bar, 3-2 battery text, 1 live DTMF decoder | bit 0 is no field and is kept |

The rest — squelch, VOX, STE, RP-STE, battery save, alarm, voice, roger, 1-call,
VFO open, scan resume, scan-list priorities, auto keylock, the DTMF block,
power-on message, FM presets — are at stock's addresses with stock's encodings.

A field on a packed byte moves only its own bits. A byte of FF reads as blank
(never saved), not as a value.

The anchor's settings page decodes as the firmware would read it (squelch 5,
TX timeout 2 min, mic +8.0 dB, channel display NAME + FREQ, backlight 2 min,
M-long Scan, default scan list ALL, battery text PERCENT, AM fix on…).

## Hardware ladder — run 2026-11-30 (Tim's K5, egzumer v0.22)

Before the ladder, menu 59 RX Mode was changed on the radio between two cable
reads: the radio's own write matched the predicted bytes exactly (eight byte
runs, the TX-VFO + 1 rule included), and a third read with nothing changed
differed by 0 bytes.

| Step | What | Result |
|---|---|---|
| L1 | Identity write, all 58 blocks | Read back identical; radio rebooted unchanged |
| L2 | One memory renamed, NUL-padded | One block; name shows — **no checksum** |
| L3 | 52-memory codeplug | Read back identical; spot-checked memories match the screen |
| L4 | Band probe: 50, 75.995, 108 AM, 136.5, 136.995, 137.0, 173.995, 223.5, 350, 400, 599.995, 144.2 USB, 146.52 | All 13 load as written; 223.5 (receive-only) refuses PTT, 146.52 keys |
| L5 | 15 settings: M Long, TX timeout, mic gain, mic bar, channel display, battery text, backlight time / min / max / TX-RX, beep, live DTMF decoder, AM fix, RX mode, squelch | All 15 read back off the radio's menus |

L5 covers every packed byte in the table (0x0E78 nibbles, 0x0E90, 0x0F47) and the
two-byte RX Mode. Not exercised on the radio: the 76-108 / above-600 refusals
(the app refuses them, so nothing was written), WIDE_RX, and the remaining
settings rows, which sit at stock's addresses with stock's encodings.
