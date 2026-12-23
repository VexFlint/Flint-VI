#!/usr/bin/env bash
# The .cmd file linux/run.sh writes for Proton: every path and argument is
# quoted, with % doubled, so cmd.exe takes none of their characters as its own.
# Run: linux/tests/cmd-quoting.sh   (exit status 0 when every case passes)
set -euo pipefail

linux_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

root="$tmp/R&D 100%PATH%"
game="$tmp/a&b^c%TEMP%(1)"
mkdir -p "$root/linux" "$root/bin" "$game" "$tmp/proton" "$tmp/stubs" "$tmp/home"
cp "$linux_dir/run.sh" "$linux_dir/common.sh" "$root/linux/"
touch "$root/bin/flint-vi.exe" "$game/game_scarlett_master.exe" "$tmp/proton/proton"
# umu-run keeps the .cmd file it is given instead of running it.
cat > "$tmp/stubs/umu-run" <<'STUB'
#!/usr/bin/env bash
file="${3#Z:}"
cp "${file//\\//}" "$KEEP"
STUB
chmod +x "$tmp/stubs/umu-run"

env -i PATH="$tmp/stubs:$PATH" HOME="$tmp/home" LARP_LINUX_CONFIG=/dev/null LARP_LINUX_GAMESCOPE=0 \
  LARP_HOME="$tmp/data" LARP_LINUX_LOG="$tmp/log 5%/play.log" PROTONPATH="$tmp/proton" KEEP="$tmp/kept.cmd" \
  bash "$root/linux/run.sh" --dry-run --no-tail --gpu nvidia "$game" -- --plain 'two words' "C:\\dir\\" 2>/dev/null

win="Z:${tmp//\//\\}"
log="\"$win\\log 5%%\\play.log\""
expected="@echo off
\"$win\\R&D 100%%PATH%%\\bin\\flint-vi.exe\" \"run\" \"$win\\a&b^c%%TEMP%%(1)\\game_scarlett_master.exe\" \"--plain\" \"two words\" \"C:\\dir\\\\\" > $log 2>&1
set LARP_RC=%ERRORLEVEL%
echo [larp exited with code %LARP_RC%] >> $log
exit /b %LARP_RC%"
if [[ "$(cat "$tmp/kept.cmd")" != "$expected" ]]; then
  printf 'FAIL: expected\n%s\ngot\n%s\n' "$expected" "$(cat "$tmp/kept.cmd")" >&2
  exit 1
fi
printf 'cmd-quoting: all passed\n'
