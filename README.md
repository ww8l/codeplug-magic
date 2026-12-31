# WW8L Codeplug Magic

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](LICENSE)

A cross-platform desktop app for building and managing amateur-radio **codeplugs** — the
channel, zone, scan-list, and contact programming that goes into a handheld or mobile radio.

Instead of juggling a separate vendor programming tool (CPS) per radio, you maintain **one
master database** of repeaters and channels, then generate or directly program a codeplug for
whichever radio you own. Channels can be imported from RepeaterBook, geocoded from a city name,
organized into zones and scan lists, and pushed straight to the radio over USB, a programming
cable, or its microSD card — or exported as CSV for tools that expect it.

**User guide:** [Codeplug Magic User Guide](docs/manual/Codeplug-Magic-Guide.pdf) (PDF) covers
setting up your radios, building codeplugs, and programming each radio from the one database,
including programming several different radios from the same codeplug.

> **Status:** working prototype, actively developed. Programming paths for the radios marked ✓
> below have been verified on real hardware, but this is early software — always keep a backup of your
> radio's existing codeplug before writing to it.

## Supported radios

| Radio | Verified | Modes | Bands | Programming | Notes |
|-------|----------|-------|-------|-------------|-------|
| **Baofeng UV-5R** | ✓ | Analog FM | VHF / UHF | Direct USB — read, write, settings | 128 channels, flat memory. Band limits and the VFO step list follow the radio's firmware, as in CHIRP: on firmware before BFB291 the band limits are read from and written to the older block the radio actually uses (reading it is checked against real backups; a changed limit taking effect has not yet been checked on the radio) |
| **Baofeng UV-82** | Experimental (CHIRP-based) | Analog FM | 130–176 / 400–521 MHz | Programming cable — read, write, settings | 128 channels; 77 settings — the UV-5R's plus roger beep on receive, VFO/MR switching and single PTT. On the UV-5R's driver, identified by the UV-82 magic. Channels and settings also checked in Baofeng's own UV-82C programmer |
| **Baofeng UV-82HP** | Experimental (CHIRP-based) | Analog FM | 136–175 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Mid / Low power; 77 settings — the UV-5R's plus VFO/MR switching, single PTT and the tone-burst frequency. Also the Tenway UV-82 Pro. Answers the same magic as the UV-82, so pick the model that matches the radio. Channels and settings also checked in Baofeng's own UV-82HP programmer |
| **Radioddity UV-82X3** | Experimental (CHIRP-based) | Analog FM | 130–176 / 200–260 / 400–521 MHz | Programming cable — read, write, settings | 128 channels; the UV-82's 77 settings. Answers the same magic as the UV-82, so pick the model that matches the radio |
| **Baofeng BF-F8HP** | Experimental (CHIRP-based) | Analog FM | 130–180 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Mid / Low power; 74 settings. Answers the same magic as the UV-5R, so the app cannot tell them apart: choose BF-F8HP for an 8 W radio, or its power levels are written as the UV-5R's. Channels also checked in Baofeng's own BF-F8HP programmer |
| **Baofeng UV-6** | Experimental (CHIRP-based) | Analog FM | 130–176 / 400–520 MHz | Programming cable — read, write, settings | 128 channels; 19 settings — the ones CHIRP offers for it. No aux block, so no power-on message or band limits, and no VFO or DTMF settings. Also the UV-7 |
| **Baofeng GT-5R** | Experimental (CHIRP-based) | Analog FM | 144–148 / 420–450 MHz TX, 130–176 / 400–520 MHz RX | Programming cable — read, write, settings | 128 channels; the UV-5R's 74 settings. Answers the same magic as the UV-5R. Channels outside the transmit bands are programmed receive-only |
| **Radioddity UV-5G** | Experimental (CHIRP-based) | Analog FM | 130–176 / 400–520 MHz | Programming cable — read, write, settings | 128 channels; the UV-5R's 74 settings. Sold for GMRS; whether it refuses to transmit outside GMRS is not known here. Its firmware uses a different DTMF code map, which the app follows |
| **Baofeng BF-A58** | Experimental (CHIRP-based) | Analog FM | 130–180 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Low power; 72 settings, reaching 32 of the 39 settings menus in its manual (four more, the tone menus, on channels only). On the UV-5R's driver with CHIRP's WP970I map (`baofeng_wp970i.py`). Also sold as the Rugged RH5X and UV-9R Pro. Answers the same magic as the UV-82WP, GT-3WP, RT6, BF-A58S and UV-9R, so pick the model that matches the radio |
| **Baofeng UV-82WP** | Experimental (CHIRP-based) | Analog FM | 130–180 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Low power, 6-character names; the BF-A58's 72 settings |
| **Baofeng GT-3WP** | Experimental (CHIRP-based) | Analog FM | 130–180 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Low power; the BF-A58's 72 settings, 32 of the manual's 39 settings menus |
| **Retevis RT6** | Experimental (CHIRP-based) | Analog FM | 130–180 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Low power, 6-character names; the BF-A58's 72 settings, 32 of the manual's 39 settings menus |
| **Baofeng BF-A58S** | Experimental (CHIRP-based) | Analog FM | 130–180 / 200–260 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Low power; 74 settings — the BF-A58's plus the 220 band limits. Also sold as the UV-82III |
| **Baofeng UV-S9X3** | Experimental (CHIRP-based) | Analog FM | 130–180 / 200–260 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Low power; the BF-A58S's 74 settings. Answers the same magic as the UV-5R and 5RX, so pick the model that matches the radio |
| **Baofeng 5RX** | Experimental (CHIRP-based) | Analog FM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 128 channels, High / Low power; the BF-A58S's 74 settings, 31 of the manual's 37 settings menus. Channels in the air band and 350–390 MHz are programmed receive-only |
| **Baofeng UV-9R** | Experimental (CHIRP-based) | Analog FM | 130–180 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Low power; the BF-A58's 72 settings, 32 of the manual's 39 settings menus |
| **Baofeng UV-9G** | Experimental (CHIRP-based) | Analog FM | 130–180 / 400–521 MHz | Programming cable — read, write, settings | 128 channels, High / Low power; the BF-A58's 72 settings, 32 of the manual's 39 settings menus. Sold for GMRS; CHIRP programs it full-band, and whether it refuses to transmit outside GMRS is not known here |
| **Baofeng UV-17Pro** | Experimental (CHIRP-based) | Analog FM/NFM | 136–174 / 200–260 / 400–520 MHz | Programming cable — read, write, settings | 1000 channels with 12-character names, High / Low power (a Medium channel is programmed Low, on every High / Low model in this family); 89 settings, including both VFOs, the side keys and the DTMF and PTT-ID codes. A different memory map over the BT-9000's clone protocol, ported from CHIRP's `baofeng_uv17Pro.py`. Answers the same ident as the other UV-17Pro-family radios below, so pick the model that matches the radio |
| **Baofeng UV-21Pro V2** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 220–260 / 400–480 MHz TX, 108–174 / 220–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Low power; the UV-17Pro's 89 settings. Air-band channels (108–136 MHz) are programmed AM and receive-only, as are 350–390 MHz and UHF above 480 MHz |
| **Baofeng UV-25** | Experimental (CHIRP-based) | Analog FM/NFM | 136–174 / 200–260 / 400–520 MHz | Programming cable — read, write, settings | 1000 channels, High / Medium / Low power — three levels, as Baofeng's own programmer and the manual give it, where CHIRP has two; the UV-17Pro's 89 settings |
| **Baofeng UV-17R Plus** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Low power; the UV-17Pro's 89 settings. Air-band channels are programmed AM and receive-only |
| **Baofeng 5RM** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Medium / Low power; 79 settings — the UV-17Pro's with 15 PTT-ID codes instead of 20. Air-band channels are programmed AM and receive-only |
| **MaxTalker P15** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Medium / Low power; the 5RM's 79 settings |
| **MaxTalker MT-5RM** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Medium / Low power; the 5RM's 79 settings |
| **Baofeng K5-Plus** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Medium / Low power; the 5RM's 79 settings |
| **Baofeng UV-5RH** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Medium / Low power; the 5RM's 79 settings |
| **Baofeng UV-5RM Plus** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Medium / Low power; 81 settings — the 5RM's plus the pilot tone and the PTT-ID send delay. Uses a keystream of its own, which the app selects |
| **Baofeng UV-17Pro GPS** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Low power; 104 settings — the UV-17Pro's plus GPS on/off, mode and time zone, the VOX switch, pilot tone, PTT-ID send delay and the ten zone names (zones themselves are not programmed yet). The side-key action is left to the radio: CHIRP and Baofeng's own programmer store it differently. Answers the colour-screen ident shared with the UV-21Pro GPS, UV-28Plus and UV-32, so pick the model that matches the radio |
| **Baofeng UV-21Pro GPS** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 220–260 / 400–480 MHz TX, 108–174 / 220–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Low power; the UV-17Pro GPS's 104 settings |
| **Baofeng UV-28Plus** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 220–260 / 400–480 MHz TX, 108–174 / 220–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Medium / Low power; 105 settings — the UV-17Pro GPS's plus Bluetooth |
| **Baofeng UV-32** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 1000 channels, High / Medium / Low power; the UV-17Pro GPS's 104 settings |
| **TIDRADIO TD-H3** | ✓ | Analog FM/NFM/AM | VHF / UHF / 1.25 m | Direct USB — read, write, settings | 199 channels, tri-band |
| **TIDRADIO TD-H3 Plus** | ✓ | Analog FM/NFM/AM | 136–174 / 200–600 MHz TX, 18–174 / 200–600 MHz RX | Direct USB — read, write, settings | Its own model, not a TD-H3: AM is set per channel, and it has Bluetooth, display, color and scan-hang settings the TD-H3 lacks. 199 channels, Low / High power; 66 settings. Verified on firmware 1.0.53. SMS, Morse, talkaround and PTT delay are kept in backups but not written |
| **TIDRADIO TD-H8** | Experimental (CHIRP-based) | Analog FM/NFM | 136–175 / 400–521 MHz | Programming cable — read, write, settings | 1st / 2nd generation, unrestricted. 199 channels with 8-character names, Low / Mid / High power; 57 settings, including the VFO power and bandwidth, the four programmable key presses and the DTMF group and PTT-ID codes. The FM radio's work-mode and receive labels follow TIDRADIO's and Radtel's programmers, which both contradict CHIRP's; that is not measured on this model. The TD-H3's clone protocol with the TD-H8's own magic and memory map, ported from CHIRP's `tdh8.py` |
| **TIDRADIO TD-H8 HAM** | Experimental (CHIRP-based) | Analog FM/NFM | 144–149 / 420–451 MHz TX, 136–174 / 400–521 MHz RX | Programming cable — read, write, settings | The HAM-locked 1st / 2nd generation (it identifies differently, and the app refuses the other model's radio). The TD-H8's 57 settings plus time-out timer and language, 59 in all, checked against TIDRADIO's own programmer for this model, which also corrected CHIRP's FM-radio work mode and receive labels and its power-on display label, and added a 50 kHz VFO A step. Channels outside the TX bands are programmed receive-only |
| **TIDRADIO TD-H8 3rd Gen** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–600 MHz TX, 18–600 MHz RX | Programming cable — read, write, settings | The third generation, on the TD-H3's memory layout. 199 channels, Low / Mid / High (2 / 6 / 10 W); the TD-H8's 57 settings, as CHIRP offers them for this model, with the TD-H8's FM-radio labels (not measured on this model). Air-band channels are programmed AM and receive-only |
| **TIDRADIO TD-H8 3rd Gen HAM** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 144–149 / 420–451 MHz TX, 18–136 / 144–420 / 420–600 MHz RX | Programming cable — read, write, settings | The HAM-locked third generation; as the 3rd Gen otherwise. CHIRP gives this model no receive coverage at 136–144 MHz, so channels there are left out |
| **Radtel RT-730** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–630 MHz TX, 10–630 MHz RX | Programming cable — read, write, settings | 199 channels, Low / Mid / High power; 30 settings, including four power-on message lines and the PF-key presses. Checked against Radtel's own programmer, which corrected three of CHIRP's FM-radio labels and added Priority TX. The TD-H8's protocol with a memory layout of its own. Bands as CHIRP gives them; retailers also sell a build that transmits only on 144–148 / 420–450 MHz, which the radio itself enforces |
| **Radtel RT-900** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 137–1000 MHz TX, 18–1000 MHz RX | Programming cable — read, write, settings | The model without Bluetooth, on 999-channel firmware (V1.14P). 999 channels with 12-character names, High / Middle / Low power; 78 settings, including both VFOs, the side keys and the DTMF and PTT-ID codes. Checked against Radtel's own programmer and firmware source, which corrected the time-out timer and the DTMF letters. The bands are what CHIRP and Radtel's programmers accept; Radtel lists only 136–174, 200–260 and 350–470 MHz for transmit, so check a channel outside those on the radio. Broadcast FM (65–108 MHz), the air band and any AM channel are programmed receive-only. AM can be set per channel, which older firmware ignores. Older firmware also holds only 256 or 512 channels; the app warns past 256 |
| **Radtel RT-900 BT** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 137–1000 MHz TX, 18–1000 MHz RX | Programming cable — read, write, settings | Firmware V1.20 (999 channels). High / Middle / Low power; 81 settings — the RT-900's plus Bluetooth, single display and AM on each VFO. Noise reduction is left as the radio has it: CHIRP and Radtel put it at different addresses |
| **Radtel RT-910** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 137–1000 MHz TX, 18–1000 MHz RX | Programming cable — read, write, settings | 960 channels in 15 fixed zones of 64, one channel list per zone, with the zone names (shown by newer firmware); 82 settings, including mic gain. Radtel's RT-910 programmer has one AM switch for the whole radio and none per channel, so check an AM channel on the radio |
| **Radtel RT-910 BT** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 137–1000 MHz TX, 18–1000 MHz RX | Programming cable — read, write, settings | The RT-910 with Bluetooth and noise reduction; 83 settings |
| **Radtel RT-920** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 137–1000 MHz TX, 18–1000 MHz RX | Programming cable — read, write, settings | 990 channels in 10 fixed zones of 99, one channel list per zone, with the zone names; the radio has to be in Zone Mode to show them. 88 settings, including the AM / SSB receiver's mode, gain and step. The broadcast and short-wave station memories are kept in backups but not edited |
| **Radioddity GS-10B** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 137–1000 MHz TX, 18–1000 MHz RX | Programming cable — read, write, settings | An RT-900 BT with 256 channels; 78 settings, checked against the 51-item menu in its manual. Not the GS-10B Pro, which is another radio |
| **Bajeton BJ7800** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 137–1000 MHz TX, 18–1000 MHz RX | Programming cable — read, write, settings | 960 channels in 15 fixed zones of 64, one channel list per zone, with the zone names; 83 settings, including the AM / SSB receiver's. Its own programmer could not be downloaded, so this one rests on CHIRP and on the RT-920 |
| **Radtel RT-470** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 16–65 / 136–560 / 740–1000 MHz TX, 16–560 / 740–1000 MHz RX | Programming cable — read, write, settings | 256 channels with 12-character names, High / Middle / Low power; 172 settings, covering every settings menu in an owner's V2.11A list. Checked against Radtel's own programmer and firmware. Its siblings identify themselves alike, so pick the exact model. See [docs/radios/radtel-rt470-family.md](docs/radios/radtel-rt470-family.md) |
| **Radtel RT-470L** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–179 / 220–260 / 330–520 MHz TX, 108–179 / 220–260 / 330–520 MHz RX | Programming cable — read, write, settings | 256 channels; 172 settings, covering every settings menu in an owner's list. Checked against Radtel's RT-470L programmer and firmware |
| **Radtel RT-470X** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 136–1000 MHz TX, 18–1000 MHz RX | Programming cable — read, write, settings | 256 channels; 172 settings, covering every settings menu in an owner's list. Checked against Radtel's RT-470X programmer and firmware |
| **Radtel RT-470X BT** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 136–1000 MHz TX, 18–1000 MHz RX | Programming cable — read, write, settings | The RT-470X with Bluetooth. 256 channels; 173 settings, including Bluetooth — 45 of 46 settings menus; the short-wave FM / AM choice is left alone. No programmer of its own was found; checked against Radtel's firmware for it |
| **Radtel RT-630** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 136–660 / 840–1000 MHz TX, 18–660 / 840–1000 MHz RX | Programming cable — read, write, settings | 256 channels; 202 settings, including the radio's own list of 30 channel names. Checked against Radtel's RT-630 programmer and firmware |
| **Radtel RT-495** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 18–65 / 136–660 / 840–1000 MHz TX, 18–660 / 840–1000 MHz RX | Programming cable — read, write, settings | 256 channels; the RT-630's 202 settings. Checked against Radtel's RT-495 programmer and firmware |
| **Hiroyasu HI-8811** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–179 / 220–260 / 330–520 MHz TX, 108–179 / 220–260 / 330–520 MHz RX | Programming cable — read, write, settings | The RT-470L's twin: 256 channels, 172 settings, covering every settings menu in an owner's list. Checked against Radtel's RT-470L programmer and firmware |
| **Anysecu UV-A37** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–174 / 200–260 / 350–390 / 400–520 MHz TX, 108–174 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | 256 channels, High / Low power; 178 settings — 43 of 45 settings menus; Bluetooth and the one-choice language menu are left alone |
| **Abbree AR-730** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–180 / 200–260 / 350–390 / 400–520 MHz TX, 108–180 / 200–260 / 350–390 / 400–520 MHz RX | Programming cable — read, write, settings | The UV-A37's map: 256 channels, High / Low power, 178 settings |
| **Talkpod A36plus** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–180 / 200–260 / 350–520 MHz TX, 108–180 / 200–260 / 350–520 MHz RX | Programming cable — read, write, settings | The 5 W version. 512 channels on firmware V1.22 and later, 256 before it; the app warns past 256. High / Low power; 180 settings — 45 of 46 settings menus. Checked against the A36plus programmer and firmware |
| **Talkpod A36plus 8W** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 136–180 / 200–260 / 350–520 MHz TX, 108–180 / 200–260 / 350–520 MHz RX | Programming cable — read, write, settings | 512 channels, High / Middle / Low power; 184 settings — 48 of 50 settings menus. Checked against its firmware and Talkpod's programmer, which cannot open a codeplug that uses Middle. On 999-channel firmware, channels 513–999 are never touched |
| **BTECH UV-5X3** | Experimental (CHIRP-based) | Analog FM/NFM | 144–148 / 222–225 / 420–450 MHz TX, 130–180 / 220–226 / 400–521 MHz RX | Programming cable — read, write, settings | Tri-band, 128 channels with 7-character names, High / Low power; 101 settings — 34 of the manual's 38 settings menus (the four VFO tone menus are not reachable) plus the DTMF and PTT-ID codes, the DTMF decode (stun, kill), the power-on message, the band limits, both VFOs and the FM preset. TX bands are BTECH's US spec; a channel outside them is programmed receive-only. No programmer other than CHIRP exists for it, so CHIRP and the BTECH manual are the only sources; the four places they differ follow the manual (see the radio's notes) |
| **MTC UV-5R-3** | Experimental (CHIRP-based) | Analog FM/NFM | 136–174 / 200–260 / 400–521 MHz | Programming cable — read, write, settings | The UV-5X3's memory map with its own ident and firmware, and CHIRP's wider bands (no spec sheet was found). 128 channels, High / Low power; the UV-5X3's 101 settings, with the band-limit ranges CHIRP gives this firmware. There is no sample image from this radio at all, and it has not been checked against any MTC programmer: CHIRP is its only source |
| **BTECH UV-25X2** | Experimental (CHIRP-based) | Analog FM/NFM | 144–148 / 420–450 MHz TX, 130–180 / 400–521 MHz RX | Programming cable to the DATA jack — read, write, settings | First generation. 200 channels with 8-character names, High / Low power; 152 settings — 56 of the manual's 62 menus, including the screen colors, all four VFOs and their tones, plus the power-on message, ANI and PTT codes, the DTMF codes and remote control. Checked against BTECH's own programmer. TX bands are BTECH's US spec; a channel outside them is programmed receive-only. See [docs/radios/btech-uv25x2-family.md](docs/radios/btech-uv25x2-family.md) |
| **BTECH UV-25X2 Gen 2** | Experimental (CHIRP-based) | Analog FM/NFM | 144–148 / 420–450 MHz TX, 130–180 / 400–521 MHz RX | Programming cable to the DATA jack — read, write, settings | The second generation, with its own fingerprint: 154 settings — 58 of the manual's 63 menus, adding VOX, earphone output and auto keypad lock. Checked against BTECH's Gen 2 programmer |
| **BTECH UV-25X4** | Experimental (CHIRP-based) | Analog FM/NFM | 144–148 / 222–225 / 420–450 MHz TX, 130–180 / 200–271 / 350–391 / 400–521 MHz RX | Programming cable to the DATA jack — read, write, settings | The UV-25X2 with 220 and 350 MHz bands. 200 channels, 152 settings |
| **BTECH UV-25X4 Gen 2** | Experimental (CHIRP-based) | Analog FM/NFM | 144–148 / 222–225 / 420–450 MHz TX, 130–180 / 200–271 / 350–391 / 400–521 MHz RX | Programming cable to the DATA jack — read, write, settings | The UV-25X2 Gen 2 with 220 and 350 MHz bands. 200 channels, 154 settings |
| **BTECH UV-50X2** | Experimental (CHIRP-based) | Analog FM/NFM | 144–148 / 420–450 MHz TX, 130–180 / 400–521 MHz RX | Programming cable to the DATA jack — read, write, settings | The 50 W UV-25X2. 200 channels, 152 settings. Pick the right generation: both answer the computer alike, so the app cannot tell. Menu 31 says LANGUA on this one, VOX on the Gen 2 |
| **BTECH UV-50X2 Gen 2** | Experimental (CHIRP-based) | Analog FM/NFM | 144–148 / 420–450 MHz TX, 130–180 / 400–521 MHz RX | Programming cable to the DATA jack — read, write, settings | The 50 W UV-25X2 Gen 2. 200 channels, 154 settings. Its menu 31 is VOX |
| **QYT KT7900D** | Experimental (CHIRP-based) | Analog FM/NFM | 136–174 / 220–260 / 350–390 / 400–480 MHz TX, 136–175 / 200–271 / 350–391 / 400–481 MHz RX | Programming cable to the DATA jack — read, write, settings | Quad-band. 200 channels with 8-character names, High / Low power; 149 settings — 54 of the manual's 58 menus; the other four are channel name, store, delete and reset. Checked against QYT's own programmer. See [docs/radios/btech-uv25x2-family.md](docs/radios/btech-uv25x2-family.md) |
| **QYT KT8900D** | Experimental (CHIRP-based) | Analog FM/NFM | 136–174 / 400–480 MHz | Programming cable to the DATA jack — read, write, settings | The dual-band KT7900D: 200 channels, 149 settings |
| **QYT KT8900** | Experimental (CHIRP-based) | Analog FM/NFM | 136–174 / 400–480 MHz | Programming cable to the DATA jack — read, write, settings | Two channels on a mono screen. 200 channels with 6-character names; 135 settings, including the 16 FM presets and the backlight colors. CHIRP has no sample image from this radio, so it is checked on the MINI-8900's, which shares its map, and against QYT's KT8900 programmer |
| **WACCOM MINI-8900** | Experimental (CHIRP-based) | Analog FM/NFM | 136–174 / 400–480 MHz | Programming cable to the DATA jack — read, write, settings | The KT8900's map, and the Juentai JT-6188 Mini's twin. 200 channels with 6-character names, 131 settings. Checked against Juentai's programmer |
| **Baofeng UV-6R** | Experimental (CHIRP-based) | Analog FM/NFM | 136–174 / 400–520 MHz | Programming cable — read, write, settings | 128 channels with 7-character names, High / Low power; 80 settings — all 38 of the manual's settings menus, including the VFO tones, VFO BCL and band that CHIRP does not offer, plus the PTT-ID and ANI codes, the DTMF group code, the power-on message, the band limits, both VFOs and the FM preset. Checked against Baofeng's own programmer (UV6R.exe), which speaks CHIRP's handshake; where they differ the app follows Baofeng (Tone Burst 2100 Hz, DTMF `*`, the menus' real ranges). That programmer reads DTMF letters back differently from how it writes them, so a PTT-ID or ANI code is digits and `*` only (see the radio's notes) |
| **AnyTone AT-D890UV** | ✓ | DMR + Analog | VHF / UHF | Direct USB — channels, zones, scan lists, settings, call-sign DB | 4000 channels; full DMR: zones, talkgroups, 308k-entry caller-ID database |
| **AnyTone AT-D578UV** | ✓ | DMR + Analog mobile | 2 m / 1.25 m / 70 cm | Direct USB — channels, zones, scan lists, talkgroups, settings, call-sign DB | 4000 channels in 250 zones; 264 menu settings including the FM and DMR APRS setup; 500k-entry caller-ID database. AM channels in 108–136 MHz go to the air-band memory, which only the D578UV **PLUS** receives — that part is written to the published map but has not been checked on a PLUS. Same protocol as the D890UV over a different memory map |
| **AnyTone AT-D868UV** | ✓ | DMR + Analog handheld | VHF / UHF | Direct USB — channels, zones, scan lists, talkgroups, settings, call-sign DB | 4000 channels in 250 zones; 156 settings including the DMR APRS position setup and the 5-Tone, 2-Tone, DTMF and alarm setup; 200k-entry caller-ID database. The D578UV's memory map (the D868UV is the base of that family), so the same programmer writes both. Hardware V1.1 / firmware 2.x radios (`V102`); the older V1.0 / firmware 1.xx units have no published map and are refused |
| **Yaesu FT5D** | ✓ | C4FM (System Fusion) + Analog | VHF / UHF TX, wideband RX | microSD — patches the radio's own backup file | 900 channels in 24 banks; channels, banks, and menu settings |
| **Yaesu FT-1D** | Experimental (CHIRP-based) | C4FM (System Fusion) + Analog | 2 m / 70 cm TX, 0.51–774 / 803–824 / 850–869 / 895–915 / 944–960 / 989–999.995 MHz RX (US cellular blocks excluded) | microSD — patches the radio's own backup file | The FT5D's arrangement: 900 channels in 24 banks, and 64 menu settings — the FT5D's less the vibrate alerts, which the FT-1D does not have. Names use the radio's own character set. Checked in CHIRP and by loading the app's files into Yaesu's own ADMS-6; the backup file carries no model, so the app goes by the FT1D folder the radio writes it to |
| **Yaesu FT2D** | Experimental (CHIRP-based) | C4FM (System Fusion) + Analog | 2 m / 70 cm TX, 0.51–774 / 803–824 / 850–869 / 895–915 / 944–960 / 989–999.995 MHz RX (US cellular blocks excluded) | microSD — patches the radio's own backup file | The FT5D's arrangement: 900 channels in 24 banks, and 66 menu settings — the FT5D's less DIG VW, which the FT2D does not have; RX/TX DG-ID sit where ADMS-8 puts them, not where CHIRP does. Checked in CHIRP and by loading the app's files into Yaesu's own ADMS-8; the backup file carries no model, so the app goes by the FT2D folder the radio writes it to |
| **Yaesu FT3D** | Experimental (CHIRP-based) | C4FM (System Fusion) + Analog | 2 m / 70 cm TX, 0.51–774 / 803–824 / 850–869 / 895–915 / 944–960 / 989–999.995 MHz RX (US cellular blocks excluded) | microSD — patches the radio's own backup file | The FT5D's arrangement and file format: 900 channels in 24 banks, and 64 menu settings — the FT5D's less LCD contrast, which the FT3D's colour screen has no setting for, and the global DG-ID pair (on the FT3D DG-ID is per memory). Checked in CHIRP and by loading the app's files into Yaesu's own ADMS-11 |
| **Yaesu FTM-300DR** | ✓ | C4FM (System Fusion) + Analog | 2 m / 70 cm TX, 108–999 MHz RX | microSD — patches the radio's own backup file | 999 memories; memories and 147 menu settings, including the APRS and SmartBeaconing setup |
| **Yaesu FTM-400DR / XDR** | ✓ | C4FM (System Fusion) + Analog | 2 m / 70 cm TX, 108–999 MHz RX | microSD — patches the radio's own backup file | 500 memories on each of Band A and Band B, the codeplug written to both; memories and 260 set-up menu settings including the APRS, SmartBeaconing and digipath setup |
| **Yaesu FTM-510DR** | ✓ | C4FM (System Fusion) + Analog | 2 m / 70 cm TX, 108–550 MHz RX | microSD — patches the radio's own backup file | 999 memories; memories and 284 settings — Setup Menu items, band skip, DTMF memories, and the APRS setup down to digi paths, message texts and status texts |
| **Icom ID-51 Plus** | ✓ | D-STAR + Analog | 2 m / 70 cm TX, 108–174 / 380–479 MHz RX | microSD — patches the radio's own `.icf` file | 500 memories in 26 named banks; memories and 241 menu settings including the D-PRS (APRS) position setup restore in one operation. Also the 50th Anniversary edition; not the original ID-51 or the Plus2 |
| **Icom ID-52** | ✓ | D-STAR + Analog | VHF / UHF TX, 108–174 / 225–479 MHz RX | microSD — patches the radio's own `.icf` file | 1000 memories in 100 groups; memories and menu settings restore in one operation |
| **Icom ID-5100** | ✓ | D-STAR + Analog | 2 m / 70 cm TX, 118–174 / 375–550 MHz RX | Data cable — read, write, settings | 1000 memories in 26 named banks, programmed by Icom's clone protocol over the cable; 292 menu settings including My Call Sign, TX messages and the D-PRS (APRS) position, object, item and weather setup, written in the same upload as the memories |
| **Icom IC-2730A** | Experimental (CHIRP-based) | Analog FM/AM | 2 m / 70 cm TX, 118–174 / 375–550 MHz RX | Clone cable to the SP2 jack — read, write, settings | 1000 memories with 6-character names; each channel list becomes one of the 10 banks A–J (a channel in two lists goes in the first one's bank); FM, FM-N, AM and 8.33 kHz airband, shifts, Tone/TSQL/DTCS and the radio's four cross modes. 105 settings from the FUNC, CI-V, DISP, SOUNDS, SCAN and Bluetooth menus, every mic and headset key, both bands' bank links and the 16 DTMF memories. LCD contrast is offered 1–5, which every display accepts; the program-scan edges are left to the radio. Checked against Icom's CS-2730, which read the app's images as written. See [docs/radios/icom-ic2730.md](docs/radios/icom-ic2730.md) |
| **Icom IC-2730E** | Experimental (CHIRP-based) | Analog FM/AM | 2 m / 70 cm TX (144–146 / 430–440 MHz), 118–174 / 375–550 MHz RX | Clone cable to the SP2 jack — read, write, settings | The European IC-2730: the IC-2730A's memories and settings. It answers the clone at 19200 baud and ends it differently, so it is its own model; the app tells you if the radio on the cable is the other one |
| **Kenwood TH-D72** | ✓ | APRS + Analog | 2 m / 70 cm TX, 118–174 / 320–524 MHz RX | Direct USB — read, write, settings | 1000 memories; 113 menu settings over the radio's own `MU` command |
| **Kenwood TH-D75** | ✓ | D-STAR + APRS + Analog | VHF / 1.25 m / UHF TX, 0.1–524 MHz RX | microSD — patches the radio's own `.d75` file | 1000 memories in 30 groups; memories and menu settings, including the APRS setup |
| **Kenwood TH-D75 (OpenD74)** | Experimental | DMR + Fusion + D-STAR + APRS + Analog | VHF / 1.25 m / UHF TX, 0.1–524 MHz RX | USB-C cable, or microSD — patches the radio's own `.d75` file | For a TH-D75 running the [OpenD74](https://github.com/arodland/OpenD74) firmware only. Each DMR talkgroup becomes a DV memory with the talkgroup in its UR call and the color code in its name. NXDN and P25 are entered as D-STAR channels with a target such as `NX202` or `P2510` in Your Callsign. Menu settings, including the APRS setup, go over the cable too. **Startup picture…** puts a 240 × 180 PNG on the radio as its power-on picture, over USB |
| **Kenwood TM-D710** | ✓ | APRS + Analog | 2 m / 70 cm TX, 118–524 MHz RX | Serial cable — read, write, settings | 1000 memories; 95 settings across **two transports** — 35 over the radio's `MU` command and 60 more, including the APRS position, status texts and station icon, out of the settings image `MU` cannot reach. Programmed live, one memory at a time over the COM port on the rear of the **operation panel** (not the main unit), so there is no image file and a backup is a transcript of the radio's own lines |
| **Kenwood TM-D710G** | Experimental (CHIRP-based) | APRS + Analog | 2 m / 70 cm TX, 118–524 MHz RX | Serial cable — read, write, settings | 1000 memories and 259 settings, including APRS, the digipeater, SmartBeaconing, GPS log and target points, Sky Command, programmable keys and the DTMF and EchoLink memories. Programmed live, one memory at a time, over the PC port on the rear of the **TX/RX unit** at any of its four speeds. Memories above 524 MHz cannot be written. See [docs/radios/kenwood-tmd710g-tmv71.md](docs/radios/kenwood-tmd710g-tmv71.md) |
| **Kenwood TM-V71** | Experimental (CHIRP-based) | Analog FM/AM | 2 m / 70 cm TX, 118–524 MHz RX | Serial cable — read, write, settings | 1000 memories with six-character names, and 93 settings, including programmable keys, the cross-band repeater and the DTMF and EchoLink memories. The TM-V71A and TM-V71E. Programmed live, one memory at a time, over the PC port on the rear of the radio. See [docs/radios/kenwood-tmd710g-tmv71.md](docs/radios/kenwood-tmd710g-tmv71.md) |
| **TYT MD-380** | ✓ | DMR + Analog | UHF (400–480 MHz) | Direct USB — read, write | 1000 channels in zones of 16, talkgroup contacts and scan lists. No serial port and, on macOS, no driver: the radio itself is the USB device. On Windows it uses the driver TYT's CPS installs |
| **Yaesu FT-857D / FT-897** | ✓ | Analog FM/AM/SSB/CW | HF / 6 m / 2 m / 70 cm TX, 0.1–56 / 76–108 / 118–164 / 420–470 MHz RX | Data cable to the CAT/LINEAR jack — read, write, settings | 200 memories, including USB, LSB, CW and AM channels; 46 menu settings, from mic gains and per-band RF power to the CW keyer, DSP, programmable keys and beacon texts. The clone is started from the radio's own front panel, and the app tells you when to press SEND and RCV. Measured on an FT-897; the FT-857D shares its protocol and memory map |
| **Yaesu FT-817** | Experimental (CHIRP-based) | Analog FM/AM/SSB/CW | HF / 6 m / 2 m / 70 cm TX, 0.1–56 / 76–154 / 420–470 MHz RX | Data cable to the ACC jack — read, write, settings | The original FT-817. 200 memories with 8-character tags, including USB, LSB, CW and AM; 60 settings — the FT-817ND's below less EMERGENCY, with two display colours. The clone is started from the radio's own front panel, and the app tells you when to press [A] and [C]. Checked against G4HFQ's FTBasicMMO, a programmer for these radios, which read and wrote the app's images |
| **Yaesu FT-817ND** | Experimental (CHIRP-based) | Analog FM/AM/SSB/CW | HF / 6 m / 2 m / 70 cm TX, 0.1–56 / 76–154 / 420–470 MHz RX | Data cable to the ACC jack — read, write, settings | 200 memories with 8-character tags, including USB, LSB, CW and AM; 61 settings — 47 of the manual's 57 menus, EMERGENCY (menu 28, US radios), the six antenna selections, TX power and the panel's VOX, BK, KYR, AGC, NB, meter and ARTS. The per-VFO menus, memory tags and the two DIG menus the sources disagree on are left to the radio. A US radio also sends its 60 m channels, which the app keeps as they are. The radio says which kind it is, so US and export are one model here |
| **Yaesu FT-818ND** | Experimental (CHIRP-based) | Analog FM/AM/SSB/CW | HF / 6 m / 2 m / 70 cm TX, 0.1–56 / 76–154 / 420–470 MHz RX | Data cable to the ACC jack — read, write, settings | The FT-817ND's settings and memories on the FT-818's layout (one more VFO band moves everything after it). US and export, as on the FT-817ND |
| **Yaesu FT-60** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 2 m / 70 cm TX, 108–520 / 700–999.99 MHz RX (US cellular blocked) | Programming cable to the MIC/SP jack — read, write, settings | 1000 memories with 6-character names; each channel list becomes one of the 10 banks (a channel in two lists goes in the first one's bank); 50 settings — 32 of the manual's 56 Set Mode menus, the nine DTMF autodialer memories and each bank's link-scan switch. The per-memory menus (tone, shift, step) come from the channels, and a memory written back over itself keeps its scan skip and clock shift; busy-channel lock-out (the sources disagree on its bit) and the CW ID, pager, password, EAI and emergency menus are left to the radio. The clone is started from the radio's own front panel, and the app tells you when to press [PTT] and [MONI]. Checked against KC8UNJ's FT-60 Commander, a programmer for this radio, which read and wrote the app's images. See [docs/radios/yaesu-ft60.md](docs/radios/yaesu-ft60.md) |
| **Yaesu FT-70D** | Experimental (CHIRP-based) | C4FM (System Fusion) + Analog FM/NFM/AM | 2 m / 70 cm TX, 108–579.995 MHz RX | USB cable to the DATA jack — read, write, settings | 900 memories with 6-character names; each channel list becomes one of the 24 named banks (a channel in two lists goes in the first one's bank); 72 settings — 48 of the 64 Set Mode menus, the ten DTMF memories, the P1/P2 keys and the DG-IDs. AMS, attenuator, RF squelch, bell, clock shift and name/frequency display are per-memory options on the codeplug page. The radio has no transmit inhibit, so a receive-only channel is stored as simplex. The clone is started from the radio's own keys, and the app tells you when to press [BAND] and [MODE]. Checked against Yaesu's own ADMS-10, which read the app's memories and settings as written. See [docs/radios/yaesu-ft70d.md](docs/radios/yaesu-ft70d.md) |
| **Yaesu FT-7800** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 2 m / 70 cm TX, 108–520 / 700–999.99 MHz RX (US cellular blocked) | Programming cable to the DATA jack — read, write, settings | 999 memories with 6-character names; each channel list becomes one of the 20 banks (a channel in two lists goes in the first one's bank); 54 settings — 38 of the manual's 48 Set Mode menus, including the sixteen DTMF memories and the CW identifier. The other ten are per memory and come from the channels. The microphone keys' RPTR choice is left out (the sources disagree on its value). The clone is started from the radio's own front panel, and the app tells you which key to press and when. Checked against G4HFQ's FTB7800, which showed the app's memories and settings as written. |
| **Yaesu FT-7900** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 2 m / 70 cm TX, 108–520 / 700–999.99 MHz RX (US cellular blocked) | Programming cable to the DATA jack — read, write, settings | The FT-7800's memories, banks and settings: the two radios send the same model code and hold the same map, so the app cannot tell one from the other on the cable. Checked against G4HFQ's FTB7900. |
| **Yaesu FT-8800** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 2 m / 70 cm TX, 108–520 / 700–999.99 MHz RX (US cellular blocked) | Programming cable to the DATA jack — read, write, settings | The radio keeps 512 memories for its left band and 512 for its right, and neither side can recall the other's, so the codeplug (up to 512 channels) is written to **both**, with the same channel lists in each side's 10 banks. 52 settings — 34 of the manual's 47 menus. The clone is started from the radio's own front panel, and the app tells you which key to press and when. Checked against G4HFQ's FTB8800, which also showed where CHIRP's map of the right-side banks is wrong. |
| **Yaesu FT-8900** | Experimental (CHIRP-based) | Analog FM/NFM/AM | 10 m / 6 m / 2 m / 70 cm TX, 28–29.7 / 50–54 / 108–180 / 320–480 / 700–985 MHz RX (US cellular blocked) | Programming cable to the DATA jack — read, write, settings | 799 memories with 6-character names, no banks; 43 settings — 26 of the manual's 46 menus, none of which CHIRP offers. The clone is started from the radio's own front panel, and the app tells you which key to press and when. Checked against G4HFQ's FTB8900. |
| **Yaesu FT-891** | ✓ | Analog FM/AM/SSB/CW | HF / 6 m TX, 0.03–56 MHz RX | Direct USB — read, write, settings | 99 memories with 12-character tags, including USB, LSB, CW, AM and FM repeater channels with their CTCSS or DCS tones, and each memory's own options, set per channel in the codeplug: name-or-frequency display, SSB / DATA / RTTY and CW-R, narrow, noise blanker, IPO, attenuator and AGC; 151 of the radio's 159 menu settings, from AGC, DSP filters and the mic EQ to per-band RF power, the CW keyer, PTT and tuner selects and the repeater offsets, plus the five CW keyer memory texts. Programmed live over the radio's own CAT commands, so a backup is a record of the radio's own answers. The CAT link's own menus and the frequency calibration are left to the radio's front panel. The radio cannot erase a memory over CAT: slots the codeplug leaves empty are named for you to delete on the radio |
| **Quansheng UV-K5** | ✓ | Analog FM/NFM/AM | 2 m / 70 cm TX, 50–76 / 108–600 MHz RX | Programming cable — read, write, settings | 200 memories with 10-character names; all 30 global menu settings plus the side-key actions, power-on message, DTMF setup, scan-list priorities and FM broadcast presets. Stock firmware (2.01.x); a radio running egzumer v0.22 is programmed as the egzumer model below, and other custom firmware is refused, for backups as well as writes, because its memory layout differs and a backup taken under it would not restore safely onto stock. The radio's calibration is never written |
| **Quansheng UV-K5 (egzumer)** | ✓ | Analog FM/NFM/AM/USB | 2 m / 70 cm TX, 50–76 / 108–600 MHz RX | Programming cable — read, write, settings | The UV-K5 running egzumer custom firmware v0.22, a model of its own because egzumer lays out memories and settings differently. 200 memories with 10-character names, including USB; 39 of the 45 settings menus on egzumer's v0.22 release build — RX mode, backlight minimum / maximum and TX/RX, the M-key and side-key actions, battery text, mic bar, AM fix, live DTMF decoder and the rest — plus the power-on message, DTMF setup, scan-list priorities and FM broadcast presets. The six hidden TX-unlock menus are left to the radio. Built from egzumer's own source and verified on a radio running v0.22. Other egzumer versions, and other custom firmware, are refused. The radio's calibration is never written |
| **Binteradio BT-9000** | ✓ | Analog FM/NFM | 18–64 / 136–174 / 200–260 / 400–520 MHz TX, 18–520 MHz RX | Direct USB — read, write, settings | 960 channels in 15 fixed zones; 42 menu settings. Also sold as the Radtel RT-950 Pro, Bajeton BJ-9000 and Tenway TP-900 Pro — the radio reports itself as `RT-950` |

**Verified** ✓ means the radio's support is hardware verified: programmed on a real radio, then
read back. A radio marked **Experimental** was built from published research and the open-source
CHIRP project and checked byte for byte against CHIRP's own output, but has not yet been tested on
a real radio by this project. Where the manufacturer's own programming software was available, it
was also used to open the app's images (the Baofeng UV-82, UV-82HP, BF-F8HP, GT-3WP and UV-9R);
where it disagreed with CHIRP, the app follows the manufacturer. For the UV-17Pro family, Baofeng's own
programmers decoded and re-encoded the app's channel records, and their settings maps were checked against
the app's; the differences are listed in the family's notes. No manufacturer programmer exists for the
BTECH UV-5X3, so it was checked against CHIRP and BTECH's own manual only. Baofeng's own UV-6R
programmer read the app's UV-6R channels and settings back as written. For the Yaesu FT-817, FT-817ND
and FT-818ND, G4HFQ's FTBasicMMO read and wrote the app's clone images and showed the app's channels
as written; it does not edit settings, so those rest on CHIRP and Yaesu's manuals. Where it and CHIRP
read a memory differently (a repeater shift with one flag clear), the app follows FTBasicMMO. For the Yaesu
FT-60, KC8UNJ's FT-60 Commander read and wrote the app's clone images; where it and CHIRP disagree on a
setting and a second source sides with it (RF squelch, internet link), the app follows it. For the Yaesu FT-70D,
Yaesu's own ADMS-10 read the app's memories, banks and settings back as written; where it and CHIRP disagree
(standby beep, two DTMF characters, one byte that follows the tuning step), the app follows Yaesu. For the Yaesu FT-7800,
FT-7900, FT-8800 and FT-8900, G4HFQ's FTB7800, FTB7900, FTB8800 and FTB8900 were used to measure the
settings and showed the app's memories as written; where they and CHIRP disagree, the app follows them.
For the Radtel RT-900 family, Radtel's own RT-900, RT-910 and RT-920 programmers read and re-encoded the app's
channels, and Radtel's published firmware source set how the radio is written; settings where Radtel and
CHIRP disagree on the address are left out. No Bajeton programmer could be found for the BJ7800.
For the Icom IC-2730A and IC-2730E, Icom's own CS-2730 read the app's images back as written and was used to
measure the settings CHIRP lacks; where it and CHIRP store a memory or a key differently (6.25 kHz and airband
memories, the T-CALL key), the app follows Icom. For the BTECH UV-25X2, UV-25X4 and UV-50X2 (both generations), the QYT
KT7900D, KT8900D and KT8900 and the WACCOM MINI-8900, the makers' own programmers opened CHIRP's images and
measured the settings, and all but the MINI-8900's wrote this app's codeplug to a simulated radio; where they and CHIRP disagree on a setting,
the app follows the maker's program or manual, or leaves it out. For the Radtel RT-470 family, the Hiroyasu HI-8811,
Anysecu UV-A37, Abbree AR-730 and both Talkpod A36plus, eight of the makers' programmers read this app's
codeplugs from a simulated radio with every memory correct, and images from owners' radios read as CHIRP reads them;
the Radtel programmers always show their own ANI codes instead of the radio's. Save a backup from the radio before writing to one.
If you own one, an issue saying what works and what doesn't is what moves it to ✓. See
[docs/radios/baofeng-uv5r-family.md](docs/radios/baofeng-uv5r-family.md) and
[docs/radios/baofeng-uv17pro-family.md](docs/radios/baofeng-uv17pro-family.md) for the Baofeng
families' evidence, and [docs/radios/tidradio-tdh8-family.md](docs/radios/tidradio-tdh8-family.md)
for the TIDRADIO TD-H8 family and the Radtel RT-730,
[docs/radios/radtel-rt900-family.md](docs/radios/radtel-rt900-family.md) for the Radtel RT-900 family, the GS-10B and the BJ7800,
[docs/radios/radtel-rt470-family.md](docs/radios/radtel-rt470-family.md) for the Radtel RT-470 family, the HI-8811, UV-A37, AR-730 and A36plus, and
[docs/radios/btech-uv5x3.md](docs/radios/btech-uv5x3.md) for the BTECH UV-5X3 and MTC UV-5R-3,
[docs/radios/btech-uv25x2-family.md](docs/radios/btech-uv25x2-family.md) for the BTECH mobiles, the QYT KT7900D, KT8900D and KT8900 and the WACCOM MINI-8900, and
[docs/radios/baofeng-uv6r.md](docs/radios/baofeng-uv6r.md) for the Baofeng UV-6R, and
[docs/radios/yaesu-ft817-family.md](docs/radios/yaesu-ft817-family.md) for the Yaesu FT-817,
FT-817ND and FT-818ND, [docs/radios/yaesu-ft60.md](docs/radios/yaesu-ft60.md) for the Yaesu FT-60,
[docs/radios/yaesu-ft70d.md](docs/radios/yaesu-ft70d.md) for the Yaesu FT-70D,
[docs/radios/yaesu-ft7800-family.md](docs/radios/yaesu-ft7800-family.md) for the FT-7800, FT-7900, FT-8800 and FT-8900,
[docs/radios/icom-ic2730.md](docs/radios/icom-ic2730.md) for the Icom IC-2730A and IC-2730E,
and [docs/radios/kenwood-tmd710g-tmv71.md](docs/radios/kenwood-tmd710g-tmv71.md)
for the Kenwood TM-D710G and TM-V71.

Direct USB and cable programming reads the radio's current image, applies your changes, backs up
the original, writes, and can verify the result byte-for-byte. On the Baofeng UV-5R and UV-17Pro
families, the TD-H8 family, the FT-817 family, the FT-60, the FT-70D, the FT-7800 family and the IC-2730 a backup can also be put back whole, and that includes a `.img` saved by CHIRP, which is accepted only for
the model CHIRP's own metadata in the file names. The Kenwood TM-D710, TM-D710G and TM-V71 and the Yaesu
FT-891 have no image to clone here: they are programmed live, one memory at a time, and each memory is
read back after it is written. The ID-5100 clones its whole
image at once and refuses a clone it cannot accept by resetting itself to factory defaults, so the
app checks every memory against the radio's receive coverage before anything is sent.

Cable-free radios are programmed through their own microSD card instead: the app patches the file
the radio itself wrote — the `BACKUP.dat` of the FT5D and its Experimental siblings the FT-1D, FT2D and FT3D, the FTM-300DR's, FTM-400's and FTM-510DR's own backup
files, the ID-52's and ID-51 Plus's `.icf`, the TH-D75's `.d75` — so the radio restores it from its
own menu with no vendor software involved. Because those files carry
the radio's settings as well as its memories, the codeplug and the radio profile travel together.

Channels the radio can hear but not transmit on (GMRS, marine, NOAA, air band, 220) are
programmed **receive-only** rather than dropped — where the radio has a per-channel transmit
inhibit, the app sets it — and frequencies outside the receiver's real coverage are excluded with
a reason rather than silently written to an empty slot.

Band limits are measured on the radio, not copied from its manual. The BT-9000's 220 MHz
transmit capability, for instance, appears in no published source for it and was found by
programming a channel there and keying up.

## Future development

Every radio below has an open issue tracking its support. They are added one at a time using the
same process each radio in the table above went through: research the published format first,
measure anything unpublished against real hardware, build channels **and** the radio's menu
settings together, then verify on the actual radio before shipping.

**Planned**

| Radio | Modes | Issue |
|-------|-------|-------|
| **Icom IC-9100** | HF / VHF / UHF base | [#45](https://github.com/ww8l/codeplug-magic/issues/45) |
| **Icom IC-7610** | HF / 6 m SDR base | [#46](https://github.com/ww8l/codeplug-magic/issues/46) |

Adding a radio takes hardware to verify against, so the order these land in follows what's on the
bench. If you own one of these and want to help measure or test it, say so on its issue — see
[CONTRIBUTING.md](CONTRIBUTING.md).

## Features

- **Master channel database** — one library of repeaters/channels reused across every codeplug.
- **Search RepeaterBook** from inside the app with your own free RepeaterBook token, and import
  the repeaters you pick — see [Searching RepeaterBook](#searching-repeaterbook).
- **Import** from a RepeaterBook export file, CHIRP-style CSV, or manual entry with automatic
  lat/lon geocoding from a city name.
- **Zones, scan lists, and talkgroups** with per-channel scan-list assignment.
- **DMR contacts** — a local mirror of the [radioid.net](https://radioid.net) DMR-ID → callsign
  database, with prioritized export and direct caller-ID database programming (AnyTone D890UV,
  D578UV and D868UV; TYT MD-380 with patched firmware).
- **Direct radio programming** over USB or a programming cable (Baofeng UV-5R, and as Experimental
  models the UV-82, UV-82HP, UV-82X3, BF-F8HP, UV-6, GT-5R, UV-5G, BF-A58, BF-A58S, UV-82WP,
  GT-3WP, UV-S9X3, 5RX, UV-9R, UV-9G, UV-17Pro, UV-21Pro V2, UV-25, UV-17R Plus, 5RM,
  K5-Plus, UV-5RH, UV-5RM Plus, UV-17Pro GPS, UV-21Pro GPS, UV-28Plus and UV-32, the Retevis RT6
  and the MaxTalker P15 and MT-5RM; TIDRADIO TD-H3 and TD-H3 Plus, and as Experimental models the TD-H8, TD-H8 HAM,
  TD-H8 3rd Gen and 3rd Gen HAM, the Radtel RT-730, RT-900, RT-900 BT, RT-910, RT-910 BT, RT-920,
  RT-470, RT-470L, RT-470X, RT-470X BT, RT-630 and RT-495, the Hiroyasu HI-8811, Anysecu UV-A37, Abbree AR-730,
  Talkpod A36plus and A36plus 8W, the Radioddity GS-10B and the Bajeton BJ7800; as Experimental models the BTECH UV-5X3,
  MTC UV-5R-3 and Baofeng UV-6R; as Experimental models the BTECH UV-25X2, UV-25X4 and UV-50X2 (both generations),
  the QYT KT7900D, KT8900D and KT8900 and the WACCOM MINI-8900; as Experimental models the Yaesu FT-817, FT-817ND, FT-818ND, FT-60, FT-70D, FT-7800, FT-7900, FT-8800 and FT-8900;
  AnyTone D890UV, D578UV and D868UV, Binteradio BT-9000, Icom ID-5100, Kenwood TH-D72 and TM-D710,
  as Experimental models the Icom IC-2730A and IC-2730E, the Kenwood TM-D710G and TM-V71, and the
  Kenwood TH-D75 running the OpenD74 firmware,
  Quansheng UV-K5 (stock and egzumer), TYT MD-380, Yaesu FT-857D / FT-897 and FT-891) with backup, write, and
  read-back verify.
- **microSD programming** for radios that take a card instead of a cable (Yaesu FT5D, FT-1D, FT2D, FT3D, FTM-300DR,
  FTM-400 and FTM-510DR, Icom ID-51 Plus and ID-52, Kenwood TH-D75, with or without OpenD74), patching the radio's own
  backup/settings file so its menus and memories come back together.
- **Startup picture** — put your own power-on picture on a Kenwood TH-D75 running OpenD74, over USB.
- **D-STAR call signs** — per-channel URCALL / RPT1 / RPT2, so a D-STAR repeater channel carries
  its own routing; left blank, it falls back to deriving them from the repeater's call sign.
- **Radio profiles** — every radio's menu settings are read out of the radio (or its card file),
  edited in the app, and written back alongside the channels.
- **CSV / JSON export** for radios without a direct driver.
- **Whole-database backup & restore** to a single portable file.

## Searching RepeaterBook

Repeater data courtesy of [RepeaterBook.com](https://www.repeaterbook.com).

The **RepeaterBook** button on the Channels page searches RepeaterBook directly, replacing the
download-a-file-then-import step. It works the way RepeaterBook asks distributed apps to work:

- **Your own token.** Sign in to RepeaterBook, open *My Dashboard → API Access → API Apps &
  Tokens*, generate a token for CodePlug Magic (it starts with `rbuapp_`), and paste it into
  **Settings → RepeaterBook**. It is kept in your operating system's credential store (Keychain,
  Credential Manager or Secret Service), sent only to RepeaterBook over HTTPS, and never written
  to the database, a log, or a backup.
- **One area per search** — a US state or territory, a Canadian province, or one country outside
  North America — optionally narrowed by band, mode and the filters below. Pick as many bands,
  modes or services as you like (2 m and 70 cm, DMR and D-STAR); a repeater matching any of them
  is shown. A search that matches more than 1,000
  repeaters shows nothing; narrow it and search again.
- **Nothing is saved until you pick it**, at most 500 per import. Bigger searches import in
  batches: after each import, "select all" picks up the next 500 not yet imported.
- **More filters** — county, city, call sign, on the air only, open only, an emergency service
  (ARES, RACES, SKYWARN, CANWARN), distance from a town in your library, and hiding repeaters
  you already have. They narrow the answer RepeaterBook already sent, so changing them within
  10 minutes doesn't send another request.
- **Gentle on RepeaterBook.** One request at a time, at least 2 seconds apart, at most 20 an
  hour. The same search again within 10 minutes is answered from memory. If RepeaterBook says
  it is busy, the app waits (30 s, then 60 s, then 120 s, or as long as RepeaterBook asks) and
  then stops.
- **Kept current, not hoarded.** Re-importing a repeater refreshes it rather than duplicating it;
  each repeater's detail panel can refresh that one record; repeaters not refreshed in a year
  are flagged so you can refresh or delete them.
- **For your radios only.** RepeaterBook repeaters leave the app only as radio programming. The
  channel export file leaves them out, and CHIRP exports mark them "RepeaterBook.com" in the
  comment. **Settings → Remove RepeaterBook data** deletes every RepeaterBook repeater and your
  token in one step.

Corrections to repeater listings go to RepeaterBook itself, not to this app.

## Download

Prebuilt installers for macOS, Windows, and Linux are published on the
[Releases page](https://github.com/ww8l/codeplug-magic/releases).

Builds are currently **unsigned**, so the OS will warn on first launch:

- **macOS** — right-click the app → **Open**, then confirm (Gatekeeper blocks a normal
  double-click on unsigned apps).
- **Windows** — SmartScreen → **More info** → **Run anyway**.
- **Linux** — mark the `.AppImage` executable (`chmod +x`) or install the `.deb`.

## Build from source

**Prerequisites (all platforms):** [Node.js](https://nodejs.org) 20.19+ or 22.12+, [Rust](https://rustup.rs)
(stable), and the [Tauri v2 prerequisites](https://v2.tauri.app/start/prerequisites/) for your OS:

- **Linux:** `libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev libudev-dev` (plus a C toolchain)
- **macOS:** Xcode Command Line Tools (`xcode-select --install`)
- **Windows:** Visual Studio C++ Build Tools and the WebView2 runtime (preinstalled on Windows 11)

```sh
git clone https://github.com/ww8l/codeplug-magic.git
cd codeplug-magic
npm install

# Run the app in development
npm run tauri dev

# Build a release bundle for your platform
npm run tauri build
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for the full development workflow, test/lint expectations,
and platform-specific notes.

## License

WW8L Codeplug Magic is licensed under the **GNU General Public License v3.0** — see [LICENSE](LICENSE).

### Upstream projects this work builds on

Every borrowing is also cited at its use site in the source. This section is the summary.

**[CHIRP](https://chirpmyradio.com)** — GPLv3, compatible. Struct layouts, tone tables, and
encode/decode routines for the Baofeng and TIDRADIO drivers, including the sixteen Experimental
UV-5R-family models (from `uv5r.py`, and from `baofeng_wp970i.py` and `baofeng_common.py` for the
BF-A58 / UV-9R class: idents, power levels, bands and per-model settings); the UV-17Pro family's clone
session, memory map and settings (from `baofeng_uv17Pro.py`); the TIDRADIO TD-H3 and TD-H8 family and Radtel
RT-730 clone session, memory map and settings (from `tdh8.py`); the BTECH UV-5X3 and
MTC UV-5R-3 clone session, memory map and settings (from `uv5x3.py` and `baofeng_common.py`); the BTECH UV-25X2, UV-25X4 and UV-50X2, QYT KT7900D, KT8900D and KT8900
and WACCOM MINI-8900 clone session, memory map and settings (from `btech.py`); the Baofeng UV-6R clone session, memory map and settings
(from `uv6r.py` and `baofeng_common.py`); the Yaesu FT-817, FT-817ND and FT-818ND clone session, memory map and settings (from `ft817.py` and
`ft818.py`); the Radtel RT-900 family's memory and settings map (from `radtel_rt900.py`); the Radtel RT-470 family's clone session, memory map and settings (from `mml_jc8810.py`); the Yaesu FT-60 clone session, memory, bank and settings map (from `ft60.py`); the Yaesu FT-70D clone session, memory, bank and settings map (from `ft70.py`); the Yaesu FT-7800, FT-7900, FT-8800 and FT-8900 clone session and memory map (from `ft7800.py`); the FT5D settings map and the
FT-1D, FT2D and FT3D memory and settings maps (from `ft1d.py` and `ft2d.py`); the Icom `.icf` container format and the Icom clone protocol (from `icf.py`); the
ID-5100 memory, bank and bitmap layout (from `id5100.py`); the IC-2730A and IC-2730E clone session, memory, bank and settings map (from `ic2730.py`); the ID-51 Plus memory, bank and
bitmap layout (from `id51plus.py`); the Yaesu
FT-857D / FT-897 memory and settings map (from `ft857.py`); the Quansheng UV-K5 memory layout (from `uvk5.py`);
the Kenwood TH-D72 memory map (from `thd72.py`); the TM-D710G and TM-V71 (from `tmd710.py` and `kenwood_live.py`);
and the TH-D75 channel memory layout (from `thd74.py`).

**[qdmr](https://github.com/hmatuschek/qdmr)** — GPLv3, © Hannes Matuschek DM3MAT; compatible.
The AnyTone AT-D890UV driver takes its call-sign database per-field length limits from qdmr's
`d868uv_callsigndb` encoder and its contact-index semantics, both in
`radios/anytone_atd890uv/callsign_db.rs`, plus the scan-list value table in
`radios/anytone_atd890uv/mod.rs`. The AnyTone AT-D578UV driver (`radios/anytone_atd578uv/`) takes
its memory map, channel-record tail layout, programmable-key function codes and call-sign database
format from qdmr's `d578uv_codeplug`, `d878uv_codeplug` and `d878uv2_callsigndb`; every offset was
checked against a real radio, and two of qdmr's choices (the call-sign database end address and
name length) were measured to differ and are not used.

**[dmr-tools/codeplugs](https://github.com/dmr-tools/codeplugs)** — **no LICENSE file**, therefore
all-rights-reserved by default. Its `d890uv v1.05` descriptor is the source of the 209-entry
AnyTone settings table (`radios/anytone_atd890uv/anytone_settings_table.rs`, mechanically generated
from it), and of the flash region map, channel-record layout, CTCSS tone-table ordering, scan-list
record and call-sign DB layout. Byte offsets are facts and carry no copyright, and every offset
here was validated against a golden dump from a real radio — but the generated table is a
mechanical transform of one upstream file and is the concentrated exposure. The same applies to
its `d578uv v1.21` descriptor: the 264-entry AT-D578UV settings table
(`radios/anytone_atd578uv/settings_table.rs`) is mechanically generated from it, cross-checked
offset by offset against qdmr (189 of 191 agree) and decoded against a real radio. Asking upstream
to add an explicit licence is an open action, not something already done.

**[reald/anytone-flash-tools](https://github.com/reald/anytone-flash-tools)** — bare
**GPL-2.0-only**, with no "or any later version" grant, which cannot be combined into a GPLv3 work.
**No code, table, or data from it is present here, and none may be added.** What was taken is a
list of protocol facts from its `at-d878uv_protocol.md` — send `PROGRAM`, expect `QX\x06`, the
`R`/`W` frame layout, `END` to finish — and how a device behaves on the wire is not copyrightable
subject matter. It is credited because that is where those facts were learned, not because anything
of its was copied.
