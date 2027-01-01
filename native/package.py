"""Build the optional native folder on Windows. Never read an installed game."""
# SPDX-License-Identifier: GPL-3.0-or-later
# VODKA Continued, 2026-12-28. Track external VISE, audio, title and ray reconstruction inputs.
# VODKA Continued, 2026-12-28. Track the shared adapter and Super Resolution sources.
# VODKA Continued, 2026-12-28. Track the shared lamp shader in Native builds.
# VODKA Continued, 2026-12-28. Track the shared F10 menu and its layout.
# VODKA Continued, 2026-12-28. Include the shared F9 sources and Outfit license.
# VODKA Continued, 2026-12-28. Ship the NIS license and check shared sources for build identification.
# VODKA Continued, 2026-12-27. Identify native packages in the existing startup log.
# VODKA Continued, 2026-12-28. Track resolution inputs and ship VI-Ultrawide credits.
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent
TARGET = "x86_64-pc-windows-msvc"
TOOLS = ("flint-program.exe", "flint_game.dll", "flint-shadermaker.exe", "flint-packtool.exe", "flint-native.exe")
NOTICES = {
    "LICENSE": "LICENSE",
    "CHANGELOG.md": "CHANGELOG.md",
    "docs/PC_SYSTEM.md": "docs/PC_SYSTEM.md",
    "docs/PC_RENDER.md": "docs/PC_RENDER.md",
    "CREDITS.md": "CREDITS.md",
    "NOTICE.md": "NOTICE.md",
    "README.md": "README.md",
    "THIRD-PARTY-LICENSES.txt": "THIRD-PARTY-LICENSES.txt",
    "licenses/D3D12MA.txt": "crates/larp-gpu/d3d12ma/LICENSE.txt",
    "licenses/D3D12MA-NOTICES.txt": "crates/larp-gpu/d3d12ma/NOTICES.txt",
    "licenses/NIS-LICENSE.txt": "../crates/larp-gpu/src/nis/LICENSE.txt",
    "licenses/Outfit-OFL.txt": "../launcher/src/fonts/OFL.txt",
    "licenses/VI-Ultrawide-CREDITS.txt": "../crates/larp-ultrawide/CREDITS.txt",
    "licenses/libdeflate.txt": "../third-party/libdeflate-1.27/COPYING",
    "licenses/opus.txt": "../third-party/opus-1.5.2/COPYING",
    "licenses/opus-authors.txt": "../third-party/opus-1.5.2/AUTHORS",
}


def stage(release, destination):
    if destination.exists() or destination.is_symlink():
        raise FileExistsError(f"Move the old package before building again: {destination}")
    files = {name: release / name for name in TOOLS}
    files.update({name: ROOT / path for name, path in NOTICES.items()})
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as scratch:
        folder = Path(scratch) / "native"
        for name, source in files.items():
            if source.is_symlink() or not source.is_file() or not source.stat().st_size:
                raise ValueError(f"Missing or invalid package input: {name}")
            target = folder / name
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(source.read_bytes())
        folder.rename(destination)


def source_revision():
    """Only claim an identifiable checkout with clean native sources."""
    repo = ROOT.parent
    if ROOT.name != "native" or not (repo / ".git").exists() or any(key in os.environ for key in (
        "GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "LARP_DEFLATE_SRC", "LARP_OPUS_SRC",
    )):
        return None

    def git(*args):
        return subprocess.run(
            ["git", "--no-optional-locks", *args], cwd=repo, check=True,
            capture_output=True, timeout=10, env=dict(os.environ, GIT_NO_LAZY_FETCH="1"),
        ).stdout

    try:
        git("ls-files", "--error-unmatch", "--", "native/package.py", "native/Cargo.lock")
        # The renderer, UI, input and launcher crates also compile shared sources.
        # Cargo also reads the parent configuration and bundled libraries.
        status = git("status", "--porcelain=v2", "--branch", "--no-ahead-behind", "--no-renames",
                     "--untracked-files=normal",
                     "--ignore-submodules=none", "--",
                     "native", "third-party", ".cargo", "crates/larp-formats/src/bcpack",
                     "crates/larp-gpu/src/frame/framepace.rs", "crates/larp-game", "crates/larp-ultrawide",
                     "crates/larp-hle/src/beer/title.rs", "crates/larp-hle/src/settings/menu", "crates/larp-hle/src/settings/legacy.rs", "crates/larp-hle/src/settings/pause.rs",
                     "crates/larp-hle/src/settings/pause", "crates/larp-hle/src/scriptevents.rs",
                     "crates/larp-hle/src/mapmark.rs",
                     "crates/larp-hle/src/modules/gameinput", "crates/larp-loader/src/detour.rs",
                     "crates/larp-hle/src/modules/speech.rs", "crates/larp-hle/src/modules/xgame_abi.rs",
                     "crates/larp-hle/src/modules/xgameui.rs",
                     "crates/larp-hle/src/modules/media/resolver.rs",
                     "crates/larp-hle/src/modules/files/mount.rs",
                     "crates/larp-hle/src/modules/files/calls.rs",
                     "crates/larp-hle/src/modules/kernel/identity.rs",
                     "crates/larp-hle/src/modules/lifecycle/exit.rs",
                     "crates/larp-hle/src/modules/net/loopback.rs",
                     "crates/larp-hle/src/modules/placement/boost.rs",
                     "crates/larp-hle/src/modules/placement/topology.rs",
                     "crates/larp-hle/src/modules/xgame/objects.rs", "crates/larp-hle/src/modules/xsystem/objects.rs",
                     "crates/larp-hle/src/modules/xnetworking.rs",
                     "crates/larp-hle/src/modules/xuser.rs",
                     "crates/larp-hle/src/modules/storage.rs",
                     "crates/larp-hle/src/modules/xpackage.rs",
                     "crates/larp-hle/src/modules/xgamesave/objects.rs",
                     "crates/larp-hle/src/modules/xasync.rs", "crates/larp-hle/src/modules/xasync/direct.rs",
                     "crates/larp-hle/src/modules/xstore.rs", "crates/larp-hle/src/runtime/manifest.rs",
                     "crates/larp-game/src/manifest.rs",
                     "crates/larp-hle/src/modules/display.rs", "crates/larp-gpu/src/capture/photo/shared.rs",
                     "crates/larp-gpu/src/primitive/half.rs",
                     "crates/larp-hle/src/modules/xgamesave/layout.rs", "crates/larp-hle/src/modules/xgamesave/legacy.rs",
                     "crates/larp-gpu/src/framewaits/sleeps.rs",
                     "apps/larp/src/record_room.rs",
                     "crates/larp-gpu/src/copyback/pitch.rs",
                     # VODKA Continued, 2026-12-29. Include the shared VRAM record sources.
                     "crates/larp-gpu/src/vram/record.rs",
                     "crates/larp-gpu/src/vram/limit.rs",
                     "crates/larp-gpu/src/cardmem/summary.rs",
                     "crates/larp-hle/src/modules/apu/workers/timing.rs",
                     "crates/larp-hle/src/modules/apu/workers/producer.rs",
                     "crates/larp-gpu/src/gamedisplay.rs", "crates/larp-gpu/src/windowplace.rs", "crates/larp-gpu/src/outputrate.rs",
                     "crates/larp-hle/src/modules/spatial.rs", "crates/larp-hle/src/modules/spatial_core.rs",
                     "crates/larp-gpu/src/overlay/fit.rs", "crates/larp-gpu/src/overlay/adapter.rs",
                     "crates/larp-gpu/src/rrraw", "crates/larp-gpu/src/dlss/sr.rs",
                     "crates/larp-shader/src/emit/by_hash/rr_raw.rs", "crates/larp-shader/src/emit/lower/rr_raw.rs",
                     "crates/larp-gpu/src/nis", "crates/larp-gpu/src/transfer.hlsl", "shaders/smooth",
                     "crates/larp-gpu/src/dlss/nr", "crates/larp-overlay",
                     "launcher/src/fonts", "launcher/src-tauri/icons/icon.ico", "apps/larp/build_support/exe_icon.rs", "apps/larp/Cargo.toml", "Cargo.toml")
    except (OSError, subprocess.SubprocessError):
        return None
    # Porcelain v2 puts branch metadata in # headers. Never copy names,
    # paths or diagnostics into the build, only the complete object ID.
    if any(not line.startswith(b"# ") for line in status.splitlines()):
        return None
    match = re.search(rb"(?m)^# branch\.oid ([0-9a-f]{40}|[0-9a-f]{64})\r?$", status)
    return match[1].decode("ascii") if match else None


def build():
    env = os.environ.copy()
    revision = None if "HUSTLER_BUILD_ID" in env else source_revision()
    if revision:
        env["HUSTLER_BUILD_ID"] = "git-" + revision
    target = ROOT / "target"
    subprocess.run(
        ["cargo", "build", "--locked", "--offline", "--release", "--target", TARGET,
         "--target-dir", str(target), "-p", "hustler-game", "-p", "hustler-shadermaker",
         "-p", "hustler-packtool", "-p", "vodka-native"],
        cwd=ROOT, check=True, env=env,
    )
    if revision and source_revision() != revision:
        raise RuntimeError("Native sources changed or could no longer be verified. Rebuild before packaging.")
    stage(target / TARGET / "release", ROOT / "dist" / "native")


def main():
    if os.name != "nt":
        raise SystemExit("Build with the x64 Visual Studio developer shell on Windows.")
    build()


if __name__ == "__main__":
    main()
