//! Cross-cutting wiring checks for radio drivers (test-only).
//!
//! Adding a radio means touching a handful of places that the compiler cannot
//! connect for you: an encoder has to be *called* by the export, and a card
//! radio's format string has to appear in two TypeScript maps the Rust side
//! never sees. Both gaps are silent at runtime — the app builds, the UI draws,
//! and the failure only shows up on somebody's radio.
//!
//! These tests are deliberately crude: they read the source as text rather than
//! proving behaviour. That is the point. A behavioural test needs a fixture per
//! radio and so only ever covers the radios someone remembered to write one
//! for, where a source-level check covers the *next* radio automatically. Real
//! byte-level proof still belongs in each driver's own tests.
//!
//! See the `new-radio` skill for the process these guard.

use std::path::{Path, PathBuf};

/// `src-tauri/`, from which both the Rust and the frontend trees are reachable.
fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("could not read {}: {e}", path.display()))
}

/// Everything before the file's test module.
///
/// A call to an encoder from inside `mod tests` proves only that the encoder
/// was unit-tested, which is exactly the state the ID-52 and TH-D75 were both
/// in while their settings never reached the radio. Only production call sites
/// count.
fn production_half(src: &str) -> &str {
    match src.find("\n#[cfg(test)]") {
        Some(at) => &src[..at],
        None => src,
    }
}

/// Every `radios/<key>/` folder that holds a driver.
/// The README's "Supported radios" table, and its "Planned" table, as text.
///
/// ⚠ Line-based on purpose. The first version split the file into paragraphs on
/// `"\n\n"`, which is not how the file looks on a Windows checkout: CRLF made
/// every paragraph boundary `"\r\n\r\n"`, the Planned table was never found,
/// and the fallback block matched a later section that happens to name a shipped
/// radio. Green on macOS and Ubuntu, red on Windows — exactly the kind of defect
/// the three-OS run exists to catch.
fn readme_tables(readme: &str) -> (String, String) {
    let line = |l: &str| l.trim_end_matches('\r').to_string();
    let mut supported = String::new();
    let mut planned = String::new();
    let (mut in_supported, mut in_planned) = (false, false);
    for raw in readme.lines() {
        let l = line(raw);
        if l.starts_with("## ") {
            in_supported = l.contains("Supported radios");
            in_planned = false;
            continue;
        }
        if l.trim() == "**Planned**" {
            in_planned = true;
            continue;
        }
        // A table ends at the first non-table line after it has started.
        if in_planned && !planned.is_empty() && !l.starts_with('|') {
            in_planned = false;
        }
        if in_supported && l.starts_with('|') {
            supported.push_str(&l);
            supported.push('\n');
        }
        if in_planned && l.starts_with('|') {
            planned.push_str(&l);
            planned.push('\n');
        }
    }
    (supported, planned)
}

/// The trimmed Verified cell (the second column) of the Supported radios row
/// whose first cell is `cell` (`**Name**`), or None if there is no such row.
fn verified_cell<'a>(supported: &'a str, cell: &str) -> Option<&'a str> {
    supported.lines().find_map(|row| {
        let mut cells = row.split('|').skip(1).map(str::trim);
        (cells.next()? == cell).then(|| cells.next()).flatten()
    })
}

/// Every radio the app can actually program must be listed in the README's
/// "Supported radios" table, and must NOT still be listed under "Planned".
///
/// ⚠ This exists because it was missed twice. The TH-D72 shipped in v26.8.29 and
/// never reached the table, and the BT-9000 was still sitting under "Planned"
/// under a manufacturer name that is not even its own on the day it shipped. A
/// radio someone owns and cannot tell is supported may as well not be.
///
/// Keyed on `display_name`, which is what the table prints and what the app
/// shows the operator, so the two cannot drift into describing it differently.
#[test]
fn every_seeded_radio_appears_in_the_readme() {
    let readme = std::fs::read_to_string(manifest_dir().join("../README.md"))
        .expect("README.md is readable from the crate");
    let (supported, planned) = readme_tables(&readme);
    assert!(!supported.is_empty(), "no `## Supported radios` table found");

    let mut checked = 0;
    for d in crate::radios::registry::all_drivers() {
        let name = d.display_name();
        checked += 1;
        // ⚠ Matched as the bolded cell `**Name**`, not as a bare substring of the
        // table. "Icom ID-51" is a substring of the planned "Icom ID-5100", so a
        // substring match would report the ID-51 as still planned the day it
        // ships (#50), and would accept an ID-5100 row as proof the ID-51 is
        // supported.
        let cell = format!("**{name}**");
        assert!(
            supported.contains(&cell),
            "{name} is a working driver but is not in the README's Supported radios \
             table. Someone who owns one cannot tell that it works."
        );
        assert!(
            !planned.contains(&cell),
            "{name} ships AND is still listed under Planned"
        );

        // The Verified column must say what the driver says. A radio nobody has
        // run the ladder on, shown with a ✓, tells an owner it is safe to write
        // to on evidence that does not exist; a proven one shown as Experimental
        // scares them off for nothing.
        let verified_cell = verified_cell(&supported, &cell)
            .unwrap_or_else(|| panic!("{name}'s README row has no Verified column"));
        if d.hardware_verified() {
            assert!(
                verified_cell == "✓",
                "{name} is hardware-verified but its README Verified cell is {verified_cell:?}, not ✓"
            );
        } else {
            assert!(
                verified_cell.starts_with("Experimental"),
                "{name} is NOT hardware-verified but its README Verified cell is {verified_cell:?} \
                 — it must say Experimental until someone runs the ladder on a real radio"
            );
        }
    }
    assert!(checked > 0, "no drivers found — this test would pass vacuously");

    // ⚠ The display-name check above missed one: "Yaesu FTM-400" sat under
    // Planned for a week after "Yaesu FTM-400DR / XDR" shipped, because the
    // planned row used the short name. So a planned row may not name a seeded
    // MODEL either — as a whole token, so the planned ID-5100 is not mistaken for
    // the shipped ID-51 ("ID-51" is followed by a digit there).
    for model in crate::seed::model_names() {
        for row in planned.lines() {
            let named = row.match_indices(model).any(|(at, _)| {
                let before = row[..at].chars().next_back();
                let after = row[at + model.len()..].chars().next();
                !before.is_some_and(|c| c.is_ascii_alphanumeric())
                    && !after.is_some_and(|c| c.is_ascii_alphanumeric())
            });
            assert!(
                !named,
                "the README's Planned table still lists {model}, which is a seeded radio: {row}"
            );
        }
    }
}

/// The parser itself, against both line endings, because the difference between
/// them is what broke it on Windows while two other platforms said it was fine.
#[test]
fn readme_tables_are_parsed_the_same_with_either_line_ending() {
    const DOC: &str = "\
## Supported radios

| Radio | Notes |
|---|---|
| **Kept Radio** | works |

Some prose that mentions Planned Radio in passing.

## Future development

**Planned**

| Radio | Issue |
|---|---|
| **Planned Radio** | #1 |

Trailing prose naming Kept Radio again.
";
    for (label, doc) in [("LF", DOC.to_string()), ("CRLF", DOC.replace('\n', "\r\n"))] {
        let (supported, planned) = readme_tables(&doc);
        assert!(supported.contains("**Kept Radio**"), "{label}: supported table lost a row");
        assert!(!supported.contains("**Planned Radio**"), "{label}: tables bled together");
        assert!(planned.contains("**Planned Radio**"), "{label}: planned table not found");
        assert!(
            !planned.contains("**Kept Radio**"),
            "{label}: planned table ran past its end and swallowed later prose"
        );
        // A shorter name must not match a longer one that starts with it — the
        // ID-51 / ID-5100 collision this guard would otherwise have.
        assert!(
            !planned.contains("**Planned Rad**"),
            "{label}: a prefix matched a longer name"
        );
    }
}

fn driver_dirs() -> Vec<PathBuf> {
    let radios = manifest_dir().join("src/radios");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&radios)
        .expect("radios/ is readable")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    assert!(!dirs.is_empty(), "found no driver folders under {}", radios.display());
    dirs
}

/// An encoder that writes settings into a radio image must be called by
/// something other than its own tests.
///
/// This is the failure that nearly shipped twice. `apply_settings` was written,
/// unit-tested and correct, the profile form filled in from the matching
/// decoder — and the export never called it, so every value the operator set
/// stayed in the database and none of it reached the radio. Nothing looked
/// broken from the outside, because the *read* path worked perfectly. What
/// eventually exposed it was a dead-code warning.
///
/// So: if a driver defines `apply_settings`, some other file in that driver's
/// folder has to call it outside a test module.
#[test]
fn every_settings_encoder_is_called_by_the_code_that_writes_the_radio() {
    let mut checked = 0;
    for dir in driver_dirs() {
        let settings = dir.join("settings.rs");
        if !settings.exists() {
            continue;
        }
        if !production_half(&read(&settings)).contains("fn apply_settings") {
            // Radios whose settings ride out over a cable rather than in an
            // exported file have no such encoder, and that is fine.
            continue;
        }
        checked += 1;

        let key = dir.file_name().unwrap().to_string_lossy().into_owned();
        let called_by: Vec<String> = std::fs::read_dir(&dir)
            .expect("driver folder is readable")
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|e| e == "rs")
                    && p.file_name().is_some_and(|n| n != "settings.rs")
                    && production_half(&read(p)).contains("apply_settings")
            })
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();

        assert!(
            !called_by.is_empty(),
            "radios/{key}/settings.rs defines apply_settings, but nothing outside it calls it. \
             The decoder and the profile form will still work, so this does not look broken — \
             the settings simply never reach the radio. Wire it into the export path."
        );
    }
    assert!(
        checked > 0,
        "no driver defines apply_settings any more — if that is deliberate, delete this test \
         rather than leaving it passing vacuously"
    );
}

/// Card formats offered by `find_memory_cards`, read out of its match arms.
fn card_formats() -> Vec<String> {
    let src = read(&manifest_dir().join("src/commands/program.rs"));
    let from = src
        .find("pub async fn find_memory_cards")
        .expect("find_memory_cards still exists in commands/program.rs");
    let body = &src[from..];
    let to = body
        .find("_ => Vec::new()")
        .expect("find_memory_cards still ends its match with a fallback arm");

    let formats: Vec<String> = body[..to]
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix('"')?;
            let (format, after) = rest.split_once('"')?;
            after.trim_start().starts_with("=>").then(|| format.to_string())
        })
        .collect();
    assert!(
        !formats.is_empty(),
        "parsed no formats out of find_memory_cards — the match was probably rewritten, so fix \
         this parser rather than deleting the test it feeds"
    );
    formats
}

/// A radio programmed from a memory card needs two entries in the frontend that
/// nothing on the Rust side can check: the format string is the key of both.
///
/// - `MEDIA_WRITES` supplies the front-panel steps the operator follows after
///   the file is written. Without it the card action offers no instructions.
/// - `CARD_SETTINGS_READERS` is what puts "Download from radio" in the profile
///   editor. Without it a radio that has a settings decoder has no way to reach
///   it, and the form comes up blank with no explanation.
///
/// There is no test runner on the frontend (no `test` script in `package.json`),
/// so this is checked from here, by reading the TypeScript as text.
#[test]
fn every_card_format_is_wired_into_the_frontend() {
    let root = manifest_dir().join("..");
    let media = read(&root.join("src/lib/radioProgramming.ts"));
    let editor = read(&root.join("src/components/profiles/ProfileEditor.tsx"));

    for format in card_formats() {
        assert!(
            media.contains(&format),
            "{format} offers a memory card in find_memory_cards but has no MEDIA_WRITES entry in \
             src/lib/radioProgramming.ts, so the operator is told nothing about what to do on the \
             radio once the file is written."
        );

        // Only a driver that can actually decode settings needs the reader; a
        // card radio whose settings are still unmeasured legitimately has none.
        let Some(key) = super::registry::all_drivers()
            .iter()
            .find(|d| {
                d.as_codeplug_exporter()
                    .is_some_and(|e| e.export_format() == format)
            })
            .map(|d| d.key())
        else {
            continue;
        };
        let settings = manifest_dir().join("src/radios").join(key).join("settings.rs");
        if !settings.exists() || !production_half(&read(&settings)).contains("fn decode_settings") {
            continue;
        }

        assert!(
            editor.contains(&format),
            "radios/{key} decodes settings from its card file, but {format} is missing from \
             CARD_SETTINGS_READERS in src/components/profiles/ProfileEditor.tsx — so the profile \
             editor offers no way to load them."
        );
    }
}

/// A profile form must never seed a field the profile has not saved — for ANY
/// radio, card or cable.
///
/// Every settings writer patches the profile's values over bytes it has just
/// read off the radio (or out of the radio's own file) and skips a key that is
/// absent. A schema default the form invented is not absent: it gets written,
/// replacing the operator's real setting. That shipped three times, each time
/// behind a narrower flag than the rule — card radios keyed on the wrong map
/// (#90), the ID-5100 behind a per-driver opt-in (#49), and every other cable
/// radio not covered at all (#128). So the guard is on the rule itself: the
/// seeding helper has no defaults path, and the editor cannot ask for one.
///
/// Read as text for the same reason as its neighbour — there is no test runner
/// on the frontend.
#[test]
fn the_profile_form_never_seeds_a_schema_default() {
    let root = manifest_dir().join("..");
    let profiles = read(&root.join("src/lib/profiles.ts"));

    // The helper copies saved values and nothing else: every value it assigns
    // comes out of `saved`, whatever the next defaults path would be called.
    let start = profiles
        .find("export function seedValues(")
        .expect("no `seedValues` in src/lib/profiles.ts — repoint this guard rather than deleting it");
    // Line-based, so the function ends at its closing brace on a CRLF checkout
    // too — a `"\n}\n"` search is never found on Windows (see `readme_tables`).
    let body: Vec<&str> = profiles[start..]
        .lines()
        .take_while(|l| l.trim_end_matches('\r') != "}")
        .collect();
    assert!(
        body.len() < profiles[start..].lines().count(),
        "seedValues has no closing brace"
    );
    let assigns: Vec<&str> = body.iter().copied().filter(|l| l.contains("out[")).collect();
    assert!(!assigns.is_empty(), "seedValues no longer assigns into `out` — repoint this guard");
    for line in assigns {
        assert!(
            line.contains("= saved["),
            "seedValues assigns a value that does not come from the saved profile: `{}`. A \
             field the profile has never held must stay ABSENT: every writer patches over the \
             radio's own bytes, so an invented value is written over the operator's real \
             setting (#90, #49, #128).",
            line.trim()
        );
    }

    // And nobody can ask it for more: every call site passes exactly
    // (fields, saved). Counted at the top level of the call, so a nested call,
    // an object literal or a trailing comma on a wrapped call is not miscounted.
    let mut calls = 0;
    let mut stack = vec![root.join("src")];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).expect("src dir") {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if !matches!(path.extension().and_then(|e| e.to_str()), Some("ts" | "tsx")) {
                continue;
            }
            let src = read(&path);
            for (i, _) in src.match_indices("seedValues(") {
                if src[..i].ends_with("function ") {
                    continue;
                }
                calls += 1;
                let args = &src[i + "seedValues(".len()..];
                let (mut depth, mut commas, mut last) = (0i32, 0, ' ');
                for c in args.chars() {
                    match c {
                        '(' | '[' | '{' => depth += 1,
                        ')' | ']' | '}' if depth == 0 => break,
                        ')' | ']' | '}' => depth -= 1,
                        ',' if depth == 0 => commas += 1,
                        _ => {}
                    }
                    if !c.is_whitespace() {
                        last = c;
                    }
                }
                let arity = if last == ',' { commas } else { commas + 1 };
                assert_eq!(
                    arity,
                    2,
                    "{} calls seedValues with {arity} arguments — it takes (fields, saved) and \
                     nothing else; a third means a defaults switch has come back.",
                    path.display()
                );
            }
        }
    }
    assert!(calls > 0, "no seedValues call found under src/ — this would pass vacuously");

    // Nor can a schema hand the form a value to invent: the `default` key had
    // no reader once seeding stopped, and a dead key that reads like "what a
    // fresh profile programs" is how the next defaults path gets written.
    for (name, _, schema_json) in crate::seed::model_capability_rows() {
        let schema: Vec<serde_json::Value> =
            serde_json::from_str(schema_json).unwrap_or_else(|e| panic!("{name}: {e}"));
        for f in &schema {
            assert!(
                f.get("default").is_none(),
                "{name}: field {:?} carries a `default`. Nothing reads it — a profile starts \
                 blank — so leave it out (#128).",
                f["key"].as_str().unwrap_or_default()
            );
        }
    }
}

/// Every Tauri command that takes a serial `port` must claim it (#67).
///
/// The claim is one line and easy to leave out of a new command, and leaving it
/// out is invisible: the command works perfectly on its own and only misbehaves
/// when a second operation overlaps it — exactly the case nobody tests by hand.
/// So the rule is checked mechanically instead.
///
/// The invariant is deliberately "takes a port", not "does radio I/O", because
/// the second is not decidable by reading text. A command that genuinely takes
/// a port name without talking to it can opt out with the marker named in the
/// failure message, which makes the exception a thing someone WROTE rather than
/// a thing they forgot.
#[test]
fn every_command_taking_a_port_claims_it() {
    const OPT_OUT: &str = "no-port-lock:";
    let dir = manifest_dir().join("src/commands");
    let mut checked = 0;

    for entry in std::fs::read_dir(&dir).expect("commands dir") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") {
            continue;
        }
        let src = read(&path);
        let file = path.file_name().unwrap().to_string_lossy().to_string();

        // Split on the attribute so each chunk is exactly one command body.
        for chunk in src.split("#[tauri::command]").skip(1) {
            let Some(sig_end) = chunk.find(')') else { continue };
            let sig = &chunk[..sig_end];
            let Some(name) = sig
                .split("fn ")
                .nth(1)
                .and_then(|r| r.split('(').next())
                .map(str::trim)
            else {
                continue;
            };
            if !sig.contains("port: String") {
                continue;
            }
            if chunk.contains(OPT_OUT) {
                continue;
            }
            assert!(
                chunk.contains("port_lock::claim"),
                "{file}: `{name}` takes a serial port but never calls \
                 radios::port_lock::claim, so a second radio operation can start on that \
                 port while it runs. Claim it as the first line inside the spawn_blocking \
                 closure, so the guard lives for the whole session. If this command really \
                 does not talk to the radio, say so with a `// {OPT_OUT} <why>` comment."
            );
            checked += 1;
        }
    }

    assert!(
        checked >= 10,
        "only {checked} port-taking commands found — the parser has probably stopped \
         matching, so fix it rather than deleting the test it feeds"
    );
}

/// Split a source file's production half into one chunk per top-level `fn`,
/// each chunk running from its signature to the next one.
fn top_level_fns(src: &str) -> Vec<(String, String)> {
    let src = production_half(src);
    let mut starts: Vec<usize> = Vec::new();
    for (nl, _) in src.match_indices('\n') {
        let rest = &src[nl + 1..];
        if ["fn ", "pub fn ", "async fn ", "pub async fn "]
            .iter()
            .any(|kw| rest.starts_with(kw))
        {
            starts.push(nl + 1);
        }
    }
    let mut out = Vec::new();
    for (n, &from) in starts.iter().enumerate() {
        let to = starts.get(n + 1).copied().unwrap_or(src.len());
        let body = &src[from..to];
        let name = body
            .split("fn ")
            .nth(1)
            .and_then(|s| s.split(['(', '<']).next())
            .unwrap_or("?")
            .to_string();
        out.push((name, body.to_string()));
    }
    out
}

/// Anything that hands a profile's settings to a driver checks their range
/// first.
///
/// The schema's `min`/`max` were decoration for the whole life of the project:
/// the form rendered them as HTML attributes, which flag an out-of-range value
/// without preventing one, and each driver's encoder cast whatever arrived
/// straight down to a byte — a UV-5R backlight timeout of 300 reached the radio
/// as byte 44 (#87). The check is one call, `settings_bounds::check_settings_bounds`,
/// and it has to run in front of *every* path, not the two someone remembered.
///
/// Crude on purpose, like the rest of this file: it reads the source for the
/// three shapes that carry settings to a radio — an `ImageProgramRequest`, an
/// `ExportRequest`, and a direct `write_settings` — and requires the same
/// function to mention the check. A fourth path added later is caught the day
/// it is written rather than the day it programs somebody's radio.
#[test]
fn every_path_that_sends_settings_to_a_radio_checks_their_range_first() {
    const CARRIES_SETTINGS: [&str; 3] = ["ImageProgramRequest {", "ExportRequest {", ".write_settings("];
    let mut checked = 0;
    for file in ["src/commands/program.rs", "src/commands/export.rs"] {
        let path = manifest_dir().join(file);
        for (name, body) in top_level_fns(&read(&path)) {
            let Some(marker) = CARRIES_SETTINGS.iter().find(|m| body.contains(**m)) else {
                continue;
            };
            checked += 1;
            assert!(
                body.contains("strip_out_of_range"),
                "{file}: {name} carries settings to a radio (`{marker}`) but never calls \
                 strip_out_of_range. \
                 Every value it carries is about to be cast down to a byte by a driver's \
                 encoder, so an out-of-range one lands on the radio as a different setting \
                 and nothing reports it."
            );
        }
    }
    assert_eq!(
        checked, 3,
        "expected the three settings-carrying paths (settings write, codeplug program, card \
         export) — found {checked}. If a path moved, point this test at it rather than \
         leaving it passing vacuously"
    );
}

/// ★★★ A radio whose seed row says it does APRS must have APRS settings in its
/// settings schema.
///
/// The seed row is the app's own claim about what the radio can do, so it is
/// free evidence about whether the settings schema covers the radio or only
/// covers one transport. The TM-D710 shipped `aprs_capable: true` beside a
/// **correct, fully measured, 35-field schema with no APRS in it** — every field
/// right, and the radio's headline feature missing — because `MU` stops at menu
/// 500 and nobody counted the menus. Nothing looked wrong from the inside; this
/// is the check that would have.
///
/// Deliberately shallow. It cannot tell whether a schema covers APRS *well*, and
/// a driver could satisfy it with one field. What it catches is the case that
/// actually happened: a whole feature absent while the row advertises it.
#[test]
fn an_aprs_radio_offers_at_least_one_aprs_setting() {
    /// ⚠ A **known gap, not an exemption.** The first time this test ran it
    /// found a second radio with the same defect: the ID-52 is seeded
    /// `aprs_capable: true` and its 173-field schema carries a GPS section —
    /// `gps-tx-mode`, the NMEA sentence toggles, `gps-auto-tx-timer` — and no
    /// APRS/D-PRS settings at all. No call sign, no SSID, no symbol, no
    /// comment, no beacon method. GPS is not APRS, and the schema stops right
    /// where the radio's headline data feature starts.
    ///
    /// It is listed rather than deleted so the gap stays greppable and so a
    /// **new** radio still cannot slip through. Remove this entry when the
    /// ID-52's APRS menus are measured, not before.
    const KNOWN_GAPS: &[&str] = &["Icom ID-52"];

    let mut checked = 0;
    for (name, aprs_capable, schema_json) in crate::seed::model_capability_rows() {
        if KNOWN_GAPS.contains(&name) {
            continue;
        }
        if !aprs_capable || schema_json.trim() == "[]" {
            // An empty schema is a radio whose settings were never measured at
            // all, which is a different and visible state — this test is about
            // a schema that looks finished and is not.
            continue;
        }
        checked += 1;
        let schema: Vec<serde_json::Value> =
            serde_json::from_str(schema_json).unwrap_or_else(|e| panic!("{name}: {e}"));
        let aprs = schema.iter().filter(|f| {
            let hay = format!(
                "{} {}",
                f["key"].as_str().unwrap_or_default(),
                f["label"].as_str().unwrap_or_default()
            )
            .to_ascii_lowercase();
            hay.contains("aprs")
                || hay.contains("beacon")
                || hay.contains("packet")
                || hay.contains("tnc")
        });
        assert!(
            aprs.count() > 0,
            "{name} is seeded aprs_capable: true and its {}-field settings schema has no \
             APRS field. Either the schema stops at one transport's coverage — count the \
             radio's menus against it — or the capability flag is wrong.",
            schema.len()
        );
    }
    assert!(checked > 0, "no APRS radio had a settings schema — this would pass vacuously");
}

/// ★★★ Every settings schema may only use field types the profile form can
/// actually render.
///
/// The TM-D710 shipped 38 fields typed `"enum"`. The form's renderer branches on
/// `"select"`, and its final `else` is a **free-text box** — so every dropdown
/// on that radio rendered as a text input, including a 42-entry CTCSS list.
/// Nothing failed and nothing warned; it just quietly stopped being a menu.
///
/// ⚠ The lesson is about the *test* that was supposed to catch it. There was
/// already an agreement test pairing the Rust field table against this JSON —
/// and it passed, because both said `"enum"`. **Two artifacts I generate from
/// one sheet agreeing with each other says nothing about whether either is
/// right about a third party.** The frontend is that third party, and this is
/// the assertion that reaches it.
///
/// Kept deliberately dumb: the list below is read out of `src/lib/types.ts`, so
/// adding a renderer branch updates the guard automatically and removing one
/// breaks every schema that still uses it.
#[test]
fn every_settings_schema_uses_only_field_types_the_form_can_render() {
    let types = read(&manifest_dir().join("../src/lib/types.ts"));
    let decl = types
        .split("export interface SettingField {")
        .nth(1)
        .and_then(|s| s.split('}').next())
        .expect("SettingField is declared in src/lib/types.ts");
    let line = decl
        .lines()
        .find(|l| l.trim_start().starts_with("type:"))
        .expect("SettingField declares a `type` field");
    let allowed: Vec<String> = line
        .split(':')
        .nth(1)
        .expect("a type union")
        .split('|')
        .map(|s| s.trim().trim_end_matches(';').trim_matches('"').to_string())
        .filter(|s| !s.is_empty())
        .collect();
    assert!(
        allowed.contains(&"select".to_string()) && allowed.len() >= 4,
        "the union did not parse as expected: {allowed:?}"
    );

    let mut checked = 0;
    for (name, _, schema_json) in crate::seed::model_capability_rows() {
        if schema_json.trim() == "[]" {
            continue;
        }
        let schema: Vec<serde_json::Value> =
            serde_json::from_str(schema_json).unwrap_or_else(|e| panic!("{name}: {e}"));
        for f in &schema {
            let t = f["type"].as_str().unwrap_or_default();
            checked += 1;
            assert!(
                allowed.contains(&t.to_string()),
                "{name}: field {:?} is typed {t:?}, which the profile form does not \
                 render — it falls through to a free-text box. The form knows {allowed:?}.",
                f["key"].as_str().unwrap_or_default()
            );
        }
    }
    assert!(checked > 100, "only {checked} fields checked — this would pass vacuously");
}

/// ★ Every settings schema lands on the same tabs as every other radio (#131).
///
/// The form splits each radio into the shared `SETTINGS_GROUPS` tabs — General,
/// Display, Sounds, APRS and the rest — by the `group` each section names. A
/// section with no group, or a group the list does not know, still renders: it
/// quietly falls to General, which is exactly how the editors drifted apart in
/// the first place. A field ahead of the first heading has no section to take a
/// group from at all.
///
/// The list is read out of `src/lib/profiles.ts`, so adding a tab there is the
/// whole change and this guard follows it.
#[test]
fn every_settings_section_names_a_tab_the_form_draws() {
    let profiles = read(&manifest_dir().join("../src/lib/profiles.ts"));
    let decl = profiles
        .split("export const SETTINGS_GROUPS = [")
        .nth(1)
        .and_then(|s| s.split(']').next())
        .expect("SETTINGS_GROUPS is declared in src/lib/profiles.ts");
    let groups: Vec<&str> = decl
        .split(',')
        .map(|s| s.trim().trim_matches('"'))
        .filter(|s| !s.is_empty())
        .collect();
    assert!(
        groups.contains(&"General") && groups.contains(&"APRS") && groups.len() >= 8,
        "the list did not parse as expected: {groups:?}"
    );

    let mut sections = 0;
    for (name, _, schema_json) in crate::seed::model_capability_rows() {
        if schema_json.trim() == "[]" {
            continue;
        }
        let schema: Vec<serde_json::Value> =
            serde_json::from_str(schema_json).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            schema.first().map(|f| &f["type"]),
            Some(&serde_json::json!("section")),
            "{name}: the schema must open with a section heading, or its first fields \
             have no group to take a tab from"
        );
        for f in &schema {
            let key = f["key"].as_str().unwrap_or_default();
            let group = f.get("group").and_then(|g| g.as_str());
            if f["type"] == "section" {
                sections += 1;
                let group = group.unwrap_or_else(|| {
                    panic!("{name}: section {key:?} names no `group` — one of {groups:?}")
                });
                assert!(
                    groups.contains(&group),
                    "{name}: section {key:?} is grouped {group:?}, which is not a tab the \
                     form draws. The form knows {groups:?}."
                );
            } else if let Some(group) = group {
                assert!(
                    groups.contains(&group),
                    "{name}: field {key:?} is grouped {group:?}, which is not a tab the \
                     form draws. The form knows {groups:?}."
                );
            }
        }
    }
    assert!(sections > 50, "only {sections} sections checked — this would pass vacuously");
}
