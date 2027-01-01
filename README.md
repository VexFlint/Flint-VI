# Flint-VI

[![CI](https://github.com/VexFlint/Flint-VI/actions/workflows/ci.yml/badge.svg)](https://github.com/VexFlint/Flint-VI/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

**Flint-VI** runs an Xbox Series title on a PC from files you supply. Download it, open **Flint-Launcher**, choose your game folder and press **Play**. It works on **Windows** (native D3D12) and on **Linux** (Proton). It is developed on Linux with an AMD Radeon RX 9070 XT; Windows and NVIDIA are tested by players. The engine is based on **VODKA v0.8.1** (`skuza-oss/vodka`), which builds on [larpcity/larp](https://github.com/larpcity/larp).

> [!IMPORTANT]
> **No proprietary or copyrighted files are included.** This repository contains only open-source code. It hosts no game files, assets, keys, cracks, Windows/Xbox system DLLs or proprietary GPU vendor binaries (the Windows release zip adds only the publishers' own unmodified AMD FSR, Intel XeSS and SDL3 binaries, with their licences, see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md); other runtimes are downloaded from their publishers on your say-so). You need your own copy of the game. Not affiliated with or endorsed by the game's developer or publisher.

## Download

From the **[Releases page](https://github.com/VexFlint/Flint-VI/releases)**:

> [!WARNING]
> **Betas (v0.7.0-beta.1 and later) are for Windows.** They play the game with the native renderer, tested by us on one card only, the Radeon RX 9070 XT. They are listed as pre-releases, and the launcher of a stable version does not offer them. Linux stays on v0.6.0.

| File | For |
|---|---|
| `Flint-VI-<version>-windows.zip` | Windows 11 24H2 or newer, x64 |
| `Flint-VI-<version>-linux-proton.zip` | Linux with Proton |
| `SHA256SUMS.txt` | Checking the zip before you extract it |

## Windows: quick start

1. **Install the [Visual C++ 2015-2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe)** from Microsoft, if the PC does not have it yet.
2. **Extract the WHOLE zip** to a folder (for example `C:\Games\Flint-VI`). Do not run anything from inside the zip.
3. **Double-click `Flint-Launcher.exe`** (no Administrator needed). If SmartScreen says "Windows protected your PC", click **More info**, then **Run anyway**. Choose your game folder (the one with `game_scarlett_master.exe`) when it asks.
4. **Get Microsoft's Direct3D files once:** open **System → Runtimes** and click **Install recommended**. They come from Microsoft, and Flint cannot put them in the zip.
5. **Press Play.** The first start prepares the shaders: the game can open and close by itself before it starts for real. Let it finish.

> [!IMPORTANT]
> **Coming from v0.5.3 or older?** Download the zip once and extract it over the same folder; from then on the launcher updates itself. If you used the old `.bat` files, open `Flint-Launcher.exe` in that same folder: it uses the `data\` and `cache\` folders beside it, so your saves are there. The old `.bat` files and desktop shortcuts are not removed for you; delete them when you like.

## Linux (Proton): quick start

Reference machine: CachyOS (`ntsync`), Ryzen 7 5700X3D, Radeon RX 9070 XT 16 GB (RADV), 64 GB DDR4, `GE-Proton11-17`.

1. Install a Proton, `umu-launcher` (the `umu-run` command) and WebKitGTK 4.1 (`webkit2gtk-4.1` on Arch, `libwebkit2gtk-4.1-0` on Ubuntu).
   - **AMD:** **GE-Proton 11-16 or newer**. It is picked first, because it can run FSR 4; Proton - Experimental runs FSR 3.1 only.
   - **NVIDIA:** **Proton - Experimental**, from Steam.
2. Extract the whole zip and run `./flint-launcher`.
3. Choose your game folder and press **Play**. **Prepare shaders** first is optional: it compiles them before the game opens instead of while you play.

The terminal scripts do the same without the launcher:

```bash
./linux/setup.sh             # first time: Proton prefix, DLLs (FSR/DLSS), game folder, desktop shortcuts
./linux/run.sh               # normal mode (or --hd / --2k / --4k)
./linux/run.sh --light       # light mode (alias: --leve)
./linux/run.sh --4gb         # 4 GB card mode (720p)
./linux/run.sh --prepare-shaders -- --pipelines   # compile the shaders without starting the game
./linux/update.sh            # update in place (--check to check only)
```

`./linux/run.sh --help` lists every option; [linux/config.example.env](linux/config.example.env) describes the settings file, `~/.config/flint/linux.env`. The updater does not create shortcuts: run `./linux/setup.sh` again if you want the Light one.

## The launcher

| Page | What it is for |
|---|---|
| **Play** | Start and stop the game, and prepare its shaders beforehand |
| **Settings** | Graphics, upscaling, frame generation, controls and folders |
| **Saves** | Back up saves and import them from an older install |
| **Mods** | The mods in your mods folder |
| **System** | PC checks, optional downloads (**Runtimes**), and **Logs** |

- **Updates:** the launcher tells you when a new version is out and checks the download by SHA-256. **Other versions**, in the version menu, goes back to an older one (v0.5.0 or newer). Saves, settings and the shader cache stay.
- **Downloads** are in **System → Runtimes**: Microsoft's DirectX 12 Agility SDK, which Windows needs to play, and the optional NVIDIA DLSS and Streamline and AMD Ray Regeneration. They come from their publishers and are checked by SHA-256.

### Settings for smaller cards

Flint-Launcher reads the card's VRAM and the PC's RAM. A new install with a smaller card starts on the matching row; any other time, press **Recommended settings** at the top of **Settings → Graphics** (with **Undo** beside it). Nothing changes on a card with 11 GB or more and over 20 GB of RAM.

| PC | What it sets | Linux scripts |
|---|---|---|
| **8–10 GB card** | Series S, up to 1920x1080, textures **Half**, upscaling on **Performance**, frame generation 2x, 30 fps, shorter draw distance, fewer people and cars | `--light` |
| **6 GB card** | The same, with textures **Quarter** and no frame generation | `--light` |
| **4 GB card** (experimental) | The same as 6 GB, at 1280x720 | `--4gb` |
| **11 GB or more, but 20 GB of RAM or less** | Series S, fewer people and cars | |

**Series S** is the game's own low profile (shadows, ray tracing, water, volumetrics, trees). The script modes set only console, resolution, textures and the 30 fps cap. These settings aim at VRAM use and steady frame pacing; the CPU is often the limit, at about 20 to 30 fps.

## In game

| Key / Menu | Action |
|---|---|
| `F10` | Settings: upscaler, frame generation, Series S / X console, graphics, language, controls |
| `F9` | Performance overlay |
| `F7` | First-person camera |
| `F8` | Vehicle camera auto-center |
| `Alt+Enter` | Fullscreen |
| Pause menu → **Exit Game** | Closes the game |

Keyboard, mouse and pad work together. Button prompts follow the last device used (keys, Xbox or PlayStation). DualSense and DualShock 4 work over USB and Bluetooth without extra files.

The frame-rate cap starts at **120** (30 in Light mode). A lower cap in `F10` often feels steadier. Frame generation multiplies it: a cap of 30 with 2x shows as 60.

### HDR

Turn HDR on in your system's display settings first, then in **Settings → Display → Brightness and HDR**, and start the game again. **Peak brightness**, **Picture brightness** and **Black level** are the values of the game's own HDR page: if you move them there, the game keeps its value and ours is dropped.

- **Linux (not tested yet):** it needs an HDR desktop, a recent GE-Proton (on NVIDIA too: set `PROTONPATH`) and `PROTON_ENABLE_WAYLAND=1`. Do not set `DXVK_HDR` or `PROTON_ENABLE_HDR`.
- **A grey, washed-out picture** means the display refused HDR10; `F10` says so. Turn HDR off and restart.
- What is still missing is in [docs/TODO.md](docs/TODO.md), section 8.

## Troubleshooting

| Symptom | What to do |
|---|---|
| The launcher cannot find `flint-vi.exe` | The zip was not fully extracted. Extract the whole zip and open the launcher from the extracted folder. |
| `MSVCP140.dll` / `VCRUNTIME140.dll` missing | Install the [Visual C++ 2015-2022 x64 Redistributable](https://aka.ms/vs/17/release/vc_redist.x64.exe). It is not in the zip. |
| Input does nothing at startup | Shaders are still compiling: wait for the bar at the top. For a DualSense, close Steam and DS4Windows. |
| Textures or models arrive late | Keep the game on an internal SSD; USB drives stream too slowly. |
| NVIDIA: device removed after the loading screen | Run once from an Administrator PowerShell in the Flint-VI folder: `.\bin\flint-vi.exe nv-profile` (sets the NVIDIA driver shader heap). |
| Linux: `umu-run` is missing | Install `umu-launcher` from your distribution, then run `./linux/setup.sh --check`. |
| Linux: the scripts and the launcher show different saves | An install from before the `flint` folders keeps using `~/.local/share/larp`. Import those saves in the launcher (**Saves**), or keep using the scripts. |

## Reporting bugs

Get the log from the launcher (**System → Logs → Open Logs Folder**). The Linux scripts write `play.log` in `~/.local/share/flint` (or `larp`, for an older install). Check the log for personal data before sharing it, then open an issue on **[GitHub Issues](https://github.com/VexFlint/Flint-VI/issues)** with your GPU, driver version, CPU and RAM. For security issues, see **[SECURITY.md](SECURITY.md)**.

## What Flint-VI adds to VODKA

- **Flint-Launcher** for Windows and Linux: updates and rollback from inside it, recommended settings by VRAM and RAM, and no automatic downloads.
- **Ray Regeneration (AMD), experimental:** AMD's denoiser for ray-traced reflections, on Radeon RX 9000 cards. Off by default, in **Settings → Graphics → Experimental** and `F10`.
- **Linux scripts:** `--hd`, `--2k` and `--4k` (with `gamescope` when the screen is smaller), `--light` and `--4gb`, shader preparation, Proton selection by card, and Proton's `SDL3.dll` for controllers.
- **Light mode (Linux scripts)** starts Series S at 1080p with `F10` defaults you can still change, and never overwrites the settings of your normal mode.
- **"Exit Game" in the pause menu.**

Everything else comes from VODKA and `larp`. The engine's internals (architecture, shader cache, testing) are under [docs/development/](docs/development/architecture.md); what is planned and what is still untested is in [docs/TODO.md](docs/TODO.md).

## What is in the Windows zip

| Path | What it is |
|---|---|
| `Flint-Launcher.exe` | Start here |
| `bin\flint-vi.exe` | Flint-VI's core, which the launcher needs beside it |
| `bin\native\` | The native renderer, which plays the game on Windows, with its own credits and licences |
| `bin\shader-replace\` | Compiled replacement shaders |
| `bin\fsr\` | AMD FidelityFX SDK 2.4.0 / FSR 4 (unmodified, signed) |
| `bin\xess\` | Intel XeSS SDK 3.0.2 (unmodified, signed) |
| `bin\SDL3.dll` | SDL3 3.4.20 (zlib licence, unmodified) |
| `scripts\get-runtimes.ps1` | The optional downloads from a terminal, including DLSS INT8, MFG Unlocker, Frame Warp and Neural Rendering |
| `licenses\`, `THIRD-PARTY-NOTICES.md` | Licence texts and notices for everything above |

**Not in the zip:** `bin\D3D12\` (needed to play), `bin\dlss\`, `bin\streamline\` and the AMD Ray Regeneration DLL (optional), all downloads in **System → Runtimes**, and the Visual C++ runtime. A new install keeps saves and settings in your Windows user folder; one that began with the old `.bat` files keeps `data\`, `cache\` and `logs\` beside the launcher. The release workflow fetches each shipped runtime from its publisher and checks it by SHA-256 and Authenticode; the repository holds none of them. See [the licence review](docs/development/runtime-licence-review.md), which is a maintainer's reading and not legal advice.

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
| Agility SDK (D3D12 runtime) | `D3D12\D3D12Core.dll` beside the exe (optional download in the launcher, or the NuGet package [`Microsoft.Direct3D.D3D12` 1.620.2](https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.620.2)) |
| FSR | `LARP_FSR_PATH`, else `fsr\` beside the exe |
| DLSS | `LARP_DLSS_PATH`, else `dlss\` beside the exe (optional download in the launcher) |
| Streamline (DLSS frame generation, Reflex) | `streamline\` beside the exe (optional download in the launcher) |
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
- **VODKA (`skuza-oss/vodka`, v0.8.1, `GPL-3.0-or-later`)** — the engine base since Flint-VI v0.5: `F10` overlay, parallel pipeline builds, VRAM compaction and the launcher Flint-Launcher grew from.
- **[Vodka Continued](https://codefloe.com/ClemEsBot1/vodka-continued) (1.1.3, `GPL-3.0-or-later`)** — the continuation of VODKA by ClemEsBot1 and contributors, merged in Flint-VI v0.6.0: memory use, fewer freezes, crash fixes, launcher pages and settings.
- **LARP ([larpcity/larp](https://github.com/larpcity/larp), `GPL-3.0-or-later`)** — the HLE, GPU and shader translation design under VODKA and earlier Flint-VI versions.
- **vodka-rdna (`VGLALALA/vodka-rdna`, `GPL-3.0-or-later`)** — reference for AMD RDNA and RADV tuning.
- **VI-Ultrawide (`outcome`)** — ultrawide and custom resolutions, see `crates/larp-ultrawide/CREDITS.txt`.
- **CNF (`larp` commit `1c2a608`, `GPL-3.0-or-later`)** — original `larp` base preserved untouched on the [`stock-original`](https://github.com/larpcity/larp/tree/stock-original) branch.
- **VIctory** by Marvisak and contributors (`GPL-3.0-or-later`); the upstream repository currently answers with a DMCA takedown notice (HTTP 451).
- **[Darner](https://github.com/tyr0nsur/Darner)** and contributors (`GPL-3.0-or-later`) for DualSense HID, button prompts, `nv-profile`, HDR10, exposure, AMD `amdxc64` fixes, phone audio, direct mouse camera, and Z-ROX controller hold.
- **XCL** by ivall and contributors (`GPL-2.0-only`) as behavioral reference; the upstream repository currently answers with a DMCA takedown notice (HTTP 451).

### Community Contributors & Maintainers
Huge thanks to everyone whose PRs, debugging, DRED/RGD captures, and hardware testing made `larp` possible:
- **Core Reviewers, GPU, Shaders, Memory & Stability:** `@vanya890`, `@ZerefDragnee1l`, `@Kal0s-design`, `@weidana678-star`, `@snakeed`, `@erdtreefaithful`, `@yyc160`, `@kadiratesdev`, `@ambrosia-works`, `@Lakanya`, `@smacket-dev`, `@prikhi`, `@SteamEngineAmur`, `@ExzoTikStyle`, `@unluckiestly`, `@mikakod`, `@az1111mb`, `@HolyRoses`, `@DriifterSelf`, `@Logan1h`, `@iws322112`, `@rtho782`, `@kirksw`, `@talfour`, `@Sans0001010`, `@owsware`, `@Bud-Open`, **Mitto** (`drawn-pipelines.txt` hot-PSO residency design).
- **AMD RDNA Debugging, Live-Quads Breakthrough & Community Forks:** `@Dyll-Dot`, `@Skilletz-ttv`, `@Spo7ty`, `@iceboerg00` (`larp-amd`), `@Bov3rs` (`larp-amd`), `@Zelbrad` (`VIda-LARP`), `@StormicK` (`larp-amd-linux`), `@MrStuffnStuff` (`larp-amd-linux`, repository unavailable (HTTP 404)).
- **Linux / SteamOS / Proton:** `@cadae`, `@r32601366`.
- **Controls, Input, Ultrawide, UI & Localisation:** `@greedtv92`, `@IndianStalker`, `@Kassadd`, `@860776819`, `@Logard0`, `@Lynat1k`, `@Wraithstalker90`, `@H-Bole`, `@Magn-coder`, `@SheppardX`, `@Omnicrash`, `@compl3xity1337`.
- **Fluxer Community Moderators:** **Xinsys** (`Xinsys#6772`) and **NotPecunia** (`9soqko#7988`).

Licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE).

