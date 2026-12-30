#!/usr/bin/env bash
#
# Report a passed local run to GitHub as a "macOS (local)" commit status, so a
# pull request shows a Mac result without GitHub ever running anything on this
# Mac. (A self-hosted runner would: on a public repo a fork's pull request can
# edit the workflow and send its own job to it.)
#
# Started in the background by .githooks/pre-push. The hook runs before the push
# itself, and GitHub refuses a status for a commit it does not have yet, so this
# waits for the commit to arrive and gives up if it never does (a failed push).
#
# Usage: post-mac-status.sh <owner/repo> <sha>

set -uo pipefail

repo="$1"
sha="$2"

for _ in $(seq 60); do
  if gh api "repos/$repo/commits/$sha" --silent 2>/dev/null; then
    if gh api "repos/$repo/statuses/$sha" --silent \
      -f state=success \
      -f context='macOS (local)' \
      -f description="npm run ci passed before push, Rust $(rustc --version | cut -d' ' -f2)"
    then
      echo "$(date '+%F %T') posted $sha to $repo"
      exit 0
    fi
    echo "$(date '+%F %T') GitHub refused the status for $sha on $repo"
    exit 1
  fi
  sleep "${POLL_SECONDS:-5}"
done
echo "$(date '+%F %T') gave up: $sha never appeared on $repo, or gh cannot reach it"
exit 1
