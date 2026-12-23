# Flint-VI: what to fix next

Working list after the v0.5.0 release (tag `v0.5.0`, commit `79c9d9f7`).

- **v0.5.1:** small fix release: frame generation starts on Inherit (item 1) and this list.
- **v0.5.2:** AMD Ray Regeneration (FSR Redstone, item 2).

Tick an item only after it is tested; say how it was tested next to it.

## v0.5.1 (fix release)

### 1. Frame generation must start on "Inherit"

Status: **done, on `main` (PR #36); ships in v0.5.1.** Launcher Rust tests pass for it; not yet checked in the
launcher UI.

Details in item 2b below, kept for the record.

## v0.5.2

### 2. AMD Ray Regeneration (FSR Redstone denoiser)

Status: **v0.5.2 ships reflections only (step 3A) behind the "Ray Regeneration (AMD)" option.** GI and distant
shadows (step 4) are for a later version. Image quality of the A/B was not judged; turning the option off live was not tested.

What is already known:

- The AMD FidelityFX SDK 2.4.0 loader, upscaler and frame generation are already pinned by SHA-256
  (`scripts/get-runtimes.ps1`, `linux/setup.sh`). Nothing to swap there.
- Smoke test on branch `feat/v0.5.1-redstone-smoke` (`1f44e159`,
  `crates/larp-gpu/examples/redstone_smoke.rs`): under Proton (GE-Proton11-17) on an RX 9070 XT the denoiser
  DLL loads ("FSR Ray Regeneration 1.2.1") and `ffxCreateContext` / `ffxDestroyContext` return 0.
  This does **not** prove the FP8/WMMA path: context creation compiles no shader.
- The denoiser takes **separate, still-noisy signals** (direct/indirect diffuse and specular, AO, dominant
  light, specular occlusion) plus depth, motion vectors, normals + roughness, albedo, jitter and un-jittered
  matrices (`denoisers/include/ffx_denoiser.h`). The title has its own denoiser, so there is no call of ours
  to intercept, unlike DLSS Ray Reconstruction (`crates/larp-gpu/src/rr.rs`), which takes the final noisy colour.
- RDNA 4 only. NVIDIA cards stay on DLSS Ray Reconstruction.

Steps, in order (each one has its check):

- [x] Bring the smoke harness onto the v0.5.2 work branch (merge `feat/v0.5.1-redstone-smoke`; it was cut from `10cae598`,
      before rc4). Tested on `feat/v0.5.2-redstone` (2026-12-20): clean merge, `cargo xwin check --workspace --target x86_64-pc-windows-msvc`
      clean (54.90s), `cargo xwin build --example redstone_smoke -p larp-gpu --release --target x86_64-pc-windows-msvc`
      compiled (1m 35s). Execution under Proton not run in Step 0 (already verified on `1f44e159`).
- [x] Step 1b: one minimal **dispatch** in the same harness. Tested on `feat/v0.5.2-redstone` (2026-12-20,
      `GE-Proton11-17`, `RX 9070 XT` / `RADV GFX1201`, `vkd3d-proton v3.2-GE-Proton`): synthetic `1280x720`
      indirect-specular `ffxDispatch` returned `0`, GPU fence completed (`exit 0`), `vkd3d-proton` parsed
      140 DXBC shaders (`Pipeline cache marked dirty. Flush is scheduled.`) with 0 shader compile errors
      (known warning `vkd3d_supports_minimum_coopmat_caps: 8-bit Accumulator type not exposed, but assuming
      it works anyway` appeared). Output pixel values were not read back; in-game signals not tested.
- [x] Map the title's RT signals: GPU capture of one frame (RenderDoc or the layer's own dump) with a fixed save.
      Answer: which buffer is each signal, format, resolution, and whether they exist separately before the
      title sums them. No feature code before this is answered. Tested on `feat/v0.5.2-redstone` (`305a9c6b`,
      2026-12-20, `RX 9070 XT` / `GE-Proton11-17`, `LARP_FSR_RR=1` read-only `map-only` log on a fixed interior save
      with wet wood floor and glass door, RT on, `2560x1440` -> `3840x2160`, `maponly-play.log` frames `2235-2237`):
      all three signals exist separately before the deferred sum — opaque reflections in `63381c3250b287fa` /
      `ff6fdf23ce0b9048` (`T1[8]` noisy radiance `R11G11B10_FLOAT` `26`, `T1[2]` hit dist `R16G16_FLOAT` `34`,
      `T1[7]` linear depth `R32_FLOAT` `41`, `T1[4]` ray word `R32_UINT` `42`, all `1280x720` with `uav=true`,
      `T0[66]` MV `R16G16_FLOAT` `2560x1440`, `T1[1]`/`T1[11]` projection & view CBVs -> `T1[9..10]` `2560x1440` ->
      `71883e40620a567a`, plus alpha reflections in `34992f2b65a789a5` `T1[14]` `1280x720`); diffuse GI in
      `2dc364df5d3278b8` / `940c2635dc1312f4` -> `34fb51b8a0312e82` (`T1[15]` `RGB9E5` in `R32_UINT` `tf=42` /
      placed SRV `vf=67`, `2560x1440`, `uav=true`, separate from specular `T1[11]` and translucent `T1[3]`); distant
      shadows in `afeea48bbb9913ad` (`T1[10]` `R16_UINT` `57`, `1280x720`, `uav=true`, with `T1[7]` `R32F` and
      `T1[9]` `RG16F` at `2560x1440`). Direct AMD runtime log of `OMSetRenderTargets` G-buffer match (`gbuffer::active`)
      was still gated on `rr::ready()` and will be enabled in Step 3.
- [x] Gate `LARP_FSR_RR=1` inside the game (Step 3A reflections):
      `gbuffer::active()` enabled under `LARP_FSR_RR=1`; `crates/larp-gpu/src/rr/fsr.rs` intercepts
      `63381c3250b287fa` / `ff6fdf23ce0b9048` once per `(frame, T1[8])` before title bind (`draw.rs`), runs
      `prepare` (`cs_5_1`) -> `ffxDispatch(INDIRECT_SPECULAR)` at `T1[8].GetDesc()` size -> `compose` (`cs_5_1`)
      in-place into `T1[8]` (keeping `SpatialFilter*` + title history intact in mode 3A, silent fallback on
      missing inputs/non-RDNA4/missing DLL, 5s coverage log). Checked: `cargo xwin check --workspace`, `clippy`
      clean on touched files, Wine `rr::` (`33/33`, 1 ignored) and `draw::` (`125/125`, 2 ignored). Live on RX 9070 XT
      (2026-12-20, GE-Proton11-17): runtime 1.2.1 loaded, context at `1280x720`, denoiser applied on 1,712 of 1,713
      and later 1,929 of 1,929 candidate frames, no fallback, no error. Image quality **not judged** (camera and FSR
      differed between shots); cost estimate ~1-2 real FPS from a few screenshots, not a measurement.
- [ ] Step 4 (GI and distant shadows): **for a later version.**
- [x] F10 / launcher option "Ray Regeneration (AMD)", shown only on RDNA 4, off by default (`ray_regeneration` in
      `settings.ini`, F10 Experimental, launcher Graphics → Experimental). Checked: Wine `settings::` and `rr::`, launcher
      Rust 389 OK, launcher JS `pnpm test` 327 OK, `pnpm build` and Linux `flint-launcher` release build OK. On Linux the
      AMD GPU label is `cardN PCI 1002:XXXX`, so RDNA 4 is also read from PCI IDs 7550/7551/7590 (`a178eac0`), and
      from the libdrm model name (`RX 9xxx`, `AI PRO R9xxx`) that PR #40 shows instead (`5f57d893`). Seen live
      (2026-12-20): launcher shows it and saves `ray_regeneration = on`, F10 shows it on. **Not tested:** switching it
      off live in F10, other languages than pt-BR/English.
- [x] Review of step 3A against AMD's docs and PengVIn (2026-12-23), fixed: specular albedo now integrates the BRDF
      (AMD 5.5); a title frame is told by its camera, not by the present count (two frames shared a count in 79 of
      1,778, so one was skipped); history resets after a skipped frame; rejected pixels keep the title's radiance;
      0x7551 (Radeon AI PRO R9700) is accepted; the context is freed when turned off or given up; the F10 status says
      when the game's denoiser is used. The jitter was measured and was already right (456 samples, error < 1e-4 px).
      Live on RX 9070 XT (GE-Proton11-17): passes per frame 1.029 -> 0.999, no warning, off/on in F10 three times.
      **Not tested:** Windows, a real 0x7551 card, a forced dispatch failure; image quality still has no A/B.
- [ ] A/B on the same save and scene: screenshots, FPS and frametime (MangoHud, 3 runs each), VRAM, 0 crashes
      in 3 sessions. AMD quotes 3.7 to 7 ms per frame: check it fits. **Not done for v0.5.2** (only single screenshots
      with different camera/FSR).
- [x] Licence: in the SDK's `docs/license.md` (commit `7539ae8b`, the one `get-runtimes.ps1` pins), the denoiser DLL
      is listed (line 627) under **"These source files … are subject to the following license:"**, the MIT-style
      block, next to the loader, upscaler and frame generation DLLs we already fetch. Redistribution is allowed with
      the copyright and permission notice. It is still **not** in the repo and is **not** in the release zip. The
      launcher downloads it (see next item); without it the option falls back silently.
- [x] Fetch `amd_fidelityfx_denoiser_dx12.dll` with a pinned SHA-256 (`4ca5182d…0f853c`, 8,993,552 bytes, AMD
      Authenticode certificate present, same SDK commit `7539ae8b`). Launcher: new runtime package `fsr-rr`
      ("AMD FSR Ray Regeneration 2.4.0", folder `fsr`), listed in Runtimes like the others, recommended with `fsr`
      when Ray Regeneration is on (AMD), and an "Install Ray Regeneration (AMD)" button under the option when it is
      missing. Also in `scripts/get-runtimes.ps1` (FSR set) and `linux/setup.sh` (`FSR_DLLS`). Hash matches the DLL
      tested in game. **Not tested:** the download button clicked in the launcher, Windows signature check.

### 2b. Frame generation must start on "Inherit" (details)

Today the Linux launcher is born with frame generation **pinned to Off**
(`launcher/src-tauri/src/platform/linux/runner.rs:58`, `pins: frame_generation = off`, imported with the vodka
launcher in `085262d4`). That greys out the Graphics tab until the player finds
Settings → Launcher → "Launch overrides" and switches it to Inherit.

- [x] Default `pins` to empty (missing means inherit, as the struct's own comment says). Tested: launcher
      `cargo test`, new test `fresh_linux_options_pin_nothing_so_frame_generation_inherits`.
- [x] Existing configs: left alone. On disk the old default and a player's "Off" look the same, so the
      launcher cannot tell them apart. A player who wants Inherit switches it once in Launch overrides.
- [x] Update the tests that expect the old default; add one that a fresh config has no `frame_generation` pin.
- [ ] Check in the launcher: fresh config, Graphics tab not greyed, frame generation follows the F10 choice.

## Later

### 3. One set of data folders

- [x] `linux/run.sh` and `linux/setup.sh` use `~/.local/share/flint` and `~/.cache/flint`, as the launcher does. An
      install that already has saves or a Proton prefix in `larp` stays there; nothing is moved.
- [ ] Move an older `larp` install to `flint` on request, with the import and backup the launcher already has.
- [ ] Started from the launcher, `linux/run.sh` warns "Proton prefix ... is not initialized yet; run setup.sh first".
      The scripts' prefix is `flint/pfx`, the launcher's is `flint/proton`: use one.

### 4. Launcher follows the install

- [ ] `paths.larpExe` stays pointed at the folder the zip was first extracted to. Moving or updating the install
      breaks Play until the config is edited by hand. Prefer `bin/flint-vi.exe` next to the launcher when the
      saved path no longer exists.
- [ ] Light and 4 GB modes: `setup.sh` makes shortcuts for `run.sh` (larp folders); the launcher has no Light
      shortcut. Offer Light / 4 GB from the launcher, or make both use the same folders (item 3).

### 5. Release follow-up for v0.5.0

- [x] `main` holds v0.5.0: PR #35 merged on 2026-12-20.
- [ ] Final review of the v0.5.0 diff (Rook) and the security audit (Warden) were skipped before publishing.
- [ ] Not tested: the published Windows zip and its installer on a clean Windows install.
- [ ] Not measured: FPS against rc3 / v0.4.5.1 on the same scene; the opening cutscene ("NINE MONTHS AGO") on
      v0.5.0 with ray tracing on.
- [x] AI co-author trailers in history (`48d7a09c` and nine commits of 2026-12-12): Vex decided to keep them.

### 6. 4 GB cards (tests on an RTX 3050 Laptop 4 GB, Windows 11, 19 and 20 Dec 2026)

Builds before the v0.5.0 tag, Light mode and Normal mode with DLSS Performance:

- Below the 30 fps goal: about 13 to 15 fps typical, 10 to 12 in the worst moments, the same on v0.4.5.1.
- VRAM above what Windows leaves for the game (about 3.4 GB): what the title loads plus what it must keep was
  about 3.6 GB on its own. None of the tested settings (streaming limit 1024, copy lock, fewer RT shadows,
  copies in RAM) gave a repeatable gain.
- Not proven that VRAM is what holds fps back: it never dropped low enough to compare.

To do:

- [ ] A real 4 GB profile that lowers what the title loads and must keep, not only the cache.
- [ ] Help text: `--stream-budget` is a target, not a ceiling (one test ended near 2.5 GB anyway).
- [ ] Mark 4 GB cards as experimental in the README and the launcher.
- [x] One-click presets in the launcher: **Recommended settings**, by VRAM and RAM, also applied to a new install.
- [ ] Measure that preset (fps and VRAM) on real 4, 6 and 8 GB cards and on a PC with 16 GB of RAM.
- [ ] A/B `LARP_RT_MIN_MEMORY=1` (`MINIMIZE_MEMORY` on bottom-level ray tracing structures): VRAM and fps. Off by
      default; turn it on under 10 GB of VRAM if it helps.
- [ ] Still to test there: loading a save made on v0.5.0, autosave, phone screen blank, Jason's room,
      light and shadow flicker.

### 7. Dual-VRAM pieces not in v0.5 (evaluate later)

Almost all of the dual-VRAM stack (closed PRs #26 to #34, built on v0.4.5.1) is already in v0.5, because vodka
v0.8.1 shipped the same features with its own code. Two pieces are not:

- [ ] Wave 2B, `LARP_KEEP_SRV_LAYOUT` (opt-in; keeps the title's SHADER_RESOURCE layout on the host so RDNA 4 keeps
      DCC/HTILE). Branch `feat/wave2b-keep-srv-layout`, commits `11b51bb7`, `a724d86a`, `0d861c5d`. Deferred on
      purpose on 2026-12-19. Check before porting: A/B on the RX 9070 XT (FPS, frametime, no visual regressions).
- [ ] Wave 2A, TLAS lifecycle in `rt.rs` (defer the heap-slot swap, keep the previous build alive: `SwapShown`,
      `prev_holds`, `prev_span`, plus AMD-safe UAV barriers). Branch `feat/wave2a-rt-and-heap-direct`, commit
      `6dd6efd0`. v0.5's `rt.rs` has its own scoped UAV barriers; not proven to cover the same bug. Check first:
      whether the RT flicker or crash it fixed still happens on v0.5. Port only if it does.

Code presence was checked by feature on `main` (`9ccd4ddb`); nothing here was measured in game.

### 8. HDR (review of 2026-12-23; nothing here was seen on an HDR display)

- [ ] When the swap chain refuses HDR10 the game still draws in PQ, so the picture is washed out. The log and `F10`
      now say so; a pass that converts it to SDR would fix it (`capture/photo.rs` has the maths).
- [ ] The HUD and the `F9`/`F10` panels are blended in PQ, so a dark translucent panel darkens the scene far more than
      in SDR. Needs a pass that blends in linear or gamma space.
- [ ] With more than one monitor, the first one in HDR is used, not the one the window is on, and it is read once.
- [ ] Linux: select Wine's Wayland driver, and pass `--hdr-enabled` to `gamescope`, when the player asks for HDR.
      Until then `PROTON_ENABLE_WAYLAND=1` by hand; Proton - Experimental has no such switch.
- [ ] Check on an HDR display: our values against the game's own HDR page, FSR frame generation in dark scenes, HUD.
