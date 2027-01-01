# The game's side of the system on a PC

The renderer (`docs/PC_RENDER.md`) replaced what the game asks of the graphics card. This is about everything else it asked of the console:
how it is started, memory, files, saves, the player, work in the background, sound, input. It is a PC program: Windows starts the
game's own exe, what Windows has is asked of Windows, and what only a console has is code of ours (`crates/hustler-pc/src/system/`,
`crates/hustler-input`, `crates/hustler-sound`). Nothing of the layer that ran the game before is compiled any more.

Nothing here translates calls. A console function that has a meaning on a PC is replaced by a PC function that does it; one that has none
goes away where the game calls it.

## The program

`flint-program pc-program <the game's exe> <out> [<the version's name>]` (`system/program.rs`) writes a copy of the exe with two sections added at its end.
No byte of the game's code moves.

- `.pcdata`: what our library needs of the original (its hash, its headers' values), what this version is called, a new import table, exports. The name
  is there so that no two versions have the same file: what is new in one is in our library, and launchers tell programs apart by their files.
- `.pctext`: one jump, to our beginning.

The new import table begins with our library (`flint_game.dll`, function `hustler_start`) and goes on with every function of the original's
that this Windows has: 437 of 587, asked of Windows when the program is made. Their addresses go straight into the game's own slots, before
any code of the game's runs. That matters: Windows calls the program's thread callbacks for every new thread, ours included, and they call
plain functions of the C library.

The game can ask for its original executable and the film library by name. Its module paths point to the originals.
The C argument list starts with the original executable. Any intro switch or restart arguments keep their positions.
These answers apply to the game's calls. Windows and the launcher still use the prepared program.
Narrow and wide debug messages go to the crash history and the local log with a title prefix on each line.

Three things that are easy to get wrong:

- Windows passes over a library whose first address slot is empty. Our own row's slot therefore holds the name's address in the file.
- The name of a library has to lie in a section of the file like any other text; ours are written into `.pcdata`.
- The prepared program leaves network, gamepad and game runtime imports to Native. Network calls use the local-only
  policy below.

Windows starts it; our library sets everything up on the program's first thread and jumps to the game's own beginning. The process *is* the
game's program, so its thread-local storage, its exception tables and its handle are the real ones: 53,246 rewritten reads of the thread's
storage, which mapping the exe like a library needed, are gone.

The program needs beside it: `flint_game.dll` (`apps/game`) and `render.pack` with its list `render.pipelines` (PC_RENDER.md). The game's folder is
the program's own or `LARP_GAME_DIR`. `flint-packtool` (`apps/packtool`) says what is in those two files, takes them apart and puts them together again; the
binding data for programs that are new come from the old layer's writer (`geometry/pack.py`), which it starts for `flint-packtool build`.

## The start

`src/start.rs`, from Windows' first call to the engine's own beginning, about two seconds, all of it on the program's first thread:

1. A game that begins anew waits for the one before it to be gone.
2. The program says which original it was made from. Another build ends here.
3. Folders: the game's, the player's (`<data>/7952987A/`: `saves`, `storage`, `temp`, `settings.ini`, `crashes.log`), and what can be made again
   (`<cache>/`: `pipelines`, `dstorage`, `images`). What can be made again leaves the last 4 GiB of its disk alone: they are the saves'.
   (The process that only compiles pipelines goes no further than this: PC_RENDER.md, "Pipelines before play".)
4. Nobody else plays with the same saves (`system/alone.rs`): two would write over each other's. A file in the player's folder is held open that nobody can
   open meanwhile. If another game has it, that one's window comes to the front and this one ends; if it is just about to end, it is waited for.
5. Mods (`src/mods.rs`): others change the program as it is, before us.
6. The settings, for the next steps ask for them.
7. The engine's recording threads: that step aims the engine's instructions at larger arrays, so it comes before everything that copies instructions.
8. The card and its device; the size the game draws in; the sound; the changes in the engine; the settings' hook; the renderer.
9. The system: its services, memory, files, and the last free places of what the program asks others for. One that nobody fills ends the start by name.
10. Input; it leaves the game alone while our menu is open, and never else: whoever watches a test can take over at any time.

Whatever goes wrong is said in the log, and in a window if there is nobody to read one. What tests ask for (`LARP_SCENE`, `LARP_PC_CENSUS`) comes in
between and does nothing otherwise.

## Settings

`src/settings/`. One file, `settings.ini` beside the saves, with the keys and meanings it has always had, so other programs that share the saves
read it too: a key we do not know is said in the log and left as it is, and a change replaces one line. The keys of the earlier layer that are no option here are
known (`settings/before.rs`): one line names those that are set. An editor may write it in any of the usual ways.
Whoever has it open just then is waited for, up to three seconds; if it cannot be read at the start, the panel says so.

Most options are fields of the engine's own settings, for which the console's version has no menu. They go into every block of settings the engine is
about to make current, the first one included. Some are ours: `frame_rate` also sets how long a frame takes (`render/frames.rs`), `display_mode` the
window, `texture_detail`, `first_person` (F7), the people and cars in the streets, and the four effects of the screen that the engine has no setting
for. `upscaler`, `upscaler_mode`, `frame_generation` and `frame_generator` depend on the installed runtimes
(see [PC_RENDER.md](PC_RENDER.md#frame-generation)). `reflex` needs NVIDIA support through Streamline or NVAPI.
HDR10 needs a compatible display with Windows HDR enabled.

**Play native** reads **Frame generation** and **Frame generation type** from the active desktop profile at launch.
In **F10 > Graphics > Smoothness and response**, select Off to stop generation or Auto to let Native choose the
provider. Both choices override desktop preferences. Reset either row to inherit that preference again.
In Native's settings.ini, use frame_generator = auto for Auto and default to inherit the desktop choice.
The type row appears when generation is enabled. Restart to switch between XeSS and Streamline.
Saved 5x and 6x requests still require compatible DLSS hardware and runtime support.

In **F10 > Graphics > Smoothness and response**, you can save NVIDIA Reflex (Off, On or Boost) and AMD Anti-Lag 2
(Off or On) even when the current GPU cannot run them. With **Play native**, Reset restores the choice from the desktop profile used at launch.
A saved Native choice takes priority. With no saved choice, Reflex defaults to On and Anti-Lag 2 to Off.
The notice reports missing support, pending changes and mode refusals. DLSS frame generation requires at least
Reflex On. Native pauses Reflex while XeSS owns presentation, even if generation is temporarily Off.
To opt in to running both pacers, set `LARP_REFLEX_WITH_XEFG=1` before starting the desktop or standalone
launcher with NVIDIA support. Only the exact value `1` enables this override. XeSS keeps its swap chain
and XeLL pacing. Streamline can supply Reflex and its markers without DLSS frame generation. The saved
Reflex mode still applies, including Off. Remove the override and restart to restore the default pause.
Anti-Lag 2 pauses during frame generation.
Changes take effect on a frame or game tick. The environment variables `LARP_REFLEX` and `LARP_ANTI_LAG`
can lock the respective controls without overwriting the file.

With NVIDIA support enabled, Native uses Streamline for Reflex when available. If Streamline cannot start,
Native can use the selected NVIDIA device directly through NVAPI. F10 identifies this fallback. It supplies
Reflex only. DLSS frame generation still requires Streamline. Turning Reflex off before the first tick avoids
loading NVAPI for Reflex. The fallback never edits an NVIDIA application profile.

For direct NVAPI, set `LARP_REFLEX_CPU_SLEEP` before launch. The default `auto` pauses the driver's low latency
mode and sleep while sustained GPU reports show that the CPU limits the frame rate. Markers continue.
Missing or stale measurements keep sleep enabled. Use `always` to keep the sleep or `never` to skip it.
Frame generation that needs the sleep takes priority, and XeSS still follows the opt-in above.
Remove the override and restart for automatic pacing.

For Streamline diagnostics, set these variables before launching with NVIDIA support. Restart after changing them.

- `LARP_SL_REFLEX_LIMIT` defaults to `off`. Use `base` or `1` for the title's current frame interval.
  Use `output` to divide that interval by the multiplier DLSS frame generation accepted, rounding up to whole
  microseconds. With other providers, `output` uses the base interval. An integer from 1000 to 200000 sets
  a fixed interval in microseconds. All three limits require an active Reflex mode and a running title clock.
- `LARP_SL_REFLEX_SLEEP=auto` skips the sleep call while MFG Unlocker or DLSS INT8 generates frames,
  unless a Reflex limit is active. Use `always` to force sleep or `off` to skip it even with a limit.
  Frame markers continue in either case.
- `LARP_SL_REFLEX_MARKERS_OPT=1` lets the driver use those markers for optimization. This is off by default.

The startup log lists saved preferences before the launcher defaults and environment overrides. The desktop section
shows inherited values only where neither the file nor the environment supplies a value. A fixed setting names its
environment variable. The resolution line shows the resolved size and includes the request if Native
had to choose a listed fallback. These settings are read before
device setup. Check F10 for runtime availability.

When the game uses TAAU, including after a provider fallback, use **Advanced → Render scale** (`scaling_mode`) to
choose how much of each dimension the game draws before upscaling. The eleven ratios range from
1/2 through 1/1. Changes take effect at a picture reset. **Default** returns to 2/3. DLSS, FSR and
XeSS use their own **Upscaling mode**. Frame Warp capture without an external upscaler uses
a 1× target rounded to the game grid and retains the saved TAAU preference.

The Series S memory guard uses 2/3 for a saved 1/1 TAAU request. The ultrawide option
`disable_upscaling` can fix TAAU at full resolution. An explicit `LARP_PC_SCALE` from 0.2 through
1 still takes priority over both the file and ultrawide mode. F10 shows when the scale is fixed.
If the game initializer differs from the supported build, Native leaves it alone and reports the
control as unavailable. In that case, forcing `LARP_PC_SCALE` stops startup. Remove the override
before trying again.

Set **Display → Frame rate limit** to **Sync** (`frame_rate = sync`) to use **Advanced → Sync interval**
(`sync_interval = 1` through `4`). Each game frame lasts that many display refreshes. For example, 2 on a
120 Hz display targets 60 FPS. Native gives the game and renderer the same positive limit, rounded down
to a whole frame per second. It assumes 60 Hz if the refresh rate is unknown. Changing display updates
the limit. A numeric cap or Auto takes precedence
and keeps the interval saved. Numeric zero remains invalid. **V-Sync** still controls presentation independently.

`frame_rate = auto` goes by the screen the window is on, and follows it to another one or to another rate (`system/window.rs`). The engine's field
gets the lowest of the menu's rates that is no lower than the screen's, 60 at the least: its clock moves on by one such frame at the least, so frames
that come faster would make its time run too fast. What is shown is held just below the screen's rate, `r - r * r / 3600` (116 of 120, 138 of 144,
224 of 240), so a screen of variable refresh stays in its range. On a screen of fixed refresh one picture is shown twice now and then; there a number
does better. The rule is the earlier layer's (`framecap.rs`, `frame.rs`). With no explicit cap, both the engine and the renderer
use 60 FPS, matching Normal. Selecting 30 restores the original title cap. The 25 FPS preset is also available.
For separate **Play native**, an explicit rate in the active desktop profile is the default for that session.
A Native selection takes priority, and **Default** returns to the profile value or 60 FPS. Use the desktop frame rate control
to set this value. The launcher clears inherited `LARP_FRAME_RATE` and rejects it under **Environment variables**.
For a direct runtime launch or a manual helper launch with `--hosted`, `LARP_FRAME_RATE` accepts
`auto`, `sync` or a whole number from 1 to 1000 and overrides the file.

**While the game runs** the player changes them in the menu (F10, `src/panels/`). Ours change by themselves. For the engine's own, the function its
keeper of settings is asked by once a frame, whether there is anything to do (+0x4F6C90), gets a step before it: a copy of what is current with the
new values in it goes to the keeper's own function for that, the way the console's menus would do it, and it makes them current when it is time. It is
given one change at a time: while a former one still waits, the next one does too.

**The four effects** (`engine/effects.rs`) are left out at their source, so that no work is done for them and no program of the game's is another one:

| | |
|---|---|
| dark edges | after the engine has worked out the colours and strengths of the darkening towards the top and the bottom of the picture (+0x25F2A60), they are white and nought |
| vignette | the same for the darkening of the corners (+0x67E110), except the one while aiming, which has an option of its own |
| heat haze | the engine asks itself whether a frame has any (+0xAA1290): it has none, and the engine skips that part |
| depth of field | the object that has it knows a way to be off; it is that at the beginning of every frame |

## What is changed in the engine

`src/engine/`, apart from the functions that reached for the console. Each change compares the bytes it replaces.

| | |
|---|---|
| `threads` | eight recording threads instead of five |
| `jobs` | workers look a moment longer for the next job before they sleep (below) |
| `batches` | room for four times as many batches of jobs at once: when there is none left the engine stops itself, and on a busy PC batches last longer. `LARP_JOBPOOL_SCALE=<0 to 64>` says how many times (0 or 1: as the engine has it) |
| `uploads` | a job that waits for loading work ends once its own list is empty: it went by a count all threads share, and could move memory past the end of its stack |
| `order` | the longest recording job goes first (below) |
| `halves` | two threads record the lighting (below) |
| `beside` | dispatches run beside the drawing, though there are eight recording threads (below) |
| `ranges`, `tables` | two races between recording threads that a PC's speed brings out |
| `requests` | a request that is emptied while the engine works on it is left alone: the engine read what it no longer held |
| `textures` | streaming of textures names files and levels instead of memory |
| `small` | the upscaler there is only on the console; a limit on how far the camera turns in a frame; how far reflected light reaches at the finest quality; the limit on how far apart the light's probes are, which the engine overwrote (after "ultra" every other quality was dark, dotted and slow); the dark edges when aiming; a shader that frames on their way still draw with stays when a setting has it made anew |
| `budget` | room for the back buffers of this output |
| `rain_range` | the ground's fog jumped in the rain |
| `first_person`, `view_angle`, `crowds`, `effects` | what the player's settings ask for |
| `weather` | optional seasonal and weather progression fixes, enabled by `LARP_WEATHER_FIX=1` |
| `rain` | free-roam rain correction, on by default. F10 overrides the launcher choice. Reset restores the profile or launch default. |

### Workers that look on

The engine cuts the work of a frame into some 5,000 jobs of about 20 microseconds, for thirteen workers in two pools. A worker that finds none sleeps at
once, and whoever has a new one wakes it. On a PC both together cost as much as such a job, and half of that is paid by the thread that has the job, often
the one the frame waits for. So a worker looks on for 30 microseconds before it sleeps, and counts as awake meanwhile, so that nobody wakes another one for
what it will find. In a drive through the city 1,069 jobs a frame were found so, and the times asleep went from about 1,350 to 283.
`LARP_PC_JOB_LOOK=<microseconds>[x<workers>]` says how long and how many at once, `0` leaves it as the engine has it; several with commas between them take
turns of ten seconds, and the log tells them apart.

### The longest recording job first

The render thread cuts a frame's draws and dispatches into some fifty jobs and queues them in a ring, in the frame's order; the recording threads take the
oldest. Measured in a drive through the city (583 frames, eight recording threads, 54 ms of recording a frame):

| | |
|---|---|
| the lighting's job takes | 9.6 ms |
| it was begun, after the first one | 3.9 ms |
| all were done | 13.9 ms |
| the lighting was the last one done in | 572 of the 583 |
| the same jobs with the longest first (worked out) | 10.0 ms |
| the least there can be | 9.6 ms |

A thread that comes for a job gets the longest one that can begin now, if it takes at least 3 ms and at least half as long as the rest would keep the other
threads busy. How long each kind takes and when it can begin is measured whenever one is recorded. Half of the threads always keep the ring's order: the engine
hands command memory out in it, and if every thread were in a job ahead of its turn, the first one in the ring could wait for them and they for it. Whoever
records a job of 3 ms or more has a higher priority meanwhile, for the engine's workers stand above its recording threads.

`LARP_PC_JOB_ORDER=0` leaves the engine's order. The log has a line either way ("recording: ..."): when all jobs were done, how long it was until the next
frame's, which one was the last, and the longest ones.

### The lighting in two halves

With the longest job first it is the lighting's job alone that says when a frame is recorded: in a drive through the city it was the last one done in 97 of
100 frames, 10.7 of 11.0 ms, and the next longest takes 6.3. So two threads record it (`engine/halves.rs`).

With the split enabled the engine queues two consecutive jobs. Both threads set up their own contexts. The first records ten steps and leaves
at the start of pass 0x45 (+0x15B4DC1). The second skips those steps and records the rest. The card runs their lists in job order.
The scheduler treats the two parts as separate kinds and takes the first out of the ring before the second.

Pass 0x45 can change a flag at +0x9DD8F64 through the call at +0x15B4E8A. Building table 4 at +0x15B5787 can read that flag. The two
operations now run on the same thread in their original order. The numbers passed to +0x369A50 identify passes. The table bind here goes through +0x52D22E0.

The previous cut at +0x15B62DC repeated more than context setup. On the branch at +0x15B54CC both threads could reach +0x15B5532. Its helper
at +0xFFD5A0 advances the same counter (+0x766B550) and writes the old value at offset 0x20 in a mapped buffer. The new cut puts that branch
entirely on the second thread. It also keeps the light count and context bindings at +0x15B57E3 together with the later dispatches. The wait at
+0x15B64FF only ordered CPU accesses. It could not carry bindings from one context to the other and is no longer needed.

**The job stays whole by default.** With the previous cut, 27 to 30 of 100 pixels of a city view at noon were under a tenth of white, compared
with 9 to 11 in the whole job. The cause of the pixel difference remains unconfirmed. The earlier cut needs the same comparison
and new timings because it moves work to the second thread.

`LARP_PC_JOB_HALVES=0` keeps the job whole, `1` splits it and `turns` alternates every ten seconds. After a start with `1` or `turns`, use
`halves on|off` in a still scene to compare the pictures. The diagnostic switch is due for review by 31 January 2027.

### Dispatches beside the drawing

The engine records some of a frame's dispatches into lists for queues of their own, and the card does them while it draws. Each recording thread has a
second context for such lists. The engine numbers its contexts by the bits of one word, twelve in all: with the render thread's and one for each of
eight threads three are left. `engine/beside.rs` lends them:

* A thread gets one together with a job that needs it, and gives it back when it comes for its next job. What the engine keeps of a pair of contexts is
  written into both when it is lent. A job needs one if the function that records it does; 59 functions are known that do not, and every other is taken for
  one that does.
* As long as nobody has one to spare, a thread takes a job that needs none; if only such jobs are left, it is done for the frame. One context stays with the
  jobs in their order, so that three long ones cannot wait for an earlier one that gets none.
* The engine sends these lists in the order of the frame's jobs, and has a place for each of 64 jobs until its turn comes. A job has to wait for the one 64
  before it, which with the longest job first would be the rule. Here there are 256 places, more than a frame has jobs.
* The turn waits for every job. Where a thread has no second context to say that its job left none of these lists, it says so itself, when the job is
  recorded. (Not earlier: jobs that only draw signal the dispatches and wait for them, and what they do so with is kept in the job's place.)

**Which work.** The engine tells sixteen kinds of dispatches apart (a bit each) and asks wherever it has some of one whether that kind goes beside the
drawing. With one context for each thread all twelve it uses may. With three to lend that is too much: 17 of 78 jobs need one then, among them the lighting,
which has it for 12 of the 16 ms a frame is recorded in; four or five of the eight threads find nothing to do meanwhile. So `beside.rs` knows for every job
which kinds it needs one for (59 functions need none, 12 are known with their kinds, any other always gets one), and these kinds go unless told otherwise:

| Kinds | What | On the card, ms |
|---|---|---|
| 0x40 | the job at `+93CD10` | 0.64 |
| 0x1800 | the job at `+C02530` | 0.32 |
| 0x4000 | the wind on the water, `+1258AD0` | 0.25 |
| 0x2 | general work, `+47DF60` | 0.24 |
| 0x1 | `+C4CE50` | 0.08 |
| 0x400 | the ocean's waves (0.02 in the city, 0.64 at the beach) | |

Of those left out the lighting's (0x4, 0x8, 0x8000) and 0x200 would bring more on the card and cost more in recording than that. The pass that shoots the
lighting's rays had its second context wait for the ray structures (0x40) even when its own rays went with the drawing; its question is ours now. Measured
with the choices taking turns in one run, a frame is shorter by 0.2 to 1.6 ms in the city at noon (of 17 to 20), by 0.8 to 0.9 in the rain at night (of 16
to 20) and by 0.5 to 0.6 at the beach (of 14 to 17).

Work without a kind of its own asks by 0x2, and is recorded by functions in tables. If one of those comes in a job without a second context, its work stays
with the drawing; the log's line says how often. (At their own calls only. Jobs that draw ask the same for the marks they leave for such work, and one of them
told "no" was a mark nobody left: the game stood still.)

`LARP_PC_BESIDE=0` turns it off by the engine's own switch; then all dispatches stand in the lists that draw. `on` takes all kinds, a hexadecimal number
those; several with a `+` between them take turns, a stretch between two reports each (`LARP_PC_RENDER_EVERY=<frames>`). The log's line about recording says
how long threads waited for a context, and the one about lists how many each queue ran.

## The census

`LARP_PC_CENSUS=<file>` (`system/census.rs`) counts every call through every import slot and every request for a service, with who asked, a line
each ten seconds. Of a tour through the city (seven minutes):

| | |
|---|---|
| Places called at all | 659 |
| Services called | 65 of 161, and 40 of those only by the online service's library |
| Decoder and reverb commands | 8,600 and 467 a second |
| Pages mapped | 53,276, all at the start |
| Files opened / read | 81 / 107,368 at the start, 4 reads a second later |
| Clock asked | 593,000 times a second |

## The services

The game reaches the console's services through 161 small functions of its own. Each asked a helper for an object by two identifiers and
called one of its methods. Eighty-odd are replaced at their first instruction by ours. The table in `system/services.rs` lists each
location, the instructions checked there and the replacement. No console library is loaded.

Native also answers the eight named exports of `xgameruntime.dll` locally. The title can import them or ask for the library
by name and look up a function. Startup and shutdown succeed without changing state. `QueryApiImpl` returns the same objects
as the direct helper. An unknown pair leaves its output alone and reports an unsupported request. The direct helper retains
its original failure code and clears the output. `XErrorReport` (feature 19) logs the error code locally and omits the
title's free-form message, which may contain personal information.

The replacement helper checks both the provider and the interface identifier. For the known accessibility pair it returns
the same offline speech object as Normal. It lists no voices. Text and SSML each produce a valid 44-byte WAVE header with
no audio samples, so narration is silent. Closed captions, high contrast and speech recognition remain unimplemented here.

The Game UI pair shares Normal's offline profile card and text entry dialog. The card closes immediately. Text entry runs on a separate
thread. A successful answer includes a final NUL in its UTF-8 byte count. A short buffer leaves the result available to retry. Dismissing
the dialog or cancelling the pending call reports a cancellation. A late answer cannot replace the result of a reused task block.

For title, feature and system queries the helper uses the same game ID, restart path, feature list and console model as the direct calls.
Retail identifiers are fixed. Invite and connectivity registrations return tokens but never signal a change. Game events are dropped locally.
The network reports that it is initialized and offline. The preferred UDP port is 3074. Querying the port opens no socket. The security
information service is unreachable, including certificate checks.

Both persistent storage interfaces and the direct calls use the same path and quota. A short path buffer returns `E_FAIL`.
Space requests complete through the task queue. A request above the remaining quota returns `E_ABORT`.

The display service shares the direct HDR answer and the shell's display deferral handles. The process also keeps the screen
awake during play. The shell refuses URI launches. Photo mode requests the next real picture with the game's own interface,
before the Native panels appear. Scene captures retain the panels. Photo mode
waits up to two seconds for readback. The caller writes a full-size SDR PNG to `<data>/screenshots`. A failed readback,
timeout or file collision leaves the result untouched. Test scene captures keep their own frame schedule.

The helper rejects other pairs and logs each pair of calling locations once.

    the game asks for a service there is none of: +55dce7c, asked at +5a75f9e

**The online service's library is part of the exe** (+0x55EA000 to +0x5640000, with its own HTTP client). It is begun by one call (+0x55EA1B0), whose
answer the game does not look at. That call does nothing here. Everything else in the library checks whether it was begun and says that it was not;
the game takes that as "no service". With it go the calls that made up more than half of the services' traffic.

### Tasks

Native's direct calls in `system/tasks.rs` and the task queue service share Normal's `xasync.rs`. Both use
the same process queue, work and completion ports, monitors, and 0x38-byte blocks. Each port supports
manual, pooled, serialized and immediate dispatch. Composite queues share ports and retain independent lifetimes.

Providers receive a private block. Only the completion callback receives the original block. Status is
published after size, so a caller polling without a callback can reuse its block as soon as it finishes.
Work retains its original call through cancellation and cleanup. A late worker cannot complete a new call
at the same address.

The direct save functions retrieve typed results once. A byte-buffer request cannot consume them.
Cancellation before dispatch prevents a write. Once a direct write takes its turn in the save order,
it reports the write result even if the caller requests cancellation.

### The player

`system/user.rs`. One, signed in from the start, grown up, allowed everything a player may do; no token, because there is no service that
would want one. **Their number must stay 0009000000000001: the saves are filed under it.**

Both user interfaces, the gamertag and the device query share Normal's offline player with the direct calls. A controller can supply
input without an account association. Looking up its owner reports no such user. Online token requests fail locally.

### Saves

Both XGameSave interface IDs use the same store as the direct Native calls. The shared method table
lives in `xgamesave/objects.rs`. The adapters in `system/save_service.rs` use Native's slot handles,
save order, version checks and recovery paths. An update can delete a single part. The last change to a
part wins, and a submitted snapshot stays unchanged if the title edits the update again.

A part's byte count must fit in 32 bits. Enumeration checks the whole selection before delivering the
first match. An asynchronous read keeps its result when the caller needs to retry with a larger buffer.

`system/saves.rs`. The files are those the saves always had, so either way of starting reads the other's:

    <data>/7952987A/saves/0009000000000001/<configuration>/<slot>~<hash of its name>/v<n>/
        manifest   the slot's name, the name to show, the parts' names, each behind its length
        blobs      how many parts
        0, 1, …    the parts, by name

- On opening or listing saves, both runtimes convert older slots with one file per part. They check all parts and the optional display name,
  write a complete first version, then remove only the original files that still match. Native retries conversion on direct reads,
  part listings and partial updates. If conversion fails, the old files stay in place and the update fails.
- A change is written into `v<n+1>.new`, flushed, and renamed as a whole. What the change leaves alone is linked.
- Reading takes the newest whole version. If all versions are broken, Native preserves them as `v<n>.broken` on the next save and starts fresh
  unless an older slot with the same name also exists. In that case it leaves both layouts alone and refuses the write.
- A whole version takes precedence over any older layout. Deleting the slot first moves conflicting old parts to a recoverable `.legacy`
  folder, adding a number if needed. If the move fails, the committed save stays in place.
- Once the new version is in its place and has been looked at, the ones before it go, but for two: the last one, and the one there was when the game
  started. If a whole evening's saves turn out to be of no use, those of the evening before are still there.
- **What somebody else has open** just then is waited for, up to five seconds for one thing the game asks (`system/patience.rs`): a virus scanner or a
  backup looks into every file that is a moment old, and Windows renames no folder as long as anybody has a file of it open.
- **A slot Windows keeps from being read**, all of it or a part, is an error at first and not an empty slot, or the next automatic save would go over it.
  But the game asks for the list of slots before all it does with saves, and reads a part of each; so only the first time: from then on the slot is left
  out until all of it can be read, the others can be played, and nothing is written to one whose names cannot be read.
- A file that leads elsewhere is no save's. One that OneDrive looks after is marked as well, but it is itself.
- Everybody who touches the saves waits for those who asked before, updates under way included.
- 256 MiB in all, 16 MiB in one update.
- Shutdown gives accepted save operations a single eight-second deadline and refuses new disk operations.
  This includes reads, listings and quota queries because they can convert older saves and retire their original files.
  A console close, break or interrupt waits up to three seconds for accepted changes and leaves the queue open if play continues.

### The game and its machine

The title service reports the game ID, machine model, display range, persistent storage drive and offline network state.
The two offline store interfaces use the same add-on list as the direct calls. Only exact product IDs in the configured list
match, ignoring letter case. The game folder's manifest supplies the store ID. Without one, a store ID lookup cannot resolve
the package. Online catalog, account, purchase and update requests report a network error without contacting a service.

The installation monitor counts bytes under the game folder once. The total, installed and launch sizes match. All game chunks
are ready. Installation requests return the same monitor without a download. Uninstall requests leave files intact.
There are no additional packages to mount. Package locale queries use the same language override as the game.

## Memory

`system/memory.rs`, `system/pieces.rs`, `system/streamed.rs`, `system/imports.rs`. The console gives a program pages of four kinds and lets it say which of them show the
same memory. Here all of it is ordinary memory from Windows, and the renderer lays the card's view over it where a draw needs one
(PC_RENDER.md, "Space").

| What | On the console | Here |
|---|---|---|
| The engine's own heaps | one range each | the same, each one piece for the card |
| The heap both processors use | one range, mapped piece by piece | a range of our own, given a piece of 16 MiB wherever the engine's allocator hands something out for the first time |
| The engine's pools of objects | the smaller console: 220 MiB of pages shared by all, put behind whatever part is in use | each has memory of its own, with either console's settings (as on the larger one), and the heaps they are in are as large as there |
| Render targets | aliased pages | the engine's pool with a table of our own; the pictures themselves are the renderer's |
| The frames' data | written combined | the first 120 MiB on the card, the rest ordinary memory with a copy (PC_RENDER.md) |
| Streamed resources | a pool of 64 KiB pages, mapped twice | `streamed.rs` |
| `XMemAlloc` and its like | the console's library | the engine's own heap; what it wants below that, whole pages of 64 KiB, are pieces |

Optional memory queries use `system/xmem.rs`. As in Normal, the working set reports the selected console's title budget and the process's
committed bytes. A transfer to the system reduces the reported standard budget in whole 2 MiB pages. Retail mode has no tools memory.
The engine uses the pools above. Direct requests for console physical pages return false or a null mapping and leave output buffers untouched.

**Memory the card is shown where it lies.** The card writes results the processor reads, and reads what the processor writes with no window around it, in
the middle of the engine's heaps. The renderer opens that memory for it (`Space::show`). Windows can open memory by its address: then it reads the first
byte of every page and writes it back. That is not one step, and what another thread wrote to that byte in between is lost: with twelve threads counting
in the first words of 4096 pages, about 140 of the counts for each time. The engine's heap for small blocks has its books there, one word at every 16 KiB with
the first free block and how many there are. When it lost a step of them, two threads got the same block, and the game crashed some milliseconds later, wherever that
hurt first; that was one start in ten, or in three on a bad day. The other way is by the handle of a section, whose bytes nobody touches; but Windows
(11, build 26300) keeps such a section for good, whatever is closed, even when the process is gone. Every start of the game cost the PC 2 GB until its own next
start: after some 40 of them nothing was left to promise to anybody. (`nothing_stays_behind_when_the_program_ends` sees to that: it starts itself and looks.)

So a piece is opened by its address *when it is new* (`system/pieces.rs`): nobody has it yet, there is nothing in it to lose. It is let go again at once
(`Evict`), and comes into the card's reach as a whole when somebody first wants to see it there (`MakeResident`, which touches nothing). Bytes of two
pieces cannot be opened as one. So no block of the shared heap may cross from one into the next: the engine's allocator can see to that, it does it for
pages of the card's elsewhere.
Memory that came from somewhere else is still opened by its address, no more of it than somebody asks for; the log counts those, and there are none.

**Streamed resources.** The engine asks for a resource's chunks all at once and gives them back when it likes, in pieces if it likes: a chunk
of 64 KiB may come back as 13 parts of 4 KiB and later 3 more. So the pool counts parts, not chunks. What is under 61,442 bytes shares a page with others
of its side (processor or card), everything else gets pages of its own in blocks of a power of two. 256 MiB of what came back stays filled with
what was in it, for it is often asked for again.

- The renderer hears of memory that goes back **before** anybody else can get it (`render::memory_goes`).
- A place a read is still going to rests until the read has landed (`reads::into`).
- When nothing is left the engine asks again next frame. After 16 refusals in a row we wait up to a millisecond for something to come back.

How much the engine aims for (its *budget*) is the console's. A card with less than 10 GiB, or a figure of the player's, lowers it by the same ratio
for every category.

## Files

`system/files.rs`, `reads.rs`, `streams.rs`, `store.rs`. The console had a chip that read, unpacked and put in place, and a service to give it orders.
The engine has one object for that (its "device" for the game's files) and calls it through its functions only. Those functions are ours, so the service is
never asked for.

- **Paths** go through the engine's path translator. The game uses `g:` for its files and `t:` for temporary files.
  Persistent storage gets the highest unused letter from D through Z, excluding those two drives. If none is available,
  the path query fails. The files stay under `storage`, separate from saves. A translated name stays on its original mount.
  Game and temporary names use [Selene0623's path handling](https://github.com/skuza-oss/vodka/pull/4044) from Normal.
  A parent component stops at the mount root. Storage and media reject attempts to go above it. The engine has room
  for 256 UTF-16 units including the terminator. Direct host file calls can use extended paths for longer names.
- **Named file operations** use those same drives. The five existing entry points remain required. Native also
  handles the other 26 path functions from Normal when requested, including directory searches, volume queries,
  moves, C file opens and both C++ `_Fiopen` overloads. An import or a lookup by name selects the same function.
  The film library uses the same resolver for file imports. Mounted names use UTF-8 or UTF-16. Invalid text is rejected.
  Other libraries keep their own functions. Engine reads and packed assets still follow the paths below.
- **Files** stay open once opened. Each reader waits directly for its bytes. Concurrent readers reuse synchronous handles to the same file,
  with at most six spare handles retained per file. When Windows refuses another handle the readers share the original with explicit offsets.
  VODKA Continued, 2026-12-26. Adapted from [relaymlg's Darner PR #1207](https://git.gtahub.st/TrustNo1/Darner/pulls/1207) at [4fa35c61f298b21fb2f7bee75aee009f78431f94](https://git.gtahub.st/TrustNo1/Darner/src/commit/4fa35c61f298b21fb2f7bee75aee009f78431f94).
- **A packed file** (`RDS5`) is a table and blocks. A word of the table says where a block lies, how it is packed, and which bytes of the
  whole it has: not at all, as zlib, or as a texture packed the console's own way, by format. A packed block can only be had whole, and
  the engine never asks for less.
- **Streams** hold reads until the engine submits them. It can poll a completed batch while filling the next one.
  Waiting consumes the completion and leaves new reads in place. Closing a stream cancels reads that have not started,
  waits for active writers and tells the renderer which texture reads were abandoned.
- **Threads**: a quarter of the processor's, 2 to 6. A read has one of three degrees of urgency; the more urgent pays less of what it costs
  (1 : 4 : 16), and whoever has paid least is next. So music does not wait for scenery, and scenery is never forgotten.
- **What fails** because the file cannot be read just then (a drive wakes up, a cable was touched, Windows has no memory for the read) is tried again
  for two seconds, and for ten if the drive has gone. A handle to a drive that went stays dead though the drive is back, so the file is opened anew
  meanwhile, if it is still the same one. Bytes that make no sense are read once more. Then it is said with file and place, and its bytes are
  nought. Whoever waits goes on.
- **A read into a texture** goes to the renderer's memory for it (`render::landing`), which hears when it is there (`render::landed`).

### Textures kept unpacked

Unpacking a texture takes longer than reading it. `<cache>/dstorage/data.bin` and `index.bin` keep them as they are once unpacked, by file (name, size,
time), place and format; both files begin with a sum over the unpacking code, and another sum empties them. The layout is that of the versions
before, so their folders are still good. Data goes first and the entry behind it, each with a sum: a run that ends in the middle costs at most what it
was writing. At most 20 GB (`LARP_DSTORAGE_CACHE_GB`; 0 = none).

## The window

The desktop renderer and separate Play button use the active profile's game display. Standalone play accepts the same choice through
`--launcher-config` or, without a profile, `LARP_DISPLAY`. Use `primary` or a Windows display ID. With no explicit choice the game uses the
last display saved in `game-window.json` beside its settings. An unavailable display falls back to the primary screen. The remembered choice
survives a temporary override or disconnection until the player moves the window.

Windowed play restores the frame inside the monitor's work area. Under Wine only the display is restored. Set `LARP_WINDOW_MEMORY=0`
to disable reading and writing window state for a run. An explicit display still applies. Validation and offline preparation leave the file alone.

`system/window.rs`. The engine makes one window and asks for its messages once a frame, on the same thread. The window is made here: over the whole
screen it is on, or an ordinary one with an edge; Alt+Enter changes that, and it follows to another screen, or to another size of its own, also if that
changed while it was minimised. A wish to close it ends the game. Keys and the mouse go to the input side first.

On the game and preparation windows, key presses no longer start an input method editor (IME) composition.
Only those windows lose their text input context. Other applications and the desktop launcher keep theirs.

Another thread of the engine's ends the game when the first one has not come by for half a minute. Windows holds that thread for as long as a menu of the
window is open or somebody holds its title or an edge. So none of the ways to such a menu opens one, and while the window is moved a timer says for the
thread that it goes on.

Before the game's window there may be a small one, while graphics programs are compiled (PC_RENDER.md, "Pipelines before play"). It stays until the game's
is in front.

## The end

On window close or restart, `system/ending.rs` gives the engine's suspend routines a second to run. If Windows refuses
a worker, shutdown skips those routines and still drains accepted saves, flushes the window position and stops gamepad
output. It then runs any restart request with the new arguments and ends the old process. A direct exit also drains saves.

The game can request suspend notifications, process termination, the exception filter and C runtime exit calls
by name or through imports. They use the same handlers in both cases. An invalid parameter that ends the game
goes into the local crash log before the final save drain. The executable keeps its own thread-local callbacks.

On close or supervised restart under Wine, Native uses the same clean exit as Normal so the driver can save its shader cache.
Native first stops new graphics providers from starting. An initialized Streamline session or a busy FSR or XeSS frame
generator selects immediate termination. This includes setup, outstanding frames and teardown. Windows also uses
immediate termination by default. Set `LARP_CLEAN_EXIT=1` to force clean exit or `0` to force immediate termination.

Clean exit hides this process's windows. A watchdog requests immediate termination after 20 seconds if it can still
run. Set `LARP_CLEAN_EXIT_TIMEOUT_MS` to a delay in milliseconds or `0` to disable it. If the watchdog cannot start,
Native uses immediate termination. Both paths keep the launcher's restart status. When Native starts a new process
directly, the old process still exits immediately to release the save lock before the child's wait expires.
Direct termination requests, crashes and offline preparation are unchanged.

If the card stops answering, what is known of it is written down and the game ends (`render/crash.rs`). The game's own reporter of crashes would send
them away; it is kept and never called.

A crash is written down first; then the same is done as far as it goes, by a thread of its own that is waited for four seconds: whoever crashed may hold
what the others need. When the game has made no progress for half a minute, a thread of the engine's ends it by a crash on purpose (it writes to address
nought at `+0x2215C35` or `+0x2215DA9`). Of such a crash the log says where every thread is (`larp_loader::dump_stacks`).

## Play preferences

Play native and standalone `--launcher-config` use the saved VSync, mip bias, Resizable BAR and overlay theme.
They also use the launcher's async compute and cinematic bar settings. Turning async compute off puts
dispatches on direct queues and keeps their separate fences. Removing cinematic bars affects cutscenes and
the idle camera on the supported build. It leaves the window's aspect ratio alone. Both choices apply at launch.
Full preparation warms learned pipelines unless lazy pipelines are enabled. Standalone `--warmup-learned`
can also request that warmup explicitly. The active profile can override `LARP_ALLOW_TAA_OFF` and, on NVIDIA,
`LARP_SL_REFLEX_LIMIT`, `LARP_SL_REFLEX_SLEEP`, `LARP_SL_REFLEX_MARKERS_OPT`, `LARP_REFLEX_CPU_SLEEP` and
`LARP_REFLEX_WITH_XEFG`. Only `1` opts into Reflex with XeSS frame generation. These choices stay out of validation.

## Threads

Set thread overrides in the active launcher's custom environment or before starting Native. Standalone
`--launcher-config` reads them from the active profile. Profile values take priority over inherited values.
Play and restarts use the same settings. Preparation and validation ignore them.

By default, Windows places the game's threads. Set `LARP_CORES=title` to translate the game's requests for
its fourteen console processors to fourteen physical cores of the fastest class. Native uses only processors
available to the process. If there are too few such cores, more than one processor group, or no usable
topology, Windows keeps its choice. `free` or removing the override restores the default. This option
does not assign Native background workers to cores.

Set `LARP_AUDIO_CORES=primary` to use one available logical processor per selected physical core for
decoder workers and time-critical game threads. With `LARP_CORES=title`, game threads retain their own
translated masks. `LARP_AUDIO_CORES=all` leaves decoder placement to Windows. The default, `fast`, follows
an explicit `LARP_CORES=fast` (also spelled `auto`) or `primary` choice for decoders. Without a choice,
the default leaves decoder workers unbound.
Audio placement is independent of Pro Audio and the decoder priority switch.

On up to 12 available logical processors, Native caps the game's priority
requests at Above Normal (+1). Larger pools have no default cap. Set `LARP_TITLE_PRIORITY_MAX` to an integer
(clamped to −2 through 15) to override either default, or to `off` or `none` to remove the cap. Requests at
Time Critical (15) or above pass through unchanged.

Native normally treats subnormal inputs and results as zero on game threads. Set `LARP_DENORMALS=keep`
to leave each thread's existing floating-point mode alone. Both settings take effect on the next launch.

Windows normally gives a thread a temporary priority boost when it wakes. Native keeps those boosts by
default, even when the game requests that they be disabled. `LARP_PRIORITY_BOOST=title` applies the game's
requests to the main game thread and its workers, including workers created later. Other threads keep their
own policy. `allow` or `0` passes the game's request through to Windows for the whole process. `off` keeps
the default.

The process asks for waits as short as a millisecond, for its own pixels, for full speed behind other windows, and that the screen stays on.

### Wait diagnostics

Set `LARP_CARD_TIMES=1` to include the game's Windows `Sleep` calls in the Native frame log. Remove the
setting or use `0` to disable it. Both Play paths report every 300 frames. Only a direct runtime launch
can change the interval with `LARP_PC_RENDER_EVERY`. The report lists up to twelve sites by elapsed time,
with the longest requested delay and per-frame call counts, sleep time
and short gaps between polls. Offsets are relative to the game image. Calls outside it share a single entry.
The game keeps every wait, including zero-duration yields. This report covers CPU waits.

Set `LARP_AUDIO_TIMING=1` to log queue delay and work time separately for Opus packets (`apu`) and
reverb blocks (`dsp`) on each Native decoder. Both share the same worker threads. XMA voices are excluded.
A thread that submitted either kind of work in the last 100 ms also measures its own game `Sleep` calls
of 1 to 5 ms. This works independently of `LARP_CARD_TIMES`. Each active worker and kind reports on job
completion and each producer on its next submission, at most once every five seconds for up to 60 reports
each. Reports can be dropped if the logger falls behind. A long wait alone does not prove an audio underrun.

## The network

Native shares Normal's loopback rules for Winsock and WinHTTP. The game can connect to this computer on
`127.0.0.0/8` or `::1`. A bind to all interfaces becomes a loopback bind. Localhost and numeric addresses
are valid lookup inputs. External destinations and remote name lookups fail. WinHTTP ignores proxy settings
and cannot follow redirects. The online service still reports offline.

`system/network.rs` applies these rules to imports by number and by name, lookups at runtime and the film library.
The shared handlers are in `crates/larp-hle/src/modules/net/loopback.rs`.

## Layouts of textures

`system/layouts.rs`. The textures in the game's files, and those its processor writes, lie in the order they were made in. The engine asks a library
for that order: which one, how large, where each level begins. That is arithmetic about the game's data (`larp_formats::texture`), answered in the form
the engine reads. The card's own textures have nothing to do with it.

It goes both ways: the game lays rows into a texture (`laid_out`), and takes a level out of one (`taken_out`). It does that when the card has worked out
where the water of a river goes, for whatever swims in it: 64 by 64 texels at a time. (Until 12-23 it was told that there was no such function, and what
swims in a river heard of no current.) The four questions it was never seen to ask have no answer yet; the log says which one if it does.

The phone photo export and both JPEG readers now use the padded spacing of the item's own pixel rows.
The [pitch correction from Aintor](https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/0baee1c63ada3c19d5179c3addf86b0b3f8e9790)
applies only when all three calls match the supported game build. Files and released items keep the original
layout. The separate PNG screenshot service uses its own capture path.

## Films

`system/movies.rs`. A library that comes with the game plays them. It is the processor's code alone. It is mapped beside the program and gets what it
asks for from Windows, its memory from the engine's heap, and its threads from us.

## Input

`crates/hustler-input`. Ten functions of the engine's, one level above the console's library, are ours: they give it one pad, which all pads, keys and
the mouse are together, and the keyboard, all read once as a frame begins. Pads come through XInput, Sony's directly (triggers, light bar, touch pad,
feel). A report to one of those that did not go out is sent again: it may be the one that stops the motors. With several pads all of them play, and
the one used last shakes. Keys and mouse follow `bindings.ini`; where the game can take them as they are (the camera, menus, the map, driving), it gets
them so. F5 to F10 are the program's own keys, and the menu gives them to no action. With the mouse's buttons swapped in Windows they are swapped here.

What the player wrote into `bindings.ini` is theirs. A line that is not understood is left out by itself, and the panel (F10) says which. A file that
cannot be read is played without, never written to, and counts as soon as it can be. Another text takes its place only as a whole and once it is on
disk. "All as it was in the beginning" keeps what was there as `bindings.ini.old`.

## Sound

`crates/hustler-sound`. The engine mixes on the processor and plays through Windows by itself. Three things it had left to hardware are ours, on two or three
threads at the mixer's importance: its waves (XMA2), its streams (Opus), its reverb. The mixer never waits for a decoder; when a voice is about to fall
silent it decodes a frame itself. Every ten seconds the log says how many voices began, and how often something was late.

Steadier sound asks decoder workers and time-critical game threads to register for Windows Pro Audio scheduling
(`LARP_AUDIO_MMCSS=1`). A game thread registers on its own first instruction if raised while suspended, or
when it raises its own priority. Lowering its own priority ends the registration. Changes from another thread
after startup cannot register or unregister it. Registration failure leaves the thread running at its current priority.

Set `LARP_AUDIO_PRIORITY=0` or `off` to leave decoder workers at their usual Windows priority and skip
their Pro Audio registration. Native shares these workers across XMA, Opus and reverb. The override leaves
the game's own audio threads and the queue target unchanged.

Steadier sound also sets the XMA queue target to 150 ms at each voice's decoder rate. Each queue has room for the last whole frame crossing the target.
Without a buffer setting, each voice still holds four frames. The [launch options](../README.md#desktop-launch-options) describe the overrides.

With `LARP_STEREO_AUDIO=1`, Native uses the same shared-mode stereo mix as Normal on the default Windows output. This lets the endpoint's effects,
including its equalizer, process the sound. If the engine rejects the stereo client, normal device recovery still applies. If shared output
becomes unavailable, the mixer keeps time silently and retries every two seconds.

The following optional overrides apply on restart. Invalid or out-of-range values use the same defaults as Normal.

| Variable | Setting |
| --- | --- |
| `LARP_SPATIAL_GAIN_DB` | Overall gain from -24 to 12 dB |
| `LARP_SPATIAL_LFE_DB` | Low-frequency effects gain from -24 to 12 dB |
| `LARP_SPATIAL_BASS_DB` | Bass shelf gain from -12 to 18 dB |
| `LARP_SPATIAL_BASS_HZ` | Shelf frequency from 40 to 500 Hz |
| `LARP_SPATIAL_FRAMES` | Frames per pass from 120 to 4800 |
| `LARP_SPATIAL_LATENCY_MS` | Buffer target from 10 to 200 ms, with room for at least two passes |
| `LARP_SPATIAL_LOG` | Set to 1 for periodic mix diagnostics |

The engine plays on the output Windows names, if that has spatial sound (`endpoint.rs`). If it has none, or another program has it for itself, the others
are tried, each also in plain stereo. The engine looks again only when Windows reports another output, so somebody here tells it to, every two seconds
while there is no sound at all, and when the right output can be had again.

## Local media

Native supplies Normal's Media Foundation source resolver for imported and named calls. It translates file URLs through
the same virtual drives as the engine. Relative names start in the title folder. A parent directory cannot go above
a virtual drive's root. The resolver rejects network schemes, remote file authorities, UNC shares and mapped
network drives before forwarding a URL. Rejected URLs stay out of the Native log.
Byte streams, completion and cancellation use the host resolver. Bink playback uses its own path.

## What nobody has

`system/absent.rs`. A few functions the program names and never needs, or only for tools and reports: the console's library for requests over the
network and AMD's for its upscaler on the console. Each has a stand-in that answers with an error, and the log says
once which was called:

    the game calls <name>, which there is none of

## Memory written after it was given back

`LARP_PC_HEAP_CHECK=1` (`system/heap_check.rs`) sets a trap for a mistake that shows only much later, elsewhere: blocks the game gives back to its main
heap are filled with a pattern and kept for a while. One that is not as it was filled when its time is over was written to by somebody who had no
business there any more; the log says what was written, when, and who had given the block back. It costs some speed.

`LARP_PC_HEAP_CHECK=2` (`system/heap_watch.rs`) is the other trap, one that changes nothing of what the game does: it writes down who took each small
block of the heaps and who gave it back, and looks at a block whenever it changes hands. A free block's first word says where the next free one is; a
single write into a block that was given back therefore breaks the list, and what crashes is whoever comes two blocks later. The watch tells a block
that was written to after it had been given back, one that is given back twice and one that is handed out twice, each with everybody who had to do with
it (`+…` in the game, `ours+…` in our library) and with the block before it. (It found what "Memory the card is shown where it lies" tells: a block that two
threads had though nobody had given it back.) It is for the mistakes that need the memory to be used again at once, which the first trap prevents.
When the program crashes, the report shows the words the registers point at (addresses in the program by their place, which names an object's class),
and with this trap whose the memory is.

## What the launcher reads

When a session has ended, the player's launcher goes through its log and shows which version ran, as which console, how fast it was, where it was held up
and whether the card was lost. It looks for the words of the programs it was made for, so some lines are there for it (`src/session.rs`): the console,
the folder of the saves, the sum of the program's file, the settings and the driver's room for programs at the start, each without a time in front; and
every five seconds how long frames took, how many draws they had and how much of the card's memory is in use, under the name `larp_gpu::host`. Their words
have to stay as they are. Everything else in the log says it in its own.

## VIrage benchmarks

The desktop Benchmark page uses the selected renderer. Prepare shaders for Native before starting.
The hosted helper checks the prepared generation and its packages, then holds the session lock while
[VIrage](https://github.com/VIrage-bench/VIrage/blob/v0.7.3/virage/record.py) starts that generation's
`flint-vi-native.exe` directly. This keeps the game out of the runner's background load figures. A stale generation
requires preparation again. The helper never falls back to Normal.

VIrage uses the Native shader cache and a new data folder with the run's settings. Frame generation is
off. Uncapped runs disable the saved refresh interval too. The runner uses fresh bindings and an
exclusive benchmark mod folder. It skips automatic collection and driver preparation, and a game
restart ends the run. If Native mods are disabled the run stops. Existing runs
without a renderer label were measured on Normal.

Native shares [Normal's session record](https://git.gtahub.st/ClemEsBot1/vodka-continued/commit/15449c1f329a8106851c0be2d878bac516f67a2d)
by skuzadev. During play it samples local memory after the world first appears. Every 900 frames it
passes a summary to a worker. Samples below 3500 MiB or without a usable budget do not count.
After three qualifying intervals with the same settings the worker writes `vram-observed.json`
beside `settings.ini`. Short benchmarks may have no memory result.

The record keeps the Windows budget before caps. Pressure counts frames with less than 768 MiB
free under the effective limit and flags reaching that limit. The launcher uses the last record for
advice only when the renderer, adapter and driver match. Older records belong to Normal. Each
benchmark keeps its own record in its run folder.

## Checks

| | |
|---|---|
| Unit tests | `cargo test -p hustler-pc --lib system::`, `settings::`, `engine::`, `start::`; `cargo test -p hustler-input -p hustler-sound` |
| Input's places against the exe | `HUSTLER_TEST_PROGRAM=<exe>`, `cargo test -p hustler-input program_tests -- --ignored` |
| The table against the exe | `HUSTLER_TEST_PROGRAM=<exe>`, `--ignored the_table_is_the_programs` |
| The program made from the exe | the same, `--ignored the_games_exe_becomes` |
| The saves' files | `HUSTLER_TEST_SAVES=<a copy of a configuration's folder>`, `--ignored the_saves_there_are` |
| The imports against the exe | `HUSTLER_TEST_PROGRAM=<exe>`, `--ignored the_program_asks_for` |
| Descriptors against the engine's own function | the same, `--ignored the_engine_reads_a_word` |
| Every file of the game's | `HUSTLER_TEST_GAME=<its folder>`, `--ignored the_games_own_files` |
| Textures kept by earlier versions | also `HUSTLER_TEST_UNPACKED=<cache>/dstorage`, `--ignored earlier_versions_kept` |
| What is in the program | `cargo tree -p hustler-game`: no `larp-gpu`, `larp-hle`, `larp-shader` |
| In the game | `build_own.sh <branch> <tag>`, `render_run.ps1 -Own -More 'LARP_PC_HEAP_CHECK=1'`, on a copy of the saves |
