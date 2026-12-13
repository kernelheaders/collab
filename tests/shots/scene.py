"""Run a pane's setup in a process group owned by the pane."""

import os
from pathlib import Path
import signal
import subprocess
import sys
import time


def main():
    live, setup, prepare, *command = sys.argv[1:]
    live = Path(live)
    active = live.with_suffix(".active")
    ready = live.with_suffix(".ready")
    stopped = False

    def stop(_sig, _frame):
        nonlocal stopped
        stopped = True

    for sig in (signal.SIGHUP, signal.SIGINT, signal.SIGTERM):
        signal.signal(sig, stop)

    def running():
        return not stopped and live.exists()

    active.touch()
    helper = collab = None
    try:
        if not running():
            return 1
        # Keep the group leader alive even if setup forks a background helper
        # and returns. Only this supervisor owns the pipe and the group.
        helper = subprocess.Popen(
            ["sh", "-c", 'sh "$1" </dev/null; printf "%s\\n" "$?" > "$2.tmp"; mv "$2.tmp" "$2"; read -r end',
             "scene", setup, str(ready)],
            stdin=subprocess.PIPE, start_new_session=True,
        )
        if prepare == "1":
            end = time.monotonic() + 60
            while running() and not ready.exists() and time.monotonic() < end:
                time.sleep(0.05)
            if not running() or not ready.exists():
                print("scene: setup did not finish", file=sys.stderr)
                return 1
            status = int(ready.read_text())
            if status:
                return status
        if not running():
            return 1
        collab = subprocess.Popen(command)
        while running() and collab.poll() is None:
            time.sleep(0.05)
        return collab.returncode if collab.returncode is not None else 1
    finally:
        if helper is not None:
            try:
                os.killpg(helper.pid, signal.SIGTERM)
                time.sleep(0.1)
                os.killpg(helper.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            helper.wait()
            helper.stdin.close()
        if collab is not None and collab.poll() is None:
            collab.terminate()
            try:
                collab.wait(timeout=2)
            except subprocess.TimeoutExpired:
                collab.kill()
                collab.wait()
        active.unlink(missing_ok=True)


if __name__ == "__main__":
    sys.exit(main())
