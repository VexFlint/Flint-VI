# Optional native Windows runtime

This path runs the title's x86-64 program with Hustler's Windows services, input, audio and direct D3D12 renderer. Both paths already execute x86-64 on the CPU. Native rendering records from engine state and uses an offline shader pack. The native game has no dependency on the old GPU replay or shader translator crates. Shader preparation still needs those crates. See [credits and changes](NOTICE.md), [system](docs/PC_SYSTEM.md) and [renderer](docs/PC_RENDER.md). The latter two describe upstream internals. Use the instructions below for Flint.

Use **Legacy** on Radeon RX 6000 and RX 7000. The desktop launcher blocks native play there by default. On RX 9000 two players ran it without a hang since rays into unbuilt structures are left out. The hosted renderer accepts the upstream tester override. The separate desktop native action does not forward custom environment variables. Standalone preparation and play skip RX 6000 cards when selecting a GPU. If another GPU meets the native requirements, the helper can use it instead. The Windows version check remains in the desktop launcher.

The desktop **Renderer** setting uses the installed native package, shared player data and launcher-managed preparation. The separate **Play native (Series X)** command below still uses its own prepared files and saves. Select **Legacy** before using regular **Play** to return to the other renderer.

## Build and install

Use a separate test installation. Windows 10 22H2 or newer, a supported copy of the title (build 1.0.2.1), current drivers, shader model 6.6, binding tier 3, tiled resources tier 2, mesh shaders, enhanced barriers and DXR 1.1 are required. Hustler targets RTX 30 or RX 7000 and newer. The Legacy renderer remains available for other configurations. Before Windows 11 24H2 shader preparation uses the Direct3D runtime of the package. Path tracing is not available. No performance gain or visual parity has been established.

Use an x64 Visual Studio C++ developer shell with the Windows SDK, Rust 1.98.1, Python 3 and a current DirectX Shader Compiler. Put dxc.exe on PATH or set DXC to its absolute path. In the native source directory, run the following commands. The first command populates the local Cargo cache if needed.

```powershell
cargo fetch --locked --target x86_64-pc-windows-msvc
cargo test --locked --offline -p vodka-native -p hustler-packtool
cargo test --locked --offline -p larp-gpu --features packmaker --lib packmake::tests
cargo test --locked --offline -p hustler-pc --lib render::pack::tests
python package.py
```

Copy the resulting dist/native directory beside the launcher and command line binaries from the same checkout. Keep the five native binaries together with their documentation and notices. Do not copy player files or the local SDK cache into a package. Keep the corresponding source as described in [NOTICE.md](NOTICE.md).

For packages built with `python package.py` from a clean checkout, the first runtime build line records `git-` and the full source commit when Git can verify the native and bundled library sources. For this automatic label the packager checks again after Cargo and stops staging if the commit or source status no longer matches. An explicit `HUSTLER_BUILD_ID` takes precedence. A source archive, modified inputs or missing Git can leave the build as `dev`. Direct Cargo builds still use their own label or `dev`. The source ID alone cannot identify the driver, compiler or game build.

Run native preparation again after replacing the runtime DLL. To report a problem, include the build label and whether diagnostics were enabled. Keep full logs private.

## Test package

`test-package` has two command files for a standalone test folder: the programs and notices from `dist/native` with `1 Prepare.cmd` and `2 Play.cmd` beside them. They ask for the game folder once, say what is downloaded before it happens and start `flint-native.exe` with the options below.

After standalone play, the helper names this launch's log if the game wrote output. Restarts share that file. If no name appears, report the error text instead of picking an older log. Keep full logs private and remove paths and personal details before sharing excerpts.

## Prepare and play

Run these commands from the test installation. Replace the example directory with your own game folder. The launcher accepts the same explicit --native arguments. The standalone native/flint-native.exe accepts them without --native. Normal launch, preparation and F10 settings remain independent by default.

```powershell
.\flint-vi.exe --native plan "D:\My game"
.\flint-vi.exe --native prepare "D:\My game" --fetch
.\flint-vi.exe --native play "D:\My game" --resolution auto
```

Plan prints a preview and writes nothing. Only prepare with --fetch requests external files. It downloads the pinned Direct3D runtime from Microsoft. Review the vendors' terms before downloading. To work offline, put the exact files listed in apps/shadermaker/src/fetch.rs under the native sdk folder with their licenses and omit --fetch. No network access is needed for ordinary launches.

On Windows with the matching optional package beside the launcher, finish setup, save the active profile and prepare the native package first. In **More launch options**, select **Play native (Series X)** and confirm the profile. Native play uses the selected game folder and its own saves. It copies the supported settings below for this run. To change them, exit the game, save your changes and start again. The usual **Play** button follows the **Renderer** setting. Missing native files never trigger a download or an automatic switch.

**Stop game** requests normal shutdown, including after an in-game restart. Wait for the game to close before starting another session. Stop also cancels the first-run prompt and reaches the interactive pipeline collector. During startup the request can wait for initialization or a compiler to finish. With a matching helper and runtime, the helper starts each replacement after the previous game exits and reports a failure from any launch in the chain. The waiting game also checks the last first-run collector if it restarts. Direct launches and older runtimes keep their original restart path. The helper can only report the initial exit status on that path. If Stop is unavailable, close the game window normally. Check the native play log for game errors. If the game never starts, verify the package version, the selected folder and native preparation.

### Frame-rate cap

With no rate selected, Native uses 60 FPS. In **Play native (Series X)** the active desktop profile can supply the default. For example, save 25 FPS on the desktop, choose 30 in F10 and restart. The Native choice stays at 30. Use **Reset** on **F10 > Display > Frame rate limit** to return to 25. Direct launches without a profile return to 60. **Auto** still follows the current display.

### Keyboard and mouse

For **Play native (Series X)**, save your desktop key bindings first. With a matching launcher, helper and prepared runtime, the confirmation offers to use that file for this session. Choose it only if you want to share edits. The box starts unchecked on every launch. Leave it unchecked to keep your separate native bindings. The normal **Renderer** route already uses the desktop file.

Sharing requires an existing, enabled file that the launcher can read. If the file changed, reload the bindings in the launcher before trying again. Keyboard changes made in the game, including resets, also affect the selected file. Use a test copy for experiments. Native-only settings in the separate file stay there.

For standalone `plan` or `play`, pass `--bindings` followed by the absolute path to an existing `.ini` file. Choose a file with keyboard input enabled. This uses the native parser and its existing fallback for disabled mappings. To block keyboard input, use `--controller-only` instead. Neither option changes the prepared package.

Remove Mouse4 from Focus before testing. Try mapping forward to Z and A to Enter and Mouse4. Verify the bindings in F10 and in the game. Change forward to P, close the game, reload the desktop file and check P on the next shared launch. A launch with sharing off should still use your separate native keys. The aircraft roll and fire overrides still need native support.

**Gas ramp** in the launcher or **F10 > Controls** sets how long keyboard gas takes to reach full pressure in cars and boats. The default is Off. Try 700 ms with keyboard driving on. Compare a short tap with a sustained press, then release. Check that braking and mouse input still respond immediately. In a test copy of `bindings.ini`, `GasRiseMs` sets the rise time and `GasFallMs` sets the release time (default 250 ms, 0 for instant release). Both accept 0 to 5000 ms. An instant rise disables the ramp entirely. F10 changes only the rise time. Hand-edited times stay exact until you select a step.

**Keyboard yaw** defaults to Q/E in planes and helicopters. With keyboard driving and native actions on, hold yaw through an incoming call. Check that you can keep turning and still use your separate cancel key. Rebind both directions in F10 and try Quick Navigation, a seat change and a restart. If either dedicated direction is unavailable, native actions are off or yaw or Quick Navigation uses the wheel, expect the usual X/B fallback.

**Aircraft bumper yaw** and **Aircraft tenkeyless** default to Off. Use the desktop bindings for a shared launch or change them in **F10 > Controls**. With bumper yaw on, bind both roll directions and optionally replace the pilot fire key. Tenkeyless uses the four keyboard look directions (I/K pitch, J/L roll by default). Incomplete or conflicting directions keep the regular flight layout. Keyboard flight needs keyboard driving. Quick Navigation and the weapon wheel return the look keys to their usual role.

With native actions on and both yaw routes available, use LB/RB or L1/R1 to turn, hold X or Square for the wheel and use A or Cross to fire when the attack route is active. Confirm still works. Release the right bumper before using it in the wheel. A missing yaw route, controller-only mode or a scripted run keeps the regular pad layout. Check a plane and a helicopter, switch seats and try a drone race. Reopen F10 after a restart to check the saved bindings.

**Drone races** use the original flight keys even if you change the aircraft controls. With keyboard driving enabled, try changing aircraft yaw, pitch and landing gear in F10. Check that a drone still uses Q/E, Shift/Ctrl and G where those keys are free. Shared movement keys still apply. Return to a plane or helicopter and check your custom keys and the displayed prompts.

In **F10 > Controls**, set each controller stick's sensitivity (25% to 200%) and curve (linear or quadratic). Both start at 100% linear. Quadratic softens small movements. Below 100%, a full push also moves or turns less. Menus and wheels keep full travel. Keyboard movement and mouse stick speed have separate settings.

**Play native** uses the active desktop profile as the default. Native overrides apply immediately and persist in the native `settings.ini` under `left_stick_sensitivity`, `left_stick_curve`, `right_stick_sensitivity` and `right_stick_curve`. Use **Reset** to follow the desktop again or restore 100% linear for a standalone launch. Try 50% on the left and quadratic on the right, then check a menu, the weapon wheel and a restart.

In **F10 > Controller**, choose an action, press Enter or A, release it and press a new button within five seconds. Escape cancels. Delete restores that action. The previous action swaps to the old button. Phone, Quick navigation, Map and Pause apply across all seats. The game's prompts still show the original icons.

Create on DualSense, Share on DualShock 4 and the physical touchpad click share the Xbox View binding. Changing one moves them together. Turn gestures off to check that physical clicks still work. With full touch reports, the legacy `LARP_DS_TOUCHPAD=split` override maps the right half to Menu and the left half to View. It applies only if the runtime receives the variable and no touchpad mode is saved. The standalone helper filters inherited `LARP_*` variables. Try capturing each half in F10, then check the same actions in gameplay. A new click without finger contact stays View.

**Play native** starts with the active desktop button layout. A native change saves an independent layout in the native `settings.ini` using the same `controller_remap_*` keys as Normal. **Use desktop buttons** clears that override. **Reset controller buttons** restores the stock layout. Check a swap on foot, move into a car while holding a button, then release it. Check the pause menu, F10, a boat, a plane, a drone and a restart. Repeat with controller-only mode and with keyboard controls enabled.

**DualSense** settings in **Play native** start with the controller choices in the active desktop data folder. This includes connection, vibration, adaptive triggers, speaker, mute and lights. A choice saved in Native takes priority. Use **Reset** in **F10 > DualSense** to follow the desktop setting again. An explicit **Off** stays off. Restart Play native after changing desktop defaults. With an older launcher that sends no DualSense settings, Native uses its own defaults.

To check, set **Haptics boost** to **High** on the desktop. Choose **Off** in Native and restart, then use **Reset** and confirm that High returns. With two controllers in Auto mode, switch which one you use and check vibration, triggers and speaker output. Switch to another window and back. Repeat over USB and Bluetooth.

**Touchpad** in **F10 > DualSense** uses full USB or Bluetooth reports from DualSense, DualSense Edge and DualShock 4. Choose **Off**, **Map**, **Swipes** or **Map and swipes** (default). The physical click still works with gestures off. The 1 to 10 sensitivity starts at 5. On the map, move with one finger, pinch with two to zoom about the centre and try **Invert touchpad map** to pull the map with your finger. Check both mouse menus and controller-only play. If the map hooks are missing, F10 reports the limitation.

In gameplay a swipe starts as its D-pad direction. Assign each direction and its hold independently to Off or a button, including L2 and R2. A hold assignment waits 300 ms after the swipe. Lift sooner for the short action. Menus keep D-pad directions. Try opening F10 or leaving the window mid-hold and lifting before you return. **Reset** restores the desktop choice on **Play native**. Native changes persist separately there. **Renderer Native** uses the shared settings. The action reset leaves gestures alone. Recheck with a pad after restarting.

**DualSense Edge** has four extra rows under **F10 > Controller**. Connect over USB or Bluetooth with PlayStation HID input enabled. Full input reports unlock the two paddles and the two Fn buttons. A short Bluetooth report has no rear buttons. Existing assignments stay saved while disconnected.

Choose **Off** (the initial behavior) or one of the 16 pad buttons. A rear press adds that button before gameplay remapping. L2 and R2 give a full pull. **Reset** restores the saved desktop choice in **Play native**, or turns off the extra press in a shared or standalone profile. Choose **Reset controller buttons** to restore the action layout and keep your Edge assignments. Try both paddles together with a face button, release one, disconnect and reconnect, then check after a restart. Hardware behavior still needs player testing.

**Walk** starts unbound. Bind Walk in **F10 > Key bindings** and choose **Walk speed** under **Controls** (10% to 100%, default 30%). Or put `Walk = LAlt` and `WalkScale = 35%` in `bindings.ini`. A fraction such as `0.35` works too. With the default Alt mouse stick, Left Alt now slows movement on foot and Right Alt still steers the stick. Check diagonal movement, a vehicle, the weapon wheel and a restart. Delete the Walk binding in F10 to restore both sides of Alt.

**Nitro** starts unbound. With keyboard driving on, choose a free key in the launcher or under **F10 > Key bindings**, or set `Nitro = LShift` in a test copy. Use a key you can hold. Keep Quick Navigation, manual stick control, the sensitivity brackets and shortcuts free. F10 flags a conflicting saved key as in use. Tap to honk, hold for nitro in a car equipped with it. Boats use the same horn button. Left Shift should allow full steering without leaning. Right Shift should still lean. Check Sprint on foot, the horn key and Quick Navigation separately. Rebinding takes effect live. Restart to refresh the cached key icons.

### Controller-only play

In the desktop launcher, turn off **Keyboard and mouse**, save and start **Play native** again. Use a matching launcher, helper and freshly prepared runtime. With keyboard input off, both Play options keep the saved icon style and vehicle camera choice. Xbox and PlayStation keep their icons. Auto follows the pad, as does a keyboard icon preference while the keyboard is off. Set **Vehicle auto-center** to **Off** to keep the camera free. Auto and On use the game's normal centering on a controller. Neither bindings file is rewritten by this option.

With keyboard input enabled, F8 cycles Auto, Off and On when the camera hook is active. F8 starts from the latest saved choice. If saving fails, the camera and F10 keep the previous setting.

For direct native `plan` or `play`, use `--controller-only` to keep native controller icons, or specify `--controller-only=auto`, `--controller-only=xbox` or `--controller-only=playstation`. The CLI never follows a bindings path from `--launcher-config`.

Check that Enter and movement keys do nothing in the game before and after using a controller. The mouse should stay free and the settings, overlay and first-person shortcuts still work. Re-enable the desktop switch or omit the CLI flag and relaunch to restore the native input configuration, including its existing keyboard fallback when native bindings are disabled.

### Native shortcuts

On game build 1.0.2.1, choose **F10 > Display > First-person view**. **Everywhere** follows the character on foot and in vehicles. **In vehicles** returns to the usual camera on foot and when piloting a drone. **F7** toggles the selected mode off and back on, even with F10 open. During key or button capture the menu keeps the input. Use **First-person field of view** for the horizontal angle at 16:9.

**Play native** starts with the active desktop profile's camera mode and field of view. A saved Native choice takes precedence. Reset either row to follow the profile again. Launching alone uses the Native file and falls back to Off and the game's field of view. Try **In vehicles**, get in and out as a passenger, press F7 twice while on foot, then enter another vehicle.

In the desktop launcher, save the active profile before **Play native**. Its settings menu, performance overlay and first-person shortcuts become the defaults for that launch. Native choices in **F10 > Display** or the native `settings.ini` take priority. Use **Reset** on a shortcut to follow the launch default. Direct native launches use F10, F9 and F7 by default. The command-line `--launcher-config` option reads the launch configuration only. It does not read the desktop shortcut file.

Choose F1 through F4 or F10 for `menu_key`. Alt+F4 still closes the game. If the menu and overlay have the same key at startup, F10 opens settings. Pick different keys in **F10 > Display** to save the correction. Changes apply immediately. The desktop hint follows the running game when it reports a key. Older packages without this connection keep their own shortcuts.

### Performance overlay

In **F10 > Display**, choose **Performance overlay** or use the overlay shortcut (F9 by default). Cycle between Off, Simple and Full. The game saves the mode in `perf_overlay` in native `settings.ini`. Simple shows compact frame statistics. Full adds the graph and system counters. Changing the shortcut to Off disables the key and leaves the menu available.

Desktop native Play uses the active profile’s mode until you save a Native choice. A direct launch defaults to Off. Cycling to Off keeps the panel hidden on restart even when the desktop default is visible. Use **Reset** to restore the launch setting. A temporary `LARP_PERF_OVERLAY` override in the runtime never replaces the saved mode. In that case the shortcut cycles for the session only. The native launcher clears inherited overrides.

In **F10 > Display**, preview **Performance overlay position** in any corner or centered at the top or bottom. Change **Performance overlay size** from 50% to 250% and **Settings menu size** from 75% to 115%. **Overlay opacity** sets the background for the panels and notices from 40% to 100%. To change one panel, open **F10 > Advanced** and use **Menu opacity** for F10 or **Performance overlay opacity** for F9. Each has 13 choices in steps of 5%. Use **Reset** to follow **Overlay opacity** again. Text stays solid and the preparation screen stays opaque. The panels shrink to fit small windows.

For separate F10 and F9 values, set `menu_opacity` and `panel_opacity` in the `[picture]` section of Native `settings.ini`. For example, `menu_opacity=60%` changes only F10. The environment variables `LARP_MENU_OPACITY` and `LARP_PANEL_OPACITY` take precedence for their respective panels.

The separate **Play native** command uses the active desktop profile’s HDR switch, peak brightness, black level, picture brightness and HUD brightness as defaults. An explicit Native choice takes priority. Use **Reset** on the setting in **F10 > Display** to follow the profile again. The runtime still honors `LARP_HDR` and `LARP_HDR_PAPER_WHITE` overrides. Starting directly without the desktop launcher keeps the standalone defaults.

Native `settings.ini` stores `panel_position`, `panel_scale`, `menu_scale` and `overlay_opacity`. Desktop **Play native** takes the saved position, overlay size and opacity from the active title settings when native choices are Default. Desktop and direct native launches default to top left and 80% opacity. Both sizes default to 100%. An older native `panel_side` still selects a top corner until you pick a position. Returning to Default restores it.

The runtime also accepts `LARP_PANEL_POSITION`, `LARP_PANEL_SCALE`, `LARP_MENU_SCALE` and `LARP_OVERLAY_OPACITY`. An explicit position override wins over the older `LARP_HUD_SIDE`. The native launcher clears inherited overrides. `--launcher-config` alone does not load the desktop title settings.

### Performance alerts

In **F10 > Display**, set **Performance alerts** (`perf_alerts`) to **Auto** for warnings, **Always** for a running estimate of what limits the frame rate, or **Off** to hide both outside the settings menu and performance overlay. The desktop launcher supplies the saved setting for **Play native**. An explicit native choice takes priority. **Reset** restores the launch setting, which is Auto on a direct launch. Changes apply immediately.

Auto waits five seconds for sustained VRAM, shared GPU memory or system commit pressure, and three seconds for an in-game shader backlog. A cleared warning takes three seconds to disappear. The same warning then waits three minutes before it can build up again. A full card close to its budget only warns when frames suffer. Crossing the budget itself can warn at any frame rate.

F11 dismisses Auto warnings until restart or toggles the Always bar. If F11 cycles the performance overlay, that shortcut takes priority. The settings menu keeps its own readout. A dismissed memory warning also disappears from the compact overlay. Only memory warnings appear in the compact readout. The full overlay keeps the current reading, including the effective frame limit during slower sequences. **Measuring** means there is no reliable limit to report yet. GPU load uses a single active NVIDIA adapter where available. Memory, frame cap and backlog readings work independently of that counter.

### Shader progress bar

In the desktop settings, choose **Shown** (default) or **Hidden** for **Shader progress bar** under **Overlays**. Save the active profile before **Play native**. The choice applies on the next launch, independently of performance alerts and the performance overlay. Use matching desktop and game builds. If the desktop mapping is unavailable or too old, progress defaults to Shown.

In play, a bar appears for batches of ten or more pipeline jobs while work remains. It counts processed jobs, including failures and cache hits. New requests can increase the total. Opening settings temporarily hides the bar. F11 leaves shader progress unchanged, including when it is assigned to the overlay. Hiding the bar leaves compilation, the separate pre-play window and its **Play now** and close buttons unchanged.

For one launch, pass `--shader-progress hidden` or `--shader-progress shown` to native `plan` or `play`. The option overrides `launch.hidePipelineBanner` from `--launcher-config` without editing the file.

### Desktop launch options

To use the active desktop profile from the command line, save it first. Add `--launcher-config "D:\My launcher\launcher-config.json"` to either `plan` or `play`, using the file saved by the desktop launcher. Check beside the launcher for a portable install, or in `%APPDATA%\app.skuza.vodka` for a normal Windows install. Older setups may use a different folder. The native launcher reads the file again each time and never writes to it. Omit the flag to return to the native defaults.

- **Skip intro videos** applies to the first start through either desktop button or `--launcher-config` (`launch.skipIntro`). Native skips the videos by default. Use `--intro show` or `--intro skip` with `plan` or `play` to override the choice for one run. In-game restarts use the arguments the game supplies.
- With `--launcher-config`, Native reads resolution, ultrawide, VRAM and streaming budgets, texture cache limit, shader progress and GPU diagnostic choices. Explicit flags win in either order. Use `--dred off` to disable diagnostics for a run.
- **Play native** and `--launcher-config` also read the game display and language, **Allow tearing**, the recording worker count and the local **Ultimate Edition** and **Vice City Pack** choices. Auto uses the system language and the runtime's worker selection. The two add-on switches default to off and apply only to offline play. They do not contact a store or change an account.
- **Play native** and `--launcher-config` read the saved DLSS Super Resolution preset (`launch.dlssPreset`). With NVIDIA support enabled, J, K, L and M apply for one run. Auto lets the renderer choose by GPU and quality mode. The setting applies to Super Resolution even if Ray Reconstruction falls back during play.
- **Play native** and `--launcher-config` also read the saved Ray Reconstruction preset (`launch.rrPreset`). With NVIDIA support enabled, D, E, F and NVIDIA default override the Native file for this run. Auto leaves the Native setting in effect. The plan shows any preset override passed to the game. The preset does not turn on Ray Reconstruction. Use `--no-nvidia` to skip NVIDIA features for a standalone run.
- The same flag reads four DualSense launch preferences from the active profile. These control adaptive triggers, trigger strength, haptics and the light bar. Enabled leaves device detection on Auto. To inherit the 19 controller choices from the desktop `settings.ini`, use **Play native** in the launcher. The command line reads only the launch preferences from the JSON file.
- **Play native** and `--launcher-config` use the active profile's **Rain Fix** (`launch.rainFix`) and **Dynamic weather fix** (`launch.weatherFix`). Rain Fix is on by default, including for profiles saved before the rain default changed. Dynamic weather fix is opt-in. Turn it off for the hurricane mission to avoid blocking progression.
- In standalone play, a **Rain Fix** choice in Native F10 takes priority. Reset returns to the launch preference. With **Play native**, an explicit `rain_fix` in the desktop `settings.ini` takes precedence over that preference after reset. The command line reads only the JSON file for desktop choices.
- **Steadier sound** applies to both desktop play paths and `--launcher-config` (`launch.steadierSound`). It requests 150 ms of XMA decoding ahead and Windows Pro Audio scheduling for decoder workers and time-critical game threads. With it off, Native keeps its usual four frames unless you supply an override.
- Set `LARP_AUDIO_BUFFER_MS` or `LARP_AUDIO_MMCSS` to override either choice. The active launcher's custom values take priority over the environment. A buffer of `0` or `off` keeps only the next frame ready. `1` and `on` select 60 ms. Other durations are capped at 500 ms. Set `LARP_AUDIO_MMCSS=0` to turn scheduling off. If Windows refuses registration, decoding continues at the existing thread priority.
- Set `LARP_AUDIO_PRIORITY=off` or `0` to skip both priority changes and Pro Audio registration for the shared decoder workers. This leaves the game threads' Pro Audio setting and the XMA buffer unchanged.
- Native stays on Series X. The default resolution uses native `auto`. For a size outside the native list, add `--resolution auto` or choose a listed size. Preview the result with `plan`.
- To let Windows equalizers process the sound, add `LARP_STEREO_AUDIO=1` to the launcher's custom environment or set it before starting Native. Restart to apply. This sends a stereo mix to the default Windows output and replaces surround sound for that run. Set it to `0` or remove it to keep the usual output. This option works independently of **Steadier sound**. See [Sound](docs/PC_SYSTEM.md#sound) for mix controls.
- Other desktop settings, other custom variables, paths, automatic crash tracking and inactive profiles stay separate. Preparation, the saved NVIDIA choice and driver permissions are unchanged.

For optional NVIDIA support, add --nvidia to prepare. A successful preparation remembers the choice for plan and play. To skip NVIDIA features for one launch use play --no-nvidia. This still checks the prepared files. To clear the choice, prepare again without --nvidia. An older NVIDIA preparation still needs play --nvidia until you prepare again. No driver profile permission is saved.

### Standalone mods

Standalone play leaves DLL and ASI mods off by default. Use `--mods` to load trusted files from `mods` in the standalone working folder. Add `--mods-dir` with an existing absolute folder to search it first. The first occurrence of a file name wins. Use `plan` with the same switches to check the folders without running the game. Omit `--mods` or set `LARP_NO_MODS=1` to disable these mods.

To use a trusted VISE installation with standalone `plan` or `play`, add `--vise-dir` followed by the absolute local folder containing the enabled VISE adapter and core. Select the profile, plugins, scripts and packages on the [Mods page](../docs/vodka-guide.md#mods) before starting. The helper uses the active files without changing them. It does not install VISE or enable disabled files. If the adapter or core changes before a restart, check the installation and start again.

VISE and ordinary mods have separate switches. Omit `--vise-dir` for no VISE. Omit `--mods` for no DLL or ASI folder search. With both, the extra and default mod folders stay the same. Setting `LARP_MODS_DIR_ONLY=1` with `--mods-dir` limits the search to the extra folder and excludes VISE. Leave out `--vise-dir` in that case or when `VISE_XINPUT_NO_BOOTSTRAP=1` is set.

Desktop launches use the Mods page directly. Shader preparation and validation skip mod loading. A mod may rely on details specific to Normal.

### Optional NVIDIA packages

For standalone play with an optional NVIDIA package, install its verified files in the standalone `sdk` folder. Keep the folder structure and third-party notices from the repository's runtime installer. Choose one package per launch after NVIDIA preparation.

- Use `--mfg` with the MFG package.
- Use `--dlss-int8 MODE` with the DLSS-INT8 package. The modes are `auto-precision`, `auto-performance`, `m-int8`, `m-perf`, `l-int8` and `l-perf`. Add `--dlss-int8-fg` to request its frame generation path.

The same options work with plan. Play checks the files before starting. Neither package is fetched by prepare. The desktop launcher manages its own selection. The adapter, driver and installed runtime determine which modes can run.

**Play native** uses the desktop's NVIDIA package choices with the settings active at Native startup.
On RTX 20 and 30, DLSS INT8 takes priority when selected. Otherwise, Unlock frame generation applies to
DLSS requests starting at 2x on RTX 20 and 30 and 3x on RTX 40. Auto also qualifies. FSR and Off skip
the unlocker. Selecting XeSS with a multiplier of at least 2x and both XeSS frame generation and XeLL
libraries installed reserves presentation at startup and skips both packages. With generation Off or either
library missing, Streamline can start. Changing packages requires a restart.

Managed files are checked on each start, including replacements. Play native checks the standalone SDK first,
then the desktop installation. The installation's INT8 files are staged in the Native cache so the mode file
stays outside the installation. A custom MFG DLL selected in the desktop launcher overrides the managed copy.
Only choose a custom DLL you trust and use its full path. An invalid path leaves the unlocker unavailable
without blocking play. Check the two frame generation rows in F10 for package errors.

Use plan to preview the requested features. The game checks the device and driver at startup. In **F10 > Graphics**, choose DLSS, FSR or XeSS upscaling before enabling frame generation. Generation defaults to Off. Auto tries DLSS-G through Streamline, then FSR, then XeSS. FSR generates at 2x. If Streamline owns the window, save XeSS and a multiplier and restart to switch to XeSS generation. See [Frame generation](docs/PC_RENDER.md#frame-generation) for provider requirements and Frame Warp.

**Play native** follows your active desktop profile’s saved choices for **Depth of field**, **Vignette**, **Aim and speed vignette**, **Dark screen edges** and **Heat haze**. Override them in **F10 > Graphics**. Reset follows the launch profile again. Restart after changing or resetting **Aim and speed vignette**. The other four take effect immediately. Without a saved choice, depth of field starts Off because it can flicker around bright lights with shaders built from source. The other four effects start On.

**Play native** uses the desktop profile’s saved upscaler, mode, sharpness, sharpening filter and Ray Reconstruction choices. A saved Native choice takes priority. Reset a row in **F10 > Graphics > Image quality** to follow the profile from launch again. With no saved upscaler, Native keeps Auto. Ray Reconstruction needs DLSS and its model.

**F10 > Graphics > Experimental > Neural Rendering** needs a compatible NVIDIA model and DLSS, FSR or XeSS upscaling. Turn it on to see resolution (25–100%), passes (1–3), style, strength, detail, local tone, skin detail, auto mask and preset. F10 reports the active model settings and pass count. Extra passes require more than 8 GB of dedicated video memory and enough free VRAM. Under memory pressure Native drops extra passes first. If it must pause, it waits for stable frames before trying again. A different pass selection requests a new budget check. You can still turn the effect off or reset choices when the model is unavailable. **Play native** uses the active desktop profile’s ten saved Neural Rendering choices as defaults. Native overrides take priority. Reset a row to follow its launch default again.

**F10 > Graphics > Smooth lamp shadows** softens the edges of ray-traced lamp shadows on Medium or higher. Restart to apply the change. The default is On. With **Play native**, Reset follows the active desktop profile. Native's `settings.ini` takes priority. When starting `flint-vi-native.exe` directly, `LARP_SHADOW_SMOOTHING=0` or `1` overrides the file. The standalone helper and Play native filter inherited overrides. A change can trigger shader preparation on the next launch. F10 reports when custom shaders take priority or the device refuses the filter.

**Reflex Frame Warp** starts off. With NVIDIA support and the Frame Warp runtime installed at launch, switch it on or off in **F10 > Graphics**. While it is on, adjust **Frame Warp reach** in **Advanced**. With **Play native**, **Reset** restores the active desktop profile’s saved switch or reach. Without a saved desktop choice, the defaults are Off and 1.9°. The Native file takes priority over desktop choices. A numeric `LARP_FRAME_WARP_MAX_DEG` overrides the file. Native skips the effect when it cannot separate the HUD. Use DLSS-G or turn off frame generation. FSR and XeSS generation pause the effect. The status line explains when the effect is unavailable.

Shader preparation and play check the same GPU capabilities and use the same adapter for the session. A different GPU or a changed shader configuration may require a fresh preparation. The maker logs unsupported scan candidates in render.pack.log. A failed worker, malformed pack, or missing program required by a recorded draw stops the launch. After a missing program, prepare again to include the newly recorded data. The drawn list uses complete records, including the quad variant. The larger list of all created pipelines is discovery data only.

The launcher does not change NVIDIA driver profiles by default. Adding --allow-nvidia-profile to play with --nvidia allows a persistent change to the NVIDIA shader memory setting for flint-vi-native.exe, which may affect other installations using that profile. The setting can outlast uninstall. Record the previous profile first. Preparation never requests this change.

Use `--card-budget 6144` and `--stream-budget 2048` together or separately with `plan` or `play`. Both take whole MB (minimum 512, one MB is 1,048,576 bytes). They apply to one launch. Each omitted budget uses its saved value with `--launcher-config`. For automatic budgets, leave both unset in the profile or omit the profile and budget flags. Neither changes shader preparation or a saved profile.

- The VRAM budget guides trimming and reuse. F9 shows usage against the lower of the requested and Windows local budgets. A missing Windows reading stays unavailable. Required allocations can exceed this target.
- The streaming target lowers the game's texture and geometry category budgets when below its pool size. Required loads retain the full pool. An explicit target replaces the automatic small-card choice. Lower targets can reduce visible detail or cause more reloads.

The active profile's `keptMipsMb` limits retained textures in graphics memory on both Play paths. Auto uses 128 MiB in Native. Memory pressure can reduce retention below that limit. The existing Native `LARP_KEPT_TEXTURES_MB` override takes priority. An explicit zero in that override disables retention, so the launcher skips recording that sample as Auto.

Use `--dstorage-cache-gb 4` with `plan` or `play` to limit new writes to the DirectStorage texture cache for one launch. The native launcher defaults to 15 GiB. Use whole GiB or `0` to skip reading and writing the cache. Lowering the limit keeps existing valid textures readable, even if their data already exceeds the limit. The index takes extra space. A smaller cache can mean more unpacking on later loads. If the cache directory is unavailable, play continues without this cache. Shader preparation and saved profiles stay unchanged.

Hosted play requests page fault details by default. GPU crash diagnostics adds the last recorded commands and named markers where available. If automatic diagnostics are enabled, a graphics failure asks the desktop launcher for hardware breadcrumbs on subsequent runs. Three clean runs clear that request. Stopping separate Play manually does not count as a clean run.

For standalone plan or play, use `--dred faults` for page faults, `--dred hw` to add hardware breadcrumbs, `--dred full` for named markers or `--dred off` to disable diagnostics. Full checks can slow rendering. An explicit flag overrides the profile for that run. A custom `LARP_D3D12_DRED` setting takes priority over the launcher's diagnostic switches. Keep logs private and remove personal details before sharing any excerpts.

Add --warmup-learned to native play to check locally discovered pipelines before play. Use the same flag with plan to preview the command. The desktop launcher enables it for Full preparation with lazy pipelines off. The test folder’s 2 Play.cmd also enables it. Direct standalone commands still require the flag. The first opted-in launch with a local list, and later changes to that list, can extend startup. The normal preparation window still lets you continue early. Unchanged lists can reuse their own readiness record. The normal background work and on-demand compilation remain available. Missing shader programs still require another prepare. This option does not wait for every resident pipeline or guarantee hitch-free play.

On AMD, the first play after this change can prepare pipelines again. The compiler gets the first device on the selected adapter. Later starts check the driver's primary archives in %LOCALAPPDATA%\AMD\DxcCache. A missing or changed cache can trigger another preparation. If the driver files cannot be identified the next start checks again. The game can still compile missing pipelines on demand. Keep driver caches intact.

The launcher stores its own data, cache, sdk, logs and generated directories under %LOCALAPPDATA%\VodkaContinued\Native. The source program is checked against the supported build. Preparation makes a new local program and render.pack, verifies the pack, tests the real device and reads the bindings before switching the current file. A new preparation leaves the previous directory in place. Allow free disk space for both. Retry prepare after interruption or after an input, tool or graphics settings change. A failed attempt leaves the previous selection unchanged. Never share these directories. The first play collects pipelines and can restart as the world loads. Later starts reuse compatible per-driver blobs. Use the native F10 menu for its own settings. Resolution accepts auto or any of the 24 presets in the desktop launcher.

For a 32:9 screen, select 3840x1080 or 5120x1440 in the launcher, or pass `--resolution 5120x1440` to standalone play. For a different screen, select its matching size. The same list includes 21:9, 16:10, 16:9, 3:2 and 4:3. Restart the game to change the output size. On a screen of another shape, the picture keeps its aspect with bars unless you explicitly select `borderless_fullscreen = stretch` in the Ultrawide options below.

To use the display size, select Auto and enable Ultrawide, or pass `--resolution auto --ultrawide` to standalone play. Auto with Ultrawide reads `ultrawide/uw-options.ini` under the installation for hosted play or the Native data folder for standalone play. A fixed size in that file overrides detection. Explicit presets skip this file. If the title or memory budget cannot support the requested patches, check the log for the fallback and choose a supported preset.

To roll back, close the game, select **Legacy** in **Settings → Graphics → Renderer** and launch without `--native`. Keep player data and backups. The standalone test path stores its saves separately. The hosted renderer uses the desktop data folder.

## Contributor verification

Use isolated files. Check missing inputs, rejected builds, device capability errors, interrupted preparation, duplicate starts and return to the default renderer. Verify F10, controller prompts and actions, mouse input, audio, storage, clean shutdown and warm restart. Compare cold preparation and warm play separately. Run the two-minute city-cpu-night smoke on pinned main, repeat main for noise, then run the native build with matched settings and work. Check CPU and GPU time, FPS, lows and hitches on both vendors. Capture matched stills and motion separately. Missing passes, geometry or other visible differences invalidate a speed result. Include the driver, hardware, settings and cache state.
