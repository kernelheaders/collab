#!/bin/sh
# The Tasks sheet's plan approval in the real Tern renderer, desktop and
# phone: a click on Delegate plan approval, then the row it leaves; the
# sheet of a group of one; the sheet when the store cannot say. Tern's shot cannot press Ctrl+T, so a fixture
# opens the sheet. Requires tern, cargo-nextest and jq.
set -eu
cd "$(dirname "$0")/.."
bin=${1:-$(cargo nextest list --locked --lib --list-type binaries-only --message-format json | jq -er '."rust-binaries"[]."binary-path"')}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
out=${OUT:-$tmp}
export TERN_CONFIG_DIR="$tmp/config" TERN_DAEMON_SOCKET="$tmp/daemon.sock"
export XDG_STATE_HOME="$tmp/state" XDG_CACHE_HOME="$tmp/cache"
fixture="'$bin' --quiet --ignored --exact tui::tsp::tests::plan_delegation_fixture"
cat > "$tmp/plan-delegation.txt" <<EOF
ready
run "$fixture"
wait 1500
shot sheet
click 971 284
# wait passes app time only: the new size draws the click's result
size 390 844
phone on
wait 800
shot phone
phone off
size 1200 700
wait 800
shot delegated
EOF
cat > "$tmp/plan-delegation-alone.txt" <<EOF
ready
run "PLANS_ALONE=1 $fixture"
wait 1500
shot alone
EOF
cat > "$tmp/plan-delegation-unread.txt" <<EOF
ready
run "PLANS_UNREAD=1 $fixture"
wait 1500
shot unread
EOF
for scene in plan-delegation plan-delegation-alone plan-delegation-unread; do
    tern shot "$tmp/$scene.txt" --out "$out" --size 1200x700 --scale 1 --theme dark
done
