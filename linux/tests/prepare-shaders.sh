#!/usr/bin/env bash
# linux/run.sh --prepare-shaders and --translate run that larp command on the
# game folder, never the game itself, and leave the last run's play.log alone.
# Run: linux/tests/prepare-shaders.sh   (exit status 0 when every case passes)
set -euo pipefail

linux_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

mkdir -p "$tmp/package/linux" "$tmp/package/bin" "$tmp/game" "$tmp/proton" "$tmp/stubs" "$tmp/home" "$tmp/data"
cp "$linux_dir/run.sh" "$linux_dir/common.sh" "$tmp/package/linux/"
touch "$tmp/package/bin/flint-vi.exe" "$tmp/game/game_scarlett_master.exe" "$tmp/proton/proton"
printf 'last run\n' > "$tmp/data/play.log"
# umu-run keeps the .cmd file it is given; gamescope must never be started.
cat > "$tmp/stubs/umu-run" <<'STUB'
#!/usr/bin/env bash
[[ "$1" == cmd ]] || exit 0
file="${3#Z:}"
cp "${file//\\//}" "$KEEP"
STUB
cat > "$tmp/stubs/gamescope" <<'STUB'
#!/usr/bin/env bash
touch "$KEEP.gamescope"
STUB
chmod +x "$tmp/stubs/umu-run" "$tmp/stubs/gamescope"

win="Z:${tmp//\//\\}"
check() {
  local action="$1" target="$2" expected got
  shift 2
  rm -f "$tmp/kept.cmd"
  env -i PATH="$tmp/stubs:$PATH" HOME="$tmp/home" LARP_LINUX_CONFIG=/dev/null LARP_LINUX_GAMESCOPE=1 \
    LARP_RESOLUTION=3840x2160 LARP_INHIBIT_IDLE=0 LARP_HOME="$tmp/data" LARP_LINUX_LOG="$tmp/data/play.log" \
    PROTONPATH="$tmp/proton" KEEP="$tmp/kept.cmd" \
    bash "$tmp/package/linux/run.sh" "--$action" --no-tail --gpu nvidia "$target" -- "$@" >/dev/null 2>&1
  expected="\"$win\\package\\bin\\flint-vi.exe\" \"$action\" \"$win\\game\""
  local arg
  for arg in "$@"; do expected+=" \"$arg\""; done
  expected+=" > \"$win\\data\\prepare.log\" 2>&1"
  got="$(sed -n 2p "$tmp/kept.cmd")"
  if [[ "$got" != "$expected" ]]; then
    printf 'FAIL: expected\n%s\ngot\n%s\n' "$expected" "$got" >&2
    exit 1
  fi
}
check prepare-shaders "$tmp/game" --console series-s --pipelines
check prepare-shaders "$tmp/game/game_scarlett_master.exe" --console series-x --prepare-mode balanced
check translate "$tmp/game" --pipelines
if [[ -e "$tmp/kept.cmd.gamescope" || "$(cat "$tmp/data/play.log")" != "last run" ]]; then
  printf 'FAIL: gamescope was started or play.log was overwritten\n' >&2
  exit 1
fi
printf 'prepare-shaders: all passed\n'
