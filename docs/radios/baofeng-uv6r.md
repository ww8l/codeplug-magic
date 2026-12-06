# Baofeng UV-6R — an Experimental model (#168)

One radio on its own driver (`src-tauri/src/radios/baofeng_uv6r`). **It is
Experimental**: it is ported from CHIRP's `chirp/drivers/uv6r.py` and
`baofeng_common.py` (b63b38d1; GPLv2-or-later, by Jim Unroe and the CHIRP
contributors) and checked against Baofeng's own programmer, but nobody here
owns a UV-6R. Nothing about it has been confirmed on hardware. The app labels
it and warns before every write.

| Model | `driver_key` | CHIRP class / MODEL | Magic | Ident | Power | TX = RX bands (MHz) | Settings |
|---|---|---|---|---|---|---|---|
| Baofeng UV-6R | `baofeng_uv6r` | `UV6R` / `UV-6R` | `50 BB FF 20 14 11 22` | `AA 36 74 04 00 05 20 DD` (8 bytes) | High / Low | 136–174, 400–520 | 80 |

The bands are the manual's specification (§17.2) and agree with the ident's
BCD limits. The 65–108 MHz broadcast receiver is not a memory band. CHIRP
registers only this one class for the UV-6R, with no aliases.

## Sources

| Source | What it gave | Standing |
|---|---|---|
| CHIRP `uv6r.py` + `baofeng_common.py` (b63b38d1) | Clone session, memory map, settings | One source, not proof |
| CHIRP `tests/images/Baofeng_UV-6R.img` | The anchor: an image the radio wrote | Radio-authored (below) |
| **Baofeng's programmer, UV6R.exe 1.10** | Every setting's address and coding, re-measured; the corrections below | Second source, measured |
| The UV-6R user manual | Menu census, ranges, bands | Third source |

**The vendor programmer.** `UV6R_Setup_EN_V1.10.exe` (Baofeng's own download,
archived by the Wayback Machine; Baofeng UK's zip holds the identical file,
SHA-256 `E229D98E…`) was installed in a Windows VM. It is a Delphi program
using MSComm. It was driven against a mock UV-6R on a named pipe that serves an
image and records what is written. Unlike the UV-5R III programmer that turned
out to be a different radio during the UV-5X3 work, this one **speaks exactly
CHIRP's handshake**: the same magic, the same 8-byte ident, the same block
commands. Its read and re-write of CHIRP's radio-authored image changed no byte.

**CHIRP's test image is radio-authored.** Its history is two commits: d026f9ab
(2016, the driver's addition) and 094f4835 (mode bits in the driver only, not
the image). It was never hand-edited. It is committed as
`src-tauri/src/radios/baofeng_uv6r/testdata/uv6r-radio.img` (8200 bytes, 21
memories).

## Why a driver of its own

The UV-6R speaks `baofeng_common`'s clone protocol, which the UV-5R driver runs
for the WP970I class, but it differs exactly where that code is fixed:

- **No read is preceded by an ack** (CHIRP `_ack_block = False`).
- **The 8-byte ident follows the map** in the image rather than leading it, and
  the map runs 0x0000–0x2000.
- **The model is named in the image** (" BF230#1"/"#2" at 0x1FF8, "UV-6R" at
  0x1FD0). The image is 0x2008 bytes, the same length as a WP970I or TD-H3
  CHIRP image, so the content decides which radio a file is from.

Nor is it the BTECH UV-5X3 (a 14-byte ident, other settings at other
addresses). So it has a module of its own that shares only the UV-5R's block
read (`baofeng_uv5r::read_block`, called with its existing no-leading-ack
option), tone encoding and BCD helpers. **No shared code changed**: the
hardware-verified UV-5R and the UV-5X3 do exactly what they did before. The
only edits outside the new module are the wiring (registry, seed, model
counts, backup label).

## Protocol (`baofeng_common._download` / `_upload`)

The link runs at 9600 8N1.

**Identify.** Send the 7-byte magic; the radio answers `06`. Send `02`; the
radio returns the 8-byte ident. Send `06`; the radio answers `06`.

**Read.**
1. Three probe blocks: 0x1E80, 0x1EC0 and 0x1FC0.
2. The whole map, 0x0000–0x2000, in blocks of 0x40: `S hi lo 40`, answered
   `X hi lo 40` and the data; the host acks `06`.
3. A 0xFF at 0x1FCF in the probe marks a "dropped byte" radio; on one, the last
   0x40 is re-read as four 0x10 blocks.

**Write.** Identify again, read six aux blocks (0x1E80–0x2000), then choose the
ranges as CHIRP's `_upload` does (the UV-6R's vendor is Baofeng, so matching
aux means the wider set):

| The radio | CHIRP writes |
|---|---|
| Drops a byte, and its aux areas differ from the image's | Nothing: "Image not supported by radio" |
| Drops a byte, **or** its aux areas match | 0x0000–0x0DF0, 0x0E00–0x1800, 0x1E80–0x2000 |
| Otherwise | 0x0000–0x1800, 0x1F40–0x1F50, 0x1FC0–0x1FD0, 0x1FE0–0x1FF0 |

Each block goes out as `X hi lo 10 <16 bytes>`, answered `06`. The app writes
only the 0x10 blocks that changed, and only when all of them lie inside the
ranges CHIRP would write; anything else is refused before a byte is sent. The
radio is then read back and the written blocks compared.

Baofeng's programmer runs a leaner session: no probe reads, no `06` after each
block, and it writes only 0x0000–0x1800 (its "Other" dialog writes the band
limits and power-on message separately). CHIRP's session is the one ported.

**Safeguards.** A radio that does not answer this magic is refused before
anything is read. An image without the UV-6R's model strings is refused before
any write. A restore file must be 0x2008 bytes after CHIRP's metadata trailer
(whose model must be "UV-6R") and end in an `AA … DD` ident. Every program and
settings write saves a backup of the radio first.

## Channels

128 memories of 16 bytes at 0x0000 and 128 names at 0x1000, 7 characters each,
0xFF padded. The encoder is CHIRP's `set_memory`, with one change: a new record
carries `01 FF` in bytes 12–13 where CHIRP writes `00 00`. That is what
Baofeng's programmer writes for a new channel, and what the radio-authored
image holds in every used record (byte 12's low nibble is the S-CODE). Byte 14
bit 0 is low power; byte 15 is `wide << 6 | scan << 2`.

The library's **Medium** is programmed **Low**, as on the other High / Low
Baofengs. Baofeng's programmer refuses a channel with no TX frequency, but the
radio-authored image format and CHIRP both carry one (TX `FF FF FF FF`), so a
receive-only channel is written as CHIRP writes it.

## Settings (80)

`scripts/baofeng_uv6r/gen_settings.py` runs CHIRP's own `get_settings()`,
applies the corrections measured in Baofeng's programmer, adds the settings
only that programmer offers, and writes the Rust table (`settings_table.rs`)
and the form schema (`src-tauri/src/baofeng_uv6r/baofeng_uv6r.json`) in one
pass.

**Census.** The manual lists 41 menus, 0–40:

| Menus | Count | How they are reached |
|---|---|---|
| 27 MEM-CH, 28 DEL-CH, 40 RESET | 3 | Actions, not settings |
| 10–13 R-DCS/R-CTS/T-DCS/T-CTS | 4 | The VFO tones. **Not in CHIRP**; added from the programmer |
| 23 BCL | 1 | **Not in CHIRP** (its `unknown05`); added from the programmer |
| 33 BAND | 1 | CHIRP's `vfo.band` bit, not offered by CHIRP; set from the VFO frequency |
| Every other menu | 32 | Reached through CHIRP's settings |

**All 38 settings menus are reached.** Beyond them the form carries the 15
PTT-ID codes, the ANI code and ID, DTMF speeds, the DTMF Group Code (the
programmer's, not CHIRP's), the power-on message, the band limits, the work
mode and MR channels, both VFOs and the FM preset.

**Withheld.** CHIRP offers 88 settings; 14 are not on the form.

| Setting | Count | Why |
|---|---|---|
| `squelch.*` | 10 | The factory squelch calibration per level: a service setting. CHIRP marks level 0 read-only, and the programmer never writes 0x1F40 |
| `firmware_msg.*`, `sixpoweron_msg.*` | 4 | Read-only in CHIRP |

74 settings come through CHIRP's own fields and 6 are the programmer's (BCL,
four VFO tones, Group Code): 80.

## Findings: Baofeng's programmer against CHIRP

Each was measured with a unique old → new value in the programmer and is
covered by a test (`baofeng_uv6r/settings.rs`, `mod.rs`). Where they disagree,
the app follows the programmer.

1. **DTMF codes.** The programmer stores `*` as 0x0E (CHIRP: 0x0B). Followed.
   For A–D and `#` the programmer **disagrees with itself**: it writes them as
   0x0A–0x0D and 0x0F, but reading those bytes back it shows "10"–"13" and
   "15" (a code written as `AB*#C` reads back as "1011*1512"). CHIRP codes them
   differently again (`#` 0x0C, A–D 0x0D–0x10). With no radio to settle it,
   **a code is digits and `*` only**, and the form's label says so. A code
   with anything else is not written and the write report names it; a stored
   code holding anything else reads blank and is left alone.
2. **Tone Burst is the whole byte at 0x0E2A.** Off, 1000, 1450 and 1750 Hz
   are 0–3 in both; the programmer writes 2100 Hz as 4, which CHIRP's two-bit
   field cannot hold.
3. **Lists and ranges.** VOX Off, 0–10 (CHIRP Off, 1–10); ABR Off, 1–5 s
   (CHIRP to 10); squelch 0–9; PTT-ID delay 0–30; DTMF speed 80–2000 ms (stored
   from 3); repeater tail Off, 100–1000 ms; display mode labels. The bytes are
   CHIRP's; only what the form offers and calls them changed.
4. **Settings CHIRP does not offer:** BCL (VFO) at 0x0E37 bit 0; the VFO RX/TX
   tones at 0x0F16/0x0F18 and 0x0F36/0x0F38 (CTCSS × 10; DCS index + 1, + 0x69
   inverted — the channel coding); the DTMF Group Code at 0x0C8A (1–9, `*`,
   `#`, A–D as 0–14).
5. **New channel bytes 12–13 are `01 FF`** (CHIRP `00 00`), as above.
6. **A VFO frequency sets its band.** The programmer refuses a frequency outside
   the band its VFO is set to ("Beyond the limited scope of the input data!"),
   so the app sets the VFO's band bit (0x0F1A/0x0F3A bit 0, VHF 0 / UHF 1) from
   the frequency, and refuses one outside the image's VHF and UHF limits. For
   the same reason new band limits are kept only if each band's lower edge is
   below its upper and both VFOs (the profile's frequency, else the radio's)
   still lie inside them; otherwise the radio keeps its own and the report
   says why. CHIRP
   also lets anything below 99 MHz through. A VFO offset is at most 69.990 MHz
   (the manual's menu 26).

**Programmer defects, not followed.** Its "Other" dialog writes 16-byte blocks
whose unused tails carry stale buffer bytes (0x1FCA–0x1FCF and 0x1FEE). A
shortened DTMF code leaves the old digits behind. It never writes VFO power.
Switching a VFO's band leaves the old frequency in place.

**The programmer's reader disagrees with its writer** in three places, besides
the DTMF letters above: VFO tones are shown a hundredth too small (stored 670
shown "6.70"), and the VFO step is shown blank. The app follows the writer,
which agrees with CHIRP for both; which the radio follows is unverified.

The app's general rules apply as for every UV-5R-family radio: a blank text
field leaves the radio's bytes alone (CHIRP clears them); a stored value the
form cannot show reads blank rather than as CHIRP's default; a value equal to
what the radio holds is not rewritten.

## Evidence

- **CHIRP oracle, byte for byte** (`baofeng_uv6r::oracle` and
  `scripts/baofeng_uv6r/chirp_oracle.py`, CHIRP b63b38d1, 2026-12-05). The
  result was `MATCH`:
  - **13 channels** (simplex, ± repeaters, Tone, TSQL, DCS of both polarities,
    both cross modes, split, receive-only, band edges 136.000 and 519.9975, a
    long name, Medium power) give identical memory and name bytes except the 26
    `01 FF` bytes of finding 5, and read back through CHIRP as set.
  - **The anchor image's 21 memories** decode the same in both, including TX.
  - **The anchor image's settings** decode to CHIRP's values.
  - **A pass setting every field** to a new value gives a whole image identical
    to CHIRP's except the 10 bytes of the programmer-only settings.
- **Vendor oracle.** Baofeng's programmer read an image this app generated
  (the 13 channels plus a full settings pass) from the mock radio and showed
  every channel as written (frequencies, tones, DCS polarity, power, width,
  signal code) and every Optional and DTMF setting as written, including BCL,
  Tone Burst 2100 Hz, VOX 0, ABR 1 and Group Code D. The exceptions are the
  reader disagreements above.
- **Mock radio** (`baofeng_uv6r/fake_tests.rs`): the probe reads and whole
  read with no leading acks; the dropped-byte re-read; another model's radio
  refused at the magic; a settings change writing only its block and reading
  back; nothing written when nothing changed; a change outside CHIRP's ranges
  refused before anything is written; the aux ranges on a matching radio; a
  dropped-byte radio with differing aux refused; a refused block stopping the
  write; a channel program read back; settings carried with the channels.

  ⚠ A mock radio proves the port matches what CHIRP and the programmer
  believe, not the radio.
- **Decode then encode** of the radio-authored image's own settings changes no
  byte.

## Not verified

- **Nothing here has been on a radio.** The hardware ladder (new-radio skill
  §7) was skipped: nobody here owns a UV-6R.
- **DTMF A–D and `#`**, the VFO tone display and the VFO step: Baofeng's
  programmer reads them differently from how it writes them. Only a radio can
  say which is right; until then letters and `#` are not offered.
- **CHT** (0x0E4E): the programmer has a raw field for it, but what it does is
  unknown, so it is not on the form.
- **The dropped-byte path.** It is ported from CHIRP; nothing shows which
  radios drop a byte.

To promote the UV-6R to Hardware verified, someone with the radio has to run
at least a write and a read-back on it (new-radio skill §9).
