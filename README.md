# Flint-VI

[![CI](https://github.com/VexFlint/Flint-VI/actions/workflows/ci.yml/badge.svg)](https://github.com/VexFlint/Flint-VI/actions/workflows/ci.yml)
[![License: GPL-3.0-or-later](https://img.shields.io/badge/license-GPL--3.0--or--later-blue.svg)](LICENSE)

**Flint-VI** is a Linux/Proton & AMD RADV-focused fork of [larpcity/larp](https://github.com/larpcity/larp) (`v1.3.1-linux-rc.3` base, derived from [VIctory](https://github.com/Marvisak/VIctory)), an open-source compatibility layer (`GPL-3.0-or-later`) that runs an Xbox Series title from files supplied by the user.

> [!IMPORTANT]
> **No proprietary or copyrighted files are included.** This repository contains **only open-source code**. It hosts **no** game files, assets, keys, cracks, Windows/Xbox system DLLs, or proprietary GPU vendor binaries (`amd_fidelityfx_*.dll`, `nvngx_dlss*.dll`, `d3dcompiler_47.dll`, `SDL3.dll`). You must supply your own lawfully obtained copy and runtime libraries. This project is not affiliated with or endorsed by Rockstar Games, Take-Two Interactive, Microsoft, AMD, or NVIDIA.

### What Flint-VI adds over upstream `larpcity/larp` (`v1.3.1-linux-rc.3`)
- **Dedicated `flint-vi.exe` binary & clean GPL-3.0 GitHub Releases:** builds `flint-vi.exe` + compiled DXIL replacement shaders only (zero proprietary DLLs, zero game files, zero licensing bypasses).
- **Surgical Rust + AVX2 CPU Recompilation (`crates/larp-recomp`, `LARP_RECOMP=1` default):** replaces 52 hot pure-CPU title routines (`sync`, `lookup`, `alloc`, `lod`, SIMD `spatial` culling, `core_rt`, `jobs`, `stream_gc`) with native Rust/AVX2 implementations, plus AVX2 `BCPack` texture unpacking, shader bitcode optimization passes, and improved VRAM residency & NVIDIA/AMD RT stability.
- **`F9` Metrics HUD Scaling Fix (`overlay.rs`):** scales the `F9` medium performance panel by `(dpi / 96).max(client_height / 1080) * stretch * panel_scale`, keeping it legible under Linux/Wine + `gamescope` supersampling (where Wine reports `96 DPI` at `3840x2160`) without double-scaling on Windows 4K 200% DPI displays.
- **Linux / CachyOS / Proton ergonomics (`linux/run.sh`):** `--hd` (`1080p`), `--2k` (`1440p`), and `--4k` (`2160p`) flags with automatic display-aware `gamescope` supersampling, benign `gamescope`/`umu-run` log noise filtering, Proton `SDL3.dll` auto-discovery, `LARP_DSTORAGE_STAGING_MB=512`, and symmetric `quality` upscaling + `0.2` sharpening defaults for AMD FSR & NVIDIA DLSS.

### Reference Test Hardware (Verified)
All Linux/Proton fixes and PortWatch Lab tests in this repository were developed and verified on the maintainer's primary machine:
- **OS:** CachyOS Linux (Arch-based, `ntsync` enabled)
- **CPU:** AMD Ryzen 7 5700X3D
- **GPU:** AMD Radeon RX 9070 XT (16 GB VRAM, `RADV` Vulkan driver, `LARP_WINE_NO_SPARSE=0`)
- **RAM:** 64 GB DDR4
- **Display:** `1920x1080` @ 144 Hz
- **Proton:** Valve `Proton - Experimental` (via `umu-launcher`)
- **Verified Modes:**
  - **4K 2:1 Supersampling (`./linux/run.sh --4k`):** `gamescope -w 3840 -h 2160 -W 1920 -H 1080 -f`, FSR 4.1.2 Quality (`1440p -> 4K -> 1080p`), `LARP_SHARPENING=0.2`, Frame Generation `off`, Series X Ray Tracing `On` (~43–46 FPS open world / Grassrivers at 97–100% GPU load, 1% low 33 FPS, ~1.1 ms CPU prepare across 3.3k–6.3k draws/frame, 0 dropped pipelines, 0 crashes)
  - **PortWatch Lab Rule (`1440p -> 4K`):** `gamescope -w 3840 -h 2160 -W 2560 -H 1440 -f`, FSR 4.1.2 Quality, Frame Generation `off`, Series X Ray Tracing `On`

---

*Upstream `larp` documentation below:*

> **Questions, Saves & Setup Help (upstream):** **[GitHub Discussions (Q&A)](https://github.com/gamingwithhomie/larp/discussions)** or **[Fluxer](https://fluxer.gg/AIsq2bg7)**.

---

## Documentation Hub

| Guide | What It Covers |
|---|---|
| **[Releases — Which One Do I Download?](docs/releases.md)** | Stable vs AMD channels, FULL vs UPDATE zips, updating without recompiling shaders, verifying SHA-256 |
| **[Setup, Quick Start & Save Migration](docs/setup-and-quickstart.md)** | Required `Larp\` folder structure, `nv-profile`, VRAM presets (`series-s` vs `series-x`), laptop iGPU fix, save transfers, AmericasLauncher |
| **[Troubleshooting, Exit Codes & Crash Offsets](docs/troubleshooting-and-crashes.md)** | Instant fixes for `-2005270523`, `-1073741819` (AMD), `-1073740791` (`WaterTarget`), `-2147483645` (`+0x3e42541`, `+0x247af2d`, etc.) |
| **[Controls, Mouse & Keyboard, DualSense & Mods](docs/controls-and-input.md)** | Raw Input mouse capture, default PC GTA keys, custom [`controls.example.ini`](docs/controls.example.ini), native DualSense USB/BT, `mods\` loader |
| **[Community FAQ (Q&A)](docs/faq.md)** | Why RAM/FPS is better (UMA), Ray Tracing & resolution defaults, 5–10 min 8 GB crash fix, Profile Inspector `victory.exe` mistake, building from source |
| **[CLI & Environment Variables Reference](docs/environment-variables.md)** | Every `larp.exe` command and `LARP_*` environment switch |

---

## Original Stock Source vs. Enhanced Fork

| Version | Branch / Release | Source ZIP |
|---|---|---|
| **Flint-VI (`main`)** | [`main`](https://github.com/VexFlint/Flint-VI/tree/main) / [**Latest Release**](https://github.com/VexFlint/Flint-VI/releases/latest) | [Download Source (.zip)](https://github.com/VexFlint/Flint-VI/archive/refs/heads/main.zip) |
| **Upstream `larp`** | [`gamingwithhomie/larp`](https://github.com/gamingwithhomie/larp) | — |

---

## Quick Start

> **Clean Releases:** Download `Flint-VI-<tag>-linux-proton.zip` (Linux) or `Flint-VI-<tag>-windows.zip` (Windows) from [**Releases**](https://github.com/VexFlint/Flint-VI/releases/latest) — these contain only open-source binaries (`bin\flint-vi.exe`, `bin\shader-replace\`), scripts, and docs (zero proprietary/game DLLs; supply your own game files and optional FSR/DLSS DLLs).

1. **Linux / Proton:** run `./linux/setup.sh` once, place optional AMD FSR DLLs in `~/.local/share/larp/fsr/`, and launch with `./linux/run.sh`.
2. **Windows:** point `LARP_GAME_EXE` / `larp.toml` at your local `game_scarlett_master.exe` and run `bin\flint-vi.exe run "<path>\game_scarlett_master.exe" --execute`.
3. **NVIDIA GPUs — Set Shader Heap once** (open **Windows PowerShell as Administrator** and paste one line):
   ```powershell
   & "C:\path\to\Flint-VI\bin\flint-vi.exe" nv-profile --mb 2048
   ```
   *(Use `--mb 1024` for 8 GB VRAM cards; no NVIDIA Profile Inspector needed!)*
4. **Laptops / CPUs with Integrated Graphics:** Go to **Windows Settings > System > Display > Graphics**, add `bin\flint-vi.exe`, and set it to **High Performance** (your dedicated GPU).
5. **Wait for shader compilation** at the top of the window to reach 100% — keyboard, mouse, and controller input are intentionally held until compilation finishes.

---

## Fast Self-Diagnosis (Most Common Issues)

*(Full details and register/offset tables in **[docs/troubleshooting-and-crashes.md](docs/troubleshooting-and-crashes.md)**.)*

| Symptom / Error | Cause & Fix |
|---|---|
| **`exit -2005270523`** (`0x887A0005` after loading screen) | **GPU Device Removed.** On NVIDIA, run `bin\flint-vi.exe nv-profile --mb 2048` (or `1024`) from **Admin PowerShell**. On 8–12 GB cards, set `stream_budget = 2500` in `options.ini`. |
| **`exit -1073741819`** (`0xC0000005` on **AMD RX 9060 XT / 9070 / 9070 XT**) | **AMD `amdxc64` shader compiler crash.** Update `bin\flint-vi.exe` AND **delete the `cache` folder** before launching so broken cached DXIL is rebuilt. |
| **`exit -1073740791`** (`WaterTarget: no host copy`) | **Wrong GPU or out of VRAM.** Force `flint-vi.exe` to **High Performance** in Windows Graphics Settings, or set `stream_budget = 2000` in `options.ini`. |
| **`exit -2147483645`** (`+0x3e42541` in `crashes.log` after title screen) | **Missing texture DB file.** Verify `<game_dir>\data\ttdb\graphics\ttdb_graphics.ttpf` (`34,411,776` bytes) exists — incomplete game dumps sometimes omit the `graphics\` subfolder. |
| **`exit -2147483645`** (`+0x247af2d` at `System Init`, Frame 0) | **Custom output resolution assert.** Fixed for `2560x1440`, `1920x1080`, `1664x936`, `1280x720` via legacy UI layout + 2 MiB-aligned UI pool sizing. |
| **`Error: no replacement shaders: none of these folders exists`** | Place `flint-vi.exe` inside **`bin\`** next to `shader-replace\` (or set `LARP_SHADER_REPLACE`). |
| **Keyboard / Mouse / Controller doesn't respond at startup** | Wait for the pipeline compilation bar at the top of the screen to finish! For DualSense/controllers, also **close Steam and DS4Windows** if they hijack the controller. |
| **Where is `controls.ini`? / How to transfer Darner saves?** | `controls.ini` is optional — copy [`docs/controls.example.ini`](docs/controls.example.ini) to `controls.ini` to customize keys. For saves, copy **both** `saves\` and `storage\` into `data\7952987A\` ([guide](docs/setup-and-quickstart.md#4-migrating-game-saves-darner--victory--foxhound--larp)). |
| **Missing voice audio on phone calls** | Fixed via `DECODE_CONVERT_OPUS` + `CONVERT_PCM` sample-rate conversion (`xapu.dll`) and XMA2 overlap carry/resume (`acphal.dll`). |

---

## Reporting Bugs (`flint-vi zip-logs`)

If you hit an issue not covered above, generate a sanitized log archive (your **Windows username is automatically stripped**):

```powershell
& "C:\path\to\Flint-VI\bin\flint-vi.exe" zip-logs
```

Attach the generated `logs\larp-logs-*.zip` along with your GPU, driver version, CPU, RAM, and config in **[GitHub Issues](https://github.com/VexFlint/Flint-VI/issues)**.

---

## What's Added in This Fork (Up to v1.1.8)

### Recent Release Highlights
- **v1.1.8 (Current Stable — Windows NVIDIA + Linux/Proton, Cache: NONE):**
  - **Progressive host RAM leak fixed (#795, #826):** zeroes uninitialized padding in placed views, bounds `draw::State::persistent` buffer retention, and caps ownerless view-table entries (`LARP_OWNERLESS_VIEWS`).
  - **5-second periodic stutters & GPU hitches fixed (#464, #497):** removes the blocking 5 s full-GPU `settle()` drain before upload sweep, adds targeted RT UAV barriers, stack-allocates `SetDescriptorHeaps`, and bounds descriptor reader spinning.
  - **Audio stutter & crackle fixes (#515, #860):** decouples time-critical mixer reads from XMA voice decoding and adds `LARP_AUDIO_LOCK` to keep the APU heap locked in memory.
  - **Hybrid-GPU laptop auto-selection (#852):** prefers `DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE` hardware adapters supporting Enhanced Barriers instead of failing on Intel/AMD iGPUs.
  - **DualSense R2 stuck-trigger fix (#875):** releases zero-strength mode `0x26` with `effect_off()` (`0x05`) and clears triggers + rumble cleanly on exit.
  - **Display, Frame Gen & QoL (#804, #803, #870, #508, #824, #829, #753, #761, #736, #738, #821, #814, #869, #796, #741):** 240Hz+ DSC borderless "No Signal" fix, GPU-bound DLSS-FG pacer fixes, named NGX error codes, native `5120×1440` (32:9), reversible F10 graphics performance preset, F10 keyboard driving toggle, raw null UAV views, low-4 GiB startup cushion, `LARP_PIPELINE_BLOBS=0`, non-UTF-8 `zip-logs`, and `settings.ini` BOM fix.
- **v1.1.8-amd (AMD Radeon [Test]):** includes all `v1.1.8` Stable fixes **plus** `LARP_NO_LIVE_QUADS` (the confirmed `#353`/`#430` live-quads kill-form fix for AMD `0x887A0006 DEVICE_HUNG` at world entry), `LARP_EVEN_PACING=1`, AMD typed integer stride-table fix, and >4 GiB element buffer view guard.
- **v1.1.8-linux (Linux / Proton):** includes `#738` (`LARP_PIPELINE_BLOBS=0` for `#732` RADV/RDNA2), `#755` (SteamOS/UMA/APU & AMD Wine/RADV optimizations, adaptive Wine write-guard, event-driven FG pacer), Steam `libraryfolders.vdf` Proton auto-detection (`#720`), opt-in `LARP_RADV_TRANSFER_QUEUE=1` (`#498`/`#517`), and RAM-aware 16 GB compile worker protection (`#456`).
- **v1.1.7:** driver/adapter/PIX-scoped Windows PSO blobs (`#376`), NVIDIA 616.x 40–139 GB `ptxas` OOM leak fix (`#249`/`#452`), RAM-aware 9/12 pipeline workers (~8% faster cold compile) + blob-writer exit flush, configurable `LARP_PIPELINE_CACHE_DIR` / `pipeline_cache_dir` (`#512`), MFG Unlocker auto-Streamline backend (`#492`/`#438`/`#473`), per-minute `memory:` diagnostics (`#468`), Agility SDK loader (`#139`), crash stack-dump/watchdog switches (`#140`), full mouse button mapping, and optional Defender cache exclusion `.bat`.
- **v1.1.3 – v1.1.6:** `#335` BRDF/LUT drop fix, `#240` d16 integer view fix, `#227` dual-heap (1M + 2M) replacement shaders across all channels, `#153` vehicle auto-center & handbrake, `#296` live ultrawide HUD placement/scale, `#247` AMD loop register reduction, `#320`/`#301`/`#306` cross-page shader/readback/hot-path perf, `#309` `LARP_SKIP_INTRO`/`LARP_SKIP_BINK`, `#211` frame-82 audio lock fix, BC7 texture decode fix, native `3440×1440`, tabbed `F10` menu + live Controls editor, black ground tiles & save safety fixes.
- **v1.0.6 – v1.1.2:** FULL ready-to-run zips, FG UI/HUD exclusion, MVFG any-GPU frame gen, Streamline FG, DittoSR, direct 1:1 mouse camera & world-map mouse, first-person view (`F7`), wave64 stall-guard retry, Wine/Proton fixes, phone-call Opus/XMA2 audio fix, custom resolutions (`1440p`/`1080p`/`936p`/`720p`), water mosaic fix, aspect-ratio pillarbox, and 9-language UI localisation.

### Core Built-in Features
- **9-Language UI Localisation (`--lang` / `LARP_LANGUAGE` / `F10` Language Menu):** English, Deutsch, Français, Español, Polski, Português (Brasil), Türkçe, 简体中文, and 繁體中文.
- **Full Mouse & Keyboard + Live `F10 → Controls` Editor (`LARP_CONTROLS=auto|mnk|pad`):** Raw Input mouse look, direct 1:1 camera, world-map mouse, full mouse-button bindings, keyboard driving toggle, and custom `controls.ini`.
- **Native DualSense / DualSense Edge / DualShock 4 HID** (USB & Bluetooth) with rumble, lightbar (`LARP_DS_LIGHTBAR`), adaptive triggers (`LARP_DS_TRIGGERS=1`), and PlayStation / PC keycap prompts (`LARP_PROMPTS=auto|playstation|keys|xbox`).
- **Upscalers & Frame Gen:** DLSS, FSR, DittoSR, MVFG, NVIDIA Streamline FG (`LARP_FG_BACKEND=streamline`), Reflex, HDR10 (`LARP_HDR=1`), live Exposure slider, and `LARP_MFG_UNLOCKER=1`.
- **Built-in Tools:** `larp nv-profile` (auto NVIDIA shader heap without Profile Inspector), `larp zip-logs` (sanitized log packager), startup hardware/driver advisor, `mods\` DLL/ASI loader, and `LARP_TRAINER=1`.

---

## Building from Source

Requirements: Windows 10/11 x64, Rust (`stable`), Visual Studio 2022 C++ Build Tools, and Windows 10/11 SDK (`dxc.exe`).

```powershell
$env:RUSTUP_TOOLCHAIN = 'stable'
cargo test --workspace
cargo build --release -p larp
# Then copy target\release\larp.exe into your Larp\bin\ folder!
```

See **[CONTRIBUTING.md](CONTRIBUTING.md)** for PR rules, CI checks, and how to join our triage/reviewer team.

---

## Credits, Contributors & License

### Upstream Foundations
- **CNF (`larp` commit `1c2a608`, `GPL-3.0-or-later`)** — original `larp` base preserved untouched on the [`stock-original`](https://github.com/gamingwithhomie/larp/tree/stock-original) branch.
- **[VIctory](https://github.com/Marvisak/VIctory)** by Marvisak and contributors (`GPL-3.0-or-later`).
- **[Darner](https://github.com/tyr0nsur/Darner)** and contributors (`GPL-3.0-or-later`) for DualSense HID, button prompts, `nv-profile`, HDR10, exposure, AMD `amdxc64` fixes, phone audio, direct mouse camera, and Z-ROX controller hold.
- **[XCL](https://github.com/ivall/xcl)** by ivall and contributors (`GPL-2.0-only`) as behavioral reference.

### Community Contributors & Maintainers
Huge thanks to everyone whose PRs, debugging, DRED/RGD captures, and hardware testing made this fork possible:
- **Core Reviewers, GPU, Shaders, Memory & Stability:** `@vanya890`, `@ZerefDragnee1l`, `@Kal0s-design`, `@erdtreefaithful`, `@yyc160`, `@kadiratesdev`, `@ambrosia-works`, `@Lakanya`, `@smacket-dev`, `@prikhi`, `@SteamEngineAmur`, `@ExzoTikStyle`, `@unluckiestly`, `@mikakod`, `@az1111mb`, `@HolyRoses`, `@DriifterSelf`, `@Logan1h`, `@iws322112`, `@rtho782`, `@kirksw`, `@talfour`, `@Sans0001010`, `@owsware`, `@Bud-Open`.
- **AMD RDNA Debugging, Live-Quads Breakthrough & Forks:** `@Dyll-Dot`, `@Skilletz-ttv`, `@Spo7ty`, `@iceboerg00` (`larp-amd`), `@Bov3rs` (`larp-amd`), `@Zelbrad` (`VIda-LARP`), `@StormicK` (`larp-amd-linux`).
- **Linux / SteamOS / Proton:** `@cadae`, `@r32601366`.
- **Controls, Input, Ultrawide, UI & Localisation:** `@greedtv92`, `@IndianStalker`, `@Kassadd`, `@860776819`, `@Logard0`, `@Lynat1k`, `@Wraithstalker90`, `@H-Bole`, `@Magn-coder`, `@SheppardX`, `@Omnicrash`, `@compl3xity1337`.
- **Fluxer Community Moderators:** **Xinsys** (`Xinsys#6772`) and **NotPecunia** (`9soqko#7988`).

Licensed under **GPL-3.0-or-later**. See [LICENSE](LICENSE).

