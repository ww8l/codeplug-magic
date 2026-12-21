# Radtel RT-900 family — the Experimental models (#168)

Seven radios on one memory map, each a model of its own on one driver
(`src-tauri/src/radios/radtel_rt900`), which speaks the hardware-verified
BT-9000's clone protocol. **All seven are Experimental**: ported from CHIRP's
`chirp/drivers/radtel_rt900.py` (b63b38d1, 2026-11-29; GPLv2-or-later) and
checked against Radtel's own software, with no radio on the desk. Nothing about
any of them has been confirmed on hardware.

| Model | `driver_key` | CHIRP class | Ident | Memories | Zones | Settings |
|---|---|---|---|---|---|---|
| Radtel RT-900 | `radtel_rt900` | `RT900` | `PROGRAMBT80U` | 999 | — | 78 |
| Radtel RT-900 BT | `radtel_rt900bt` | `RT900BT` | `PROGRAMBT80U` | 999 | — | 81 |
| Radtel RT-910 | `radtel_rt910` | `RT910` | `PROGRAMBT80U` | 960 | 15 × 64, named | 82 |
| Radtel RT-910 BT | `radtel_rt910bt` | `RT910BT` | `PROGRAMBT80U` | 960 | 15 × 64, named | 83 |
| Radtel RT-920 | `radtel_rt920` | `RT920` | `PROGRAMBT11U` | 990 | 10 × 99, named | 88 |
| Radioddity GS-10B | `radioddity_gs10b` | `RadioddityGS10B` | `PROGRAMBT80U` | 256 | — | 78 |
| Bajeton BJ7800 | `bajeton_bj7800` | `BJ7800` | `PROGRAMBT11U` | 960 | 15 × 64, named | 83 |

⚠ **The app cannot tell siblings apart.** An RT-900, RT-910 and GS-10B answer
the same ident with the same band table. The model picked has to be the radio on
the cable.

## Sources

- **CHIRP** b63b38d1 and its seven test images.
- **Radtel's programmers**, from radtels.com's software page: RT900_999_EnCPS
  v1.0.2, RT910_EnCPS v1.0.3 and RT-920_EnCPS v1.2.4. All .NET, not obfuscated:
  their code was read, their option lists taken from their own windows, and
  their pack / unpack routines run on our images in the Windows VM.
- **Radtel's published RT-900 firmware source** (2025-03-05, linked from the same
  page). It is a cut-down "BT-8000OPEN" build with another ident and an older
  channel record, so it was used for how the radio treats flash, not for the map.
- **Radioddity's GS-10B manual** (July 2025), the only manual found.
- Not available: Bajeton's BJ7800 programmer and manual. Both links on
  binteradio.com returned 404 on 2026-12-21. The BJ7800 rests on CHIRP alone.

## Protocol

57600 baud. The ident is answered `06`; `F` returns 16 bytes; a 25-byte `SEND`
frame picks keystream row 1 by the BT-9000's rule and is answered `06`; then
0x40-byte `R` / `W` blocks and `E`. CHIRP and all three Radtel programmers run
the same steps. Reads from 0xF000 up are in the clear.

The `F` answer is the radio's band table: 136–180, 400–520, 200–260 and
330–400 MHz. CHIRP accepts two versions of it; the app accepts the same two and
refuses anything else before reading.

`E` is answered `06` and, in Radtel's firmware, restarts the radio, so the driver
takes that byte and waits before opening the next session.

### Writing block 0 of a sector erases the sector

Radtel's firmware erases a 4 KB flash sector when the block at its first address
is written, and at no other time. So:

- a region is always written whole, from its first block;
- the station names and zone names of the RT-920 and BJ7800 share a sector and always go out
  together;
- the regions are exactly the ones Radtel's programmers write (for the BJ7800,
  the RT-920's). CHIRP's upload
  stops at 0xA140 on the RT-910, which by this rule loses its zone names.

**Never written:** 0xD000, CHIRP's "Radio Operating Mode", a hidden byte that
unlocks transmit bands, and everything from 0xE000 up (running state and factory
calibration). A restore leaves them as the radio has them.

| Address | Holds | Written |
|---|---|---|
| 0x0000 | memories, 32 bytes each | with a codeplug |
| 0x8000–0x803F | VFO A / B | when a VFO setting changes |
| 0x9000–0x903F | settings | when one changes |
| 0xA000–0xA13F | own DTMF ID, 15 DTMF codes; RT-910s: zone names at 0xA200 (to 0xA2FF) | when one changes |
| 0xB000–0xB0BF | RT-920 / BJ7800 AM / FM / SSB receiver | when one changes |
| 0xC000–0xC2FF, 0xC800–0xC8FF | RT-920 / BJ7800 station names, zone names | with zone names |

## Channels

| Bytes | Field |
|---|---|
| 0–3 / 4–7 | RX / TX frequency, lbcd, 10 Hz; TX `FF FF FF FF` = receive-only |
| 8–9 / 10–11 | RX / TX tone: CTCSS ×10; DCS 1–105 normal, 106–210 inverted |
| 12 / 13 | signal code / PTT-ID |
| 14 bits 0–1 | power: High 0, Middle 1, Low 2; bit 4 scramble |
| 15 | bit 6 narrow, bits 4–5 encryption, bit 3 busy lock, bit 2 scan, bit 1 AM, bit 0 FHSS learn |
| 16–19 | FHSS code, `FF` when unset |
| 20–31 | name, 12 characters, padded `FF` |

Bit 1 is AM in CHIRP and in Radtel's RT-900 and RT-920 programmers. In the
open firmware source it is "transmit allowed", but factory channels on
production images hold 0 there and are meant to transmit. Radtel's RT-910
programmer has no per-channel AM at all: it always writes 0 and offers one AM
switch for the whole radio. The app writes the bit on the RT-910s, as CHIRP does.

### Zone names

Radtel's RT-910 and RT-920 programmers store them, twelve characters each.
CHIRP says the BJ7800 has none, but its own BJ7800 test image holds `GMRS/FRS`,
`Marine` and `NOAA WX` at 0xC800 in the RT-920's format, so the app writes them
there too: old names over new zones would mislead. A name that is cut or repeated
ends in a number, so a list split over two zones reads `Denver Met 1` and
`Denver Met 2`; the Program window shows the stored form.

### Older RT-900 firmware

Radtel's RT-900 and RT-900 BT firmware has held 256, 512 and 999 channels, and the
handshake is the same for all three. The flash takes and returns every channel
either way, so the read-back cannot tell. The app warns when a codeplug uses more
than 256.

## Bands

Transmit 18–65 and 137–1000 MHz, receive 18–1000 MHz: CHIRP's single 18–1000 MHz
band, which Radtel's three programmers accept too (Tim, 2026-12-21), less the two
spans Radtel lists as receive only, broadcast FM (65–108) and the air band
(108–137). A channel there is programmed with no transmit frequency, and an
air-band one as AM. That span includes the 4 m band (70 MHz).

An AM channel is receive-only wherever it is: Radtel calls the AM bit "RX
Modulation", so the transmitter would send FM.

**Radtel states less than that.** Its RT-900 programmer's text gives transmit on
136–174, 220–260 and 400–470 MHz, the RT-920's 136–174, 200–260, 350–400 and
400–470, and the radio's own band table 136–180, 200–260, 330–400 and 400–520.
Nothing here shows the radios work outside those. A channel the radio cannot use
is programmed anyway and would be a dead memory.

A VFO frequency follows CHIRP's rule for the radio's operating mode: up to 520 MHz
normally, to 1000 MHz in Super or Factory mode.

## Settings

`scripts/radtel_rt900_family/gen_settings.py` drives CHIRP's own `set_settings`
one option at a time over blank and full bytes, so each field's mask and values
are measured. `vendor.py` then applies Radtel's differences.

**Radtel or the manual overrules CHIRP:**

| Setting | CHIRP | Used here | Why |
|---|---|---|---|
| Time-out timer, RT-900 / BT / GS-10B | 15–75 s | 30, 60, 120, 240, 480 s | RT-900 programmer; the GS-10B manual says "from 30 to 480s" |
| PTT-ID code length, all | 6 digits | 5 | firmware source reads five bytes; the programmers show five |
| DTMF letters, all | `0-9 *#ABCD` | `0-9 ABCD*#` | all three programmers; digits agree |
| Language option 2, RT-910s / RT-920 | Chinese | Russian | their programmers |
| VFO A voice privacy | shown, never stored | stored at 0x8011 | CHIRP bug; VFO B's is stored, and Radtel writes both |
| Side-key option 6, RT-900 / BT | SOS | not offered | Radtel says Torch |
| Side-key options 7–8, GS-10B | Switch AM/FM, Bluetooth | not offered | the manual's list ends SOS, PTT B |

**Withheld**, left as the radio has them:

- *Radio Operating Mode* (all): see above.
- *Noise reduction* (RT-900 BT, RT-920, GS-10B, BJ7800): CHIRP 0x9031, Radtel's
  RT-900 and RT-920 programmers 0x9032. The RT-910 programmer agrees with CHIRP,
  so the RT-910 BT has it.
- *Single display* (RT-920): Radtel calls the same byte Remote Kill.
- *AM step* (RT-920, BJ7800): CHIRP has five options, Radtel four.

**From Radtel only**: own DTMF ID and when it is sent (the five Radtels), mic gain
and the AM switch (RT-910s), weather channel (RT-920).

**Not offered**: the RT-920's and BJ7800's 45 broadcast and short-wave stations.
They are kept in every backup.

### Menu census

The GS-10B manual prints 51 menus, 0–50. Six are actions or belong to a channel
(store, delete, channel name, scan add, reset, version). Of the other 45, **44
are reached**; the one that is not is 46, noise reduction. No menu list was found
for the other six models, so their coverage is measured against Radtel's
programmers. Their settings pages offer these, which the form does not, besides
the withheld ones: the current band (0x9018; Radtel's firmware source and RT-920
programmer disagree on which value is A), Remote Kill and the current broadcast
station numbers on the RT-920, and single display on the RT-900 without
Bluetooth, which Radtel's shared RT-900 programmer lists and CHIRP says that
radio lacks.

## Evidence

| Check | Result |
|---|---|
| CHIRP oracle, all seven models on their own test images: a 14-memory matrix (simplex, 10 m, 6 m, 33 cm, ±, split, Tone, TSQL, DCS both ways, both cross directions with 645, NFM, AM, every power, receive-only air band, 12-character and lower-case names) | whole image byte-identical |
| CHIRP oracle, settings: every field set to a value the base does not hold | byte-identical except the fields from Radtel only |
| Decoding each test image's own memories | same as CHIRP |
| Reading each image's settings into a form and writing them back | no byte changes |
| Sabotage: two bytes flipped in our output | both reported |
| Radtel's own code on our images | RT-900, RT-900 BT, RT-920: 11 of 11 channels read as intended and re-encoded byte-identical. RT-910, RT-910 BT: 9 of 11, the other two losing only the AM bit. VFOs and settings read as set |
| Mock radio with the firmware's erase rule | whole regions, neighbours in a sector survive, refusals stop the write, all seven restore |
| Restore gate over CHIRP's images and this Mac's real backups | each image taken by its own model only |
| Hardware ladder | **skipped: nobody here owns one** |

The oracle proves the port matches CHIRP; Radtel's programmers are the second
source for the map. The connector, the restart after `E`, and what the radio does
with a zone name are unverified.

```sh
export CHIRP_SRC=<chirp checkout> RT900_OUT=/tmp/rt900-oracle
cargo test --lib radtel_rt900::oracle::oracle -- --ignored --nocapture
python3.12 -I ../scripts/radtel_rt900_family/chirp_oracle.py $RT900_OUT
```
