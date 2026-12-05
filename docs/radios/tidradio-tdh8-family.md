# TIDRADIO TD-H8 family — the Experimental models (#168)

Five radios on one driver (`src-tauri/src/radios/tidradio_tdh8`), which speaks
the hardware-verified **TD-H3**'s clone protocol. Each has a model folder of its
own. **All five are Experimental**: they are ported from CHIRP's
`chirp/drivers/tdh8.py` (b63b38d1, 2026-11-29; GPLv2-or-later), and nobody here
owns one. Nothing about any of them has been confirmed on hardware. The app
labels them and warns before every write.

| Model | `driver_key` | CHIRP class / MODEL | Magic | Ident | Layout | Power | Bands (MHz) | AM | Settings |
|---|---|---|---|---|---|---|---|---|---|
| TIDRADIO TD-H8 | `tidradio_tdh8` | `TDH8` / `TD-H8` | `PVOJH\x1c\x14` | `P31183` | H8 | Low / Med / High | 136–175, 400–521 | no | 57 |
| TIDRADIO TD-H8 HAM | `tidradio_tdh8ham` | `TDH8_HAM` / `TD-H8-HAM` | `PVOJH\x1c\x14` | `P31185` | H8 | Low / Med / High | TX 144–149, 420–451; RX 136–174, 400–521 | no | 59 |
| TIDRADIO TD-H8 3rd Gen | `tidradio_tdh8g3` | `TDH8_3rd_Gen` / `TD-H8` | `PVOJH\x3c\x14` | `P31183` | H3 | Low / Med / High | TX 136–600; RX 18–600 | yes | 57 |
| TIDRADIO TD-H8 3rd Gen HAM | `tidradio_tdh8g3ham` | `TDH8_3rd_Gen_HAM` / `TD-H8-HAM` | `PVOJH\x3c\x14` | `P31185` | H3 | Low / Med / High | TX 144–149, 420–451; RX 18–136, 144–149, 149.99–419.99, 420–600 | yes | 57 |
| Radtel RT-730 | `radtel_rt730` | `RT730` / `RT-730` | `PGOJH\xc3D` | `P31183` | RT730 | Low / Med / High | TX 136–630; RX 10–630 | yes | 30 |

Bands are CHIRP's `valid_bands` with the transmit limits CHIRP's own
`get_tx_bands` applies; they are not the manufacturers' spec sheets. A channel
outside the TX bands is programmed receive-only, as CHIRP does. **The RT-730's
retailers advertise TX 144–148 and 420–450 only**; CHIRP lets it transmit from
136 to 630, and the seed follows CHIRP (Tim, 2026-12-04: keep CHIRP's bands). Its
manual prints no band table.

**Not added:**

- **TD-UV68.** Deferred. CHIRP's `get_settings` crashes on this model: its
  MODEL is in neither `H8_LIST` nor `H3_LIST`, so it falls into a branch that
  reads `mic`, a field its `MEM_FORMAT` does not have. Its settings path has
  never run upstream, so there is nothing to port it against.
- **The GMRS units** (ident `P31184`: TD-H8-GMRS and the 3rd-gen GMRS) are
  skipped. GMRS channel rules are not something this app models. A GMRS radio
  is refused at the ident with a message saying so.

## Protocol

The protocol is the TD-H3's (`tidradio_tdh3`, hardware-verified): 38400 8N1.
The model's 7-byte magic is answered `06`; `02` returns the 8-byte ident; `06`
is answered `06`. Reads are `R hi lo 20`. Writes are `W hi lo 20 <32 bytes>
<sum>`, each answered `06`, and `E` ends a write. The TD-H3's functions are
reused with the magic and the range as parameters (`do_ident_with`,
`download_to`, `upload_to`, `reident_with`); the TD-H3 itself still calls them
with its own constants, so its behaviour is unchanged.

The ident decides which model a radio is:

- `P31183` is unrestricted.
- `P31185` is HAM-locked.
- `P31184` is GMRS.

A HAM radio on a non-HAM model, or the other way round, is refused before any
read, with a hint toward the right model. The magic separates the generations
and the RT-730. All eight bytes are compared, as CHIRP's upload compares its whole
`ident_mode` (the model code, then `FF FF`). A radio whose model code matches
but whose last two bytes differ is refused too, so an unknown firmware is not
written to.

### Image

Image offsets include the 8-byte ident.

| Layout | Models | Image | Name stride | Used / scan bitmaps |
|---|---|---|---|---|
| H8 | TD-H8, TD-H8 HAM | 0x1F08 | 16 | 0x1A08 / 0x1A28 |
| H3 | TD-H8 3rd Gen (+ HAM): **the TD-H3's own layout** | 0x2008 | 8 | 0x1908 / 0x1928 |
| RT730 | RT-730 | 0x6408 | 8 | 0x1A08 / 0x1A28 |

Channels 1–199 are 16-byte records at 0x0008 + 16·N, with names at 0x0D48 (8
characters). The record is the TD-H3's: LBCD RX and TX, tone words, and
byte 14 holding power in bits 5–4 and narrow in bit 3. AM is not a stored mode:
CHIRP decodes 108–136 MHz as AM, and so do we.

**Empty slots follow CHIRP.** CHIRP fills the record with `FF` and clears the
used bit, but leaves the name and scan bit as they were. A filled slot is
zeroed, named (`00`-padded), and gets its used and scan bits set. The per-channel
PTT-ID (record bits CHIRP exposes as a memory extra) is not a field of the
app's channel, so it is written 0, as CHIRP writes a fresh memory.

### Writing

The write covers the whole range, as CHIRP writes it and as the TD-H3 has been
proven to accept it. It is skipped when nothing differs from the backup taken
before it. Every write first reads a backup, checks the ident against the
model, and afterwards reads the radio back and compares every byte after the
ident. Settings travel in the same image (`carries_profile_settings`).

### Restore

A restore file must:

- carry CHIRP's trailer magic at the image length, with its metadata model in
  the variant's `chirp_models`
- be exactly that length
- start with the model's ident

The file-name gate refuses a backup made under any other family prefix. The
prefixes listed are both the short `file_prefix` and the `driver_key`, because
the generic Download names files by driver key. The TD-H3 is in the list too:
its image is the same length as a 3rd Gen's, and a TD-H3 backup was the leak
this closed.

## Settings (generated)

`scripts/tidradio_tdh8_family/gen_settings.py` **measures** CHIRP's
`set_settings` instead of reading its source. For each setting and each option,
it sets the value on two images: one with the bytes under the setting forced to
`00`, one forced to `FF`. The bits whose result does not depend on the fill are
the setting's mask, and the result is its value. Three kinds come out:

- **Choice**: a mask and one value per option.
- **DTMF**: digits `0-9 A-D`, padded `FF`.
- **Text**: padded with spaces.

From that it emits `settings_table.rs` and the form schemas in
`src-tauri/src/tdh8_family/`.

| Schema | Models | Fields |
|---|---|---|
| `tidradio_tdh8.json` | TD-H8, TD-H8 3rd Gen, TD-H8 3rd Gen HAM | 57 (two tables: H8 and H3 offsets); CHIRP's, with the FM radio labels both vendor programmers gave (see below) |
| `tidradio_tdh8ham.json` | TD-H8 HAM | 59 (CHIRP's 57, corrected and extended by TIDRADIO's programmer; see below) |
| `radtel_rt730.json` | RT-730 | 30 (CHIRP's 29, corrected and extended by Radtel's programmer; see below) |

The 3rd Gen gets the H8's menu set on the H3's layout, because CHIRP's class has
MODEL `TD-H8` and so takes the `H8_LIST` branch. Its H3-offset table is checked
in a test against the hardware-verified TD-H3 settings encoder, field by field
where the two share a key.

**Withheld**, and their bytes left as the radio has them:

- The VFO frequencies `rxfreqa` and `rxfreqb`, and `a`, `b`, `dira` and `dirb`
  (CHIRP sets these through callbacks, not values).
- `fmvfo`.
- The 25 FM presets (`block00`–`block24`).

CHIRP quirks the table reproduces:

- `sync` is stored inverted.
- The group code maps blank to `00`, Off to `FF`, `*` to `0E`, `#` to `0F`, and
  A–D to `0A`–`0D`.

A blank text field, or an option the table does not know, leaves the radio's
bytes alone. This departs from CHIRP, which would write the blank. A DTMF code
with a gap in it decodes as blank.

### Menu census (2026-12-04)

The manual notes are in `scratchpad/tidradio_tdh8/manuals/`, gitignored.

**TD-H8: 42 menus (0–41)** in TIDRADIO's *TD-H8 User Manual (Ham) ver 2.0*.
That manual fits the 2nd-gen HAM unit; no 1st-gen manual was found. Against the
57-field schema:

- **21 are reached.**
  - squelch (0), step (1), VFO power (2), power save (3), VOX (4),
    bandwidth (5), backlight (6), dual watch (7), beep (8), voice (14)
  - TX-SEL (15), scan mode (17), both display modes (19, 20), VFO BCL (21),
    auto lock (22), roger (31), sync (36), DTMF side tone (38)
  - likely, not confirmed: FM-DW (18) is the FM radio's receive switch, and
    ANI-ID (39) is CHIRP's ID Code
- **5 are actions**: store (25), delete (26), the two tone seeks (28, 29) and
  reset (35).
- **6 belong to a channel**: the four tone menus (10–13), scan add (16) and
  PTT-ID (37).
- **2 are VFO shift**: direction (23) and offset (24), both withheld above.
- **8 are not reached**: TOT (9), alarm mode (27), TAIL (30), R-TONE (32),
  language (33), hopping (34), RP-STE (40) and RPT-RL (41).
  - CHIRP's `MEM_FORMAT` names `tot`, `lang`, `alarm` and `tailclean` bytes in
    the H8 layout, but its `get_settings` offers them only for the TD-H3. That
    is not evidence that they mean the same thing on the H8. **Not inferred.**
  - **The TD-H8 HAM reaches TOT (9) and language (33)** as well, from
    TIDRADIO's own programmer (below): 23 of 42 on that model. The plain TD-H8
    and the 3rd Gen stay at 21.

The other 36 schema fields are things the menus do not list:

- the side and top keys
- the power-on message and display
- the LCD-on-TX/RX and breathing LEDs
- channel-only mode
- the VFOs' work modes and special QT
- the FM radio
- the DTMF codes

**The manual and CHIRP disagree** on several option lists. In each case the app
follows CHIRP, because the manual is a 2nd-gen one and CHIRP's image may come
from other firmware:

| Menu | Manual | CHIRP |
|---|---|---|
| VOX | Off, 1–9 (§7.3 says 1–5) | Off, 1–5 |
| Step | also 20 and 50 kHz | 6 steps, without them |
| Backlight | always on, or 1–10 s | CONT / 5 / 10 / 15 / 30 s |
| Power save | Off, 1–4 | Off, 1:1 / 1:2 / 1:3 / 1:4 / 1:8 |

**TD-H8 3rd Gen: no manual found.**

**RT-730: 37 menus (1–37)** in Radtel's multi-language manual. Against the
30-field schema:

- **23 are reached.**
  - roger (1), backlight (2), power save (3), squelch (5), beep (6), TDR (9),
    language (14), TOT (15), scan mode (17), STE (18), voice (19)
  - channel name display (22), RX and TX LCD (24, 25), auto lock (26),
    VOX gain and delay (27, 28), TX-SEL (30, Priority TX: from Radtel's
    programmer), FM-RX (31), the four PF key menus (34–37)
- **3 are actions**: name edit (23), store (32) and delete (33).
- **5 belong to a channel**: power (4), bandwidth (7), the two tone menus (10,
  11) and BCL (16).
- **6 are not reached**: step (8), scrambler (12), offset and shift (20, 21),
  warn type (29), and DQT Hop (13). Radtel's programmer has none of the
  first five in its settings dialog either.
  - DQT Hop may be CHIRP's "Hop Type" (A–D), but the manual prints On / Off.
    It is not claimed.

The other 7 schema fields are the four power-on message lines and the FM
radio's work mode, channel and receive.

Disagreements with the manual:

- **VOX delay**: the manual prints 0.5 / 1 / 1.5 / 2 s, and CHIRP has
  0.5 / 1.0 / 2.0 / 3.0 s.
- **PF keys**: CHIRP adds a "Copy CH" option that the manual does not list.

The app follows CHIRP in both cases, and Radtel's own programmer offers
exactly CHIRP's lists for both.

## Radtel's programmer (2026-12-04)

Radtel's software page (radtels.com/pages/software-download) links
"Radtel RT-730 10w Radio pc programming software": `RT-730_setup231113.exe`,
an MFC program, run in the Windows VM. Nothing here touched a radio.

**Agrees with us:**

- **The start-up string.** The program carries `PGOJH\xc3D`, the magic CHIRP
  uses for the RT-730.
- **The memory map.** Its files are the radio's memory without the 8-byte
  ident, saved as `*.txt`, 28 800 bytes. The factory file in Radtel's download
  (`730 default factory freq.txt`) holds the same 199 channel records as
  CHIRP's `Radtel_RT-730.img`, byte for byte.
- **Channels.** Our channel matrix, opened in the programmer, reads row by
  row as written:
  - frequencies, splits and the 29.6 MHz receive-only row
  - CTCSS, and DCS with both polarities
  - both cross-tone directions
  - all three power levels, narrow, and 8-character names

  Saving it back changes one byte: the scan bit of an empty slot, which we
  keep and the programmer clears. (The grid first drew our Mid channel as
  High; its editor, its redraw and its saved byte all say Mid.)
- **Settings.** Our settings image re-saves with 0 bytes changed. Every field
  in its Optional Features dialog shows the value we wrote, and its option
  lists are CHIRP's, including the two the manual disagrees with.

**Disagrees with CHIRP, and the app follows Radtel.** Each of these was
measured by changing one control in the programmer and diffing its save:

| Setting | Bits | Radtel | CHIRP |
|---|---|---|---|
| FM radio work mode | 0x0CAA bit 7 | 0 = CH, 1 = VFO | the reverse |
| FM radio receive | 0x0CAA bit 3 | 1 = **Forbid** receive | 1 = "Allow Receive" |
| FM radio channel | 0x0CAE | 1–25, stored 0–24 | "0"–"25", one past the last preset |
| Priority TX (menu 30, TX-SEL) | 0x0CA8 bit 0 | Edit 0 / Busy 1 | marked unused |

The bytes for the three FM settings are unchanged; only the labels differ.
`scripts/tidradio_tdh8_family/vendor.py` corrects CHIRP's `RT730` class.
`gen_settings.py` measures the corrected class and `chirp_oracle.py` compares
against it, so the schema and the oracle still agree byte for byte.

The TD-H8 models use the same CHIRP code for their FM settings. A Radtel
finding is not evidence about TIDRADIO's firmware, so they were not changed on
its strength alone. The TD-H8 HAM was then measured in TIDRADIO's own
programmer (next section), which found the same two FM label errors.

Radtel's `config.ini` ships a 136–174 / 400–480 MHz band setting. Opening an
image switches the program to the band setting stored in that image (CHIRP's
RT-730 image shows 10–300 / 300–630 MHz). The app's bands follow CHIRP's
(Tim, 2026-12-04).

## TIDRADIO's programmer (2026-12-04)

TIDRADIO's site sends its TD-H8 programmers only by email. A UK dealer
(M7SPI) publishes the 2nd-generation TD-H8 HAM one:
`TIDRADIO_H8HAM_setup230912.zip` (sha256 `e363af7c…`), holding
`TIDRADIO_H8(HAM)_setup230912.exe`. It is an MFC program from the same
codebase as Radtel's, run in the Windows VM. Nothing here touched a radio. It
covers **the TD-H8 HAM only**: the plain TD-H8 and both 3rd Gen models have
not been checked against TIDRADIO's software.

**Agrees with us:**

- **The start-up string** `PVOJH\x1c\x14`, CHIRP's for the TD-H8 HAM. Its
  `config.ini` and status bar say 144M–148M / 420M–450M.
- **The memory map.** Files are the radio's memory without the 8-byte ident,
  saved as `*.txt`, 7 600 bytes (CHIRP's image up to 0x1DB8). The DTMF codes
  (0x1E28 onward) are outside it, so the programmer's DTMF dialog cannot be
  checked against a file. Its default file's channel records equal CHIRP's
  `TIDRADIO_TD-H8-HAM.img`.
- **Channels.** All 13 matrix rows read as written, Mid power included. Names
  are 8 characters at most. On saving, the programmer clears the scan bit of
  empty slots, and writes `00` at the ninth name byte where we keep CHIRP's
  `FF` (the grid draws our `FF` as a trailing dot). Neither is changed.
- **Settings.** Our settings image re-saves with 0 bytes changed. The A/B
  Channel dialog (both VFOs' power, bandwidth, busy lock, special QT, work
  mode) shows the values we wrote. Our image as the oracle writes it, opened
  in the programmer, shows every changed field below as set. Priority TX
  (0x0CA8 bit 0) measures as on the RT-730, Edit 0 / Busy 1, and CHIRP already
  had it right here.

**Disagrees with CHIRP, and the app follows TIDRADIO** (TD-H8 HAM only). Each
was measured by changing one control and diffing the save:

| Setting | Bits | TIDRADIO | CHIRP |
|---|---|---|---|
| FM radio work mode | 0x0CAA bit 7 | 0 = CH, 1 = VFO | the reverse |
| FM radio receive | 0x0CAA bit 3 | 1 = **Forbid** receive | 1 = "Allow Receive" |
| Power-On Display | 0x0CAB bits 7–6 | 0 = **Full** | 0 = "Off" |
| Power save | 0x0CB4 | Off, 1:1 … 1:4 (1:4 = 4 measured), as the manual | adds 1:8 |
| VFO A step | 0x0CB0 bits 7–4 | adds 50.00K, stored 6 (12.50K = 4 also measured) | stops at 25.0 |
| Time-Out Timer (menu 9) | 0x0CB2 | OFF, 30S … 210S, stored 0–7 (OFF, 30S, 210S measured) | not offered on the TD-H8 |
| Language (menu 33) | 0x0CB3 **bit 1** | Chinese / English | not offered on the TD-H8 |

Language is one bit. The programmer showed a byte of `01` as Chinese and `03` as
English, and switching writes only bit 1. CHIRP's TD-H3 code treats the same
byte as an index (English = 1). It would read the TD-H8 HAM's English as
Chinese, so the H3 meaning was not borrowed.

The FM channel is **not** the RT-730's case: TIDRADIO stores channels 1–25 as
1–25, which is what CHIRP's labels say.

**Kept as CHIRP has them, where TIDRADIO offers less:**

- the FM channel's "0"
- Monitor on the side keys' short press (TIDRADIO offers it on long press only)
- VFO B's step, which TIDRADIO's programmer does not show

The layout's table is shared with the plain TD-H8: one value per option index.
Dropping the FM "0" or Monitor would shift every later option's index, so the
two models cannot differ there. Dropping the last option, as power save does,
shifts nothing, which is why that one could follow TIDRADIO. None of the kept
options is known to be wrong.

**Bands.** TIDRADIO's programmer says 144–148 / 420–450 MHz. The app keeps
CHIRP's TX bands for this model, 144–149 / 420–451, as it does for the RT-730.
(Tim, 2026-12-04: keep CHIRP's bands.)

MIC GAIN (0–32) is in the programmer's dialog but not in its file. It is
not offered.

### The FM labels on the other TD-H8 models (Tim, 2026-12-04)

The plain TD-H8 and both 3rd Gen models take the **FM radio work mode** (CH 0 /
VFO 1) and **"Forbid FM Radio Receive"** labels too. Nothing else is carried
over to them: not TOT, Language, Power-On Display, the 50 kHz step or the
power-save list.

This was **not measured on those models**. TIDRADIO's programmers for them are
email-only. The labels follow because two vendor programmers, measured
independently, both contradict CHIRP on the same two bits, and every one of
these CHIRP classes runs CHIRP's one FM settings code. The stored bits are
unchanged; only what the form calls them is different. It is the one place
the TD-H8 family's settings rest on analogy, and it was Tim's decision.

## Evidence

| Check | Result |
|---|---|
| CHIRP oracle, memories: a 13–17-memory matrix per model (simplex, ±, split, Tone, TSQL, DTCS N/R, cross, NFM, every power level, an 8-character name, NOAA, and air band on the AM models). It is set into channels 1–N of the radio-authored base, with every other channel emptied through CHIRP's own `set_memory`. | **whole image byte-identical**, all five models. CHIRP reads ours back as the same memories |
| Anchor decode: our decode of CHIRP's radio-authored `tests/images` (`TIDRADIO_TD-H8.img`, `TIDRADIO_TD-H8-HAM.img`, `TIDRADIO_TD-H8-HAM_G3.img`, `Radtel_RT-730.img`) against CHIRP's | 5, 41, 30, 30 and 18 memories, all equal. CHIRP shows 11 NOAA memories on the HAM image as duplex off, because they are outside the TX bands. They were compared by their record, which stores TX = RX. |
| CHIRP oracle, settings: every schema field set, through CHIRP's own `get_settings` / `set_settings`, to a value the base does not hold | whole image byte-identical: 57 / 59 / 57 / 57 / 30 fields (every model through `vendor.py`: the TD-H8 HAM and the RT-730 with their vendors' corrections, the others with the FM labels). No field of ours is missing from CHIRP, and every CHIRP setting is in our schema except the withheld ones |
| Sabotage: one memory byte and one settings byte flipped in our TD-H8 output | the oracle reports 3 problems, so it can fail |
| Restore gate, run over 465 real files (the prod and dev `radio-backups`, and every CHIRP test image) | each model accepts only its own CHIRP image, and nothing else |
| The H3 table against the TD-H3's settings encoder | agree |
| Mock radio (`tidradio_tdh8/fake_tests.rs`). It checks that: a download reads every block; a wrong ident is refused before any read; a write covers the whole range, ends with `E` and reads back; and a refused block stops the write | pass |
| Radtel's RT-730 programmer, in the Windows VM (see below) | channels: every matrix row reads as written, and its re-save changes one byte (a scan bit on an empty slot). Settings: our settings image re-saves with 0 bytes changed, every field shows the value we wrote, and its option lists are CHIRP's. Three FM labels and Priority TX disagree with CHIRP, and the app follows Radtel |
| TIDRADIO's TD-H8 HAM programmer (a dealer's copy), in the Windows VM (see above) | channels: every matrix row reads as written; on re-save it clears empty slots' scan bits and writes `00` in names' ninth byte. Settings: our settings image re-saves with 0 bytes changed and shows every value we wrote. FM work mode and receive, Power-On Display's 0, a 50 kHz step, TOT and Language disagree with or extend CHIRP, and the app follows TIDRADIO |
| TIDRADIO's programmers for the TD-H8 and the 3rd Gen | **not run**: TIDRADIO sends them only by email |
| Hardware ladder | **skipped: nobody here owns one** |

The oracle proves the port matches CHIRP. It cannot show that CHIRP's map is
right for any of these radios, and the mock radio only replays what CHIRP
believes. The TD-H3 has proven the protocol, but each model's magic, ident and
image length are CHIRP's word only.

Run it:

```sh
CHIRP_SRC=… TDH8_OUT=/tmp/tdh8-oracle \
  cargo test --lib tidradio_tdh8::oracle::oracle -- --ignored --nocapture
CHIRP_SRC=… python3.12 -I scripts/tidradio_tdh8_family/chirp_oracle.py /tmp/tdh8-oracle
TDH8_GATE_DIRS=dir1:dir2 \
  cargo test --lib tidradio_tdh8::oracle::restore_gate_on_real_files -- --ignored --nocapture
```
