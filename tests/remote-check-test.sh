#!/usr/bin/env bash
# Exercise tests/remote-check.sh with a fake `ssh mac` that runs on this
# machine, a tiny crate whose tests pass, fail or hang, and real cargo.
set -euo pipefail
checker=$(realpath "$(dirname "$0")/remote-check.sh")
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export TMPDIR="$tmp/remote" COLLAB_SCRATCH="$tmp/out" PATH="$tmp/bin:$PATH"
mkdir "$tmp/bin" "$tmp/remote" "$tmp/out" "$tmp/repo"
cat >"$tmp/bin/ssh" <<'EOF'
#!/usr/bin/env bash
while [ "${1:0:1}" = - ]; do
    case $1 in -o) shift 2 ;; *) shift ;; esac
done
test "$1" = mac || exit 255
shift
exec bash -c "$*"
EOF
# The machine running this test builds other things: only FAKE_BUSY makes it busy.
cat >"$tmp/bin/pgrep" <<'EOF'
#!/bin/sh
test -n "${FAKE_BUSY:-}" && echo 4242
test -n "${FAKE_BUSY:-}"
EOF
chmod +x "$tmp/bin/"*

cd "$tmp/repo"
git init -q -b main
git config user.name Test
git config user.email test@example.invalid
cat >Cargo.toml <<'EOF'
[package]
name = "fx"
version = "0.1.0"
edition = "2024"
EOF
mkdir src
cat >src/lib.rs <<'EOF'
#[cfg(test)]
fn mode() -> String {
    std::env::var("FX_MODE").unwrap_or_default()
}

#[test]
fn passes() {}

#[test]
fn fails() {
    assert!(!mode().contains("fail"));
}

#[test]
fn hangs() {
    if mode().contains("hang") {
        std::thread::sleep(std::time::Duration::from_secs(600));
    }
}
EOF
cargo generate-lockfile -q --offline
git add -A
git commit -qm fixture

status=0
run() {
    status=0
    FX_MODE=$1 "$checker" mac HEAD "${@:2}" >"$tmp/stdout" 2>&1 || status=$?
}
fail() {
    echo "FAIL: $1 (exit $status)" >&2
    cat "$tmp/stdout" >&2
    exit 1
}
summary() { grep -A20 "^$(git rev-parse --short=8 HEAD) · " "$tmp/stdout"; }
remote_gone() {
    test ! -e "$TMPDIR/collab-check" || fail 'the remote directory is left'
    ! ps -axo command= | grep -F "$TMPDIR/collab-check" | grep -v grep || fail 'a process is left'
}

run pass
test $status = 0 || fail 'a passing commit'
summary | head -1 | grep -qx '[0-9a-f]\{8\} · mac · test · passed · [0-9]*s · removed' || fail 'the summary line'
remote_gone

run fail+hang --limit 25
test $status = 1 || fail 'a failure and a hang'
summary | grep -q '^  failed: fx fails$' || fail 'the failed test'
summary | grep -q '^  timed out: fx hangs$' || fail 'the hung test'
summary | grep -q '^test: failed in' || fail 'the test stage'
remote_gone

run hang --limit 25
test $status = 2 || fail 'a hang alone'
summary | head -1 | grep -q ' · test · timed out · .* · removed$' || fail 'the timed-out summary'
summary | grep -q '^  timed out: fx hangs$' || fail 'the hung test alone'
! summary | grep -q 'failed' || fail 'the stop counted as a failure'
remote_gone

mkdir "$TMPDIR/collab-check"
run pass
test $status = 2 || fail 'a held machine'
summary | grep -q "^busy: $TMPDIR/collab-check exists" || fail 'the held reason'
test -d "$TMPDIR/collab-check" || fail 'the other check lost its directory'
rmdir "$TMPDIR/collab-check"

FAKE_BUSY=1 run pass
test $status = 2 || fail 'a machine that builds'
summary | grep -q '^busy: cargo runs there (pid 4242)$' || fail 'the busy reason'
summary | head -1 | grep -q ' · start · incomplete · .* · none$' || fail 'the busy summary'
remote_gone
echo 'remote-check: all cases pass'
