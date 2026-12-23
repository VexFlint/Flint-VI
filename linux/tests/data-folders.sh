#!/usr/bin/env bash
# Which folders the scripts use for saves, caches and linux.env: "flint", as in
# Flint-Launcher, unless only an older "larp" install holds something.
set -euo pipefail
cd "$(dirname "$0")/../.."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# Prints data, cache and linux.env, relative to the home folder $1.
folders() {
  (
    unset LARP_HOME LARP_LINUX_DATA LARP_LINUX_CACHE LARP_LINUX_CONFIG
    unset XDG_DATA_HOME XDG_CACHE_HOME XDG_CONFIG_HOME WINEPREFIX
    export HOME="$1"
    shift
    for assignment in "$@"; do export "${assignment?}"; done
    # shellcheck source=/dev/null
    source linux/common.sh
    larp_load_dirs
    printf '%s %s %s\n' "$LARP_LINUX_DATA" "$LARP_LINUX_CACHE" "$(larp_config_file)" | sed "s|$HOME/||g"
  )
}

check() {
  local name="$1" expected="$2" home="$3"
  shift 3
  local got
  got="$(folders "$home" "$@")"
  if [[ "$got" != "$expected" ]]; then
    printf 'FAIL %s\n  expected %s\n  got      %s\n' "$name" "$expected" "$got" >&2
    exit 1
  fi
  printf 'ok: %s\n' "$name"
}

put() { mkdir -p "$(dirname "$1")" && printf 'x=1\n' > "$1"; }

flint=".local/share/flint .cache/flint .config/flint/linux.env"
larp=".local/share/larp .cache/larp"

check "new install" "$flint" "$tmp/new"

mkdir -p "$tmp/empty/.local/share/larp/data"
check "an empty larp folder is not an install" "$flint" "$tmp/empty"

put "$tmp/saves/.local/share/larp/data/7952987A/save"
check "older saves stay in use" "$larp .config/flint/linux.env" "$tmp/saves"

put "$tmp/prefix/.local/share/larp/pfx/pfx/system.reg"
put "$tmp/prefix/.config/larp/linux.env"
check "an older prefix and linux.env stay in use" "$larp .config/larp/linux.env" "$tmp/prefix"

put "$tmp/both/.local/share/larp/data/save"
put "$tmp/both/.local/share/flint/data/save"
put "$tmp/both/.config/larp/linux.env"
put "$tmp/both/.config/flint/linux.env"
check "older saves stay in use when the launcher has its own too" "$larp .config/flint/linux.env" "$tmp/both"

put "$tmp/launcher/.local/share/flint/data/save"
check "the launcher's saves are shared by a new script install" "$flint" "$tmp/launcher"

check "LARP_HOME decides alone" "own own/cache .config/flint/linux.env" "$tmp/saves" "LARP_HOME=$tmp/saves/own"

printf 'data-folders: all passed\n'
