# Path tracing: what changed

The version is that of the path tracing. The VODKA it is made on is given with it.

## 0.3.4

VODKA 0.9.2.

- **Dark walls at night no longer drift from one colour to another.** What rare, very bright rays bring is given back evenly to all that lies around. It was averaged over too few frames, and whole walls breathed with it. In the game, on one hotel front, the places that moved most went from 8 to 10 % down to 5 to 6 %, about as much as without path tracing. On a second one they went from 15 % to 7 to 11 %; the game alone has 3 to 5 % there.
- **Shade near lamps gets the light it was missing.** Where a lamp stands close to a wall, what our rays found there was cut far too low before it was kept, and everything that wall lights stayed too dark. Against a reference of thousands of rays, the darkest parts of a lit front had lost 9 % once settled. Now 2 %. No more noise, and light follows as fast as before.
- **The grain of plaster under grazing light is back.** The denoiser is told where the light comes from, so that relief is not taken for noise. A lamp that shines along a wall counted for far too little there. Fine grain on such a wall is now as strong as in the game without path tracing.
- **Walls no longer start from nothing as the camera moves.** Our memory of the light is kept in boxes, small ones near the camera and larger ones farther off. Where the size changed, the new boxes knew nothing and the wall showed dark squares until they had learned. They now take over what the box of the size above or below knew. On a test wall, with the change forced, the darkest tenth stayed at 97 % of its light in the first frame instead of 83 to 88 %.
- **Curtains right under a lamp are lit evenly.** Below a strip light in a hotel room, squares of the cloth were lit by the game and the ones beside them by our rays, with hard steps in between. The rule that leaves a lamp's own shade to the game took the folds of the curtain for one.
- **Trunks with a string of lights around them are lit again.** For our rays the string is one closed shell, a little off the trunk: every ray that left the trunk ran into its inside, and a palm right beside a street lamp stayed dark. The inside of such a shell no longer counts.
- As fast as 0.3.3, in the street at night and by day.

## 0.3.3

VODKA 0.9.2.

- **The game no longer closes itself on the first start of a new version.** The graphics card's driver had to compile the path tracing's shaders within the first picture of the world. Where that took more than half a minute, the game took itself for frozen and quit. They are now made beside the game, from its start; until they are ready the game keeps its own light, and F1 says so.
- **One short freeze on a first start instead of 16 seconds and more.** NVIDIA's driver keeps its shaders by program: in a new folder it knows none. VODKA passes over most of its own shaders while it loads when memory is short, and the first picture then waited for some 300 of them. The ones the first minute in the world draws are now made on the loading screen, under its progress bar. On an RTX 3060 Ti with 16 GB: one freeze of 2.7 s where there were four, of 16.6, 2.6, 4.3 and 3.0 s; the loading takes about 20 s more, that once. The list of shaders comes from the last session: where that one was at night and this one by day, there were two freezes, of 4.9 and 2.0 s. Without path tracing VODKA starts as it always did.
- **Faster in every profile, for the same picture.** To find the colour of what a ray meets was the longest step of all: every material of the game has its own rule, and the card took them all by turns. Rays that met the same material now go side by side, the materials that take long (vehicles, people, painted walls, signs) have a program of their own, and notes for our log that each ray on a car wrote are gone. In a street by day at 1440p DLSS Quality on an RTX 3060 Ti, path tracing alone takes 14.7 ms a frame instead of 18.9 in Normal, 23.3 instead of 29.6 in High, 25.6 instead of 33.3 in Max. At night Normal goes from 18.0 to 14.3 ms and Max from 33.3 to 26.8. With the game around it that is 6 % more FPS in Normal, 9 % in the rain, 10 % in Max. The large program, for DLAA and 4K, has the same change; it was timed on the test scenes only.
- **Coloured spots that came and went at night.** Each vehicle that passed made the whole picture forget the light it had gathered, several times a second in a busy street. Its lamps no longer count for that. In the game, on still grass beside a road: 23 times fewer flickering squares.
- **Windows and water at night have their colours again.** When the game was started at night, everything glass and water mirrored was grey: the list of materials was the one noted by the sun's pass, which does not run at night.
- **Max is faster in DLAA**: 12 to 13 % less time per frame on the test scenes, at 2560x1440 on an RTX 3060 Ti. No pixel gets more rays than it had at 1440p Quality, where that was already the bound. The picture is 0 to 4 % further from the reference than without that bound, about where High is. The standard program and the other profiles are as they were.
- **High and Max trace the paths they promise.** At 1440p Quality there is no room for two or four paths in every pixel, and what was left was rounded down: both traced as many rays as each other. Now what fits is shared between the pixels, others in each frame. Max also takes three lamps a pixel instead of two. On the test scenes Max costs 1.6 to 4 ms more a frame on an RTX 3060 Ti.
- **Dark patches after a change of picture**: when more rays were asked for than fit, the pixels left out learned that no light comes there, and High and Max stayed less exact than Normal for seconds. They now wait for their turn and keep what they knew.
- **A Path tracing tab in F10**, the last one, with what F1 offers: on and off, side by side, profile, picture, restart, what is running. It works with a controller. F1 stays as it was. A run without path tracing has VODKA's own tabs only.
- **Both menus say what becomes of VODKA's settings**: which are forced on, switched off, replaced or better kept off. The tab gives each one's reason and your own value, and those rows carry a "Path tracing" mark in the other tabs of F10.
- **DLSS Quality and Balanced at 4K**, for cards with 12 GB or more. Until now 4K was always DLSS Performance. That stays the recommended one there; on 3440x1440, Quality is now possible too. They use the program that DLAA uses.
- **DLAA takes 627 MB less video memory**: 966 MB for the path tracing instead of 1593, for the same picture. The room kept for sizes that DLAA never had is gone.
- **The shade of trees is path traced.** It was the game's own: one dark patch with its "Soft shadows" on High, as sharp as a knife on Low. Now the rays alone say it: sharp near what casts it, softer the farther up the branch is, as the size of the sun makes it. As much light gets through as in the game's sharpest shade, and it flickers less. Trees so far off that the rays only know them as solid lumps keep the game's shade, and so do people under leaves.
- "Soft shadows" is set to Low, at no cost: on higher values the game's shade is so blurred that it hides light from the rays.
- **What path tracing replaces is set to its lowest value**: the game's own reflections and sun shadows are now on Low, as local light shadows were. In the street, under clouds, in full sun and at night, the picture looked the same. A value you had chosen yourself stays.
- **What these settings cost, measured** on an RTX 3060 Ti (8 GB), DLSS Quality at 1440p, path tracing on. Shadows, reflections and global illumination on Ultra: less than half the FPS, because they overflow the video memory. Every light setting on High: about 20 % slower. VODKA's original values: the same FPS as the pack's.
- **Your own settings or the optimised ones, from the menus**: F1 and F10 can start the game again with those of the pack (**Optimised**), or with yours as you had them (**Your own**), to compare. Path tracing goes over them either way. Each set keeps what you change in it.
- The tab says "High VRAM and RAM usage" for DLAA, and for the pictures at 4K that need as much.
- A little less flicker near lights that few rays find.
- Four more materials (varnished objects, a worn fabric, furry ground) and the boards of road signs have their own colours in reflections. The letters of road signs are still missing there.

## 0.3.0

VODKA 0.9.2. The first version published with its source repository.

- **F1 opens the menu.** It never did when another window had been in front of the game since the start, and the launcher's own window always had been. F1, F2 and F3 no longer reach the game, and F2 and F3 only count with the game in front.
- The programs are now compiled with the optimisations of VODKA's own releases (AVX2, link-time optimisation). Not measured in the game yet.
- The files of NVIDIA, Microsoft and SDL are no longer in the zip. The launcher takes them from the VODKA already installed, or downloads them from their makers with VODKA's own script, which checks them.
- The path tracing no longer stops without a word after 64 rebuilt pipelines in one session.
- For those who tune it: `least` (the softness of the shadows of very small lamps) works again. It had been stuck at 0.004 since version 28, which is now its default: the picture is the same. The shaders are compiled with warnings as errors, so that such a slip cannot hide again.

## 0.2.9

VODKA 0.9.2.

- **Screens and lit ads in reflections**: a mirror, a glossy floor or a window showed the whole sheet of ads, small and repeated, instead of the ad the screen shows. The light those screens throw has the right colours too.
- 81 other materials with moving or shifted pictures, and objects that stand in series, follow the same rule.

## 0.2.8

VODKA 0.9.2.

- **F1 menu**: state, FPS, video memory, keys, profiles, and a restart in another DLSS mode.
- **Squares of noise that flicker under many coloured lights**: each part of the picture remembers which lamps reach it. About a third less flicker on the test scene made for it.
- **Undersides of boats and piers**: the moving light of the waves is back, without random rays.
- **Foam** is lit as foam, no longer as clear water.
- Less grain: flat areas are no longer sharpened, and sharpening starts lower.
- About 1 to 2 ms less for our light in the test interiors.
- The path tracing pauses, and says why, when the upscaler is not DLSS.

## 29 and before

VODKA 0.9.0 and 0.9.1. Not published. Path traced water, materials that follow the game's own rules, vehicles in reflections, guided rays, a memory of the light kept in the scenery, and the first path tracer.
