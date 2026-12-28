# Yaesu FT-70D — Experimental model (#168)

One model (FT-70DR and FT-70DE), one driver module
(`src-tauri/src/radios/yaesu_ft70d`, `driver_key` `yaesu_ft70d`). **It is
Experimental**: built from CHIRP's `chirp/drivers/ft70.py` (7dd6b67;
GPLv3-or-later, Dan Smith, Nicolas Pike and Federico Zotti) and from Yaesu's
own programmer for the radio, ADMS-10, but nobody here owns one. Nothing about
it has been confirmed on hardware. The app labels it and warns before every
write.

| | |
|---|---|
| CHIRP class / MODEL | `FT70Radio` / `FT-70D` |
| Image | 65227 bytes: 10-byte header (`AH51G…`), 65216 of body, the checksum byte |
| Checksum | sum of 0x0000–0xFEC9, mod 256, at 0xFECA; four state blocks carry their own as well |
| Memories | 900, 6 characters of name shown; skip-search and PMS memories kept as read |
| Banks | 24 named banks of up to 100; each channel list becomes one, a channel in two lists in the first one's |
| Settings | 72 fields: 48 of the 64 Set Mode menus, and what the radio keeps outside them |
| TX / RX | 144–148, 430–450 MHz / 108–579.995 MHz |

## Sources

| Source | What it gave | Standing |
|---|---|---|
| CHIRP `ft70.py` (7dd6b67), `yaesu_clone.py` | Clone session, memory record, banks, settings; its notes say which parts its authors checked on a radio (firmware 1.11) | One source, not proof |
| CHIRP `tests/images/Yaesu_FT-70D.img` | The anchor: an export radio at its factory settings, one memory in use | Radio-authored |
| **Yaesu's ADMS-10 1.0.1.0** (free download from yaesu.com) | The memory, bank and settings maps, the clone and its timing, the factory images inside it; it decoded and re-encoded the app's images | The manufacturer's own, run headless in the VM |
| FT-70DR/DE Advance Manual and Operating Manual, ADMS-10 manual | Menu census, option lists, defaults, specifications, the clone's keys | Published |

## The clone

38400 baud, 8N1, over the radio's own USB jack (DATA). The radio is put in its
ADMS mode by holding [AMS] while power is applied, and the operator starts each
transfer there: [BAND] sends, [MODE] receives (`-WAIT-`).

- **Read:** the radio sends its header, waits for `06`, then streams the other
  65217 bytes without a pause.
- **Write:** the app sends the header, the radio answers `06`, the app waits
  two seconds and streams the rest in 64-byte blocks 15 ms apart. That pacing is
  ADMS-10's (measured: 2.1 s, then 1019 blocks a median 18 ms apart); CHIRP
  sends 32 bytes every 30 ms.
- **DTR and RTS:** ADMS-10 leaves both low; the app holds both high, as CHIRP
  does.

⚠ **The radio acknowledges only the header.** Nothing says whether it kept what
followed, so the read-back at the end of every write is the only check, and the
report says so if it differs.

A program is three trips to the keys in one session: [BAND] for the backup,
[MODE] and Continue for the write, [BAND] for the read-back. A restore reads
first and is refused when the file's header is not the radio's own: its last
five bytes are the CPU type, the country and the expansion, and ADMS-10 refuses
the same mismatch. A CHIRP `.img` is accepted only when its metadata says
FT-70D.

## Memories

The record is 32 bytes, laid out alike by both sources (see `memory.rs`).

- **Frequency:** whole kHz, truncated; the record's tuning step brings the rest
  back (462.5625 MHz is 462562 with a 12.5 kHz step). 5, 6.25 and 12.5 kHz
  frequencies are storable, and 8.33 kHz ones in the air band. Anything else is
  left out of the codeplug with that reason.
- **Modes:** FM, NFM, AM, and C4FM as DN (YSF) and VW (YSF-VW). The radio offers
  VW only with menu 16 DIG VW on; the app warns when it is off.
- **C4FM and AMS only on 137–174 and 420–470 MHz.** The Operating Manual (p. 16)
  allows AMS on the 144 and 430 MHz bands alone, whose edges it gives on p. 15,
  and ADMS-10 locks both columns off elsewhere, turning such a memory into an
  analog one. (On the Japanese, Taiwanese and other narrower versions ADMS-10
  uses the amateur bands' own edges; the app does not.) CHIRP allows both
  anywhere. The app leaves a C4FM channel outside those bands out of the
  codeplug with that reason, and switches AMS off there with a warning.
- **Shift:** + and − in 50 kHz units up to 150 MHz; any other pair is a split.
  A split's transmit frequency is stored in whole kHz with nothing to bring the
  rest back: ADMS-10 reads 446.0125 as 446.012. The app writes it and warns.
  A transmit frequency the record cannot hold (1 GHz and up, or off its steps)
  outside the transmit bands is left out: the channel is stored receive-only.
- **Receive only:** the record has no transmit inhibit. Such a channel is an
  ordinary simplex memory, and the radio will transmit on it inside its bands.
- **Tones:** one CTCSS tone and one DCS code serve both directions. Tone, TSQL,
  DCS with its polarity per memory, and Tone→DCS, DCS→Tone and DCS→. The radio
  offers those last three only with menu 54 SQL.EXP on; the app warns when it is
  off.
- **Names:** the characters of ADMS-10's own table, upper-cased. CHIRP allows a
  few more (`.`, `#`, `&`…), which are dropped.
- **Per-memory options**, chosen on the codeplug page: display name or
  frequency (menu 35), AMS, attenuator (1), RF squelch (44), bell (8), clock
  shift (11). One not chosen stays as the radio has it when the same channel is
  written back, and is off (name shown) in a new memory.
- **Full replace:** every memory the codeplug does not fill is cleared, and the
  banks rewritten. Memory 1 must hold a channel (Operating Manual, p. 26). A
  priority channel whose memory is gone is cleared, as the radio does it. A bank
  holding the radio's weather channels keeps them, and its name, unless a list
  needs the bank.

**Where the sources differ:** the low nibble of byte 0 (`ref_freq`). ADMS-10
sets it from the step — 0 for 5, 10, 15 and 20 kHz, 5 for 6.25, 12.5 and up, F
for 8.33 — and the records of Yaesu's factory images fit that. CHIRP writes 5 in
every new record. The app follows ADMS-10.

## Settings

The Set Mode has **64 menus** (63 outside the USA, which has no WX ALT, so the
last ones are numbered one lower there). 48 are settings here:

2 APO, 3 BCLO, 4 BEEP, 5 BEP.LVL, 6 BEP.EDG, 7 BEP.STB, 8 BELL (the rings),
10 BSY.LED, 14 DIMMER, 15 DIG.POP, 16 DIG VW, 18 DT DLY, 19 DT SET (ten
memories), 20 DT SPD, 21 DW INT, 22 DW RSM, 23 DW RVT, 24 GM RNG, 25 GM INT,
26 HM/RV, 27 HM-VFO, 28 LAMP, 30 LOCK, 31 MCGAIN, 32 M/T-CL, 34 MW MOD,
36 OPN.MSG, 37 PAG.ABK, 38 PAG.CDR, 39 PAG.CDT, 40 PASSWD, 41 PSWDWT,
42 PTT.DLY, 45 RPT.ARS, 48 RXSAVE, 49 SCM.WTH, 50 SCV.WTH, 51 SCN.LMP,
52 SCN.RSM, 53 SCN.STR, 54 SQL.EXP, 56 TOT, 57 TS MUT, 58 TS SPD, 60 VFO.MOD,
61 WX ALT, 63 W-DGID, 64 MYCALL.

The other 16:

| Menus | Where they are |
|---|---|
| 1 ANT.ATT, 11 CLK.SFT, 35 NM/FRQ, 44 RF SQL | Per memory: options on the codeplug page (as is BELL's on/off) |
| 13 DCS.INV, 33 MEM.NAM, 46 RPT.FRQ, 47 RX MOD, 62 W/N.DEV | Per memory: set by the channels |
| 9 BNK.NAM | The channel lists' names |
| 12 DC VLT, 17 DP-ID, 29 LED.LGT, 43 RAD ID, 55 TEMP, 59 VER.INF | A reading, a registration or an action, not a stored setting |

And outside the menus: squelch level, volume, the [7] and [8] keys (P1, P2), AMS
transmit mode, the DG-ID pair, DTMF send mode, the temperature unit, the GM
status LED, memory protect and the timed [VOL] key.

- **BEP.STB (7):** ADMS-10 stores ON as 1 and CHIRP as 0. The manual's default is
  ON and all three factory-state images store 1. The app follows ADMS-10.
- **DTMF cells 14 and 15** are `*` and `#` in ADMS-10, E and F in CHIRP. The
  app follows ADMS-10.
- **Weather alert, USA only.** ADMS-10 hides WX ALT, and WX ALERT as a P1 or P2
  key, unless the header is a USA radio's. The app leaves them out of a write to
  any other, and says so. The other P1 / P2 codes are the same in every region.
- **One source only.** ADMS-10: P1, P2, the temperature unit, the GM LED.
  CHIRP: volume, W-DGID, memory protect, timed [VOL].
- **Refused:** a pager code with the same number twice, and the password switched
  on when no four digits are stored.
- The anchor holds the manual's default on every menu here that has one, except
  HM/RV, SCV.WTH, VFO.MOD, TOT and M/T-CL (the manual gives the last as T-CALL
  for Europe and Asia). Yaesu's export factory image holds the same five values,
  and its Japanese one the manual's, so they are the region's defaults and not a
  misplaced offset.

## Evidence

- **The anchor re-encodes to itself**, byte for byte, but for VFO A's current
  bank: the radio's image names bank 1 with every bank empty, and the app writes
  "none" there, as ADMS-10 does.
- **Full radios.** Beside the matrix below, four images of 900 memories in 24
  banks, mixing every tone, DCS code and polarity (416 of 416), squelch type,
  step, shift, mode, power, per-memory option and name character. CHIRP writes
  them identically; ADMS-10 decodes all 899 memories and 24 banks of each as
  asked, and after a real transfer shows them so in its grid and changes none of
  them. The first run is what found the C4FM and AMS limit above.
- **CHIRP oracle** (`scripts/yaesu_ft70d/chirp_oracle.py`): 29 channels over the
  field matrix, every per-memory option and two banks, written by both onto the
  radio's image: identical but for the `ref_freq` nibble above. 68 settings set
  to new values by both: identical. (Four settings CHIRP lacks.)
- **ADMS-10 oracle** (`adms10_oracle.ps1`, `adms10_check.py`): Yaesu's own code
  accepted the header, decoded all 29 channels, the banks and 68 settings as
  asked, and then every select through every one of its options (100 images).
  Re-encoding what it decoded, it changed no memory and no setting of ours.
- **ADMS-10's own transfer** (`adms10_wire.ps1`, `adms10_wire_check.py`): its real
  windows and transfer thread, with .NET's `SerialPort` redirected to a simulated
  radio paced at 38400 baud. It received the app's images as a USA and as an
  export radio, showed all 29 memories and 58 settings as asked in its own
  memory grid and Set window, and sent them back in the framing above. Between
  the two it changed band state, home and VFO records, and bank member order;
  and, on the USA header, the step of the radio's own memory 1, which has AUTO
  STEP on. No memory of ours changed.
  ⚠ Its window says "Completed" even when it has refused a bad checksum; only
  the memories it then shows tell.
- **Mock-radio sessions** (`fake_tests.rs`): the order of the keys, a refused or
  unanswered header, a byte lost in a write, another region's file.
- **Real-time sessions** (`pty_tests.rs`, run by hand): the driver with its real
  timing over a pseudo-terminal, against our own radio paced at 38400 baud. A
  900-memory program and a restore, both read back: two seconds after the header,
  then 17.6 ms a block. A cable pulled during the backup leaves no file and
  writes nothing; one pulled during the write says so and names the backup.
- **The windows** (2026-12-27, by hand, in a browser with the driver's own output
  fed in): program, settings write, restore, download, identify, Cancel, a file
  from another region, and the memory options.

## What only a radio can say

- The clone itself: the entry keys, the two-second pause, the pacing, and whether
  DTR and RTS matter. Both simulated radios are ours, not Yaesu's.
- What a split with a half-kHz transmit frequency transmits on.
- Whether `ref_freq` matters, and to what.
- How the display shows the characters CHIRP allows and ADMS-10 does not.
- The four settings that rest on CHIRP alone.
