# UV-K5 stock 2.01.32 — settings sheet (#44, new-radio step 5)

## Sources and how they are graded

| Code | Source |
|---|---|
| **C** | CHIRP `uvk5.py` stock map (SQ5BPF) |
| **F** | DualTachyon's open reimplementation of stock 2.01.26: `board.c BOARD_EEPROM_Init` (address, valid range, fallback), `app/menu.c` (menu → field), `ui/menu.c` (option text, index order). Source: github.com/DualTachyon/uv-k5-firmware. |
| **V** | The factory-default vector stock 2.01.32 wrote out in capture B (quansheng-uvk5-findings.md) |
| **M** | Measured on Tim's radio (diff of a front-panel change) |
| **P** | Value read off the radio's own screen against a known byte |

Grades: **measured** (M, or P at a non-endpoint), **anchored** (P at one value / endpoint),
**two-source** (C and F agree on address AND F gives the option order; V consistent),
**F-only**. C and F are independent RE efforts; where they disagree, F wins and the
row says so. Instrument note: there is no usable CPS for an automated pass, and none is
needed — F is the firmware's own decoder, a stronger source for MEANINGS than a CPS diff.

## Menu census (stock menu list, F `ui/menu.c`, ALARM + NOAA builds)

57 menu entries. Where each lives:

| Class | Count | Menus | Transport |
|---|---|---|---|
| Per-memory (the record) | 16 | STEP TXP R_DCS R_CTCS T_DCS T_CTCS SFT-D OFFSET W/N SCR BCL S-ADD1 S-ADD2 PTT-ID D-DCD AM | memory encoder (`memory.rs`) — channel fields, not settings |
| Actions, no stored value | 5 | MEM-CH DEL-CH RESET VOL D-LIST | none to store |
| Hidden regulatory unlocks | 6 | 350TX F-LOCK 200TX 500TX 350EN SCREN | EEPROM 0x0F40 — **deliberately not exposed** (band/TX unlocks; the hidden menu exists so an operator chooses them on the radio, not a profile) |
| Global settings | 30 | the rest | EEPROM 0x0E70-0x0F1F, all inside the write range |

Plus non-menu settings reachable only by a programmer (CPS/CHIRP): side-key actions ×4,
VFO-mode enable, power-on message lines ×2, DTMF timing ×5, DTMF up/down codes,
scan-list priority channels, FM broadcast presets ×20, DTMF contacts ×16.

The 30 global menus: SQL SAVE VOX ABR TDR WX BEEP TOT VOICE SC-REV MDF AUTOLK STE RP-STE
MIC 1-CALL S-LIST SLIST1 SLIST2 AL-MOD ANI-ID UPCODE DWCODE D-ST D-RSP D-HOLD D-PRE PONMSG
ROGER NOAA_S.

**The cable reaches all 30, and the sheet exposes all 30**, plus 20 programmer-only
settings and the 20 FM presets. Excluded, with reasons:
the 6 hidden unlocks, the power-on password (0x0E98, can lock the operator out), the
remote kill/revive codes (remote-disable; not a profile setting), TX_VFO / key-lock / the
0x0E80 screen-channel journal (radio-owned state), and DTMF contacts (a list, not a
setting — a follow-up if wanted).

## The sheet

`addr` = EEPROM byte. Order is EEPROM order. Range = F's validity test (out of range → the
firmware's fallback, which is why a blank `FF` reads as "default").

| Menu | Label | addr | Encoding | Options (index order, F) | Grade |
|---|---|---|---|---|---|
| 1-CALL | One-key call channel | 0x0E70 | memory index 0-199 | memory 1-200 | two-source |
| 1 SQL | Squelch | 0x0E71 | 0-9 | 0-9 | **measured** (7) |
| TOT | TX timeout | 0x0E72 | 0-10 | OFF, 1-10 min | **anchored** (2 → "2min") |
| NOAA_S | NOAA auto-scan | 0x0E73 | 0/1 | OFF, ON | two-source |
| VOX | VOX | 0x0E75 switch + 0x0E76 level | menu n: switch = n>0, level = n-1 | OFF, 1-10 | two-source (F `MENU_VOX`; C same -1) |
| MIC | Mic gain | 0x0E77 | 0-4 | 0-4 | two-source |
| MDF | Channel display | 0x0E79 | 0-2 | FREQ, CHAN, NAME | **measured** (0, 2) |
| WX | Cross-band TX | 0x0E7A | 0-2 | OFF, CHAN_A, CHAN_B | two-source |
| SAVE | Battery save | 0x0E7B | 0-4 | OFF, 1:1, 1:2, 1:3, 1:4 | **anchored** (4 → 1:4) |
| TDR | Dual watch | 0x0E7C | 0-2 | OFF, CHAN_A, CHAN_B | **anchored** (1 → CHAN A) |
| ABR | Backlight | 0x0E7D | 0-5 | OFF, 1-5 | **anchored** (5) |
| STE | Squelch tail elim. | 0x0E7E | 0/1 | OFF, ON | two-source |
| — | VFO mode allowed | 0x0E7F | 0/1 | OFF, ON | two-source (CPS-only) |
| BEEP | Key beep | 0x0E90 | 0/1 | OFF, ON | two-source |
| — | Side key 1 short | 0x0E91 | 0-8 | see key list | two-source (CPS-only) |
| — | Side key 1 long | 0x0E92 | 0-8 | | two-source |
| — | Side key 2 short | 0x0E93 | 0-8 | | two-source |
| — | Side key 2 long | 0x0E94 | 0-8 | | two-source |
| SC-REV | Scan resume | 0x0E95 | 0-2 | TO, CO, SE | two-source |
| AUTOLK | Auto keypad lock | 0x0E96 | 0/1 | OFF, ON | two-source |
| PONMSG | Power-on display | 0x0E97 | 0-2 | FULL, MSG, VOL | two-source |
| VOICE | Voice prompt | 0x0EA0 | 0-2 | OFF, CHI, ENG | two-source (C calls it "keypad_tone"; F `VOICE_PROMPT`) |
| AL-MOD | Alarm mode | 0x0EA8 | 0/1 | SITE, TONE | two-source |
| ROGER | Roger beep | 0x0EA9 | 0-2 | OFF, ROGER, MDC | two-source |
| RP-STE | Repeater tail elim. | 0x0EAA | 0-10 | OFF, 1-10 ×100 ms | two-source |
| — | Power-on message 1 | 0x0EB0 | 16 B, NUL-terminated | ≤12 chars (10 px font, 128 px wide) | two-source |
| — | Power-on message 2 | 0x0EC0 | 16 B | ≤12 chars | two-source |
| D-ST | DTMF side tone | 0x0ED0 | 0/1 | OFF, ON | two-source |
| — | DTMF separator | 0x0ED1 | char | A B C D * # | two-source |
| — | DTMF group code | 0x0ED2 | char | A B C D * # | two-source |
| D-RSP | DTMF decode response | 0x0ED3 | 0-3 | NULL, RING, REPLY, BOTH | two-source |
| D-HOLD | DTMF auto reset | 0x0ED4 | 5-60 s | 5-60 | two-source |
| D-PRE | DTMF preload | 0x0ED5 | 3-99 ×10 ms | 30-990 ms | two-source |
| — | DTMF first code persist | 0x0ED6 | 0-100 ×10 ms | | two-source |
| — | DTMF # persist | 0x0ED7 | 0-100 ×10 ms | | two-source |
| — | DTMF code persist | 0x0ED8 | 0-100 ×10 ms | | two-source |
| — | DTMF code interval | 0x0ED9 | 0-100 ×10 ms | | two-source |
| — | Permit remote kill | 0x0EDA | 0/1 | OFF, ON | two-source |
| ANI-ID | DTMF ID | 0x0EE0 | ≤8 DTMF chars | 0-9 A-D * # | two-source (C: 3 chars) |
| UPCODE | DTMF up code | 0x0EF8 | ≤16 DTMF chars | | two-source |
| DWCODE | DTMF down code | 0x0F08 | ≤16 DTMF chars | | two-source |
| S-LIST | Default scan list | 0x0F18 | 0/1 | LIST1, LIST2 | two-source |
| SLIST1 | List 1 priority scan | 0x0F19 | 0/1 | OFF, ON | two-source |
| — | List 1 priority ch 1/2 | 0x0F1A/B | memory index | 1-200 | two-source |
| SLIST2 | List 2 priority scan | 0x0F1C | 0/1 | OFF, ON | two-source |
| — | List 2 priority ch 1/2 | 0x0F1D/E | memory index | 1-200 | two-source |
| — | FM presets 1-20 | 0x0E40 | LE16, MHz ×10 | 76.0-108.0 | two-source |

Side-key actions (F `app/action.h` / C `KEYACTIONS_LIST`): 0 None, 1 Flashlight, 2 Power
select, 3 Monitor, 4 Scan, 5 VOX, 6 Alarm, 7 FM radio, 8 1750 Hz tone. V defaults
3/8/1/6 = Monitor / 1750 / Flashlight / Alarm.

### Where V disagrees with F's fallbacks (stock 2.01.32 ≠ the 2.01.26 reimplementation)
AUTOLK V=0 (F fallback 1), PONMSG V=2 VOL (F 1 MSG), remote kill V=0 (F 1). Layout
unaffected — these are RESET-ALL defaults vs invalid-byte fallbacks. Not encoded anywhere.

### C vs F disagreements
- 0x0EA1: C "language". F never reads it; stock wrote `FF` there. **Not exposed.**
- Bands: C `BANDS` is 1 MHz off at 136 (ladder 4) — F wins (already in `memory.rs`).

## Front-panel plan (ladder 5)
One write of a profile with a distinctive NON-endpoint value in every enum that is only
two-source, then Tim reads them back in ascending menu order, 3-5 per message.

## Ladder 5 — front panel, 2026-11-29 21:56 ✅ (24 of 24)

`ladder5-settings.json` written through `write_settings` (blocks 0x0E00 0x0E80 0x0F00
only, read-back verified, radio rebooted). Tim read every one back on the radio:

- Power-on: rebooted showing `K5 LADDER5` / `LINE TWO` → PONMSG = MSG and both message
  lines **confirmed**.
- 15 VOX 4 · 18 WX CHAN_A · 19 BEEP OFF · 21 VOICE ENG · 22 SC-REV SE
- 27 STE OFF · 28 RP-STE 3 · 29 MIC 3 · 30 1-CALL mem 5 · 31 S-LIST LIST2
- 34 AL-MOD SITE · 35 ANI-ID 456 · 36 UPCODE 13579 · 37 DWCODE 24680 · 38 D-ST OFF
- 39 D-RSP REPLY · 40 D-HOLD 20 · 41 D-PRE 500 ms · 46 ROGER MDC · 49 NOAA_S OFF
- Side key 1 short = FM radio (was Monitor) → key-action byte and option order **confirmed**.

Every 3+-option enum was written at a value that would expose a reversed list (VOICE
ENG, SC-REV SE, D-RSP REPLY, ROGER MDC, VOX 4, key action 7 of 0-8).

**Tally: 30 of the 68 fields confirmed on the radio's screen** (6 at step 2 + 24 here),
covering 27 of the 30 global menus. Not screen-checked, still two-source:
- Menus: 32 SLIST1 / 33 SLIST2 (priority-scan enables), MDF value CHAN (1), PONMSG
  FULL/VOL, SAVE/ABR/TDR/TOT at other indices.
- Programmer-only: VFO mode allowed, auto keypad lock (AUTOLK, menu 24 — not written
  on purpose: it would lock the keypad mid-check), the 4 priority memories, side keys
  1-long / 2-short / 2-long (same byte format and list as the confirmed 1-short),
  DTMF separator/group code, the four DTMF persist/interval times, permit remote kill,
  the 20 FM presets.
