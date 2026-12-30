# CodePlug Magic — working notes for Claude

A Tauri v2 desktop app (React + TypeScript frontend, Rust backend, SQLite via
`sqlx`) that builds ham-radio codeplugs and programs radios over USB, over a
serial cable, or through the microSD card the radio itself writes.

`CONTRIBUTING.md` is the contributor-facing guide — tech stack, setup, project
layout, and the wiring checklist for a new driver. It is accurate; read it
rather than re-deriving any of it.

## Adding or extending a radio

**Load the `new-radio` skill before starting.** It carries the eight-step
process the last three radios were built with, the gate that has to be true
before each step, and the traps that have already cost real hardware time —
including a failure that reached a physical radio and one that caused a factory
reset. Reading it first is cheaper than rediscovering any of them.

That applies to a new-radio issue (they carry the `new-radio` label), and to any
substantial work under `src-tauri/src/radios/`.

## Standing workflow

- **⚠⚠ Build. Do not commit, do not push, do not run `/code-review`. Stop and
  say the work is ready.** Tim, 2026-09-06: *"Just build the thing and when I'm
  ready to push I'll ask for code review."* Committing and pushing are **his
  calls, on his timing** — `/code-review` is a command he invokes when he is ready
  to push, not a step for this agent to run on its own.

  ⚠ The failure this replaces is real: in s134 this agent finished each piece of
  work, ran `npm run ci`, committed and pushed — five times, unasked — and Tim's
  objection ("you just haul off and start doing CI") was about being moved past,
  not about which checks ran. A green `npm run ci` is not permission to commit and
  is not a review; it runs the tests that already exist, so it cannot find the bug
  nobody thought to test for.

  So: finish the work, leave it in the working tree, and report what changed and
  what is unverified. Commit only when asked, and push only when asked.
- **Verify in dev, then commit, then push.** `npm run tauri:dev` runs against a
  separate `.dev` app identifier, so dev never shares the production database.
- **CI is free and unmetered.** The repo went public on 2026-08-22, so standard
  runners cost nothing. Don't shape work around saving Actions minutes; the old
  rules here did, and they cost verification instead. CI runs on
  pull requests and pushes to `main`, on Linux and Windows. macOS is its own
  workflow (`ci-macos.yml`), on `main` or by hand, because GitHub often has no
  Mac free and that was failing pull requests. Never put it back in `ci.yml`.
- **Open a PR for finished work.** One branch, one PR — CI checks it on
  Linux and Windows before it lands, which is the point: a branch that has never been
  verified anywhere but the author's Mac should not reach `main`. This reverses
  the old rule, which existed only because a PR cost metered minutes.
- **⚠ A radio model is finished work only when the whole model is done.** Keep
  pushing the branch — that is what runs CI — but do not open a PR per phase or
  per hardware step, and do not treat an open one as something to keep
  merge-ready commit by commit. One PR, opened when the radio is essentially
  complete: channels and settings both working, the hardware ladder climbed.
- **`main` is still verified on its own.** CI runs on push to `main` as well, so
  a merge of two green branches gets checked as the combination — this project
  has shipped bugs that existed nowhere else. Landing by local merge is still
  possible and still safe for something trivial, but the PR is the default.
- **The pre-push hook is still worth having.** `npm run ci` gives you the answer
  in 40 seconds instead of waiting on runners, but it is also the only
  macOS check before `main`. It warns when the local Rust is behind the `stable`
  CI uses; run `rustup update stable` when it does. On Tim's Mac a pass is posted
  to the pull request as "macOS (local)", but only from a clean tree. Never
  register a self-hosted runner: the repo is public and forks could use it.
- **Never run `cargo fmt`.** It reformats 44 files and nothing in CI or the hook
  checks formatting. Hand-format new code to match its surroundings.
- **Migrations are immutable once applied.** Editing one panics the app at
  startup with a checksum mismatch. Add the next-numbered file instead.
- **`scratchpad/` is gitignored** — reverse-engineering notes, radio captures
  and measurement sheets live there and exist only on the machine that made
  them. Anything that must survive belongs in committed source or in a doc.

## Hardware claims

Nothing about a radio is verified until the radio says so. A protocol note
inherited from another model, a value read back from the tool that wrote it, and
two samples that happen to agree are all unverified — each of those three has
been wrong here. Say plainly which parts of a change were confirmed on hardware
and which were not.

Radios come in two classes (Tim, 2026-11-29): **Hardware verified** and
**Experimental** — a driver built from research and CHIRP alone, for a radio
nobody here owns. `RadioDriver::hardware_verified()` says which (it has no
default), the README's Verified column must agree (`wiring.rs` enforces it), and
the app labels experimental radios and warns before every write. The `new-radio`
skill §9 is how an experimental driver is built and how it gets promoted.
