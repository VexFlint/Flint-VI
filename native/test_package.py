# SPDX-License-Identifier: GPL-3.0-or-later
# VODKA Continued, 2026-12-28. Check shared VISE, audio, title and ray reconstruction sources.
# VODKA Continued, 2026-12-28. Track the shared adapter and Super Resolution sources.
# VODKA Continued, 2026-12-28. Track the shared lamp shader in Native builds.
# VODKA Continued, 2026-12-28. Track the shared F10 menu and its layout.
# VODKA Continued, 2026-12-28. Include the shared F9 sources and Outfit license.
# VODKA Continued, 2026-12-28. Check the shipped DualSense and NIS notices and shared inputs.
# VODKA Continued, 2026-12-27. Match standalone diagnostics to this launch.
# VODKA Continued, 2026-12-27. Exercise native session ownership across restarts.
# VODKA Continued, 2026-12-27. Check source labels and refuse stale packages.
# VODKA Continued, 2026-12-27. Check the active desktop profile across launches.
# VODKA Continued, 2026-12-27. Verify cache requests across native launches.
# VODKA Continued, 2026-12-27. Check the prepared launcher passes memory budgets only to the game.
# VODKA Continued, 2026-12-26. Check opt-in crash details across child processes.
# VODKA Continued, 2026-12-26. Verify NVIDIA selection through the launcher.
"""Portable package checks and an optional Unix process fixture for the real native launcher."""
import json
import os
from pathlib import Path
from shutil import copyfile
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
import unittest
from unittest.mock import patch

import package


class Package(unittest.TestCase):
    def test_allowlist_ignores_player_files_and_interruption(self):
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            for name in (*package.TOOLS, "flint-vi-native.exe", "render.pack", "save.dat", "extra.dll"):
                (root / name).write_bytes(b"fixture")
            dest = root / "dist" / "native"
            (root / "flint-shadermaker.exe").unlink()
            with self.assertRaises(ValueError):
                package.stage(root, dest)
            self.assertFalse(dest.exists())
            (root / "flint-shadermaker.exe").write_bytes(b"maker")
            package.stage(root, dest)
            licenses = (dest / "THIRD-PARTY-LICENSES.txt").read_text(encoding="utf-8")
            self.assertIn("opus-pure 0.2.4   (BSD-3-Clause)", licenses)
            self.assertIn("Copyright 2026 Stephen Berry", licenses)
            self.assertIn("opus-pure", (dest / "NOTICE.md").read_text(encoding="utf-8"))
            self.assertEqual((dest / "licenses/NIS-LICENSE.txt").read_bytes(),
                             (package.ROOT.parent / "crates/larp-gpu/src/nis/LICENSE.txt").read_bytes())
            self.assertEqual((dest / "licenses/Outfit-OFL.txt").read_bytes(),
                             (package.ROOT.parent / "launcher/src/fonts/OFL.txt").read_bytes())
            self.assertEqual((dest / "licenses/VI-Ultrawide-CREDITS.txt").read_bytes(),
                             (package.ROOT.parent / "crates/larp-ultrawide/CREDITS.txt").read_bytes())
            self.assertEqual(
                {p.relative_to(dest).as_posix() for p in dest.rglob("*") if p.is_file()},
                set(package.TOOLS) | set(package.NOTICES),
            )
            with self.assertRaises(FileExistsError):
                package.stage(root, dest)


class BuildIdentity(unittest.TestCase):
    def test_only_a_clean_checkout_can_supply_a_revision(self):
        sha = "a1" * 20
        header = f"# branch.oid {sha}\n# branch.head (detached)\n".encode()
        with TemporaryDirectory() as tmp, patch.dict(os.environ, {}, clear=True):
            repo = Path(tmp)
            with patch.object(package, "ROOT", repo / "native"), patch.object(subprocess, "run") as run:
                self.assertIsNone(package.source_revision())
                run.assert_not_called()
                (repo / ".git").touch()  # A linked worktree has a file here.
                run.return_value.stdout = header
                self.assertEqual(package.source_revision(), sha)
                paths = run.call_args.args[0]
                for source in ("native", "third-party", ".cargo", "crates/larp-formats/src/bcpack",
                               "crates/larp-gpu/src/frame/framepace.rs", "crates/larp-game", "crates/larp-ultrawide",
                               "crates/larp-hle/src/settings/menu", "crates/larp-hle/src/settings/legacy.rs", "crates/larp-hle/src/settings/pause.rs",
                               "crates/larp-hle/src/settings/pause", "crates/larp-hle/src/scriptevents.rs",
                               "crates/larp-hle/src/beer/title.rs",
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
                               "crates/larp-gpu/src/dlss/sr.rs", "crates/larp-gpu/src/rrraw",
                               "crates/larp-gpu/src/overlay/fit.rs", "crates/larp-gpu/src/overlay/adapter.rs",
                               "crates/larp-shader/src/emit/by_hash/rr_raw.rs", "crates/larp-shader/src/emit/lower/rr_raw.rs",
                               "crates/larp-gpu/src/nis", "crates/larp-gpu/src/transfer.hlsl", "shaders/smooth",
                               "crates/larp-gpu/src/dlss/nr", "crates/larp-overlay",
                               "launcher/src/fonts", "launcher/src-tauri/icons/icon.ico", "apps/larp/build_support/exe_icon.rs",
                               "apps/larp/Cargo.toml", "Cargo.toml"):
                    self.assertIn(source, paths[paths.index("--") + 1:])
                self.assertNotIn("crates/larp-gpu/src/overlay", paths[paths.index("--") + 1:])
                for status in (b"", b"# branch.oid (initial)\n", b"# branch.oid private-value\n",
                               header + b"1 M. staged\n", header + b"1 .M changed\n",
                               header + b"? untracked\n"):
                    run.return_value.stdout = status
                    self.assertIsNone(package.source_revision())
                for failure in (FileNotFoundError(), subprocess.CalledProcessError(1, "git"),
                                subprocess.TimeoutExpired("git", 10)):
                    run.side_effect = failure
                    self.assertIsNone(package.source_revision())

    def test_build_id_goes_to_cargo_only_and_stale_output_is_not_staged(self):
        sha = "ab" * 20
        with patch.dict(os.environ, {}, clear=True), patch.object(package, "stage") as stage, \
                patch.object(subprocess, "run") as cargo, patch.object(package, "source_revision") as revision:
            revision.return_value = sha
            package.build()
            self.assertEqual(cargo.call_args.kwargs["env"]["HUSTLER_BUILD_ID"], "git-" + sha)
            self.assertNotIn("HUSTLER_BUILD_ID", os.environ)
            stage.assert_called_once()
            revision.return_value = None
            package.build()
            self.assertNotIn("HUSTLER_BUILD_ID", cargo.call_args.kwargs["env"])
            with patch.dict(os.environ, HUSTLER_BUILD_ID="release-label"):
                revision.reset_mock()
                package.build()
                self.assertEqual(cargo.call_args.kwargs["env"]["HUSTLER_BUILD_ID"], "release-label")
                revision.assert_not_called()
            stage.reset_mock()
            for after in (None, "12" * 20):
                revision.side_effect = [sha, after]
                with self.assertRaises(RuntimeError):
                    package.build()
            stage.assert_not_called()


# Only the children are fixtures. Run the compiled launcher with real paths, status codes and files.
FIXTURE = r"""
import os
from pathlib import Path
import shutil
import sys

me = Path(sys.argv[0])
args = sys.argv[1:]
action = args[0]
with open("actions", "a") as log:
    print(me.name, action, file=log)
assert "LARP_PC_RENDER_SWAP" not in os.environ
assert "LARP_CONSOLE" not in os.environ
assert "HUSTLER_AFTER" not in os.environ
playing = action == "-skipToIIS" and "VODKA_NATIVE_VALIDATE" not in os.environ
assert os.environ.get("VODKA_NATIVE_DESKTOP_STOP") == (os.environ.get("EXPECT_STOP") if playing else None)
assert os.environ.get("LARP_D3D12_DRED") == (os.environ.get("EXPECT_DRED") if playing else None)
cache = os.environ.get("EXPECT_CACHE_GB", "15") if playing else "15"
assert os.environ.get("LARP_DSTORAGE_CACHE_GB") == (cache if action == "-skipToIIS" else None)
for kind in ("CARD", "STREAM"):
    expected = os.environ.get(f"EXPECT_{kind}_MB") if playing else None
    assert os.environ.get(f"LARP_{kind}_BUDGET_MB") == expected
if action == "has" and args[-1] == "nvidia" and os.environ.get("FAIL") == "nvidia":
    sys.exit(9)
if os.environ.get("FAIL") == action:
    if playing:
        print("fixture game failed", file=sys.stderr)
    sys.exit(9)
if action == "settings":
    if os.getenv("SEED_OLD_LOG"):
        Path(f"play-{os.getppid()}.log").write_text("earlier session")
    print(os.environ.get("ADAPTER", "000000000000003b"), os.environ.get("CARD", "card1"))
elif action == "pc-program":
    assert Path(args[1]).is_file()
    shutil.copy2(me, args[2])
elif action == "make":
    assert os.environ["VODKA_NATIVE_ADAPTER"] == "000000000000003b"
    Path(args[2]).write_bytes(b"pack")
elif action == "check":
    assert Path(args[1]).read_bytes() == b"pack"
elif action == "-skipToIIS":
    assert os.environ["VODKA_NATIVE_ADAPTER"] == os.environ.get("ADAPTER", "000000000000003b")
    assert os.environ["LARP_NO_MODS"] == "1"
    assert "VODKA_NATIVE_ALLOW_PROFILE" not in os.environ
    for name in ("LARP_PC_DLSS", "LARP_PC_STREAMLINE"):
        assert os.environ.get(name) == os.environ.get("EXPECT_NVIDIA")
    assert Path(os.environ["LARP_GAME_DIR"]).name == "game & fixtures"
    assert Path(os.environ["LARP_DATA_DIR"]) == Path.cwd() / "data"
    assert Path(os.environ["LARP_CACHE_DIR"]) == Path.cwd() / "cache"
    if playing and os.getenv("RESTART_FIXTURE"):
        import subprocess
        # Like ending::anew, leave the replacement using the same log handles.
        subprocess.Popen([sys.executable, "-c", '''
from pathlib import Path
import sys, time
sys.stdin.read()
print("x" * 262144, flush=True)
Path("restarted").touch()
for _ in range(1000):
    if Path("return").exists():
        break
    time.sleep(.01)
print("successor finished", file=sys.stderr)
'''], stdin=subprocess.PIPE)
    elif "VODKA_NATIVE_VALIDATE" not in os.environ:
        with open("played", "a") as output:
            print(os.environ["LARP_RESOLUTION"], file=output)
elif action not in ("fetch", "stage", "has"):
    sys.exit(2)
"""


@unittest.skipUnless(os.name == "posix" and os.getenv("NATIVE_TEST_BINARY"), "requires a Unix host build")
class Launch(unittest.TestCase):
    def play_log_name(self, stderr):
        prefix = "Play log for this launch: %LOCALAPPDATA%\\VodkaContinued\\Native\\"
        names = [line[len(prefix):] for line in stderr.splitlines() if line.startswith(prefix)]
        self.assertEqual(len(names), 1, stderr)
        self.assertRegex(names[0], r"^play-\d+(-\d+)?\.log$")
        return names[0]

    def test_prepare_failure_retry_and_play(self):
        with TemporaryDirectory() as tmp:
            base = Path(tmp).resolve()
            game = base / "game & fixtures"
            game.mkdir()
            for name in ("game_scarlett_master.exe", "shaders.rpf"):
                (game / name).write_bytes(b"fixture")
            exe = base / "vodka-native"
            copyfile(os.environ["NATIVE_TEST_BINARY"], exe)
            exe.chmod(0o700)
            for name in package.TOOLS:
                if name == "flint-native.exe":
                    continue
                tool = base / name
                tool.write_text("#!" + sys.executable + "\n" + FIXTURE)
                tool.chmod(0o700)
            root = base / "flint" / "Native"

            def run(action, *flags, success=True, **env):
                result = subprocess.run(
                    [exe, action, game, *flags],
                    env=dict(os.environ, LOCALAPPDATA=str(base), LARP_PC_RENDER_SWAP="leak",
                             HUSTLER_AFTER="leak", LARP_D3D12_DRED="leak", LARP_PC_DLSS="1", LARP_PC_STREAMLINE="1",
                             LARP_DSTORAGE_CACHE_GB="9999", LARP_CARD_BUDGET_MB="9999", LARP_STREAM_BUDGET_MB="9999",
                             VODKA_NATIVE_ALLOW_PROFILE="1", VODKA_NATIVE_DESKTOP_STOP="leak", **env),
                    capture_output=True, text=True, timeout=20,
                )
                self.assertEqual(result.returncode == 0, success, result.stderr)
                # The fixture game is silent except when it starts and fails.
                if action == "play" and env.get("FAIL") == "-skipToIIS":
                    self.assertIn("Native game exited", result.stderr)
                    self.assertNotIn(str(base), result.stderr)
                    name = self.play_log_name(result.stderr)
                    self.assertEqual((root / name).read_text().strip(), "fixture game failed")
                    previous, stamp = name.removesuffix(".log").rsplit("-", 1)
                    self.assertTrue(stamp.isdigit())
                    self.assertEqual((root / (previous + ".log")).read_text(), "earlier session")
                else:
                    self.assertNotIn("Play log for this launch", result.stderr)
                return result.stdout

            details = "GPU crash diagnostics requested"
            self.assertNotIn(details, run("plan"))
            for mode in ("full", "faults"):
                self.assertIn(f"{details}: {mode}", run("plan", "--dred", mode))
            cache = "--dstorage-cache-gb"
            self.assertIn("texture disk cache limit: 15 GiB", run("plan"))
            self.assertIn("texture disk cache: off", run("plan", cache, "0"))
            self.assertIn("texture disk cache limit: 4 GiB", run("plan", cache, "4"))
            budgets = ("--card-budget", "6144", "--stream-budget", "2048")
            preview = run("plan", *budgets)
            self.assertIn("VRAM budget cap requested: 6144 MB", preview)
            self.assertIn("Streaming target requested: 2048 MB", preview)
            self.assertFalse(root.exists())
            run("play", success=False)
            run("prepare", "--fetch")
            first = (root / "current").read_text()
            self.assertFalse((root / "played").exists())
            for step in ("pc-program", "stage", "make", "check", "-skipToIIS"):
                run("prepare", success=False, FAIL=step)
                self.assertEqual((root / "current").read_text(), first)
            run("play", "--resolution", "1920x1080", "--dred", "faults", *budgets, cache, "0",
                EXPECT_CACHE_GB="0", EXPECT_DRED="faults", EXPECT_CARD_MB="6144", EXPECT_STREAM_MB="2048")
            run("play", success=False, CARD="card2")
            run("play", success=False, ADAPTER="invalid")
            run("play", success=False, FAIL="has")
            run("play", success=False, FAIL="-skipToIIS", SEED_OLD_LOG="1")
            # This rejection happens before a game starts. The last failure's
            # nonempty log is still there, but does not describe this attempt.
            run("play", success=False, FAIL="settings")
            run("play", "--nvidia", success=False)
            program = root / first.splitlines()[0] / "render.pack"
            program.write_bytes(b"oops")
            run("play", success=False)
            self.assertEqual((root / "played").read_text(), "1920x1080\n")
            run("prepare")
            run("play", ADAPTER="000000000000003c")
            self.assertEqual((root / "played").read_text(), "1920x1080\nauto\n")
            self.assertEqual((root / "actions").read_text().count(" fetch\n"), 1)
            run("prepare", "--nvidia", EXPECT_NVIDIA="1")
            current = root / "current"
            saved = current.read_text()
            run("play", EXPECT_NVIDIA="1")
            self.assertIn("NVIDIA features requested: true", run("plan"))
            self.assertIn("NVIDIA features requested: false", run("plan", "--no-nvidia"))
            run("play", "--no-nvidia", "--dred", "full", cache, "4", EXPECT_DRED="1", EXPECT_CACHE_GB="4")
            run("play", "--allow-nvidia-profile", success=False)
            run("play", "--no-nvidia", success=False, FAIL="nvidia")
            run("play", success=False, FAIL="nvidia", EXPECT_NVIDIA="1")
            run("prepare", success=False, FAIL="check")
            self.assertEqual(current.read_text(), saved)
            run("play", EXPECT_NVIDIA="1")
            # An earlier generation has no saved choice but still has a keyed package set.
            current.write_text("\n".join(saved.splitlines()[:3]) + "\n")
            run("play", success=False)
            run("play", "--nvidia", EXPECT_NVIDIA="1")
            run("prepare")
            run("play")
            run("play", "--nvidia", success=False)
            # Only the top-level launch values are active. Read them again on each invocation.
            config = base / "launcher-config.json"
            profile = ("--launcher-config", config)
            one = dict(resolution="2560x1440", cardBudget=4096, streamBudget=1536, dstorageCacheGb=0,
                       gpuCrashDiagnostics=True, console="series-s", customEnv="LARP_PC_RENDER_SWAP=1")
            two = dict(resolution="default", cardBudget=None, streamBudget=None, dstorageCacheGb=None,
                       gpuCrashAuto=True)
            for active, inactive in ((one, two), (two, one)):
                data = "\ufeff" + json.dumps(dict(launch=active, profiles={"Other": {"launch": inactive}},
                                       paths={"gameDir": "ignored"}))
                config.write_text(data)
                preview = run("plan", *profile)
                if active is one:
                    self.assertEqual(preview.count("Native Series X resolution: 2560x1440"), 1)
                    self.assertIn("texture disk cache: off", preview)
                    self.assertIn(f"{details}: full", preview)
                    stop = "0123456789abcdef" * 2
                    run("play", *profile, "--desktop-stop", stop, EXPECT_STOP=stop, EXPECT_DRED="1", EXPECT_CACHE_GB="0",
                        EXPECT_CARD_MB="4096", EXPECT_STREAM_MB="1536")
                    run("play", "--resolution", "auto", *profile, "--dred", "off",
                        EXPECT_CACHE_GB="0", EXPECT_CARD_MB="4096", EXPECT_STREAM_MB="1536")
                else:
                    self.assertNotIn(details, preview)
                    run("play", *profile)
                self.assertEqual(config.read_text(), data)
            # The original game exits. Its replacement keeps using the same
            # data and log, so neither play nor prepare may take the lock.
            with subprocess.Popen([exe, "play", game], stderr=subprocess.PIPE, text=True,
                                  env=dict(os.environ, LOCALAPPDATA=str(base), RESTART_FIXTURE="1")) as player:
                try:
                    for _ in range(500):
                        if (root / "restarted").exists():
                            break
                        time.sleep(.01)
                    self.assertTrue((root / "restarted").exists())
                    run("play", success=False)
                    run("prepare", success=False)
                    self.assertIsNone(player.poll())
                finally:
                    (root / "return").touch()
                    player.wait(timeout=10)
                self.assertEqual(player.returncode, 0)
                name = self.play_log_name(player.stderr.read())
                self.assertRegex(name, rf"^play-{player.pid}(-\d+)?\.log$")
                log = (root / name).read_text()
                self.assertIn("x" * 262144, log)
                self.assertIn("successor finished", log)
            run("play")
            # The package key must reject an extra marker on a plain generation.
            current.write_text(current.read_text() + "nvidia\n")
            run("play", success=False, EXPECT_NVIDIA="1")
            self.assertEqual((root / "played").read_text(), "1920x1080\n" + "auto\n" * 6 + "2560x1440\nauto\nauto\nauto\n")
            self.assertEqual((root / "actions").read_text().count(" fetch\n"), 1)
            self.assertEqual(len(list(game.iterdir())), 2)


if __name__ == "__main__":
    unittest.main()
