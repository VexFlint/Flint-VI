#!/usr/bin/env bash
# linux/run.sh --light (alias --leve) fills in the light-mode settings only
# where nothing else set them, and adds --console series-s unless a console
# was passed; --4gb is light mode at 720p with LARP_CARD_HEAP_MB=32. Run: linux/tests/light-mode.sh   (exit status 0 when it passes)
set -euo pipefail

linux_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

mkdir -p "$tmp/package/linux" "$tmp/package/bin" "$tmp/proton" "$tmp/fsr"
cp "$linux_dir/run.sh" "$linux_dir/common.sh" "$tmp/package/linux/"
touch "$tmp/package/bin/larp.exe" "$tmp/game.exe" "$tmp/proton/proton" \
  "$tmp/fsr/amd_fidelityfx_loader_dx12.dll"

print_env() {
  local config="$1"; shift
  env -i PATH="$PATH" HOME="$tmp" LARP_LINUX_CONFIG="$config" \
    PROTONPATH="$tmp/proton" LARP_FSR_PATH="Z:${tmp//\//\\}\\fsr" \
    LARP_PRELOAD_THREADS=1 LARP_LINUX_GAMESCOPE=0 \
    bash "$tmp/package/linux/run.sh" --print-env --gpu amd "$tmp/game.exe" "$@"
}

assert_value() {
  local output="$1" key="$2" expected="$3" actual
  if ! actual="$(grep -m1 "^$key:" <<<"$output")"; then
    printf 'Missing %s in --print-env output\n' "$key" >&2
    exit 1
  fi
  actual="${actual#*:}"
  actual="${actual#"${actual%%[![:space:]]*}"}"
  if [[ "$actual" != "$expected" ]]; then
    printf 'Expected %s=%q, got %q\n' "$key" "$expected" "$actual" >&2
    exit 1
  fi
}

normal="$(print_env /dev/null)"
assert_value "$normal" "Light mode" 0
assert_value "$normal" LARP_LIGHT_MODE ''
assert_value "$normal" LARP_RESOLUTION ''
assert_value "$normal" LARP_CARD_HEAP_MB ''
assert_value "$normal" "4 GB mode" 0
assert_value "$normal" LARP_FRAME_RATE ''
assert_value "$normal" "larp args" ''

for flag in --light --leve; do
  light="$(print_env /dev/null "$flag")"
  assert_value "$light" "Light mode" 1
  assert_value "$light" LARP_LIGHT_MODE 1
  assert_value "$light" LARP_RESOLUTION 1920x1080
  assert_value "$light" LARP_UPSCALER_SCALE ''
  assert_value "$light" LARP_TEXTURE_DETAIL ''
  assert_value "$light" LARP_FRAME_RATE ''
  assert_value "$light" "larp args" '--console series-s'
  assert_value "$light" LARP_CARD_HEAP_MB ''
  assert_value "$light" "4 GB mode" 0
done

for flag in --4gb --4GB; do
  small="$(print_env /dev/null "$flag")"
  assert_value "$small" "Light mode" 1
  assert_value "$small" "4 GB mode" 1
  assert_value "$small" LARP_LIGHT_MODE 1
  assert_value "$small" LARP_RESOLUTION 1280x720
  assert_value "$small" LARP_CARD_HEAP_MB 32
  assert_value "$small" LARP_UPSCALER_SCALE ''
  assert_value "$small" LARP_FRAME_RATE ''
  assert_value "$small" LARP_PRELOAD_THREADS 1
  assert_value "$small" "larp args" '--console series-s'
done

printf 'LARP_FRAME_RATE=60\nLARP_UPSCALER_SCALE=quality\n' > "$tmp/linux.env"
mine="$(print_env "$tmp/linux.env" --light --2k -- --console series-x)"
assert_value "$mine" LARP_LIGHT_MODE 1
assert_value "$mine" LARP_FRAME_RATE 60
assert_value "$mine" LARP_UPSCALER_SCALE quality
assert_value "$mine" LARP_RESOLUTION 2560x1440
assert_value "$mine" "larp args" '--console series-x'

# Explicit settings win over the 4 GB defaults.
printf 'LARP_RESOLUTION=1920x1080\nLARP_CARD_HEAP_MB=64\n' > "$tmp/small.env"
own="$(print_env "$tmp/small.env" --4gb -- --console series-x)"
assert_value "$own" LARP_LIGHT_MODE 1
assert_value "$own" LARP_RESOLUTION 1920x1080
assert_value "$own" LARP_CARD_HEAP_MB 64
assert_value "$own" "larp args" '--console series-x'
flag_res="$(print_env /dev/null --4gb --2k)"
assert_value "$flag_res" LARP_RESOLUTION 2560x1440
assert_value "$flag_res" LARP_CARD_HEAP_MB 32
printf 'Light mode launcher checks passed.\n'
