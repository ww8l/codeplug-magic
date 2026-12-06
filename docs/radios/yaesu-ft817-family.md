# Yaesu FT-817, FT-817ND and FT-818ND — Experimental models (#168)

Three models on one driver module (`src-tauri/src/radios/yaesu_ft817`). **They
are Experimental**: ported from CHIRP's `chirp/drivers/ft817.py` and `ft818.py`
(b63b38d1; GPLv2-or-later, by Filippi Marco IZ3GME, Vinny Stipo and the CHIRP
contributors) and checked against G4HFQ's FTBasicMMO, a clone programmer for
these radios, but nobody here owns one. Nothing about them has been confirmed
on hardware. The app labels them and warns before every write.

| Model | `driver_key` | CHIRP classes / MODEL | Image (export / US) | Blocks | Settings |
|---|---|---|---|---|---|
| Yaesu FT-817 | `yaesu_ft817` | `FT817Radio` / `FT-817` | 6509 / — | 2, 40, 208, 182, 208, 182, 198, 53, 40 × 130, 118, 118 | 60 |
| Yaesu FT-817ND | `yaesu_ft817nd` | `FT817NDRadio` / `FT-817ND`, `FT817NDUSRadio` / `FT-817ND (US)` | 6521 / 6651 | as the FT-817, last block 130; US + 130 | 61 |
| Yaesu FT-818ND | `yaesu_ft818nd` | `FT818Radio` / `FT-818`, `FT818NDUSRadio` / `FT-818ND (US)` | 6573 / 6703 | 2, 40, 208, 208, 208, 208, 198, 53, 40 × 130, 118, 130; US + 130 | 61 |

TX is the manuals' amateur bands, 160 m–70 cm; the US radios' five fixed 60 m
channels are not memories. RX is the receiver's coverage, which is also the
radio's own `freq_range` table (CHIRP `VALID_BANDS`): 0.1–56, 76–154 and
420–470 MHz. 76–108 MHz is broadcast FM and takes FM only.

**US or export is the radio's to say, not the operator's.** A US FT-817ND or
FT-818ND sends one more 130-byte block (the 60 m channels). CHIRP has separate
"(US)" models and errors on the wrong one; here the read takes the extra block
if it comes, so one model covers both. A restore checks the radio's kind
against the file's before a byte is written.

## Sources

| Source | What it gave | Standing |
|---|---|---|
| CHIRP `ft817.py` + `ft818.py` (b63b38d1) | Clone session, block tables, memory record, settings | One source, not proof |
| CHIRP `tests/images/Yaesu_FT-817.img`, `_FT-817ND.img`, `_FT-817ND_US.img`, `_FT-818.img` | The anchors (below) | Radio-authored |
| **G4HFQ's FTBasicMMO 1.3.7** | The clone's framing and block tables for all five models, both directions; its reading and writing of memory records | Second source, measured |
| KA7OEI's and FT817COMM's FT-817 EEPROM maps | Settings addresses and codings, cross-checked | Third and fourth sources |
| Yaesu FT-817ND and FT-818ND operating manuals | Menu census, ranges, defaults, clone procedure | Published |

**Paid programmers exist and were not used.** RT Systems' ADMS-4A and Yaesu's
YPS-818 program these radios; neither was bought for this work.

**The vendor programmer.** FTBasicMMO has been free since December 2020; its
author published a registration key, and the copy in the VM was registered
with it (the key is in no file here). Its serial library is ADONTEC SuperCom,
whose comm calls fail on a named pipe, so the DLL's kernel32 imports were
stubbed in-process — no change to FTBasicMMO's own code. It was driven against
a mock radio on a named pipe (`scratchpad/yaesu_ft817/vm/piperadio817.ps1`)
that does nothing until a key is pressed, as the radio does.

## Protocol (CHIRP `_clone_in` / `_clone_out`)

9600 8N1, no handshake. The operator puts the radio in CLONE MODE (hold
[MODE◄] and [MODE►] while switching it on) and then:

- **read** — the app listens, the operator presses **[A]**; the radio sends
  `[block#][data][sum8(data)]` and waits for `06` after each block;
- **write** — the operator presses **[C]** (the radio shows RX) and clicks
  Continue; the app sends the same frames and the radio answers each `06`.

FTBasicMMO, measured in the VM for FT817, FT817ND, FT817NDUS, FT818ND and
FT818NDUS: the same framing, the same block tables, `06` per block both ways;
its first write frame is `00 D8 BF 97`. Its prompts agree with CHIRP's and
the manuals' (power on holding both MODE keys, [A] to send, [C] to receive).
It keeps the port open after a read and reopens it for the write; the app
keeps one port open for the whole session.

A program is three trips to the front panel in one session: [A] for the
backup, [C] + Continue for the write, [A] for the read-back, which is compared
byte for byte. A settings write that changes nothing stops after the backup.
A restore reads the radio first, refuses a backup of the other kind, writes,
and reads back.

A radio of another model is named rather than reported as a broken cable: the
block that fails tells which model's table it fits (an FT-817ND on the
FT-818ND model fails at block 3, 182 bytes where 208 were expected).

## Channels

200 memories, 8-character tags, one TX power for the whole radio (a setting,
not per memory). FM, NFM, AM, USB, LSB and CW are written; DIG, PKT and CWR
memories the radio holds read as themselves and are replaced like any slot the
codeplug does not fill. One CTCSS tone serves both directions; a Cross channel
keeps its TX half. A slot the codeplug leaves empty is hidden the way the
radio erases one (record and filled bit kept); memory 1 cannot be emptied
(CHIRP: an empty image can brick the radio). PMS edges, VFOs, HOME, QMB and the
60 m channels go back exactly as read.

The encoder starts from the record already in the slot and changes only what
the channel says, so a radio's own memories re-encode to its own bytes; a slot
that never held a record gets CHIRP's fresh record (steps `0x88`, tone 88.5).
A zero shift ("+" 0 MHz, the FT-817ND US image's memory 1) is kept when it goes
back into the slot that already holds it. Anywhere else, a channel that says
"+" or "−" with no offset is written as simplex, since that is how it transmits.

### The `is_duplex` conflict — for a radio to settle

Three memories of CHIRP's FT-817ND image (42, 58, 84: "RU+4A", "RU+12A",
"RU+25A", each with a tone) hold `duplex = +` and a 1.6 MHz offset with
`is_duplex` clear. **CHIRP reads them as simplex; FTBasicMMO reads them as
Plus 1.6** (its CSV export of that image). The app follows FTBasicMMO, as
this project does where the programmer and CHIRP disagree, and decodes the
shift from the duplex bits alone. What it writes is a record both read the
same way: `is_duplex` set for +, − and split (CHIRP needs it; FTBasicMMO
ignores it on reading), both cleared for simplex, and a slot already holding
the same shift keeps its own `is_duplex`. **Which reading the radio makes is
not known.**

### What FTBasicMMO's writer does that the app does not

FTBasicMMO normalises every memory record it writes: `is_duplex` cleared for
split, the step byte set from the mode and raster, the tone index zeroed when
the tone is off, `tx_mode` and `tx_freq_range` zeroed unless split, two
unnamed fields zeroed, hidden slots filled with `FF`. Neither program reads a
meaning into those bytes for a memory channel, so the app keeps the radio's
own. On a US FT-817ND it also moves 60 m channel 3 from 5.368 to 5.3585 MHz, in
the 60 m block and in a second copy at `0x192A` (the 2012 US 60 m change). The
app does not touch the 60 m channels; that change is noted, not copied.
Settings, VFOs and bitmaps it leaves alone, and it does not edit settings.

## Settings (60 / 61)

Generated by `scripts/yaesu_ft817_family/gen_settings.py` from CHIRP's own
`get_settings()` (`FT817NDUSRadio`, which offers EMERGENCY), then corrected
and pruned by the second sources; the same run writes
`radios/yaesu_ft817/settings_table.rs` and the two schemas
(`src-tauri/src/yaesu_ft817/ft817.json` for the FT-817,
`ft817nd.json` for the FT-817ND and FT-818ND). The settings block is
`0x04–0x29` in all three layouts (EEPROM address − `0x53`); the CW ID call
sign moves with the layout.

**Census.** The FT-817ND and FT-818ND manuals list 57 menus. The forms carry
48 of them — 47 plus EMERGENCY (menu 28, US radios only) — as 54 fields (menu
07 is six antenna selections), plus TX power and seven panel functions (VOX,
BK, KYR, AGC, NB, meter, ARTS): 61. The FT-817 form drops EMERGENCY (60) and
offers two colours. Not offered:

| Menus | Why |
|---|---|
| 06, 23, 30, 42, 47, 48 | Per-VFO or per-band values (stored in the VFO records, not the settings block) |
| 35 | Memory tags — the channels' names |
| 24 DIG DISP, 27 DIG SHIFT | Byte order disputed: CHIRP reads `il16`, KA7OEI and FT817COMM high byte first; every image holds 0 |
| Panel PRI, DW | Bit positions disputed: KA7OEI and FT817COMM put DW at bit 3 and PRI at bit 4, CHIRP the reverse |
| Panel scan mode | Codes disputed (10/11 against CHIRP's index), and it is the scan in progress, not a setting |
| Panel SPL, FST, LOCK | Operating state of the keys, not settings |

**Corrections to CHIRP, each from a second source:**

- VOX GAIN is 1–100 (menu 51 in both manuals, and KA7OEI); CHIRP takes 0.
- EMERGENCY (`0x11` bit 5) exists on a US radio only — CHIRP offers it on its
  "(US)" models alone. The radio says which kind it is, so on an export
  radio's image the field reads blank and a value for it is refused and named.
- The original FT-817 has Blue and Amber only (its manual); the ND and 818
  manuals list Blue, Amber and Violet (CHIRP's two bits). Blue = 0 and
  Amber = 1 are anchored by FT817COMM; Violet = 2 is CHIRP and the manuals'
  order.
- The call sign is upper-cased before it is checked against CHIRP's alphabet
  (0–9, A–Z, space).

**Agreements worth recording**, checked against the manual defaults in nine
radio-written settings blocks: VOX delay raw 5 = 500 ms (CHIRP's ×100 ms is
right; KA7OEI is off by one); Mic Scan at `0x14` bit 7 (CHIRP and FT817COMM;
KA7OEI's `0x16` is wrong); contrast stored = shown + 1; CW delay ×10 ms; CW
speed 4 + raw; pitch 300 + 50 × raw; weight 1:2.5 + raw / 10; the carrier
points are signed bytes (CHIRP and FT817COMM).

**Refusals are named.** A value the radio cannot take — VOX gain 0, a fourth
colour, a call sign with a `/`, a carrier of 31 — is not written, and the
report says which field and why. A stored value the form cannot show reads
blank, and a blank leaves the radio's bytes alone. A value that reads back as
what the radio holds is not rewritten, so a profile read off a radio re-encodes
to that radio's own bytes.

## Evidence

**Anchors.** CHIRP's four images, byte-identical to their first commits (2012;
the FT-818 2018). The FT-817, FT-817ND and FT-817ND US images are
radio-written (their unknown bits are set in ways no encoder produces); the
FT-818's memories are CHIRP-written and its settings the radio's. An FT-818ND
US image is synthesised in the tests from the FT-818ND's plus the FT-817ND
US's 60 m block (CHIRP reuses the struct). FTBasicMMO's five sample files
(radio-read; memory 1 is the factory record) were decoded in the scratchpad and
are not committed.

- Every record of every anchor re-encodes byte-identically; every memory the
  channel library can carry re-encodes through it to the radio's bytes; a
  program of a radio's own channels changes nothing but the visible bits of its
  DIG/PKT memories. 312 visible memories across the four images.
- Every anchor's settings decode and re-encode to its own bytes, and decode as
  CHIRP shows them.

**CHIRP oracle** (`yaesu_ft817::oracle` + `scripts/yaesu_ft817_family/chirp_oracle.py`),
for the FT-817, FT-817ND, FT-817ND US and FT-818ND:

- CHIRP decodes every visible memory of each anchor as we do — 312, the only
  differences memories 42/58/84 (above);
- a 12-memory matrix (FM simplex, USB, LSB, CW, AM air, broadcast FM, 6 m,
  − shift with tone, + shift TSQL narrow, DCS 754, split 145.8/435.9, an
  unnamed narrow channel) written onto each anchor with memories 2–200
  emptied: **0 bytes differ** from CHIRP's own image of it;
- every field of the form set to a value the anchor does not hold, through
  CHIRP's `set_settings`: **0 bytes differ** (60 settings on the FT-817, 61 on
  the ND US, 60 on the export ND and the 818, where EMERGENCY reads blank).

**Vendor oracle.** FTBasicMMO opened the matrix images above with Read Disk
File (rig set to FT817, FT817ND, FT817NDUS and FT818ND) and exported its CSV:
all 13 memories of each, frequencies, modes, shifts and offsets, split TX,
CTCSS encode vs encode+decode, DCS codes, narrow FM and tags, as written, and
no other rows (`scratchpad/yaesu_ft817/wire/vendor_compare.py`).

**Mock radio** (`yaesu_ft817::fake_tests`): the radio FTBasicMMO was driven
against, modelled in the tests — nothing until a key is pressed, its own block
table, `15` to a bad frame. The test operator presses what the app tells them
to, when. It proves the session's sequencing: one [A] per read; [A] [C] [A]
for a program and a settings write; nothing sent before RX is asked for; a
radio that was never put in RX keeps nothing; a refused or dropped block stops
the write and names the backup; another model's radio is named; a backup of
the other kind is refused before writing; a CHIRP `.img` with its metadata is
restored only onto the model CHIRP names. **It proves the port matches what
CHIRP and FTBasicMMO believe, not the radio.**

## Not verified

- **Hardware: nothing.** No read, write or settings change has touched a real
  FT-817, FT-817ND or FT-818ND. Ladder step 7 is skipped.
- The `is_duplex` reading of memories 42/58/84 (FTBasicMMO against CHIRP).
- Violet's value (2) on the FT-817ND and FT-818ND: CHIRP and the manuals'
  order only.
- EMERGENCY's effect, and whether an export radio ignores its bit.
- What a US radio does with an export image or the reverse: the app refuses
  both before writing, so it is never tried.
- The FT-818ND US layout has no radio-written image anywhere; the FT-818ND's
  plus the 60 m block is an inference CHIRP also makes.
- The settings were not checked in a vendor programmer: FTBasicMMO does not
  edit them, and the paid ones were not used.
