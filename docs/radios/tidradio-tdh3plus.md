# TIDRADIO TD-H3 Plus (Hardware verified), and the TD-H3 settings fixed with it

Driver `src-tauri/src/radios/tidradio_tdh3plus` (a model of the TD-H8 family
driver). Settings tables and form: `scripts/tidradio_tdh3_family/gen_settings.py`.

## What has been confirmed on a radio

One TD-H3 Plus, firmware 1.0.53, over USB-C on 2026-12-19.

- **First write** (`hw_ladder.rs` step 1): power-on line 3 changed, 0x0000-0x1F7F
  sent, and every byte of that range read back as sent in the same session. After
  a power cycle the radio's start-up screen showed the new line. A fresh read after that restart differed from the one before it by those 13
  bytes and no others.
- **Four channels** (step 2, slots 196-199: AM, Low, High, minus offset with
  tone) written into a radio holding 58, and every byte read back as sent. After
  a power cycle the screen showed all four as intended.
- **A whole codeplug from the app** (2026-12-20), channels and settings together,
  then a settings-only write. Both verified, and the radio looked right after. Two
  lists of 94 gave 70 channels: every FM one, and none of the 24 digital. The next
  backup held those 70, with transmit frequencies matching the library. A 6 m
  repeater went in receive-only, outside the transmit bands.
- **A restore** (2026-12-20, `hw_ladder.rs` step 3, the same trait call as the
  app's button): a radio holding 70 channels was given back the 62-channel backup
  taken before them, and every written byte read back as sent. After a
  power cycle its brightness and first channel were the backup's. The button
  itself was not used.
- **Power has two levels.** Stored 0 shows Low, 1 shows High, and 2, which the
  TD-H3 driver leaves, also shows High. Output was not measured.
- It answers the TD-H3's magic with the TD-H3's ident, `P31183`.
- 0x0000-0x313F reads back. 58 channels decode. 0x1F80-0x2FFF is all 0xFF.
- Re-encoding the settings decoded from that image leaves it byte-identical.

**Not confirmed:** AM reception, the band limits, and most of the 66
settings one by one against the radio's menus.

## Source

The beta of CHIRP's `tdh8.py` in chirpmyradio.com issue 12216 (attachment 16494,
"Ver beta 120926.1", firmware 1.0.50). CHIRP's release has no TD-H3 Plus. It is
one source. TIDRADIO's own programmer has not been compared, and no TD-H3 Plus
manual was obtained, so **there is no menu census**: how many of the radio's
menus the 66 settings cover is unknown.

## How it differs from the TD-H3

| | TD-H3 | TD-H3 Plus |
|---|---|---|
| Memory | 0x2000 | 0x3140 |
| AM | not stored per channel by our driver | bit 0 of channel byte 15 |
| Shift direction | ignored by the radio, never written | channel byte 14 bits 1-0, from CHIRP's beta |
| Bluetooth, language, display, color, hang time | none | 0x1F29-0x1F37 |
| Power calibration, image 0x1F58 | set in every image seen | 0xFF in both seen |
| PF1 / PF2 short press | 7 choices | 8, adding PTT2 and OD PTT |

The handshake cannot separate them. The Plus model refuses a radio with TD-H3
calibration and empty memory above 0x3000. A restore on either model reads the
radio's calibration first and refuses when only one of the radio and the backup
has any. On the real Plus (2026-12-20) a restore of its own fresh backup went
through that check and the second handshake it needs, and every written byte read
back as sent. The refusals themselves are tested on a mock radio only.
Programming a Plus as a TD-H3 warns; writing TD-H3 settings to one is refused.

After a read, a Plus whose port was closed and reopened 2 seconds later did not
answer the handshake until it was switched off and on. The TD-H3 does the same.

Our encoding of 17 channels (simplex, repeater, split, CTCSS, DCS, cross tone,
AM, receive-only) laid over the real image matches the beta's, whole image, byte
for byte (`scripts/tidradio_tdh3_family/chirp_oracle.py`). That proves the port,
not the radio.

## What is written

Writes stop at 0x1F80. CHIRP's author reports writes above 0x3000 unreliable over
a cable, so that memory is in every backup and is never written or restored.

Withheld from the form (reasons in the generator's `PLUS_WITHHELD`):

- above 0x3000: talkaround, call code, PTT delay, SMS, Morse (8 settings)
- operating mode (region lock); kill and stun, which may be states
- FM work mode and FM receive, whose sources contradict each other
- FM default channel and the two last-tuned channels
- the two frequency-range limits, whose units are not established

## The TD-H3

Its form offered 80 fields and the driver wrote 24. It now offers 69 and writes
all of them; a test holds that. The 45 added are measured from CHIRP. On a real
TD-H3 (2026-12-20, `tidradio_tdh3/hw_ladder.rs`) the lamp key's short press and
Roger Beep were written and every byte read back. Roger Beep was seen on the
radio. The lamp key was seen as a flashlight after the restore; its written value,
Monitor, read back but was never tried by pressing it. (CHIRP calls the
key PF1. It is the bottom of the three side buttons, "LAMP / Customized Key" in the
manual; the middle one is PTT B.) Both VFO powers (Med, so three levels), both VFO steps and Sync read the
same as its menus. The restore, with its new look at the calibration, then put
the backup back and every byte read back. The other settings have not been seen
on a radio. Removed: the four VFO frequency and offset fields, two offset
directions, FM VFO, FM work mode, FM receive, kill and stun.

Two places differ from CHIRP's release, both from real bytes:

- **DTMF codes** are 15 digits and a length byte. CHIRP's own TD-H3 test image
  holds `01 02 03 FF.. 03` at 0x1838.
- **Group Code** is at 0x1831, not 0x1837. The 0xFF that means Off is at 0x1831
  in real TD-H3 and TD-H3 Plus images.

The TD-H8 3rd Gen and 3rd Gen HAM share this layout and still use CHIRP's
release for both. They are probably wrong in the same way.
