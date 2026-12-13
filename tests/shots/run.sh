#!/bin/sh
# Read tests/shots/PITFALLS.md before you write a scene: known traps of
# this script and Tern's observed behavior.
set -e
SHOTS=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$SHOTS/../.." && pwd)

usage() {
  cat <<'EOF'
Usage: tests/shots/run.sh SCENARIO [SCENARIO ...]

Pass a bare name (readme) from tests/shots/ or a path to a .txt file
(tests/shots/readme.txt). Requires tern. Uses a fresh repository and fake
members for each scenario. Beside NAME.txt, optional NAME.sh sets it up,
NAME/ holds the fake member replies, and NAME.py serves fake OpenAI replies.

Environment:
  COLLAB           use a prebuilt executable instead of building debug
  CARGO_TARGET_DIR Cargo output directory (default: target/ in the project)
  OUT              output directory (default: shots/ in the project)
  MEMBERS          comma-separated member names (default: ann,bob)
  THEME            dark (default), light, or both
  UI               terminal for the terminal UI; otherwise use Tern
  REPO             fresh repository path under /tmp (default: random)
  PREPARE          1 runs NAME.sh before startup instead of in the background
  MODEL            model to pass to collab up
  MODE             permission mode to pass to collab up
  SHOTS_DELAY       seconds between fake member events (default: 0.3)
  SIZE             viewport in pixels (default: 1200x700)
  SCALE            image scale (default: 1)
  PERSON           user name in the scenario (default: login name)
  STOOLAP          Stoolap executable for PREPARE=1 (default: stoolap)
EOF
}

scenario_path() {
  case $1 in
    ''|-*) return 1 ;;
    /*.txt) path=$1 ;;
    *.txt) path=$PWD/$1 ;;
    */*) return 1 ;;
    *) path=$SHOTS/$1.txt ;;
  esac
  [ -f "$path" ] && [ -r "$path" ] && [ -s "$path" ] || return 1
  printf '%s\n' "$path"
}

if [ "$#" -eq 1 ] && [ "$1" = --help ]; then
  usage
  exit 0
fi
[ "$#" -gt 0 ] || { usage >&2; exit 2; }
for scenario do
  scenario_path "$scenario" >/dev/null || {
    printf 'run.sh: not a readable, nonempty .txt scenario or known name: %s\n' "$scenario" >&2
    usage >&2
    exit 2
  }
done
command -v tern >/dev/null || { echo 'run.sh: tern is required' >&2; exit 1; }

if [ -z "$COLLAB" ]; then
  target=${CARGO_TARGET_DIR:-target}
  case $target in /*) ;; *) target=$root/$target ;; esac
  (cd "$root" && cargo build -q --bin collab --target-dir "$target")
  COLLAB=$target/debug/collab
else
  case $COLLAB in /*) ;; *) COLLAB=$PWD/$COLLAB ;; esac
fi
[ -f "$COLLAB" ] && [ -x "$COLLAB" ] || {
  printf 'run.sh: not an executable collab binary: %s\n' "$COLLAB" >&2
  exit 1
}

out=${OUT:-$root/shots}
members=${MEMBERS:-ann,bob}
for scenario do
  scenario=$(scenario_path "$scenario")
  name=$(basename "$scenario" .txt)
  dir=$(cd "$(dirname "$scenario")" && pwd)
  tmp=$(mktemp -d)
  repo=$tmp/repo
  [ -n "$REPO" ] && repo=/tmp/$REPO
  # it is removed at the end: one that is there already is not the shot's
  if [ -e "$repo" ]; then echo "run.sh: $repo is there already" >&2; exit 1; fi
  # a failed shot leaves no repo behind
  trap 'rm -rf "$tmp" "$repo"' EXIT
  mkdir -p "$repo"
  git -C "$repo" init -q
  echo hello > "$repo/a.txt"
  git -C "$repo" add a.txt
  git -C "$repo" -c user.name=shot -c user.email=shot@example.invalid commit -q -m init
  setup=
  # tern's run gives the command a bare environment: what it needs goes in by name
  # the shot's data and socket stay in its own collab home, removed with it
  home="COLLAB_HOME='$tmp/home'"
  if [ -f "$dir/$name.sh" ]; then
    if [ "${PREPARE:-0}" = 1 ]; then
      (cd "$repo" && SHOTS="$SHOTS" COLLAB="$COLLAB" COLLAB_HOME="$tmp/home" STOOLAP="${STOOLAP:-stoolap}" sh "$dir/$name.sh")
    else
      setup="(SHOTS='$SHOTS' COLLAB='$COLLAB' $home sh '$dir/$name.sh' &); "
    fi
  fi
  plays=
  [ -d "$dir/$name" ] && plays="SHOTS_PLAYS='$dir/$name' SHOTS_DELAY='${SHOTS_DELAY:-0.3}' "
  # NAME.py: a fake Responses service on 127.0.0.1, which writes its port
  # to a file; OpenAI members' requests go there with a fake token
  openai=
  if [ -f "$dir/$name.py" ]; then
    python3 -I "$dir/$name.py" "$tmp/port" &
    serve=$!
    # the loop's end kills it first: set -e must not end the trap there
    trap 'kill $serve 2>/dev/null || :; rm -rf "$tmp" "$repo"' EXIT
    while [ ! -s "$tmp/port" ]; do sleep 0.1; done
    openai="COLLAB_OPENAI_URL=http://127.0.0.1:$(cat "$tmp/port")/v1 COLLAB_OPENAI_TOKEN=fake "
  fi
  # COLLAB_TSP=0 keeps collab off tern's own screen, in its terminal
  ui=
  [ "$UI" = terminal ] && ui="COLLAB_TSP=0 "
  # $PERSON names the person in place of the login name (the README's shots:
  # PERSON=you); scenes that write to @semih leave it unset
  person=
  [ -n "$PERSON" ] && person="USER='$PERSON' "
  up="PATH='$SHOTS/bin':\$PATH ${person}${plays}$openai$ui$home '$COLLAB' up --members $members${MODEL:+ --model $MODEL}${MODE:+ --permission-mode $MODE}"
  {
    echo ready
    echo "run \"cd '$repo' && $setup$up\""
    echo "move 100 100"
    while IFS= read -r line; do
      case $line in
        # Headless waits advance app time. Give collab N rounds of input
        # and 3 s waits so the screen can follow the hub between inputs.
        "settle "*)
          for i in $(seq 1 "${line#settle }"); do
            printf '%s\n' 'type "a"' 'wait 3000' 'key BackSpace' 'wait 3000'
          done
          ;;
        # relaunch: /quit, then collab up again on the same home and repo,
        # as a restart does (a headless /restart keeps the old frame)
        relaunch) printf '%s\n' 'type "/quit"' 'key Return' 'finished' "run \"cd '$repo' && $up\"" ;;
        *) printf '%s\n' "$line" ;;
      esac
    done < "$dir/$name.txt"
  } > "$tmp/$name.txt"
  tern shot "$tmp/$name.txt" --out "$out" --size "${SIZE:-1200x700}" --scale "${SCALE:-1}" --theme "${THEME:-dark}"
  [ -n "$openai" ] && kill $serve
  rm -rf "$tmp" "$repo"
done
