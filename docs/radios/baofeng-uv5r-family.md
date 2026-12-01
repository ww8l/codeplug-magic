# Baofeng UV-5R family — the Experimental models (#168)

Seven radios on the UV-5R clone protocol, each a model of its own on the
hardware-verified UV-5R session code (`src-tauri/src/radios/baofeng_uv5r`).
**All seven are Experimental**: built from CHIRP's `chirp/drivers/uv5r.py`
(b63b38d1, 2026-11-29; GPLv2-or-later) with no radio on the desk. Nothing about
any of them has been confirmed on hardware. The app labels them and warns
before every write.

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

**Census still open:** these counts reconcile against what CHIRP exposes, not
against each radio's manual menu list. Counting the manuals' menus, or checking
in the vendor CPS, is the next check.

## Evidence

| Check | Result |
|---|---|
| CHIRP oracle, memories: a 10–11-memory matrix per model (simplex, ±, split, Tone, TSQL, DTCS N/R, both cross directions, NFM, every power level, lower-case names, NOAA, 223.5 on the X3), on two radio-authored bases. The bases are CHIRP's `Radioddity_UV-5G.img` (`HN5RV011`) and a real UV-5R backup (`BFB251`, for the five models CHIRP never treats as "orig") | byte-identical memory and name arrays, all 7 models, both bases; CHIRP reads ours back as the same memories |
| CHIRP oracle, settings: every schema field set to a non-default value through CHIRP's own `get_settings` / `set_settings`, against ours | whole image byte-identical, all 7 models, both bases |
| Anchor decode: our decode of CHIRP's radio-authored UV-5G image against CHIRP's decode of it | 41 memories, all equal, under every model |
| Mock radio (`baofeng_uv5r/fake_tests.rs`): magic gating, F8HP's second magic, the UV-6 never asked for aux, a UV-6 settings write sending one block and verifying, a restore skipping CHIRP's calibration gaps | pass |
| Vendor CPS opening our images: Baofeng's UV-82C (V13.04.13), UV-82HP (US2S35) and BF-F8HP (P3, V13.05.10) programmers, from BTECH's official download page, run in a Windows VM. Each loaded our image converted to its `.dat` format (radio 0x0000–0x1E10 as decimal text, 16 bytes a line) | every channel field shown as intended: frequency, offset, split, CTCSS, DCS including inverted polarity, both cross-tone directions, power (MID for Med on the tri-power models), bandwidth. Settings checked on the UV-82C and UV-82HP screens: TOT, squelch, VOX, voice, ABR, work mode, menu / reset, display modes, DTMF side tone, save, scan resume, PTT delay, key / auto lock, BCL, beep, both VFOs in full, LED colours, tail clear, repeater tail, alarm mode, roger, VFO/MR, single PTT, TDR, TDR TX side, all 15 PTT-ID codes, DTMF speeds, ANI code and ANI ID. Two disagreements, both acted on: names (upper case only) and `ponmsg` (index reversed). The `.dat` carries no aux block, so the power-on message and band limits could not be checked this way; the UV-82HP programmer has no tone-burst field, so `tdrch` is CHIRP's alone |
| Hardware ladder | **skipped: nobody here owns one** |

The oracle proves the port matches CHIRP. It cannot show that CHIRP's map is
right for any of these radios. CHIRP has no test image at all for the UV-82,
UV-82HP, UV-82X3, BF-F8HP, UV-6 or GT-5R.

The harness is `baofeng_uv5r/oracle.rs` (ignored test) plus
`scripts/baofeng_uv5r_family/chirp_oracle.py` (CHIRP side, needs a CHIRP checkout
in `CHIRP_SRC`). `scripts/baofeng_uv5r_family/to_dat.py` converts an image to the
vendor programmers' `.dat`.
