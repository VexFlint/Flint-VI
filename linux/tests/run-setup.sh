#!/usr/bin/env bash
# linux/run.sh --setup: setup does not start the game itself, and the game
# folder it saves in linux.env is the one the run then uses.
# Run: linux/tests/run-setup.sh   (exit status 0 when every case passes)
set -euo pipefail

linux_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fail() { printf 'FAIL: %s\n' "$1" >&2; exit 1; }

mkdir -p "$tmp/package/linux" "$tmp/package/bin" "$tmp/proton" "$tmp/stubs" "$tmp/home"
cp "$linux_dir/run.sh" "$linux_dir/common.sh" "$tmp/package/linux/"
touch "$tmp/package/bin/flint-vi.exe" "$tmp/game.exe" "$tmp/proton/proton"
# A setup.sh where the user picks the game folder.
cat > "$tmp/package/linux/setup.sh" <<'STUB'
#!/usr/bin/env bash
printf '%s\n' "$*" > "$SEEN/setup-args"
source "$(dirname "${BASH_SOURCE[0]}")/common.sh"
larp_save_game_exe "$SEEN/game.exe"
STUB
cat > "$tmp/stubs/umu-run" <<'STUB'
#!/usr/bin/env bash
file="${3#Z:}"
cat "${file//\\//}" >> "$SEEN/started"
STUB
chmod +x "$tmp/package/linux/setup.sh" "$tmp/stubs/umu-run"

# Nothing saved yet, a game that is gone, and a folder that is there without the game.
for before in '' 'LARP_GAME_EXE=/gone/game.exe' "LARP_GAME_EXE='$tmp/home'"; do
  rm -f "$tmp/started"
  printf '%s\n' "$before" > "$tmp/linux.env"
  env -i PATH="$tmp/stubs:$PATH" HOME="$tmp/home" LARP_LINUX_CONFIG="$tmp/linux.env" LARP_LINUX_GAMESCOPE=0 \
    LARP_HOME="$tmp/data" PROTONPATH="$tmp/proton" SEEN="$tmp" \
    bash "$tmp/package/linux/run.sh" --setup --dry-run --no-tail --gpu nvidia 2>/dev/null \
    || fail "run.sh --setup failed with linux.env '$before'"
  [[ "$(cat "$tmp/setup-args")" == "--no-launch" ]] || fail "setup.sh was not told to leave the start to run.sh"
  [[ "$(grep -cF '\game.exe"' "$tmp/started")" == 1 ]] || fail "the game setup saved was not started once"
done
bash "$linux_dir/setup.sh" --help | grep -q -- '--no-launch' || fail "setup.sh does not know --no-launch"
printf 'run-setup: all passed\n'
