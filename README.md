# Flint-VI

[![CI](https://github.com/VexFlint/Flint-VI/actions/workflows/ci.yml/badge.svg)](https://github.com/VexFlint/Flint-VI/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

**Flint-VI** is a fork of [larpcity/larp](https://github.com/larpcity/larp), an open-source compatibility layer that runs an Xbox Series title from files the user supplies. It is built and tested on an AMD Radeon RX 9070 XT, both on **Windows** (native D3D12) and on **Linux** (Proton / vkd3d-proton, RADV). The same `flint-vi.exe` runs on both.

> [!IMPORTANT]
> **No proprietary or copyrighted files are included.** This repository contains only open-source code. It hosts no game files, assets, keys, cracks, Windows/Xbox system DLLs or proprietary GPU vendor binaries (the Windows release zip adds only the publishers' own unmodified AMD FSR, Intel XeSS and SDL3 binaries, with their licences, see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md); NVIDIA and Microsoft files are downloaded from their publishers on your say-so). You need your own copy of the game. Not affiliated with or endorsed by the game's developer or publisher.

## Download

Get the latest build from the **[Releases page](https://github.com/VexFlint/Flint-VI/releases)** (pre-releases included):

- **`Flint-VI-<version>-windows.zip`**: the complete Windows package.
- **`Flint-VI-<version>-linux-proton.zip`**: the Linux / Proton package.
- **`SHA256SUMS.txt`**: check the zip against it before extracting.

## Launch modes: Normal, Light, and 4 GB

Both Windows and Linux ship with the same launch modes (installers offer desktop shortcuts for Normal and Light):

| Mode | Who it's for | Windows | Linux | What it does |
|---|---|---|---|---|
| **Normal** | 12+ GB GPUs (default) | **Flint-VI** shortcut / `Play-Flint-VI.bat` | **Flint-VI** shortcut / `./linux/run.sh` | Uses your F10 console choice (Xbox Series X by default) and your own F10 settings. On Linux, pass `--hd`, `--2k`, or `--4k` for display-aware resolution/supersampling. |
| **Light** | 6–8 GB GPUs, 6-core CPUs | **Flint-VI (Light)** shortcut / `Play-Flint-VI-Light.bat` | **Flint-VI (Light)** shortcut / `./linux/run.sh --light` (or `--leve`) | Pins **Xbox Series S** mode (the game's own native Lockhart low profile for shadows, RT, water, volumetrics, trees, and 0 HD vehicles) and **1080p** (unless overridden), plus **editable** F10 defaults: textures 1 level down and 30 fps cap. |
| **4 GB** | 4 GB laptop GPUs (e.g. RTX 3050 4 GB) | `Play-Flint-VI-4GB.bat` | `./linux/run.sh --4gb` | Same as Light mode, at **720p** (`1280x720`) with the smallest card heap (`LARP_CARD_HEAP_MB=32`). Upscaler and frame generation stay free in F10. |

- **Upscaler mode stays free in F10** in Light mode — pick Quality, Balanced, or Performance yourself.
- Light defaults live in memory unless you edit a row in F10, so switching back to **Normal** keeps your normal `settings.ini` intact.
- Because the CPU is the main limit (~20–30 fps on most hardware), Light mode focuses on cutting VRAM use and keeping frame pacing steady.

## Windows: quick start

1. **Extract the WHOLE zip** to a folder (for example `C:\Games\Flint-VI`). Do not run anything from inside the zip.
2. **Double-click `Install-Flint-VI.bat`** (no Administrator needed). If SmartScreen says "Windows protected your PC", click **More info**, then **Run anyway**. Pick your game folder (the one with `game_scarlett_master.exe`). The installer puts a **Flint-VI** shortcut on the desktop and offers a **Flint-VI (Light)** shortcut too.
3. **Start the game** from the **Flint-VI** or **Flint-VI (Light)** shortcut (or `Play-Flint-VI.bat` / `Play-Flint-VI-Light.bat`). The first start compiles shaders: wait for the bar at the top of the screen to finish before using the pad or keyboard.
4. On a new install, Flint-VI offers **recommended settings** for your PC. Saying yes is safe at any time: frame generation changes at once, the upscaler change is taken once the game world is up.
5. **Updating later:** close the game and double-click **`Update-Flint-VI.bat`**. It downloads and SHA-256-verifies the latest release while keeping your saves (`data\`), shader/pipeline cache (`cache\`), and `game-dir.txt` intact.

   > [!IMPORTANT]
   > **Updated from an older version and want the Light shortcut? Run `Install-Flint-VI.bat` again after the update.** The updater replaces the files but does **not** create desktop shortcuts: only the installer does. Run it, keep your game folder, and answer **Y** to *"Create the Light shortcut too"*. Your saves and cache are not touched.

`HOW-TO-PLAY-Windows.txt` in the zip has the same steps.

What the Windows package holds:

| Path | What it is |
|---|---|
| `Install-Flint-VI.bat` | Picks the game folder (`game-dir.txt`), checks the runtimes, offers the optional downloads, creates desktop shortcuts (**Flint-VI** and optional **Flint-VI (Light)**) |
| `Get-Optional-Runtimes.bat` | Shows what is not in the zip (NVIDIA DLSS + Streamline, Microsoft DirectX 12 Agility SDK), where it comes from and its licence, and downloads it only if you answer Y (pinned SHA-256, nothing is run). Asked once by `Play-Flint-VI.bat`; run it again any time |
| `Play-Flint-VI.bat` | Starts the game in **Normal** mode; writes a log to `logs\` |
| `Play-Flint-VI-Light.bat` | Starts the game in **Light** mode (Series S + 1080p + editable F10 light defaults) |
| `Play-Flint-VI-4GB.bat` | Starts the game in **4 GB** mode (Series S + 720p + `LARP_CARD_HEAP_MB=32`) |
| `Update-Flint-VI.bat` | Downloads and verifies the latest release in place while preserving saves, cache, and `game-dir.txt` |
| `bin\flint-vi.exe` | Flint-VI itself |
| `bin\shader-replace\` | Compiled replacement shaders |
| `bin\fsr\` | AMD FidelityFX SDK 2.4.0 / FSR 4 (unmodified, signed) |
| `bin\xess\` | Intel XeSS SDK 3.0.2 (unmodified, signed) |
| `bin\SDL3.dll` | SDL3 3.4.20 (zlib licence, unmodified) |
| `licenses\`, `THIRD-PARTY-NOTICES.md` | Licence texts and notices for everything above, and the terms that apply to the third-party binaries |
| `bin\D3D12\`, `bin\dlss\`, `bin\streamline\` | **Not in the zip.** Optional downloads from Microsoft and NVIDIA via `Get-Optional-Runtimes.bat` (see the licence review in `docs/development/runtime-licence-review.md`) |

The Microsoft Visual C++ runtime is not in the zip either: install the [Visual C++ 2015-2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe) from Microsoft (the installer tells you if it is missing).

`cache\`, `data\` (settings and saves) and `logs\` are created next to the launchers on the first start. The release workflow fetches each shipped runtime from its publisher and checks it by SHA-256 and Authenticode; the repository itself holds none of them. This is a maintainer's reading of the licences, not legal advice.

### In game

| Key / Menu | Action |
|---|---|
| `F10` | Settings: upscaler, frame generation, Series S / X console, graphics, language, controls |
| `F9` | Performance overlay |
| `F7` | First-person camera |
| `Alt+Enter` | Fullscreen |
| Pause menu → **Exit game** | Cleanly closes the game without Alt+F4 (avoids triggering safe mode on the next launch) |

Keyboard, mouse and pad work together. Button prompts follow the last device used (keys, Xbox or PlayStation). DualSense and DualShock 4 work over USB and Bluetooth without extra files.

The game's own frame cap is 30 FPS; raise it in `F10` if your card has room. With frame generation 2x the screen then shows twice that.

## Linux (Proton)

Reference machine: CachyOS (`ntsync`), Ryzen 7 5700X3D, Radeon RX 9070 XT 16 GB (RADV), 64 GB DDR4, Valve `Proton - Experimental` via `umu-launcher`.

From the extracted Linux package, or from a source checkout:

```bash
./linux/setup.sh                                  # first time: Proton prefix, DLLs (FSR/DLSS), game folder, desktop shortcuts
./linux/build.sh                                  # source checkout only
./linux/run.sh                                    # Normal mode (or --hd / --2k / --4k)
./linux/run.sh --light                            # Light mode (alias: --leve)
./linux/run.sh --4gb                              # 4 GB GPU mode (720p + LARP_CARD_HEAP_MB=32)
./linux/update.sh                                 # update to the latest release in place (--check to check only)
```

> [!IMPORTANT]
> **Updated from an older version and want the Light shortcut? Run `./linux/setup.sh` again after `./linux/update.sh`**, from a terminal. The updater replaces the files but does **not** create desktop shortcuts: only setup does. Answer **y** to *"Create the Light shortcut too?"*. Your saves, prefix and cache are not touched.

In an interactive terminal, `./linux/setup.sh` mirrors `Install-Flint-VI.bat`: it asks for your game folder (`kdialog`/`zenity` or terminal prompt), saves it to `~/.config/larp/linux.env`, creates desktop & application-menu shortcuts (**Flint-VI** and optional **Flint-VI (Light)**), and offers to start the game (`--no-shortcuts` skips shortcuts).

The settings file is described in [linux/config.example.env](linux/config.example.env); `./linux/run.sh --help` lists the launch options.

## What Flint-VI adds over upstream `larp`

- **Normal & Light modes (Windows + Linux 1-to-1):** `Play-Flint-VI-Light.bat` and `linux/run.sh --light|--leve` run Xbox Series S (native Lockhart low profile) + 1080p with editable F10 soft defaults (`LARP_LIGHT_MODE=1`: textures 1 level down, 30 fps cap) for 6–8 GB GPUs / 6-core CPUs, leaving the upscaler mode free in F10 and never overwriting your Normal `settings.ini`.
- **Native "Exit game" in the pause menu:** closes the game cleanly from inside the pause menu instead of Alt+F4, preventing false safe-mode starts.
- **In-place auto-updaters (Windows + Linux):** `Update-Flint-VI.bat` and `linux/update.sh` download and SHA-256-verify the latest GitHub release while preserving saves, shader/pipeline caches, and game path configuration.
- **1-to-1 installers & desktop shortcuts:** `Install-Flint-VI.bat` (Windows) and `linux/setup.sh` (Linux) pick the game folder, verify/fetch runtimes (including NVIDIA DLSS + Frame Generation and AMD FSR on Linux), and create **Flint-VI** / **Flint-VI (Light)** shortcuts.
- **Windows on AMD Radeon RX 9000:** the shadow ray-query shaders keep the form AMD's Windows compiler (`amdxc64`) accepts; upstream's rewrite in larpcity/larp#6234 removes the device with `ParseAddress` on RDNA 4.
- **Safe settings changes at startup:** an upscaler change waits for the game's render phases, so a yes to the recommended settings in the first seconds no longer crashes the game.
- **`larp-recomp` (`LARP_RECOMP=1` by default, `0` turns it off):** native Rust/AVX2 versions of 52 hot CPU routines of the title (`sync`, `lookup`, `alloc`, `lod`, SIMD `spatial` culling, `core_rt`, `jobs`, `stream_gc`). Each checks its prologue bytes first; a function `larp` already patches is left alone.
- **F9 panel scale under gamescope:** the corner panel uses the larger of the system DPI and the window height over 1080, so it stays legible at `4K -> 1080p` supersampling.
- **`LARP_FSR_VERSION`:** pins the AMD FSR upscaler to an offered version (`4.1`, `3.1.6`...), like upstream's `LARP_FSR_FG_VERSION` does for frame generation.
- **`linux/run.sh` ergonomics:** `--hd`, `--2k`, `--4k` with display-aware `gamescope` supersampling, `--light`/`--leve`, Proton `SDL3.dll` auto-detection for DualSense, `Proton-CachyOS` lookup, and RDNA 4 defaults.

Everything else comes from upstream `larp`, merged regularly.

## Troubleshooting

| Symptom | What to do |
|---|---|
| The installer says `bin\flint-vi.exe was not found` | The zip was not fully extracted. Extract the whole zip and run the installer from the extracted folder. |
| `MSVCP140.dll` / `VCRUNTIME140.dll` missing | The zip ships them in `bin\`. If they were removed, install the [Visual C++ 2015-2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe). |
| Input does nothing at startup | Shaders are still compiling: wait for the bar at the top. For a DualSense, close Steam and DS4Windows. |
| Low detail and slow streaming right after a crash | Flint-VI starts in **safe mode** after a run that did not exit cleanly (lower memory budgets, no frame generation). Close the game normally once and start it again. |
| Textures or models arrive late | Keep the game on an internal SSD; USB drives stream too slowly. |
| Laptop or PC with integrated graphics | In **Windows Settings > System > Display > Graphics**, add `bin\flint-vi.exe` and set it to **High performance**. |
| NVIDIA: device removed after the loading screen | Run once from an Administrator PowerShell in the Flint-VI folder: `.\bin\flint-vi.exe nv-profile` (sets the NVIDIA driver shader heap automatically). |

Upstream's long user guides are not part of this tree. The Windows steps are in [HOW-TO-PLAY-Windows.txt](docs/launchers/HOW-TO-PLAY-Windows.txt); the engine's internals (architecture, shader cache, testing) are under [docs/development/](docs/development/architecture.md).

## Reporting bugs

When the game closes with an error, `Play-Flint-VI.bat` prints the path to the timestamped log file in `logs\`. On Linux, logs are written to `~/.local/share/larp/play.log` (and you can also run with `PROTON_LOG=1`). Check the log for personal data before sharing it, then open an issue on **[GitHub Issues](https://github.com/VexFlint/Flint-VI/issues)** with your GPU, driver version, CPU and RAM. For security issues, see **[SECURITY.md](SECURITY.md)**.

## Building from source

Requirements: Windows 10/11 x64, Rust through [rustup](https://rustup.rs) (it installs the version pinned in `rust-toolchain.toml`), Visual Studio 2022 C++ Build Tools, and the Windows 10/11 SDK (`dxc.exe`).

```powershell
cargo test --workspace
cargo build --release -p larp
```

This makes `target\release\flint-vi.exe` and compiles the replacement shaders into `target\shader-replace\`, which `target\release\flint-vi.exe` finds on its own. To play with a source build, copy `flint-vi.exe` over `bin\flint-vi.exe` in an extracted release package: that gives it the runtimes too.

To run it where it was built, give it each runtime piece:

| Runtime piece | Where `flint-vi.exe` looks |
|---|---|
| Replacement shaders | `LARP_SHADER_REPLACE`, else `shader-replace\` beside the exe, else `target\shader-replace` |
| Agility SDK (D3D12 runtime) | `D3D12\D3D12Core.dll` beside the exe (optional download into `bin\D3D12\` by `Get-Optional-Runtimes.bat`, or the NuGet package [`Microsoft.Direct3D.D3D12` 1.620.2](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.620.2)) |
| FSR | `LARP_FSR_PATH`, else `fsr\` beside the exe |
| DLSS | `LARP_DLSS_PATH`, else `dlss\` beside the exe (optional download into `bin\dlss\` by `Get-Optional-Runtimes.bat`) |
| Streamline (DLSS frame generation, Reflex) | `streamline\` beside the exe (optional download into `bin\streamline\` by `Get-Optional-Runtimes.bat`) |
| XeSS | `LARP_XESS_PATH`, else `xess\` beside the exe (from the package's `bin\xess\`) |
| SDL3 (optional: Switch Pro, 8BitDo, generic pads) | `LARP_SDL_PATH`'s folder, else `SDL3.dll` beside the exe (from the package's `bin\`) |
| DLSS INT8, MFG Unlocker, Frame Warp, Neural Rendering | never in the zip: `scripts\get-runtimes.ps1 -Destination bin -Components All` downloads them from their publishers with pinned SHA-256 (Neural Rendering only when named: `DLSSNR` or `DLSSNRCOMPAT`) |

`flint-vi.exe` links the Visual C++ runtime dynamically, so a PC needs the [Visual C++ 2015-2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe).

```powershell
& .\target\release\flint-vi.exe run "C:\path\to\game_scarlett_master.exe" --execute
```

### Building for a CPU without AVX-512

rustc targets generic x86-64 by default. If your build picks up host-native codegen instead — for example `$env:RUSTFLAGS = '-C target-cpu=native'`, or the same in a user-level `.cargo\config.toml` — the `.exe` uses every instruction of the CPU that builds it. Built that way on a CPU with AVX-512 (Ryzen 7000 and newer, Intel 11th-gen desktop), it stops on an AVX2-only CPU with `0xC000001D` (invalid instruction) before it writes a log. Pin the AVX2 baseline when the build must also start on those CPUs:

```powershell
$previous = $env:RUSTFLAGS
$env:RUSTFLAGS = "$previous -C target-cpu=x86-64-v3"
cargo build --release -p larp
$env:RUSTFLAGS = $previous
```

Cargo reads `CARGO_ENCODED_RUSTFLAGS` in preference to `RUSTFLAGS`, so if you already set it, append the flag there instead. Each Cargo-encoded argument is separated by the unit separator `0x1f` (`[char]0x1f` in PowerShell), and `-C` and its value are two arguments:

```powershell
$sep = [char]0x1f
$baseline = "-C${sep}target-cpu=x86-64-v3"
$previousEncoded = $env:CARGO_ENCODED_RUSTFLAGS
$env:CARGO_ENCODED_RUSTFLAGS =
    if ($previousEncoded) { "$previousEncoded$sep$baseline" } else { $baseline }
cargo build --release -p larp
$env:CARGO_ENCODED_RUSTFLAGS = $previousEncoded
```

`tools\build-windows-x86-64-v3.ps1` does this for `flint-vi.exe` and the diagnostics build `flint-vi-diag.exe`, and restores the caller's flags afterwards:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\build-windows-x86-64-v3.ps1
```

It writes both to `target\x86-64-v3\`.

`x86-64-v3` is a stricter baseline than AVX2 alone: rustc enables BMI1, F16C, LZCNT, MOVBE, POPCNT, CMPXCHG16B, XSAVE and the SSE4.x family on top of AVX2, BMI2 and FMA ([the full baseline](https://en.wikipedia.org/wiki/X86-64#Microarchitecture_levels)). Every Intel CPU from Haswell (2013) and every AMD CPU from Excavator (2015) has the whole baseline. Changing the rustc flags changes Cargo's fingerprints, so the next build without them recompiles the workspace.

See **[CONTRIBUTING.md](CONTRIBUTING.md)** for PR rules and CI checks.

---

## Credits, Contributors & License

### Upstream Foundations
- **CNF (`larp` commit `1c2a608`, `GPL-3.0-or-later`)** — original `larp` base preserved untouched on the [`stock-original`](https://github.com/larpcity/larp/tree/stock-original) branch.
- **VIctory** by Marvisak and contributors (`GPL-3.0-or-later`); the upstream repository currently answers with a DMCA takedown notice (HTTP 451).
- **[Darner](https://github.com/tyr0nsur/Darner)** and contributors (`GPL-3.0-or-later`) for DualSense HID, button prompts, `nv-profile`, HDR10, exposure, AMD `amdxc64` fixes, phone audio, direct mouse camera, and Z-ROX controller hold.
- **XCL** by ivall and contributors (`GPL-2.0-only`) as behavioral reference; the upstream repository currently answers with a DMCA takedown notice (HTTP 451).

### Community Contributors & Maintainers
Huge thanks to everyone whose PRs, debugging, DRED/RGD captures, and hardware testing made LarpCity possible:
- **Core Reviewers, GPU, Shaders, Memory & Stability:** `@vanya890`, `@ZerefDragnee1l`, `@Kal0s-design`, `@weidana678-star`, `@snakeed`, `@erdtreefaithful`, `@yyc160`, `@kadiratesdev`, `@ambrosia-works`, `@Lakanya`, `@smacket-dev`, `@prikhi`, `@SteamEngineAmur`, `@ExzoTikStyle`, `@unluckiestly`, `@mikakod`, `@az1111mb`, `@HolyRoses`, `@DriifterSelf`, `@Logan1h`, `@iws322112`, `@rtho782`, `@kirksw`, `@talfour`, `@Sans0001010`, `@owsware`, `@Bud-Open`, **Mitto** (`drawn-pipelines.txt` hot-PSO residency design).
- **AMD RDNA Debugging, Live-Quads Breakthrough & Community Forks:** `@Dyll-Dot`, `@Skilletz-ttv`, `@Spo7ty`, `@iceboerg00` (`larp-amd`), `@Bov3rs` (`larp-amd`), `@Zelbrad` (`VIda-LARP`), `@StormicK` (`larp-amd-linux`), `@MrStuffnStuff` (`larp-amd-linux`, repository unavailable (HTTP 404)).
- **Linux / SteamOS / Proton:** `@cadae`, `@r32601366`.
- **Controls, Input, Ultrawide, UI & Localisation:** `@greedtv92`, `@IndianStalker`, `@Kassadd`, `@860776819`, `@Logard0`, `@Lynat1k`, `@Wraithstalker90`, `@H-Bole`, `@Magn-coder`, `@SheppardX`, `@Omnicrash`, `@compl3xity1337`.
- **Fluxer Community Moderators:** **Xinsys** (`Xinsys#6772`) and **NotPecunia** (`9soqko#7988`).

Licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE).

