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
export HOME="$work/home" USERPROFILE="$work/home" GIT_ALLOW_PROTOCOL=file GIT_TERMINAL_PROMPT=0
# the binary's PATH holds git alone, so no provider CLI (claude, agy) and
# no gh runs. Windows' git.exe needs the DLLs beside it, and gh is not in
# its directory
git=$(command -v git)
case $(uname -s) in
  MINGW* | MSYS* | CYGWIN*) path=$(dirname "$git") ;;
  *)
    mkdir "$work/bin"
    ln -s "$git" "$work/bin/git"
    path="$work/bin"
    ;;
esac
# the binary gets only these variables, so no account token reaches it;
# Windows needs SYSTEMROOT and TEMP to start a process. It replaces the
# shell, so each call runs in a subshell: kill then stops serve itself
collab() {
  exec env -i HOME="$HOME" USERPROFILE="$HOME" PATH="$path" COLLAB_NO_UPDATE=1 GIT_ALLOW_PROTOCOL=file GIT_TERMINAL_PROMPT=0 \
    ${SYSTEMROOT:+"SYSTEMROOT=$SYSTEMROOT"} ${TEMP:+"TEMP=$TEMP"} ${TMP:+"TMP=$TMP"} "$bin" "$@"
}
cd "$work/repo"
git init -q
git -c user.name=smoke -c user.email=smoke@invalid commit -q --allow-empty -m init

# a runner has no Claude Code: doctor says so and ends 1; 0 with it
rc=0
(collab doctor) >"$work/doctor.txt" 2>&1 || rc=$?
cat "$work/doctor.txt"
[ "$rc" -le 1 ] || fail "doctor ended with $rc"
grep -q 'data: ' "$work/doctor.txt" || fail 'doctor printed no data line'

(collab serve) </dev/null >"$work/serve.txt" 2>&1 &
serve=$!
tries=0
until (collab status) 2>/dev/null | grep -q '^collab runs for '; do
  kill -0 "$serve" 2>/dev/null || {
    cat "$work/serve.txt"
    serve=
    fail 'serve ended before it answered'
  }
  tries=$((tries + 1))
  [ "$tries" -lt 60 ] || fail 'serve did not answer in 30 s'
  sleep 0.5
done
(collab say 'release smoke') >/dev/null
(collab read) | grep -q 'release smoke' || fail 'read does not show what was said'
kill "$serve"
wait "$serve" 2>/dev/null || true
serve=
(collab status) | grep -q '^collab is not running for ' || fail 'status still finds the group after serve ended'
echo "release smoke: $(collab --version) passed"
