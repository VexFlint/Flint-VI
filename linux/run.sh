#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
SCRIPT_PATH="$SCRIPT_DIR/$(basename "${BASH_SOURCE[0]}")"
# shellcheck source=/dev/null
source "$SCRIPT_DIR/common.sh"

REPO_ROOT="$(larp_repo_root)"
larp_load_config "$REPO_ROOT"

DRY_RUN=0
RUN_SETUP=0
NO_TAIL=0
PRINT_ENV=0
PROFILE="release"
GAME_ARG=""
PASS_ARGS=()
LIGHT=0
FOURGB=0
ACTION="run"

usage() {
  cat <<'EOF'
Usage: linux/run.sh [options] [game_exe_or_dir] [-- extra larp args...]

Launch an Xbox Series title via larp.exe inside Proton (umu-run).

Options:
  --dry-run                Prepare without passing --execute to larp.exe
  --prepare-shaders        Translate the game's shaders and warm their pipelines, without
                           starting it (-- --pipelines, or -- --prepare-mode <mode>)
  --translate              The same for larp builds without prepare-shaders
  --setup                  Run linux/setup.sh before launching
  --profile <name>         Binary profile: release (default), diag, or tracy
  --gpu <auto|nvidia|amd>  Override GPU vendor detection
  --hd, --HD               Run at 1920x1080 (Full HD)
  --2k, --2K               Run at 2560x1440 (auto-uses gamescope if screen is smaller)
  --4k, --4K               Run at 3840x2160 (auto-uses gamescope if screen is smaller)
  --light, --leve          Light mode for weaker PCs (6-8 GB GPUs, 6-core CPUs):
                           Series S (native low profile) + 1080p, plus editable
                           F10 defaults (textures 1 level down, 30 fps).
                           Upscaler mode stays free in F10.
  --4gb, --4GB             4 GB laptop GPUs (RTX 3050 4 GB): light mode at 720p with
                           the smallest card heap (LARP_CARD_HEAP_MB=32).
                           Upscaler and frame generation stay free in F10.
  --no-tail                Do not stream play.log to stdout while running
  --print-env              Print resolved environment and command, then exit
  -h, --help               Show this help message
EOF
}

larp_detect_display_res() {
  local res=""
  if command -v kscreen-doctor >/dev/null 2>&1; then
    res="$(kscreen-doctor -o 2>/dev/null | sed 's/\x1b\[[0-9;]*m//g' | awk '/Geometry:/ { print $NF; exit }')"
  fi
  if [[ -z "$res" ]] && command -v xrandr >/dev/null 2>&1; then
    res="$(xrandr --current 2>/dev/null | awk '/\*/ { print $1; exit }')"
  fi
  if [[ -z "$res" ]]; then
    local f
    for f in /sys/class/drm/card*-*/status; do
      [[ -f "$f" ]] || continue
      if [[ "$(cat "$f" 2>/dev/null)" == "connected" ]]; then
        res="$(head -n 1 "${f%/status}/modes" 2>/dev/null || true)"
        [[ "$res" =~ ^[0-9]+x[0-9]+$ ]] && break
      fi
    done
  fi
  if [[ "$res" =~ ^[0-9]+x[0-9]+$ ]]; then
    printf '%s\n' "$res"
  else
    printf '1920x1080\n'
  fi
}

ORIG_ARGS=("$@")
while [[ $# -gt 0 ]]; do
  case "$1" in
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    --prepare-shaders|--translate)
      ACTION="${1#--}"
      shift
      ;;
    --setup)
      RUN_SETUP=1
      shift
      ;;
    --profile)
      if [[ $# -lt 2 ]]; then
        printf 'error: --profile requires an argument.\n' >&2
        exit 1
      fi
      PROFILE="$2"
      shift 2
      ;;
    --gpu)
      if [[ $# -lt 2 ]]; then
        printf 'error: --gpu requires auto, nvidia, or amd.\n' >&2
        exit 1
      fi
      export LARP_LINUX_GPU="$2"
      shift 2
      ;;
    --hd|--HD)
      export LARP_RESOLUTION="1920x1080"
      shift
      ;;
    --2k|--2K)
      export LARP_RESOLUTION="2560x1440"
      shift
      ;;
    --4k|--4K)
      export LARP_RESOLUTION="3840x2160"
      shift
      ;;
    --light|--leve)
      LIGHT=1
      shift
      ;;
    --4gb|--4GB)
      LIGHT=1
      FOURGB=1
      shift
      ;;
    --no-tail)
      NO_TAIL=1
      shift
      ;;
    --print-env)
      PRINT_ENV=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    --)
      shift
      PASS_ARGS+=("$@")
      break
      ;;
    -*)
      PASS_ARGS+=("$1")
      shift
      ;;
    *)
      if [[ -z "$GAME_ARG" ]]; then
        GAME_ARG="$1"
      else
        PASS_ARGS+=("$1")
      fi
      shift
      ;;
  esac
done

# Light mode for weaker PCs (6-8 GB cards, 6-core CPUs): pin Series S + 1080p
# (unless overridden by linux.env, env, --hd/--2k/--4k, or --console) and enable
# LARP_LIGHT_MODE=1 soft defaults inside larp so textures, 30 fps cap, and
# lighter RT/shadow/volumetric/LOD knobs stay editable in F10 (upscaler mode
# stays completely free in F10).
# --4gb is light mode for 4 GB laptop GPUs: 720p and the smallest card heap
# (LARP_CARD_HEAP_MB=32), each only where nothing else set it.
if [[ "$LIGHT" -eq 1 ]]; then
  export LARP_LIGHT_MODE="${LARP_LIGHT_MODE:-1}"
  if [[ "$FOURGB" -eq 1 ]]; then
    export LARP_RESOLUTION="${LARP_RESOLUTION:-1280x720}"
    export LARP_CARD_HEAP_MB="${LARP_CARD_HEAP_MB:-32}"
  fi
  export LARP_RESOLUTION="${LARP_RESOLUTION:-1920x1080}"
  if [[ " ${PASS_ARGS[*]} " != *" --console "* ]]; then
    PASS_ARGS+=("--console" "series-s")
  fi
fi

case "$PROFILE" in
  release|diag|tracy) ;;
  *)
    printf 'error: invalid profile "%s" (expected release, diag, or tracy).\n' "$PROFILE" >&2
    exit 1
    ;;
esac

if [[ "$ACTION" == "run" && "$DRY_RUN" -eq 0 && "$PRINT_ENV" -eq 0 && "${_LARP_IN_GAMESCOPE:-0}" != "1" && "${LARP_LINUX_GAMESCOPE:-auto}" != "0" ]] \
  && [[ "${LARP_RESOLUTION:-}" =~ ^([0-9]+)x([0-9]+)$ ]] \
  && command -v gamescope >/dev/null 2>&1; then
  TARGET_W="${BASH_REMATCH[1]}"
  TARGET_H="${BASH_REMATCH[2]}"
  DISPLAY_RES="$(larp_detect_display_res)"
  DISPLAY_W="${DISPLAY_RES%x*}"
  DISPLAY_H="${DISPLAY_RES#*x}"
  if [[ "${LARP_LINUX_GAMESCOPE:-auto}" == "1" || "$TARGET_W" -gt "$DISPLAY_W" || "$TARGET_H" -gt "$DISPLAY_H" ]]; then
    if [[ "$TARGET_W" -eq 2560 && "$TARGET_H" -eq 1440 && "$DISPLAY_W" -eq 1920 && "$DISPLAY_H" -eq 1080 ]]; then
      printf 'note: 2560x1440 on a 1920x1080 display uses non-integer scaling; --4k (exact 2:1 supersampling) or --hd gives sharper HUD/text.\n' >&2
    fi
    printf 'Flint-VI: virtual %sx%s -> display %sx%s via gamescope\n' "$TARGET_W" "$TARGET_H" "$DISPLAY_W" "$DISPLAY_H"
    export _LARP_IN_GAMESCOPE=1
    exec gamescope -w "$TARGET_W" -h "$TARGET_H" -W "$DISPLAY_W" -H "$DISPLAY_H" -f -- "$SCRIPT_PATH" "${ORIG_ARGS[@]}" \
      2> >(grep -vE '^(XIO:|\(EE\) failed to read Wayland|\[gamescope\] \[(Info|Warn)\]|\[gamescope\] \[Error\].*Failed to bind socket @/tmp/\.X11-unix/X0|\[gamescopereaper\] \[Info\]|\[Gamescope WSI\]|WARNING: radv|ATTENTION:|> Warning:|Errors from xkbcomp|The XKEYBOARD|      after [0-9]+ requests|  wl_surface|warning: queue 0x|No CAP_SYS_NICE|Performance will be affected)' >&2)
  fi
fi

if [[ "$RUN_SETUP" -eq 1 && "$PRINT_ENV" -eq 0 ]]; then
  "$SCRIPT_DIR/setup.sh" --no-launch
  # Setup may have saved the game's path in linux.env. A value already in the
  # environment wins over that file, so one that leads to no game is dropped first.
  if [[ ! -f "${LARP_GAME_EXE:-}" && ! -f "${LARP_GAME_EXE:-}/game_scarlett_master.exe" \
    && ! -f "${LARP_GAME_EXE:-}/game/game_scarlett_master.exe" ]]; then
    unset LARP_GAME_EXE
  fi
  larp_load_config "$REPO_ROOT"
fi

if [[ "$PRINT_ENV" -eq 0 ]] && ! command -v umu-run >/dev/null 2>&1; then
  larp_reexec_in_nix "$REPO_ROOT" "$SCRIPT_PATH" "${ORIG_ARGS[@]}" || true
  printf 'error: umu-run is required to launch larp under Proton.\n' >&2
  if [[ -f "$REPO_ROOT/flake.nix" ]]; then
    printf 'Install umu-launcher or run: nix develop "%s"\n' "$REPO_ROOT" >&2
  else
    printf 'Install umu-launcher.\n' >&2
  fi
  exit 1
fi

LARP_EXE="$REPO_ROOT/target/x86_64-pc-windows-msvc/$PROFILE/flint-vi.exe"
if [[ ! -f "$LARP_EXE" && -f "$REPO_ROOT/bin/flint-vi.exe" ]]; then
  # Release package layout: prebuilt binary beside the linux/ folder.
  LARP_EXE="$REPO_ROOT/bin/flint-vi.exe"
elif [[ ! -f "$LARP_EXE" && -f "$REPO_ROOT/target/x86_64-pc-windows-msvc/$PROFILE/larp.exe" ]]; then
  LARP_EXE="$REPO_ROOT/target/x86_64-pc-windows-msvc/$PROFILE/larp.exe"
elif [[ ! -f "$LARP_EXE" && -f "$REPO_ROOT/bin/larp.exe" ]]; then
  # Release package layout: prebuilt binary beside the linux/ folder.
  LARP_EXE="$REPO_ROOT/bin/larp.exe"
fi
if [[ ! -f "$LARP_EXE" ]]; then
  printf 'error: flint-vi.exe not found at %s\n' "$LARP_EXE" >&2
  printf 'Build it first with: %s/build.sh%s, or use a release package (bin/flint-vi.exe).\n' "$SCRIPT_DIR" "$([[ "$PROFILE" == "release" ]] || printf ' --%s' "$PROFILE")" >&2
  exit 1
fi

PROTON_DIR="$(larp_find_proton || true)"
if [[ -z "$PROTON_DIR" ]]; then
  printf 'error: no Steam Proton installation found. Set PROTONPATH=/path/to/proton.\n' >&2
  exit 1
fi

export GAMEID="${GAMEID:-umu-default}"
export PROTONPATH="$PROTON_DIR"

# MFG Unlocker under Proton needs nvcuda exposed so Streamline's DLSS-G wrapper
# can be patched. An explicit PROTON_NVIDIA_NVCUDA (0 included) stays.
if [[ -n "${LARP_MFG_UNLOCKER:-}" && "$LARP_MFG_UNLOCKER" != 0 && ! -v PROTON_NVIDIA_NVCUDA ]]; then
  export PROTON_NVIDIA_NVCUDA=1
fi
export LARP_CACHE_DIR="${LARP_CACHE_DIR:-$(larp_to_wine_path "$LARP_LINUX_CACHE")}"
launcher_saves="${XDG_DATA_HOME:-$HOME/.local/share}/flint/data"
if [[ -z "${LARP_DATA_DIR:-}" && "$LARP_LINUX_DATA/data" != "$launcher_saves" ]] && larp_has_files "$launcher_saves"; then
  printf 'note: this run uses the saves in %s; Flint-Launcher uses the ones in %s.\n' \
    "$LARP_LINUX_DATA/data" "$launcher_saves" >&2
fi
export LARP_DATA_DIR="${LARP_DATA_DIR:-$(larp_to_wine_path "$LARP_LINUX_DATA/data")}"

GAME_INPUT="${GAME_ARG:-${LARP_GAME_EXE:-}}"
if [[ -z "$GAME_INPUT" ]]; then
  printf 'error: no game executable specified.\n' >&2
  printf 'Pass /path/to/game_scarlett_master.exe or set LARP_GAME_EXE in ~/.config/flint/linux.env.\n' >&2
  exit 1
fi

if [[ -d "$GAME_INPUT" ]]; then
  if [[ -f "$GAME_INPUT/game_scarlett_master.exe" ]]; then
    GAME_EXE="$GAME_INPUT/game_scarlett_master.exe"
  elif [[ -f "$GAME_INPUT/game/game_scarlett_master.exe" ]]; then
    GAME_EXE="$GAME_INPUT/game/game_scarlett_master.exe"
  else
    printf 'error: could not find game_scarlett_master.exe inside directory "%s".\n' "$GAME_INPUT" >&2
    exit 1
  fi
else
  GAME_EXE="$GAME_INPUT"
fi

if [[ ! -f "$GAME_EXE" ]]; then
  printf 'error: game executable not found: %s\n' "$GAME_EXE" >&2
  exit 1
fi
GAME_EXE="$(larp_abspath "$GAME_EXE")"
GAME_DIR="$(dirname "$GAME_EXE")"

if [[ -z "${LARP_SDL_PATH:-}" ]]; then
  for sdl_dir in "$PROTON_DIR/files/share/xalia" "$PROTON_DIR/dist/share/xalia"; do
    if [[ -f "$sdl_dir/SDL3.dll" ]]; then
      export LARP_SDL_PATH
      LARP_SDL_PATH="$(larp_to_wine_path "$sdl_dir")"
      break
    fi
  done
fi
export NO_COLOR="${NO_COLOR:-1}"

if [[ ! -f "$WINEPREFIX/pfx/system.reg" ]]; then
  printf 'warning: Proton prefix %s is not initialized yet; run %s/setup.sh first for best results.\n' "$WINEPREFIX" "$SCRIPT_DIR" >&2
elif larp_has_old_d3dcompiler; then
  printf 'warning: d3dcompiler_47.dll is an outdated 2013 version; run %s/setup.sh to update it for host ray tracing.\n' "$SCRIPT_DIR" >&2
elif ! larp_has_native_d3dcompiler; then
  printf 'warning: native d3dcompiler_47.dll is not installed in %s/pfx; host ray tracing will stay disabled until %s/setup.sh runs.\n' "$WINEPREFIX" "$SCRIPT_DIR" >&2
fi

if [[ -n "${LARP_RESOLUTION:-}" ]]; then
  case "$LARP_RESOLUTION" in
    3840x2160|3440x1440|2560x1440|1920x1080|1664x936|1280x720) ;;
    *)
      printf 'warning: LARP_RESOLUTION=%s is not a patched Series X UI pool preset; standard presets are 3840x2160, 3440x1440, 2560x1440, 1920x1080, 1664x936, and 1280x720.\n' "$LARP_RESOLUTION" >&2
      ;;
  esac
fi

GPU_VENDOR="$(larp_detect_gpu)"
CPUS="$(nproc 2>/dev/null || echo 8)"
PRELOAD_DEFAULT="$(( (CPUS * 3) / 4 ))"
[[ "$PRELOAD_DEFAULT" -lt 4 ]] && PRELOAD_DEFAULT=4
[[ "$PRELOAD_DEFAULT" -gt 18 ]] && PRELOAD_DEFAULT=18

DSTORAGE_DEFAULT="$(( (CPUS * 2) / 3 ))"
[[ "$DSTORAGE_DEFAULT" -lt 4 ]] && DSTORAGE_DEFAULT=4
[[ "$DSTORAGE_DEFAULT" -gt 16 ]] && DSTORAGE_DEFAULT=16

# When LARP_PIPELINE_BLOBS=0 (#732 RADV/RDNA2 workaround), avoid forcing
# vkd3d-proton's pipeline_library_app_cache unless the user set VKD3D_CONFIG.
# Auto-discover Proton's bundled 64-bit SDL3.dll for DualSense/DS4/SDL gamepads when not beside larp.exe.
if [[ -z "${LARP_SDL_PATH:-}" && ! -f "$(dirname "$LARP_EXE")/SDL3.dll" && -f "$PROTON_DIR/files/share/xalia/SDL3.dll" ]]; then
  export LARP_SDL_PATH
  LARP_SDL_PATH="$(larp_to_wine_path "$PROTON_DIR/files/share/xalia")"
fi
_blobs_lower="${LARP_PIPELINE_BLOBS:-1}"
_blobs_lower="${_blobs_lower,,}"
if [[ "$_blobs_lower" != "0" && "$_blobs_lower" != "off" ]]; then
  export VKD3D_CONFIG="${VKD3D_CONFIG:-pipeline_library_app_cache}"
fi

SHADER_REPLACE_DIR="$REPO_ROOT/target/shader-replace"
if [[ ! -d "$SHADER_REPLACE_DIR" && -d "$REPO_ROOT/bin/shader-replace" ]]; then
  # Release package layout.
  SHADER_REPLACE_DIR="$REPO_ROOT/bin/shader-replace"
fi
if [[ -d "$SHADER_REPLACE_DIR" && -z "${LARP_SHADER_REPLACE:-}" ]]; then
  export LARP_SHADER_REPLACE
  LARP_SHADER_REPLACE="$(larp_to_wine_path "$SHADER_REPLACE_DIR")"
fi

# No frame-rate pin: larp starts the cap at its highest F10 step (120), light
# mode at 30, and settings.ini or F10 change it. Set LARP_FRAME_RATE to force one.
# Leave LARP_PRELOAD_THREADS unset unless the user chose one so larp's
# RAM- and UMA-aware worker cap protects 16 GB systems and handhelds (#456, #755).
# LARP_SUBRENDER_WORKERS left unset: larp then records with 8 threads and the
# title's async compute off. Measured on Linux (RX 9070 XT, house deck, 3x60 s
# each, 2026-12-11): 8 threads 28.7 FPS vs 5 threads (async on) 26.8 FPS.
export LARP_DSTORAGE_WORKERS="${LARP_DSTORAGE_WORKERS:-$DSTORAGE_DEFAULT}"
export LARP_DSTORAGE_CACHE_GB="${LARP_DSTORAGE_CACHE_GB:-64}"
export LARP_PIPELINE_WAIT_MS="${LARP_PIPELINE_WAIT_MS:-8}"

# Discover libraries without pinning the upscaler, its mode, frame generation or
# Reflex: a variable set here overrides settings.ini and locks the F10 row.
dlss_symlinks=()
case "$GPU_VENDOR" in
  nvidia)
    export PROTON_FORCE_NVAPI="${PROTON_FORCE_NVAPI:-1}"
    export VKD3D_FILTER_DEVICE_NAME="${VKD3D_FILTER_DEVICE_NAME:-NVIDIA}"
    export DXVK_FILTER_DEVICE_NAME="${DXVK_FILTER_DEVICE_NAME:-NVIDIA}"
    export __GL_SHADER_DISK_CACHE="${__GL_SHADER_DISK_CACHE:-1}"
    export __GL_SHADER_DISK_CACHE_SKIP_CLEANUP="${__GL_SHADER_DISK_CACHE_SKIP_CLEANUP:-1}"
    export __GL_SHADER_DISK_CACHE_PATH="${__GL_SHADER_DISK_CACHE_PATH:-$LARP_LINUX_CACHE/gl-shader-cache}"

    if [[ -e "$LARP_LINUX_DLSS_DIR/nvngx_dlss.dll" ]]; then
      export LARP_DLSS_PATH="${LARP_DLSS_PATH:-$(larp_to_wine_path "$LARP_LINUX_DLSS_DIR")}"
      dlss_symlinks+=("$LARP_LINUX_DLSS_DIR/nvngx_dlss.dll")
      if [[ -e "$LARP_LINUX_DLSS_DIR/nvngx_dlssg.dll" ]]; then
        # The generator is left unnamed on purpose: one named here is never
        # replaced when it fails, and DLSS's cannot generate on RTX 20/30 (it
        # needs an RTX 40 or newer card; NGX answers 0xBAD00001
        # FeatureNotSupported), so naming it leaves frame generation off for
        # the whole run. Unnamed, the layer takes DLSS's where it can generate
        # and FSR's where it cannot. Name one here
        # (LARP_FRAME_GENERATOR=dlss|fsr|mvfg|ditto) to pin it.
        dlss_symlinks+=("$LARP_LINUX_DLSS_DIR/nvngx_dlssg.dll")
      fi
      if [[ -e "$LARP_LINUX_DLSS_DIR/nvngx_dlssd.dll" ]]; then
        dlss_symlinks+=("$LARP_LINUX_DLSS_DIR/nvngx_dlssd.dll")
      fi
    fi
    ;;
  amd)
    export AMD_VULKAN_ICD="${AMD_VULKAN_ICD:-RADV}"
    # The glass prepass is left out for AMD's Windows compiler (amdxc64), which
    # RADV is not: keep it.
    export LARP_AMD_GLASS_PREPASS="${LARP_AMD_GLASS_PREPASS:-1}"
    # FSR 4 in place of FSR 3.1, when this Proton can (larp_proton_has_fsr4).
    if larp_proton_has_fsr4 "$PROTON_DIR"; then
      export PROTON_FSR4_UPGRADE="${PROTON_FSR4_UPGRADE:-1}"
    fi
    if [[ -z "${LARP_FSR_PATH:-}" && -f "$LARP_LINUX_FSR_DIR/amd_fidelityfx_loader_dx12.dll" ]]; then
      LARP_FSR_PATH="$(larp_to_wine_path "$LARP_LINUX_FSR_DIR")"
      export LARP_FSR_PATH
    elif [[ -z "${LARP_FSR_PATH:-}" && -f "$REPO_ROOT/bin/fsr/amd_fidelityfx_loader_dx12.dll" ]]; then
      # Release package: the DLLs it ships.
      LARP_FSR_PATH="$(larp_to_wine_path "$REPO_ROOT/bin/fsr")"
      export LARP_FSR_PATH
    fi
    if [[ "${LARP_RADV_TRANSFER_QUEUE:-0}" == "1" ]]; then
      case ",${RADV_EXPERIMENTAL:-}," in
        *,transfer_queue,*) ;;
        ,,) export RADV_EXPERIMENTAL="transfer_queue" ;;
        *) export RADV_EXPERIMENTAL="${RADV_EXPERIMENTAL},transfer_queue" ;;
      esac
    fi
    ;;
esac

PV_RW="$(larp_collect_pv_paths \
  "$REPO_ROOT" \
  "$GAME_DIR" \
  "$LARP_LINUX_DATA" \
  "$LARP_LINUX_CACHE" \
  "$WINEPREFIX" \
  "$LARP_LINUX_DLSS_DIR" \
  "${dlss_symlinks[@]}")"
if [[ -n "$PV_RW" ]]; then
  export PRESSURE_VESSEL_FILESYSTEMS_RW="$PV_RW"
fi

LARP_EXE_WIN="$(larp_to_wine_path "$LARP_EXE")"
GAME_EXE_WIN="$(larp_to_wine_path "$GAME_EXE")"
if [[ "$ACTION" != "run" ]]; then
  # Keep the last run's play.log: it is what a report about the game needs.
  LARP_LINUX_LOG="$(dirname "$LARP_LINUX_LOG")/prepare.log"
fi
LOG_WIN="$(larp_to_wine_path "$LARP_LINUX_LOG")"

if [[ "$ACTION" == "run" ]]; then
  RUN_ARGS=("run" "$GAME_EXE_WIN")
  if [[ "$DRY_RUN" -eq 0 ]]; then
    RUN_ARGS+=("--execute")
  fi
else
  RUN_ARGS=("$ACTION" "$(larp_to_wine_path "$GAME_DIR")")
fi
RUN_ARGS+=("${PASS_ARGS[@]}")

if [[ "$PRINT_ENV" -eq 1 ]]; then
  cat <<EOF
GPU vendor:                   $GPU_VENDOR
PROTONPATH:                   $PROTONPATH
WINEPREFIX:                   $WINEPREFIX
LARP_LINUX_DATA:              $LARP_LINUX_DATA
LARP_LINUX_CACHE:             $LARP_LINUX_CACHE
PRESSURE_VESSEL_FILESYSTEMS_RW=${PRESSURE_VESSEL_FILESYSTEMS_RW:-}
LARP_CACHE_DIR:               $LARP_CACHE_DIR
LARP_DATA_DIR:                $LARP_DATA_DIR
LARP_SHADER_REPLACE:          ${LARP_SHADER_REPLACE:-}
LARP_DLSS_PATH:               ${LARP_DLSS_PATH:-}
LARP_UPSCALER:                ${LARP_UPSCALER:-}
LARP_UPSCALER_SCALE:          ${LARP_UPSCALER_SCALE:-}
LARP_FRAME_GENERATION:        ${LARP_FRAME_GENERATION:-}
LARP_FRAME_GENERATOR:         ${LARP_FRAME_GENERATOR:-}
LARP_REFLEX:                  ${LARP_REFLEX:-}
LARP_RESOLUTION:              ${LARP_RESOLUTION:-}
LARP_TEXTURE_DETAIL:          ${LARP_TEXTURE_DETAIL:-}
LARP_FRAME_RATE:              ${LARP_FRAME_RATE:-}
LARP_LIGHT_MODE:              ${LARP_LIGHT_MODE:-}
LARP_CARD_HEAP_MB:            ${LARP_CARD_HEAP_MB:-}
Light mode:                   $LIGHT
4 GB mode:                    $FOURGB
larp action:                  $ACTION
larp args:                    ${PASS_ARGS[*]}
LARP_DISPLAY_MODE:            ${LARP_DISPLAY_MODE:-}
LARP_PRELOAD_THREADS:         ${LARP_PRELOAD_THREADS:-}
LARP_DSTORAGE_WORKERS:        ${LARP_DSTORAGE_WORKERS:-}
LARP_EXE_WIN:                 $LARP_EXE_WIN
GAME_EXE_WIN:                 $GAME_EXE_WIN
LOG_WIN:                      $LOG_WIN
EOF
  exit 0
fi

mkdir -p "$(dirname "$LARP_LINUX_LOG")" "$LARP_LINUX_DATA/data" "$LARP_LINUX_CACHE/gl-shader-cache"
: > "$LARP_LINUX_LOG"

BATCH_ARGS=()
for arg in "${RUN_ARGS[@]}"; do
  BATCH_ARGS+=("$(larp_cmd_quote "$arg")")
done
BATCH_EXE="$(larp_cmd_quote "$LARP_EXE_WIN")"
BATCH_LOG="$(larp_cmd_quote "$LOG_WIN")"

BATCH_FILE="$(mktemp -p "$LARP_LINUX_CACHE" larp-launch.XXXXXX.cmd)"
BATCH_WIN="$(larp_to_wine_path "$BATCH_FILE")"

cat > "$BATCH_FILE" <<EOF
@echo off
$BATCH_EXE ${BATCH_ARGS[*]} > $BATCH_LOG 2>&1
set LARP_RC=%ERRORLEVEL%
echo [larp exited with code %LARP_RC%] >> $BATCH_LOG
exit /b %LARP_RC%
EOF

TAIL_PID=""
cleanup() {
  larp_inhibit_idle_stop
  if [[ -n "$TAIL_PID" ]]; then
    kill "$TAIL_PID" 2>/dev/null || true
    wait "$TAIL_PID" 2>/dev/null || true
  fi
  rm -f "$BATCH_FILE"
}
trap cleanup EXIT

if [[ "$NO_TAIL" -eq 0 ]]; then
  tail -n +1 -f "$LARP_LINUX_LOG" &
  TAIL_PID=$!
fi

if [[ "$DRY_RUN" -eq 0 ]]; then
  larp_inhibit_idle_start || true
fi

# AMD's FidelityFX frame generation reads the Windows build and does not start on a Windows 10
# build, which is what a Proton prefix reports ("the context could not be made (FidelityFX 6)").
# Report Windows 11 to flint-vi.exe (and larp.exe) only (Wine's per-program setting), once per prefix.
# LARP_WIN11=0 leaves the prefix as it is.
if [[ "$DRY_RUN" -eq 0 && "$GPU_VENDOR" == "amd" && -n "${LARP_FSR_PATH:-}" && "${LARP_WIN11:-1}" != "0" ]]     && ! larp_has_win11_appdefault "$WINEPREFIX/pfx/user.reg"; then
  printf 'Reporting Windows 11 to flint-vi.exe for FSR frame generation (LARP_WIN11=0 skips this)...
'
  if ! umu-run reg add 'HKCU\Software\Wine\AppDefaults\flint-vi.exe' /v Version /t REG_SZ /d win11 /f >/dev/null 2>&1 \
    || ! umu-run reg add 'HKCU\Software\Wine\AppDefaults\larp.exe' /v Version /t REG_SZ /d win11 /f >/dev/null 2>&1; then
    printf 'warning: could not set Windows 11 for flint-vi.exe: FSR frame generation may not start.
' >&2
  fi
fi

set +e
umu-run cmd /c "$BATCH_WIN" 2>&1 \
  | grep --line-buffered -vE '^(\[Gamescope WSI\]|  (pApplicationName|applicationVersion|pEngineName|engineVersion|apiVersion):|WARNING: radv is not a conformant|WARNING: Executable not found: cmd|Proton: Error: unable to use parent for game drive|ATTENTION: default value of option vk_wsi)'
UMU_RC="${PIPESTATUS[0]}"
set -e

sleep 0.2
LARP_RC="$(sed -n 's/^\[larp exited with code \([0-9-]*\)\].*/\1/p' "$LARP_LINUX_LOG" | tail -n 1 | tr -d '\r')"

# A run that ended before its first frame (#4000): say what is known and which
# Proton to try, whatever the exit status was.
if [[ "$ACTION" == "run" ]]; then
  larp_no_first_frame_hint "$LARP_LINUX_LOG" "$PROTON_DIR"
fi

if [[ "$UMU_RC" -ne 0 ]]; then
  exit "$UMU_RC"
fi
if [[ -n "$LARP_RC" && "$LARP_RC" -ne 0 ]]; then
  exit "$LARP_RC"
fi
