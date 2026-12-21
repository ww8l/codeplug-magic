# Yaesu FT-7800, FT-7900, FT-8800 and FT-8900 — Experimental models (#168)

Four models, one module (`src-tauri/src/radios/yaesu_ft7800`; `driver_key`
`yaesu_ft7800`, `yaesu_ft7900`, `yaesu_ft8800`, `yaesu_ft8900`). **They are
Experimental**: ported from CHIRP's `chirp/drivers/ft7800.py` (b63b38d1;
GPLv3-or-later, Dan Smith and the CHIRP contributors), then measured with
G4HFQ's programmers for these exact radios, but nobody here owns one. Nothing
about them has been confirmed on hardware. The app labels them and warns before
every write.

| | FT-7800 / FT-7900 | FT-8800 | FT-8900 |
|---|---|---|---|
| CHIRP class | `FT7800Radio` | `FT8800Radio` | `FT8900Radio` |
| Header | `AH016$Q$` (US), `AH016$u$` (EU FT-7900E) | `AH018$A$` | `AH008$` `81` `$` |
| Image | 31561 bytes: 8 + 493 × 64 + checksum | 22217: 8 + 347 × 64 + 1 | 14793: 8 + 231 × 64 + 1 |
| Memories | 999 here (000 is left empty) | 512 left + 512 right | 799 |
| Banks | 20 | 10 a side | none |
| Settings | 54 fields, 38 of 48 menus | 52, 34 of 47 | 43, 26 of 46 |
| TX (US) | 144–148, 430–450 MHz | the same | 28–29.7, 50–54, 144–148, 430–450 |

The FT-7800 and FT-7900 send the same header and hold the same map, so the clone
cannot tell one from the other. Their factory saves differ in one menu, LOCK: OFF
on the FT-7800, KEY + DIAL on the FT-7900.

## Sources

| Source | What it gave | Standing |
|---|---|---|
| CHIRP `ft7800.py` (b63b38d1) | Clone session, memory records, banks, some settings | One source, not proof |
| CHIRP's three test images | The anchors: 12, 70 and 12 memories | Radio-written |
| **G4HFQ's FTB7800 1.4.8, FTB7900 1.0.7, FTB8800 1.5.4, FTB8900 1.5.2** | Every settings bit, the skip and bank tables, the shift's width; read the app's images; the clone protocol | Second source, measured |
| G4HFQ's sample files | Factory-state saves: US FT-7800R, FT-7900R, FT-8800R, FT-8900R, EU FT-7900E | Radio-written |
| C. Minyard's `yaesuconf` | An FT-7800R map its author measured on his radio, and an empty image | Third source (FT-7800) |
| The four operating manuals | Menu census, options, defaults, clone procedure, specifications | Published |

G4HFQ retired in December 2020, made his programs free and published their
registration keys (no key is in this repository). They were installed in the
Windows VM from the archived copy of his own site. **Paid programmers exist and
were not used** (RT Systems' ADMS series).

## How the settings were measured

The programs open and save their own files, which are the clone image scrambled
(`scratchpad/yaesu_ft7800/unscramble.py`; it reproduces all five of his sample
files byte for byte). So images with **random settings bytes** were opened in
each program — 35 in FTB8800, 28 each in FTB8900 and FTB7800, 16 in FTB7900 —
its whole Configuration page read as text, and the bits solved for: the
narrowest field whose value determines what the page shows. A stored value a
program does not know leaves the previous file's text on screen, so a reading
that only repeats the last one is not evidence and was dropped. The FT-7900's
readings agree with the FT-7800's map throughout.

The check on the result is the factory saves: decoded with it, every menu reads
as its manual's default.

## The clone

The radio starts every transfer from its front panel. FT-7800 / FT-7900: hold
[MHz(PRI)] while switching on, F-7 CLONE, hold [BAND(SET)]; [V/M(MW)] sends,
[LOW(ACC)] receives (`--RX--`). FT-8800 / FT-8900: hold the left [V/M] while
switching on, CLONE START, [SET]; the left [V/M] sends, the left [LOW] receives
(`CLONE -RX-`). The exchange is the FT-60's: the header, then 64-byte blocks,
then the checksum byte (the sum of everything before it, mod 256), each answered
`06`, on a one-wire cable whose echo is read after every send. CHIRP's pacing is
kept (2 ms between bytes, 50 ms after each block).

A program is three trips to the panel in one session: the send key for the
backup, the receive key and Continue for the write, the send key for the
read-back, compared byte for byte. A restore reads first and refuses a file whose
header is not the radio's own, so a European save does not go to a US radio.

RTS and DTR are held high, as CHIRP does, because some cables are powered from
them. Bytes before the model code are skipped: the app is already listening while
the operator switches the radio on.

## Memories

The FT-7800's record is the FT-60's, bit for bit, so that encoder builds it; the
FT-8800 and FT-8900 hold the same fields repacked. Modes FM, NFM and AM; four
power levels (High, Mid1, Mid2, Low; a plain "Mid" is Mid1); Tone, TSQL and DCS,
plus the three split-tone modes on the FT-7800 and FT-7900. Frequencies on 5 kHz
and 12.5 kHz steps only, anything finer is excluded with that reason.

- **The FT-8800 gets the codeplug on both sides.** Its left and right bands each
  recall only their own 512 memories, so the same channels and the same banks go
  to both.
- **Shift: 12 bits.** CHIRP reads the FT-8800's and FT-8900's shift from the top
  bits of four name cells and the FT-7800's from one byte, both of which wrap
  above 12.75 MHz. The programs read all six cells and both bytes.
- **Scan skips are one table per Hyper Memory** — five on the FT-7800, six a side
  on the FT-8800, left and right alternating from 0x50C8. CHIRP has the first
  FT-7800 table only, and for both sides of the FT-8800 the table at 0x51C8,
  which is the left side's Hyper 2. The app keeps a memory's skips when the same
  frequency goes back into its slot, and clears all of them otherwise.
- **The FT-8800's right-side banks** are ten tables of their own at 0x4E48. CHIRP
  points both sides at the left's.
- **Transmit off is not a value these radios have.** Such a channel is written
  simplex and named in the report.
- **Split tones on the FT-8800 and FT-8900**: a channel that sends a CTCSS tone and
  listens for something else keeps the tone it sends. One that sends DCS without
  listening for the same code is left out with that reason: the radio's DCS also
  mutes the receiver, so it would open the repeater and hear nothing.
- **What the radio cannot store is left out up front**, named with its reason in
  the preview: two different tones on a TSQL channel, two codes on a DCS one, or a
  transmit frequency off the radio's steps.
- **Memory 1 must hold a channel**, the FT-60's rule: every factory save has one.

## Settings

Where the programs and CHIRP disagree, the app follows the programs; in each case
the factory saves or a third source side with them:

- **FT-7800 scan resume (37)** is two bits. CHIRP reads one, so it shows the
  factory BUSY as HOLD and cannot set BUSY.
- **FT-7800 ARTS interval (3)**: 0 is 25 seconds. CHIRP has it reversed.
- **INT CD / INT MR (19, 20)** and the FT-8800's and FT-8900's twins: the code is
  the high nibble. CHIRP's and `yaesuconf`'s names have it the other way.
- **FT-8800 ARTS beep (3)** is one bit, IN RANGE or ALWAYS. CHIRP lists three
  values, "off" first.
- **FT-8800 and FT-8900 RF squelch (32)**: OFF, S-2, S-5, S-9 and S-FULL are
  stored 0, 1, 4, 8 and 9, one nibble a side.

Not offered:

| Menus | Why not |
|---|---|
| FT-7800 / 7900: 6, 9, 23, 24, 33, 39, 40, 42, 44, 47. FT-8800: 6, 10, 25, 33, 36, 37, 38, 40, 41, 44, 46. FT-8900: 6, 10, 25, 33, 36, 37, 39, 40, 43, 45 | Per memory or per band VFO: tone, shift, step, name, skip, width, clock shift |
| FT-8800 45, FT-8900 44 (X-RPT) | Switches cross-band repeat on; an action, not a setting |
| **FT-8800 / FT-8900 11 DCS.N/R** | FTB8800 and FTB8900 know two of its four stored values, and CHIRP none |
| FT-8900 2, 4, 12, 26, 27, 35, 42, 46 | FTB8900 shows them per Hyper Memory only; where the radio keeps the current one was not measured |
| FT-7800 / 7900 microphone keys' **RPTR** choice | FTB7800 reads it at 25, CHIRP and `yaesuconf` at 42. A stored one reads blank and is kept |

Several menus are also stored in each Hyper Memory. The app writes the radio's
current values and leaves the Hyper Memories, VFOs, Home channels and PMS edges
as they were read.

## Open, for a radio

- The RPTR key value, 25 or 42 (FT-7800 / FT-7900).
- DCS.N/R on the FT-8800 and FT-8900.
- Whether a Hyper Memory recall brings back its own copy of a menu the app has
  just written.

## Evidence

- **Anchors** (`real_images.rs`): all 94 memories of CHIRP's radio-written images
  re-encode byte-identically, names and skips included, on every side; the
  FT-7800's whole image rebuilds from its channels and two banks; all settings
  re-encode unchanged. The factory saves' settings blocks read as the manuals'
  defaults.
- **CHIRP oracle** (`oracle.rs` + `scripts/yaesu_ft7800_family/chirp_oracle.py`),
  PASS for its three classes: the anchors decode alike, an 11- or 13-memory
  matrix with two banks is 0 bytes different, and the settings CHIRP also has (24
  on the FT-7800, 15 on the FT-8800) are stored alike. The one departure is the
  FT-8800's right-side banks.
- **G4HFQ's programs** opened the app's images: every matrix memory as written,
  on both sides of the FT-8800, and every setting as written on all four models
  apart from RPTR, which led to its removal.
- **Protocol**, against a mock radio on a named pipe that echoes like the cable
  (their serial library's port calls stubbed in-process, their own code
  untouched): FTB8800 read the FT-8800 image (349
  pieces: header, 347 blocks, checksum byte, each answered `06`) and wrote it back
  the same way, ending in the same checksum; FTB7800 read the FT-7800 image (495
  pieces). Their prompts name the same keys as the manuals and this app.
- **The forms** were driven in a browser with these images' values (the app's
  back end stubbed): all 54, 52 and 43 fields appear, and saving changes none.
- **Mock-radio tests** (`fake_tests.rs`) on all four models: the key order of a
  program, settings write and restore, the backup and read-back, a cable that
  does not echo, another radio's header, a refused or dropped block, a cancelled
  write, and a codeplug refused before anything is sent.

**Not done:** any radio (the hardware ladder, new-radio §7); FTB7900's and
FTB8900's side of the protocol; the running desktop app.
