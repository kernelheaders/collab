#!/bin/sh
# The release's smoke test of one collab binary (release.yml), with no
# account, provider or network: in a new HOME and repository, `collab
# doctor` answers, and `collab serve` starts, keeps what the person says,
# and stops.
#
# Usage: tests/release-smoke.sh BINARY
set -eu
[ "$#" -eq 1 ] || {
  echo 'usage: tests/release-smoke.sh BINARY' >&2
  exit 2
}
bin=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
work=$(mktemp -d)
serve=
cleanup() {
  [ -z "$serve" ] || kill "$serve" 2>/dev/null || true
  rm -rf "$work"
}
trap cleanup EXIT
fail() {
  echo "release smoke: $*" >&2
  exit 1
}

mkdir "$work/home" "$work/repo"
# git reaches no network (doctor looks for a newer release with it)
export HOME="$work/home" USERPROFILE="$work/home" COLLAB_NO_UPDATE=1 GIT_ALLOW_PROTOCOL=file GIT_TERMINAL_PROMPT=0
unset COLLAB_HOME COLLAB_MEMBER OPENAI_API_KEY XDG_RUNTIME_DIR
cd "$work/repo"
git init -q
git -c user.name=smoke -c user.email=smoke@invalid commit -q --allow-empty -m init

# a runner has no Claude Code: doctor says so and ends 1; 0 with it
rc=0
"$bin" doctor >"$work/doctor.txt" 2>&1 || rc=$?
cat "$work/doctor.txt"
[ "$rc" -le 1 ] || fail "doctor ended with $rc"
grep -q 'data: ' "$work/doctor.txt" || fail 'doctor printed no data line'

"$bin" serve </dev/null >"$work/serve.txt" 2>&1 &
serve=$!
tries=0
until "$bin" status 2>/dev/null | grep -q '^collab runs for '; do
  kill -0 "$serve" 2>/dev/null || {
    cat "$work/serve.txt"
    serve=
    fail 'serve ended before it answered'
  }
  tries=$((tries + 1))
  [ "$tries" -lt 60 ] || fail 'serve did not answer in 30 s'
  sleep 0.5
done
"$bin" say 'release smoke' >/dev/null
"$bin" read | grep -q 'release smoke' || fail 'read does not show what was said'
kill "$serve"
wait "$serve" 2>/dev/null || true
serve=
"$bin" status | grep -q '^collab is not running for ' || fail 'status still finds the group after serve ended'
echo "release smoke: $("$bin" --version) passed"
