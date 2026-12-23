#!/usr/bin/env bash
# linux/bench.sh against a stand-in for run.sh that logs the engine's lines:
# the pad script uses times the engine reads, and the window is placed from the
# process start the log gives.
# Run: linux/tests/bench.sh   (exit status 0 when every case passes)
set -euo pipefail

linux_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fail() { printf 'FAIL: %s\n' "$1" >&2; exit 1; }

exe_dir="$tmp/repo/target/x86_64-pc-windows-msvc/release"
mkdir -p "$tmp/repo/linux" "$exe_dir" "$tmp/stubs" "$tmp/home"
cp "$linux_dir/bench.sh" "$linux_dir/common.sh" "$tmp/repo/linux/"
touch "$exe_dir/flint-vi.exe"
# No waiting, and no game of the user's in the way.
printf '#!/bin/sh\nexit 0\n' > "$tmp/stubs/sleep"
printf '#!/bin/sh\nexit 1\n' > "$tmp/stubs/pgrep"
# The process started 1000 s ago; one report lies in the window, one after it.
cat > "$tmp/repo/linux/run.sh" <<STUB
#!/usr/bin/env bash
now="\$(date +%s)"
at() { date -u -d "@\$((now - 1000 + \$1))" +%Y-%m-%dT%H:%M:%S.000000Z; }
case "\$CASE" in
  refused) echo "\$(at 1000)  WARN larp_hle::x: input script: refused, none is played: bad time \\\`i5s\\\` line=2" ;;
  *) echo "\$(at 1000)  INFO larp_hle::x: input script: played on pad slot 0, which is connected from now on path=Z:\\\\input.txt steps=3 process_age_s=1000.0" ;;
esac
[[ "\$CASE" == cold ]] || echo "\$(at 40)  INFO larp_gpu::x: pipelines: startup queue drained, switching to steady workers made=5"
for s in 215 400; do
  echo "\$(at "\$s")  INFO larp_gpu::x: times between presents over \$s frames: shortest 1.0 ms, median 20.0, 95th percentile 25.0, 99th 30.0, longest 40.0; change from one to the next: median 1.0 ms, 95th percentile 2.0, largest 3.0; total interval 5000000 us"
  echo "\$(at "\$s")  INFO larp_gpu::x: 43.0 fps, 23.3 ms/frame (1.0 ms preparing), 9000 draws/frame; dropped per frame: 0"
done
exec "$(command -v sleep)" 60
STUB
chmod +x "$tmp/stubs/"* "$tmp/repo/linux/"*.sh

bench() {
  env -i PATH="$tmp/stubs:$PATH" HOME="$tmp/home" CASE="$1" LARP_BENCH_DIR="$tmp/$1" \
    bash "$tmp/repo/linux/bench.sh" --menu-wait 120 --load-wait 75 --seconds 60 2>&1
}

out="$(bench good)" || fail "a good run: $out"
[[ "$out" == *"fps=43.0 p99_ms=30.0 longest_ms=40.0 draws=9000 busy= reports=1"* ]] || fail "measured: $out"
script="$(grep -v '^#' "$tmp"/good/*/input.txt)"
[[ "$script" == $'125s press A\n132s press A\n195s stick r 0.35 0' ]] || fail "pad script: $script"
printf 'ok: pad script and window counted from the process start\n'

if out="$(bench cold)"; then fail "measured a run whose pipelines were still being made"; fi
[[ "$out" == *"--menu-wait"* ]] || fail "cold caches: $out"
printf 'ok: a run with pipelines still being made is refused\n'

if out="$(bench refused)"; then fail "measured a run without its pad script"; fi
[[ "$out" == *"bad time"* ]] || fail "refused pad script: $out"
printf 'ok: a pad script the game refuses ends the run\n'
printf 'bench: all passed\n'
