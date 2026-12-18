# Kenwood TM-D710G and TM-V71 — Experimental models (#168)

Two models on the TM-D710's driver (`src-tauri/src/radios/kenwood_tmd710`).
**They are Experimental**: nobody here owns either, and nothing about them has
been confirmed on a radio. The TM-D710A they are built from is hardware
verified. The app labels both and warns before every write.

| Model | `driver_key` | Answers `ID` with | Names | Settings |
|---|---|---|---|---|
| Kenwood TM-D710G (GA and GE) | `kenwood_tmd710g` | `TM-D710G` | 8 characters | 259 |
| Kenwood TM-V71 (A and E) | `kenwood_tmv71` | `TM-V71` | 6, capitals only | 93 |

Each model is a `Variant` in its own module; the code that talks is shared. A
radio whose `ID` is not exactly the chosen model's is refused by name before
anything is sent.

TX is the K type's 144–148 and 430–450 MHz. RX is 118–523.995 MHz, the
TM-D710A's measured span. Both manuals add 800–1300 MHz on band B, which the
memory command cannot select, so those channels are excluded, not sent.

## Sources

| Source | What it gave | Standing |
|---|---|---|
| The TM-D710A driver here | `ME`/`MN`/`MU`, program mode, every value list it already had | Measured, on the A |
| CHIRP `kenwood_live.py` (b63b38d1; GPLv3, Dan Smith) | Both models as subclasses of its TM-D710: one memory format | One source, not proof |
| CHIRP `tmd710.py` (Dan Smith, Rick DeWitt) | The G's clone framing and its settings map | One source |
| CHIRP `tests/images/Kenwood_TM-D710G_CloneMode.img` | The G anchor | Radio-authored |
| LA3QMA's command and memory notes | The same commands on a V71, D710 and D710G; the V71's memory map; PF key codes | Independent |
| larsks' `tm-v71-tools` | A second V71 memory map and a raw dump of a V71 | Independent, radio-authored |
| Hamlib `tmd710.c`; AG7GN's `kenwood` | One 16-field `ME` and 42-field `MU` for all of them; AG7GN's runs a real G and V71 | Independent |
| Kenwood's TM-V71 and TM-D710GA/GE manuals | Menu numbers, options, defaults, ranges | Published |
| Kenwood's MCP-2A 3.22 (TM-V71) and MCP-6A 1.03 (TM-D710G) | Which byte each on-screen setting comes from, and its option list | Kenwood's own software, not a radio |

## Protocol

- **Socket.** The PC port on the main unit. (The TM-D710A uses the COM port on
  its panel.)
- **Speed.** 9600 from the factory, and the operator can change it (V71 menu
  519, G menu 920). The driver tries 57600, 9600, 19200 and 38400 with `ID`.
- **Memories.** `ME`/`MN`, one at a time, each read back. Not atomic; a
  transcript of every memory is saved first.
- **Settings.** 41 of the 42 `MU` values, then program mode (`0M PROGRAM`) for
  the rest. Only bytes that change are written, and they are read back. The
  image's header is never written.
- **Program mode, V71:** as the TM-D710A — 16-bit addresses, host
  acknowledges each read.
- **Program mode, G (from CHIRP):** 24-bit addresses, no acknowledgement after a
  read, and always 57600. The driver goes back to the live speed on leaving and
  finds the radio again before it writes a menu line.

A cross tone cannot be sent over `ME`. `Tone->…` keeps the transmit tone and
drops the receive one. `DTCS->…` is skipped with a reason. (The TM-D710A
used to send such a channel with a CTCSS tone; it now skips it too.)

## Settings coverage

**TM-V71: 53 of the manual's 62 menus, 93 settings.** Not exposed: 100–102 and
400 (they belong to the VFO's current band), 200 and 202 (per memory), 519
(would cut off the cable), 998 and 999 (password, reset).

**TM-D710G: 104 of the manual's 116 menus, 259 settings.** Not exposed: 100–102
and 400, 200 and 202, 920, 998 and 999 for the same reasons; 925 and 926 (the
clock); and 703 (starts Sky Command operation). Kenwood's program also shows
a few things with no menu number, such as RF power, the panel lock, the SQC
logic and the decay and proportional speeds; those are left to the radio.

### How the G's APRS and GPS addresses were settled

The G's block is at 0x10100, 0x700 bytes: the A's with bytes inserted. Kenwood's
saved `.mc6` file is the radio image behind a 0x100-byte header, so MCP-6A can
open an image and show it. 1,621 of its bytes were each given a number,
and 22 files spelled those numbers out one bit at a time; the pattern each
control showed across the files is the address it reads. Text boxes were found
with a string in which no three characters repeat, lists and bit masks by
loading each value.

- **Packet path hops** (+175, +17D, +184) count what follows WIDE1-1: 0 is one
  hop, and 7 means none.
- **Time zone** (+600) is quarter hours from UTC −14:00, as MCP-6A saves it. When
  it *reads* a negative whole hour back, it shows it one hour off; that is a
  display fault in MCP-6A.
- **Front-panel `1750 Hz`** is 16 (hex), as LA3QMA has it. CHIRP's 0C shows as a
  blank.
- **Target points** keep both hemispheres as bits of one shared byte whose other
  bits are unknown; they are preserved.
- MCP-6A writes the time zone into all six PM copies. This driver writes the live
  one only, as it does for every setting.

`MU` p25 is still unnamed: no source or program shows it.

## What was checked

- **Against CHIRP** (`scripts/kenwood_tmd710_family/chirp_oracle.py`): 17
  memories per model, every `ME` and `MN` command identical, and CHIRP reads
  ours back as the same memory. On the G image, the 41 image settings CHIRP
  also has decode the same; with all of them changed, the two images differ only in padding
  (CHIRP pads the repeater ID and power-on message with spaces; the radio uses
  FF). The other 177 have no CHIRP setting to compare with.
- **Against Kenwood's software** (`vendor_compare.py`): our encoder
  wrote 32 TM-D710G files that between them use every option of every list,
  and MCP-6A showed the same value for all 166 controls it reads. Settings in
  tables were compared by eye on two files. The first showed My Position counts
  ten-thousandths of a minute on the G, not the A's thousandths; with that
  fixed, the second matched. For the TM-V71, 23 files in MCP-2A: all 53 controls
  matched, and the DTMF and EchoLink tables matched on one file by eye. MCP-2A
  also warns that the V71 shows no small letters and at most six characters.
- **Against a simulated radio** (`family_tests.rs`): all four speeds, both
  framings, a codeplug with a leftover memory cleared, a settings write in
  which no other byte moves, and refusal of the wrong sibling, and settings
  written straight back unchanged whatever the radio held. The simulated G sends
  the stray byte CHIRP discards after `0M PROGRAM`.
- Departure from CHIRP: it sends eight characters of a V71 name; the manual
  allows six, so six are sent.

**Not checked:** anything on a radio; the G's speed change into and out of
program mode; memories in Kenwood's software, since its files do not carry
the live `ME` commands this driver sends. A cleared text field is left as the radio
has it, so a DTMF or EchoLink memory can be changed but not emptied.

## Regenerating

```bash
python3 scripts/kenwood_tmd710_family/gen_settings.py --write
```
