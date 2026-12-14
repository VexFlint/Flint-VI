#!/usr/bin/env bash
# The helpers setup.sh uses for the game folder and the shortcuts
# (linux/common.sh): linux.env keeps its other lines and gets a backup, and
# a launcher file runs the right run.sh even from a path with odd characters.
# Run: linux/tests/setup-shortcuts.sh   (exit status 0 when every case passes)
set -euo pipefail

linux_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
# shellcheck source=/dev/null
source "$linux_dir/common.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fail() { printf 'FAIL: %s\n' "$1" >&2; exit 1; }

export HOME="$tmp/home" XDG_DATA_HOME="$tmp/home/.local/share"
export LARP_LINUX_CONFIG="$tmp/cfg/larp/linux.env"
unset XDG_CONFIG_HOME

# linux.env: other lines stay, the old game line goes, a backup is made.
mkdir -p "$tmp/cfg/larp"
printf 'LARP_FRAME_RATE=60\nLARP_GAME_EXE=/old/game.exe\n' > "$LARP_LINUX_CONFIG"
game="$tmp/My Games/GTA VI/game_scarlett_master.exe"
larp_save_game_exe "$game"
grep -qx 'LARP_FRAME_RATE=60' "$LARP_LINUX_CONFIG" || fail "other lines kept"
[[ "$(grep -c LARP_GAME_EXE "$LARP_LINUX_CONFIG")" == 1 ]] || fail "one LARP_GAME_EXE line"
ls "$LARP_LINUX_CONFIG".bak-* >/dev/null 2>&1 || fail "backup made"
got="$(unset LARP_GAME_EXE; # shellcheck source=/dev/null
  source "$LARP_LINUX_CONFIG"; printf '%s' "$LARP_GAME_EXE")"
[[ "$got" == "$game" ]] || fail "path with spaces read back ($got)"
printf 'ok: linux.env keeps its lines, replaces the game, makes a backup\n'

rm -rf "$tmp/cfg"
larp_save_game_exe "$game"
[[ -f "$LARP_LINUX_CONFIG" ]] || fail "new linux.env created"
printf 'ok: linux.env created when missing\n'

# Launcher files: desktop and menu, executable, Exec quoted per the spec.
root="$tmp/Games/Flint \$VI \"x\""
larp_install_shortcut flint-vi-light.desktop 'Flint-VI (Light)' "$root" --light
for f in "$HOME/Desktop/flint-vi-light.desktop" "$XDG_DATA_HOME/applications/flint-vi-light.desktop"; do
  [[ -x "$f" ]] || fail "$f exists and is executable"
  grep -qx 'Name=Flint-VI (Light)' "$f" || fail "name in $f"
  grep -qxF "Exec=\"$tmp/Games/Flint \\\$VI \\\"x\\\"/linux/run.sh\" --light" "$f" || fail "Exec in $f: $(grep Exec= "$f")"
  grep -qxF "Path=$root" "$f" || fail "Path in $f"
  if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate "$f" || fail "desktop-file-validate $f"
  fi
done
printf 'ok: launcher files on the desktop and in the menu, Exec quoted\n'

larp_install_shortcut flint-vi.desktop 'Flint-VI' "$tmp/Games/Flint-VI"
grep -qxF "Exec=\"$tmp/Games/Flint-VI/linux/run.sh\"" "$HOME/Desktop/flint-vi.desktop" || fail "no trailing args"
printf 'ok: no extra arguments for the normal shortcut\n'
printf 'setup-shortcuts: all passed\n'
