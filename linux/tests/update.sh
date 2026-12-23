#!/usr/bin/env bash
# linux/update.sh on a local fake release (no network): every shipped file is
# replaced, the user's files in bin/ stay, replacement shaders the release no
# longer ships are set aside, and an update cut short can be run again.
# Run: linux/tests/update.sh   (exit status 0 when every case passes)
set -euo pipefail

linux_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

fail() { printf 'FAIL: %s\n' "$1" >&2; exit 1; }
put() { mkdir -p "$(dirname "$1")" && printf '%s\n' "$2" > "$1"; }
has() { [[ -f "$1" && "$(cat "$1")" == "$2" ]] || fail "$3: expected '$2' in $1, got '$(cat "$1" 2>&1)'"; }

# The release: what release.yml puts in the Linux zip.
name="Flint-VI-v2.0.0-linux-proton"
pkg="$tmp/release/$name"
for file in bin/flint-vi.exe bin/shader-replace/1111111111111111.pixel.dxil \
    bin/shader-replace/nvidia-od/2222222222222222.compute.dxil docs/guide.md licenses/SDL3.txt \
    LICENSE README.md THIRD-PARTY-NOTICES.md ABOUT.md flint-launcher; do
  put "$pkg/$file" new
done
put "$pkg/VERSION" v2.0.0
mkdir -p "$pkg/linux"
cp "$linux_dir/update.sh" "$linux_dir/common.sh" "$pkg/linux/"
printf '# new\n' >> "$pkg/linux/common.sh"
(cd "$tmp/release" && python3 -m zipfile -c "$name.zip" "$name" && sha256sum "$name.zip" > SHA256SUMS.txt)

# Stubs: curl serves the folder above, pgrep finds no game, and mv ends the
# update at the call MV_STOP_AT names.
mkdir -p "$tmp/stubs"
cat > "$tmp/stubs/curl" <<'STUB'
#!/usr/bin/env bash
out="" url=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    -o) out="$2"; shift 2 ;;
    https://*) url="$1"; shift ;;
    *) shift ;;
  esac
done
case "$url" in
  */releases/latest) printf '{ "tag_name": "v2.0.0" }\n' ;;
  *) cp "$FAKE_RELEASE/${url##*/}" "$out" ;;
esac
STUB
printf '#!/bin/sh\nexit 1\n' > "$tmp/stubs/pgrep"
cat > "$tmp/stubs/mv" <<STUB
#!/usr/bin/env bash
if [[ -n "\${MV_STOP_AT:-}" ]]; then
  printf 'x' >> "\$MV_COUNT"
  if [[ "\$(wc -c < "\$MV_COUNT")" -ge "\$MV_STOP_AT" ]]; then kill -KILL "\$PPID"; exit 1; fi
fi
exec "$(command -v mv)" "\$@"
STUB
chmod +x "$tmp/stubs/"*

# An older install with files of the user's in it.
mine=(bin/bindings.ini bin/mods/my.asi bin/dlss/nvngx_dlss.dll bin/dlss-int8/dlssg_sm86.dll
  bin/mfg/MFGUnlocker.dll bin/streamline/sl.interposer.dll bin/xess/libxess.dll
  bin/fsr/amd_fidelityfx_loader_dx12.dll bin/shader-replace/notes.txt)
stale=(3333333333333333.pixel.dxil 3333333333333333.pixel.views nvidia-od/4444444444444444.compute.dxil)
install_old() {
  local root="$1" file
  for file in bin/flint-vi.exe bin/shader-replace/1111111111111111.pixel.dxil docs/guide.md \
      LICENSE README.md THIRD-PARTY-NOTICES.md ABOUT.md flint-launcher licenses/SDL3.txt; do
    put "$root/$file" old
  done
  for file in "${mine[@]}"; do put "$root/$file" mine; done
  for file in "${stale[@]}"; do put "$root/bin/shader-replace/$file" stale; done
  put "$root/VERSION" v1.0.0
  mkdir -p "$root/linux"
  cp "$linux_dir/update.sh" "$linux_dir/common.sh" "$root/linux/"
}

update() {
  local root="$1"; shift
  env -i PATH="$tmp/stubs:$PATH" HOME="$tmp/home" FAKE_RELEASE="$tmp/release" MV_COUNT="$root.count" "$@" \
    bash "$root/linux/update.sh"
}

check_mine() {
  local file
  for file in "${mine[@]}"; do has "$1/$file" mine "$2"; done
}

check_updated() {
  local root="$1" what="$2" file
  while IFS= read -r file; do
    cmp -s "$pkg/$file" "$root/$file" || fail "$what: $file is not the release's"
  done < <(find "$pkg" -type f -printf '%P\n')
  [[ -x "$root/flint-launcher" && -x "$root/linux/update.sh" ]] || fail "$what: launcher and scripts executable"
  for file in "${stale[@]}"; do
    [[ ! -e "$root/bin/shader-replace/$file" ]] || fail "$what: stale $file is still loaded"
    has "$root/bin/shader-replace-retired/$file" stale "$what"
  done
  [[ ! -e "$root/.flint-update" ]] || fail "$what: staging folder left behind"
  check_mine "$root" "$what"
}

root="$tmp/My Games/Flint-VI"
install_old "$root"
update "$root" >/dev/null
check_updated "$root" "update"
printf 'ok: shipped files replaced, the user'\''s kept, stale shaders set aside\n'

# Killed at each rename in turn: nothing of the user's is lost, the script is
# still there, and running it again finishes the job.
total="$(( $(find "$pkg" -type f | wc -l) + ${#stale[@]} ))"
for ((at = 1; at <= total; at++)); do
  root="$tmp/cut [v1] $at"  # brackets: a pattern to find(1)
  install_old "$root"
  if update "$root" MV_STOP_AT="$at" >/dev/null 2>&1; then fail "cut at rename $at: the update went on"; fi
  has "$root/VERSION" v1.0.0 "cut at rename $at"
  check_mine "$root" "cut at rename $at"
  for file in bin/flint-vi.exe flint-launcher linux/common.sh; do
    [[ -s "$root/$file" ]] || fail "cut at rename $at: $file is missing"
  done
  update "$root" >/dev/null
  check_updated "$root" "again after a cut at rename $at"
done
printf 'ok: an update killed at any of its %s renames is finished by the next one\n' "$total"

# A download that is not the published one changes nothing.
root="$tmp/bad"
install_old "$root"
printf '%064d  %s\n' 0 "$name.zip" > "$tmp/release/SHA256SUMS.txt"
if update "$root" >/dev/null 2>&1; then fail "a wrong SHA-256 was accepted"; fi
has "$root/VERSION" v1.0.0 "wrong SHA-256"
has "$root/bin/flint-vi.exe" old "wrong SHA-256"
check_mine "$root" "wrong SHA-256"
printf 'ok: a wrong SHA-256 changes nothing\n'
printf 'update: all passed\n'
