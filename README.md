# Flint-VI

[![CI](https://github.com/VexFlint/Flint-VI/actions/workflows/ci.yml/badge.svg)](https://github.com/VexFlint/Flint-VI/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

**Flint-VI** is a fork of [larpcity/larp](https://github.com/larpcity/larp), an open-source compatibility layer that runs an Xbox Series title from files the user supplies. It is built and tested on an AMD Radeon RX 9070 XT, both on **Windows** (native D3D12) and on **Linux** (Proton / vkd3d-proton, RADV). The same `flint-vi.exe` runs on both.

> [!IMPORTANT]
> **No proprietary or copyrighted files are included.** This repository contains only open-source code. It hosts no game files, assets, keys, cracks, Windows/Xbox system DLLs or proprietary GPU vendor binaries (the Windows release zip adds only the publishers' own redistributable runtimes, listed below). You need your own copy of the game. Not affiliated with or endorsed by the game's developer or publisher.

## Download

Get the latest build from the **[Releases page](https://github.com/VexFlint/Flint-VI/releases)** (pre-releases included):

- **`Flint-VI-<version>-windows.zip`**: the complete Windows package.
- **`Flint-VI-<version>-linux-proton.zip`**: the Linux / Proton package.
- **`SHA256SUMS.txt`**: check the zip against it before extracting.

## Windows: quick start

1. **Extract the WHOLE zip** to a folder (for example `C:\Games\Flint-VI`). Do not run anything from inside the zip.
2. **Double-click `Install-Flint-VI.bat`** (no Administrator needed). If SmartScreen says "Windows protected your PC", click **More info**, then **Run anyway**. Pick your game folder (the one with `game_scarlett_master.exe`). The installer puts a **Flint-VI** shortcut on the desktop.
3. **Start the game from the Flint-VI shortcut** (or `Play-Flint-VI.bat`). The first start compiles shaders: wait for the bar at the top of the screen to finish before using the pad or keyboard.
4. On a new install, Flint-VI offers **recommended settings** for your PC. Saying yes is safe at any time: frame generation changes at once, the upscaler change is taken once the game world is up.

`HOW-TO-PLAY-Windows.txt` in the zip has the same steps.

What the Windows package holds:

| Path | What it is |
|---|---|
| `Install-Flint-VI.bat` | Picks the game folder (`game-dir.txt`), checks the runtimes, creates the desktop shortcut |
| `Play-Flint-VI.bat` | Starts the game; writes a log to `logs\` |
| `bin\flint-vi.exe` | Flint-VI itself |
| `bin\shader-replace\` | Compiled replacement shaders |
| `bin\D3D12\` | Microsoft DirectX 12 Agility SDK 1.620.2 (unmodified, signed) |
| `bin\fsr\` | AMD FidelityFX SDK 2.4.0 / FSR 4 (unmodified, signed) |
| `bin\dlss\` | NVIDIA DLSS 310.9.16, upscaler and frame generation (unmodified, signed) |
| `bin\msvcp140.dll`, `bin\vcruntime140*.dll` | Microsoft Visual C++ runtime |

`cache\`, `data\` (settings and saves) and `logs\` are created next to the launchers on the first start. The release workflow fetches each runtime from its publisher and checks it by SHA-256 and Authenticode; the repository itself holds none of them.

### In game

| Key | Action |
|---|---|
| `F10` | Settings: upscaler, frame generation, Series S / X console, graphics, language, controls |
| `F9` | Performance overlay |
| `F7` | First-person camera |
| `Alt+Enter` | Fullscreen |

Keyboard, mouse and pad work together. Button prompts follow the last device used (keys, Xbox or PlayStation). DualSense and DualShock 4 work over USB and Bluetooth without extra files.

The game's own frame cap is 30 FPS; raise it in `F10` if your card has room. With frame generation 2x the screen then shows twice that.

## Linux (Proton)

Reference machine: CachyOS (`ntsync`), Ryzen 7 5700X3D, Radeon RX 9070 XT 16 GB (RADV), 64 GB DDR4, Valve `Proton - Experimental` via `umu-launcher`.

From the extracted Linux package, or from a source checkout:

```bash
./linux/setup.sh                                  # first time: Proton prefix and its DLLs
./linux/build.sh                                  # source checkout only
./linux/run.sh /path/to/game_scarlett_master.exe  # later: ./linux/run.sh, or --hd / --2k / --4k
```

See [docs/linux.md](docs/linux.md).

## What Flint-VI adds over upstream `larp`

- **Windows on AMD Radeon RX 9000:** the shadow ray-query shaders keep the form AMD's Windows compiler (`amdxc64`) accepts; upstream's rewrite in larpcity/larp#6234 removes the device with `ParseAddress` on RDNA 4.
- **Safe settings changes at startup:** an upscaler change waits for the game's render phases, so a yes to the recommended settings in the first seconds no longer crashes the game.
- **Windows installer and complete zip:** `Install-Flint-VI.bat`, `Play-Flint-VI.bat`, and the runtimes in `bin\`.
- **`larp-recomp` (`LARP_RECOMP=1` by default, `0` turns it off):** native Rust/AVX2 versions of 52 hot CPU routines of the title (`sync`, `lookup`, `alloc`, `lod`, SIMD `spatial` culling, `core_rt`, `jobs`, `stream_gc`). Each checks its prologue bytes first; a function `larp` already patches is left alone.
- **F9 panel scale under gamescope:** the corner panel uses the larger of the system DPI and the window height over 1080, so it stays legible at `4K -> 1080p` supersampling.
- **`LARP_FSR_VERSION`:** pins the AMD FSR upscaler to an offered version (`4.1`, `3.1.6`...), like upstream's `LARP_FSR_FG_VERSION` does for frame generation.
- **`linux/run.sh` ergonomics:** `--hd`, `--2k`, `--4k` with display-aware `gamescope` supersampling, Proton `SDL3.dll` auto-detection for DualSense, `Proton-CachyOS` lookup, and RDNA 4 defaults.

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
| NVIDIA: device removed after the loading screen | Run once from an Administrator PowerShell in the Flint-VI folder: `.\bin\flint-vi.exe nv-profile --mb 2048` (`--mb 1024` on 8-10 GB cards). |

Upstream's guides cover more cases: [troubleshooting and crash offsets](docs/troubleshooting-and-crashes.md), [setup and save migration](docs/setup-and-quickstart.md), [controls and input](docs/controls-and-input.md), [frame generation](docs/frame-generation.md), [FAQ](docs/faq.md) and every [`LARP_*` variable](docs/environment-variables.md). They were written for upstream's package: read `Larp\` as the Flint-VI folder and `larp.exe` as `flint-vi.exe`.

## Reporting bugs

When the game closes with an error, `Play-Flint-VI.bat` zips the logs itself and names the zip. To make one by hand, from the Flint-VI folder:

```powershell
.\bin\flint-vi.exe zip-logs
```

On Linux, run `./linux/run.sh --zip-logs` from the package root. Check the zip for personal data before sharing it, then open an issue on **[GitHub Issues](https://github.com/VexFlint/Flint-VI/issues)** with your GPU, driver version, CPU and RAM. For security issues, see **[SECURITY.md](SECURITY.md)**.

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
| Agility SDK (D3D12 runtime) | `D3D12\D3D12Core.dll` beside the exe (from the package's `bin\D3D12\`, or the NuGet package [`Microsoft.Direct3D.D3D12` 1.620.2](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.620.2)) |
| FSR | `LARP_FSR_PATH`, else `fsr\` beside the exe |
| DLSS | `LARP_DLSS_PATH`, else `dlss\` beside the exe (from the package's `bin\dlss\`) |
| SDL3 (optional: Switch Pro, 8BitDo, generic pads) | `LARP_SDL_PATH`'s folder, else `SDL3.dll` beside the exe (not in the package) |

`flint-vi.exe` links the Visual C++ runtime dynamically, so a PC without the package's `bin\*.dll` needs the [Visual C++ 2015-2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe).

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

