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
