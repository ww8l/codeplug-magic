# How each radio was checked

What the app's support for each radio was tested against, and the notes that hold
the detail: protocol, memory map, settings, and what is still unproven.

**Experimental** radios were ported from the open-source CHIRP project and compared
byte for byte with CHIRP's own output. Nobody on this project owns one, so none has
been confirmed on a real radio. Most were also checked with the maker's own
programming software, or a third party's. Where that software and CHIRP disagree,
each radio's notes say which one the app follows and why.

If you own one, [an issue](https://github.com/ww8l/codeplug-magic/issues) saying what
works and what doesn't is what moves it to ✓. Save a backup from the radio before
writing to it.

## Experimental

| Radios | Also checked with | Notes |
|---|---|---|
| Baofeng UV-5R family, Radioddity UV-82X3 and UV-5G, Retevis RT6 | Baofeng's programmers opened the app's images for the UV-82, UV-82HP, BF-F8HP, GT-3WP and UV-9R | [baofeng-uv5r-family.md](baofeng-uv5r-family.md) |
| Baofeng UV-17Pro family, MaxTalker P15 and MT-5RM | Baofeng's programmers decoded and re-encoded the app's channels, and their settings maps were compared with the app's | [baofeng-uv17pro-family.md](baofeng-uv17pro-family.md) |
| Baofeng UV-6R | Baofeng's programmer read the app's channels and settings back as written, apart from differences listed in the notes | [baofeng-uv6r.md](baofeng-uv6r.md) |
| BTECH UV-5X3, MTC UV-5R-3 | BTECH's manual only; no maker's programmer exists for the UV-5X3 | [btech-uv5x3.md](btech-uv5x3.md) |
| BTECH UV-25X2, UV-25X4 and UV-50X2, QYT KT7900D, KT8900D and KT8900, WACCOM MINI-8900 | The makers' programmers measured the settings, and all but the MINI-8900's wrote the app's codeplug to a simulated radio | [btech-uv25x2-family.md](btech-uv25x2-family.md) |
| TIDRADIO TD-H8 family, Radtel RT-730 | TIDRADIO's and Radtel's programmers | [tidradio-tdh8-family.md](tidradio-tdh8-family.md) |
| Radtel RT-900 family, Radioddity GS-10B, Bajeton BJ7800 | Radtel's RT-900, RT-910 and RT-920 programmers, and Radtel's published firmware source. The BJ7800 rests on CHIRP alone | [radtel-rt900-family.md](radtel-rt900-family.md) |
| Radtel RT-470 family, Hiroyasu HI-8811, Anysecu UV-A37, Abbree AR-730, Talkpod A36plus | The makers' programmers read the app's codeplugs from a simulated radio with every memory correct; the makers' firmware ran in an emulator (not the UV-A37 or AR-730); files from owners' radios | [radtel-rt470-family.md](radtel-rt470-family.md) |
| Icom IC-2730A and IC-2730E | Icom's CS-2730 read the app's images back as written | [icom-ic2730.md](icom-ic2730.md) |
| Kenwood TM-D710G and TM-V71 | Kenwood's MCP-6A and MCP-2A | [kenwood-tmd710g-tmv71.md](kenwood-tmd710g-tmv71.md) |
| Yaesu FT-1D, FT2D and FT3D | Yaesu's ADMS-6, ADMS-8 and ADMS-11 | [yaesu-ft3d-family.md](yaesu-ft3d-family.md) |
| Yaesu FT-60 | KC8UNJ's FT-60 Commander read and wrote the app's images | [yaesu-ft60.md](yaesu-ft60.md) |
| Yaesu FT-70D | Yaesu's ADMS-10 read the app's memories, banks and settings back as written | [yaesu-ft70d.md](yaesu-ft70d.md) |
| Yaesu FT-7800, FT-7900, FT-8800 and FT-8900 | G4HFQ's FTB7800, FTB7900, FTB8800 and FTB8900 measured the settings and showed the app's memories as written | [yaesu-ft7800-family.md](yaesu-ft7800-family.md) |
| Yaesu FT-817, FT-817ND and FT-818ND | G4HFQ's FTBasicMMO read and wrote the app's images. It doesn't edit settings, so those rest on CHIRP and Yaesu's manuals | [yaesu-ft817-family.md](yaesu-ft817-family.md) |

The Kenwood TH-D75 running OpenD74 is Experimental too, but wasn't ported from CHIRP and
has no notes here yet. Its open hardware checks are in
[issue 206](https://github.com/ww8l/codeplug-magic/issues/206).

## Hardware verified

These were programmed on a real radio and read back. Only some have notes here.

| Radios | Notes |
|---|---|
| TIDRADIO TD-H3 Plus | [tidradio-tdh3plus.md](tidradio-tdh3plus.md) |
| Quansheng UV-K5, stock firmware | [quansheng-uvk5-findings.md](quansheng-uvk5-findings.md), [quansheng-uvk5-settings.md](quansheng-uvk5-settings.md) |
| Quansheng UV-K5, egzumer firmware | [quansheng-uvk5-egzumer.md](quansheng-uvk5-egzumer.md) |
