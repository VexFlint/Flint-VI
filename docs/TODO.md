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

Status: **planned for v0.5.2.** Research is done; the steps below are the plan.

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

- [ ] Bring the smoke harness onto the v0.5.2 work branch (merge `feat/v0.5.1-redstone-smoke`; it was cut from `10cae598`,
      before rc4). Check: `cargo xwin check` clean, harness still runs.
- [ ] Step 1b: one minimal **dispatch** in the same harness. Check: returns OK and the log shows the pipeline
      being built under vkd3d-proton (this is what proves FP8/WMMA works).
- [ ] Map the title's RT signals: GPU capture of one frame (RenderDoc or the layer's own dump) with a fixed save.
      Answer: which buffer is each signal, format, resolution, and whether they exist separately before the
      title sums them. No feature code before this is answered.
- [ ] Gate `LARP_FSR_RR=1` inside the game: run the denoiser on the mapped signals, skip the title's own
      denoise pass, feed the result to the FSR upscaler afterwards (Ray Regeneration does no TAA).
- [ ] F10 / launcher option "Ray Regeneration (AMD)", shown only on RDNA 4, off by default until tested.
- [ ] A/B on the same save and scene: screenshots, FPS and frametime (MangoHud, 3 runs each), VRAM, 0 crashes
      in 3 sessions. AMD quotes 3.7 to 7 ms per frame: check it fits.
- [ ] Licence: the denoiser DLL is in the SDK's binary-only list; confirm the heading it sits under in
      `docs/license.md` of the SDK before shipping it in a zip.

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

- [ ] `linux/run.sh` and `linux/setup.sh` still use `~/.local/share/larp` and `~/.cache/larp`; the launcher uses
      `flint`. Saves end up in two places depending on how the game is started. Pick `flint` for both
      (with the same import-and-backup the launcher already does).
- [ ] Started from the launcher, `linux/run.sh:281` warns "Proton prefix ... is not initialized yet; run setup.sh
      first", but `setup.sh` builds the prefix in the `larp` folder, not the `flint` one the launcher uses.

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
