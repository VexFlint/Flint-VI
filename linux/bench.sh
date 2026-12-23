#!/usr/bin/env bash
# Benchmark run nobody plays: starts the title through linux/run.sh with a
# scripted pad (LARP_INPUT_SCRIPT), loads the last save from the menu, turns
# the camera slowly around the player at the same speed every run, measures
# a fixed window from larp's own 5-second frame reports and closes the game.
#
# Usage: linux/bench.sh [--label NAME] [--menu-wait S] [--load-wait S] [--seconds S] [-- run.sh args...]
#
# The pad script's times count from the start of the game's process, and the
# title may take no input until the pipelines queued at its start are made. So
# the menu is given a fixed --menu-wait, and a run whose pipelines took longer
# is refused, not measured: run it once more with warm caches, or raise it.
#
# What a run measures (summary.csv, one row per run):
#   fps          frames / time over the window (from "times between presents")
#   p99_ms       the median, over the window's reports, of each report's 99th percentile
#   longest_ms   the longest frame in the window
#   draws        draws per frame (the workload: a change that lowers it is not a speed-up)
#   busy         how busy larp says the card was (percent; empty unless the build logs debug lines)
#
# Rules for comparing two builds or settings:
#   run them interleaved (A B B A ...), at least 5 each, with the same save,
#   resolution and upscaler. Draws per frame vary a few percent from run to
#   run (traffic, load timing): compare frame time at equal draws (fit
#   ms/frame = a + b*draws + c*B over every run) rather than raw FPS, and
#   treat a build that lowers draws as drawing less, not as faster.
#
# Do not start it from a program that reads /proc/<pid>/smaps of its children
# (the Claude desktop app does, once a minute): that holds the game's memory
# lock ~100 ms and shows as a hitch. From a plain terminal it is fine; from
# such a program use `systemd-run --user --pty linux/bench.sh ...`.
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"

label="run"
menu_wait=120    # seconds from the process start until the menu surely takes input
load_wait=75     # seconds from then until the world is surely up
settle=15        # seconds of camera turning before the window opens
seconds=60
while [[ $# -gt 0 ]]; do
  case "$1" in
    --label) label="$2"; shift 2 ;;
    --menu-wait) menu_wait="$2"; shift 2 ;;
    --load-wait) load_wait="$2"; shift 2 ;;
    --seconds) seconds="$2"; shift 2 ;;
    --) shift; break ;;
    -h|--help) sed -n '2,31p' "$0"; exit 0 ;;
    *) break ;;
  esac
done

if pgrep -x gamescope-wl >/dev/null || pgrep -f '[f]lint-vi\.exe run' >/dev/null; then
  echo "bench: a game is already running; close it first" >&2
  exit 3
fi

stamp="$(date +%Y%m%d-%H%M%S)"
results="${LARP_BENCH_DIR:-$REPO_ROOT/bench-results}"
out="$results/$label-$stamp"
mkdir -p "$out"

# The pad: A at the start screen, A at Continue, then once the world is up the
# right stick held at a third to the right (the camera turns around the player).
cat >"$out/input.txt" <<EOF
# linux/bench.sh: menu, load, slow camera turn
$((menu_wait + 5))s press A
$((menu_wait + 12))s press A
$((menu_wait + load_wait))s stick r 0.35 0
EOF
export LARP_INPUT_SCRIPT="Z:${out//\//\\}\\input.txt"

exe="$REPO_ROOT/target/x86_64-pc-windows-msvc/release/flint-vi.exe"
{
  echo "label=$label start=$(date -Is)"
  echo "exe_sha=$(sha256sum "$exe" | cut -c1-16) git=$(git -C "$REPO_ROOT" rev-parse --short HEAD)$(git -C "$REPO_ROOT" diff --quiet || echo '+dirty')"
  echo "args=$*"
  env | grep -E '^(LARP_|VKD3D_|RADV_|MESA_|DXVK_|PROTON_)' | sort
} >"$out/run-info.txt"

# larp leaves a crash marker when the game is ended by force, and the next
# start then runs in safe mode (Series S, windowed, its own pipeline cache).
# This script ends the game by force on purpose: it removes the marker its own
# run left, and refuses to start over one it did not leave.
# shellcheck source=/dev/null
marker="$(source "$SCRIPT_DIR/common.sh" && larp_cache_dir "$REPO_ROOT")/safe-mode.marker"
if [[ -e "$marker" ]]; then
  echo "bench: $marker exists: the last start did not exit cleanly, so this one would run in safe mode." >&2
  echo "bench: start the game once normally and quit from its menu, or remove the file if that run was a benchmark." >&2
  exit 5
fi

setsid "$SCRIPT_DIR/run.sh" "$@" >"$out/console.log" 2>&1 &
group=$!
stop() {
  kill -TERM -- "-$group" 2>/dev/null || true
  for _ in $(seq 30); do pgrep -x gamescope-wl >/dev/null || break; sleep 1; done
  kill -KILL -- "-$group" 2>/dev/null || true
  rm -f -- "$marker"
}
trap stop EXIT

# The game says when it took the pad script and how old its process was then:
# the script's times count from the difference.
line=""
for _ in $(seq 600); do
  if grep -aqE 'input script: (refused|not read)' "$out/console.log" 2>/dev/null; then
    echo "bench: the game did not take the pad script:" >&2
    grep -aE 'input script: (refused|not read)' "$out/console.log" >&2
    exit 4
  fi
  line="$(grep -a -m1 'input script: played' "$out/console.log" 2>/dev/null || true)"
  [[ -z "$line" ]] || break
  if ! kill -0 "$group" 2>/dev/null; then echo "bench: the game ended before its menu" >&2; exit 4; fi
  sleep 1
done
[[ "$line" =~ process_age_s=([0-9.]+) ]] || { echo "bench: the game did not take the pad script in ten minutes" >&2; exit 4; }
age="${BASH_REMATCH[1]}"
# When the menu is taken as ready: process start + menu_wait.
t0="$(date -u -d "@$(LC_ALL=C awk -v at="$(date -d "${line%%Z *}Z" +%s.%N)" -v age="$age" -v wait="$menu_wait" \
  'BEGIN { printf "%.6f", at - age + wait }')" +%Y-%m-%dT%H:%M:%S.%6N)"
while [[ "$(date -u +%Y-%m-%dT%H:%M:%S.%6N)" < "$t0" ]]; do
  if ! kill -0 "$group" 2>/dev/null; then echo "bench: the game ended before its menu" >&2; exit 4; fi
  sleep 1
done
if ! grep -aq 'pipelines: startup queue drained' "$out/console.log"; then
  echo "bench: pipelines were still being made ${menu_wait} s after the start, so the menu may not have taken the pad." >&2
  echo "bench: let the game finish them once (start it normally), or pass a longer --menu-wait." >&2
  exit 4
fi
if grep -aq 'SAFE MODE' "$out/console.log"; then echo "bench: the game started in safe mode, not measured" >&2; exit 5; fi

from=$((load_wait + settle))
to=$((from + seconds))
sleep $((to + 6))

python3 -I - "$out" "$t0" "$from" "$to" "$label" "$results/summary.csv" <<'EOF'
import datetime as dt
import os
import re
import statistics as st
import sys

out, t0, a, b, label, summary = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), sys.argv[5], sys.argv[6]
t0 = dt.datetime.fromisoformat(t0).replace(tzinfo=dt.UTC)
when = lambda line: (dt.datetime.fromisoformat(line[:26]).replace(tzinfo=dt.UTC) - t0).total_seconds()
frames = us = 0; p99 = []; longest = 0.0; draws = []; busy = []
with open(f"{out}/console.log", errors="replace") as log:
    lines = log.readlines()
for line in lines:
    if not re.match(r"\d{4}-\d\d-\d\dT", line):
        continue
    if "times between presents over" in line:
        s = when(line)
        if a <= s <= b:
            frames += int(re.search(r"over (\d+) frames", line).group(1))
            us += int(re.search(r"total interval (\d+) us", line).group(1))
            p99.append(float(re.search(r"99th ([\d.]+)", line).group(1)))
            longest = max(longest, float(re.search(r"longest ([\d.]+)", line).group(1)))
    elif " fps, " in line and "draws/frame" in line:
        s = when(line)
        if a <= s <= b:
            draws.append(int(re.search(r"(\d+) draws/frame", line).group(1)))
    elif m := re.search(r"the card about (\d+)% busy", line):
        if a <= when(line) <= b:
            busy.append(int(m.group(1)))
if not frames:
    sys.exit("bench: no frame reports in the window (did the save load? try --load-wait)")
if draws and st.mean(draws) < 500:
    sys.exit(f"bench: {st.mean(draws):.0f} draws per frame: a menu or loading screen, not the world (try --load-wait)")
with open(f"{out}/run-info.txt") as f:
    words = f.read().split()
info = dict(w.split("=", 1) for w in words if w.split("=", 1)[0] in ("exe_sha", "git"))
row = {"label": label, "dir": os.path.basename(out), "exe_sha": info.get("exe_sha", ""), "git": info.get("git", ""),
       "fps": round(frames / (us / 1e6), 2), "p99_ms": round(st.median(p99), 1), "longest_ms": longest,
       "draws": round(st.mean(draws)) if draws else "", "busy": round(st.mean(busy)) if busy else "", "reports": len(p99)}
new = not os.path.exists(summary)
with open(summary, "a") as f:
    if new: f.write(",".join(row) + "\n")
    f.write(",".join(str(v) for v in row.values()) + "\n")
print(" ".join(f"{k}={v}" for k, v in row.items()))
EOF
