# Yaesu FT-1D, FT2D and FT3D — the FT5D's siblings, Experimental (#168)

Three handhelds on the hardware-verified **FT5D**'s code (`src-tauri/src/radios/yaesu_ft5d`,
the family half in `family.rs`). Each has a thin model folder of its own
(`yaesu_ft1d`, `yaesu_ft2d`, `yaesu_ft3d`). They are programmed the way the FT5D is.
The operator backs the radio up to its microSD card. The app patches memories,
banks and the profile's settings into that `BACKUP.dat`. Then the radio's own
SD CARD → BACKUP → Read from SD loads it back. There is no cable path.

**All three are Experimental.** The memory and settings map is CHIRP's `ft1d.py`
/ `ft2d.py` (b63b38d1; GPLv3-or-later). Where Yaesu's own programmers disagree
with CHIRP, the app follows Yaesu: ADMS-6 for the FT-1D, ADMS-8 for the FT2D,
ADMS-11 for the FT3D, decompiled and run headless in the Windows VM. Nobody here
owns one of these radios, so **nothing about them has been confirmed on hardware.**
The app labels them and warns before every write.

| Model | `driver_key` | CHIRP class | Card file | Checksum | Model in file | Names | Settings |
|---|---|---|---|---|---|---|---|
| Yaesu FT-1D | `yaesu_ft1d` | `FT1Radio` (`AH44M`) | `FT1D/BACKUP/BACKUP.dat`, 131072 B, split | u32 BE @ `0x1FF00` | none | Yaesu table | 64 |
| Yaesu FT2D | `yaesu_ft2d` | `FT2D` / `FT2Dv2` (`AH60M` / `AH60G`) | `FT2D/BACKUP/BACKUP.dat`, 131072 B, split | u32 BE @ `0x1FF00` | none | ASCII | 66 |
| Yaesu FT3D | `yaesu_ft3d` | `FT3D` (`AH72M`) | `FT3D/BACKUP/BACKUP.dat`, 130496 B, linear | u32 BE @ `0x1FDBC` | `AH72` @ `0x220` | ASCII | 64 |

## The card file (from Yaesu's programmers)

The layout of the body (CHIRP's clone address − 10) is the same in all four
models. That is why the FT5D's patcher is the base. What differs is the container.

- **FT3D:** the FT5D's container: the body is the file, and a u32 big-endian sum
  of everything before the checksum sits at `0x1FDBC`. ADMS-11 refuses a file
  without `AH72M` in its 10-byte header at `0x220` (`Database.IsChk10ByteHeader`).
  The app keeps the radio's header and refuses an FT5D backup as an FT3D's.
- **FT2D, FT-1D:** a 131072-byte file in two 64 KiB halves. Body
  `[0, 0xFEC0)` is file `0`, and body `[0xFEC0, 0x1FDC0)` is file `0x10000`.
  The checksum at `0x1FF00` sums only those two runs. This is ADMS-8 /
  ADMS-6's `MainForm.ReadSdData` and `calc_chkSum`, transcribed. **The file
  holds no model.** ADMS-6 and ADMS-8 load any file whose sum checks out. An
  FT2D backup and an FT-1D backup cannot be told apart by their bytes. The app
  goes by the folder the radio wrote the file into, and refuses a path through
  another family model's folder (`family::folder_mismatch`).

## Receive coverage

`rx_bands` for all three is ADMS-8 / ADMS-6's US table: `add_StepFreq` with
`cpuType 0` throws for anything outside it. The table reads 0.51–774, 803–824,
850–869, 895–915, 944–960 and 989–1000 MHz. The FT2D manual prints the same
thing as "803–999 MHz (Cellular Blocked, USA version)". A channel in a gap is
refused at export, not written as a memory the radio will not tune. A 927.5 MHz
row made ADMS-8 refuse an early test file, which is how this was found.
**The FT3D's gaps are the siblings' table.** ADMS-11 has no gap table, and Yaesu's
FT3DR spec says only "USA cellular blocked". The app takes the conservative side.

## Findings — where the app departs from CHIRP

Each one changed what the app writes. Several are in code the hardware-verified
**FT5D** shares. Those are marked **(FT5D too)** and have not been checked on
Tim's FT5D.

1. **The record's tune step carries the sub-kHz digits (FT5D too).** The record
   stores whole kHz. ADMS rounds the stored kHz up to the record's step grid, so
   with the 5 kHz step 462.5625 comes back as 462.565. CHIRP's `fix_rounded_step`
   guesses instead, so CHIRP agreeing proved nothing. The app now stores 12.5 or
   6.25 kHz for an off-grid frequency, and 5 kHz otherwise as before. **Tim's own
   FT5D did exactly this.** Its one off-grid memory, 927.7875, is stored by the
   radio at step 12.5. Every on-grid FT5D byte is unchanged. An 8.33 kHz
   airband channel gets the 8.33 kHz step: ADMS-11 restores every slot of that
   raster exactly from it, and ADMS-6/-8 restore the first slot of each pair.
   Under the 5 kHz step, all of them came back wrong. How the radio decodes it
   is unverified.
2. **Banks with members are marked in use (FT5D too).** `bank_used` at body
   `0x540` is `0x0000` for a bank with members (ADMS-11, and Tim's FT5D), and
   `0xFFFF` otherwise. The app never set it. CHIRP writes `0x0006`, and won't
   read the members of a `0xFFFF` bank.
3. **Digital popup is stored as index + 9 (FT5D too).** 0 = Off. CHIRP's
   callback and ADMS-6, -8 and -11 agree. The generated table had raw indices.
4. **LCD contrast is each model's own byte.** ADMS-8 (FT2D) stores a whole byte
   with Level 1 = 19, and ADMS-6 (FT-1D) uses Level 1 = 17. Every radio-authored
   image holds 25, the FT2D manual's default Level 7. The FT3D has no contrast
   setting (ADMS-11), so it is not offered there. CHIRP reads a nibble. *Open for
   the FT5D:* its table stores the level − 1 where CHIRP stores the level, and the
   FT5D may have no contrast menu at all.
5. **APRS time source, `0xBECB` bit 7 (FT5D too).** ADMS-6, -8 and -11 all read
   0 = AUTO (GPS) and 1 = MANUAL. CHIRP's list is the reverse of its own field
   name, `set_time_manually`.
6. **APRS time zone, `0xBFE9` (FT5D too).** All three ADMS list UTC−13:00 …
   +13:00 in plain half-hour steps. CHIRP swaps each negative half hour and calls
   index 27 "−00:30". Whole-hour zones were never wrong.
7. **APRS position select (FT5D too).** CHIRP puts it on APRS + 26 (`0xBEDA`).
   All three ADMS read that byte as the beacon-status TX rate. The position
   select is APRS + 24 (`0xBED8`): 0 = GPS, 1 = Manual, 3–12 = P1–P10. The field
   moved and became a list.
8. **AMS TX mode, Digital + 178 (FT5D too).** ADMS-8 and ADMS-11 store TX FM = 2
   and TX DN = 3. CHIRP calls 1 "TX DIGITAL", but 1 is ADMS-8's MANUAL and is
   nothing on the FT3D. **The FT-1D keeps CHIRP's list** (1 = TX DIGITAL):
   ADMS-6 never reads this byte, so no Yaesu source covers it there.
9. **Opening message option 3 is CALLSIGN (FT5D too, label only).** ADMS-8 and
   the FT2D manual agree. CHIRP calls it "Normal". The FT3D offers only
   OFF/DC/MESSAGE (ADMS-11).
10. **FT2D DG-ID is at Digital + 186/187, and the FT2D has no DIG VW.** ADMS-8
    reads and writes DG-ID RX/TX there. CHIRP, and ADMS-6 for the FT-1D, use
    + 184/185. The byte CHIRP calls VW mode is ADMS-8's DG-ID RX. The FT2D's
    manual has no DIG VW item.
11. **The FT3D has no global DG-ID, and its DIG VW is the whole byte
    Digital + 188** (0 = ON, ADMS-11). On the FT3D, DG-ID is per memory and per
    band (`BandMemory.RxDgid/TxDgid`).

FT5D profiles saved before these corrections are carried over by migration
`0022_ft5d_settings_vendor_labels.sql`, so the next write puts the same bytes
into the radio as the last one did. The old 0–15 position number is dropped,
because it was written to a different byte and means nothing at the new one.
The time-source, negative half-hour time-zone and "Normal" opening-message
values become the labels of the bytes they were writing. Digital popup and AMS
TX mode keep their labels, because those labels meant the same thing before
and after; only the encoding underneath them was wrong. Tim's own FT5D profile
held position `1` and time source `manual` (GPS on the radio), which would
otherwise have set My Position to Manual and the clock to manual.

## Settings coverage

The schemas reach 64 (FT-1D), 66 (FT2D) and 64 (FT3D) settings. These are the
FT5D's 67 fields that CHIRP's settings code exposes, filtered by
`Variant::settings_skip` and re-addressed by `Variant::settings_override`.

- **FT-1D:** no vibrate (CHIRP `_has_vibrate = False`, ADMS-6).
- **FT2D:** no DIG VW.
- **FT3D:** no LCD contrast and no global DG-ID.

The FT2D's manual lists about 97 Set-mode items in 11 groups, and the FT-1D's
about 100. The card file carries all of them, because it is the whole radio
image. The rest are not reached because CHIRP's settings code doesn't expose
them. That covers WIRES-X rooms, GM messages, backtrack points, DTMF memories,
APRS message and status texts, SmartBeaconing profiles, and the VOX, Bluetooth
and camera items. ADMS's `SetMode` / `Aprs` / `Digital` / `GM` / `WiresX`
decoders are the vendor map that could extend the schema. That is future work.

Fields that rest on CHIRP alone, with no vendor programmer covering them:

- the FT-1D's AMS TX mode, standby beep and GM ring (ADMS-6 never reads
  Digital + 178…183)
- the FT-1D's DIG VW

## Evidence

| Check | Result |
|---|---|
| CHIRP oracle (`yaesu_ft5d::oracle` + `scripts/yaesu_ft_family/chirp_oracle.py`). It sets a 12-row matrix in two banks into each model's radio-authored CHIRP image. The rows cover simplex, ±, Tone, TSQL, DCS, C4FM DN, air AM, NOAA, GMRS at 12.5 kHz, 220 receive-only, a 16-character name, 950 MHz and 29.6 MHz. It also sets every schema field to a value the base does not hold. The FT5D is the control. | **MATCH** on all four. CHIRP reads every memory and both banks back. Our settings image equals CHIRP's own `set_settings` result byte for byte, except the departures above: each is listed with its source and compared by the raw value both sides store. Record-level encode differences are the same in the FT5D control, which is our hardware-verified encoder against CHIRP. |
| ADMS-8 (FT2D) and ADMS-6 (FT-1D), headless (`adms8_adms6_oracle.ps1`): Yaesu's own checksum, `ReadSdData`, `ConvertEepromDataToDispData`, then `ConvertDispDataToEepromData` | Checksums pass and all files decode. All 12 memories read as written, including 462.5625 at step 12.5 and the FT-1D names through ADMS-6's own `mojiConvert`. Banks "Repeaters" 1–4 and "Listen" 5–8. Every setting we changed reads back in ADMS's own option lists (`adms_labels.py`). Re-encode differs from our file only in the same 6 VFO bytes it normalises in the untouched base. |
| ADMS-11 (FT3D), headless (`adms11_oracle.ps1`): its header check, checksum, `ReadSdData` (+256 above 65216), `Database.Decode/Encode` | Header and checksum pass, and all files decode. Memories, steps, DN mode and bank membership read as written. Settings read as written. Re-encoding our settings file adds nothing beyond the base's own 39 normalised bytes. Our memory file adds two kinds. Record byte 0: ADMS writes a step-derived reference frequency, but the FT5D firmware writes the band code (Tim's backup, including its 12.5 kHz 927.7875 channel), as we do. VFO bytes +10…13: radio state we never touch. |
| Rust tests | container split, checksums, cross-model refusal, FT-1D charset, bank in-use, tune step, US gaps, and each of the vendor corrections above |
| Hardware ladder | **skipped: nobody here owns one** |

The CHIRP oracle proves the port matches CHIRP. The ADMS runs are the check
that could catch CHIRP being wrong, and they did, eleven times. Neither is the
radio.

Run it:

```sh
CHIRP_SRC=… YAESU_FT_OUT=/tmp/yaesu-ft \
  cargo test --lib yaesu_ft5d::oracle -- --ignored --nocapture
CHIRP_SRC=… python3.12 -I scripts/yaesu_ft_family/chirp_oracle.py /tmp/yaesu-ft
```

The ADMS harnesses run in the Windows VM worker against ADMS-6 / ADMS-8 (DG-ID)
1.1.0.0 and ADMS-11 1.0.0.0. Those are Yaesu's own downloads, as archived from
yaesu.com, and they are not shipped or needed by the app. Set `$exe`, `$ns` and
`$files`, then run the script. `adms_labels.py` maps the stored indices through
each programmer's own option lists, from its decompiled `SetForm`.
