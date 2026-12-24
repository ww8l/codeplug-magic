# Icom IC-2730A and IC-2730E — Experimental

Issue #168. Nobody working on CodePlug Magic owns an IC-2730, so both models
ship **Experimental**. The app labels them, warns before every write, and
always reads a backup first. The hardware ladder has not been run. If you own
one, an issue saying what works is what moves it to ✓.

## Sources

- CHIRP `chirp/drivers/ic2730.py` and the Icom clone protocol in `icf.py`
  (GPLv3, CHIRP 7dd6b67), ported to `src-tauri/src/radios/icom_ic2730`.
- The two radio-written images CHIRP ships, `Icom_IC-2730A.img` (4 memories)
  and `Icom_IC-2730E.img` (26 memories from an operator's radio, CHIRP issue
  #12481). Copies are in the driver's `testdata/`.
- The IC-2730A/E manual (October 2024) and Icom's "EXMENU items and CI-V
  information" reference, for menu names, option lists and coverage.
- **Icom's CS-2730 Rev 1.10**, run in a Windows VM with no radio. CS-2730 normally
  refuses to start until it has read a radio once. Its first-run state is three
  registry values (`Setup\ModelType`, `Setup\Etc Data`, `Global\BBT`), and
  `Etc Data` carries a version index in bits 18–22 and a bit-count checksum.
  Index 0 is the USA version, the only one showing Auto Repeater. With those set
  it opens and saves `.icf` files, and the measurements below are its saves,
  diffed byte by byte.

## The session

Icom's clone protocol over the SP2 jack: the ID-5100's, which is
hardware-proven here, but with 2-byte frame addresses, because CHIRP packs a
`>H` address for an image under 64 KB. The whole 0x5340-byte image is read,
patched and written back.

The two models send the same model code and hold the same image. They differ
in the session (CHIRP 1ff87630, one owner's report):

| | IC-2730A | IC-2730E |
|---|---|---|
| ID query | 9600 baud, zero payload | 19200 baud, model code payload |
| end frame | `Icom Inc.4E` | `Icom Inc.4D` |

A radio queried as the wrong model either stays silent, and the error names
the other model, or ends its read with the other model's frame, which is
refused by name. Nothing is written in either case.

## Memories — where the app follows Icom, not CHIRP

Byte for byte, the E image's 26 memories show the radio keeping frequency and
offset in the **same units**:

- flags `00`: both in 5 kHz units;
- flags `09`: both in 6.25 kHz units, with bit 5 of the bank byte set.

Memory 25, 145.275 MHz with a +0.3625 MHz shift, is stored in 6.25 kHz units
even though 145.275 is on the 5 kHz grid, because the shift needs them.
CHIRP's writer sets the offset flag only when the offset is off the 5 kHz grid,
and writes the bare bank number. The app writes only the two shapes the radio
wrote, and refuses a channel that fits neither.

**Airband** (118–137 MHz) is stored in 8.33 kHz units. That includes 25 kHz
channels like 121.5, with frequency and offset flags `12` and bit 6 of the bank
byte set. This is CS-2730's encoding: it wrote it for channels typed into its
grid, and re-encoded the app's earlier 5 kHz airband record this way on save.
A 25 kHz channel is AM with the 25k step; one only on the 8.33 kHz grid is AM-N
with the 8.33k step, as CS-2730 chose for both. CHIRP writes airband in 5 kHz
units.

**Tuning step:** CS-2730 shows the nibble as 0 = 5k, 2 = 8.33k, 8 = 25k. 8 is
in the radio's empty-slot record and in every E memory; CHIRP's memory decode
reads it as 50k.

**Bank byte:** CS-2730 writes `1F 00` for a memory in no bank, and the bank
number with bit 7 clear for one in a bank. It rewrites the A image's factory
`9F FF` entries to that form on save. The app writes CS-2730's form for every
slot it programs, and leaves untouched slots alone.

For byte 8, which no source explains, the app writes `FF`, the radio's
empty-slot value.

## Evidence

- **Rebuild gate** (`real_images.rs`): every memory of both images, decoded to
  an app channel and programmed back, gives the same bytes. The only
  exceptions are the step nibble, byte 8 and an unused tone index. The bank
  table and bitmaps come back exactly.
- **CHIRP oracle** (`oracle.rs` + `scripts/icom_ic2730/chirp_oracle.py`), both
  models:
  - anchors: 0 field differences;
  - a 14-memory, 2-bank matrix: 0 unexplained bytes;
  - all 102 settings CHIRP also has: 0 bytes differ.

  The named departures are each an Icom encoding measured in CS-2730: the step
  nibble, byte 8, the 6.25 kHz offset units and bank bit, airband, and the
  bank form. Behind the airband one is a CHIRP bug: its `offset % 8333 == 0`
  test sets the 8.33 kHz offset flag on any zero offset.
- **CS-2730:**
  - It opened the app's 14-channel, 2-bank program and showed every frequency,
    shift, mode, name, tone, cross mode, DTCS polarity and bank assignment as
    written.
  - Saved back unchanged, it altered none of those 14 memory records or their
    bank entries. It did rewrite empty slots and its own state bytes above
    0x5060, which the app never writes.
  - Settings the app wrote read back on CS-2730's screens as written.
- **Session** (`protocol.rs`, `fake_tests.rs`): a fake radio that answers only
  at its model's rate and query, streams 2-byte-addressed frames at 38400 baud,
  and checks every upload frame. Program, settings-only write, restore and a
  refused clone all go through it. This proves the session matches CHIRP. It
  does not prove the radio.

## Settings: 105 fields

Every option of every key list, and each setting CHIRP lacks, was picked in
CS-2730 and the save diffed. Only CS-2730 has these:

| setting | where | stored |
|---|---|---|
| Auto Power OFF | 0x5002 | OFF/30/60/90/120 min = 0–4 |
| One-Touch PTT (Remote MIC), the manual's FUNC > PTT | 0x5005 | OFF/ON |
| Remote MIC F-1/F-2 during RX | 0x5042/3 | CS-2730's 16-entry list, e.g. Monitor = 7, BAND/BANK = 13 |
| Repeater Mode Hang Up Time | 0x505E bit 1 | OFF/ON |
| LCD Contrast | 0x502C | shown minus 1; offered 1–5 (see below) |

Fixed from CHIRP: on every mic and headset key, **T-CALL is 25 and DTMF DIRECT
TX is 24**. CHIRP's table has the two swapped, so choosing T-Call there writes
DTMF Direct. The Up/Down and headset lists have no DTMF DIRECT TX. These were
measured on UP across all 25 entries, with T-CALL spot-checked on DN, PLAY,
FWD and RWD.

Confirmed as CHIRP has them: Auto Repeater (0x5004, OFF/DUP/DUP.TON, on the
USA version), the TX key lists (—/LOW/T-CALL), and the scan timers. CS-2730
labels the temporary-skip time in minutes, where CHIRP says seconds.

Left to the radio:

- **Priority watch** (CHIRP's 0x5000/1). CS-2730 offers no such setting.
- **Contrast 6–10.** Black-background displays take only 1–5 (manual), and the
  image does not say which display a radio has. The form offers 1–5, and a
  stored 6–10 reads blank and is left alone.
- **Program-scan edges and links.** CHIRP's step code contradicts the memory
  record's, and these were not measured.

## Safeguards

- A backup read before every write, kept for "Restore backup…".
- A memory outside 118–174 or 375–550 MHz is refused before anything is sent.
  On the ID-5100, the same protocol's sibling, one such memory made the radio
  refuse the whole clone and factory-reset itself.
- Read-back and compare after every write. The radio's write counter at 0x5280
  is not held to it.
- A CHIRP `.img` restores only to the model CHIRP's metadata names.
