# Radtel RT-470 family — the Experimental models (#168)

Eleven handhelds on one memory map, each a model of its own on one driver
(`src-tauri/src/radios/radtel_rt470`). **All eleven are Experimental**: ported
from CHIRP's `chirp/drivers/mml_jc8810.py` (6b872c1; GPLv2-or-later) and checked
against the makers' own programmers, against files real owners posted, and against
the makers' published firmware run in an emulator, with no radio on the desk. Nothing about any of them has been confirmed on hardware.

| Model | `driver_key` | Ident | Memories | Settings | Schema |
|---|---|---|---|---|---|
| Radtel RT-470 | `radtel_rt470` | `PROGRAMJC81U` | 256 | 172 | `radtel_rt470` |
| Radtel RT-470L | `radtel_rt470l` | `PROGRAMJC81U` | 256 | 172 | `radtel_rt470` |
| Radtel RT-470X | `radtel_rt470x` | `PROGRAMJC81U` | 256 | 172 | `radtel_rt470` |
| Radtel RT-470X BT | `radtel_rt470xbt` | `PROGRAMJC81U` | 256 | 173 | `radtel_rt470xbt` |
| Hiroyasu HI-8811 | `hiroyasu_hi8811` | `PROGRAMJC81U` | 256 | 172 | `radtel_rt470` |
| Radtel RT-630 | `radtel_rt630` | `PROGRAMJC81U` | 256 | 202 | `radtel_rt630` |
| Radtel RT-495 | `radtel_rt495` | `PROGRAMJC81U` | 256 | 202 | `radtel_rt630` |
| Anysecu UV-A37 | `anysecu_uva37` | `PROGRAMJC37U` | 256 | 178 | `anysecu_uva37` |
| Abbree AR-730 | `abbree_ar730` | `PROGRAMJC37U` | 256 | 178 | `anysecu_uva37` |
| Talkpod A36plus (5 W) | `talkpod_a36plus` | `PROGRAMJC37U` | 512 | 180 | `talkpod_a36plus` |
| Talkpod A36plus 8W | `talkpod_a36plus8w` | `PROGRAMJC37U` | 512 | 184 | `talkpod_a36plus8w` |

Names are 12 characters. There are no banks, zones or scan lists.

⚠ **The app cannot tell siblings apart.** The ident is shared, and the 8 bytes
that follow it change with the firmware and are shared between models. They let the
app refuse a stranger, not catch an RT-470X picked as a HI-8811. The model picked
has to be the radio on the cable.

On every model but the RT-470X BT those 8 bytes are not an ID at all: the firmware
sends whatever is left on its stack, so they change with each build. Three that
CHIRP does not list for the RT-470L (V2.00A, V2.02A–V2.12A, V2.13A–V2.17A) and two
for the HI-8811 were read from the firmware and added. A later build may be refused
until its bytes are added; the message gives them. The RT-470X BT sends its factory
band limits from 0xF230 instead (136–180, 400–520 MHz), so a unit made for another
market would be refused.

## Sources

- **CHIRP** 6b872c1, its eleven test images, and its issues 10376, 10458, 10513,
  10559, 10860, 10975, 11004, 11027, 11164, 11354, 11768 and 12088: owners' radio
  images, menu lists for seven of the models, and a USB recording of an A36plus.
- **Ten makers' programs**, run in the Windows VM: Radtel's for the RT-470,
  RT-470L, RT-470X, RT-495 and RT-630, Anysecu's UV-A37, Abbree's AR-730, and the
  A36plus platform's 256-, 512- and 999-channel ones. All .NET: their code was read,
  and each was made to read and write a simulated radio through its own serial code.
- **Makers' published firmware**, twenty-two builds covering eight of the models: RT-470
  V1.23A–V1.27A and V2.02A–V2.17A, RT-470L and RT-470X V1.17A–V1.19A, RT-470X BT,
  RT-630, RT-495, A36plus V1.26 and 8W V1.7. Run on a simulated processor, flash and
  serial port. The HI-8811 takes the RT-470L's. None was found for the UV-A37 or
  AR-730.
- Not found: a program for the RT-470X BT, and Hiroyasu's own. The HI-8811 was
  checked with the RT-470L's, the RT-470X BT's memories with the RT-470X's.

## Protocol

57600 8N1. The ident is answered `06`; `F` returns 8 bytes; then 0x40-byte
`R hi lo 40` / `W hi lo 40` blocks and `E`. It is the RT-900's session without
the `SEND` step and the cipher. CHIRP, all ten programs and the recording agree.

### Writing block 0 of a sector erases the sector

The RT-900's published firmware erases 4 KB when a sector's first block is
written. The recorded A36plus behaves the same way: about 90 ms to acknowledge
0x0000, 0x1000, 0xA000 and 0xB000, about 15 ms for every other block. So a region
always goes out whole, from its first block, and a sector that did not change is
not written.

| Address | Holds | Models |
|---|---|---|
| 0x0000–0x1FFF | memories 1–256, 32 bytes each | all |
| 0x2000–0x3FFF | memories 257–512 | A36plus, 8W |
| 0x8000–0x803F | VFO A / B | all |
| 0x9000–0x903F | settings; the 8W's own ANI name at 0x9030 | all |
| 0xA000–0xA13F | own DTMF ID, 15 PTT-ID codes, DTMF timing | all |
| 0xB000–0xB2FF | 60 ANI codes, 30 ANI names | RT-470, RT-470X BT |
| 0xB000–0xB2FF, 0xB500–0xB73F | the same, and 30 channel names | RT-470L, RT-470X, HI-8811 |
| 0xB000–0xB2BF, 0xB500–0xB73F | the same, and 30 channel names | RT-630, RT-495 |
| 0xB000–0xB43F | 60 ANI codes, 10 ANI names, 30 channel names | the other four |

**Channel names on the RT-470L, RT-470X and HI-8811.** V1.17–V1.19 firmware reads
30 names from 0xB500 for its CH-NAME menu; CHIRP and Radtel's programs stop at
0xB300, and the ANI list's erase takes the names with it. So the app reads to 0xB73F
and writes them back; they are not on the form. A CHIRP image does not have them: a
restore of one first reads the radio and keeps its names. Whether radios ship with
names there is not known.

**Never written: 0x4000–0x7FFF.** A Talkpod program for a 999-channel 8W keeps
memories 513–999 there. A radio that was sent 999 channels by a CHIRP test driver
came back with a corrupted display (CHIRP issue 11354), and nothing tells such a
radio from a 512-channel one, so both A36plus models stop at 512.

**Older A36plus firmware holds 256.** 512 came with V1.22. The flash may take
the rest either way, so the read-back cannot tell; the app warns when a codeplug
uses more than 256.

## Channels

| Bytes | Field |
|---|---|
| 0–3 / 4–7 | RX / TX frequency, lbcd, 10 Hz; TX `FF FF FF FF` = receive-only |
| 8–9 / 10–11 | RX / TX tone: CTCSS ×10; DCS 1–105 normal, 106–210 inverted |
| 12 / 13 | signal code / PTT-ID |
| 14 | power: High 0, Low 1, Middle 2 |
| 15 | narrow, encryption, busy lock, scan |
| 20–31 | name, padded `00` as the makers' programs do (CHIRP pads with spaces) |

The UV-A37, AR-730 and 5 W A36plus have two power levels; Medium is stored as High.
CHIRP gives the 8W two as well, but its manual and its firmware have a Medium.
There is no AM bit: the radio picks AM by frequency, so an AM channel outside
108–136 MHz is refused, and one inside is receive-only.

Chinese names left by a factory codeplug read as blank and are not changed.

## Bands

CHIRP's list for each model, less broadcast FM (65–108) and the air band (108–136)
on transmit. No maker states a transmit range that narrow for the RT-470, RT-470X,
RT-630 and RT-495, whose lists run to 999 MHz: a channel the radio cannot use is
programmed anyway and would be a dead memory.

## Settings

`scripts/radtel_rt470_family/gen_settings.py` drives CHIRP's own `set_settings`
one option at a time, so each field's mask and values are measured. `vendor.py`
then applies what the makers' programs and the owners' files show.

**Where CHIRP is overruled:**

| Setting | CHIRP | Used here | Why |
|---|---|---|---|
| RX End Tail, 8W | 0x9030 | not offered | the 8W's firmware keeps its own ANI name on the same byte |
| PF2, PF3 lists, RT-630 / RT-495 | no SOS | SOS | the firmware's menu has it. The RT-495's screen names it "PTT B", but the key sends SOS |
| Top key, both A36plus | no Reverse | Reverse | the firmware's menu, and the 8W's manual |
| Power, 8W | High / Low | High / Medium / Low | its manual and firmware |
| Tail frequency, RT-470; PTT-ID, RT-470X BT | left off | offered | the firmware's menus |
| Masks | the low bits of a byte | the whole byte | the firmware stores and reads whole bytes, and some radios hold FF or an unknown value there |
| Change Channel While Locked, Single Display, S-Meter | both A36plus | 8W only | not in the 5 W radio's menu list |
| ANI Name 61–80, UV-A37 / AR-730 | names | Channel Name 1–10 | ten names only; the next thirty are channel names |
| PF2 long, PF3 and top key, RT-630 / RT-495 | offers PTT B and others | Radtel's shorter lists | the RT-630 program |

**Where the makers' programs are overruled:** they label the time-out timer
30, 60, 90, 120, 150 s and swap RX and TX in "CTCSS/DCS Save To". The owners'
menu lists, CHIRP and the firmware say 30, 60, 120, 240, 480 s and All, RX, TX. Some
older 8W radios hold a time-out of 8, which V1.7 does not have: it reads as blank and
is left alone.

**From the programs only:** VFO A and B, busy lock, the radio's own DTMF ID and
when it is sent; Tail Phase on both A36plus; ANI Function and own ANI name on the 8W;
the channel-name lists. **From the firmware only:** Bluetooth on the RT-470X BT.

**Differs by firmware, on one form:** the 8.33 K step exists from V2.13A on the
RT-470s and is not offered there, since older builds have no such entry; the RT-470X
BT, RT-630 and RT-495 offer it. The RT-470 up to V1.27A has no OFF or Monitor for its
keys (it does its default action for OFF) and no PF3 long press. The repeater tail
delay is 1S–10S on the radio's screen; the form has CHIRP's 100–1000 ms, same order.

### Menu census

Counted against the newest menu list an owner posted for each model, or the menu in
the firmware. Store,
delete, channel name, tone scan, scan add, reset, version and the instruction page
are actions or belong to a channel.

| Model, firmware | Menus | Settings | Reached | Not reached |
|---|---|---|---|---|
| RT-470 V2.11A | 58 | 48 | 48 | — |
| RT-470L V1.17N | 56 | 47 | 47 | — |
| RT-470X | 58 | 48 | 48 | — |
| HI-8811 V2.00 | 58 | 48 | 48 | — |
| RT-470X BT V0.15 | 58 | 46 | 45 | short-wave FM / AM |
| RT-630, RT-495, firmware | 55 | 43 | 43 | — |
| UV-A37 V1.24 | 54 | 45 | 43 | language, Bluetooth |
| A36plus V1.22 | 55 | 46 | 45 | language |
| A36plus 8W V1.6 | 59 | 50 | 48 | language, RX end tail |

The 8W and 5 W A36plus have one language. The UV-A37's Bluetooth and language have no
known address. The RT-470X BT keeps its short-wave FM / AM choice outside the blocks
written. No list was found for the AR-730.

## Evidence

| Check | Result |
|---|---|
| CHIRP oracle, all eleven on their own test images: channel matrix and every setting | byte-identical, except the fields taken from the programs |
| 51 images from radios and owners, and 33 random codeplugs filling every memory and setting: 12,841 memories | every one read and written as CHIRP does |
| Writing each image's settings back unchanged | no byte changes |
| The driver against the makers' firmware in an emulator: read, restore a whole random codeplug, program 128 or 256 channels, read back | pass on the RT-470 (V1.27A, V2.13), RT-470L (V1.17, V2.11A, V2.13), RT-470X (V1.19A, V2.13), HI-8811 (the RT-470L's V1.17, V2.02, V2.13), RT-470X BT, RT-630, RT-495, A36plus and 8W. Not possible for the UV-A37 and AR-730. An emulator proves the firmware's own code accepts it, not the cable or the radio's timing. RT-470 V1.23A keeps no PF3 long press, and the read-back says so |
| Every menu in the firmware, choice by choice, against the form: address, labels, stored values | agree, apart from "Differs by firmware" above |
| Makers' programs reading the 33 random codeplugs from a simulated radio | every memory, ANI name and channel name correct. Settings agree except the ANI codes (below), the time-out and "Save To" labels (above), Monitor on a side key, which the RT-470's program lacks and turns into FM, and the channel-number display mode, which most of them lack and show as the name. They read both PTT-ID settings (0x900B and 0xA006) into one field; it holds ours from 0xA006 |
| Those programs' channel, settings, DTMF and ANI windows with our data loaded, all eleven models | drawn and looked at: they show what was written, but for the points above. Talkpod's 8W program has no Medium power: its channel window fails to open if a memory uses it, and its settings window if a VFO does. The radio's own menu can set Medium too |
| Driver at real timing over a pseudo-terminal, all eleven: program full, read back, restore | pass, about 40 s each |
| Radio off, silent, restarting, cable pulled mid-write | each reported, with the backup named |
| Restore gate over the real images and this Mac's other radio backups | each taken by its own model only |
| Hardware ladder | **skipped: nobody here owns one** |

**The ANI codes.** The five Radtel programs show 101–160 whatever the radio
holds and write that back. Their read routine looks for the last block of codes at
0xB0C0, where it never comes, instead of 0xB080. The A36plus programs, with the same
layout and the right address, read our codes correctly, as does CHIRP.

The programs also write PTT-ID (0x900B) and busy lock (0x900F) as off every time;
the app keeps them.

The connector, whether the radio restarts after `E`, and what it does with each
setting are unverified.

```sh
export CHIRP_SRC=<chirp checkout> RT470_OUT=/tmp/rt470-oracle
cargo test --lib radtel_rt470::oracle::oracle -- --ignored --nocapture
python3.12 -I ../scripts/radtel_rt470_family/chirp_oracle.py $RT470_OUT
cargo test --lib radtel_rt470::pty -- --ignored --nocapture
```
