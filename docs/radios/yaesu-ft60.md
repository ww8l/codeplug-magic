# Yaesu FT-60 — Experimental model (#168)

One model, one driver module (`src-tauri/src/radios/yaesu_ft60`, `driver_key`
`yaesu_ft60`). **It is Experimental**: ported from CHIRP's
`chirp/drivers/ft60.py` (b63b38d1; GPLv3-or-later, Dan Smith, with settings by
K. Arvanitis and the CHIRP contributors), checked against the FT-60R Operating
Manual and against KC8UNJ's FT-60 Commander, a programmer for this radio, but
nobody here owns one. Nothing about it has been confirmed on hardware. The app
labels it and warns before every write.

| | |
|---|---|
| CHIRP class / MODEL | `FT60Radio` / `FT-60` |
| Image | 28617 bytes: 8-byte header (`AH017…`), 447 × 64, the checksum byte |
| Checksum | sum of 0x0000–0x6FC7, mod 256, at 0x6FC8 |
| Memories | 1000, 6-character names; PMS L1–U50 kept as read |
| Banks | 10, one bit per memory per bank; each channel list becomes a bank, a channel in two lists in the first one's |
| Settings | 50 fields: 32 of the manual's 56 Set Mode menus, 9 DTMF memories, 10 bank-link switches |
| TX / RX | 144–148, 430–450 MHz / 108–520, 700–999.99 MHz less 824–849 and 869–894 (FT-60R, cellular blocked) |

## Sources

| Source | What it gave | Standing |
|---|---|---|
| CHIRP `ft60.py` (b63b38d1) | Clone session, memory record, names, skips, banks, settings bits | One source, not proof |
| CHIRP `tests/images/Yaesu_FT-60.img` | The anchor: 64 named memories | Radio-authored (committed 2012, before CHIRP read any setting) |
| FT-60R Operating Manual | Menu census, option lists, defaults, clone procedure (p. 65), specifications (p. 79) | Published |
| **KC8UNJ's FT-60 Commander 1.0.0** (free, from the author's site) | Read and wrote the clone, both directions, against a mock radio in the VM; read the app's images; wrote probe memories and settings | Second source, measured |

**Paid programmers exist and were not used.** Yaesu's programmer for the FT-60
is RT Systems' ADMS-1J, sold with its cable, and G4HFQ's FTB60 is also paid.

## The clone

The radio starts every transfer from its front panel: [MONI] held while
switching on, F8 CLONE, [F/W]. A read is [PTT] on the radio after the app is
listening; a write is [MONI] (`--RX--`) first, then the app sends. The radio
sends the header, waits for `06`, then each 64-byte block and finally the
checksum byte alone, each after the host's `06`; a write is the same pieces,
each answered `06`. FT-60 Commander's prompts are the same steps, and its
reads and writes against the mock radio were exactly this framing: 449 pieces,
449 `06`s, its own checksum equal to the image's.

The cable is one wire, so the host hears every byte it sends. CHIRP reads that
echo back after every send and stops on a missing or wrong one; so does the
app. FT-60 Commander expects it too: its write log shows `41 48 30 31 37 24 0A
00 06`, the echo of its header and then the radio's ACK. Beyond CHIRP: the
header must carry `AH017` before anything is acknowledged, the checksum is
checked on every read and before every write, and a write recomputes it. Bytes
before the model code are skipped, since the app is already listening while the
operator switches the radio on. RTS and DTR are held high, as CHIRP does, because
some cables are powered from them.

Identify is a read too — the FT-60 says nothing until its [PTT] sends —
so the Program dialog shows the same step for it. A program is three trips to the front panel in one session: [PTT] for the
backup, [MONI] and Continue for the write, [PTT] for the read-back, which is
compared byte for byte. A restore reads first, so an FT-60 must be on the
cable, and a CHIRP `.img` is accepted only when its metadata says FT-60.

## Memories

The record is CHIRP's 16 bytes. Frequencies are three BCD bytes in 10 kHz
units with two flags in the top bits (+5 kHz, and a 12.5 kHz-step frequency),
so every 5 kHz and 12.5 kHz frequency is storable and nothing finer: a 6.25
or 2.5 kHz channel is excluded with that reason, where CHIRP would silently
move it.

- **Modes:** FM, NFM, AM.
- **Power:** High, Mid, Low (5, 2, 0.5 W); unset is High.
- **Shift:** + and − in 50 kHz units. A shift that is not a multiple of
  50 kHz is written as a split, which holds it exactly. Duplex "off" is TX
  inhibit.
- **Tones:** one CTCSS tone and one DCS code serve both directions. Tone,
  TSQL and DCS, and the cross modes Tone→DCS, DCS→Tone and DCS→ (encode
  only). A cross mode whose two halves are the same tone or code is the
  radio's TSQL or DCS and is written so. A cross mode the radio lacks keeps its TX half (Tone→Tone with two
  tones becomes Tone; DCS→DCS with two codes becomes DCS→). TSQL with two
  different tones, or DCS with two different codes, is left out of the codeplug
  with that reason. DCS
  polarity is the radio's global DCS.N/R menu, so a channel's own polarity is
  not written.
- **Names:** the radio's 64-cell character set; lower case is upper-cased and
  characters it lacks are dropped (CHIRP's `filter_name`).
- **Step:** a slot already holding the frequency keeps its own step (the
  anchor has 5 kHz frequencies stored with a 12.5 kHz step); otherwise 5 kHz,
  or 12.5 kHz where 5 kHz does not reach.
- **Scan skip** and **clock shift** (byte 4's top bit, menu 9, which FT-60
  Commander keeps per memory): kept only when the slot already held the same
  frequency (the same channel written back); any other channel gets none, so
  it does not inherit a skip set for whatever used the slot before.
- **Byte 10 of a new record is `0F`.** All 1000 records of the radio-written
  image hold `0F` there, used or not, and every new memory FT-60 Commander
  writes does too; CHIRP alone writes `00`. Nothing names the byte. This is the
  one byte where the app's memories differ from CHIRP's.
- **Full replace:** every memory the codeplug does not fill is cleared the way
  CHIRP clears one (the used bit). Memory 1 must hold a channel: a codeplug
  that leaves it empty is refused, as FT-60 Commander refuses it ("Added code
  to prevent Memory #1 from being empty"). The ten banks are rewritten from the
  codeplug's lists in order; a channel in two lists goes in the first one's
  bank only (the radio could hold it in both; the app's list resolver gives it
  to one), and an eleventh list is programmed but in no bank, named in the
  report.

## Settings

The radio's Set Mode has **56 menus**. The clone image reaches all of them;
CHIRP exposes 33, and 32 of those are here:

1 APO, 2 AR BEP, 3 AR INT, 4 ARS, 6 BEEP, 7 BELL, 8 BSY.LED, 14 DCS.N/R,
15 DT DLY, 16 DT SPD, 17 DT WRT (nine memories), 19 EDG.BEP, 21 I NET,
22 INT CD, 23 INT MR, 24 LAMP, 25 LOCK, 26 M/T-CL, 30 PAG.ABK, 35 RESUME,
36 REV/HM, 37 RF SQL, 39 PRI.RVT, 41 RXSAVE, 42 S SRCH, 43 SCN MD, 44 SCN.LMP,
51 TOT, 52 TX.LED, 53 TXSAVE, 54 VFO.BND, 56 WX ALT — plus the bank-link scan
switch for each of the ten banks, which has no menu.

The other 24:

| Menus | Why not |
|---|---|
| 13 DCS.COD, 38 RPT.MOD, 40 RX MOD, 45 SHIFT, 47 SPLIT, 48 SQL.TYP, 49 STEP, 50 TN FRQ | Per memory or VFO: set by the channels |
| 27 NAME, 28 NM WRT | Memory names: set by the channels |
| 9 CLK.SFT, 46 SKIP, 55 WID.NAR | Per memory (FT-60 Commander's "MAIN GRID"), kept as the radio has them |
| 12 DC VLT | A reading, not a setting |
| **5 BCLO** | **Disputed:** CHIRP puts it at 0x3E bit 5; FT-60 Commander reads and writes it at 0x3D bit 5, measured both ways (BCLOFF → BCL ON → BCLOFF). Only a radio can say which |
| 10 CWID, 11 CW WRT, 18 EAI, 20 EMG S, 29 PAGER, 31 PAG.CDR, 32 PAG.CDT, 33 PSWD, 34 PSWD W | Not in CHIRP. FT-60 Commander edits some of them; not measured |

Where FT-60 Commander disagrees with CHIRP and a second source agrees with it,
the app follows FT-60 Commander:

- **RF SQL (37)** has nine values: OFF, S-1 … S-7, S-FULL, so S-FULL is stored
  8. FT-60 Commander shows exactly that (stored 0, 1, 2, 6, 7, 8 read OFF,
  S-1, S-2, S-6, S-7, S-FULL; stored 9 reads nothing), and the manual's list
  has nine entries too. CHIRP lists ten (S-1 … S-8, S-FULL) and writes S-FULL
  as 9. The manual's list has S-8 where FT-60 Commander has S-7; stored 7 is
  labelled S-7 here, as FT-60 Commander shows it.
- **I NET (21):** OFF is stored 0, COD 2, MEM 3 — FT-60 Commander's own
  writes, and the radio-written anchor holds 0 at the manual's default,
  INT.OFF. CHIRP writes OFF as 1 (and shows the anchor's 0 as MEM, through an
  index of −1). A stored 1 reads blank.
- **INT CD (22):** CODE 0–F, as both CHIRP and FT-60 Commander offer; the
  manual lists 0–9.

Also from the app's own reading: **LOCK (25)** is stored as shown + 1 (CHIRP;
FT-60 Commander reads the anchor's stored 3 as LK K+D too), and **BEEP (6)** is
CHIRP's two bits added together; a pairing neither can name reads blank.

A blank field leaves the radio's value alone, and a profile read off a radio
re-encodes to that radio's own bytes.

## Open, for a radio

- **NFM.** CHIRP's narrow bit (byte 0 bit 5) is written for NFM. FT-60
  Commander does not read it (an NFM memory shows as FM, TX Dev NORM), and its
  own TX Dev NARROW changed no byte of the record when it wrote it, so it
  neither confirms nor contradicts CHIRP.
- **Duplex "off".** CHIRP's TX inhibit (duplex 5); FT-60 Commander has no such
  value and shows it as simplex.
- **BCLO's bit** (above).
- **RF SQL stored 7:** S-7 (FT-60 Commander) or S-8 (the manual's list).

## Evidence

**Anchor** (`program::tests`): all 64 memories of CHIRP's radio-written image,
and their names, decode and re-encode byte-identically, and the whole image
rebuilt from those channels is the image. Its settings decode to the manual's
defaults where the owner left them (TOT 6 min, INT CD 1, DT DLY 450 ms, ARS on,
RESUME BUSY, RX SAVE 200 ms, SCN LMP on, I NET OFF) and re-encode unchanged.

**CHIRP oracle** (`yaesu_ft60::oracle` + `scripts/yaesu_ft60/chirp_oracle.py`,
CHIRP b63b38d1), PASS:

```
anchor: 64 memories compared
matrix: 16 memories, 2 banks, 0 bytes differ (+ 16 fresh records with byte 10 = 0F where CHIRP writes 00)
settings: 50 set, 0 bytes differ
```

The matrix covers FM / NFM / AM, +, −, split and off, Tone, TSQL, DCS and the
three cross modes, the three power levels, both frequency flags, 800 MHz, the
UHF and 999.990 MHz edges, name symbols, and a memory in two banks; the whole
image including the checksum is compared. Settings: every field set to a value
the anchor does not hold, through CHIRP's own `set_settings()`.

**FT-60 Commander 1.0.0** (KC8UNJ, `kc8unj.com`, run in the Windows VM against
`scratchpad/yaesu_ft60/vm/piperadio60.ps1`, a mock radio on a named pipe that
echoes like the cable; its MSComm serial calls stubbed in-process, its own
code untouched), 2026-12-20:

- Read CHIRP's anchor and the app's matrix and settings images; its checksum
  agreed with the app's every time.
- The app's matrix, compared from its CSV export
  (`scratchpad/yaesu_ft60/vm/vendor_compare.py`): all 16 memories and both
  banks as written — frequency, shift, tone mode, tone, code, power, AM, tag,
  bank membership — with the listed departures only (NFM shows as FM; TX off
  shows as simplex; `= ? @` show as `#`).
- The app's settings, read off its Set Mode grid: every field as written except
  BCLO and RF SQL S-FULL (stored 9 then), which led to the changes above.
- Its writes of probe memories gave clock shift = byte 4 bit 7, skip SKIP /
  ONLY = 1 / 2, name hidden = `use_name` cleared, AM = `0x10`, REV TN = tone
  mode 3, and byte 10 = `0F` on every new record.

**Mock radio** (`yaesu_ft60::fake_tests`): a radio on a one-wire cable that
echoes, driven by the session — the key order of a program, settings write and
restore, the backup, the read-back, a cable that does not echo, another radio's
header, a refused or dropped block, a cancelled write, and a codeplug refused
before anything is sent. It proves the session matches the protocol CHIRP and
FT-60 Commander speak, not the radio.

**Not done:** any radio (the hardware ladder, new-radio §7); the paid ADMS-1J.
