# BTECH UV-5X3 and MTC UV-5R-3 — the Experimental models (#168)

Two radios on one driver (`src-tauri/src/radios/btech_uv5x3`). **Both are
Experimental**: they are ported from CHIRP's `chirp/drivers/uv5x3.py` and
`baofeng_common.py` (b63b38d1; GPLv2-or-later, by Jim Unroe and the CHIRP
contributors), and nobody here owns either radio. Nothing about them has been
confirmed on hardware. The app labels them and warns before every write.

| Model | `driver_key` | CHIRP class / MODEL | Magic | Firmware at 0x1EF0 | Power | TX bands (MHz) | RX bands (MHz) | Settings |
|---|---|---|---|---|---|---|---|---|
| BTECH UV-5X3 | `btech_uv5x3` | `UV5X3` / `UV-5X3` | `50 0D 0C 20 16 03 28` | `UVVG302`, `UVVG301`, `UVVG306` | High / Low | 144–148, 222–225, 420–450 | 130–180, 220–226, 400–521 | 101 |
| MTC UV-5R-3 | `mtc_uv5r3` | `MTCUV5R3Radio` / `UV-5R-3` | `50 0D 0C 20 17 09 19` | `5R31709` | High / Low | 136–174, 200–260, 400–521 | the same | 101 |

The UV-5X3's TX bands are the BTECH manual's US specification (2016, page 7:
144–148, 222–225 and 420–450 MHz); its RX bands are CHIRP's `VALID_BANDS`. A
channel outside the TX bands is programmed receive-only. The 65–108 MHz
broadcast receiver is not a memory band. For the MTC UV-5R-3 no manual or
specification was found, so both are CHIRP's `VALID_BANDS`.

## Sources

| Source | What it gave | Standing |
|---|---|---|
| CHIRP `uv5x3.py` + `baofeng_common.py` (b63b38d1) | Clone session, memory map, settings | One source, not proof |
| CHIRP `tests/images/BTECH_UV-5X3.img` **before** commit 3ccfa651 | The anchor: an image the radio wrote (firmware `UVVG301`, `UVV300`) | Radio-authored |
| BTECH UV-5X3 manual (© 2016, baofengtech.com) | Menu census, ranges, bands | Second source |
| A vendor programmer | — | **None exists** (below) |

**The vendor CPS check could not be done, because there is no vendor CPS.**
BTECH's software page sends UV-5X3 owners to CHIRP. A Wayback Machine listing of
every file ever published under `baofengtech.com/software/` (2015 on) has no
UV-5X3 programmer; the 2019 download page offers programmers for the UV-82C,
UV-82HP and BF-F8HP only, and Miklor lists CHIRP only. Baofeng UK's "UV-5R III
Factory CPS" (`BF_5R_ThreeBand` 1.2, a .NET program) was installed in the
Windows VM and decompiled: it is **not** this radio. It sends the UV-5R's
`50 BB FF 20 12 07 25` magic, expects an 8-byte reply, and reads only
0x0000–0x1800 — the UV-5R clone protocol. It was not used as evidence for
either model. No search was made for an MTC programmer (Tim, 2026-12-05: leave
it), so the MTC UV-5R-3 rests on CHIRP alone.

**CHIRP's test image was hand-edited.** CHIRP's commit 3ccfa651 (2024-02-04,
"Fix some test images with broken settings") rewrote the FM preset at 0x0F4E
and the saved VFOs at 0x1E10 and 0x1E50. The anchor here is the file as it was
before that commit, which is what the radio wrote. It is committed as
`src-tauri/src/radios/btech_uv5x3/testdata/uv5x3-radio.img` (8206 bytes). There
is no image from an MTC UV-5R-3 at all.

## Why a driver of its own

The clone protocol is `baofeng_common`'s, which the UV-5R driver already runs
for the WP970I class. Three things keep the UV-5X3 off that driver:

- **The identify reply is 14 bytes.** The UV-5R session reads at most 12 and
  stops at `DD`; two bytes would be left in the buffer and the next ack would
  fail.
- **The map uses radio memory the UV-5R image leaves out:** 0x1E00–0x1EC0, the
  saved VFOs.
- **The settings sit at UV-5R addresses with other meanings.** For example,
  0x0E35 is the display mode here and something else there.

So the driver has its own module. It shares only the UV-5R's block read
(`baofeng_uv5r::read_block`, which is `baofeng_common._read_block` byte for
byte) and its tone and BCD helpers. **The one change to shared code** is that
`read_block` became `pub(crate)`. That is a visibility change only: the
hardware-verified UV-5R does exactly what it did before.

## Protocol (`baofeng_common._download` / `_upload`)

The link runs at 9600 8N1.

**Identify.**
1. Send the 7-byte magic in one write, as `baofeng_common` does. (`uv5r.py`
   sends its magic a byte at a time; this driver does not.) The radio answers
   `06`.
2. Send `02`. The radio returns the 14-byte ident `AA … DD`. Its middle twelve
   bytes are the band limits as BCD. The test image's
   `AA 01 30 01 79 02 22 02 25 04 00 05 20 DD` is 130–179, 222–225 and
   400–520 MHz.
3. Send `06`. The radio answers `06`.

**Read.**
1. Three probe blocks: 0x1E80 (with no leading ack), 0x1EC0 and 0x1FC0. CHIRP
   reads and discards 0x1E80 because new radios answer the aux area with bad
   data unless another block is read first.
2. The whole map, 0x0000–0x2000, in blocks of 0x40. Each block is sent as
   `S hi lo 40`. The radio answers `06`, then `X hi lo 40` and the data; the
   host acks `06`.
3. A 0xFF at 0x1FCF in the probe marks a "dropped byte" radio. On one, the last
   0x40 is re-read as four 0x10 blocks.

The image is CHIRP's `.img` body: radio 0x0000–0x2000 followed by the ident,
0x200E bytes in all. A radio address is its image offset.

**Write.**
1. Identify again.
2. Read six aux blocks (0x1E80–0x2000).
3. Choose the ranges as CHIRP's `_upload` does:

| The radio | CHIRP writes |
|---|---|
| Drops a byte, and its aux areas (0x1F00–0x1F60, 0x1F70–0x1F80, 0x1F90–0x1FC0) differ from the image's | Nothing: "Image not supported by radio" |
| Drops a byte, **or** its aux areas match and the vendor is not BTECH | 0x0000–0x0DF0, 0x0E00–0x1800, 0x1E80–0x2000 |
| Otherwise | `_ranges`: 0x0000–0x0DF0, 0x0E00–0x1800, 0x1E00–0x1E70, 0x1EE0–0x1EF0, 0x1F60–0x1F70, 0x1F80–0x1F90, 0x1FA0–0x1FB0, 0x1FE0–0x2000 |

4. Each block goes out as `X hi lo 10 <16 bytes>` and is answered `06`.

The app writes less than CHIRP does: only the 0x10 blocks that changed, and
only when every one of them lies inside the ranges CHIRP would write to that
radio in its current state. A change anywhere else is refused before anything
is written. After the write, the radio is read back and the written blocks
are compared.

**Safeguards.**
- A radio that does not answer the chosen model's magic is refused before
  anything is read, so a UV-5X3 cannot be programmed as a UV-5R-3, or the other
  way round.
- The firmware string at 0x1EF0 must be one CHIRP knows for the model before
  any write: a program, a settings write or a restore.
- A restore file must be 0x200E bytes (after CHIRP's metadata trailer, whose
  model must match), must end with an `AA … DD` ident, and must carry a known
  firmware. A backup this app took from the sibling model is refused by its
  name.
- Every program and settings write saves a backup of the radio first.

## Channels

128 memories of 16 bytes at 0x0000 and 128 name records of 16 bytes at 0x1000,
7 characters each. A record whose first byte is 0xFF is empty.

The encoder is CHIRP's `set_memory` with no extra settings:
- The record is zeroed, then filled with the RX and TX frequency as `lbcd`.
  TX is `FF FF FF FF` for a receive-only channel.
- Tones go in as the UV-5R does them (the DTCS list is the same).
- Byte 14 bit 0 is low power. Byte 15 is `wide << 6 | scan << 2`. BCL, PTT-ID
  and S-CODE stay 0, as CHIRP's defaults.
- The name is padded 0xFF to 7 characters. The name record's other nine bytes
  are kept as read.

The library's **Medium** is programmed **Low**, as on the UV-17Pro family's
High / Low models: a channel asked for less than full power should not go out
at full power. Characters outside CHIRP's set are written as spaces.

## Settings (101)

`scripts/btech_uv5x3/gen_settings.py` runs CHIRP's own `get_settings()` for
both classes and writes the Rust table (`settings_table.rs`) and both form
schemas (`src-tauri/src/btech_uv5x3/*.json`) in one pass.

**Census.** The manual's Appendix B lists 43 menus, 0–42:

| Menus | Count | How they are reached |
|---|---|---|
| 27 MEM-CH, 28 DEL-CH, 42 RESET | 3 | Actions, not settings |
| 23 BCL, 33 SC-ADD | 2 | Per channel, in the channel record |
| 10 R-DCS, 11 R-CTCS, 12 T-DCS, 13 T-CTCS | 4 | **Not reached.** The VFO tones are in CHIRP's struct, but CHIRP offers no setting for them |
| Every other menu (0 SQL … 41 DTMF-G) | 34 | Reached |

**34 of the 38 settings menus are on the form.** Beyond the menus, CHIRP adds
software-only settings, and they are on the form too: the 15 PTT-ID codes, the
ANI code, DTMF decode (master and vice IDs; stun, kill, monitor and revive), the
power-on message, the band limits, the work mode and MR channels, both VFOs and
the FM preset.

**Withheld.** CHIRP offers 141 settings; 40 of them are not on the form.

| Setting | Count | Why |
|---|---|---|
| `squelch.*` | 30 | The factory squelch calibration per band: a service setting, not an operator one |
| `firmware_msg.*`, `sixpoweron_msg.*` | 4 | Read-only in CHIRP |
| `subvfo*.freq` (saved VFOs) | 6 | The radio-authored image holds 470.625 MHz in the slot CHIRP labels VHF2, so which slot is which band is not proven |

## Where the app departs from CHIRP

Each departure has a test (`btech_uv5x3/settings.rs`, `mod.rs`). Departures 1–5
are corrections, made because CHIRP disagrees with the manual or with itself.
6–8 are the app's general rules.

1. **PTT-ID codes are at most 5 digits.** The manual's menu 17 says the codes
   "are up to 5 digits each"; CHIRP takes 16. Any code of 5 digits or fewer
   encodes to the same bytes as CHIRP's.
2. **The MTC UV-5R-3's VHF limit range is 136–174 MHz.** CHIRP intends that
   for firmware `UVVG302` and `5R31709`, but its test
   `== ("UVVG302" or "5R31709")` compares against `UVVG302` alone (Python's
   `or`). So CHIRP gives the MTC 130–179.
3. **The PTT-ID delay is read as stored, up to 50 ms.** The manual's menu 20
   and CHIRP's own range are 0–50 ms, but CHIRP shows any stored value over 30
   as 5.
4. **A VFO offset is at most 69.990 MHz**, the manual's menu 26
   ("00.000 – 69.990 in 10 kHz steps"). CHIRP sets no limit.
5. **A VFO frequency must lie inside one of the image's band limits.** CHIRP's
   check also lets anything below 99 MHz through.
6. **A blank text field leaves the radio's bytes alone.** This applies to a
   DTMF code, the power-on message and a frequency. CHIRP clears them.
7. **A stored value the form cannot show reads as blank.** CHIRP shows a
   default instead (an FM preset of 0xFFFF reads as 76.0 in CHIRP). The radio
   keeps what it has unless the profile sets a value.
8. **A value equal to what the radio holds is not rewritten.** CHIRP rewrites
   every setting on every upload.

The band-limit range otherwise follows the image's firmware, as CHIRP's does:

| Firmware | VHF | VHF2 | UHF |
|---|---|---|---|
| `UVVG302` | 136–174 | 200–230 | 400–480 |
| `5R31709` | 136–174 | 200–260 | 400–520 |
| anything else (`UVVG301`, `UVVG306`) | 130–179 | 220–225 | 400–520 |

## Evidence

- **CHIRP oracle, byte for byte** (`btech_uv5x3::oracle` and
  `scripts/btech_uv5x3/chirp_oracle.py`, CHIRP b63b38d1, 2026-12-05). The base
  is the radio-authored image with every memory and name blanked, and it is
  run for both classes. The result was `MATCH`:
  - **13 channels** (simplex, ± repeaters, Tone, TSQL, DCS of both polarities,
    both cross modes, split, receive-only, a 220 repeater, a long name, Medium
    power) give identical memory and name bytes, and read back through CHIRP
    as set.
  - **The anchor image's 6 memories** decode the same in both, including TX.
  - **The anchor image's 101 settings** decode to CHIRP's values. The only
    difference is a blank FM preset where CHIRP shows 76.0 (departure 7).
  - **A pass setting every one of the 101 fields** to a new value gives a
    byte-identical whole image.
- **Mock radio** (`btech_uv5x3/fake_tests.rs`). The tests cover:
  - the probe reads and the whole read;
  - the dropped-byte re-read;
  - a sibling's radio refused at the magic;
  - a write that sends only the changed block, then reads back;
  - a change outside CHIRP's ranges refused before anything is written;
  - the saved-VFO area written on a BTECH radio but refused on the MTC;
  - a dropped-byte radio whose aux differs refused;
  - a refused block stopping the write;
  - a channel program read back as the channel.

  ⚠ A mock radio proves the port matches what CHIRP believes, not the radio.
- **Decode then encode** of the radio-authored image's own settings changes no
  byte, for both models.

## Not verified

- **Nothing here has been on a radio.** The hardware ladder (new-radio skill
  §7) was skipped: nobody here owns either model.
- **Whether CHIRP's map is right.** No vendor programmer exists to check it,
  and only the manual's ranges were available as a second source.
- **The MTC UV-5R-3 entirely beyond CHIRP's word.** There is no image, manual
  or specification for it. Its settings and map are the UV-5X3's because CHIRP
  says so.
- **The dropped-byte path.** It is ported from CHIRP; nothing shows which
  radios drop a byte.

To promote either model to Hardware verified, someone with the radio has to
run at least a write and a read-back on it (new-radio skill §9).
