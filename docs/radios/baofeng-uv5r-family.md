# Baofeng UV-5R family — the Experimental models (#168)

Sixteen radios on the UV-5R clone protocol, each a model of its own on the
hardware-verified UV-5R session code (`src-tauri/src/radios/baofeng_uv5r`).
**All sixteen are Experimental**: built from CHIRP (b63b38d1, 2026-11-29;
GPLv2-or-later) with no radio on the desk. Seven come from `chirp/drivers/uv5r.py`
(#168's first entry); nine from `baofeng_wp970i.py` on `baofeng_common.py`
(#168's second entry, [the WP970I class](#the-wp970i-class-bf-a58--uv-9r)).
Nothing about any of them has been confirmed on hardware. The app labels them
and warns before every write.

| Model | `driver_key` | CHIRP class | Magic(s) | Aux block | Power | Bands | Settings |
|---|---|---|---|---|---|---|---|
| Baofeng UV-82 | `baofeng_uv82` | `BaofengUV82Radio` | UV82 | yes | High / Low | 130–176, 400–521 | 77 |
| Baofeng UV-82HP | `baofeng_uv82hp` | `BaofengUV82HPRadio` | UV82 | yes | High / Med / Low | 136–175, 400–521 | 77 |
| Radioddity UV-82X3 | `radioddity_uv82x3` | `Radioddity82X3Radio` | UV82 | yes | High / Low | 130–176, 200–260, 400–521 | 77 |
| Baofeng BF-F8HP | `baofeng_bff8hp` | `BaofengBFF8HPRadio` | 291, A58 | yes | High / Med / Low | 130–180, 400–521 | 74 |
| Baofeng UV-6 | `baofeng_uv6` | `BaofengUV6Radio` | UV6, UV6_ORIG | **no** | High / Low | 130–176, 400–520 | 19 |
| Baofeng GT-5R | `baofeng_gt5r` | `RadioddityGT5RRadio` | 291, ORIG | yes | High / Low | TX 144–148, 420–450; RX 130–176, 400–520 | 74 |
| Radioddity UV-5G | `radioddity_uv5g` | `RadioddityUV5GRadio` | UV5G | yes | High / Low | 130–176, 400–520 | 74 |

Bands are CHIRP's `valid_bands`, not the manufacturers' spec sheets.

## The WP970I class (BF-A58 / UV-9R)

CHIRP's `baofeng_wp970i.py` is a separate driver, but its `#seekto`s are radio
addresses and they land on the UV-5R's map: channels at 0x0000, names at
0x1000, the settings struct at 0x0E20 (byte for byte `uv5r.py`'s), VFOs at
0x0F08 / 0x0F28, ANI at 0x0CAA, the power-on message at 0x1EE0, the band
limits at 0x1FC0. Its clone code (`baofeng_common.py`) reads the same `S` /
`X` blocks, in the same order (the 0x1E80 / 0x1EC0 / 0x1FC0 probe, then main,
then aux), with the same dropped-byte workaround. Only its image *file* differs:
radio 0x0000–0x2000 with the ident at the end, where ours keeps `uv5r.py`'s
ident-first layout. So these are Variants on the same session, not a driver of
their own. (CHIRP's own BF-F8HP class in `uv5r.py` already tries the WP970I
magic — it is the A58 one.)

| Model | `driver_key` | CHIRP class | Magic | Power | Names | Bands | Settings |
|---|---|---|---|---|---|---|---|
| Baofeng BF-A58 | `baofeng_bfa58` | `BFA58` | WP970I | High / Low (0 / 1) | 7 | 130–180, 400–521 | 72 |
| Baofeng UV-82WP | `baofeng_uv82wp` | `UV82WP` | WP970I | High / Low (0 / 1) | 6 | 130–180, 400–521 | 72 |
| Baofeng GT-3WP | `baofeng_gt3wp` | `GT3WP` | WP970I | High / Low (0 / 1) | 7 | 130–180, 400–521 | 72 |
| Retevis RT6 | `retevis_rt6` | `RT6` | WP970I | High / Low (0 / 1) | 6 | 130–180, 400–521 | 72 |
| Baofeng UV-9R | `baofeng_uv9r` | `UV9R` | WP970I | High / Low (0 / 1) | 7 | 130–180, 400–521 | 72 |
| Baofeng UV-9G | `baofeng_uv9g` | `UV9G` | UV9G | High / Low (0 / 1) | 7 | 130–180, 400–521 | 72 |
| Baofeng BF-A58S | `baofeng_bfa58s` | `BFA58S` | WP970I | High / Low (0 / 2) | 7 | 130–180, 200–260, 400–521 | 74 |
| Baofeng UV-S9X3 | `baofeng_uvs9x3` | `UVS9X3` | UVS9X3 | High / Low (0 / 2) | 7 | 130–180, 200–260, 400–521 | 74 |
| Baofeng 5RX | `baofeng_5rx` | `BF5RXRadio` | UVS9X3 | High / Low (0 / 2) | 7 | TX 136–174, 200–260, 400–520; RX also 108–136, 350–390 | 74 |

CHIRP's aliases: the BF-A58 is also the Rugged RH5X and UV-9R Pro; the BF-A58S
is also the UV-82III.

**Magics.** The WP970I magic is the A58 one, and the UV-S9X3 magic is the
UV-5R's 291 one, byte for byte. So six of these answer the same magic (and so
does a BF-F8HP), and the UV-S9X3 and 5RX answer the UV-5R's. As with the first
seven, the operator's choice of model decides.

**What differs from `uv5r.py`:**

- **Power: we follow Baofeng's programmer here, not CHIRP** (Tim,
  2026-12-02). CHIRP gives six of these High / Med / Low (0 / 1 / 2) with VFO
  power in `txpower3` (bits 0–1). Baofeng's WP970I and GT-3WP programmers
  offer High / Low, store Low as 1 (CHIRP's Med; a 2 they show as HIGH), and
  keep VFO power in bit 7 of VFO+0x17 — the UV-5R's own `txpower` field, which
  these six now use. So a channel's Low is 1, Med is written as High, a stored
  2 reads as High, and bits 0–1 of the VFO byte are left as read. The UV-9G's
  own programmer lists H, L, M, which would put Mid at 2, but it saves decoded
  XML, so that cannot be read; the UV-9G is High / Low with the rest.
  The tri-band three (`_tri_band`), which have no vendor programmer to check
  against, keep CHIRP's two levels stored as High 0, Low 2
  (`TXPOWER_HIGH` / `TXPOWER_LOW`), and their VFO power the same two bits (key
  `vfoa.txpower_hilo`). A 1 read from one of them is shown as High, as CHIRP
  intends.
- **Names:** six characters on the UV-82WP and RT6; the seventh cell is left
  0xFF.
- **The 220 band limits** at radio 0x1FCA (`limits.vhf2`), on the tri-band
  three. They are inside the band-limit block a settings write already sends.
- **5RX receive-only bands.** CHIRP lists 108–136 and 350–390 among its
  `valid_bands` and says nothing about transmit. A channel there is written
  receive-only (TX frequency 0xFF, CHIRP's duplex "off"), the safe reading.
- **VFO frequency.** CHIRP's `apply_freq` here writes the eight digits and
  leaves the band bit as read, where `uv5r.py` sets it from the frequency. We
  set it, the one place we leave this driver on purpose: every radio-authored
  image of this class (BF-A58S, 5RX, UV-S9X3, UV-9G) stores VFO B on UHF with
  band 1, and the vendor WP970I and GT-3WP programmers write 1 with UHF and
  refuse a UHF frequency while the band says VHF. The CHIRP oracle applies the
  same correction to CHIRP's output before comparing.
- **Settings** (`gen_schemas.py`): no BCL, alarm code or band-limit TX
  enables; backlight timeout is Off / 1–10; the timeout list ends at 600 s;
  plus when to send the PTT ID (`settings.pttid`) and the alarm sound.

**Two CHIRP drivers disagree on DTMF.** CHIRP's UV-S9X3 and 5RX test images
carry firmware `HN5RV011` — the string on which `uv5r.py` switches to the
`0123456789ABCD*#` map. `baofeng_wp970i.py` never switches. The digits agree in
both maps, so on a WP970I-class model with that firmware only digits are used:
a code is read and written only when every character is a digit, and is left
exactly as read otherwise. On any other firmware the usual map applies.

**Left out, as on the first seven:** CHIRP's `ponmsg`, its FM preset (three
storage methods, picked by what the byte already holds), the service squelch
thresholds, and the read-only firmware / 6+ power-on messages.

### WP970I class, vendor CPS

Baofeng's WP970I programmer (the UV-9R download) and GT-3WP programmer are the
same VB6 tool as the UV-82C's (V13.04.13; a blank saved from either is
byte-identical to the UV-82C's), and both carry the ident `WP970I `. Each
opened our image and showed every channel as intended. A re-save after one
edit changed exactly that byte, so the tool normalises nothing else. What it
disagrees with CHIRP on:

| What | CHIRP `baofeng_wp970i` | Vendor WP970I / GT-3WP CPS | Status |
|---|---|---|---|
| VFO band bit (radio 0x0F1A / 0x0F3A, bit 0) | left as read | set with the band (VFO B to UHF: 0 → 1); UHF frequency refused while band is VHF | **acted on**: we set it. Radio-authored images agree |
| Channel power (byte 14, bits 0–1) | High / Med / Low = 0 / 1 / 2 | HIGH / LOW only; LOW written as 1; a 2 is shown as HIGH | **acted on** (Tim: follow the CPS): High 0, Low 1 on the six two-level models |
| VFO power (radio 0x0F1F / 0x0F3F) | bits 0–1, `txpower3` | bit 7: LOW wrote 0x41 → 0xC1 on VFO A, and the same on VFO B | **acted on**: bit 7 (the UV-5R's `txpower`) on those six; bits 0–1 left as read |

The UV-9G programmer (PRG-P52UV-GMRS) lists power as H, L, M in that order —
the order that would match stored 0 / 1 / 2 if it lists by index — but it saves
decoded XML, so what it stores cannot be read. None of CHIRP's four
radio-authored images for this class has bit 7 set at 0x0F1F / 0x0F3F, nor a
channel power of 2 on a non-tri-band model, so the power rows rest on the
programmers alone. None of this is confirmed on a radio.

## Empty slots

A memory is empty when its **first byte** is 0xFF. Both CHIRP drivers test it
that way. Until this change the family tested all four RX bytes, and CHIRP's
BF-A58S, UV-S9X3 and 5RX images show the difference: a deleted slot there
holds `ff 25 89 25 …`, only byte 0 cleared, and the old test read those as
channels. It affects only the decoded channel list (the download sample and
the read-back table); writes and verification compare raw bytes. None of Tim's
35 UV-5R backups has a slot like that, so on his radio the two tests agree.

## Identification

Each model tries only its own magics, in CHIRP's order. A radio that answers
none of them is refused before a block is read. That is CHIRP's live gate too:
its `_basetype` firmware strings only label a *file*, and they cannot separate
siblings. CHIRP's own Radioddity UV-5G image carries `HN5RV011`, which is in
the UV-82X3's list. `N5RV` is in both the UV-5R's and the F8HP's lists, and
`N5R2` is in both the UV-5R's and the UV-82HP's.

So models that share a magic cannot be told apart by the app, and the operator's
choice of model decides:

- UV-82, UV-82HP and UV-82X3 all answer the UV-82 magic.
- UV-5R, GT-5R and BF-F8HP all answer the 291 magic. Before this change, an
  F8HP owner had to program it as a UV-5R, with a two-level power encoding on a
  three-level radio: Low was written as 1, which an F8HP reads as Med.

A backup this app takes is named for the model (`uv82hp-prewrite-….img`), and a
restore refuses a sibling's backup by that prefix. The image shape is identical,
but band limits and power levels mean something else on the other radio. A file
with no family prefix (a CHIRP `.img`) is allowed.

**A file CHIRP saved restores too** (`restore_image_for`). CHIRP appends
metadata naming the model it saved the file as; restore drops it, and refuses
the file unless that name is this model's or one of CHIRP's aliases for it
(`Variant::chirp_models`). On the WP970I class, CHIRP's `baofeng_wp970i` layout
(radio 0x0000–0x2000, then the ident) is rearranged into ours, and a file in
that layout without the metadata is refused, since nothing then says which
`baofeng_common` radio it came from. Checked against every `.img` on hand
(`oracle::restore_gate_on_real_files`): each of CHIRP's 5RX, BF-A58S, UV-9G,
UV-S9X3 and UV-5R images is taken by its own model only; the GMRS-V1/V2,
MURS-V1/V2, UV-6R and UV-5G Pro images by none; the app's own UV-5R backups by
the UV-5R only, and every other radio's backup by none. A CHIRP file old
enough to carry no metadata (CHIRP's F-11 image) is still judged on shape
alone, as before.

## What differs from the UV-5R

- **UV-6: no aux block.** The image is 0x1808 bytes. The download opens with
  CHIRP's discarded read of block 0x0000, then reads the main block, and never
  addresses anything above 0x1800. Settings writes send no aux range, and a
  restore accepts only the short image.
- **Three power levels** (UV-82HP, BF-F8HP): `lowpower` 0 High, 1 Med, 2 Low.
  VFO power is `txpower3`, the low two bits of VFO byte 0x17.
- **Names are upper case on every model**, as on the UV-5R. CHIRP gives the
  UV-82 an ASCII charset and the UV-82HP alphanumerics with lower case.
  Baofeng's own UV-82C and UV-82HP programmers show only A–Z and 0–9, though:
  "Simplex" came up as `S` and an all-lower-case name as blank.
- **Receive-only channels** (GT-5R): a channel outside 144–148 / 420–450 is
  written with the TX frequency all 0xFF, which is CHIRP's duplex "off".
- **DTMF code map**: on firmware whose message line 1 (image 0x1838) is
  `HN5RV01`, PTT-ID and alarm codes use `0123456789ABCD*#` instead of
  `0123456789 *#ABCD`. This is decided per image, as CHIRP does.

## Firmware before BFB291 ("orig")

CHIRP's `_is_orig()` is read from the image's firmware string, on the classes
that leave it to the firmware: the UV-5R, GT-5R and UV-5G. On such firmware the
band limits are the `limits_old` block (image 0x1910, radio up to 0x1FE0), and
a settings write sends that longer aux range. The VFO step list is also the
6-entry one there.

Tim's UV-5R (BFB251) is orig. All 40 of its backups hold the radio's factory
limits in `limits_old`: VHF on, 136–174, and UHF on, 400–479. `limits_new` reads
zeros in 39 of them. Until this change the UV-5R driver read and wrote
`limits_new`, a block that firmware does not use, so the profile's band limits
never reached the radio. Reading `limits_old` is backed by the radio's own
bytes. Whether a written change takes effect has not been checked on the radio.

## Settings (generated)

`scripts/baofeng_uv5r_family/gen_schemas.py` writes each schema from the
UV-5R's own and the differences CHIRP's `_get_settings` makes for that model:

- the VFO step list is `STEP291_LIST`. Every model here is "not orig" by CHIRP's
  class, or (GT-5R, UV-5G) in practice. On a GT-5R or UV-5G that does report
  pre-BFB291 firmware, the step fields are skipped on read and write, rather
  than written with the wrong list;
- **not** CHIRP's Power-On Display choice (`ponmsg`). CHIRP lists that byte as
  Full / Message, and Baofeng's UV-82C and UV-82HP programmers list it as
  MSG / Full. With the index unsettled it is left out, as on the UV-5R;
- the UV-82 family gets roger beep TX / RX, VFO/MR switching and single PTT;
- the UV-82HP gets VFO/MR switching, single PTT and tone-burst frequency;
- the tri-power models get VFO power High / Mid / Low;
- the UV-6 loses backlight, display modes, LEDs, the RESET / menu locks, the
  power-on message, band limits, the VFOs and work mode. It gains a dual-watch
  channel and alarm sound, and its autolk byte is VOX. It has **no DTMF**,
  because CHIRP returns from `_get_settings` before the DTMF group for an image
  without the aux block.

CHIRP offers three things no schema carries: `ponmsg` (above), the 20 service squelch calibration
thresholds (excluded on purpose, as on the UV-5R) and its "Range Override
Parameter" (a CHIRP upload flag, not a radio setting).

### Menu census, WP970I class (2026-12-02)

Against each radio's own manual (transcriptions and sources in
`scratchpad/baofeng_wp970i/manuals/`, gitignored). Three menus are actions,
not settings: MEM-CH, DEL-CH and RESET.

| Model | Manual | Menus | Settings menus | Reached | Channels only | Not reached |
|---|---|---|---|---|---|---|
| BF-A58 | FCC filing 2AJGM-BFA58 | 42 | 39 | 32 | 4 | BCL, PONMSG, A/B-BP |
| GT-3WP | Baofeng (Radioddity download) | 42 | 39 | 32 | 4 | BCL, PONMSG, A/B-BP |
| RT6 | Retevis (ManualsLib); same text as the GT-3WP's | 42 | 39 | 32 | 4 | BCL, PONMSG, A/B-BP |
| UV-9R | Radioddity's UV-9R manual (T51-EN-V1.1); the GT-3WP's text unnamed | 42 | 39 | 32 | 4 | BCL, PONMSG, A/B-BP |
| UV-9G | FCC filing 2AJGM-UV9G (P52UV) | 42 | 39 | 32 | 4 | BCL, PONMSG, R-TONE |
| 5RX | FCC filing 2AJGM-5RX | 40 (no BAND menu: a key) | 37 | 31 | 4 | BCL, PONMSG |
| BF-A58S, UV-82WP | none found | — | — | — | — | — |
| UV-S9X3 | none of its own; a UV-10R-series manual names it but is dual-band | (40 in that manual) | — | — | — | — |

- **Reached** (32): SQL, STEP, TXP, SAVE, VOX, W/N, ABR, TDR, BEEP, TOT, VOICE,
  ANI, DTMFST, S-CODE, SC-REV, PTT-ID, PTT-LT, MDF-A, MDF-B, AUTOLK, SFT-D,
  OFFSET, the three LED colours, AL-MOD, BAND (set from the VFO frequency),
  TDR-AB / TX-AB, STE, RP-STE, RPT-RL and ROGER. STEP, TXP, W/N, S-CODE, SFT-D,
  OFFSET and BAND are each VFO's settings; TXP and W/N are also every channel's.
- **Channels only** (4): R-DCS, R-CTCS, T-DCS, T-CTCS. Every channel carries its
  tones; a VFO's tones are not offered, by CHIRP either.
- **Not reached:**
  - BCL. The channel's busy-lock bit is written 0, as on the UV-5R, and CHIRP
    offers no global BCL for this class (the UV-5R's byte is not assumed).
  - PONMSG. Left out on purpose; the two sources disagree on the index.
  - A/B-BP, "tone end of reception" OFF / A / B: in four manuals, in no
    CHIRP driver and on no vendor-programmer screen. No address is known.
  - R-TONE on the UV-9G (1000 / 1450 / 1750 / 2100 Hz). The UV-82HP's tone
    burst has the same options, but nothing puts it at the same address on
    this radio, so it is not inferred.
- **Where a manual's options disagree with CHIRP's** (no change made; the radio
  decides): the BF-A58's menu 1 is SPACING 12.5 / 25 kHz, and the 5RX's STEP
  is 12.5 / 25 only, against CHIRP's eight steps. VOICE is OFF / ON on the
  BF-A58 / GT-3WP family and OFF / CHI / ENG on the 5RX and UV-9G. ABR is
  OFF / 1–5 s on the BF-A58, against CHIRP's Off / 1–10.
- **Power, per manual:** BF-A58 HIGH / LOW, UV-9G 4 W / 0.5 W, 5RX HIGH only
  printed. The GT-3WP / RT6 / UV-9R manual lists **HIGH / MID / LOW (5 / 3 /
  1 W)**, although its own spec table says 5 W / 1 W and the vendor programmer
  offers two. Under the vendor encoding now used, that manual's MID would be the
  1 we write for Low. Kept at two levels (Tim, 2026-12-02): the
  programmer and the spec table outweigh the menu table, and a Low that turns
  out to be MID still transmits below High.
- **Settings with no menu**, offered because CHIRP and the programmer have
  them: alarm sound, FM radio, key lock, menu / reset locks, display A / B,
  work mode and MR channels, power-on message, band limits, DTMF speeds and
  the 15 PTT-ID codes.

## Evidence

| Check | Result |
|---|---|
| CHIRP oracle, memories: a 10–11-memory matrix per model (simplex, ±, split, Tone, TSQL, DTCS N/R, both cross directions, NFM, every power level, lower-case names, NOAA, 223.5 on the X3), on two radio-authored bases. The bases are CHIRP's `Radioddity_UV-5G.img` (`HN5RV011`) and a real UV-5R backup (`BFB251`, for the five models CHIRP never treats as "orig") | byte-identical memory and name arrays, all 7 models, both bases; CHIRP reads ours back as the same memories |
| CHIRP oracle, settings: every schema field set to a non-default value through CHIRP's own `get_settings` / `set_settings`, against ours | whole image byte-identical, all 7 models, both bases |
| Anchor decode: our decode of CHIRP's radio-authored UV-5G image against CHIRP's decode of it | 41 memories, all equal, under every model |
| Mock radio (`baofeng_uv5r/fake_tests.rs`): magic gating, F8HP's second magic, the UV-6 never asked for aux, a UV-6 settings write sending one block and verifying, a restore skipping CHIRP's calibration gaps; a CHIRP-saved file (wp970i layout or uv5r.py's, with its metadata) restoring as our image, and refused when its metadata names another model or is missing | pass |
| Vendor CPS opening our images: Baofeng's UV-82C (V13.04.13), UV-82HP (US2S35) and BF-F8HP (P3, V13.05.10) programmers, from BTECH's official download page, run in a Windows VM. Each loaded our image converted to its `.dat` format (radio 0x0000–0x1E10 as decimal text, 16 bytes a line) | every channel field shown as intended: frequency, offset, split, CTCSS, DCS including inverted polarity, both cross-tone directions, power (MID for Med on the tri-power models), bandwidth. Settings checked on the UV-82C and UV-82HP screens: TOT, squelch, VOX, voice, ABR, work mode, menu / reset, display modes, DTMF side tone, save, scan resume, PTT delay, key / auto lock, BCL, beep, both VFOs in full, LED colours, tail clear, repeater tail, alarm mode, roger, VFO/MR, single PTT, TDR, TDR TX side, all 15 PTT-ID codes, DTMF speeds, ANI code and ANI ID. Two disagreements, both acted on: names (upper case only) and `ponmsg` (index reversed). The `.dat` carries no aux block, so the power-on message and band limits could not be checked this way; the UV-82HP programmer has no tone-burst field, so `tdrch` is CHIRP's alone |
| **WP970I class**, CHIRP oracle (`baofeng_wp970i.py`): the same matrix plus 223.5 MHz on the tri-band three, and 121.5 / 360 MHz on the 5RX; every schema field set to a non-default value. Run on all four of CHIRP's radio-authored images for this driver (BF-A58S, UV-9G, UV-S9X3 and 5RX, converted to our layout) and on a real UV-5R backup | byte-identical memory and name arrays and whole settings images, all 9 models, all 6 bases (the four, CHIRP's UV-5G image and the real backup), after three translations where we follow the vendor programmer: the VFO band bit, and on the six two-level models channel Low as 1 and VFO power in bit 7 (bits 0–1 then held as read). CHIRP reads our memories back as given. The original seven and the UV-5R match on the real backup; on CHIRP's images the UV-5R differs only in the VFO step byte, which our encoder leaves alone when the image's firmware has the other step list (as on `main`) |
| WP970I class, anchor decode: our decode of each CHIRP image against CHIRP's | 22 memories (BF-A58S, UV-S9X3, 5RX images) and 65 (UV-9G), all equal under every model (CHIRP's power labels translated to the vendor programmer's on the six two-level models). This is what found the empty-slot rule above. Under the tri-band classes CHIRP cannot decode 7 of the UV-9G image's memories (Med power it has no level for; CHIRP's own error path then fails), so those are skipped |
| WP970I class, mock radio: the UV-9G refusing a WP970I radio; a BF-A58S settings write reaching the 220 limits, VFO Low as 2 and PTT ID, and verifying; digits-only DTMF on HN5RV01 | pass |
| WP970I class, vendor CPS: Baofeng's WP970I programmer (from the UV-9R download, V13.04.13) and GT-3WP programmer, run in the VM, each opening our UV-9R / GT-3WP image as `.dat`; the UV-9G's (PRG-P52UV-GMRS V2.5, .NET) saves decoded XML, so it is not a byte oracle | channels: frequency, offset, split, CTCSS, DCS both polarities, both cross directions, bandwidth and names as intended (names shown A–Z0–9, as on the UV-82C). Settings screen as intended except the VFOs. Three disagreements, below |
| Hardware ladder | **skipped: nobody here owns one** |

The oracle proves the port matches CHIRP. It cannot show that CHIRP's map is
right for any of these radios. CHIRP has no test image at all for the UV-82,
UV-82HP, UV-82X3, BF-F8HP, UV-6 or GT-5R.

The harness is `baofeng_uv5r/oracle.rs` (ignored test) plus
`scripts/baofeng_uv5r_family/chirp_oracle.py` (CHIRP side, needs a CHIRP checkout
in `CHIRP_SRC`). `scripts/baofeng_uv5r_family/to_dat.py` converts an image to the
vendor programmers' `.dat`.
