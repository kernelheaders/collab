# A scene's short polls share one real-time deadline. Report what did not start.
shot_deadline() {
  shot_end=$(( $(date +%s) + $1 ))
}

shot_tick() {
  if [ "$(date +%s)" -ge "$shot_end" ]; then
    printf 'shot: timed out waiting for %s\n' "$1" >&2
    exit 1
  fi
  sleep "$2"
}

# shot_timeout N CMD...: CMD stops after N seconds and fails.
shot_timeout() {
  python3 -I -c '
import subprocess, sys
try:
    sys.exit(subprocess.run(sys.argv[2:], timeout=int(sys.argv[1])).returncode)
except subprocess.TimeoutExpired:
    sys.exit(1)
' "$@"
}
