# The path tracing: how it works and how to build it

Everything here is one addition to VODKA. VODKA runs the title's own GPU work on Direct3D 12. The path tracing finds some of the title's passes by the hash of their programs, borrows their inputs, traces its own rays, and writes its light where the title's final shading reads it. No file of the title is needed to build, and none is in this repository.

It is off unless the program is started with `VODKA_PT_FULL=1`. The launcher does that. Without it this is plain VODKA.

## A frame

1. **Inputs.** `gather`, `sun`, `night`, `scene`, `materials` and `lamps` run on the root signatures of the title's own passes. They note where its camera, depth, normals, material records, lights, sky and clouds are, in one private buffer (`u247, space1`, "`world`" in the code). `matter` reads what each surface is made of.
2. **Light cache.** `cellsAim`, `cellsFind` and `cellsSettle` keep the light of the scenery in cells of space, so that a path can end early.
3. **Paths.** `aim`, `shoot`, `shade`, `shadeHeavy`, `leafSun`, `goOn` and `settle` follow each path in small programs, one after the other. Paths are guided by where light was found before (`hints.hlsli`).
4. **Lamps and shared paths.** `choose` picks lamps, and paths found by neighbours (ReSTIR). `look` checks with a ray that they are seen. `mix` adds them up. `evenFind` and `even` calm what is left.
5. **Glass and water.** `pane.hlsl` and `glass.hlsl`: windows, sea, rivers, pools.
6. **Back into the title.** `instead.hlsl` puts the light, the mirrors, the haze and the light of the waves in the places its final shading reads. What it would have computed there is skipped.
7. **Denoising.** VODKA's Ray Reconstruction, with better guides (`rr/convert.rs`).

## The hooks

A program of the title is known by the hash of its code: the constants at the top of `full_pt.rs`. "Before" and "after" say when ours runs. Ours is compiled for the same root signature, so that it reads the title's own bindings, and has one more: the buffer `world`.

| The title's pass | Hash | Ours | What for |
|---|---|---|---|
| `CS_ScreenProbes_TraceRays..WithFar` | `f22a76fcb967ee59` | before: `records` | Where the material records of the frame are. Then skipped |
| `CS_IrradianceCache_Shade` | `a53a7977fe762268` | before: `lampsBegin` `lampsMask` `lampsCopy` `sky` `clouds` `skyFine` | Lamps, sun, sky, cloud shadow |
| `standard:CS_RaytracingResolve` | `32738648a576fea0` | before: `materials` | Lists of materials, instances, palettes, paints |
| `standard_inst:CS_RaytracingResolve` | `008f3e09ac72b1e0` | before: `series` | Things that stand in series |
| `CS_RTDistantShadowTrace32_Tiled` | `a1b20bc47e3c9597` | before: `sunRecords` | Material records, for the sun's rays |
| `CS_ShadowRenderTiledCascades*` | `191ecaed66eea3b1` `f133e35efed2a48a` | before the first: `sunInputs`, after the last: `sunTrace` `sunCompose` | The sun's shadow |
| `CS_TraceShadowRays_Checkerboard` | `559d9f0184e15fe3` | before: `nightInputs` | The same inputs when there is no sun |
| `CS_FinalGather` | `2dc364df5d3278b8` `940c2635dc1312f4` | before: `gbufferFull` `lampsSame` `begin` `paint`, then **the whole frame below** | View, depth, normals, car varnish |
| `CS_GenerateMaterialMasks` | `f0c91b4d2578f5bf` | after: `matter` | Threads of satin, brushed metal, velvet, thin things |
| Filter of the indirect light | `34fb51b8a0312e82` | after: `putLight` `putWaves` | Our light in place of the title's |
| Filter of the reflections, its blur | `71883e40620a567a` `dce085c07b9414b6` | after: `putGleam` | Our mirrors in place of the title's |
| Lamps of each tile | `307e048e4cdd99d4` | after: `lampsNone` `lampsKnown` `lampsTaken` | Takes out the lamps that ours stand in for |
| Cones of what is open | `117143a278e9a631` | after: `wideCone` | The title would darken mirrors a second time |
| Places of the light probes, tiles that mirror | `b538852f58c99307` `2cc4c197ee29e291` | after: `noProbes` `noTiles` | Leaves them empty: nothing is traced for them |
| Last pass of the lamps in the haze | `9c15f00bc28065f6` | after: `fogLight` | Our light in the haze |
| `CS_TemporalResolve1_Alpha` | `34992f2b65a789a5` | before: `glassInputs` and `glass.hlsl`, after: `glassPut` | Windows |
| `CS_TemporalResolve2_Water` | `9a33a94e28209a2f` | before: `waterBegin` `waterInputs` and `glass.hlsl -DWATER`, after: `waterPut` | Water |

## The order of our own passes

`passes()` in `full_pt.rs`, in one command list, a barrier after each:

1. `settings`, `ready`: the sixteen words of settings, this frame's counters.
2. `hints`: what last frame's rays found goes into the tables that guide rays.
3. `grid`: which lamps reach each block of 4 m of air around the camera.
4. `cellsFind`, `cellsAim`, *rays*, `cellsSettle`: the light cache.
5. `aim`, *rays*, `settle`: the paths of the picture. `aim` writes one row of rays for all pixels, `settle` picks what each pixel keeps.
6. `choose`, `look`, `mix`: lamps and shared paths, one visibility ray for each, the sum.
7. `fog`: light in the haze, beside `mix`.
8. `evenFind`, `even`: the light of 8 x 8 squares, over up to 14 frames.
9. `skin`: the light on people that came from around, evened over a few centimetres.

*Rays* stands for the same five programs both times: `shoot` (what a ray meets, nothing else), `shade` (its colour, the light the cache knows there), `shadeHeavy` (the same for the materials that take long: vehicles, people, painted walls, layers, what glows), `leafSun` (the sun through leaves), `goOn` (the few paths that ended on nothing known, bounce by bounce). `tally` counts between them, and each runs with `ExecuteIndirect` for just as many rays as there are. `shade` and `shadeHeavy` take 256 rays at a time and put them in order by material first: the card runs 32 side by side, and those that do the same thing take the time of one.

## The buffer

One buffer holds everything: 435 MB in the standard build, 966 MB in the large build. Every area has an offset in `shared.hlsli` that starts where the one before ends, and its size in `full_pt.rs`. `check.py` compares the two and looks for areas that overlap.

| Area | What |
|---|---|
| the first 64 KB | Counters, camera of this frame and the last, sun, small sky, lamps |
| `OFF_FG` | Depth, normal, roughness and varnish of each pixel |
| `OFF_LIGHT` `OFF_GLOW` `OFF_THRU` `OFF_SUN` | Light on it, what it mirrors, what comes through it, the sun on it |
| `OFF_PATHS` `OFF_ENDS` `OFF_HELD` | The path each pixel keeps (ReSTIR reservoir), this frame's and the last's |
| `OFF_CACHE` to `OFF_TODO` | The light cache |
| `OFF_RAYS` | The row of rays, and what they found |
| `OFF_STUFF` | Threads, velvet, how much light comes through |
| `OFF_HINT` to `OFF_HINT_CUT` | The tables that guide rays |
| `OFF_SEEN` `OFF_EVEN` | What each 8 x 8 square knows of its lamps and its light |
| `OFF_GLASS` `OFF_WATER` | Panes and waves |

## Where things are

| Path | What |
|---|---|
| `crates/larp-gpu/src/full_pt.rs` | The hooks, the buffer, the order of the passes, the settings read from `control.txt` |
| `crates/larp-gpu/src/full_pt/trace.hlsl` | `beyond`: the nearest surface, through the holes of leaves and fences. `clear`: whether nothing stands between. Sun, sky, lamps |
| `crates/larp-gpu/src/full_pt/path.hlsl` | `meet`: what a path finds where it lands. `onward`: where it goes next. `counts`, `worth`: how light is weighed. `fog`, `skin` |
| `crates/larp-gpu/src/full_pt/stages.hlsl` | The passes 4 to 8 above |
| `crates/larp-gpu/src/full_pt/cache.hlsli`, `hints.hlsli` | The light cache; the tables that guide rays |
| `crates/larp-gpu/src/full_pt/rules.hlsli`, `colour.hlsli`, `matter.hlsl` | Materials: which rule for which number, the rules, threads and grain |
| `crates/larp-gpu/src/full_pt/raise.hlsli` | How much the relief of a surface changes its light, told to the denoiser |
| `crates/larp-gpu/src/full_pt/*.dxil` | The same, compiled for the standard build: `cargo build` works without compiling them |
| `crates/larp-gpu/src/full_pt/menu.rs` | Profiles and state, for the menu |
| `crates/larp-hle/src/settings/menu/pathtracing.rs`, `crates/larp-overlay/src/pathtracing.rs` | The F1 menu: what it does, and how it is drawn |
| `crates/larp-hle/src/settings/menu/tracing_tab.rs` | The Path tracing tab of F10. The list of VODKA's settings it takes over is `TAKEN`, in `full_pt/menu.rs` |
| `crates/larp-gpu/src/rr/convert.rs` | VODKA's guides for Ray Reconstruction, with ours: varnish, sheen, relief, foam, how far mirrored things are |
| `crates/larp-gpu/src/pipeline/entry.rs`, `entry.txt` | The first shaders of a new version, made on the loading screen so that the world does not freeze on them, and the list it starts from |
| `pt/launcher/` | What players start |

The rest of the changes to VODKA's own files are a few lines each. To see them all: `git diff base-0.9.2 -- crates ':!crates/larp-gpu/src/full_pt*'`.

## Adding a pass

1. Write it in one of the `.hlsl` files, and add a line to the list in `shaders.ps1`: file, entry, output, options.
2. A pass that reads the title's bindings runs in `before` or `after`, with the hash of the title's pass. Add that hash to `takes_world`, so that its root signature gets the buffer. A pass of our own goes into `passes()`.
3. If it keeps something, give it an area in `shared.hlsli` **and** its size in `full_pt.rs`, before the one of the water, which has to stay the last.
4. `pt\shaders.ps1`, `pt\check.py`, then the test of one frame on the card. Warnings of the shader compiler are errors.

## Building

Needs [Rust](https://rustup.rs) (the right version is picked by itself), the C++ tools of Visual Studio, the Windows SDK (`dxc.exe`), and Python 3 for the checks.

```powershell
pt\build.ps1
```

The result is `target\pt\release\vodka.exe`. `-Big` makes the large version, for DLAA and for DLSS Quality at 4K: up to 5 million pixels per frame instead of 2.1, and about 530 MB more video memory. It compiles the shaders again with `-DBIG`, over the standard ones. `pt\shaders.ps1` puts those back.

To try a build, put it over `vodka-0.9.2\vodka.exe` **and** the file of the same kind in `versions\` of an installed pack, then start `Play.cmd`.

## Checking

| | |
|---|---|
| `python -I pt\check.py` | Hooks still there, shaders complete, sizes that agree, no place in memory used twice |
| `python -I pt\check.py <game.err>` | The same, and what the game really did at a start |
| `cargo test -p larp-gpu --lib full_pt` | The Rust side |
| `cargo test -p larp-gpu --lib -- --ignored --exact --nocapture full_pt::tests::a_frame_on_the_card` | One frame on the real card, without the game. Set `LARP_D3D12_DEBUG=1` for Direct3D's own checks |
| `cargo test -p larp-hle --lib tracing` | The F1 menu and the tab of F10. With `VODKA_PT_DRAW=folder` the tab is drawn there |
| `pt\tests\launcher.ps1` | The launcher, in the home of a made-up player |

`python` has to be a real one in `PATH`: the stub of the Microsoft Store makes one of VODKA's tests fail.

## Making a release

1. The same version in `pt/launcher/launch.ps1` (`$tag`), `pt/launcher/README.txt`, `pt/CHANGELOG.md` and `crates/larp-hle/src/settings/menu/pathtracing.rs`.
2. Commit, then:

```powershell
pt\package.ps1
```

It compiles both programs like VODKA's own releases (this takes a while and several GB of memory) and makes `dist\VODKA-PathTracing-<version>.zip` with `SHA256SUMS.txt`. It refuses to if a name of the PC is in a file, or if VODKA's replaced shaders are not those of its release.

The zip holds the source code, as the GPL asks. It never holds the game, saves, shader caches, or the files of NVIDIA, Microsoft and SDL. Those are not to be committed either.

## Moving to a new VODKA

```powershell
pt\update.ps1 v0.9.3 -From <address of VODKA's repository>
```

It merges that version into a new branch, compiles the shaders and says which hooks are gone. If the title itself changed, start the game once and give its `game.err` to `check.py`: a pass "never seen" has a new hash, which has to be found again.

## Settings while the game runs

`control.txt`, in the folder of the last start, is read all the time: `key=value` pairs separated by spaces. The table of all keys is in [`launcher/FOR-YOUR-AI-ASSISTANT.md`](launcher/FOR-YOUR-AI-ASSISTANT.md), "Tuning without restarting".
