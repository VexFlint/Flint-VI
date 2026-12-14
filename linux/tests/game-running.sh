#!/usr/bin/env bash
# flint_game_running (linux/common.sh), used by linux/update.sh: true for the
# game's own process, false for a command that only mentions its path.
# Run: linux/tests/game-running.sh   (exit status 0 when every case passes)
set -euo pipefail

linux_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
# shellcheck source=/dev/null
source "$linux_dir/common.sh"
tmp="$(mktemp -d)"
pids=()
cleanup() {
  local p
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; done
  rm -rf "$tmp"
}
trap cleanup EXIT

if flint_game_running; then
  printf 'skip: the game is running on this machine\n'
  exit 0
fi

expect() {
  local want="$1" what="$2"
  sleep 0.3
  if flint_game_running; then got=yes; else got=no; fi
  if [[ "$got" != "$want" ]]; then
    printf 'FAIL: %s: expected %s, got %s\n' "$what" "$want" "$got" >&2
    exit 1
  fi
  printf 'ok: %s\n' "$what"
}

stop_all() {
  local p
  for p in "${pids[@]}"; do kill "$p" 2>/dev/null || true; wait "$p" 2>/dev/null || true; done
  pids=()
}

expect no "nothing running"

bash -c 'sleep 30; : /games/Flint-VI/bin/flint-vi.exe Z:\\games\\bin\\flint-vi.exe' &
pids+=($!)
expect no "a shell that only mentions the path"
stop_all

# A copy of bash, not of sleep: some distributions ship sleep as one multi-call
# binary that refuses to run under another name. The trailing ':' keeps bash
# from exec'ing sleep, so the process keeps the name flint-vi.exe.
cp "$(command -v bash)" "$tmp/flint-vi.exe"
"$tmp/flint-vi.exe" -c 'sleep 30; :' &
pids+=($!)
expect yes "a process named flint-vi.exe"
stop_all

bash -c "exec -a 'Z:\\games\\Flint-VI\\bin\\flint-vi.exe' sleep 30" &
pids+=($!)
expect yes "a Wine-style command line starting with the .exe"
stop_all

printf 'game-running: all passed\n'
