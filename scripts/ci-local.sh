#!/usr/bin/env bash
#
# Local equivalent of .github/workflows/ci.yml, minus the OS matrix — it runs
# whatever platform you're sitting at. Wired to the pre-push hook so breakage is
# caught before it is pushed. This is the only macOS check a branch gets before
# it reaches main: ci.yml is Linux and Windows, and ci-macos.yml (which runs this
# same script) only runs on main or by hand.
#
# Keep the step list below in sync with ci.yml.
#
# Usage: npm run ci   (or ./scripts/ci-local.sh)

set -euo pipefail

cd "$(dirname "$0")/.."

step() { printf '\n\033[1;34m==>\033[0m \033[1m%s\033[0m\n' "$1"; }

start=$(date +%s)

# CI always uses the current stable Rust. A Mac on an older one can pass here
# while main fails (2026-08-22: 1.96 here, 1.98 there). Warn, never block: being
# offline or not using rustup is no reason to refuse a push. `rustup check` can
# exit non-zero just because an update exists, so only its output is read.
stale_rust=""
if command -v rustup >/dev/null 2>&1; then
  stale_rust="$(rustup check 2>/dev/null | grep -i '^stable.*update available' || true)"
fi
warn_stale_rust() {
  [ -n "$stale_rust" ] || return 0
  printf '\n\033[1;34m==> WARNING:\033[0m \033[1mRust is behind the stable version CI uses\033[0m\n'
  printf '    %s\n    Update with: rustup update stable\n' "$stale_rust"
}
# On exit, so it is the last thing on screen whether the checks pass or fail.
trap warn_stale_rust EXIT

step "Build frontend (tsc + vite)"
npm run build

step "cargo check --all-targets"
(cd src-tauri && cargo check --all-targets)

step "cargo test"
(cd src-tauri && cargo test)

# Fatal, matching ci.yml. The pre-existing warnings were cleared in #91, so a
# new one is now a real signal rather than noise on an already-dirty list.
step "cargo clippy --all-targets -- -D warnings"
(cd src-tauri && cargo clippy --all-targets -- -D warnings)

printf '\n\033[1;32m==> CI passed\033[0m (%ss)\n' "$(( $(date +%s) - start ))"
