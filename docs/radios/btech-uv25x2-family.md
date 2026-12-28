# BTECH UV-25X2 / QYT KT8900 family — the Experimental models (#168)

Ten mobiles on one clone session, each a model of its own on one driver
(`src-tauri/src/radios/btech_uv25x2`). **All ten are Experimental**: ported from
CHIRP's `chirp/drivers/btech.py` (7dd6b67, 2026-12-21; GPLv2-or-later, by Pavel
Milanes, Jim Unroe and others) and checked against the makers' own programmers,
with no radio on the desk. Nothing about any of them has been confirmed on hardware.

| Model | `driver_key` | CHIRP class | Fingerprint | Map | Settings |
|---|---|---|---|---|---|
| BTECH UV-25X2 | `btech_uv25x2` | `UV25X2` | `UC2012` | color | 152 |
| BTECH UV-25X2 Gen 2 | `btech_uv25x2g2` | `UV25X2_G2` | `UCB282` | color | 154 |
| BTECH UV-25X4 | `btech_uv25x4` | `UV25X4` | `UC4014` | color | 152 |
| BTECH UV-25X4 Gen 2 | `btech_uv25x4g2` | `UV25X4_G2` | `UCB284` | color | 154 |
| BTECH UV-50X2 | `btech_uv50x2` | `UV50X2` | `UC2M12` | color | 152 |
| BTECH UV-50X2 Gen 2 | `btech_uv50x2g2` | `UV50X2_G2` | `UC2M12` | color | 154 |
| QYT KT7900D | `qyt_kt7900d` | `KT7900D` | see the driver | color | 149 |
| QYT KT8900D | `qyt_kt8900d` | `KT8900D` | see the driver | color | 149 |
| QYT KT8900 | `qyt_kt8900` | `KT9800` | see the driver | mono | 135 |
| WACCOM MINI-8900 | `waccom_mini8900` | `MINI8900` | `M28854` | mono | 131 |

The color-screen radios show four channels and hold 8-character names; the mono
ones show two and hold 6. All have 200 memories, no banks and no zones.

⚠ **The two UV-50X2 generations answer alike.** Same magic, same fingerprint: the
app cannot tell which one is on the cable. Menu 31 can: `LANGUA` on the first
generation, `VOX` on the second. The wrong choice stores a language as a VOX level.

⚠ **Two other radios can answer as a KT8900D.** CHIRP lists `VC7062` for the
Radioddity DB25-G and `VC2002` for the QYT KT980 Plus as well, on the same magic.

CHIRP puts the KT8900R, UV-2501, UV-2501+220 and UV-5001 on the same maps. They
are not on this line of #168 and are not built.

## Sources

- **CHIRP** 7dd6b67, its test images, and its issues 2673 and 4269, which hold
  recordings of the makers' programmers talking to real radios.
- **The makers' programmers**, run in the Windows VM: BTECH's Gen 1
  (BTECH_2BAND_SQL_CPS, BTECH_4B_TFT_SQL_CPS) and Gen 2 (UV-X2 Gen2 CPS 1.0.1,
  BTECH_4B_TFT_VIP_CPS 2.0), QYT's KT8900 and four-band KT7900D / KT8900D programs, and the
  Juentai JT-6188 Mini's, the MINI-8900's twin.
- **Manuals**: BTECH's for both generations and QYT's KT7900D / KT8900D one. No menu list
  was found for the KT8900 or MINI-8900.

CHIRP has no KT8900 image. That model is checked on the MINI-8900's, which is
the same map.

## Protocol

9600 8N1. An 8-byte magic is answered with 50 bytes: `06`, 48 bytes of
description, `55`. The description holds the fingerprint. A radio whose
fingerprint is not one CHIRP lists for the chosen model is refused before
anything is read, and named if it is another model here.

- Read: `06 S hi lo len` → `06` (sometimes `05`), `X hi lo len`, data. `06` ends it.
  0x40 bytes at a time, 0x10 on the KT8900D (CHIRP issue 11851: it drops data).
- Write: `06 X hi lo 10` + 16 bytes → `06`, sometimes after one stray byte.

There is no checksum. The recordings show a radio taking single 16-byte blocks in
any order, so the app sends only the blocks that changed, where CHIRP and the makers'
programs send all of 0x0000–0x3100.

**One session per port opening.** In every recording the port is opened, DTR goes on, one
magic is sent, the transfer runs and the port is closed. The app does the same: the
read, the write and the read-back each open the port afresh, with DTR and RTS on. A KT8900D's
owner reports that opening the port restarts the radio, so the magic is tried up to six
times, a second apart. Recorded radios answered the magic in about 0.5 s and a block in 22–94 ms.

**Never written:** anything from 0x3100 up, where the band limits and the fingerprint are.
A restore leaves them as the radio has them.

| Address | Holds |
|---|---|
| 0x0000 | 200 memories, 16 bytes each |
| 0x0E00 | settings, one byte per menu: 0xE00 + the menu's number in the manual |
| 0x0ED0 / 0x0EE0 / 0x0EF0 | own ANI ID, code on PTT press, code on PTT release |
| 0x0F00 | VFO records, 0x20 bytes each |
| 0x1000 | names, 16 bytes each |
| 0x2900 | DTMF codes and remote control |
| 0x3C90 (mono), 0x3D80 (color) | band limits |
| 0x3F70 | fingerprint |

## Channels

FM and NFM, High and Low power, CTCSS, DCS and every cross mode, repeater shift, split,
receive-only and the scan flag. A Medium channel goes out Low. Names and
power-on messages take capital letters, digits, `+`, `-` and spaces; lower case is
raised and anything else becomes a space. That is narrower than CHIRP, which allows
lower case and most punctuation. The makers' programmers show `+`, `-` and spaces in
power-on messages, and factory messages use `-` and spaces, but their channel lists
leave all three out of a name. What the radio draws there is unverified.

## Bands

Receive bands are the limits each test image states. Transmit bands are the manuals': BTECH
144–148 and 420–450 MHz, and 222–225 on the UV-25X4s; QYT 136–174 and 400–480,
and on the KT7900D 220–260 and 350–390. A channel outside them is programmed
receive-only. The KT8900's and MINI-8900's transmit bands are QYT's.

CHIRP ends the KT7900D's third band at 370 MHz. The radio's own image and QYT's manual
say 390, which is used here.

## Settings

`scripts/btech_uv25x2_family/gen_settings.py` drives CHIRP's own `set_settings` one
option at a time over blank and full bytes, so each field's mask and values are
measured. `vendor.py` then applies the makers' differences.

**From the makers' programmers:**

| Setting | Models | Note |
|---|---|---|
| Busy channel lockout, add to scan | all | menus 15 and 16 |
| VFO receive and transmit tones | all | CHIRP maps them and offers no setting |
| Own ANI ID, codes sent on PTT press and release | all | five, six and six digits |
| Auto keypad lock | Gen 2, QYT, MINI-8900 | menu 4, 32 (QYT color) or 31 (mono) |
| Menus 44–47: TDR return, tail elimination | KT8900 | not in the JT-6188 program, so not on the MINI-8900 |
| Menu, reset, VFO / channel switch and FM radio allowed | BTECH | |

**Withheld**, left as the radio has them:

- *Band limits and fingerprint* (all).
- *Stunned state* (all): two DTMF flags CHIRP offers as "TX Disable" and "RX
  Disable". Set, they silence the radio. CHIRP's own UV-25X4 image has both set.
- *Alarm type*, menu 23 (BTECH): CHIRP stores Off, Alarm, ANI, Both as 0–3; BTECH's
  programmers store Alarm, ANI, Both as 0–2.
- *VFO step* (KT8900, MINI-8900): CHIRP stores 2.5 kHz as 0; both programmers have no
  2.5 and store 5 kHz as 0.
- *5-tone and 2-tone paging tables* (all): 391 CHIRP fields. Kept in every backup.

QYT's color radios have 15 multi-receive choices to BTECH's 16. QYT's manual and
CHIRP leave out M+A+B+D; QYT's program leaves out M+A+C+D instead. The app follows the
manual, and the list a KT8900D's owner read off the radio (CHIRP issue 4269) matches it.

Menu 25 on QYT's color radios is SIG-BP, off / on, by the manual, by CHIRP and by owners. QYT's
program shows the same byte as a ring time of 0–10 s; the app does not follow it.

The programmers also have a transmit-power calibration page. The app never touches it.

The decoder reset time runs to 20 s. CHIRP shows anything over 10 s as "8000 ms";
BTECH's and QYT's programs show the 16 s in the Gen 2 images as 16 s, as the app does.

### Menu census

| Radio | Menus in the manual | Reached | Not reached |
|---|---|---|---|
| BTECH Gen 1 | 62 (0–61) | 56 | 4 auto keypad lock, 23 alarm type; 26 channel name, 44 store, 45 delete, 61 reset |
| BTECH Gen 2 | 63 (0–62) | 58 | 23 alarm type; 26, 44, 45, 62 as above |
| QYT KT7900D / KT8900D | 58 (0–57) | 54 | 26, 44, 45, 57 as above |

The VFO's own menus (step, power, bandwidth, tones, offset and so on) are counted as
reached through the VFO sections. The channel name comes with the codeplug. Gen 1's
menu 4 is in its manual but not in its programmer, so its address is unproven and it
is left out. The KT8900 and MINI-8900 are measured against their programmers instead.

## Evidence

| Check | Result |
|---|---|
| CHIRP oracle, all ten models: a 16-memory matrix (simplex, ±, split, Tone, TSQL, DCS both ways, both cross directions with 645, NFM, each power, 6.25 kHz, receive-only, 12-character and lower-case names) | whole image byte-identical |
| CHIRP oracle, settings: every field set to a value the base does not hold | byte-identical except the fields from the makers only |
| Decoding each test image's own memories and settings | same as CHIRP, except the decoder reset time above |
| Sabotage: one byte flipped in our memories and one in our settings | both reported |
| Makers' programmers on every CHIRP image: open, save again | no byte changes, but for 14 blank bytes QYT's fills on the MINI-8900's |
| Makers' programmers on marked files: memories, tone and DCS lists, DTMF, every settings control | agree with the map, except as listed above |
| All seven makers' programmers on our own images, 200 memories and changed settings | channels shown as intended; saved again unchanged but for the two habits below |
| Real radios' dumps and recordings from CHIRP's issues, and CHIRP's images: every memory encoded again (`real_images.py`) | its own bytes; settings read as CHIRP reads them and written back unchanged |
| A random codeplug of all 200 memories, on every model | same as CHIRP |
| Real radios' recorded answers | KT8900 and KT8900D recognized, KT8900R refused |
| The driver at real 9600-baud timing on a pseudo-terminal (`pty_tests.rs`) | 200 memories in 77 s; 157 s on a KT8900D that restarts at every opening; a cable pulled, a radio silent mid-write and a radio switched off each stop with the right message |
| Six makers' programmers writing our image over a simulated serial port (all but the JT-6188's, which is in a recording of a real radio) | the app's magic, framing and limits: 784 blocks of 16 bytes, 0x0000–0x3100; the radio then holds our image, but for the table below |
| The same six reading the simulated radio | accept it and read 0x0000–0x3200 in 0x40-byte blocks; see the lost byte below |
| Mock radio | whole reads, one-block writes, nothing after a refused block, wrong models refused |
| Hardware ladder | **skipped: nobody here owns one** |

On saving, the color programs center a power-on line shorter than eight characters,
where the app and CHIRP start it at the left. BTECH's two Gen 2 programs also keep a
leftover English / Chinese list on the multi-receive byte (menu 0), which turns any
choice past M+A into M+A when a file is opened. That is their fault, not the map's: both show all
16 choices on the same byte.

The oracle proves the port matches CHIRP; the makers' programmers are the second source for the map.

When writing, the six programs also fill 0x2000–0x23FF with a fixed table. Some real radios
hold it and some hold FF there. CHIRP does not name it, and the app leaves it as it is.

When reading the simulated radio, all six lost the last byte of each 0x40-byte block (read as 0). In
the recording of a real JT-6188 Mini those bytes survive a read and a write, so the simulated
port is the suspect, but the cause was not found. The programs' reading is therefore not
evidence for the map; their writing is.

What only a radio can prove: the session on real hardware, the restarts, and what the radio
does with each setting.

```sh
export CHIRP_SRC=<chirp checkout> UV25X2_OUT=/tmp/uv25x2-oracle
cargo test --lib btech_uv25x2::oracle -- --ignored --skip encode_files
python3.12 -I ../scripts/btech_uv25x2_family/chirp_oracle.py $UV25X2_OUT

# whole radios: images in <dirs>, for example CHIRP's tests/images
python3.12 -I ../scripts/btech_uv25x2_family/real_images.py make /tmp/uv25x2-whole <dirs>
UV25X2_FILES=/tmp/uv25x2-whole cargo test --lib btech_uv25x2::oracle::encode_files -- --ignored
python3.12 -I ../scripts/btech_uv25x2_family/real_images.py check /tmp/uv25x2-whole

# the driver in real time, about 3 minutes
cargo test --lib btech_uv25x2::pty -- --ignored --nocapture
```
