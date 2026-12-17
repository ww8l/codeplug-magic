//! Phase 1 capture harness for the Kenwood TM-D710A (issue #113).
//!
//! This is a **measuring instrument, not driver code**. It exists to answer the
//! four questions the plan in `scratchpad/kenwood_tmd710/PLAN.md` says must be
//! answered before a line of driver is written, and it is `#[cfg(test)]` +
//! `#[ignore]`d so `cargo test` stays hardware-free.
//!
//! ## Why this radio needs a different harness from every other one here
//!
//! The TM-D710 is a **live-mode** radio. There is no clone image and no card
//! file: the PC sends one ASCII command per memory, terminated by `\r`, and the
//! radio answers in kind. So the thing to capture is a **transcript**, and the
//! Phase 2 gate is re-emitting these lines character-identically — the same gate
//! as a byte-identical re-encode, on a different substrate.
//!
//! ## Everything sent here is a query. Nothing can change the radio.
//!
//! On this protocol a command **with no parameter list** reads, and the same
//! command **with** one writes. Every command in `QUERIES` below is the bare
//! form. That is the whole safety argument, so the list is explicit and short
//! rather than assembled at runtime:
//!
//! - `ID` — model string the radio calls itself
//! - `TY` — type/variant
//! - `FV 0` — firmware version of unit 0
//! - `MU` — **all 42 menu parameters in one line**, per LA3QMA's `MU.md`
//! - `ME nnn` — memory channel `nnn`, 16 comma-separated fields
//! - `MN nnn` — memory channel `nnn`'s name
//!
//! ⚠ `TX` is a command on this radio and it **keys the transmitter**. It is not
//! in the list and must never be. Nor is `MC`, which moves the radio's current
//! channel — harmless but it changes state under the operator.
//!
//! ## Running it
//!
//! Radio on, cable into the COM port on the rear of the **operation panel**
//! (Kenwood manual §5.1.2). ⚠ Not the main unit — AG7GN's README says main
//! unit, but that is the TM-D710**G**; measured on this radio in session 120.
//! From `src-tauri/`:
//!
//! ```text
//! D710_PORT=/dev/cu.usbserial-XXXX cargo test --lib d710_find_the_radio -- --ignored --nocapture
//! D710_PORT=/dev/cu.usbserial-XXXX D710_BAUD=9600 cargo test --lib d710_capture -- --ignored --nocapture
//! ```
//!
//! One radio operation per process, per the `hw-test-harness-pattern` note.
//!
//! ## The APRS/TNC settings block, as measured on the radio
//!
//! `scratchpad/` is gitignored, so the working sheet
//! (`scratchpad/kenwood_tmd710/APRS-BLOCK.md`) does not survive this machine.
//! This is the committed copy of what the radio itself has confirmed.
//!
//! The 600-series menus are **not** reachable by `MU` — they live in the image
//! behind `0M PROGRAM`, in six `0x480`-byte blocks at `0x8100 + n * 0x480`
//! (live, then PM1-5). Offsets below are relative to the **live** block base.
//!
//! | offset | field | menu | values measured |
//! |---|---|---|---|
//! | `+0x000` | My call sign, 10 bytes | 600 | |
//! | `+0x00A` | Beacon type | 600 | `00` APRS, `01` NAVITRA |
//! | `+0x00C` | Data band | 601 | `01` = `B Band` |
//! | `+0x00D` | Packet transfer rate | 601 | `01` = `9600 bps` |
//! | `+0x00E` | DCD sense | 601 | `02` = `IGNORE DCD` |
//! | `+0x00F` | TX delay | 601 | `00` = `100ms`, `03` = `300ms` |
//! | `+0x01C` | My position channels 1-5, 20 bytes each | 605 | |
//! | `+0x083` | Speed information | 606 | `00` off, `01` on |
//! | `+0x084` | Altitude information | 606 | `00` off, `01` on |
//! | `+0x085` | Position ambiguity | 606 | `04` = `4-DIGIT` |
//! | `+0x087` | Position comment | 607 | `09` = `CUSTOM 2` |
//! | `+0x089` | Status text 1-5, 44 bytes each | 608 | |
//! | `+0x0B5` | Status text TX rate | 608 | `01`=`1/1`, `02`=`1/2`, `05`=`1/5` |
//! | `+0x169` | Station icon, 2 raw ASCII bytes | 610 | `/-` shows as a house |
//! | `+0x16D` | Packet transmit method | 611 | `02` = `AUTO` |
//! | `+0x16E` | Beacon TX interval | 611 | `04`=`3 min`, `05`=`5 min`, `09`=`60 min` |
//! | `+0x16F` | Decay algorithm | 611 | `00` = off |
//! | `+0x460` | SkyCommand commander / transporter call signs | 700/701 | |
//! | `+0x474` | SkyCommand tone | 702 | `08` = `88.5 Hz`, the manual's default |
//!
//! ⚠⚠ **The D710A has no SmartBeaconing.** The 7 bytes at `+0x3D7` do match the
//! published SmartBeaconing defaults, but "SmartBeaconing" appears **zero**
//! times in the TM-D710**A** manual and there is no menu 630/631/632 on this
//! radio. They were graded against the **G**'s manual — a grade that was never
//! valid here. No menu reaches them; they must not ship as settings.
//!
//! ## The menu census (`new-radio` step 1, for this transport)
//!
//! `MU` reaches 42 of the radio's ~115 menus and **none** of the 6xx group,
//! which is the feature the radio is named for. The 6xx/7xx range is
//! **34 menu numbers and 66 individual settings**; ~25 are located and 15 are
//! confirmed on the radio.
//!
//! ★★★ **The factory-default cross-check.** The PM blocks are untouched
//! defaults and the A manual states the default of every menu, so a candidate
//! offset whose PM byte contradicts the manual is refuted with no radio time —
//! and since most defaults are `0`, a **non-zero** default is a rare anchor. It
//! is 5-for-5 on already-measured fields (`+0x00F`=`02`=`200 ms`, `+0x083` and
//! `+0x084`=`01`=`ON`, `+0x169`=`\K`=the KENWOOD icon, `+0x474`=`08`=`88.5 Hz`).
//!
//! ## The image map, closed at the desk (s131)
//!
//! CHIRP's **non-G** class (`TM-D710_CloneMode`) declares a structural map that
//! this project had written off wholesale. Its APRS claims are indeed useless,
//! but its **structure** is right and was never tested:
//!
//! | region | what | check |
//! |---|---|---|
//! | `0x0200`+`0x0400`..`0x0C00` | config block 0 and PM1-5, 394 bytes each | |
//! | `0x0E00`-`0x160B` | channel map | |
//! | `0x1700`-`0x575F` | memory channels, 16 bytes each | ch 39 is all `FF`; the radio holds 39 |
//! | `0x5800`-`0x77DF` | channel names, 8 bytes each | `W0UPS`/`W0LRA`/`W0TX`, matching `MN` |
//! | `0x77E0`-`0x782F` | weather channel names | **`WX   1 … WX   8`** ✓ |
//! | `0x7DA0` / `0x7DF0` | PM names / MCP comment | zeros here, untouched |
//! | `0x8100`-`0x9BFF` | the six APRS blocks | |
//!
//! ★★ `0x5800 + 1020*8 = 0x77E0` exactly, and `0x8100 + 6*0x480 = 0x9C00`
//! exactly — the last structure ends on the last address [`read_plan`] asks
//! for. Four regions previously logged as "unidentified" were simply **unused
//! memory and name slots**: the array extents had been read off the *populated*
//! part instead of the structure.
//!
//! ★ CHIRP's offsets **above** the hole are `true + 0x100` (`skycmd` declared at
//! `0x8660`/`0x8674`, measured here at `0x8560`/`0x8574`). Use the rule.
//!
//! ⚠ Do not re-search for menu 612's path or menu 613's `APK102`: neither
//! appears anywhere in the 39 840 bytes, in plain **or** AX.25 bit-shifted form.
//! That is not evidence they are absent — 612's TYPE is an enum whose default
//! *renders* as `WIDE1-1, WIDE2-1`, and 613's `APK102` is almost certainly enum
//! index 0. Both are small enums at their default, which is the same blind spot
//! that hid the first four fields. Find them with a front-panel change.
//!
//! ⚠ `+0x00C`, `+0x00E`, `+0x085`, `+0x087`, `+0x16D` and `+0x16F` are each
//! pinned at **one** value and are owed a second before they go in a table:
//! one index does not settle an enum.
//!
//! ★ **TX rate stores the denominator, not a list position** — `05` reads
//! `1/5`, not the sixth entry. A table built on display order would write this
//! field wrong for every value but one.
//!
//! ⚠ `+0x0B5` is `+0x089 + 44`, the lead byte of status text **record 2**. The
//! obvious reading — that each record carries its own TX rate, and menu 608
//! edited record 2 because record 2 is selected — is **one measurement on one
//! record and is not established.**
//!
//! ⚠ `+0x165` is unidentified and has been misnamed twice: position comment in
//! session 129, status text TX rate in session 131. Both times it was a value
//! that merely fit.
//!
//! ⚠ Use `TM-D710A_manual.pdf` (the A's own, with the full menu table, option
//! lists and factory defaults), **not** the G's. `APRS LOCK` is in the G manual
//! and is **not on this radio's screen**; the radio says `ID TM-D710`,
//! `TY K,0,3,1,0`.
//!
//! ★ And the A manual is not sufficient either: it prints menu 611's interval
//! list with **8** entries and the radio has at least **10**. Three readings
//! (`04`=`3 min`, `05`=`5 min`, `09`=`60 min`) fit only
//! `0.2/0.5/1/2/3/5/10/20/30/60`. Take **defaults** from the manual — those
//! cross-check perfectly — and **lists** from the radio.
//!
//! ## ⚠⚠ RETRACTED: "menu 625 is not in the image" — it is, at `+0x35C`
//!
//! This section claimed menu 625 was absent from every byte the radio serves,
//! because its factory default vector `02 01 01` occurs zero times. **The claim
//! was wrong and the search was right.** `02` was *my* index for `ENTIRE`, taken
//! from the A manual's three-entry list `OFF / HALF / ENTIRE`. The factory byte
//! is `03`, so the radio's list is longer than the manual prints.
//!
//! `03 01 01` hits **once per block, at `+0x35C`, in all five factory copies** —
//! block-unique, exactly like the ten menus the same instrument located.
//!
//! ★★★ The lesson is not about the instrument, which was sound. It is that a
//! default vector is built from **a default (a name) plus a list (an order)**,
//! and on this radio the manual is reliable for the first and demonstrably not
//! for the second — menu 611's interval list is missing entries, and now menu
//! 625's DISPLAY AREA list is too. "Take **defaults** from the manual and
//! **lists** from the radio" was already written down here before this run, and
//! then an index was computed from a manual list anyway. **A vector search that
//! returns zero hits indicts the vector before it indicts the image.**
//!
//! ⚠ Two conclusions rested on the retracted claim and both are withdrawn:
//! that menus 624-627 are non-contiguous (they are contiguous), and that a
//! setting existed which the read plan could not reach (the `0x9C00` probe was
//! still right, but for reasons of its own — see below).
//!
//! ### Located by a front-panel change against a zero noise floor
//!
//! | offset | menu | field | evidence |
//! |---|---|---|---|
//! | `+0x35C` | 625 | DISPLAY AREA | `01` -> `00` set to `OFF`; factory `03` = `ENTIRE` |
//! | `+0x35D` | 625 | AUTO BRIGHTNESS | factory `01` = `ON`, in the unique vector |
//! | `+0x35E` | 625 | CHANGE COLOR | factory `01` = `ON`, in the unique vector |
//! | `+0x360` | 626 | SPEED, DISTANCE | factory `00` = `mi/h mile` |
//! | `+0x361` | 626 | ALTITUDE, RAIN | factory `00` = `feet/inch` |
//! | `+0x362` | 626 | TEMPERATURE | `00` = `°F`, `01` = `°C` — **two values** |
//! | `+0x363` | 627 | POSITION | factory `00` = `dd°mm.mm'` |
//! | `+0x364` | 627 | GRID FORMAT | `00` -> `01` |
//!
//! ⚠ `+0x35F` = `82` is unexplained and sits between 625 and 626. Not named.
//! ⚠ Menu **624** is unlocated. `+0x350` (live `03`, factory `00`) and `+0x351`
//! (`01`) with ten zero bytes after them *look* like RX BEEP / APRS VOICE /
//! SPECIAL CALL, but the manual's RX BEEP default is `ALL` against a factory
//! `00`, so that is a guess and is recorded as one.
//!
//! ## ★★★ Menu 612 at `+0x421`, and why the first attempt measured nothing
//!
//! First attempt: `TYPE` was set to `Others`, and a full re-dump differed from
//! pristine in three bytes, all of them menus 625/626/627. That was written up
//! as "menu 612's TYPE is in none of the 65 168 bytes this radio serves". **It
//! was not a finding.** Asked afterwards to set the menu back, the operator
//! found it *already* on `New N Paradigm` — the radio was not holding the
//! change when the dump ran, and a dump of an unchanged setting shows nothing
//! trivially.
//!
//! ★★★ Every **poke** in this campaign is verified by read-back, on the standing
//! rule that this protocol acknowledges writes that never commit — and then a
//! **front-panel** change was taken on trust. **An operator's change needs the
//! same proof as a harness write: leave the menu, re-enter it, confirm the value
//! held, then dump.**
//!
//! The retest, with that check: `TYPE` = `Relay` **persisted**, and exactly one
//! non-volatile byte moved.
//!
//! | offset | menu | field | values |
//! |---|---|---|---|
//! | `+0x421` | 612 | PACKET PATH TYPE | `00` = `New N Paradigm`, `01` = `Relay` |
//! | `+0x350` | 624 | RX BEEP | `03` = `ALL NEW`, `02` = `MINE` |
//!
//! ⚠ So `Others` really does not persist while `New N Paradigm` and `Relay` do —
//! most likely it requires path strings first. The reversion was the radio
//! refusing an incomplete setting, which is a fact about menu 612 and not noise.
//!
//! `WIDE` genuinely appears nowhere in the image, plain or AX.25 bit-shifted.
//! That search stands; it simply never implied the field was absent, because
//! `WIDE1-1, WIDE2-1` is what enum value `00` *renders as*.
//!
//! ## ★★ Neither half of the A manual is trustworthy alone
//!
//! A default vector needs a **default** (a name) and a **list** (an order), and
//! this radio's manual gets each one wrong somewhere:
//!
//! | menu | manual default | manual list | which was wrong |
//! |---|---|---|---|
//! | 625 DISPLAY AREA | `ENTIRE` ✓ | `OFF/HALF/ENTIRE` -> index 2 ✗ (byte is `03`) | the **list** |
//! | 624 RX BEEP | `ALL` ✗ (factory is `00`) | `OFF/MESSAGE ONLY/MINE/…` -> `MINE` = 2 ✓ | the **default** |
//! | 611 INITIAL INTERVAL | `3 min` ✓ | 8 entries, radio has ≥10 ✗ | the **list** |
//!
//! ★ So "defaults from the manual, lists from the radio" is a **useful bias, not
//! a rule** — 624 is a counter-example in the other direction. Confirm whichever
//! half a conclusion actually rests on.
//!
//! ## ★★★ The same instrument, run forwards: ten menus located (s132)
//!
//! A menu's factory defaults form a byte **string**. Run it against the six
//! blocks: a string that occurs **exactly once per 1152-byte block, at the same
//! offset in all six**, is an anchor no single byte can match. Offsets below
//! are relative to a block base; factory values read from a PM copy.
//!
//! | menu | setting | offset | factory | anchor |
//! |---|---|---|---|---|
//! | 603 WAYPOINT | FORMAT | `+0x015` | `00` = `NMEA` | `00 06 00`, block-unique |
//! | | NAME | `+0x016` | `06` = `6-CHAR` | ″ |
//! | | OUTPUT | `+0x017` | `00` = `ALL` | ″ |
//! | 609 PACKET FILTER | POSITION LIMIT | `+0x166` ⚠ | `00` = `OFF` | `00 3F`, block-unique |
//! | | TYPE | `+0x167` | `3F` = checked all | ″ |
//! | 611 BEACON TX | METHOD | `+0x16D` | `00` = `MANUAL` | `00 04 01 01`, block-unique |
//! | | INITIAL INTERVAL | `+0x16E` | `04` = `3 min` | ″ |
//! | | DECAY | `+0x16F` | `01` = `ON` | ″ |
//! | | PROPORTIONAL PATHING | `+0x170` | `01` = `ON` | ″ |
//! | 614 VOICE ALERT | VOICE ALERT | `+0x1DF` | `00` = `OFF` | `00 0C`, block-unique |
//! | | CTCSS FREQUENCY | `+0x1E0` | `0C` = `100.0 Hz` | ″ |
//! | 623 GROUP FILTERING | MESSAGE | `+0x2F6` | `ALL,QST,CQ,KWD` | literal, unique |
//! | 628 NAVITRA GROUP | GROUP CODE | `+0x367` | `000` | literal, unique |
//!
//! ★ The manual prints `ALL, QST, CQ, KWD` **with spaces** and the radio stores
//! it without. A printed default is a value, not a byte layout.
//!
//! ★ `+0x016` = `06` for `6-CHAR` is the **literal**, not an index — the same
//! shape as status text TX rate storing its denominator.
//!
//! Weaker, and marked so: `+0x1E9` = `1C` = 617 UI CHECK TIME (`1C` occurs
//! twice per block, the other at `+0x3DB`; `+0x1E9` chosen by contiguity with
//! 614), `+0x011` = `01` = 602 GPS BAUD `4800` (the only non-zero byte in
//! `+0x008`-`+0x01B`, but `01` is not a rare value), and `+0x012`/`+0x013`
//! (602 INPUT/OUTPUT) and `+0x366` (628 GROUP MODE) by contiguity alone.
//!
//! ⚠ **All of this is desk evidence.** A block-unique default vector is a much
//! better prediction than a lone byte; it is not a measurement. Its value is a
//! *shared* failure mode: if one poke misses, the instrument is wrong rather
//! than just that offset.
//!
//! ## ★★★ `+0x165`: a hypothesis with an anchor behind it, for once
//!
//! `+0x165` is `00` factory and **`03` live** — the operator moved it — and it
//! sits immediately below the block-unique `00 3F`. Menu 609 has exactly two
//! settings and prints POSITION LIMIT **above** TYPE, so POSITION LIMIT is
//! `+0x166` (`00` in both copies) or `+0x165` (the one that moved).
//!
//! ⚠ `+0x165` has been misnamed twice, both times because a value fit. This
//! claim comes from the `3F` next door instead — and it costs **one screen
//! read** to settle: menu 609, POSITION LIMIT. `OFF` leaves the byte open; a
//! distance names it. No writes.
//!
//! ★ Free and the same shape: `+0x1DF` is `00` factory, `01` live, so menu
//! **614 VOICE ALERT should read `ON`** on this radio. One glance tests the
//! `00 0C` anchor against real data.
//!
//! ⚠ An unexplained recurring `0x11` sits at `+0x07F`, `+0x168`, `+0x1E1`,
//! `+0x1EA`, `+0x435`, `+0x477` — three of them immediately after a field
//! located above. Looks like a per-record tag. Logged, not named.
//!
//! ## s132 at the radio — six fields measured, and the read plan was wrong
//!
//! ★★★ **`read_plan()` is NOT the radio's ceiling.** `0x9C00`, `0xA000`,
//! `0xC000`, `0xE000` and `0xFE00` all answer, each probe followed by a passing
//! control read. [`d710_dump_span`] then took all **25 328 bytes** of
//! `0x9C00`-`0xFEEF` with zero refusals. This is the **third** inherited
//! stopping rule to hide real data here, after `0x7F00`.
//!
//! | region | what | check |
//! |---|---|---|
//! | `0x9C00`-`0xCDFF` | **APRS station list**, 100 × 128 B | `0xCE00-0x9C00 = 100*128` exactly; all 100 slots hold a call sign |
//! | `0xD200`-… | **APRS message list** | `KF0SFW-9`, `CQ`, message text |
//! | `0xFE00`-`0xFE63` | station-list display order | 100 bytes, a **permutation of 0..99** |
//!
//! ⚠ None of it is settings — it is received traffic, and a driver must never
//! write it. But "the whole image" was short by 25 328 bytes, so any claim
//! resting on *absence* from a dump has to be re-checked against this span.
//! Menu 625's `02 01 01` is **not** here either, so 624-627 are non-contiguous
//! rather than out of reach.
//!
//! ### Measured on the radio, two distinct values each
//!
//! | offset | menu | field | values |
//! |---|---|---|---|
//! | `+0x00C` | 601 | DATA BAND | `01` = `B Band`, `03` = `A:RX B:TX` |
//! | `+0x011` | 602 | GPS BAUD RATE | `01` = `4800`, `02` = `9600` |
//! | `+0x016` | 603 | WAYPOINT NAME | `06` = `6-CHAR`, `09` = `9-CHAR` — the **literal** |
//! | `+0x085` | 606 | POSITION AMBIGUITY | `04` = `4-DIGIT`, `02` = `2-DIGIT` |
//! | `+0x087` | 607 | POSITION COMMENT | `09` = `CUSTOM 2`, `06` = `PRIORITY` |
//! | `+0x170` | 611 | PROPORTIONAL PATHING | `01` = `ON`, `00` = `OFF` (DECAY held as control) |
//! | `+0x1E0` | 614 | CTCSS FREQUENCY | `0C` = `100.0`, `08` = `88.5 Hz` |
//! | `+0x1E9` | 617 | UI CHECK TIME | `1C` = `28`, `64` = `100` — **literal seconds** |
//!
//! Every one was predicted from a block-unique default vector before the write.
//! Eight for eight: the instrument in the section above is sound.
//!
//! ## ★★★ A field can be GATED, and a gated field measures nothing
//!
//! Menu 609 `TYPE` read as **nothing selected** while its byte `+0x167` held
//! `3F` — all six bits set — in both the live and factory copies, against a
//! manual that prints the default as `Checked all`. The explanation is neither
//! an inverted mask nor a wrong manual: *"you can't set TYPE if POSITION LIMIT
//! is off"*. **`TYPE` is gated by `POSITION LIMIT`, which is `OFF`.**
//!
//! ⚠ Generalise it. [`poke-confirms-frontpanel-finds`] already says never to
//! *move* a mode selector in the same pass as the fields it gates. This is the
//! other half: **a field may be gated by a selector nobody moved**, and then a
//! screen read of it measures the gate, not the field. Before believing a
//! screen read, ask what upstream setting has to be on for that line to be
//! live.
//!
//!
//! ### Five more, once the gate was opened
//!
//! Poking `+0x166` both named it and un-gated `TYPE`, which is the only way
//! `TYPE` could be measured at all.
//!
//! | offset | menu | field | values |
//! |---|---|---|---|
//! | `+0x00D` | 601 | DATA SPEED | `00` = `1200`, `01` = `9600 bps` |
//! | `+0x00E` | 601 | DCD SENSE | `02` = `IGNORE DCD`, `01` = `BOTH BAND` |
//! | `+0x166` | 609 | POSITION LIMIT | `00` = `OFF`, `01` = `10` — an index, not the literal |
//! | `+0x167` | 609 | PACKET FILTER TYPE | a **6-bit mask**, mapped below |
//! | `+0x16F` | 611 | DECAY ALGORITHM | `01` = `ON`, `00` = `OFF` |
//!
//! ## ★★★ The packet-filter mask: a list order and a bit order, both hidden
//!
//! `+0x167` is a six-bit mask, and **neither half of its encoding is in the
//! manual.** The manual prints the six types in a row — WEATHER, DIGI, MOBILE,
//! OBJECT, NAVITRA, OTHERS — and the radio lays them out as a 2×3 grid that
//! reads row-major in exactly that order, so the *printed order is right*. The
//! packing is not what it implies:
//!
//! | bit | 5 | 4 | 3 | 2 | 1 | 0 |
//! |---|---|---|---|---|---|---|
//! | | Weather | Mobile | Navitra | Digi | Object | Others |
//!
//! ★ Read the grid **down the left column then down the right** — Weather,
//! Mobile, Navitra, Digi, Object, Others — and pack that list **MSB-first**.
//! So the list order is *column*-major while the display is row-major, and the
//! bits run high-to-low.
//!
//! Measured, not fitted: `01` marked Others, `04` marked Digi (which killed the
//! obvious "printed list reversed" reading — it predicts Object), and `2A` was
//! then written as a three-bit discriminator whose three rival hypotheses gave
//! three disjoint answers. It marked Weather, Navitra and Object, as this table
//! predicts. Bit 4 = Mobile is the single assignment left once the other five
//! are pinned.
//!
//! ⚠⚠ `3F` — the factory default, all six bits — is **invariant under every one
//! of those orderings** and could not have caught any of it. A mask at
//! all-set is the bitmask version of [`an-anchored-index-catches-a-bad-list`].
//!
//! ⚠ `+0x165` is **not** POSITION LIMIT — menu 609 read `OFF` while `+0x165`
//! held `03`, and `+0x166` then took the role. That is the **third** hypothesis
//! for this byte to die (position comment s129, status text TX rate s131,
//! position limit s132). It is the cheapest kind of failure — a screen read, no
//! writes — and it is still a failure. Leave `+0x165` alone until a front-panel
//! change moves it.
//!
//! ## ★★★ s133: the measurements are WIRED, and what is still held back
//!
//! Everything above was a doc comment until now — the shipped schema was still
//! the 35-field, zero-APRS one this radio is the cautionary tale for.
//! `scratchpad/kenwood_tmd710/APRS-MEASURED.md` is the sheet,
//! `gen_tmd710_image.py` emits [`super::kenwood_tmd710::aprs`]'s table and the
//! profile schema from that one parse, and the form is now **57 fields: 35 over
//! `MU` and 22 in the image**.
//!
//! ★ The emit rule that decided which of the ~45 located settings ship: a row
//! goes in only when **every index of its list is anchored** — measured on the
//! radio, the factory default confirmed against the A manual, or the single
//! remaining printed entry. That bar is set by this radio's own manual, which
//! has printed a **short** list twice (611's intervals, 625's display area), so
//! "the rest of the manual's list, in order" is not evidence here. It holds back
//! eleven located fields, each with a named check: menu 601 TX DELAY (indices
//! 4-7), 609 POSITION LIMIT, 611 INITIAL INTERVAL, 612 PACKET PATH, 624 RX BEEP
//! (the order of `Off`/`Message only`), 625 DISPLAY AREA, and the text fields
//! whose padding is unmeasured.
//!
//! ★ **19 of 19 checkable offsets cross-check clean** against the manual's
//! factory defaults in the five PM copies, including the five identifying
//! non-zero ones. That validated the whole emit set at the desk, for free.
//!
//! ⚠ Two things about the driver are **not** hardware-proven and are ladder
//! step 5: a profile's worth of fields patched in one go, and **entering program
//! mode after an `MU` exchange on the same open port** — the settings read now
//! does both in one session and nobody has watched the radio do it.
//!
//! ★ The mechanical version of the census gate is now in `radios/wiring.rs`:
//! a model seeded `aprs_capable: true` whose settings schema has no APRS field
//! fails the build. On its first run it found a **second** instance — the Icom
//! ID-52, 173 fields, a GPS section and no APRS/D-PRS settings at all. Listed as
//! a known gap so it stays greppable and a new radio still cannot slip through.
//!
//! ## s133 at the radio — ladder step 5 PASSED, nine more fields measured
//!
//! ★★★ **The two-transport settings path works.** `read_settings` does `MU`
//! then `0M PROGRAM` on one open port and all 31 image fields decode;
//! `write_settings` patched one field from each transport, `verified=true`, one
//! narrow write to `0x8462`, and Tim confirmed **Menu 501 DISPLAY BRIGHTNESS**
//! and **Menu 626 TEMPERATURE** on the radio's own screens. The restore left
//! both transports byte-identical.
//!
//! ⚠⚠ **A live command sent immediately after `E` draws SILENCE.** Not the `?`
//! that [`super::kenwood_tmd710::ask_settling`] absorbs — nothing at all, and it
//! killed the first settings write. [`d710_settling_after_program_mode`]
//! separated the two candidate causes: with a long enough pause the **first**
//! command is answered, so the radio needs *time* and is not discarding a
//! command. Threshold measured between 100 ms (fails) and 250 ms (works);
//! `ProgramMode::exit` now waits 500 ms, in the transition rather than at the
//! call sites.
//!
//! ⚠ Once in five poke rounds the exit ack came back as `F6 06 0D` — a leftover
//! byte in front of it. A full dump proved every written byte had committed, so
//! rejecting that reply turns a **successful** write into a reported failure,
//! which is the error that makes an operator run the write again. The ack is now
//! accepted anywhere in the three-byte window, and refused only when absent.
//!
//! ### ★★★ This manual is wrong about LISTS three different ways
//!
//! Five poke rounds, each read off the front panel:
//!
//! | menu | the manual prints | the radio has |
//! |---|---|---|
//! | 611 INITIAL INTERVAL | 8 entries | **10** — `2 min` and `60 min` are missing |
//! | 625 DISPLAY AREA | `OFF/HALF/ENTIRE`, default `ENTIRE` | **4** entries; index 3 is `ENTIRE ALWAYS` and that is what it ships on |
//! | 624 RX BEEP | `OFF/MESSAGE ONLY/MINE/ALL NEW/ALL` | **reversed** (see below) |
//! | 602 INPUT | `…/WEATHER(Davis)/WEATHER(PeetBros)` | **swapped**: 2 is PeetBros, 3 is Davis |
//!
//! ★★★ So three distinct failure modes — a list too **short**, a list with the
//! wrong **labels**, and a list **permuted** — and the fourth (601 TX DELAY,
//! 5 of 8 indices measured each at its printed position) came out exactly right.
//! There is no way to tell which kind you have without measuring, and *agreeing
//! with the manual at one index is not a signal*: 624's index 2 = MINE matched
//! and the list was reversed around it, because MINE is the middle of an
//! odd-length run. See [`an-anchored-index-catches-a-bad-list`].
//!
//! ### ⚠⚠ Menu 624 RX BEEP is HELD, on a contradiction
//!
//! `+0x350` measured `00`=ALL, `01`=ALL NEW, `02`=MINE, `03`=MESSAGE ONLY,
//! `04`=ALL. **Two indices cannot be one entry.** Every reading but index 4 fits
//! the manual's list reversed — `ALL/ALL NEW/MINE/MESSAGE ONLY/OFF` — under
//! which index 4 is `OFF`; and index 4 is the one reading taken *without* first
//! leaving and re-entering the menu, which is the discipline that already caught
//! a stale front-panel read on menu 612. Re-poke `04` and read it after leaving
//! the menu. Do not ship this field until then.
//!
//! ### Research, re-run for this substrate (asked, and checked rather than recalled)
//!
//! Nobody has published this map. CHIRP's `tmd710.py` is on disk: it maps
//! channels, names and the `0x0200` PM config block, its settings groups are
//! Display / Audio / Aux / TX-RX / Memory / PF Keys / VFO / Band Masks /
//! Repeater / DTMF / Sky Command, and **neither the D710 nor the D710G class
//! maps one byte at `0x8100`+**. LA3QMA's command repo — the source this
//! project already uses for `MU` — documents no APRS/TNC settings command;
//! `CS` ("set/read the callsign") was the one candidate and **this radio
//! answers it `?`**. No MCP-2A file-format work is published either.
//!
//! ⚠ MCP-2A as a *measuring instrument* was offered and **declined** — the
//! cable has to be re-attached to a VM for every pass, which is slower than
//! poking. Do not re-offer it.
//!
//! ## s133: hardware ladder step 4 PASSED — the ladder is complete
//!
//! [`d710_band_probe`] put a channel at **each edge of the seeded coverage**
//! through the shipped encoder into a scratch slot, read it back, and cleared
//! it. All seven inside landed — `118.000`, `144.000`, `148.000`, `224.840`
//! (receive-only, the 220 gap), `430.000`, `450.000`, `523.995` — and both
//! outside were **refused by the radio itself**: `117.995` and `524.000`.
//!
//! ★ The negative control had to be fixed to mean anything. The first run used
//! `117.999`, which the *encoder* rejected for not sitting on a tuning step —
//! a pass that tested the wrong rule. `117.995` is step-aligned, so its refusal
//! comes from the band edge and nothing else.
//!
//! ★ Non-destructive by design: step 3 already proved the whole-codeplug
//! bookkeeping, and what it could *not* prove is that the encoder's own output
//! is accepted at the edges, because Tim's 39 memories sit nowhere near them.
//! The probe writes one slot that was empty as-found and clears it each time.
//!
//! ⚠ This is also what pins `rx_bands` to the 1350-point refusal sweep that
//! measured it. Edit the seed row and a frequency the radio was measured to
//! accept starts becoming a **silently empty memory slot**.
//!
//! ## ⚠ There are no assignable zones on this radio, and that is not a gap
//!
//! Menu **203 GROUP LINK** takes "up to 10 digits (0~9)" — a scan *sequence*
//! over ten fixed groups — and a memory's group is decided by its own slot
//! number. MCP-2A can "view" and "name" groups, not populate them. So
//! `zones_supported: false` is correct and there is nothing to implement.
//! ★ Two group-*adjacent* things do exist and are **not** done: the ten group
//! **names**, and menu 203 itself. Both are settings, neither is located.
//!
//! ## The radio was returned to pristine
//!
//! `d710_restore_aprs_block` from `progfull-71022.bin`, then a full re-dump:
//! **5 bytes differ, all in the known volatile operating-state set at `0x0216`,
//! `0x0222`, `0x0224`, `0x0228`, `0x022E`, and 0 differences inside the APRS
//! block.**

use serialport::SerialPort;
use std::time::{Duration, Instant};

/// The bare, parameter-less forms. See the module doc: this list *is* the
/// safety argument, so it is written out rather than built.
const QUERIES: &[&str] = &["ID", "TY", "AI", "MU", "MS", "FV"];

/// Rates the PC port offers (menu 519 on this family). CHIRP's driver assumes
/// 9600; AG7GN's CLI defaults to 57600. Neither is evidence about *this* radio,
/// so all four get tried.
const RATES: &[u32] = &[9600, 19200, 38400, 57600];

fn port_path() -> String {
    std::env::var("D710_PORT")
        .expect("set D710_PORT to the cable's /dev/cu.* path (ls /dev/cu.*)")
}

/// Open with no flow control.
///
/// ⚠ The rate is **not** verified by reading it back: `baud_rate()` echoes the
/// value that was set, on some adapters even when the hardware ignored it, so it
/// proves nothing (see the `verify-hardware-claims-not-reports` note). Here that
/// does not matter — the reply is ASCII, so a wrong rate produces visible
/// garbage rather than a plausible-looking answer. That is the check.
fn open(port: &str, rate: u32) -> Result<Box<dyn SerialPort>, String> {
    serialport::new(port, rate)
        .data_bits(serialport::DataBits::Eight)
        .parity(serialport::Parity::None)
        .stop_bits(serialport::StopBits::One)
        .flow_control(serialport::FlowControl::None)
        .timeout(Duration::from_millis(700))
        .open()
        .map_err(|e| format!("could not open {port} at {rate}: {e}"))
}

/// Send one command and read the reply up to its `\r`.
///
/// Returns the raw bytes as well as the lossy string: at a wrong baud rate the
/// bytes are the interesting half, and a reply that is not valid UTF-8 is itself
/// the finding.
fn ask(p: &mut dyn SerialPort, cmd: &str) -> Result<(String, Vec<u8>), String> {
    let _ = p.clear(serialport::ClearBuffer::All);
    p.write_all(format!("{cmd}\r").as_bytes())
        .map_err(|e| format!("write {cmd}: {e}"))?;
    p.flush().map_err(|e| format!("flush {cmd}: {e}"))?;

    let mut raw = Vec::new();
    let deadline = Instant::now() + Duration::from_millis(1500);
    let mut byte = [0u8; 1];
    while Instant::now() < deadline {
        match p.read(&mut byte) {
            Ok(0) => continue,
            Ok(_) => {
                if byte[0] == b'\r' {
                    break;
                }
                raw.push(byte[0]);
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => break,
            Err(e) => return Err(format!("read after {cmd}: {e}")),
        }
    }
    Ok((String::from_utf8_lossy(&raw).into_owned(), raw))
}

/// Sweep the four PC-port rates asking `ID`, and print what comes back.
///
/// A reply containing `TM-D710` at exactly one rate settles both the rate and
/// the model in one pass. **Silence at every rate is the RT Systems cable
/// question**, not a protocol question: those cables carry FTDI chips programmed
/// with RT Systems' own USB VID/PID. If nothing enumerated as `/dev/cu.*` at
/// all, this test cannot even start, which is the same answer arriving earlier.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_find_the_radio() {
    let path = port_path();
    println!("\n=== TM-D710 rate sweep on {path} ===\n");
    let mut found = Vec::new();
    for &rate in RATES {
        match open(&path, rate) {
            Err(e) => println!("{rate:>6}: {e}"),
            Ok(mut p) => match ask(&mut *p, "ID") {
                Err(e) => println!("{rate:>6}: {e}"),
                Ok((_, raw)) if raw.is_empty() => println!("{rate:>6}: (silence)"),
                Ok((text, raw)) => {
                    println!("{rate:>6}: {text:?}  raw={raw:02x?}");
                    if text.contains("TM-D") || text.contains("TM-V") {
                        found.push((rate, text));
                    }
                }
            },
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    println!("\n--- radio answered at: {found:?}\n");
    assert!(
        !found.is_empty(),
        "no rate produced an ID reply naming a Kenwood. Before reading anything into this: is \
         the cable in the COM port on the rear of the OPERATION PANEL — not the main unit, \
         which is where the G's is — and does the port enumerate at all? An RT Systems cable's \
         FTDI carries their own VID/PID and may not bind a driver here."
    );
}

/// Capture the transcript Phase 2 will be built against: identity, the whole
/// menu line, and the first memories the radio already holds.
///
/// Writes `scratchpad/kenwood_tmd710/capture-<stamp>.txt` — gitignored, and the
/// anchor every later claim gets checked against.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_capture() {
    let path = port_path();
    let rate: u32 = std::env::var("D710_BAUD")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(9600);
    let mut p = open(&path, rate).expect("open");

    let mut log = String::new();
    log.push_str(&format!("# TM-D710 capture — {path} @ {rate} baud\n"));

    for cmd in QUERIES {
        let (text, raw) = ask(&mut *p, cmd).expect("query");
        println!("{cmd:>6} -> {text}");
        log.push_str(&format!("{cmd}\t{text}\traw={raw:02x?}\n"));
    }

    // The first ten memories, both record and name. Ten is enough to see the
    // field shape and to spot an empty slot's encoding without a long session.
    for ch in 0..10 {
        for cmd in [format!("ME {ch:03}"), format!("MN {ch:03}")] {
            let (text, _) = ask(&mut *p, &cmd).expect("memory query");
            println!("{cmd:>7} -> {text}");
            log.push_str(&format!("{cmd}\t{text}\n"));
        }
    }

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let out = format!("../scratchpad/kenwood_tmd710/capture-{stamp}.txt");
    std::fs::write(&out, &log).expect("write transcript");
    println!("\n--- wrote {out}\n");
}

/// Read `MU` alone and append it to `scratchpad/kenwood_tmd710/mu-log.txt`,
/// labelled with `D710_LABEL`.
///
/// The unit of work for Phase 4: **one** menu item changed on the front panel
/// between two runs, so every field that moves can be attributed to it. Two
/// controls that both go `0 -> 1` in the same pass cannot be told apart, and
/// attributing them by position is how a previous radio shipped two exactly
/// swapped fields.
///
/// The first run of all is the noise floor — read twice with nothing changed.
/// If any field moves on its own, every later attribution is worthless, so this
/// gets established before a single value is read into.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_mu() {
    let path = port_path();
    let rate: u32 = std::env::var("D710_BAUD")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(57600);
    let label = std::env::var("D710_LABEL").unwrap_or_else(|_| "unlabelled".into());
    let mut p = open(&path, rate).expect("open");

    // ⚠ The first command after opening can draw a bare `?`: the rate sweep left
    // the radio's parser mid-garbage and it answered the next line with an
    // error. Ask twice and keep the second — and note that a real driver will
    // need the same retry rather than treating one `?` as a refusal.
    let _ = ask(&mut *p, "ID");
    let (text, _) = ask(&mut *p, "MU").expect("MU");

    let fields: Vec<&str> = text.trim_start_matches("MU ").split(',').collect();
    println!("\n{label}: {} fields\n{text}\n", fields.len());
    for (i, f) in fields.iter().enumerate() {
        print!("p{}={} ", i + 1, f);
    }
    println!();

    let log = "../scratchpad/kenwood_tmd710/mu-log.txt";
    let mut all = std::fs::read_to_string(log).unwrap_or_default();
    all.push_str(&format!("{label}\t{text}\n"));
    std::fs::write(log, all).expect("write mu log");
}

/// Read every memory slot and record three things Phase 2 cannot be written
/// without: the **full transcript** (its re-emit is the gate), how an **empty**
/// slot answers, and how long 1000 round trips actually take.
///
/// Needs nobody at the radio — just the cable — so it costs no operator time.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_dump_memories() {
    let path = port_path();
    let rate: u32 = std::env::var("D710_BAUD")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(57600);
    let mut p = open(&path, rate).expect("open");
    let _ = ask(&mut *p, "ID");

    let started = Instant::now();
    let mut log = String::new();
    let (mut populated, mut empty, mut other) = (0usize, 0usize, Vec::new());

    for ch in 0..1000 {
        let (text, _) = ask(&mut *p, &format!("ME {ch:03}")).expect("ME");
        if text.starts_with("ME ") {
            populated += 1;
            let (name, _) = ask(&mut *p, &format!("MN {ch:03}")).expect("MN");
            log.push_str(&format!("{text}\n{name}\n"));
        } else if text == "N" {
            empty += 1;
        } else {
            other.push((ch, text.clone()));
            log.push_str(&format!("# ch {ch}: unexpected reply {text:?}\n"));
        }
    }

    let elapsed = started.elapsed();
    println!("\n=== {populated} populated, {empty} empty, {} other", other.len());
    for (ch, t) in other.iter().take(10) {
        println!("    ch {ch}: {t:?}");
    }
    println!(
        "=== {:.1}s for {} round trips ({:.0} ms each)\n",
        elapsed.as_secs_f64(),
        1000 + populated,
        elapsed.as_millis() as f64 / (1000 + populated) as f64
    );

    std::fs::write("../scratchpad/kenwood_tmd710/memories.txt", &log).expect("write");
}

/// Read a named list of slots and print the `ME` and `MN` lines verbatim.
///
/// Read-only, and deliberately **not** `d710_dump_memories`: that one rewrites
/// `scratchpad/kenwood_tmd710/memories.txt`, which is the restore file holding
/// the radio's as-found state. Running it while a campaign has test values in
/// the radio would overwrite the only copy of what to put back.
///
/// `D710_SLOTS=500,501,502,503`
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_read_slots() {
    let slots: Vec<u16> = std::env::var("D710_SLOTS")
        .expect("set D710_SLOTS to a comma-separated list, e.g. 500,501,502,503")
        .split(',')
        .map(|s| s.trim().parse().expect("slot number"))
        .collect();

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    println!();
    for slot in slots {
        let (me, _) = ask(&mut *p, &format!("ME {slot:03}")).expect("ME");
        if me == crate::radios::kenwood_tmd710::memory::EMPTY_REPLY {
            println!("{slot:03}  (empty)");
            continue;
        }
        let (mn, _) = ask(&mut *p, &format!("MN {slot:03}")).expect("MN");
        println!("{me}\n{mn}");
    }
    println!();
}

/// ★ **`0M PROGRAM` mode — the radio's OTHER transport, and where APRS lives.**
///
/// `MU` carries 42 menu parameters and stops at the 500-series. The TM-D710's
/// APRS and TNC settings are the **600-series menus**, and there is no `MU`
/// parameter for any of them — which is why a settings read built on `MU` alone
/// comes back with no APRS at all. On an APRS radio that is most of the point of
/// the thing missing.
///
/// MCP-2A does not use `MU`. It puts the radio into a block-transfer mode and
/// reads a **memory image**, so this radio is not purely live-mode after all:
/// it has a second transport, and everything `MU` cannot reach lives in there.
///
/// ```text
/// "0M PROGRAM\r"          -> "0M\r"        the display shows PROG MCP
/// R <addr:2 BE> <len:1>   -> W <addr:2> <len:1> <data...>   (len 0 = 256)
///                            then the host sends 06 and the radio answers 06
/// "E"                     -> 06 0D 00      back to normal
/// ```
///
/// ## ★ The handshake is the whole trick
///
/// The first three attempts at this all showed the same shape — the first `R`
/// after entering the mode returned a block and every one after it timed out —
/// which read like a refusal and was not. **The host must acknowledge each
/// block with `0x06`, and the radio acknowledges that back**, so a reader that
/// skips it is left holding a stream one byte out of step. The giveaway was a
/// header that came back `06 57 00 00`: a status byte, then `W`, then the
/// address. Published notes for this mode do not mention it.
///
/// ## This one is read-only and it still changes the radio's state
///
/// Nothing here writes a byte of configuration. But entering the mode puts the
/// radio into `PROG MCP` on its own display, and **leaving it there strands the
/// operator** until they power-cycle. So the exit is not on the happy path: the
/// dump runs inside a closure and `E` is sent afterwards either way.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_program_mode_dump() {
    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    let id = ask(&mut *p, "ID").expect("ID").0;
    assert!(id.contains("TM-D710"), "not a TM-D710: {id:?}");

    let entered = ask(&mut *p, "0M PROGRAM").expect("enter program mode").0;
    println!("\n0M PROGRAM -> {entered:?}");
    assert!(entered.starts_with("0M"), "the radio refused program mode: {entered:?}");

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut image: Vec<u8> = Vec::new();
        let mut addr: u32 = 0;
        while addr < 0x1_0000 {
            match read_block(&mut *p, addr as u16, 0) {
                Ok(data) => {
                    let n = data.len();
                    image.extend_from_slice(&data);
                    addr += n as u32;
                }
                Err(e) => {
                    println!("stopped at 0x{addr:04X}: {e}");
                    break;
                }
            }
        }
        image
    }));

    // ⚠ Always. See the doc comment.
    let _ = p.write_all(b"E");
    let _ = p.flush();
    std::thread::sleep(Duration::from_millis(300));
    let mut ack = [0u8; 3];
    let _ = read_exact_timeout(&mut *p, &mut ack);
    println!("E -> {ack:02X?}");

    let image = result.expect("the dump panicked; the radio was still taken out of program mode");
    println!("=== {} bytes ({:.1} KiB)", image.len(), image.len() as f64 / 1024.0);
    assert!(image.len() > 256, "program mode gave back only {} bytes", image.len());

    let out = format!("../scratchpad/kenwood_tmd710/progmode-{}.bin", std::process::id());
    std::fs::write(&out, &image).expect("write");
    println!("--- saved {out}\n");
}

/// Raw stream capture — no framing, no interpretation.
///
/// The first full dump came back drifting **one byte per block**: the same
/// content, sliding. That is a reader bug, not radio data, and guessing at it
/// costs more than looking. This sends three small requests and prints every
/// byte that comes back with a gap-based split, so the actual framing is
/// visible rather than inferred.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_program_mode_raw() {
    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));
    assert!(ask(&mut *p, "0M PROGRAM").expect("enter").0.starts_with("0M"));

    // Drain whatever is in flight, then send one request and read everything
    // that arrives until the line goes quiet.
    let drain = |p: &mut dyn SerialPort, label: &str, req: &[u8]| {
        let _ = p.clear(serialport::ClearBuffer::Input);
        let _ = p.write_all(req);
        let _ = p.flush();
        let mut got = Vec::new();
        let deadline = Instant::now() + Duration::from_millis(900);
        let mut b = [0u8; 1];
        while Instant::now() < deadline {
            match p.read(&mut b) {
                Ok(1) => got.push(b[0]),
                _ => {
                    if !got.is_empty() {
                        break;
                    }
                }
            }
        }
        println!("  {label}: sent {req:02X?}\n      got {got:02X?}");
        got
    };

    // ★ Address byte order. The 256-byte block at 0x0000 has `00 00 30 30` at
    // offset 0x10, so whichever request returns those is the right way round —
    // and 0x0000 itself cannot answer it, which is exactly what let the first
    // dump walk one byte per block instead of 256.
    drain(&mut *p, "hi-first 0x0010", &[b'R', 0x00, 0x10, 0x10]);
    drain(&mut *p, "  ack          ", &[0x06]);
    drain(&mut *p, "lo-first 0x0010", &[b'R', 0x10, 0x00, 0x10]);
    drain(&mut *p, "  ack          ", &[0x06]);

    let _ = p.write_all(b"E");
    let _ = p.flush();
    std::thread::sleep(Duration::from_millis(300));
    let mut ack = [0u8; 3];
    let _ = read_exact_timeout(&mut *p, &mut ack);
    println!("  E -> {ack:02X?}\n");
}

/// One block, with the acknowledgement the radio waits for.
///
/// `len` of 0 means 256 bytes, which is what the radio's own header uses.
fn read_block(p: &mut dyn SerialPort, addr: u16, len: u8) -> Result<Vec<u8>, String> {
    // ⚠ BIG-endian, high byte first. The published note for this mode says
    // little-endian, and 0x0000 — the only address anyone checks first — reads
    // the same either way, so the error survives. It cost this driver a 64 KiB
    // dump that drifted exactly one byte per block: stepping to 0x0100 sent
    // `00 01`, which the radio read as 0x0001.
    let req = [b'R', (addr >> 8) as u8, (addr & 0xFF) as u8, len];
    p.write_all(&req).map_err(|e| e.to_string())?;
    p.flush().map_err(|e| e.to_string())?;

    let mut head = [0u8; 4];
    read_exact_timeout(p, &mut head)?;
    if head[0] != b'W' {
        return Err(format!("expected a W header, got {head:02X?}"));
    }
    let n = if head[3] == 0 { 256 } else { head[3] as usize };
    let mut data = vec![0u8; n];
    read_exact_timeout(p, &mut data)?;

    // ★ The handshake. Without it the next request is never answered.
    p.write_all(&[0x06]).map_err(|e| e.to_string())?;
    p.flush().map_err(|e| e.to_string())?;
    let mut status = [0u8; 1];
    read_exact_timeout(p, &mut status)?;
    if status[0] != 0x06 {
        return Err(format!("the radio answered the ack with {:02X}", status[0]));
    }
    Ok(data)
}

/// Why the second block read in a session never answers.
///
/// Both earlier probes show the same shape: the **first** `R` after entering
/// program mode returns a block, and every one after it times out. That is not
/// an addressing problem — it happened at four different addresses — so the
/// question is what the radio is waiting for between blocks. The obvious
/// candidate is the `0x06` the radio itself sends to acknowledge a write: a
/// host that never acknowledges a block may simply be left holding one.
///
/// Also settles the address byte order as a side effect, which the first dump
/// could not: it read `0x0000`, where both orders are the same two bytes.
/// Offset `0x10` of that block is `00 00 30 30`, so whichever request returns
/// those is the right way round.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_program_mode_handshake() {
    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));
    assert!(ask(&mut *p, "0M PROGRAM").expect("enter").0.starts_with("0M"));

    fn one(p: &mut dyn SerialPort, req: [u8; 4], ack_after: bool) -> String {
        let _ = p.write_all(&req);
        let _ = p.flush();
        let mut head = [0u8; 4];
        if read_exact_timeout(p, &mut head).is_err() {
            return "no reply".into();
        }
        let len = if head[3] == 0 { 256 } else { head[3] as usize };
        let mut data = vec![0u8; len];
        let body = match read_exact_timeout(p, &mut data) {
            Ok(()) => format!("{:02X?}", &data[..len.min(4)]),
            Err(e) => format!("(short: {e})"),
        };
        if ack_after {
            let _ = p.write_all(&[0x06]);
            let _ = p.flush();
        }
        format!("head {head:02X?} data {body}")
    }

    // Four in a row, acknowledging each. If the ACK is what was missing, all
    // four answer where previously only the first did.
    println!();
    for (i, addr) in [0x0000u16, 0x0000, 0x0010, 0x0020].iter().enumerate() {
        let req = [b'R', (addr & 0xFF) as u8, (addr >> 8) as u8, 0x04];
        println!("  {i}: LE 0x{addr:04X} (sent {req:02X?}) -> {}", one(&mut *p, req, true));
    }
    let req = [b'R', 0x00, 0x10, 0x04];
    println!("  BE 0x0010 (sent {req:02X?}) -> {}", one(&mut *p, req, true));

    let _ = p.write_all(b"E");
    let _ = p.flush();
    std::thread::sleep(Duration::from_millis(300));
    let mut ack = [0u8; 3];
    let _ = read_exact_timeout(&mut *p, &mut ack);
    println!("E -> {ack:02X?}\n");
}

/// Read exactly `buf.len()` bytes, or give up. Block transfers are binary and
/// fixed-length, so the `\r`-terminated [`ask`] cannot be used for them.
fn read_exact_timeout(p: &mut dyn SerialPort, buf: &mut [u8]) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_millis(2000);
    let mut got = 0;
    while got < buf.len() {
        if Instant::now() > deadline {
            return Err(format!("timed out after {got} of {} bytes", buf.len()));
        }
        match p.read(&mut buf[got..]) {
            Ok(0) => continue,
            Ok(n) => got += n,
            Err(ref e) if e.kind() == std::io::ErrorKind::TimedOut => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

// ⚠ Everything below WRITES to the radio. Above this line nothing does.
// The safety net is that `memories.txt` and `mu-log.txt` hold the radio's
// entire state as it was found, so `d710_restore` can put any of it back.

/// **Hardware ladder step 1 — identity write.** Read a memory, write the
/// identical line back, read it again, and require that nothing moved.
///
/// Proves the write path with nothing at risk: the radio ends holding exactly
/// what it already held. It does **not** prove there is no checksum — an
/// identical line carries any digest along unchanged — but on an ASCII protocol
/// with no commit step there is nothing for a checksum to live in. Step 2 is
/// the real test.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_identity_write() {
    use crate::radios::kenwood_tmd710::{memory::Memory, write_memory};
    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    let slot: u16 = std::env::var("D710_SLOT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    let before = ask(&mut *p, &format!("ME {slot:03}")).expect("read").0;
    println!("\nbefore: {before}");
    let m = Memory::parse(&before).expect("parse");

    write_memory(&mut *p, &m).expect("identity write");
    let after = ask(&mut *p, &format!("ME {slot:03}")).expect("re-read").0;
    println!("after:  {after}\n");
    assert_eq!(after, before, "an identity write changed the slot");
    println!("--- identity write clean on slot {slot:03}\n");
}

/// **Ladder step 2, and the measurement instrument.** Write one memory built
/// from `D710_LINE`, verified by read-back.
///
/// Used to put a known tone index into an empty slot so the operator can read
/// the tone off the radio's own screen — the half no cable can answer.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_write_memory() {
    use crate::radios::kenwood_tmd710::{memory::Memory, write_memory, write_name};
    let line = std::env::var("D710_LINE").expect("set D710_LINE to a full ME line");
    let m = Memory::parse(&line).expect("D710_LINE does not parse");

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    let was = ask(&mut *p, &format!("ME {:03}", m.slot)).expect("read").0;
    println!("\nslot {:03} was: {was}", m.slot);
    write_memory(&mut *p, &m).expect("write");
    println!("slot {:03} now: {}", m.slot, m.to_line());

    if let Ok(name) = std::env::var("D710_NAME") {
        let n = crate::radios::kenwood_tmd710::memory::MemoryName {
            slot: m.slot,
            text: name,
        };
        write_name(&mut *p, &n).expect("name");
        println!("name: {}", n.to_line());
    }
    println!();
}

/// Change **one** menu parameter and prove only that one moved.
///
/// `D710_P` is 1-based (`p1`…`p42`), `D710_VALUE` the new value. The line is
/// built from a `MU` read taken moments earlier, never from a remembered one:
/// this command writes all 42 at once.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_set_menu() {
    use crate::radios::kenwood_tmd710::{memory::Menu, write_menu};
    let field: usize = std::env::var("D710_P")
        .expect("set D710_P to the 1-based menu parameter")
        .parse()
        .expect("D710_P");
    let value = std::env::var("D710_VALUE").expect("set D710_VALUE");

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    let before = Menu::parse(&ask(&mut *p, "MU").expect("MU").0).expect("parse");
    let wanted = before.with_field(field, &value).expect("with_field");
    println!("\np{field}: {:?} -> {:?}", before.field(field).unwrap(), value);

    let failed = write_menu(&mut *p, &wanted).expect("write");
    let after = Menu::parse(&ask(&mut *p, "MU").expect("MU").0).expect("parse");
    let moved = before.diff(&after);

    println!("moved: {moved:?}");
    if !failed.is_empty() {
        println!("⚠ did not take: {failed:?}");
    }
    assert_eq!(
        moved.len(),
        1,
        "expected exactly one field to move; a second means the line shifted"
    );
    assert_eq!(moved[0].0, field, "the wrong field moved");
    println!();
}

/// Sweep one `ME` field through every value its width allows and record which
/// ones the radio takes.
///
/// ## Why this works, and why it is the cheapest instrument here
///
/// The TM-D710 **validates a write and refuses it whole** — a rejected line
/// leaves the slot exactly as it was. So acceptance is a measurement, and the
/// first refused value is the size of the enum behind the field. That is how
/// fields 9-11 were settled as indices with lengths 42 and 104 (see
/// `kenwood_tmd710::tone`) without anyone reading the radio's screen.
///
/// It measures a **range**, never a meaning. Knowing field 13 accepts `0`, `1`
/// and `2` does not say which is AM; that still takes the manual, a cross-check
/// against real memories, or the radio's own display.
///
/// `D710_SLOT=504 D710_FIELDS=3,4,13,16` — 1-based, counting the slot number as
/// field 1, the way the module doc numbers them. Text in, text out: the base
/// line is substituted as **characters**, so a value `Memory::parse` would
/// refuse (an unknown shift, say) still reaches the radio, which is the whole
/// point.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_field_bounds() {
    let slot: u16 = std::env::var("D710_SLOT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(504);
    let fields: Vec<usize> = std::env::var("D710_FIELDS")
        .unwrap_or_else(|_| "3,4,5,6,7,8,13,15,16".into())
        .split(',')
        .map(|s| s.trim().parse().expect("field number"))
        .collect();

    let captured = std::fs::read_to_string("../scratchpad/kenwood_tmd710/memories.txt")
        .expect("no captured memories — refusing to probe without the as-found copy");
    assert!(
        !captured.contains(&format!("ME {slot:03},")),
        "slot {slot:03} held a memory when the radio was first read; probe an empty one"
    );

    // Everything off and zero, so a refusal is the field under test and not a
    // combination. Widths are the radio's — see the `memory` module doc.
    //
    // ⚠ The base is not neutral for every field, and the first sweep proved it:
    // field 3 accepted only the tuning steps that divide **this** frequency
    // evenly, and fields 4 and 15 are constrained by the TX frequency in field
    // 14. So `D710_BASE` overrides the whole line (minus the slot) — measuring
    // a field means choosing a base that lets it move.
    let base: Vec<String> = format!(
        "{slot:03},{}",
        std::env::var("D710_BASE")
            .unwrap_or_else(|_| "0146520000,0,0,0,0,0,0,00,00,000,00000000,0,0000000000,0,0".into())
    )
    .split(',')
    .map(str::to_string)
    .collect();
    assert_eq!(base.len(), 16, "D710_BASE must be the 15 fields after the slot");

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    println!();
    for f in fields {
        let width = base[f - 1].len();
        let limit = 10usize.pow(width as u32);
        // A wide field cannot be swept — field 12 is eight digits — so an
        // explicit candidate list stands in for the range.
        let candidates: Vec<usize> = match std::env::var("D710_VALUES") {
            Ok(list) => list
                .split(',')
                .map(|v| v.trim().parse().expect("D710_VALUES"))
                .collect(),
            Err(_) => (0..limit.min(120)).collect(),
        };
        let mut taken = Vec::new();
        let mut first_refused = None;
        for v in candidates {
            let mut line = base.clone();
            line[f - 1] = format!("{v:0width$}");
            let sent = format!("ME {}", line.join(","));
            // A refused write is not an error reply — the radio acknowledges and
            // simply does not apply it — so the read-back is what decides.
            let _ = ask(&mut *p, &sent);
            let back = ask(&mut *p, &format!("ME {slot:03}")).expect("re-read").0;
            if back == sent {
                taken.push(v);
            } else if first_refused.is_none() {
                first_refused = Some(v);
            }
            // Leave nothing behind between candidates.
            let _ = ask(&mut *p, &format!("ME {slot:03},C"));
        }
        let contiguous =
            std::env::var("D710_VALUES").is_err() && taken.iter().enumerate().all(|(i, &v)| i == v);
        println!(
            "field {f:>2} (width {width}): accepted {} value(s){}{}",
            taken.len(),
            if contiguous {
                format!(" — 0..={}", taken.len().saturating_sub(1))
            } else {
                format!(" — {taken:?} ⚠ NOT contiguous")
            },
            match first_refused {
                Some(v) => format!(", first refused {v}"),
                None => ", nothing refused in range".into(),
            }
        );
    }
    println!();
}

/// Which characters survive a memory name, one character at a time.
///
/// A name is a **separate command** (`MN nnn,TEXT`) whose text runs to the end
/// of the line, so the failure this guards against is not cosmetic: the app's
/// channel names come from a database that has never been constrained to what a
/// 1990s Kenwood accepts, and a character the radio silently drops or rewrites
/// produces a memory labelled something other than what the operator asked for.
/// Same instrument as everywhere else here — write, read back, compare.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_name_charset() {
    use crate::radios::kenwood_tmd710::{memory::Memory, write_memory};
    let slot: u16 = std::env::var("D710_SLOT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(504);

    let captured = std::fs::read_to_string("../scratchpad/kenwood_tmd710/memories.txt")
        .expect("no captured memories — refusing to probe without the as-found copy");
    assert!(
        !captured.contains(&format!("ME {slot:03},")),
        "slot {slot:03} held a memory when the radio was first read; probe an empty one"
    );

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    // A name needs a memory to hang on, so put one there first.
    let line = format!("ME {slot:03},0146520000,0,0,0,0,0,0,00,00,000,00000000,0,0000000000,0,0");
    write_memory(&mut *p, &Memory::parse(&line).expect("parse")).expect("seed the slot");

    let (mut kept, mut changed) = (String::new(), Vec::new());
    for byte in 0x20u8..0x7F {
        let ch = byte as char;
        // Padded so a dropped character shows as a length change rather than
        // shifting into a neighbour and reading as a match.
        let wanted = format!("A{ch}B");
        let sent = format!("MN {slot:03},{wanted}");
        let _ = ask(&mut *p, &sent);
        let back = ask(&mut *p, &format!("MN {slot:03}")).expect("re-read").0;
        match back.strip_prefix(&format!("MN {slot:03},")) {
            Some(got) if got == wanted => kept.push(ch),
            other => changed.push((ch, other.unwrap_or(&back).to_string())),
        }
    }

    println!("\n=== kept verbatim ({}): {kept}", kept.len());
    println!("=== altered or refused ({}):", changed.len());
    for (ch, got) in &changed {
        println!("    {ch:?} (0x{:02X}) -> {got:?}", *ch as u8);
    }
    println!();
    let _ = ask(&mut *p, &format!("ME {slot:03},C"));
}

/// ★ **The Phase 2 hardware gate: does the encoder emit lines this radio takes?**
///
/// Every unit test in `encode.rs` compares the encoder against text. None of
/// them can catch the failure that actually matters here, because a value the
/// TM-D710 dislikes is **not** an error — the radio acknowledges the line and
/// leaves the slot alone. A driver can therefore be entirely self-consistent
/// and still write nothing.
///
/// So: take each of the 38 memories the radio itself holds, decode it into app
/// terms, re-encode it into a **spare slot**, write it, and read it back. It
/// covers every channel shape Tim actually has — VHF, UHF, 220, the AM air-band
/// memory, the two on a 25 kHz step, split tone and CTCSS indices — without
/// touching one of his memories.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_encoder_acceptance() {
    use crate::radios::kenwood_tmd710::{
        encode::{decode_channel, encode_channel},
        memory::Memory,
        write_memory,
    };
    let slot: u16 = std::env::var("D710_SLOT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(504);

    let captured = std::fs::read_to_string("../scratchpad/kenwood_tmd710/memories.txt")
        .expect("no captured memories to encode from");
    assert!(
        !captured.contains(&format!("ME {slot:03},")),
        "slot {slot:03} held a memory when the radio was first read; use an empty one"
    );

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    let (mut accepted, mut refused) = (0usize, Vec::new());
    for line in captured.lines().filter(|l| l.starts_with("ME ")) {
        let original = Memory::parse(line).expect("parse");
        let built = encode_channel(slot, &decode_channel(&original)).expect("encode");
        match write_memory(&mut *p, &built) {
            Ok(()) => accepted += 1,
            Err(e) => refused.push(format!("from {line}\n    {e}")),
        }
        let _ = ask(&mut *p, &format!("ME {slot:03},C"));
    }

    println!("\n=== {accepted} encoded memories accepted by the radio");
    if !refused.is_empty() {
        println!("=== {} REFUSED:", refused.len());
        for r in &refused {
            println!("  {r}");
        }
    }
    println!();
    assert!(refused.is_empty(), "{} encoded lines were refused", refused.len());
}

/// ★ **What the memory will actually hold, swept off the radio.**
///
/// `rx_bands` is the seed field with the worst failure mode in this project: an
/// out-of-coverage frequency does not error, it becomes a **silently empty
/// memory** while the app reports the channel written (three repeaters were lost
/// that way on the ID-52). The usual defence is to copy the band table out of
/// the manual and hope it matches the variant in front of you — and the manual
/// on hand covers the TM-D710**G**, not Tim's non-G.
///
/// So measure it. The radio refuses an `ME` line it cannot hold, which turns
/// coverage into the same accept/refuse question every other field answered:
/// sweep at 1 MHz, then bisect each edge down to 5 kHz.
///
/// `D710_SWEEP_LO=50 D710_SWEEP_HI=1400` (MHz). Reads out as a table of ranges
/// ready to become `rx_bands`.
///
/// ⚠ This measures what the **memory** accepts. It says nothing about transmit:
/// the radio stores an out-of-band memory happily and refuses at `[PTT]`
/// (manual, REPEATER-1 note), which is exactly the receive-only case the app
/// already models. `tx_bands` cannot be measured this way and must not be
/// guessed from this output.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_rx_band_sweep() {
    use crate::radios::kenwood_tmd710::encode::step_field;
    let slot: u16 = std::env::var("D710_SLOT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(504);
    let lo: u64 = std::env::var("D710_SWEEP_LO")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(50);
    let hi: u64 = std::env::var("D710_SWEEP_HI")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1400);

    let captured = std::fs::read_to_string("../scratchpad/kenwood_tmd710/memories.txt")
        .expect("no captured memories — refusing to sweep without the as-found copy");
    assert!(
        !captured.contains(&format!("ME {slot:03},")),
        "slot {slot:03} held a memory when the radio was first read; sweep into an empty one"
    );

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    // One closure, used by both the coarse sweep and the bisection, so an edge
    // is never decided by a different test than the sweep that found it.
    let mut holds = |p: &mut dyn SerialPort, hz: u64| -> bool {
        let Ok(step) = step_field(hz) else { return false };
        let sent = format!(
            "ME {slot:03},{hz:010},{step},0,0,0,0,0,08,08,000,00000000,0,0000000000,0,0"
        );
        let _ = ask(p, &sent);
        let back = ask(p, &format!("ME {slot:03}")).map(|(t, _)| t).unwrap_or_default();
        let _ = ask(p, &format!("ME {slot:03},C"));
        back == sent
    };

    let started = Instant::now();
    let mut coarse = Vec::new();
    for mhz in lo..=hi {
        coarse.push((mhz, holds(&mut *p, mhz * 1_000_000)));
    }

    // Bisect every accepted/refused transition to the 5 kHz the field can express.
    let refine = |p: &mut dyn SerialPort,
                  holds: &mut dyn FnMut(&mut dyn SerialPort, u64) -> bool,
                  mut good: u64,
                  mut bad: u64| {
        while good.abs_diff(bad) > 5_000 {
            let mid = (good + bad) / 2 / 5_000 * 5_000;
            if mid == good || mid == bad {
                break;
            }
            if holds(p, mid) {
                good = mid;
            } else {
                bad = mid;
            }
        }
        good
    };

    let mut ranges: Vec<(u64, u64)> = Vec::new();
    let mut open_at: Option<u64> = None;
    for i in 0..coarse.len() {
        let (mhz, ok) = coarse[i];
        let prev_ok = i > 0 && coarse[i - 1].1;
        if ok && !prev_ok {
            let start = if i == 0 {
                mhz * 1_000_000
            } else {
                refine(&mut *p, &mut holds, mhz * 1_000_000, (mhz - 1) * 1_000_000)
            };
            open_at = Some(start);
        }
        if !ok && prev_ok {
            let end = refine(&mut *p, &mut holds, (mhz - 1) * 1_000_000, mhz * 1_000_000);
            if let Some(start) = open_at.take() {
                ranges.push((start, end));
            }
        }
    }
    if let (Some(start), Some(&(mhz, true))) = (open_at, coarse.last()) {
        ranges.push((start, mhz * 1_000_000));
    }

    println!("\n=== what the TM-D710's memory accepts, {lo}-{hi} MHz");
    for (a, b) in &ranges {
        println!(
            "    {:>11.5} .. {:>11.5} MHz",
            *a as f64 / 1e6,
            *b as f64 / 1e6
        );
    }
    println!(
        "=== {} range(s) in {:.0}s\n",
        ranges.len(),
        started.elapsed().as_secs_f64()
    );
    assert!(!ranges.is_empty(), "the radio accepted no frequency at all");
}

/// ★ **Every `MU` menu parameter's range, swept off the radio (Phase 4).**
///
/// The same instrument as `d710_field_bounds`, pointed at the menu instead of a
/// memory. `MU` sets all 42 parameters in one line and the radio refuses a
/// value it does not have, so the accepted count *is* the size of the enum
/// behind that menu — which is what turns the manual's menu list from a
/// suggestion into a match: a menu with eight options can only be a field that
/// takes `0..=7`.
///
/// It measures a **size, never a meaning.** Which option is which still takes
/// the radio's own screen. That half is Tim's, and it is the cheap half once
/// the sizes have narrowed the candidates.
///
/// ## Safety
///
/// - **Nothing here changes the port speed.** Menu 920 (PC PORT SPEED) and the
///   COM port speed are not `MU` parameters — the line reaches menu 507 at p29
///   and the published field list has no port speed in it. That was checked
///   before a byte was written, because sweeping a baud-rate field would drop
///   the connection mid-write with the radio on an unknown rate.
/// - **The original line is restored after every field**, not once at the end,
///   so an abort leaves at most one parameter moved.
/// - p37 is APO on the published list. Restoring per-field means it never
///   stays on a timeout long enough to power the radio down mid-sweep.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_menu_bounds() {
    use crate::radios::kenwood_tmd710::{memory::Menu, write_menu};

    // p29-p34 are two-digit HEX (the capture holds `0C` and `0E`), so their
    // candidates have to be hex or the sweep measures the wrong alphabet.
    const HEX_FIELDS: [usize; 6] = [29, 30, 31, 32, 33, 34];

    let fields: Vec<usize> = match std::env::var("D710_FIELDS") {
        Ok(list) => list.split(',').map(|v| v.trim().parse().expect("field")).collect(),
        Err(_) => (1..=42).collect(),
    };

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    let original = Menu::parse(&ask(&mut *p, "MU").expect("MU").0).expect("parse");
    println!("\noriginal: {}\n", original.to_line());

    for f in fields {
        let width = original.field(f).expect("field").len();
        let hex = HEX_FIELDS.contains(&f);
        let limit = match (width, hex) {
            (1, _) => 10,
            (_, true) => 0x40,
            _ => 64,
        };

        let mut taken = Vec::new();
        let mut first_refused = None;
        for v in 0..limit {
            let text = if hex {
                format!("{v:02X}")
            } else {
                format!("{v:0width$}")
            };
            if text.len() > width {
                break;
            }
            let wanted = original.with_field(f, &text).expect("with_field");
            // ★ `MU` refuses differently from `ME`. A memory the radio dislikes
            // is acknowledged and quietly not stored; an out-of-range MENU value
            // draws an explicit `?`, which `ask` turns into an error. Both are
            // the same measurement — the value is not one this radio has — so
            // an Err here is a refusal, not a failure of the probe.
            let accepted = match write_menu(&mut *p, &wanted) {
                Ok(failed) => failed.is_empty(),
                Err(_) => false,
            };
            if accepted {
                taken.push(v);
            } else if first_refused.is_none() {
                first_refused = Some(v);
            }
            // Put it back before moving on — see the safety note. A `?` can
            // leave the parser mid-line, so the restore gets the same one
            // retry `ask_settling` gives every session.
            let back = match write_menu(&mut *p, &original) {
                Ok(diff) => diff,
                Err(_) => write_menu(&mut *p, &original).expect("restore"),
            };
            assert!(back.is_empty(), "p{f}: could not restore the menu line: {back:?}");
        }

        let contiguous = taken.iter().enumerate().all(|(i, &v)| i == v);
        println!(
            "p{f:<2} (width {width}{}) accepted {:>2}{}",
            if hex { ", hex" } else { "" },
            taken.len(),
            if contiguous {
                format!("  0..={}", taken.len().saturating_sub(1))
            } else {
                format!("  {taken:?} ⚠ NOT contiguous")
            }
        );
        let _ = first_refused;
    }

    let after = Menu::parse(&ask(&mut *p, "MU").expect("MU").0).expect("parse");
    assert_eq!(
        after.to_line(),
        original.to_line(),
        "the sweep did not leave the menu as it found it"
    );
    println!("\n--- menu restored exactly\n");
}

/// ★ **The settings path end to end, through the traits the app actually calls.**
///
/// `d710_menu_bounds` proved the radio takes a menu write. This proves the
/// *driver* does — `SettingsReader::read_settings` and
/// `SettingsWriter::write_settings`, the same two methods the profile editor
/// reaches, rather than the raw command underneath them.
///
/// That distinction is the whole point: in this repo a working read path has
/// twice hidden a dead write path, most expensively on the ID-52, where the
/// form filled correctly and the values simply never reached the radio.
///
/// Changes one field, reads it back through the decoder, and puts it back —
/// asserting the whole 42-parameter line is byte-identical to how it started,
/// which is also what proves the write is a PATCH and not a rebuild.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_settings_roundtrip() {
    use crate::radios::driver::{SettingsReader, SettingsWriter};
    use crate::radios::kenwood_tmd710::DRIVER;
    use serde_json::json;

    let path = port_path();
    let dir = std::env::temp_dir().join("d710-settings-probe");

    // Straight through the trait, exactly as `read_radio_settings` does — and
    // as of s133 that is TWO transports in one open port: the `MU` line, then
    // `0M PROGRAM` for the APRS block. **Entering program mode after an `MU`
    // exchange has never been done in front of the radio**, so this first call
    // is itself the measurement.
    let before = DRIVER.read_settings(&path, "[]").expect("read settings");
    let backup_before = String::from_utf8(before.backup.clone()).expect("utf8 backup");
    let (line_before, block_before) = backup_before.split_once('\n').expect("two halves");
    println!("\nMU:    {line_before}");
    assert!(
        block_before.contains("8100  ") && block_before.contains("0200  "),
        "the backup is missing an image window — the image half of the read did not happen"
    );

    println!("\n--- the 600-series half, as the form now sees it ---");
    let mut aprs: Vec<String> = before
        .settings
        .as_object()
        .expect("object")
        .iter()
        .filter(|(k, _)| k.starts_with("aprs-"))
        .map(|(k, v)| format!("  {k:<28} {v}"))
        .collect();
    aprs.sort();
    for l in &aprs {
        println!("{l}");
    }
    assert_eq!(aprs.len(), 32, "the image half did not decode");
    println!("  {:<28} {}", "power-on-message", before.settings["power-on-message"]);

    // ★ One field from EACH transport, in one write. Two visually obvious
    // values, and each is set to something it is NOT already on so the write
    // cannot pass by doing nothing — the trap that made a TH-D72 settings write
    // look verified against its own unread buffer.
    let was_beep = before.settings["display-brightness"].as_str().expect("an option label");
    let beep = if was_beep == "Level 8" { "Level 3" } else { "Level 8" };
    let was_unit = before.settings["aprs-temperature-unit"].as_str().expect("a label");
    let unit = if was_unit == "Celsius" { "Fahrenheit" } else { "Celsius" };
    println!("\ndisplay brightness {was_beep} -> {beep}, temperature unit {was_unit} -> {unit}");

    let report = DRIVER
        .write_settings(
            &path,
            &json!({ "display-brightness": beep, "aprs-temperature-unit": unit }),
            "[]",
            &dir,
        )
        .expect("write settings");
    println!(
        "wrote {} field(s), verified={:?}, windows={:?} {}",
        report.fields_written,
        report.verified,
        report.windows_written,
        report.note.as_deref().unwrap_or("")
    );
    assert_eq!(report.fields_written, 2, "expected one field from each transport");
    assert_eq!(report.verified, Some(true), "the radio did not take the write");
    assert_eq!(
        report.windows_written.len(),
        1,
        "one APRS byte changed, so exactly one narrow write should have gone out"
    );

    let mid = DRIVER.read_settings(&path, "[]").expect("re-read");
    assert_eq!(
        mid.settings["display-brightness"],
        json!(beep),
        "the decoder does not see the MU value the write claimed to make"
    );
    assert_eq!(
        mid.settings["aprs-temperature-unit"],
        json!(unit),
        "the decoder does not see the APRS value the write claimed to make"
    );
    println!("\n>>> Menu 501 DISPLAY BRIGHTNESS should be {beep}, Menu 626 TEMPERATURE {unit}.");

    // ★ The read-back above is the DRIVER checking its own work. Ladder step 5
    // wants two visually obvious values read off the radio's own screens, which
    // is the only independent half — so `D710_HOLD=1` stops here and leaves them
    // on the radio. Re-run without it to restore.
    if std::env::var("D710_HOLD").is_ok() {
        println!("\n--- HELD on the radio. Re-run WITHOUT D710_HOLD to restore.\n");
        return;
    }

    // Put it back, and require the WHOLE backup to match — both the 42-parameter
    // line and all 1152 bytes of the APRS block. That is what says each write
    // patched one field instead of rebuilding its whole transport, and it is a
    // much stronger restore check than the menu line alone was.
    DRIVER
        .write_settings(
            &path,
            &json!({ "display-brightness": was_beep, "aprs-temperature-unit": was_unit }),
            "[]",
            &dir,
        )
        .expect("restore");
    let after = DRIVER.read_settings(&path, "[]").expect("final read");
    let backup_after = String::from_utf8(after.backup).expect("utf8");
    assert_eq!(
        backup_after, backup_before,
        "the settings round trip did not leave BOTH transports as it found them"
    );
    println!("\n--- settings read + write proven through the driver traits, both transports\n");
}

/// Clear slots back to empty — `ME nnn,C`, the documented form, tested here.
///
/// `d710_restore` can overwrite a memory but cannot **un-write** one, so every
/// slot a campaign creates in previously-empty space stays created. This is the
/// other half of giving the radio back as found.
///
/// `D710_SLOTS=505` — refuses to touch a slot that was populated before this
/// campaign, because those are the operator's and `memories.txt` is the only
/// copy of them.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_clear_slots() {
    let slots: Vec<u16> = std::env::var("D710_SLOTS")
        .expect("set D710_SLOTS to a comma-separated list")
        .split(',')
        .map(|s| s.trim().parse().expect("slot number"))
        .collect();

    let captured = std::fs::read_to_string("../scratchpad/kenwood_tmd710/memories.txt")
        .expect("no captured memories — refusing to clear anything without the as-found copy");

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    println!();
    for slot in slots {
        let was_populated = captured.contains(&format!("ME {slot:03},"));
        assert!(
            !was_populated,
            "slot {slot:03} held a memory when the radio was first read. Clearing it would \
             destroy the operator's own channel; only slots this campaign created may be cleared."
        );
        ask(&mut *p, &format!("ME {slot:03},C")).expect("clear");
        let after = ask(&mut *p, &format!("ME {slot:03}")).expect("re-read").0;
        let empty = after == crate::radios::kenwood_tmd710::memory::EMPTY_REPLY;
        println!("{slot:03}  {}  (read back: {after})", if empty { "cleared" } else { "⚠ NOT CLEARED" });
        assert!(empty, "slot {slot:03} did not clear");
    }
    println!();
}

/// Put the radio back exactly as it was found, from the captured transcript.
///
/// The reason writing to Tim's radio is a reasonable thing to do at all.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_restore() {
    use crate::radios::kenwood_tmd710::{
        memory::{Memory, MemoryName, Menu},
        write_memory, write_menu, write_name,
    };
    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");

    let text = std::fs::read_to_string("../scratchpad/kenwood_tmd710/memories.txt")
        .expect("no captured memories to restore from");
    let mut restored = 0;
    for line in text.lines().filter(|l| !l.starts_with('#')) {
        if line.starts_with("ME ") {
            write_memory(&mut *p, &Memory::parse(line).expect("parse")).expect("write");
            restored += 1;
        } else if line.starts_with("MN ") {
            write_name(&mut *p, &MemoryName::parse(line).expect("parse")).expect("write");
        }
    }

    // The menu line as first read, before anything in this campaign touched it.
    let log = std::fs::read_to_string("../scratchpad/kenwood_tmd710/mu-log.txt").expect("mu log");
    let first = log
        .lines()
        .find(|l| l.starts_with("noise-floor-1\t"))
        .and_then(|l| l.split_once('\t'))
        .map(|(_, line)| line)
        .expect("no noise-floor-1 row to restore the menu from");
    let failed = write_menu(&mut *p, &Menu::parse(first).expect("parse")).expect("write");

    println!("\n--- restored {restored} memories and the menu line");
    if failed.is_empty() {
        println!("--- menu clean\n");
    } else {
        println!("⚠ menu fields that did not take: {failed:?}\n");
    }
}

/// ★★★ The whole image — the two thirds `d710_program_mode_dump` never saw.
///
/// That dump walked forward until a read failed and stopped at `0x7F00`,
/// reporting 32 512 bytes as "the image". It is not. **`0x7F00` is a hole in
/// the middle, not the end.** CHIRP's clone-mode driver
/// (`chirp/drivers/tmd710.py`, `KenwoodTMD710Radio._read_mem`) reads blocks
/// `0x00`-`0x9B` and skips exactly one of them with the comment
/// `# Skip block 7f !!??`, then reads two odd tails at `0xFEF0` and `0xFF00`.
/// A reader that treats the hole as an end loses everything above it.
///
/// What is up there matters: CHIRP maps SkyCommand around `0x8660`, and
/// **nothing anywhere in `0x0000`-`0x7EFF` looks like an APRS setting** — no
/// call sign but the power-on message, no path, no beacon text — on a radio
/// whose 600-series holds 32 APRS and TNC menus. This is where they have to be.
///
/// ## Addresses here are RADIO addresses
///
/// The output is a `0x1_0000`-byte file with `FF` for every address never read,
/// so a file offset *is* the address the radio answers to. CHIRP's own mmap
/// concatenates blocks instead, which shifts everything above the skipped block
/// down by 0x100 — that is why its `#seekto 0x08660` is really `0x8760` on the
/// wire. Not a convention to inherit while measuring.
///
/// Read-only, and it still leaves `PROG MCP` on the display, so `E` is sent
/// outside the happy path exactly as in `d710_program_mode_dump`.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_program_mode_dump_full() {
    use super::kenwood_tmd710::image::{ProgramMode, HOLE};

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    let id = ask(&mut *p, "ID").expect("ID").0;
    assert!(id.contains("TM-D710"), "not a TM-D710: {id:?}");

    // `ProgramMode` sends `E` from Drop, so a panic in here still leaves the
    // radio usable — which is the whole reason the transport owns the session
    // rather than the harness.
    let image = {
        let mut prog = ProgramMode::enter(&mut *p).expect("enter program mode");
        let image = prog.read_image().expect("read the image");
        prog.leave().expect("leave program mode");
        image
    };

    println!("=== {} bytes read, hole at 0x{HOLE:04X} skipped", image.bytes_read());
    assert_eq!(image.bytes_read(), 39_840, "the ritual did not return the whole image");

    let out = format!("../scratchpad/kenwood_tmd710/progfull-{}.bin", std::process::id());
    std::fs::write(&out, image.as_addressed_bytes()).expect("write");
    println!("--- saved {out} (0x10000 bytes, FF where nothing was read)\n");
}

/// Get the radio out of `PROG MCP` when a dump left it there.
///
/// A probe that fails mid-block never reaches its own `E`, and the radio then
/// answers nothing at all — `ID` comes back empty, which looks exactly like a
/// dead cable. It is not: the radio is in program mode and only speaks the
/// binary protocol. Sending `E` on its own is the whole fix, and it is worth a
/// named instrument because the failure mode is indistinguishable from
/// hardware trouble at the point where someone would start unplugging things.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_leave_program_mode() {
    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = p.clear(serialport::ClearBuffer::All);
    p.write_all(b"E").expect("write E");
    p.flush().expect("flush");
    std::thread::sleep(Duration::from_millis(400));
    let mut ack = [0u8; 3];
    let _ = read_exact_timeout(&mut *p, &mut ack);
    println!("E -> {ack:02X?}");
    let _ = p.clear(serialport::ClearBuffer::All);

    let _ = ask(&mut *p, "ID");
    let id = ask(&mut *p, "ID").expect("ID after E").0;
    println!("ID -> {id:?}");
    assert!(id.contains("TM-D710"), "the radio is still not answering: {id:?}");
}

/// ★★★ The image WRITE path, climbed one rung at a time on the narrowest,
/// least destructive field this radio has.
///
/// Nothing had ever been written to this radio's image before this test. The
/// rungs are the `new-radio` ladder adapted from a container to a transport:
///
/// 1. **Identity write** — write a field back byte-for-byte and read it back.
///    Proves the verb, the framing and the acknowledgement with **nothing at
///    risk**: if every byte is the one already there, a total success and a
///    total no-op are the same outcome.
/// 2. **One field** — change it, read it back, leave the mode, come back and
///    read it again. The second read is the one that matters. This protocol has
///    no checksum and no commit step, so a value that survives a re-entry is
///    the only evidence anything was *stored* rather than echoed.
/// 3. **The screen** — and that one is not in here. ✅ Done on 2026-09-02: Tim
///    read `CPMAGIC TEST 129` off menu 608. A read-back proves the bytes are in
///    the image; only the radio's own display proves the image is what the
///    radio's settings are.
///
/// ## Why status text 3
///
/// It is **empty on Tim's radio** (`FF` x 42), so there is no operator data to
/// lose, and it is directly visible on the radio's own screen.
///
/// ## ⚠ This is a NARROW write and that is the thing being tested
///
/// CHIRP writes the whole 156-block image wrapped in an invalidate/revalidate
/// dance. This writes **42 bytes** and touches no header at all. That could
/// simply not commit: the BT-9000 has a segment that acknowledges a partial
/// write and silently keeps the old contents. It does commit — measured — and
/// that is the difference between "to change a status text, rewrite the
/// operator's entire radio" and not.
#[test]
#[ignore = "requires a TM-D710 on the cable — WRITES to the radio"]
fn d710_status_text_write_ladder() {
    use super::kenwood_tmd710::image::{ProgramMode, APRS_LIVE};

    const TEXT_LEN: usize = 42;
    let addr = APRS_LIVE + STATUS_TEXT_3;
    let probe: Vec<u8> = {
        let mut v = b"CPMAGIC TEST 129".to_vec();
        v.resize(TEXT_LEN, 0x00);
        v
    };

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));

    let before = {
        let mut prog = ProgramMode::enter(&mut *p).expect("enter");
        let before = prog.read(addr, TEXT_LEN as u8).expect("read status text 3");
        println!("\nbefore      {}", show(&before));

        prog.write(addr, &before).expect("identity write");
        let same = prog.read(addr, TEXT_LEN as u8).expect("read back after identity");
        assert_eq!(same, before, "an identity write changed the field");
        println!("identity ok, unchanged");

        prog.write(addr, &probe).expect("write the probe text");
        let after = prog.read(addr, TEXT_LEN as u8).expect("read back after write");
        println!("after write {}", show(&after));
        assert_eq!(after, probe, "the read-back does not match what was written");
        prog.leave().expect("leave");
        before
    };

    // Rung 2b — the one that separates a stored value from an echoed one.
    std::thread::sleep(Duration::from_millis(500));
    let persisted = {
        let mut prog = ProgramMode::enter(&mut *p).expect("re-enter");
        let got = prog.read(addr, TEXT_LEN as u8).expect("read after re-entering");
        prog.leave().expect("leave");
        got
    };
    println!("after re-entry {}", show(&persisted));

    assert_ne!(
        persisted, before,
        "the field is back to what it was: the narrow write was acknowledged and NOT committed"
    );
    assert_eq!(persisted, probe, "the field changed, but not to what was written");
    println!("\n★ narrow image write PROVEN over a re-entry. Check menu 608 on the radio.");
}

/// Status text 3 of 5, as an offset into the APRS block: `[1 flag][42 text]`
/// entries from `+0x089`.
const STATUS_TEXT_3: u16 = 0x089 + 2 * 44 + 1;

/// Put status text 3 back to the `FF`-filled empty it was before the ladder.
#[test]
#[ignore = "requires a TM-D710 on the cable — WRITES to the radio"]
fn d710_restore_status_text_3() {
    use super::kenwood_tmd710::image::{ProgramMode, APRS_LIVE};

    const TEXT_LEN: usize = 42;
    let addr = APRS_LIVE + STATUS_TEXT_3;
    let empty = vec![0xFFu8; TEXT_LEN];

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));

    let mut prog = ProgramMode::enter(&mut *p).expect("enter");
    prog.write(addr, &empty).expect("restore");
    let back = prog.read(addr, TEXT_LEN as u8).expect("read back");
    prog.leave().expect("leave");

    println!("restored to {}", show(&back));
    assert_eq!(back, empty, "status text 3 is not back to empty");
}

/// Put the whole live APRS block back from a saved dump.
///
/// This is what makes a front-panel measurement pass reversible, and it is why
/// the write path was built before the campaign rather than after it: without
/// it, every setting changed to let a diff name an offset is a setting the
/// operator has to re-enter by hand from memory.
///
/// `D710_IMAGE=<path>` names a `d710_program_mode_dump_full` file — 64 KiB with
/// `FF` for anything unread, so a file offset is a radio address. Only the
/// 1152 bytes of the **live** block are written; PM1-5 are the operator's saved
/// profiles and nothing here has any business touching them.
#[test]
#[ignore = "requires a TM-D710 on the cable — WRITES to the radio"]
fn d710_restore_aprs_block() {
    use super::kenwood_tmd710::image::{ProgramMode, APRS_BLOCK_LEN, APRS_LIVE, IMAGE_SPAN};

    let src = std::env::var("D710_IMAGE").expect("set D710_IMAGE to a full-dump file");
    let image = std::fs::read(&src).expect("read the dump");
    assert_eq!(image.len(), IMAGE_SPAN, "{src} is not a 64 KiB full dump");
    let want = &image[APRS_LIVE as usize..APRS_LIVE as usize + APRS_BLOCK_LEN];
    assert!(
        want.iter().any(|b| *b != 0xFF),
        "the APRS block in {src} is all FF — that dump never read this region"
    );

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));

    let mut prog = ProgramMode::enter(&mut *p).expect("enter");
    let mut written = 0usize;
    for off in (0..APRS_BLOCK_LEN).step_by(256) {
        let n = 256.min(APRS_BLOCK_LEN - off);
        let addr = APRS_LIVE + off as u16;
        let chunk = &want[off..off + n];
        prog.write(addr, chunk).unwrap_or_else(|e| panic!("write 0x{addr:04X}: {e}"));
        // ⚠ Read back every block before moving on: an acknowledged write that did
        // not commit is a failure this protocol can produce and would otherwise
        // report as success.
        let back = prog
            .read(addr, if n == 256 { 0 } else { n as u8 })
            .unwrap_or_else(|e| panic!("read back 0x{addr:04X}: {e}"));
        assert_eq!(back, chunk, "0x{addr:04X} did not take the write");
        written += n;
    }
    prog.leave().expect("leave");
    println!("restored {written} bytes of the live APRS block from {src}");
}

/// Poke individual bytes of the **live** APRS block and read them back.
///
/// The inverse of a front-panel measurement pass. `PASS-A.md` asks the operator
/// to move a menu so a diff can name the byte; that only works for fields whose
/// byte actually moves, and the four this campaign still wants — `DATA SPEED`,
/// `DCD SENSE`, `POSITION AMBIGUITY`, `POSITION COMMENT` — all sit on the first
/// entry of their list, so they read `00` in the live block *and* `00` in the PM
/// defaults and no differential can see them.
///
/// So run it the other way: write a distinct value into each candidate byte and
/// let the operator read the menus. A menu that comes back showing entry `N`
/// names its own offset, because exactly one byte was given the value `N`.
///
/// `D710_POKE="160=01,161=02"` — offsets are hex and **relative to the live
/// block base**, matching `APRS-BLOCK.md`; values are hex. Only the 256-byte
/// pages that actually contain a poke are written, and every one is read back
/// before the next: this protocol acknowledges writes that did not commit.
///
/// Reverse it with `d710_restore_aprs_block`.
#[test]
#[ignore = "requires a TM-D710 on the cable — WRITES to the radio"]
fn d710_poke_aprs() {
    use super::kenwood_tmd710::image::{ProgramMode, APRS_BLOCK_LEN, APRS_LIVE};

    let spec = std::env::var("D710_POKE")
        .expect("set D710_POKE to off=val[,off=val...] — hex, offsets relative to the live APRS block");
    let pokes: Vec<(usize, u8)> = spec
        .split(',')
        .filter(|s| !s.trim().is_empty())
        .map(|kv| {
            let (o, v) = kv.split_once('=').unwrap_or_else(|| panic!("{kv:?} is not off=val"));
            let off = usize::from_str_radix(o.trim(), 16)
                .unwrap_or_else(|_| panic!("offset {o:?} is not hex"));
            let val = u8::from_str_radix(v.trim(), 16)
                .unwrap_or_else(|_| panic!("value {v:?} is not hex"));
            assert!(off < APRS_BLOCK_LEN, "+0x{off:03X} is outside the {APRS_BLOCK_LEN}-byte live block");
            (off, val)
        })
        .collect();
    assert!(!pokes.is_empty(), "D710_POKE named no bytes");
    // Two pokes at one offset would make the read-back check pass while the
    // second value silently won, and the whole method rests on one value per byte.
    let mut seen: Vec<usize> = pokes.iter().map(|(o, _)| *o).collect();
    seen.sort_unstable();
    seen.dedup();
    assert_eq!(seen.len(), pokes.len(), "D710_POKE names the same offset twice");

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));

    let mut prog = ProgramMode::enter(&mut *p).expect("enter");

    // Read every page that a poke touches, so the bytes around it go back untouched.
    let mut pages: Vec<usize> = pokes.iter().map(|(o, _)| o / 256 * 256).collect();
    pages.sort_unstable();
    pages.dedup();

    let mut before: Vec<(usize, u8, u8)> = vec![];
    for base in pages {
        let n = 256.min(APRS_BLOCK_LEN - base);
        let addr = APRS_LIVE + base as u16;
        let mut page = prog
            .read(addr, if n == 256 { 0 } else { n as u8 })
            .unwrap_or_else(|e| panic!("read 0x{addr:04X}: {e}"));
        for (off, val) in pokes.iter().filter(|(o, _)| o / 256 * 256 == base) {
            before.push((*off, page[off - base], *val));
            page[off - base] = *val;
        }
        prog.write(addr, &page).unwrap_or_else(|e| panic!("write 0x{addr:04X}: {e}"));
        let back = prog
            .read(addr, if n == 256 { 0 } else { n as u8 })
            .unwrap_or_else(|e| panic!("read back 0x{addr:04X}: {e}"));
        assert_eq!(back, page, "0x{addr:04X} did not take the write");
    }
    prog.leave().expect("leave");

    before.sort_unstable_by_key(|(o, _, _)| *o);
    println!("\n  offset   was -> now   (decimal value the radio should show as its list index)");
    for (off, was, now) in &before {
        println!("  +0x{off:03X}    {was:02X} -> {now:02X}     {now}");
    }
    println!("\n{} bytes poked; read back clean. Restore with d710_restore_aprs_block.", before.len());
}

/// Write menu 605's position record and menu 608's status text **through the
/// driver traits**, and prove the radio holds what the form asked for.
///
/// ★ The codecs for these were measured with pokes and then tested against a
/// buffer, and a buffer cannot tell you the offset arithmetic is right — two
/// generated artifacts agreeing proves nothing. This points the test at the real
/// consumer: `write_settings`, the same call the profile screen makes.
///
/// ⚠ Uses **slot 3 of each**, which is unused on this operator's radio, so a
/// wrong offset damages nothing of his. The as-found bytes of both records are
/// captured first and written back raw at the end, because the form itself
/// cannot express "FF-filled": an empty field deliberately means *leave it
/// alone*, so the driver has no way to un-write a record it created.
#[test]
#[ignore = "requires a TM-D710 on the cable — WRITES to the radio"]
fn d710_record_fields_write() {
    use super::kenwood_tmd710::image::{ProgramMode, APRS_LIVE};
    use crate::radios::driver::{SettingsReader, SettingsWriter};
    use crate::radios::kenwood_tmd710::DRIVER;
    use serde_json::json;

    /// Position record 3 and status text record 3, as byte ranges in the block.
    const POS3: (u16, usize) = (0x044, 20);
    const TXT3: (u16, usize) = (0x0E2, 42);

    let path = port_path();
    let dir = std::env::temp_dir().join("d710-record-probe");

    // --- as found, raw, before anything ------------------------------------
    let asfound = {
        let mut p = open(&path, 57600).expect("open");
        let _ = ask(&mut *p, "ID");
        assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));
        let mut prog = ProgramMode::enter(&mut *p).expect("enter");
        let mut got = vec![];
        for (off, len) in [POS3, TXT3] {
            got.push((off, prog.read(APRS_LIVE + off, len as u8).expect("read record")));
        }
        prog.leave().expect("leave");
        got
    };
    for (off, bytes) in &asfound {
        println!("as found +0x{off:03X}  {}", show(bytes));
    }

    let before = DRIVER.read_settings(&path, "[]").expect("read settings");
    for k in ["aprs-position-3-name", "aprs-position-3-lat", "aprs-position-3-lon",
              "aprs-status-text-3", "aprs-status-text-3-rate"] {
        println!("  {k:<26} {}", before.settings[k]);
    }

    // Values chosen so a swapped or off-by-one field cannot look right: the
    // latitude and longitude share no digit, the minutes differ, and the
    // fractions are three distinct digits each.
    let want = json!({
        "aprs-position-3-name": "PROBE3",
        "aprs-position-3-lat":  "S 12 34.321",
        "aprs-position-3-lon":  "E 098 12.654",
        "aprs-status-text-3":   "CQ FROM CODEPLUG MAGIC",
        "aprs-status-text-3-rate": "1/3",
    });
    let report = DRIVER.write_settings(&path, &want, "[]", &dir).expect("write settings");
    println!(
        "\nwrote {} field(s), verified={:?}, windows={:?}",
        report.fields_written, report.verified, report.windows_written
    );
    assert_eq!(report.fields_written, 5);
    assert_eq!(report.verified, Some(true), "the radio did not take the write");

    // --- the radio's own bytes, decoded again ------------------------------
    let after = DRIVER.read_settings(&path, "[]").expect("re-read");
    for (k, v) in want.as_object().expect("object") {
        assert_eq!(&after.settings[k], v, "{k} did not come back off the radio");
    }
    println!("\nall five fields read back off the radio as written");

    // ⚠ And the neighbours are untouched. A record that overran would corrupt
    // the record next door, which the field's own read-back cannot see.
    for k in ["aprs-position-2-name", "aprs-position-2-lat", "aprs-position-2-lon",
              "aprs-position-4-lat", "aprs-status-text-2", "aprs-status-text-4",
              "aprs-status-text-2-rate", "aprs-status-text-4-rate", "aprs-my-callsign"] {
        assert_eq!(after.settings[k], before.settings[k], "{k} moved and should not have");
    }
    println!("neighbouring records unchanged");

    // --- give the records back exactly as found ----------------------------
    {
        let mut p = open(&path, 57600).expect("open");
        let _ = ask(&mut *p, "ID");
        let mut prog = ProgramMode::enter(&mut *p).expect("enter");
        for (off, bytes) in &asfound {
            prog.write(APRS_LIVE + off, bytes).expect("restore record");
            let back = prog.read(APRS_LIVE + off, bytes.len() as u8).expect("read back");
            assert_eq!(&back, bytes, "+0x{off:03X} did not take the restore");
        }
        prog.leave().expect("leave");
    }
    let restored = DRIVER.read_settings(&path, "[]").expect("final read");
    assert_eq!(
        String::from_utf8(restored.backup).expect("utf8"),
        String::from_utf8(before.backup).expect("utf8"),
        "the radio was not given back as it was found"
    );
    println!("\n--- menu 605 and menu 608 records proven through the driver, radio as found\n");
}

/// Bytes as hex plus their printable reading, which is how every field in this
/// block has to be looked at: half of them are text and half are not.
fn show(b: &[u8]) -> String {
    let t: String = b.iter().map(|c| if (0x20..0x7F).contains(c) { *c as char } else { '.' }).collect();
    format!("{}  |{}|", b.iter().map(|c| format!("{c:02X}")).collect::<Vec<_>>().join(""), t)
}


/// Read blocks at addresses [`read_plan`] has never requested, to find out
/// whether the read plan's ceiling is the radio's.
///
/// `read_plan` is MCP-2A's ritual, inherited from CHIRP: blocks `0x00`-`0x9B`
/// except the hole, plus two tails at `0xFEF0` and `0xFF00`. **`0x9C00`-`0xFEEF`
/// — 25 328 addresses — has never been asked for once.** Session 129 learned
/// what an untested stopping rule costs when `0x7F00` turned out to be a hole
/// rather than the end of the image, and 7 KB holding the entire APRS block was
/// sitting above it.
///
/// Session 132 made this worth doing rather than merely tidy. Menu 625's factory
/// defaults are the byte string `02 01 01`, and that pattern occurs **zero times
/// in all 39 840 bytes we have ever read**. Unlike menus 612 and 613 it cannot
/// be an enum hiding at a zero default — 625 defaults to `ENTIRE` (`02`) and 624
/// to `ALL` (`04`). So there is a setting this radio certainly has and this
/// image demonstrably does not, and one of the places it can be is up here.
///
/// ★★★ **Every probe is paired with a control read of a known-good address.**
/// A refusal only means "the radio will not serve this address" if the session
/// is still alive afterwards; a desynced or wedged stream refuses *everything*
/// and would otherwise be reported as a discovery. The control runs after each
/// probe, and a control failure aborts rather than being written down as data.
///
/// `D710_PROBE="9C00,A000,C000,E000,FE00"` — hex addresses, defaulting to a
/// spread across the unrequested span. Read-only; nothing is written.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_probe_addr() {
    use super::kenwood_tmd710::image::{ProgramMode, APRS_LIVE};

    /// Inside the APRS block, which every dump has answered — so a failure here
    /// is the session, never the address.
    const CONTROL: u16 = APRS_LIVE;

    let spec = std::env::var("D710_PROBE").unwrap_or_else(|_| "9C00,A000,C000,E000,FE00".into());
    let addrs: Vec<u16> = spec
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|a| u16::from_str_radix(a, 16).unwrap_or_else(|_| panic!("address {a:?} is not hex")))
        .collect();
    assert!(!addrs.is_empty(), "D710_PROBE named no addresses");

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));

    let mut prog = ProgramMode::enter(&mut *p).expect("enter");

    // The control has to work before any probe, or the whole run means nothing.
    let baseline = prog
        .read(CONTROL, 16)
        .unwrap_or_else(|e| panic!("the control read at 0x{CONTROL:04X} failed before any probe: {e}"));
    println!("\ncontrol 0x{CONTROL:04X} answers: {}", show(&baseline));

    let mut answered: Vec<(u16, Vec<u8>)> = vec![];
    let mut refused: Vec<(u16, String)> = vec![];
    for addr in addrs {
        match prog.read(addr, 16) {
            Ok(data) => {
                println!("  0x{addr:04X}  ANSWERED  {}", show(&data));
                answered.push((addr, data));
            }
            Err(e) => {
                println!("  0x{addr:04X}  refused   {e}");
                refused.push((addr, e));
            }
        }
        // ⚠ A refusal is only a measurement if the session survived it.
        match prog.read(CONTROL, 16) {
            Ok(c) if c == baseline => {}
            Ok(c) => panic!(
                "the control at 0x{CONTROL:04X} changed after probing 0x{addr:04X} \
                 ({} -> {}) — the stream is out of step and nothing after this is data",
                show(&baseline),
                show(&c)
            ),
            Err(e) => panic!(
                "the control at 0x{CONTROL:04X} failed after probing 0x{addr:04X}: {e}. \
                 The session is wedged, so that probe's result is NOT a refusal by the radio. \
                 Power-cycle the radio and re-run with fewer addresses."
            ),
        }
    }
    prog.leave().expect("leave");

    println!("\n{} answered, {} refused, control held throughout.", answered.len(), refused.len());
    if answered.is_empty() {
        println!(
            "★ Every probe refused with a live session between each one. \
             read_plan's ceiling is the radio's, and menus 624-627 are somewhere \
             inside 0x0000-0x9BFF after all — non-contiguous, not missing."
        );
    } else {
        println!(
            "★★★ The read plan is NOT the radio's ceiling. Re-run d710_program_mode_dump_full \
             with the span extended and diff against progfull-71022.bin."
        );
    }
}

/// Dump an arbitrary address span to a file whose offsets are addresses.
///
/// Written for the span [`read_plan`] never asks for. Session 132's
/// [`d710_probe_addr`] found that `0x9C00`, `0xA000`, `0xC000`, `0xE000` and
/// `0xFE00` all answer — with APRS call signs in them — so MCP-2A's ritual
/// stops well short of what this radio will serve. That is the **third** time
/// an inherited stopping rule has hidden real data here: the first dump stopped
/// at `0x7F00`, the second at `0x9C00`.
///
/// Same control discipline as [`d710_probe_addr`]: a known-good address is
/// re-read after every block, so a stream that goes out of step aborts the run
/// instead of filling the file with plausible garbage.
///
/// `D710_SPAN="9C00-FEEF"`, hex, inclusive. Read-only.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_dump_span() {
    use super::kenwood_tmd710::image::{ProgramMode, APRS_LIVE};

    const CONTROL: u16 = APRS_LIVE;

    let spec = std::env::var("D710_SPAN").unwrap_or_else(|_| "9C00-FEEF".into());
    let (lo, hi) = spec.split_once('-').expect("D710_SPAN is LO-HI in hex");
    let lo = u32::from_str_radix(lo.trim(), 16).expect("LO is not hex");
    let hi = u32::from_str_radix(hi.trim(), 16).expect("HI is not hex");
    assert!(lo < hi && hi < 0x1_0000, "span 0x{lo:04X}-0x{hi:04X} is not inside the address space");

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));
    let mut prog = ProgramMode::enter(&mut *p).expect("enter");

    let baseline = prog.read(CONTROL, 16).expect("control read before the dump");

    let mut buf = vec![0xFFu8; 0x1_0000];
    let mut got: Vec<(u32, u32)> = vec![];
    let mut addr = lo;
    while addr <= hi {
        let want = (hi - addr + 1).min(256) as usize;
        let len = if want == 256 { 0u8 } else { want as u8 };
        match prog.read(addr as u16, len) {
            Ok(data) => {
                buf[addr as usize..addr as usize + data.len()].copy_from_slice(&data);
                got.push((addr, addr + data.len() as u32));
                addr += data.len() as u32;
            }
            Err(e) => {
                println!("0x{addr:04X} refused: {e}");
                // A refusal is a hole, not necessarily the end — that is the whole
                // lesson of 0x7F00. Step over it and keep going.
                let alive = prog.read(CONTROL, 16);
                match alive {
                    Ok(c) if c == baseline => {}
                    _ => panic!("the session died at 0x{addr:04X}; nothing after it would be data"),
                }
                addr += 256;
                continue;
            }
        }
        if (addr / 256) % 8 == 0 {
            let c = prog.read(CONTROL, 16).expect("control read mid-dump");
            assert_eq!(c, baseline, "the control moved mid-dump — the stream is out of step");
        }
    }
    prog.leave().expect("leave");

    let total: u32 = got.iter().map(|(a, b)| b - a).sum();
    let out = format!(
        "{}/scratchpad/kenwood_tmd710/span-{lo:04X}-{hi:04X}-{}.bin",
        env!("CARGO_MANIFEST_DIR").trim_end_matches("/src-tauri"),
        std::process::id()
    );
    std::fs::write(&out, &buf).expect("write the dump");
    println!("\n{total} bytes from 0x{lo:04X}-0x{hi:04X} -> {out}");
    println!("offsets in the file are addresses; FF means never answered.");
}

/// Put the radio back to a reference dump, writing **only the bytes that
/// actually differ**.
///
/// [`d710_restore_aprs_block`] covers the 1152 bytes of the live APRS block,
/// which is enough while a measurement pass only pokes there. It is not enough
/// once the operator changes a menu whose byte nobody has located yet — the
/// change can land anywhere, and asking the operator to write down old values
/// first makes them the backup system for a dump this harness already holds.
///
/// So: read the image, diff it against the reference, and write back the
/// differing runs. ★ Narrow the write to what changed — a restore that rewrites
/// regions it did not need to touch is a bigger operation than the change it is
/// undoing.
///
/// ⚠ The five bytes at `0x0216`, `0x0222`, `0x0224`, `0x0228` and `0x022E` are
/// operating state that drifts as the operator walks menus. They are **skipped**,
/// not restored: writing them back would be pushing stale state onto a radio
/// that has legitimately moved on, and they are why a "clean" dump still shows
/// five differences.
///
/// `D710_IMAGE=<path>` names the reference. **Dry-run by default** — it prints
/// what it would write and stops; set `D710_RESTORE=1` to actually write. A
/// harness that can write anywhere in the image should not do so by accident.
#[test]
#[ignore = "requires a TM-D710 on the cable — WRITES to the radio when D710_RESTORE=1"]
fn d710_restore_diff() {
    use super::kenwood_tmd710::image::ProgramMode;

    /// Operating state, not settings. See the doc comment.
    const VOLATILE: [u32; 5] = [0x0216, 0x0222, 0x0224, 0x0228, 0x022E];

    let src = std::env::var("D710_IMAGE").expect("set D710_IMAGE to a reference dump");
    let want = std::fs::read(&src).unwrap_or_else(|e| panic!("reading {src}: {e}"));
    assert_eq!(want.len(), 0x1_0000, "a reference dump is a 64 KiB addressed file");
    let commit = std::env::var("D710_RESTORE").is_ok_and(|v| v == "1");

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));
    let mut prog = ProgramMode::enter(&mut *p).expect("enter");

    let image = prog.read_image().expect("read the image");
    let have = image.as_addressed_bytes();

    // Contiguous runs of differing addresses, so the write is as narrow as the
    // change and no narrower.
    let mut runs: Vec<(u32, u32)> = vec![];
    for a in 0..0x1_0000u32 {
        let differs = have[a as usize] != want[a as usize]
            && image.slice(a as u16, 1).is_ok()
            && !VOLATILE.contains(&a);
        match runs.last_mut() {
            Some((_, end)) if differs && *end == a => *end = a + 1,
            _ if differs => runs.push((a, a + 1)),
            _ => {}
        }
    }

    let total: u32 = runs.iter().map(|(a, b)| b - a).sum();
    println!("\n{} differing run(s), {total} byte(s):", runs.len());
    for (a, b) in &runs {
        println!(
            "  0x{a:04X}..0x{:04X}  radio {} -> reference {}",
            b - 1,
            show(&have[*a as usize..*b as usize]),
            show(&want[*a as usize..*b as usize])
        );
    }
    let skipped: Vec<u32> =
        VOLATILE.into_iter().filter(|a| have[*a as usize] != want[*a as usize]).collect();
    if !skipped.is_empty() {
        println!(
            "  (skipped {} volatile operating-state byte(s): {})",
            skipped.len(),
            skipped.iter().map(|a| format!("0x{a:04X}")).collect::<Vec<_>>().join(", ")
        );
    }

    if runs.is_empty() {
        println!("\nNothing to restore — the radio already matches {src}.");
        return;
    }
    if !commit {
        println!("\nDry run. Set D710_RESTORE=1 to write these back.");
        return;
    }

    for (a, b) in &runs {
        for chunk_start in (*a..*b).step_by(256) {
            let n = 256.min(b - chunk_start) as usize;
            let data = &want[chunk_start as usize..chunk_start as usize + n];
            prog.write(chunk_start as u16, data)
                .unwrap_or_else(|e| panic!("write 0x{chunk_start:04X}: {e}"));
            // ⚠ This protocol acknowledges writes that did not commit.
            let back = prog
                .read(chunk_start as u16, if n == 256 { 0 } else { n as u8 })
                .unwrap_or_else(|e| panic!("read back 0x{chunk_start:04X}: {e}"));
            assert_eq!(back, data, "0x{chunk_start:04X} did not take the write");
        }
    }
    println!("\nRestored {total} byte(s) from {src}; every run read back clean.");
}

/// ## ✅ RUN AND PASSED on the real radio (s132)
///
/// 69 memories programmed from codeplug 5 (DEN ANALOG + CHEYENNE, dev DB), 31
/// channels skipped — every skip a DMR/D-STAR/YSF/P25 repeater this radio
/// cannot do. Pushed from the **app's own Program button**, not this harness.
///
/// **Verified four ways, in increasing independence:**
///
/// 1. per-memory read-back inside `program` — proves the radio echoed the write
/// 2. `d710_read_slots`: 000/034/068 populated, **069, 070, 500, 503 and 506
///    empty**, so the clear covered the whole range and a program is a replace
/// 3. ★★★ **the operator read 000, 034, 068 and 069 off the radio's own
///    screen** — the only step that asks the radio what it calls a slot rather
///    than comparing a read-back to the same computation that produced it. That
///    distinction is what made the BT-9000's "ladder step 3 PASSED" worthless.
/// 4. region diff of a full image dump against the pre-program reference
///
/// ### ★★ The region diff answered a question the operator asked first
///
/// *"Do I need to do a settings read first?"* No: the D710 takes the
/// `CodeplugProgrammer` branch of `program_radio`, which never reads
/// `non_channel_settings` — that lookup is in the `ImageProgrammer` branch this
/// radio does not implement. Proven rather than asserted:
///
/// - the **APRS block differed in 0 bytes**
/// - all **42 `MU` menu parameters** read back identical to the prior capture
/// - the only config-block movement was VFO / current-channel state, outside
///   every known settings offset (`beepon` `0x0350`, `beepvol` `0x0351`,
///   `bright` `0x0368`, PF keys `0x036B`-`0x0370`, `pwron` `0x02E0`)
///
/// That is the exact defect the BT-9000 shipped in reverse: there,
/// `carries_profile_settings` was false while the whole-image upload rewrote
/// the settings segment on every program. Here there is no image write at all.
///
/// ### ⚠ What this step did NOT test
///
/// The ladder's step 3 is "memories, **groups, group names, per-group
/// numbering**". This driver programs **flat memories only** — `preview`
/// reports `zones: 0` — so the groups half is untested because it is
/// unimplemented, not because it passed. The TM-D710 does have memory groups
/// (CHIRP maps group names at `0x7D00`). Recorded as a gap.
///
/// ### The radio was restored and the restore verified
///
/// `d710_restore_diff` wrote back 292 runs / 1325 bytes, every run read back
/// clean. A fresh dump then differed from the pre-program reference in **5
/// bytes, all of them the known volatile operating state, and 0 bytes across
/// the channel map, memories and names.**
///
/// **Hardware ladder step 3 — the full codeplug**, driven through the app's own
/// pipeline rather than a synthetic payload.
///
/// [`crate::commands::export::resolve_codeplug_payload`] is the exact function
/// `program_radio` calls, so what this hands the driver is what the button
/// hands it. Only the React form is skipped.
///
/// ⚠ This is a **full replace**: `program` clears every occupied slot the
/// codeplug does not fill, by design, so a program is never a merge. On this
/// radio it therefore overwrites the operator's memories. Two backups must
/// exist before it runs and both are cheap:
///
/// 1. `d710_program_mode_dump_full` — the whole image, restorable byte-wise by
///    [`d710_restore_diff`].
/// 2. `d710_dump_memories` — an `ME`/`MN` transcript over the *other* transport,
///    so a failure in one does not take the backup with it.
///
/// `program` also writes its own transcript backup before the first byte goes
/// out; this harness refuses to run unless the two above are on disk, because a
/// backup taken by the thing that is about to overwrite you is not independent.
///
/// **Dry run by default** — resolves, plans and prints, touching no port. Set
/// `D710_LADDER=1` to actually program.
///
/// ```text
/// CPM_DEV_DB=~/Library/.../com.ww8l.codeplugmagic.dev/codeplug_manager.sqlite3 \
/// CPM_CODEPLUG=5 D710_PORT=/dev/cu.usbserial-XXXX \
/// cargo test --lib d710_full_codeplug_ladder -- --ignored --nocapture
/// ```
#[tokio::test]
#[ignore = "requires a TM-D710 on the cable and the dev database — REPLACES every memory"]
async fn d710_full_codeplug_ladder() {
    use crate::commands::export::resolve_codeplug_payload;
    use crate::radios::driver::CodeplugProgrammer;

    let db = std::env::var("CPM_DEV_DB").expect("set CPM_DEV_DB to the dev sqlite3 path");
    let codeplug_id: i64 = std::env::var("CPM_CODEPLUG")
        .expect("set CPM_CODEPLUG to the codeplug id")
        .parse()
        .expect("CPM_CODEPLUG is not a number");
    let commit = std::env::var("D710_LADDER").is_ok_and(|v| v == "1");

    let pool = sqlx::SqlitePool::connect(&format!("sqlite:file:{db}?mode=ro"))
        .await
        .expect("open the dev db read-only");
    let resolved = resolve_codeplug_payload(&pool, codeplug_id).await.expect("resolve");
    let payload = resolved.payload();

    let driver = &super::kenwood_tmd710::DRIVER;
    let preview = driver.preview(&payload).expect("preview");
    println!(
        "\ncodeplug {codeplug_id} -> {}: {} channels to program, {} skipped",
        preview.radio,
        preview.channels,
        preview.skipped.len()
    );
    for s in &preview.skipped {
        println!("  skipped {:<20} {}", s.name, s.reason);
    }
    for w in &preview.warnings {
        println!("  ⚠ {w}");
    }

    if !commit {
        println!("\nDry run — nothing sent to the radio. Set D710_LADDER=1 to program.");
        return;
    }

    // ⚠ Independent backups, checked here rather than assumed. `program` takes
    // its own, but a backup written by the process that is about to overwrite
    // you is one failure away from being no backup at all.
    let sheet = concat!(env!("CARGO_MANIFEST_DIR"), "/../scratchpad/kenwood_tmd710");
    for f in ["memories.txt", "progfull-71022.bin"] {
        let p = format!("{sheet}/{f}");
        assert!(
            std::path::Path::new(&p).exists(),
            "refusing to program: the independent backup {p} is not on disk"
        );
    }

    let port = port_path();
    let backup_dir = std::path::PathBuf::from(format!("{sheet}/ladder-backups"));
    let report = driver.program(&port, &payload, &backup_dir).expect("program");
    println!(
        "\n{} written, {} cleared\nbackup: {}\n{}",
        report.channels_written, report.slots_cleared, report.backup_path, report.note
    );
}

/// How long the radio needs after `E` before it answers a live-mode command.
///
/// The two-transport settings write failed on its first `MU` after leaving
/// program mode — **silence**, not `?`, which is a different symptom from the
/// mid-line parser state [`super::kenwood_tmd710::ask_settling`] exists for.
/// Rather than sprinkle a retry over it, measure the gap: enter program mode,
/// read one block, leave, then ask `ID` after a delay, doubling until it answers.
///
/// A control read before the whole sequence proves the port was good to begin
/// with, so silence afterwards is the radio's answer and not a dead cable.
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_settling_after_program_mode() {
    use crate::radios::kenwood_tmd710::image::{ProgramMode, APRS_LIVE};
    use crate::radios::kenwood_tmd710::{ask, open_port};

    let path = port_path();
    println!("\n=== is it TIME, or is one command swallowed? ===\n");

    // Two arms, and they give different answers. If a long sleep BEFORE the
    // first command works, the radio needs time. If it still draws silence and
    // the *second* command works regardless of any sleep, the radio is
    // discarding exactly one command and a delay would never have fixed it.
    for pre_ms in [0u64, 100, 250, 400, 550, 700, 850, 1000, 1500] {
        let mut p = open_port(&path, super::kenwood_tmd710::BAUD).expect("open");
        let control = ask(&mut *p, "ID").expect("the control read before program mode");
        println!("sleep {pre_ms} ms before the first command (control ID = {control:?})");

        let mut pm = ProgramMode::enter(&mut *p).expect("enter");
        let _ = pm.read(APRS_LIVE, 0).expect("one block");
        pm.leave().expect("leave");

        std::thread::sleep(Duration::from_millis(pre_ms));
        for n in 1..=2 {
            match ask(&mut *p, "ID") {
                Ok(r) => {
                    println!("  command {n}: {r:?}");
                    break;
                }
                Err(_) => println!("  command {n}: silence"),
            }
        }
        drop(p);
        std::thread::sleep(Duration::from_millis(500));
    }
    println!("\n--- a long pre-sleep that still draws silence means it is not time\n");
}

/// Send one **bare** command and print the reply.
///
/// ⚠ The safety argument is enforced, not documented: on this protocol a command
/// with a parameter list WRITES and the bare form reads, so anything carrying a
/// space or a comma is refused here. `TX` (which keys the transmitter) and `MC`
/// (which moves the operator's current channel) are refused outright even bare.
///
/// `D710_ASK=CS`
#[test]
#[ignore = "requires a TM-D710 on the cable"]
fn d710_ask_readonly() {
    let cmd = std::env::var("D710_ASK").expect("set D710_ASK to one bare command, e.g. CS");
    let cmd = cmd.trim().to_ascii_uppercase();
    assert!(
        !cmd.contains(' ') && !cmd.contains(','),
        "{cmd:?} carries a parameter list, which on this radio WRITES. This harness reads."
    );
    assert!(
        !["TX", "MC"].contains(&cmd.as_str()),
        "{cmd} changes the radio: TX keys the transmitter, MC moves the current channel"
    );

    let path = port_path();
    let mut p = open(&path, 57600).expect("open");
    let _ = ask(&mut *p, "ID");
    let (text, raw) = ask(&mut *p, &cmd).expect("ask");
    println!("\n{cmd} -> {text:?}\n     raw = {raw:02X?}\n");
}

/// Hardware ladder step 4 — **a channel at each edge of the claimed coverage**,
/// through the shipped encoder, into a slot that was empty when the radio was
/// first read.
///
/// Non-destructive on purpose. The ladder's wording ("count what actually
/// landed against what the app reported") does not require a full program:
/// step 3 already proved the whole-codeplug bookkeeping on this radio. What is
/// *not* proved by step 3 is that the **encoder's own output** is accepted at
/// each edge, because Tim's 39 memories sit nowhere near them.
///
/// ⚠ It refuses to touch a slot that held a memory as-found — those are the
/// operator's and `memories.txt` is the only copy of them — and it clears the
/// slot again after each frequency, so the radio ends as it started.
#[test]
#[ignore = "requires a TM-D710 on the cable — writes one scratch memory slot"]
fn d710_band_probe() {
    use crate::radios::kenwood_tmd710::encode::encode_channel;
    use crate::radios::kenwood_tmd710::{open_port, write_memory};
    use crate::models::Channel;

    let slot: u16 = std::env::var("D710_SLOT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(504);

    let captured = std::fs::read_to_string("../scratchpad/kenwood_tmd710/memories.txt")
        .expect("no captured memories — refusing to write without the as-found copy");
    assert!(
        !captured.contains(&format!("ME {slot:03},")),
        "slot {slot:03} held a memory when the radio was first read; probe an empty one"
    );

    // The seed row's own numbers: both TX band edges, the receive-only extremes
    // measured by `d710_rx_band_sweep`, and one in the 220 gap the radio only
    // receives. Plus two that must be REFUSED, so a pass cannot be vacuous.
    const INSIDE: [f64; 7] = [118.0, 144.0, 148.0, 224.84, 430.0, 450.0, 523.995];
    const OUTSIDE: [f64; 2] = [117.995, 524.0];

    let path = port_path();
    let mut p = open_port(&path, super::kenwood_tmd710::BAUD).expect("open");
    let _ = ask(&mut *p, "ID");
    assert!(ask(&mut *p, "ID").expect("ID").0.contains("TM-D710"));

    let mut landed = Vec::new();
    let mut refused = Vec::new();
    for (mhz, expect_ok) in INSIDE
        .iter()
        .map(|f| (*f, true))
        .chain(OUTSIDE.iter().map(|f| (*f, false)))
    {
        let c = Channel {
            rx_freq: mhz,
            name_short: Some("EDGE".into()),
            mode: Some("FM".into()),
            ..Default::default()
        };
        let mem = match encode_channel(slot, &c) {
            Ok(m) => m,
            Err(e) => {
                println!("  {mhz:>10.3} MHz  encoder refused: {e}");
                refused.push(mhz);
                continue;
            }
        };
        match write_memory(&mut *p, &mem) {
            Ok(()) => {
                println!("  {mhz:>10.3} MHz  landed and read back");
                landed.push(mhz);
            }
            Err(e) => {
                println!("  {mhz:>10.3} MHz  radio refused: {e}");
                refused.push(mhz);
            }
        }
        // Give the slot back whatever happened.
        let _ = ask(&mut *p, &format!("ME {slot:03},C"));
        assert_eq!(
            ask(&mut *p, &format!("ME {slot:03}")).expect("read back").0,
            "N",
            "slot {slot:03} was not cleared after {mhz} MHz"
        );
        let _ = expect_ok;
    }

    println!("\n  landed:  {landed:?}\n  refused: {refused:?}\n");
    assert_eq!(
        landed.len(),
        INSIDE.len(),
        "a frequency inside the seeded coverage did not land — the seed claims \
         coverage the radio does not have, and channels there become silently \
         empty slots"
    );
    assert_eq!(
        refused.len(),
        OUTSIDE.len(),
        "a frequency outside the seeded coverage was accepted — the seed is \
         narrower than the radio, so real channels are being dropped"
    );
}
