# UV-K5 findings (#44)

## Captures (`captures/`)

| File | Firmware | State |
|---|---|---|
| `egzumer-0.22-chirp-20261129.img` | EGZUMER v0.22 | CHIRP download before reflash; 0x2000 + CHIRP metadata trailer. **The calibration backup.** |
| `uvk5-2.01.32-a-after-reset-20261129-194332.bin` | 2.01.32 | Our reader, right after flash + RESET → ALL. Capture A. |

## Hardware-proven (2026-11-29, Tim's K5, Mac cable `/dev/cu.usbserial-RT2K9QPK`)

- Hello → 0x0515, firmware `2.01.32`, no custom AES key, not in lock screen.
- **Full read path**: 64 × 0x80 reads at 0x0000..0x1F80, every reply 0x051C echoing
  the address and size; 8192 bytes in ~5 s. (`hw_probe::backup`, through `protocol.rs`.)
- **Flash + RESET ALL left 0x1BD0..0x1FFF byte-identical** to the egzumer image —
  calibration (0x1E00..) and egzumer's BUILD_OPTIONS bytes @0x1FF0 (`89 13`) survived.
  ⚠ So 0x1FF0 still holds egzumer flags under stock; harmless to stock, but don't read
  it as a stock field.
- RESET ALL changed channels, VFO slots, attrs, 53 settings bytes in 0xE70.., and names.
  After reset: **5 channels** have a non-0xFF attribute byte, no names.
  Channel 1 = `644add00 40420f00 …` → 145.025 MHz (×10 Hz), offset 0x0F4240 = 10 MHz?? —
  ⚠ decode properly against CHIRP before believing that; this line is a first glance.

## Next

Capture B: exactly one change (MENU 1 SQL to a distinctive value) → diff against A.
Capture C: no change → noise floor.

## ⚠ After RESET ALL the settings block is 0xFF

0xE70..0xE7F (and see the dump in the session) read all `FF` in capture A — squelch
@0xE71 and beep @0xE90 included. The radio still runs, so stock treats out-of-range
stored values as "use the default" (DualTachyon `BOARD_EEPROM_Init` does exactly this).
Consequence for capture B: the firmware saves settings in 8-byte EEPROM pages from RAM,
so changing ONE menu may materialise a whole page of defaults at once. Several bytes
changing in B does not mean several settings changed — attribute by the distinctive
`old -> new` value only.

## ⚠ Privacy: captures carry Tim's power-on message

0xEB0/0xEC0 (logo lines) hold his call and phone number, and they survived RESET ALL
(as did the DTMF codes at 0xEE0..0xF17 and the 0xF40 lock bytes). Never commit a
capture as a test fixture; build fixtures synthetically.

## Capture B — MENU 1 SQL set to 7 (`uvk5-2.01.32-b-sql7-20261129-194512.bin`)

9 runs differ from A, exactly as predicted: one save materialised **every settings
page** from RAM defaults. Only one byte carries the distinctive value:

- **SQL @0x0E71 = 0x07 — MEASURED** (CHIRP `squelch` @0xE71 agrees).

Everything else is a **factory-default vector** (firmware RAM defaults written out),
NOT a measurement of what each byte means. Read against CHIRP's stock names, for the
manual's default table to confirm or refute later:

| Addr | Bytes written | CHIRP name(s) in order |
|---|---|---|
| 0xE70 | 00 07 02 01 00 00 05 02 | call_channel, squelch, max_talk_time, noaa_autoscan, key_lock, vox_switch, vox_level, mic_gain |
| 0xE78 | (FF, unchanged) | unknown3 |
| 0xE79 | 00 00 04 01 05 01 01 | channel_display_mode, crossband, battery_save, dual_watch, backlight_auto_mode, tail_note_elimination, vfo_open |
| 0xE90 | 01 03 08 01 06 01 00 02 | beep_control, key1 short, key1 long, key2 short, key2 long, scan_resume_mode, auto_keypad_lock, power_on_dispmode |
| 0xEA0 | 01 FF FF | keypad_tone(voice), language(?), — |
| 0xEA8 | 01 00 00 00 | alarm_mode, roger, repeater_tail_elim, (egzumer TX_VFO) |
| 0xED0 | 01 2A 23 00 05 1E 0A 0A 0A 0A 00 | DTMF: side_tone, sep '*', group '#', decode_resp, auto_reset, preload, 1st/hash/code persist, interval, remote kill |
| 0xF18 | 00 00 · 0xF1C 00 | scanlist_default, sl1 priority; sl2 priority |
| 0xF47 | FB → FF | stock rewrote egzumer's flag byte (not a stock field) |

⚠ 0xEA1/0xEA2 went `82 4C` → `FF FF`: those were egzumer's s0/s9 levels; stock
writes FF there, so CHIRP's stock "language @0xEA1" is not populated by this firmware.
⚠ Stock reads 0xFF in these bytes as "use default" — so a blank field in our encoder
must stay 0xFF (leave alone), never become a value.

## Capture C — nothing changed (`uvk5-2.01.32-c-nochange-20261129-194611.bin`)

**0 bytes differ from B.** Noise floor is zero: every later diff is a real change.

## CHIRP stock driver as oracle (`chirp_decode.py`, needs python3.12 — CHIRP fails on the system 3.9)

Decodes capture C cleanly: 5 factory channels (145.025, 145.525, 434.775, 435.025,
436.975; FM, High, no tone, no names) and the settings default vector. Its readings of
the vector are CHIRP's claims; front-panel spot check (ascending menu order) pending:

| Menu | CHIRP says | Raw |
|---|---|---|
| 14 SAVE | 1:4 | 0xE7B = 04 |
| 16 ABR | 5s | 0xE7D = 05 |
| 17 TDR | Band A | 0xE7C = 01 |
| 20 TOT | 2 (raw — minutes? index?) | 0xE72 = 02 |

**Front panel, Tim 2026-11-29: all four CORRECT; TOT shows `2min` → the byte is minutes
(anchored at one non-endpoint value).** Step 2 gate met: CHIRP's stock map fits this radio
for channels, squelch (measured), and the four spot-checked defaults.

## Channel record facts for the encoder (step 3), from capture C + the egzumer image

- **Factory (radio-authored) records**, e.g. ch1: `64 4a dd 00 | 40 42 0f 00 | 00 00 00 00 08 00 05 00`
  - freq LE32 ×10 Hz; **offset field holds 10.000 MHz with shift=0** — the radio
    stores an offset independently of the direction. CHIRP's `set_memory` writes
    offset 0 for simplex, so a CHIRP re-encode of a factory memory is NOT byte-identical
    (offset residue). Expected, explained; our encoder follows CHIRP (0 for simplex).
  - 0x0C = 08 → txpower bits3-2 = 0b10 = High. 0x0E = 05 → step index 5 = 25 kHz.
  - Names: all 16 bytes `FF` for an unnamed factory memory.
- **Factory attrs**: `c2 c2 c5 c5 c5` → bits7/6 = scan list 1 AND 2, compander 0,
  is_free 0, band 2 (137-174) / 5 (400-470). Empty slots: attr `FF`, record `FF`×16.
- **CHIRP-written names** (egzumer image): name padded with spaces to 10, then 6× `00`.
  A STOCK-radio-authored name has not been seen yet — get one in the ladder (enter a
  name on the front panel) before trusting either padding as what stock writes.
- egzumer image attrs `05`/`02`: no scan-list bits (CHIRP default "None").
- CHIRP's "TX off" is a trick: shift = minus with offset == freq (TX at 0 MHz).
  Unproven on this radio — a receive-only memory must be checked at the ladder.
- ⚠ 0xF40 lock bytes = `00 01 00 01 01 01 01`: TX unlocked on 200/350/500 bands and
  350 enabled (left over from before; RESET didn't touch them). The band probe must
  NOT key up; and the encoder never writes 0xF40.

## Hardware ladder

### Ladder 1 — identity write (2026-11-29 20:11) ✅
Read (= capture C byte for byte), full write of all 58 blocks 0x0000-0x1C80 (every
0x051D acknowledged with 0x051E echoing the address), in-session read-back of
0x0000-0x1CFF **matched**, 0x05DD reset sent. 25 s. Front panel (Tim): ch1 still
145.025, SQL still 7. Reboot itself not observed (Tim wasn't watching) — watch at L2.

### Ladder 2 — one name (2026-11-29 20:15) ✅ — no checksum
Memory 1 renamed `LADDER2` (CHIRP padding: spaces to 10, then 00×6). One block written
(0x0F00), read-back matched, reset sent; **Tim watched the radio reboot**, and with
MDF (menu 23) set to NAME memory 1 shows LADDER2. So: no EEPROM digest, CHIRP's name
padding is accepted by stock, and the reset (0x05DD) reboots the radio.
⚠ Tim changed MDF FREQ → NAME on the front panel after this write (0xE79 should now be 2).
Stock shows `CH-001` under MDF=CHAN *and* under MDF=NAME with an empty name (DualTachyon
ui/main.c) — ask which before reading a `CH-xxx` as a failure.

### Ladder 3 — full codeplug via `program_codeplug` (2026-11-29 20:23)
Dev codeplug 2 → 52 memories (10 YSF/D-STAR excluded, 3 × 220 MHz RX-only). 17 changed
blocks written (0x0000-0x0300 records, 0x0D00/0x0D80 attrs, 0x0F00-0x1280 names);
**verified Some(true)**; backup `uvk5-prewrite-ladder3-20261129-202336.img`.
✅ Front panel (Tim): mem 2 W0UPS 115 145.115 −0.6, 11 BUK700 462.700, 38 GMRS 8 467.5625,
52 GMRS 22 last, no 53. Names display under MDF=NAME.

**The backup measured two front-panel changes since capture C:**
- **0x0E79 0 → 2 = MDF FREQ → NAME — MEASURED** (CHIRP `channel_display_mode`, list
  Frequency/Channel No/Channel Name). Both values seen are endpoints; CHAN (1) unseen.
- 0x0E80..0x0E87 FF → `01 01 CD CD 00 CD CF CF` — the radio's own screen/MR/VFO channel
  journal (egzumer's names: ScreenChannel_A, MrChannel_A, FreqChannel_A, …), written when
  Tim switched to memory mode. Radio-owned state: never in a profile, never compared.

### Ladder 4 — band probe, run 1 (2026-11-29) ❌ → FOUND A CHIRP MAP BUG
11 probe memories written, read-back verified. **Memory 4 (136.000) shows 118.025.**
Cause: the attribute BAND byte. CHIRP `BANDS` puts 108–136.9999 in band 1 and starts
band 2 at 137.0; the firmware (DualTachyon `frequencies.c`, stock reimplementation)
has band 1 = 108–135.9999, band 2 = 136.0–173.9999. 136.000 went out with band 1; on load
`RADIO_ConfigureChannel` range-checks against the band byte's limits and substitutes.
(The 118.025 value itself is unexplained — DualTachyon would clamp to 135.9999 — but the
mechanism is the band byte either way.) Fix: `memory.rs` uses the firmware table.
**Prediction for run 2: memory 4 shows 136.000.** CHIRP's stock driver has this bug too
(any 136.000–136.9999 memory) — worth an upstream report.

### Ladder 4 — run 2 with the firmware band table (2026-11-29 21:08) ✅ prediction held
Only memory 4's attr changed (0xC1 → 0xC2). **Memory 4 now shows 136.000** — the
prediction, so the band byte was the cause. Front panel OK so far: 1 50.000, 2 75.995,
3 108.000 AM, 4 136.000, 5 173.995, 6 223.500, 7 350.000, 8 400.000, 9 469.995.
MDF 0xE79 back to 0 under FREQ — measured at two values (0 FREQ, 2 NAME).
Also 10 599.995 and 11 146.520 correct → **all 11 probe memories load as written.**

**PTT (Tim, 2026-11-29):** memory 6 (223.500, written RX-only = CHIRP's shift-minus /
offset==freq / TX 0 Hz form) **refused**; memory 11 (146.520 control) **transmitted**.
So the receive-only encoding is HW-proven, with a control that proves the refusal means
something. TX edges 136/174/400/470 NOT keyed (non-ham) — `tx_bands` stays the spec.

**Ladder 1-4 complete for channels.** Ladder 5 (settings spot check) waits for steps 5-6.

### Ladder 5 — settings ✅ (2026-11-29 21:56) — see MEASURED.md
24/24 written settings read back correctly on the radio. **Ladder 1-5 complete.**

### Restoring Tim's egzumer memories onto stock (2026-11-29 ~22:10) ✅
A raw restore of the CHIRP egzumer `.img` is unsafe on stock (settings packed differently;
the app's Restore refuses CHIRP files by design). Instead: decoded with CHIRP's egzumer
driver (`egz_list.py` → `egz_mems.json`, 29 memories), re-encoded with CHIRP's STOCK
driver (`egz_to_stock.py` → `egz_as_stock.bin`, band bytes checked against the firmware
table), and written memories-only (`hw_probe::write_memories`): blocks 0000 0D00 0D80
0E00 0F00-1100, read-back matched. Front panel: mem 1 W0UPS 447.275, 24 FNL TOWE 118.4 AM,
34 GMRS K0F last, 26 skipped. Settings stayed as restored (stock defaults, SQL 7, NAME).

**Finding: RESET ALL wipes names and attribute bytes but leaves the 16-byte records.**
Memories 6-200 still held their egzumer records; emptiness comes from the attr byte
(FF / is_free), not the record. Our `is_empty` checks the attr bit — correct; a decoder
that looked only at the frequency (CHIRP's first check) would see ghosts.
