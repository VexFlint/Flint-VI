#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
# shellcheck source=/dev/null
source "$SCRIPT_DIR/common.sh"

REPO_ROOT="$(larp_repo_root)"
GITHUB_REPO="${FLINT_UPDATE_REPO:-VexFlint/Flint-VI}"

CHECK_ONLY=0
FORCE=0

usage() {
  cat <<'EOF'
Usage: linux/update.sh [options]

Download and apply the latest Flint-VI Linux/Proton release in place, verifying
SHA-256 against SHA256SUMS.txt. Preserves your saves, Proton prefix, shader/
pipeline caches and linux.env (the flint or larp folders in ~/.local/share,
~/.cache and ~/.config), and every file of yours in this folder: bin/bindings.ini,
bin/mods, and the DLLs you added (bin/dlss, bin/fsr, ...).

Options:
  --check    Check if a newer release is available without modifying files
  --force    Reinstall the latest release even if VERSION already matches
  -h, --help Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --check)
      CHECK_ONLY=1
      shift
      ;;
    --force)
      FORCE=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      printf 'error: unknown option: %s\n' "$1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

for tool in curl sha256sum; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    printf 'error: %s is required to update Flint-VI.\n' "$tool" >&2
    exit 1
  fi
done

if flint_game_running; then
  printf 'error: flint-vi.exe is currently running. Close the game before updating.\n' >&2
  exit 1
fi

if [[ -d "$REPO_ROOT/.git" && "$FORCE" -eq 0 && "$CHECK_ONLY" -eq 0 ]]; then
  printf 'error: %s is a git checkout, not a release package. Use git pull or pass --force.\n' "$REPO_ROOT" >&2
  exit 1
fi

CURRENT="unknown"
if [[ -f "$REPO_ROOT/VERSION" ]]; then
  CURRENT="$(tr -d '\r\n' < "$REPO_ROOT/VERSION")"
fi

printf 'Installed version: %s\n' "$CURRENT"
printf 'Checking latest release on GitHub (%s)...\n' "$GITHUB_REPO"

REL_JSON="$(curl -fsSL -H 'User-Agent: Flint-VI-Updater' -H 'Accept: application/vnd.github+json' \
  "https://api.github.com/repos/$GITHUB_REPO/releases/latest")"

LATEST="$(printf '%s' "$REL_JSON" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)"
if [[ -z "$LATEST" ]]; then
  printf 'error: could not parse latest release tag from GitHub API.\n' >&2
  exit 1
fi

printf 'Latest release:    %s\n' "$LATEST"

if [[ "$FORCE" -eq 0 && "$CURRENT" == "$LATEST" ]]; then
  printf 'Flint-VI is already up to date.\n'
  exit 0
fi

if [[ "$CHECK_ONLY" -eq 1 ]]; then
  printf 'Update available: %s -> %s\n' "$CURRENT" "$LATEST"
  exit 0
fi

ZIP_NAME="Flint-VI-${LATEST}-linux-proton.zip"
BASE_URL="https://github.com/$GITHUB_REPO/releases/download/$LATEST"

TMP_DIR="$(mktemp -d)"
STAGE_DIR="$REPO_ROOT/.flint-update"
trap 'rm -rf "$TMP_DIR" "$STAGE_DIR"' EXIT

printf 'Downloading %s...\n' "$ZIP_NAME"
curl -fsSL --retry 3 "$BASE_URL/$ZIP_NAME" -o "$TMP_DIR/$ZIP_NAME"
curl -fsSL --retry 3 "$BASE_URL/SHA256SUMS.txt" -o "$TMP_DIR/SHA256SUMS.txt"

EXPECTED_SHA="$(awk -v name="$ZIP_NAME" '{ f=$2; sub(/^\*/, "", f); if (f == name) { print tolower($1); exit } }' "$TMP_DIR/SHA256SUMS.txt")"
if [[ -z "$EXPECTED_SHA" ]]; then
  printf 'error: SHA-256 entry for %s not found in SHA256SUMS.txt.\n' "$ZIP_NAME" >&2
  exit 1
fi

ACTUAL_SHA="$(sha256sum "$TMP_DIR/$ZIP_NAME" | awk '{ print tolower($1) }')"
if [[ "$ACTUAL_SHA" != "$EXPECTED_SHA" ]]; then
  printf 'error: SHA-256 mismatch! Expected %s, got %s. Aborting with no changes.\n' "$EXPECTED_SHA" "$ACTUAL_SHA" >&2
  exit 1
fi

printf 'SHA-256 verified OK. Extracting...\n'
EXTRACT_DIR="$TMP_DIR/extract"
mkdir -p "$EXTRACT_DIR"
if command -v unzip >/dev/null 2>&1; then
  unzip -q "$TMP_DIR/$ZIP_NAME" -d "$EXTRACT_DIR"
elif command -v python3 >/dev/null 2>&1; then
  python3 -m zipfile -e "$TMP_DIR/$ZIP_NAME" "$EXTRACT_DIR"
else
  printf 'error: unzip or python3 is required to extract %s.\n' "$ZIP_NAME" >&2
  exit 1
fi

PKG_ROOT="$EXTRACT_DIR/Flint-VI-${LATEST}-linux-proton"
if [[ ! -f "$PKG_ROOT/bin/flint-vi.exe" ]]; then
  PKG_ROOT="$(find "$EXTRACT_DIR" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
fi
if [[ -z "$PKG_ROOT" || ! -f "$PKG_ROOT/bin/flint-vi.exe" ]]; then
  printf 'error: extracted archive is missing bin/flint-vi.exe.\n' >&2
  exit 1
fi

printf 'Applying update in %s (preserving saves, caches, and config)...\n' "$REPO_ROOT"
# Everything the package ships is copied beside the install first, then each
# file is renamed over its older self. No folder is ever removed or missing, so
# the user's own files stay, a running flint-launcher can be replaced, and an
# update cut short at any point is finished by running this script again:
# VERSION changes last.
rm -rf "$STAGE_DIR"
cp -r "$PKG_ROOT" "$STAGE_DIR"
chmod +x "$STAGE_DIR/linux/"*.sh "$STAGE_DIR/flint-launcher" 2>/dev/null || true
mapfile -d '' -t dirs < <(find "$STAGE_DIR" -mindepth 1 -type d -printf '%P\0')
for dir in "${dirs[@]}"; do
  mkdir -p "$REPO_ROOT/$dir"
done
mapfile -d '' -t files < <(find "$STAGE_DIR" -type f ! -path '*/.flint-update/VERSION' -printf '%P\0')
for file in "${files[@]}"; do
  mv -fT "$STAGE_DIR/$file" "$REPO_ROOT/$file"
done

# Replacement shaders an earlier release shipped and this one does not: the
# game would still load them. They are set aside, not deleted, because one the
# user made has the same kind of name.
SHADERS="bin/shader-replace"
RETIRED="bin/shader-replace-retired"
if [[ -n "$(find "$PKG_ROOT/$SHADERS" -name '*.dxil' -print -quit 2>/dev/null)" ]]; then
  mapfile -d '' -t files < <(find "$REPO_ROOT/$SHADERS" -type f -printf '%P\0')
  for file in "${files[@]}"; do
    if [[ ! -e "$PKG_ROOT/$SHADERS/$file" && "${file##*/}" =~ ^[0-9a-f]{16}\.(compute|pixel|vertex|mesh)\. ]]; then
      mkdir -p "$(dirname "$REPO_ROOT/$RETIRED/$file")"
      mv -fT "$REPO_ROOT/$SHADERS/$file" "$REPO_ROOT/$RETIRED/$file"
      printf 'Set aside a replacement shader this release does not ship: %s\n' "$RETIRED/$file"
    fi
  done
fi

if [[ -f "$STAGE_DIR/VERSION" ]]; then
  mv -fT "$STAGE_DIR/VERSION" "$REPO_ROOT/VERSION"
fi

printf '\nUpdated Flint-VI: %s -> %s\n' "$CURRENT" "$LATEST"
printf 'Preserved: saves, Proton prefix, shader/pipeline caches, linux.env, and your files in bin (bindings.ini, mods, DLLs).\n'
printf 'Note: if shaders changed in this release, flint-vi will recompile only what changed on next launch.\n'
