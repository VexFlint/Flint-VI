# Flint-VI: what to fix next

Working list after the v0.5.0 release (tag `v0.5.0`, commit `79c9d9f7`). Work branch: `dev/v0.5.1`.
Tick an item only after it is tested; say how it was tested next to it.

## Now: v0.5.1

### 1. AMD Ray Regeneration (FSR Redstone denoiser): implementation starts now

Status: **in progress (started 2026-12-20).** Research is done; this is the start of the real feature.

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

- [ ] Bring the smoke harness onto `dev/v0.5.1` (merge `feat/v0.5.1-redstone-smoke`; it was cut from `10cae598`,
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

### 2. Frame generation must start on "Inherit"

Today the Linux launcher is born with frame generation **pinned to Off**
(`launcher/src-tauri/src/platform/linux/runner.rs:58`, `pins: frame_generation = off`, imported with the vodka
launcher in `085262d4`). That greys out the Graphics tab until the player finds
Settings → Launcher → "Launch overrides" and switches it to Inherit.

- [ ] Default `pins` to empty (missing means inherit, as the struct's own comment says).
- [ ] Existing configs: only drop the pin when it still holds the old default, never a value the player chose.
      If the two cannot be told apart, leave existing configs alone and document it.
- [ ] Update the tests that expect the old default; add one that a fresh config has no `frame_generation` pin.
- [ ] Check in the launcher: fresh config, Graphics tab not greyed, frame generation follows the F10 choice.

## Next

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

- [ ] `main` still points at v0.4.5.1; PR #35 is a draft. Merge only when Vex says so.
- [ ] Final review of the v0.5.0 diff (Rook) and the security audit (Warden) were skipped before publishing.
- [ ] Not tested: the Windows zip, the `.bat` launchers, an NVIDIA card (RTX 3050).
- [ ] Not measured: FPS against rc3 / v0.4.5.1 on the same scene; the opening cutscene ("NINE MONTHS AGO") on
      v0.5.0 with ray tracing on.
- [ ] Commit `48d7a09c` still carries an AI co-author trailer. Removing it needs a force push: Vex decides.
