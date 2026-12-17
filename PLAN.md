# SB4E01 Static Recompilation — Plan

Target: the user's own disc image of the USA release (game ID `SB4E01`, internal name
`SUPER MARIO GALAXY MORE`), stored as WBFS. Everything is written in Rust.

## Goals

1. **Full static recompilation in Rust.** Every PowerPC function in the game's executable is
   translated ahead of time into Rust source, compiled to a native x86-64 binary, and run against a
   Rust reimplementation of the Wii hardware and OS layer. No interpreter or JIT on the hot path.
2. **Native ultrawide.** Any aspect ratio (16:9, 21:9, 32:9, custom) with the 3D view widened
   instead of stretched, the culling widened so nothing pops at the screen edges, and the 2D HUD
   anchored to the screen edges or kept in a centered 16:9 safe area.
3. **Uncapped framerate.** Game logic keeps its native fixed tick (60 Hz); the renderer runs at any
   rate (144, 240, unlimited) by interpolating camera and object transforms between ticks.
4. **Custom launcher** (built in a separate session, in parallel). A Rust launcher dressed in the
   game's own graphics, music and sounds (read from the user's files at run time), with graphics
   and audio settings, input remapping, and game-folder selection. It writes the settings file the
   game runtime reads, then starts the game.

## Left out of the PC port

Two console screens a PC port does not need are removed, through hooks in `game/sb4.cfg`
handled in `game/app/src/removed.rs`:

- **The wrist-strap warning** at boot. The boot scene skips its first three states (fade the
  warning in, wait for a button or 20 seconds, fade it out) and starts in the one that waits
  for the system and then starts the next scene: about a second of black, then the title.
- **The HOME menu.** No binding sends the HOME button, and the game never reads the menu's
  files: its six entries in the game's startup file table (the module
  `ModuleData/HomeButtonMenuWrapperRSO.rso`, `product.sel` to link it, the layout archive
  `HomeButton.arc`, and `SpeakerSe.arc`, `home.csv` and `config.txt` from `HomeButton2/`, about
  730 KB, the table's only entries of "type 0") are skipped. The menu's constructor no longer
  looks them up, the module loader does nothing, and the seven functions the game would reach
  the module through (`HBMCreate`, `HBMInit`, `HBMCalc`, `HBMDraw`, `HBMGetSelectBtnNum`,
  `HBMSetAdjustFlag`, `HBMStartBlackOut`) return 0, which from `HBMGetSelectBtnNum` means
  "closed, back to the game" (the game ignores what `HBMCalc` returns). With no code loaded at
  run time left, a call to an address that has no recompiled function stops the game with an
  error.

## Ground rules

- **Bring your own game.** The repository holds no game code, data, or keys. The tools read the
  user's disc image at build time; generated code and extracted files go in git-ignored folders
  (`extracted/`, `generated/`) and are never published.
- **No embedded console keys.** Wii disc partitions are AES-encrypted. The disc reader takes the
  Wii common key from a file the user supplies (`--common-key`), or takes a folder the user has
  already extracted with Dolphin (`Right-click game → Properties → Filesystem → Extract Entire
  Disc`).
- **The launcher uses only the game's own assets.** Nothing in its look or sound is created,
  generated or a stand-in: it reads the game's pictures, fonts, music and sounds from the user's
  extracted folder at run time, so none of it is stored in the repository. The one exception
  is the button prompts of Xbox, PlayStation and Switch pads, the keyboard and mouse and VR hand
  controllers (see *Button prompts*): they are built in code on the game's own button art and lettered with its font,
  with a few plain drawn marks. No picture file of them exists anywhere.

## Architecture

```
disc image ──► crates/disc ──► extracted/ (main.dol, files/…)
                                   │
main.dol ──► crates/dol ──► crates/ppc (decode) ──► crates/recomp (analyze + emit Rust)
                                                              │
                                                     generated/sb4-game (Rust crate)
                                                              │
launcher ──► settings.toml ──► sb4 runtime binary ◄───────────┘
                                 ├─ crates/runtime  memory, OS threads/alarms, IOS, DVD, NAND saves
                                 ├─ crates/gx       GX command stream → per-frame draw lists
                                 ├─ crates/render   draw lists → Vulkan (ash) in a Win32 window
                                 ├─ crates/audio    the DSP's audio program, high level → WASAPI
                                 ├─ crates/input    Wii Remote + Nunchuk from gamepad/keyboard/mouse
                                 └─ patches/        per-function overrides (ultrawide, frame pacing)
```

| Crate | Job |
|---|---|
| `crates/disc` | WBFS, CISO, WIA, RVZ and ISO containers, Wii partition table, ticket/title-key decryption, 0x8000-byte cluster decryption, file-system table, extraction. WIA and RVZ (Dolphin's formats: bzip2, LZMA, LZMA2, Zstandard or none, and RVZ's junk filler made again from its seed) keep the partitions' data decrypted, so they are read with no key; checked against Dolphin: see *Disc images and the game folder* |
| `crates/dol` | DOL executable loader: text/data sections, BSS, entry point |
| `crates/ppc` | Broadway (Gekko-family) decoder and disassembler: integer, branch, FPU, paired-single, load/store-quantized, system instructions |
| `crates/recomp` | Function discovery, control-flow graphs, jump-table recovery, Rust code generation |
| `crates/runtime` | Big-endian guest memory (MEM1 24 MiB, MEM2 64 MiB, mirrored address ranges), CPU state, hardware registers, OS thread scheduling, interrupts, IOS file and NAND services |
| `crates/gx` | Command stream framing, CP / XF / BP register state, vertex loaders, texture decoders (I4…CMPR, palettes) with a content-hash cache, and per-frame draw lists for the renderer. No GPU code |
| `crates/render` | Vulkan renderer (`ash`) and the game window (plain Win32): uber shaders for transform, lighting, texture coordinate generation and TEV, the embedded framebuffer at a multiple of native resolution, display copies to the window |
| `tools/shaders` | Compiles `crates/render/shaders/*.wgsl` to the SPIR-V the renderer embeds (`cargo run -p sb4-shaders`); its test fails while a compiled shader is stale |
| `crates/audio` | The game's DSP audio program run at a high level (voice decoding, resampling, volume ramps, main and reverb mixes) and sound output through WASAPI |
| `crates/input` | Wii Remote buttons, pointer (mouse or right stick), motion shake, Nunchuk stick |
| `crates/settings` | The settings schema shared by the launcher and the runtime |
| `crates/look` | The launcher's look and its settings screen, drawn with egui from the game's own files: shared by the launcher and the game's settings menu |
| `tools/sb4` | Command-line tool: `info`, `extract`, `disasm`, `analyze`, `recompile` |
| `launcher` | The launcher application |

## How the recompiler works

1. **Load** `main.dol` at its real addresses. (The disc's one relocatable module, the HOME
   menu, is left out.)
2. **Find functions** from the entry point, every `bl` target, address tables in data sections,
   and prologue patterns; split at `blr` and tail calls.
3. **Recover jump tables** behind `bctr` (switch statements) by pattern-matching the bounds check
   and table load.
4. **Identify SDK functions** (OS, GX, VI, AX, DVD, WPAD/KPAD, NAND) by byte signatures with
   relocations masked, so they can be replaced by native Rust implementations.
5. **Emit Rust**: one Rust function per guest function, operating on a `Cpu` context (GPRs, FPRs as
   paired f64 lanes, CR, XER, LR, CTR, GQRs, FPSCR) and guest memory. Direct calls become direct
   Rust calls; indirect calls go through an address → function lookup table. Output is split across
   many files so it compiles in parallel.
6. **Overrides**: any guest function can be replaced by a hand-written Rust function by address
   (SDK calls, memcpy and friends, plus the ultrawide and frame-pacing hooks).

Accuracy notes: single-precision rounding is applied where `frsp`/single ops require it, fused
multiply-add uses `mul_add`, paired-single quantized loads and stores honor the GQR scale and type,
and condition-register, carry and overflow semantics follow the ISA exactly (the overflow-enabled
forms, `addo` and the like, set XER's OV and SO from the operands as they were; the game has
none, but they are no longer a stop). `eciwx` and `ecowx`, which need an external device the
Wii does not have, stop the game with a message if they are ever reached; the game has neither.

## Threads and timing

The Wii has one CPU core. Each guest OS thread runs on its own host thread, but a global CPU lock
lets only one run at a time. Thread switches happen where the guest OS would switch: sleeping,
waking, yielding, message-queue and mutex waits, and alarm/interrupt delivery. Interrupts (video
retrace, alarms, audio DMA, GPU draw-done and token) are raised by host timers and delivered at
function entries and loop back-edges through a single cheap flag check.

**The guest's clock** (`crates/runtime/src/clock.rs`). Everything the game reads as time is told
by one clock, in nanoseconds of guest time: the time base (`mftb`), the decrementer and its
alarms, the display's fields and beam position, the audio DMA and its block counter, the audio
interface's sample counter and Hollywood's timer. The timer thread (`crates/hw/src/timers.rs`)
keeps its deadlines in that time and asks the clock how long the host must wait for each. The
clock runs with the host's, can be stopped (`sb4_hw::set_held`) and can run at another speed
(`sb4_hw::set_speed`, in thousandths). Stopped, no deadline comes due: guest code runs on until
it waits for one (the main loop for the next retrace, within the frame it is in) and then sits in
the scheduler's idle loop; started again, every deadline is exactly as far away as it was, so
there is no jump, nothing to catch up on and no frames in a burst. Only the real-time clock chip
(the date and time of day) follows the host's wall clock. The frame's `due` time for the window's
pacing is worked out from the guest time of the next field as the clock runs at that moment
(none while it stands still).

## Ultrawide

The game draws a 640×456 picture that the console shows at 16:9. Its own code already knows a
"layout width" (812 at 16:9) that the camera aspect, culling and 2D layouts all follow, so the
port widens the game by changing that one number rather than every projection:

- **Layout width.** `hook 80058560 layout_width` returns `2·round(406·A/(16/9))` for aspect A
  (1082 at 21:9, 1624 at 32:9). The camera's projection follows it, so the 3D view widens
  instead of stretching; `hook 801117d0 cull_aspect` widens view-frustum culling to match.
- **2D layouts** (menus and HUD, 608×456 in layout space). The game's own location-adjust
  scale (`0x807e14f4`, `608/812` on the console) becomes `608/W`, so panes keep their shape.
  Panes flagged for location adjust ("anchors") spread to the screen edges; by default
  (HUD "centered 16:9") the top-level anchors are pulled back in by `812/W` so the HUD sits
  where it does at 16:9; HUD "edges" leaves them at the edges
  (`hook 805a7390 pane_matrix`, nw4r `Pane::CalculateMtx`). On top of that, so no menu shows
  through at the sides:
  - Backdrops: pictures made to cover the 16:9 screen (810–832 units wide under an anchor,
    the 26 menu backdrops and cinema bars) are stretched edge to edge, with 0.2% to spare.
    They are known by their own size, so a glow growing through that width is never taken
    for one.
  - Banners: groups with no anchor at all ("You got a Star!", "Welcome to the Galaxy!", "Time's
    up!", the race and countdown texts) are narrowed about the group's position. Pictures get
    their 16:9 shape back; lettering gets the shape the font was made in, which the console
    itself stretches from 4:3 to 16:9. A group of nothing but text is narrowed as a whole, as
    some are animated letter by letter from the group's matrix.
  - An anchor inside an anchor (the pointer's arrows) keeps the console's `608/812`, so the
    two levels together keep the console's shape.
  - Centred HUD: a pane hanging from an anchor docked to the screen is not drawn while it lies
    wholly outside the 16:9 area, where the console's screen edge hides it, so panels parked
    just past that edge do not sit beside it (`hook 805a7690 pane_draw`, nw4r `Pane::Draw`).
    Nothing is cut: a glow or a sliding panel that reaches into the area is drawn whole.
- **Positions shared by the 3D view and the layouts.** The sparkles that go with a HUD pane (a
  star bit reaching its counter) are placed by a constant `812/608` (`0x807e14f8`), which becomes
  `W/608`, and the pointer's starting point by half of 812 (`0x807e1738`), which becomes `W/2`.
  The conversions between framebuffer and layout positions (`hook 80058780 to_screen`,
  `80058840 to_framebuffer`) and the edges kept clear for markers that follow something off the
  screen (`80058590`, `80058670`, `800586c0`) have 812 written into their code and scale with the
  picture instead.
- **Mario's shadow** is drawn into a 160×160-pixel corner of the framebuffer and faded out
  towards its edge by a circle given in layout units, so on a wide screen the circle was too
  narrow and an arm held out (a spin) left a hard-edged piece of shadow beside it. `hook 80064190
  shadow_edge` draws the circle as round in the framebuffer, as it is in the game at 4:3.
- **3D framed to 16:9.** The prologue's story-book page keeps the 16:9 projection for its
  one pass (`hook 8001cf00 set_fovy`), and its sky model is widened by `W/812`, plus a tenth
  for the off-centre camera (`hook 80141060 prologue_init`). Other models drawn to fill the
  16:9 screen are widened across by how much wider the picture is than what they cover, with a
  little to spare: the three screen-wipe models (galaxy, space and cloud wipes; `hook 80454010
  wipe_init`, once at start), the scenario select's sky (`hook 8048d650 scenario_sky`) and the
  heat-shimmer board, which the game re-scales every frame (`hook 80474780 shimmer_board`).
- **Renderer.** The framebuffer becomes a render target scaled separately across and down,
  so its picture has the shape and size the picture has on screen (times the internal
  resolution setting); framebuffer copies are scaled the same way; the picture is
  letterboxed in the window at the chosen aspect, and the pointer maps across it.
- **Aspect.** Settings' "auto" takes the window's shape when it opens; 4:3, 16:10, 16:9, 21:9,
  32:9 and custom are fixed, with bars if the window's shape differs.
- **Narrower than 16:9.** The game has a second layout width of its own, 608, for a console set
  to 4:3. A picture between 4:3 and 16:9 gets a width between the two, evenly (730 at 16:10;
  `layout_width`), and at 608 everything is as that console has it: the location-adjust scale
  is 1, the HUD is at the picture's edges whatever the HUD setting says (there is no 16:9 area
  inside a narrower picture), pictures made to cover a 16:9 screen run past the sides as they
  are, the story-book page and the wipes are framed by the game's own camera, and of the
  port's corrections only the narrowing of lettering and of an anchor inside an anchor is left,
  by 608 over the width, which is nothing at 4:3. Before, such a picture was the 16:9 view
  squeezed. Seen at 4:3 and 16:10 in dumped frames: the title, the file select and the first
  galaxy with its HUD.
- **Never narrower than 4:3** (`sb4_settings::NARROWEST_ASPECT`). A window or screen narrower
  than that (5:4, a screen on its side) or a custom shape such as 9:16 gets the 4:3 picture
  with bars above and below, as the game has no narrower view; before, the 4:3 view was
  squeezed into it. The Display page's preview shows the bars. Seen in a game (14 Dec): a
  720x900 window with the aspect on auto draws a 720x540 picture, the first galaxy's intro
  framed as at 4:3.

## Uncapped framerate

- The game's frame loop still waits for a 60 Hz retrace, driven by a host timer, so game speed and
  physics are unchanged.
- Each game frame is recorded as a list of draws with their register blocks, each draw tagged
  with the display list it came from (`crates/gx`).
- Between game frames the window draws the latest game frame again with its transforms put
  part of the way from the frame before (`crates/render/src/interpolate.rs`), so the picture
  runs one game frame behind the game.
  - The camera's movement between the two frames comes first: each draw that is alone of its
    kind in both frames gives the movement that would take it from one to the other if it stood
    still in the world, and the one shared by the most things (each matrix counted once,
    however many draws use it) is the camera's. Where little stands still, more things may drift
    side by side; a sky, which is drawn around the camera wherever it goes, shows just how the
    camera turned, and what turned exactly so is asked first (`View::shown_by_the_sky`). Without
    that, things that came into view started far off and swept across the picture for a frame.
  - Draws are matched by source (display list, or for immediate draws their index count), state,
    primitive type and first texture; several instances of one source pair with their mutual
    nearest neighbour by position once the camera's movement is taken out. So what stands still
    (a field of flowers, coins, shadows) is matched exactly, however fast the camera goes, and
    particles that are born and die keep their own partners. Models alike, as many as the frame
    before and none much further from the one in its place in the order than from the nearest,
    are paired in order: a few enemies close together swapped arms and heads otherwise, and were
    drawn torn between frames. What is left over is matched
    again without the texture, for animated ones.
  - Not everything moves as most of the scene does. The four movements that the next most things
    share are kept too, and a group of like draws goes with the one that leaves it nearest to
    where it was, then with the drift its own members share. On the title screen the camera's
    movement is the planets' and clouds', while the sparkles Mario leaves hang still in the
    picture: moved with the planets, each was paired with another sparkle, and they flickered.
  - Nearest counts size and turn as well as place: the glow round a rock to break is several
    particles of different sizes at one spot, which took each other's size as one was born or died.
  - Blended: position and normal matrices, the positions and directions of lights that kept their
    colour, and the projection when its type is unchanged. Of the texture matrices, those that
    place a texture by where a surface is or faces (the shine on a Star Bit, light and shadow
    cast on the ground) and those that place a copy of the picture (the world map zooms away as
    one when a level or the Starship is entered). Left as the later frame has them, they ran a
    frame ahead and slid back with the surface sixty times a second: shines flickered, and the
    whole map shook. Those that move a texture over its surface are blended where it moves by up
    to a 32nd of its width (rivers, lava, waterfalls, conveyor belts): further than that it has
    started over, or shows another picture of several on one texture. A projected texture has
    started over when its rows changed by about as much as what they are divided by, the last
    column left out, which is how things are at the world's origin.
  - A draw without a partner (a particle just born), or one that jumps (moved far for its
    distance from the camera, or turned more than about 37°), is taken to stand still in the
    world: it moves with the camera. Unmoved, it would slide against everything round it and
    jump into place at the next game frame.
  - When the camera turns more than 30° in a frame, or most matched draws jump and the camera
    was not already moving that fast the same way, it is a camera cut and nothing is blended.
- Timing: each game frame carries when the console would show it, the next field after the
  game finished it. The window starts towards a game frame as long before that time as 95% of
  the last 120 frames arrived ahead of it, holding one that comes earlier (`window.rs`,
  `start_time`), and the share of the way is the time since that start over the console's time
  between the two frames. The game takes more or less of its 60th of a second over a frame, so
  frames arrive a few milliseconds early or late; started as they arrived, everything that moved
  stopped or skipped by up to 2 ms twenty to thirty times a second. The host's timers are kept
  at 1 ms also while the window is covered or silent, when Windows 11 would go back to 15.6 ms
  and the game's 60 Hz with it (`crates/hw`, `raise_timer_resolution`); the console's fields
  are timed by them. Frames are drawn as fast as they can be, at the frame-rate cap
  (the monitor's refresh rate or a custom number; a frame missed by waking late does not lower
  the rate), or with vsync at the screen's rate: FIFO presentation, each frame waiting until the
  one before is on screen where the GPU offers present wait, and a cap 2% over the refresh
  rate, as some drivers present faster than the screen with vsync on. Vsync at half rate (a
  frame for every second refresh): Vulkan has no swap interval, so each frame waits for
  itself to be on screen (present wait) and is followed by the next no sooner than one refresh
  later, which FIFO presentation then shows at the refresh after that; the cap is 2% over half
  the refresh rate, which alone sets the pace where the GPU has no present wait.
- Framebuffer copies: before the next game frame is drawn, the one before is drawn as the game
  made it (unshown if it was last shown blended, or if the cap kept it from being shown), so
  the next reads the game's own copies; not when the next makes all those copies again before it
  reads them and the framebuffer was cleared (`exact.rs`), as in most frames. Drawing a game frame again reads the copies it read
  the first time: its first copy into a texture goes into a second image kept for that
  texture, and until a drawing has made that copy, its draws read the image as it was.
- Costs on an RTX 5090, from the title screen (150 draws) to the first level (760): 10 to 50 µs
  to blend a frame (the blended blocks, 0.7 MB of them in the level, are written straight into
  the GPU's buffer), 80 to 290 µs to pair one game frame with the next, 0.1 ms to record a
  frame; uncapped frame rates are under *Performance*.

## Performance

Measured with `--frame-log <file>`: one row per window frame (CPU, GPU-timestamp, present and
wait times, what was drawn and uploaded; the theater room's frames too), one per game frame,
GPU memory, working set and CPU use every 250 ms, one row per frame the game thread handed over
(how long it worked, idled and waited for the queue), and a line for whatever took long on any
thread (a disc read, a late timer, a wait for a pipeline, a call into the window system). The
route is scripted: title and file select, the story intro, and a minute of the first level.
Windowed 1920×1080, 21:9, 4× MSAA, uncapped, interpolation on, RTX 5090. Pictures are checked
by dumping every 30th frame (`--dump-frames`, exact and with `--dump-blend 0.5`) and comparing
them pixel by pixel with the build before.

Two things to know before measuring:

- **The driver keeps its compiled shaders by the program's file name.** A copy of the same
  build under a name the driver has not seen compiles every pipeline again on its first run
  (generic ones up to 0.35 s each, a material's up to 0.18 s; the first picture comes after 1.1
  to 2.0 s instead of 0.35 to 0.45 s, and the background threads compile for some ten seconds).
  The same name with other contents, or in another folder, is warm. `pipelines.bin` made no
  difference either way with this driver: a new name with it was as slow, a known name without
  it as fast. So builds are compared under one and the same file name.
- **Dumped frames are not the same from run to run.** The same build gives one of three or
  four sets of pictures (alike up to frame 60, then all a little further on or behind until
  the story's pages bring them together again), depending on how its start-up happened to be
  timed, and under load its later frames come out differently again. A build is compared with
  a run of the build before that gave the same pictures up to there.

- **Pipelines**: made ahead and kept between runs, see *Pipelines made for one material*.
- **Per draw**: the pipeline, textures, dynamic state, push constants and buffers are bound only
  when they change (`Bound`); of the textures and samplers only those that changed are pushed,
  and of the dynamic state only the part that changed (viewport, scissor, culling, depth). A
  texture unit with nothing bound looks nothing up.
- **Materials**: which pipeline a draw's material has is worked out once for a game frame and
  kept while the frame is drawn again between game frames (45 to 60 times in the first level);
  blending changes none of the registers a material is made of.
- **Drawing a game frame again** (unshown, for its framebuffer copies): the display copy is
  skipped. Nothing else can go: in 85% of level frames, the next frame reads a copy made 98% of
  the way through the frame before, before remaking it.
- **Pacing**: see the timing bullet under *Uncapped framerate*. Game frames arrive unevenly
  (12–24 ms apart for 16.7 ms frames), and starting from arrival made the picture speed up and
  stall.
- **Memory**: device memory comes in 64 MiB blocks, and an emptied block goes back to the
  driver (one spare is kept). An image over 32 MiB (render targets at high resolutions) gets a
  block of its own size, so it leaves no holes too small for the next. When a frame uploads more than 16 MiB (HD textures), texture data
  goes into the staging buffer on up to four threads. A frame whose new textures and kept
  geometry need a bigger staging buffer than its slot has finds one already made: the game's
  side asks for it, on a thread of its own, when it sends the frame (the Starship's arrival
  takes 21 MiB, and a buffer that size took the driver 5 ms to make while the frame waited).
  The buffers for kept geometry start at 17 MiB of vertices and 2 MiB of indices, each further
  one twice the one before up to 132 and 16 MiB (the first used to be that big, for the 4 MiB
  the title screen keeps and the 15 MiB the first level does). A staging buffer over 4 MiB is
  let go when no frame has needed that much for ten seconds (host buffers after the level has
  loaded: 106 → 77 MB), besides one over 64 MiB going as soon as frames need a quarter of it.
  The button prompts' lettering keeps only the font sheets it draws from (the game's own or the
  HD pack's, not both for each size).
- **Arriving at the Starship** (the file select's Start to control returned, `--frame-log`, 3440×1440,
  4× MSAA, uncapped): the ship's models and textures (105,000 vertices, 79 textures, 21 MiB with the
  vertices) show up in one game frame. They used to be decoded again in each of the next ten
  frames, until their memory had gone ten frames unchanged (see *Kept geometry*): the game
  missed eight to fourteen frames of its 60 (up to 47 ms apart) and the picture stood still for
  up to 39 ms. Now one game frame is late (about 30 ms) and the picture stands still for 12 to
  17 ms, once: that frame decodes the vertices (10 ms, not 20: attributes read a format at a
  time, not a component) and textures (16-bit formats a block row at a time), and the staging
  buffer for them is made before it is drawn. What is left is a game frame that takes two of
  the console's fields. Steady state is unchanged (a 3 ms stream a frame, mostly hashing).
- **Alt-tab**: when the window covers its monitor (borderless or fullscreen), the swapchain is
  made with full-screen exclusive mode disallowed (`VK_EXT_full_screen_exclusive`, where the
  driver has it). The desktop then always composes the game: switching away no longer blacks out
  the screen, minimises the window or remakes the swapchain. Composing costs about 5% of the
  frame rate at 5120×2160. A framed window is left to the driver, because there the flag only
  slows presenting. Fullscreen at the desktop's own mode does not switch modes.
- **Launcher**: frames are given their times from the desktop's refresh, because a driver setting
  can turn vsync off (it drew 5,500 frames a second). Minimised, or with none of its window
  showing (covered by the game's), it checks four times a second instead of drawing; shown beside
  the game (on another monitor, or in what the game's window leaves of the screen) it draws the
  Now playing screen smoothly. See *Ninth pass*.

Before → after, windowed 1920×1080 with the HD pack (3 and 2 runs), and 5120×2160 borderless:

| Scene | avg FPS | peak FPS | 1% low | 0.1% low | CPU per frame |
|---|---|---|---|---|---|
| Title and file select | 752 → 746 | 1057 → 866 | 330 → 366 | 320 → 331 | 152 → 95 µs |
| Story intro | 858 → 836 | 5332 → 5324 | 308 → 299 | 226 → 216 | 200 → 142 µs |
| First level | 450 → 590 | 612 → 608 | 276 → 323 | 187 → 213 | 617 → 336 µs |
| 5K title | 227 → 213 | 351 → 318 | 97 → 95 | 94 → 93 | 175 → 134 µs |
| 5K intro | 207 → 194 | 654 → 605 | 88 → 86 | 70 → 72 | 385 → 329 µs |
| 5K level | 175 → 168 | 196 → 184 | 93 → 90 | 88 → 85 | 825 → 619 µs |

- Without the HD pack the windowed figures move the same way (level 464 → 592 FPS, 1% low
  275 → 317). Windowed at 2.67× scale (a 5K-sized GPU load the desktop does not compose),
  before and after are level: level 174 → 175 FPS.
- The title's peak was one second where frames piled up around a late game frame (40 in one
  game frame, 11 normally); its frame times are now steadier (rms 0.74 → 0.52 ms).
- Pipelines: base compiled 5 in the title and 12 in the intro (2.8 ms) on every run. This was
  measured before the merge with the specialised pipelines, which replaced that scheme (see
  *Pipelines made for one material*).
- Device memory reserved: 256 → 192 MB through the title and intro, with the same 256 MB peak
  in the level; at 2.67× scale, 1040 → 948 MB through the level, peak 1040 → 1034 MB.
  Composing 5K borderless costs the driver about 320 MB more.
- Private bytes in the level: 943 → 884 MB. Uncapped, CPU and GPU time per second hardly
  change, because more frames are drawn; per frame, the CPU does about half the work in the
  level.
- Alt-tab, six switches each: fullscreen used to minimise and remake the swapchain on every
  switch (15–36 ms, gaps up to 99 ms) and now does neither (longest gap 12.3 ms); borderless's
  longest gap went from 22.4 to 12.3 ms.
- Launcher: a full core → 5.6% of one, drawing the monitor's 165 frames a second; minimised,
  3.1% → 0.6%.
- Heavy GPU loads (5K, 2.67× scale) make the game itself miss about 100–200 of its 60 Hz ticks
  on this route, before and after alike: a lead for later. (Followed up below, under what was
  left alone.)

### Second pass (13 December 2026)

The table above was measured before the specialised pipelines were merged, at 21:9. With them the
same route runs several times as fast, and what limits an uncapped frame rate at 1920×1080 is the
render thread's own time per frame, no longer presenting. So this pass went after that time, and
after memory. Windowed 1920×1080, 16:9, 4× MSAA, uncapped, interpolation on, RTX 5090, the scripted
route cut to 112 s (48 s of the level); every build run as `sb4-game.exe`, with a warm driver
cache; two runs each with the HD pack, the range between them in brackets where it matters. The
machine was shared with other work while this was measured: a run was stopped when the HD pack
builder started, and the half seconds in which other programs took 1.5 cores more than usual are
left out (0 to 8% of a run).

Before → after, with the HD pack:

| Scene | avg FPS | 1% low | 0.1% low | render thread per frame | GPU memory | working set |
|---|---|---|---|---|---|---|
| Title and file select | 5095 → 5562 | 1034 → 867 | 447 → 389 | 100 → 68 µs | 553 → 424 MB | 714 → 614 MB |
| Story intro | 4592 → 4638 | 692 → 490 | 353 → 357 | 131 → 94 µs | 618 → 489 MB | 913 → 803 MB |
| First level | 2632 (2578–2686) → 3643 (3633–3653) | 824 → 619 | 476 → 364 | 309 → 190 µs | 618 → 489 MB | 930 → 825 MB |

Without the HD pack (one run each): level 2675 → 3586 FPS, render thread 301 → 190 µs, GPU
memory 490 → 361 MB, working set 666 → 609 MB; title 5379 → 5394 FPS and intro 4746 → 4718, both
held by the graphics card.

- The game thread's time per frame is unchanged (2.1, 2.7 and 3.4 ms in the three scenes), as is
  the graphics card's (150, 170 and 207 µs); the process uses 1.24 → 1.15 cores in the level
  while drawing 38% more frames. Private bytes in the level: 1593 → 1370 MB.
- **The lows are lower, and why:** before, the slowest 1% of frames were the ones in which a game
  frame arrives (pairing, a drawing of the frame before, then the new one: 1.2 ms). After, the
  graphics card is busy 75% of the time in the level instead of 55%, and presenting now and then
  waits a millisecond for it (the slowest 1% present in 1.1 ms on average, 0.09 ms before). Those
  frames are 1.6 ms long: nothing a screen shows, but the figure is lower. The title and the
  intro are at the graphics card's limit already, so their frame rate barely moves.
- What each change did, in the level, one run each on top of the one before: materials worked
  out once per game frame 309 → 237 µs a frame (2632 → 3189 FPS); blending written straight into
  the GPU's buffer, and the commands' block table made once per game frame, → 208 µs (3480);
  only changed descriptors and dynamic state sent → 191 µs (3611); the pairing's maps hashed
  with the fast hash → pairing 387 → 292 µs per game frame (3638, the frame rate within the
  runs' spread); kept geometry's buffers sized to need → GPU memory −129 MB; the prompts'
  lettering keeping only the sheets it draws from → working set −100 MB with the HD pack; a big
  staging buffer let go when idle → host buffers 106 → 77 MB once the level has loaded.
- The table's "after" is the build as it was before two last corrections (the rule for letting
  a staging buffer go, and a change to the pacing that was taken out again, see below); neither
  touches what the table measures.
- Where a frame's 400 µs went in the level before (section timers, 769 draws): materials 66,
  blending 57 and copying the blended blocks 22, presenting 52, binding pipelines 36 (148 a
  frame), framebuffer copies 25 (5 a frame), pushing descriptors 22, push constants 20, dynamic
  state 13, the draw calls 13.5, submitting 12, texture lookups 10. What is left is mostly the
  driver's (presenting, binding, pushing, drawing) and the blending, which is memory traffic:
  660 matrix blocks a frame.
- Pictures (HD pack off, every 30th frame of the route): the exact dumps are the same, 129 of
  129, as the build before's in a run that started alike, and the half-blended ones 128 of 128
  (the build as it is now; steps on the way to it the same, three times over). The build before
  does not give the same pictures twice either (see above; from Peach's letter on they also go
  with how loaded the machine is), and a run that started as no run of the build before did has
  nothing to be compared with. The theater room's pictures cannot be compared so at all: its
  animation goes by the clock, and two runs of one build differ along the sky's moving clouds
  (up to a fifth of the pixels, by a level or two); side by side, before and after look the same.
- The settings menu open over the title (taken while another program used the graphics card, so
  only against each other): 10–15 µs more of the render thread per frame and 30–40 µs more of the
  graphics card's, before and after alike.
- The theater room without a headset (`SB4_VR_PREVIEW`, a room frame per game frame, taken
  beside the same other program): drawing a room frame takes the render thread 0.08–0.10 ms and
  the graphics card 0.04–0.07 ms (97 draws in World 1's room, 125 on the Starship), but making
  it takes 0.39 ms (World 1) to 0.80 ms (Starship), per eye: every model is posed and its
  animations worked out again for each eye. That is the next thing to take up for the headset
  (not measured in one). GPU memory with a room: 746 → 654 MB (Starship), 686 → 557 MB
  (World 1).
- Start-up to the first picture, warm: 0.35–0.46 s, before and after.
- Launcher (the build of the same day, on a copy of the settings): window after 0.7 s, 6% of a
  core at rest and 8% on its pages (165 frames a second), 0.3% minimised, working set 330–380 MB,
  GPU memory 203 MB. Left alone. It draws at the screen's rate also when it is not the window in
  front (5.5% of a core); slowing that would show in its moving sky, so it is the user's call.

**The stall with the background pipeline builder.** Not reproduced: none in 11 runs of 112 s
(20 minutes), where the earlier measurements had one in every run of 140 s. Their logs, read
again, say where it was: at each of the 7 stalls the window thread is between two drawings for
1.04 s (none takes long, none starts), and the game thread stops in two parts of about 0.55 and
0.45 s, each right after it handed a frame over, with exactly one frame made in between. Handing
over ends in posting the window a message. So both threads were held inside the window system
(the game thread in `PostMessageW`, the window thread in one of its own calls into it), not in
the renderer and not in the compiling threads, which only make the frame rate what it is: every
run with a stall drew 4,000 to 4,500 frames a second in a window, the runs without (generic
pipelines, and the build before the merge) 760 to 840. What held the window system is not
known, nor why the same rates went without a stall this time. Ruled out by those logs and
these: the compile threads' priority (the earlier test), the render thread waiting for a
pipeline or building one (noted in the log now; only in the first 1.3 s of a run with a cold
driver cache), the pipeline cache being saved (34–40 ms every 20 s on a compile thread, and no
frame late for it), a late timer, a disc read, the queue. The frame log now also times the
title being set, the frame message being posted, and the window's messages and ticks, so the
next one names its call.

Measured and left alone:

- **The game waiting for the window under a heavy load.** Each game frame costs the window two
  drawings (the frame before as the game made it, for its copies, then the new one part of the
  way), and when the two take longer than a 60th of a second the queue fills and the game waits.
  Drawing the waiting frames once each, as the game made them, until the queue is empty again
  was tried: at the 5K-sized load (2.67× scale, 21:9, 230–430 frames a second, beside another
  program on the graphics card) the game kept 59.0–60.0 of its 60 frames a second without it
  and 59.7–60.0 with it, two runs each that differ more among themselves than the two builds
  do, so it was taken out again. It changes what is shown when, so it wants a case that shows
  the gain first.
- **Blending** (10–50 µs a frame): memory traffic, see above.
- **Framebuffer copies** (5 µs each on the render thread: a resolve, the copy pass, and the
  barriers round them): a resolve could be kept for the next copy when nothing was drawn in
  between. Counted in the third pass: 3.3, 4.0 and 6.0 resolves a frame in the title, the intro
  and the level, of which 0, 0.6 and 1.0 had nothing drawn since the one before; at most one
  resolve a frame to save, so it was left.
- **The texture cache's hashing** on the game thread: every bound texture is hashed once per game
  frame; it was not timed apart, the game thread taking 3.4 of its 16.7 ms in the level.
- **`pipelines.bin`** (28 MB, read and checked at start, written as the game ends when new
  pipelines came): no use with this driver, kept for those whose own cache does less. It only grows while
  the shaders stay the same: the play copy's reached 124 MB, which takes 0.16 s more to start
  with than none (after the third pass's changes to it; 0.35 s before).
- **The settings menu's look** is read at start whether or not the menu is opened, and stays in
  memory, as do the button prompts' pictures and the HD title bar's (104, 103 and 35 MB of
  live heap before the lettering change, which took 100 MB off the working set between the
  first two): reading them at first use instead would make the first F2 wait for the disk.

### Third pass (14 December 2026)

FXAA and SMAA were taken out first (MSAA is the one anti-aliasing setting), then the render thread
again, on the condition that the upscalers lose nothing and keep working. Same set-up as the
second pass: windowed 1920×1080, 16:9, 4× MSAA, uncapped, interpolation on, mailbox presenting, the
HD pack on, an RTX 5090 with resizable BAR, the 112 s route, every build run as `sb4-game.exe` with
a warm driver cache. Each mode's before and after were run one after the other, alternating, the
same hour.

Before → after, average frame rate:

| Upscaler | Title and file select | Story intro | First level | Render thread per frame, level |
|---|---|---|---|---|
| None | 5308 → 5725 | 4238 → 4585 | 3297 → 3604 | 210 → 171 µs |
| FSR 3 | 2816 → 2975 | 2765 → 2893 | 2216 → 2692 | 341 → 261 µs |
| XeSS | 687 → 1244 | 714 → 1262 | 817 → 1250 | 372 → 268 µs |
| DLSS | 989 → 1359 | 969 → 1347 | 1294 → 1298 | 325 → 239 µs |

- Blending the matrices and the frame before for the motion vectors: 60 → 25 µs a frame in the
  level without an upscaler, 114 → 50 µs with one. The 660 matrix blocks of a frame are blended a
  whole block at a time and then the kept rows put back (row by row took 88.7 µs, now 17.9 µs; a
  plain copy of them is 8.0 µs), the same to the bit (a test holds it to the row-by-row way,
  NaNs and infinities included); the picture before, which only the motion vectors read, has
  only the matrices and the transform registers worked out, not the normals and lights.
- The upscalers' per-draw values (the LOD bias, the jitter, the bias taken back for alpha) and
  each draw's test for framebuffer copies are worked out once per picture; their ~18 barrier
  commands a frame went down to 4, and the resolve's and the frame start's are batched too. The
  full-window clear before the final copy is skipped when the picture covers the window.
- Vertex, index and the frame's word buffers go in the card's own memory where the processor
  can write all of it (resizable BAR), read-back buffers in cached memory; `SB4_HOST_MEMORY=system`
  keeps the old placement.
- The interface's motion-vector pipelines (drawing over with alpha takes a second pass with an
  upscaler) are made ahead with the others: on a cold driver cache the first such draw made one
  on the render thread, a quarter of a second.
- The texture log setting is read once, not every frame; one-level textures skip the painted-mip
  pass; the texture decoder writes whole blocks a row at a time in every format (palettes looked up
  once per level; a test holds every format to the texel-by-texel way); the sky's grading for the
  settings menu and the title bar works out its weights once per row and column and grades rows on
  several cores (the same bytes as before, tested).
- The frame counter alone no longer starts the system sampler or the GPU timing: only the full
  overlay shows them. The overlay's pictures go straight into the staging buffer.
- The theater room works out each model's draw matrices once for both eyes: Starship 815 → 731 µs a
  room frame (World 1 358 → 348 µs), the card's time 55 → 39 µs.
- `pipelines.bin` (version 2, version 1 files still read): checked with a fast hash, read and
  written without extra copies, not written again when nothing changed. The compiling threads now
  share one pipeline cache: each had been given all of the file, so with the play copy's 124 MB file
  the threads held 1.3 GB, and reading took 0.18 s more. With it: ready 0.61 → 0.42 s, first
  picture 0.78 → 0.59 s, working set 2244 → 958 MB. Compiling with nothing in the driver's cache
  goes as fast shared as apart (pipelines made by 5/15/30/60 s: about 75/108/129/198 both ways).
- The frame log has three more columns: the upscaler's GPU time, its render-thread time, and the
  wait for the swapchain image.

**Presenting held up with DLSS and XeSS.** Partway through, DLSS in the level fell from 1323 to
1110 frames a second, while the card's time per picture stayed 510 µs. After each game frame arrived,
presenting the next pictures held the render thread up 1.1 to 1.9 ms, and the card sat idle for
it: busy 70% of the time instead of 84%. The trigger was the faster matrix blending (putting the
old loop back brought the frame rate back), not anything it does: the render thread got to
presenting sooner after handing over a frame while the card was still on the one before. XeSS everywhere
and DLSS in the title and the intro were held up the same way already before this pass (XeSS:
40% of the presents over 0.5 ms in the level).
More swapchain images (4 and 5 instead of 3) made it worse. The driver takes Vulkan pictures to a
window through DXGI on NVIDIA's windowed path; a forum report describes the same block in
`vkQueuePresentKHR` there. What helped: with DLSS and XeSS, whose work keeps the card busier
than the render thread (500 to 650 µs a picture against 170 to 260), a picture for the window
waits for the frame before to finish before it is handed over, so the queue holds one frame as
it is presented; never with vsync. Where the card keeps up the wait only costs (no upscaler,
level: 3612 → 2855; FSR 3 to 5%), so it is not done there. Doing it only while presents were
held up was tried and dropped: with XeSS it went off and on again and lost up to a third (and
waiting after handing the frame over, before presenting, made DLSS 13% faster in the level but
XeSS's title and intro a third slower). The XeSS and DLSS rows above are from the build that
waits for every picture, which takes the same path with them; the others from one that never
waits.

- Start-up: unchanged by this pass (ready 0.18 s, first picture 0.33–0.35 s, with no
  `pipelines.bin`). Some builds started 80 ms later, three times in a row each, also builds with
  the same code as a fast one: the time goes before the game opens its window, and follows the
  exe file, not the code: run again from the same copy, a slow one was ready in 0.16 s, not
  0.27 s. It is the first start of a freshly copied exe (most likely Windows checking the new
  file), once per update for a player.
- Validation layer (80 s runs): nothing with no upscaler, XeSS or DLSS. FSR 3 gives 10 warnings
  inside AMD's FidelityFX 3.1.6 shaders (32-bit float storage images written through 16-bit views),
  the kit's own.
- Pictures: with each upscaler, dumped every 600 frames through the title, the intro and into
  the level, all four look right. DLSS in the level is held by the card in both builds.

### Fourth pass (15 December 2026)

The question this time: which upscalers cost speed instead of gaining it. Measured on a Radeon RX
7900 XT with its player's settings: the picture 3424×1346, 4× MSAA without an upscaler, 16×
anisotropic filtering, the HD pack, uncapped, interpolation on, HDR off. The seconds counted are those in
which no other copy of the game ran on the PC, two rounds of 17 for each number, taken in turns.

Before → after, average frame rate (the slowest 1% in brackets):

| Upscaler | Hub | Honeyhop Galaxy | Tall Trunk Galaxy |
|---|---|---|---|
| None | 777 → 797 (323 → 310) | 750 → 785 (236 → 257) | 621 → 648 (249 → 251) |
| FSR, Quality | 175 → 1187 (82 → 372) | 169 → 1207 (82 → 320) | 169 → 1082 (81 → 337) |
| FSR, Performance | 190 → 1422 (90 → 415) | 190 → 1447 (89 → 350) | 190 → 1379 (91 → 397) |
| XeSS, Quality | not upscaling → 951 (303) | not upscaling → 956 (262) | not upscaling → 873 (270) |
| XeSS, Performance | 467 → 1102 (274 → 318) | 460 → 1123 (215 → 281) | 451 → 1081 (243 → 303) |

XeSS at Quality refused the picture's size before, and the small picture was shown stretched (about
1050 a second). What was wrong with each upscaler, and what was done, is under *Upscalers, motion
vectors and Reflex*: FSR ran as FSR 4, XeSS was asked for a size a pixel short, and both make one
and a half pictures for each refresh of the screen now, with the last of them moved for those between.

After, in Honeyhop Galaxy, one round: FSR at Native 804, Balanced 1245, Ultra Performance 1627; XeSS
at Native 707, Balanced 1046, Ultra Performance 1221. With HDR: none 500 → 534, FSR at Quality
152 → 980, XeSS at Quality 782. XeSS at Native is the one mode slower than no upscaler (by a
tenth): it draws as many pixels and adds its own work, as anti-aliasing. DLSS was not run: no card here has it.

- **Pictures between two game frames are recorded once** (`SceneKey`, `KeptScene` in `renderer.rs`).
  Ten or more pictures are drawn between two of the game's frames by the same commands; only the
  words of the blocks put between the frames are others. Recording them took the render thread
  0.65 ms a picture, more than all else it does, and with an upscaler that was what held the frame
  rate. The commands up to where the picture is shown have a command buffer of their own, which is
  handed over again for the next picture drawn alike: the same game frame, blocks, buffers, and
  `epoch`, which moves on with whatever else the commands are made from (pipelines, the render
  target, settings, textures put in place of others). What differs from picture to picture belongs
  in the words, not in push constants (the jitter went there), and what recording leaves behind
  on the renderer has to be in `KeptScene`. The pictures are the same to the byte without an
  upscaler (24 of 24 dumped), and the same on average with FSR. `SB4_KEEP_SCENES=0` records each
  picture; `=dumps` keeps them for dumped frames too, to compare the two.
  With HDR's marks of the game's interface (see *HDR*), a kept scene marks by the number it was
  recorded with, which its picture reads (`Cover::tag`), and empties its frame's coverage first
  each time it is handed over: what it marks moves from picture to picture with the words, and
  the picture before's marks by the same number would count too (they did, a row or three along
  the edges of a title card's sliding bars). A frame that marks its interface after a picture is
  shown keeps no scene, nor does one recorded as the coverage is made or emptied. Tried on 15 Dec
  (the merge of hdr and level-perf-pass): with `SB4_HDR_DEBUG=hud`, `--dump-blend 0.5` and nine
  `SB4_DUMP_STEPS`, Yoshi Star Galaxy's title card dumped with `=dumps` and `=0` is the same
  but for the background's twinkle and the FPS counter; and 60 s of HDR10 with FSR under the
  validation layer, nothing reported.
  No scene is kept while the scene is path traced (see *Path tracing*): each picture's light is
  traced where its camera is, before its draws, so there is nothing alike to hand over.
- **A new game frame's draws are matched with the last one's on a thread of its own**
  (`pairer.rs`), while the frame waits for its turn: it comes 4 ms before it as a rule, and 95% come
  2 ms before. The matching takes 1 to 2 ms, which came between two pictures.
- **A picture waits for its place with the card before it chooses the moment it shows**
  (`Renderer::wait_for_place`), not after: with the recording gone the render thread ran further
  ahead of the card, and pictures were as old as the queue was long. Without these two the
  slowest 1% without an upscaler had gone from 233 to 219 (Honeyhop) and from 322 to 280 (hub).
- Tried and left alone: a third frame in flight, 2 to 6% faster, for a picture more of delay.

**Every mission was visited** for this pass, all 250 of the galaxies' and the eight world maps, with
the player put at up to twelve places of each (`--stage`, `--place`), and the pictures looked
through for faults; what looked wrong was drawn by Dolphin from a recording of the same frame
(`SB4_RECORD`). All of those were the game's own (the magenta Mario of Starshine Beach, the dark box in
HomeCenter, the triangles in Flipsville's sky) but one: the sun's glare shining through planets (see
*Framebuffer reads by the CPU*). That one also had the pointer pick up Star Bits through the ground.

### Fifth pass (15 December 2026, night): path tracing on an RTX 5090

Measured on an RTX 5090 with its player's settings: 5120x2160 windowed, DLSS Performance with Ray
Reconstruction, four bounces, HDR10 (1500 nits, paper white 480), Reflex, interpolation on, along
the route from the title into the Starship (`bench/run.sh`, seconds 40 to 70, the driver's shader
cache warm). Game frames a second, and the card's median time for a picture:

| | Game fps | Card (ms) |
|---|---|---|
| Before | 35.4 | 27.9 |
| Path tracing pass | 58.6 | 16.9 |
| And DLSS's | 58.2 | 17.1 |

`SB4_TRACE_TIMER=1` (new) prints the card's medians for each of the tracer's passes every 240
frames: the trace itself is 13.4 ms of the 17, the bottom-level structures 0.55, the top-level
0.03, Ray Reconstruction 2.35 (`SB4_UPSCALE_TIMER`), the tracer's own denoiser nothing (RR does
it). One bounce is 15.7 ms and two 16.9: the bounces after the first are cheap, the first hit and
its light are what cost.

- **The trace** (`pathtrace.wgsl`): a hit's corners are put through the draw's vertex code only
  where its colour is needed (`transform` skipped for a shadow or occlusion test); paths end by
  Russian roulette from the first bounce on (the survivors weighed up by the chance they had);
  a bounce's shadow rays skip what is not opaque (`RAY_FLAG_CULL_NO_OPAQUE`: no texture stages
  run for alpha-tested leaves and fences under a bounce's dim light); the glow ray only where a
  picture has glowing draws (flag 128) and the see-through test only where it has see-through
  ones (flag 64).
- **The blocky shadows** a player saw on 15 Dec (square steps along every shadow's edge on the
  ground): the shadow ray left a lifted surface into the back faces of its own model near it.
  Back faces within the lift of the ray's start are passed (`shoot_off`, with the triangle's
  size), see-through surfaces let their share of light through (`light_through`), and the lift
  is held to the surface's own size.
- **DLSS** (`upscale.rs`): it ran on every picture even where the others run on one and a half a
  refresh, with the last moved for those between, and every picture copied the render target, its
  depth and its motion into images of its own. DLSS now keeps the others' interval, is given the
  render target, depth and motion as they are (tagged, `TARGET_USAGE`), and only its 16-bit mask
  is a copy. Without path tracing, at the same settings: 508 pictures a second shown before, 735
  after (no upscaler: 1173); the card's median 1.72 ms to 0.43; the same picture (mean
  difference 0.02 of 255, interpolation off). With Ray Reconstruction it no longer runs as
  upscaler and then again as denoiser while the tracer starts: the picture is stretched once
  until the tracer's guides are there. The card is no longer waited on for the frame before while
  path tracing (`card_bound`).
- **Hitches loading levels**: with the driver's cache cold (a new name for the program), turning
  path tracing on had the render thread make four traced pipelines, up to 443 ms each, in one
  1.3 s stop. `make_ahead` now makes the traced copies of the pipelines it makes ahead (and, with
  HDR, the ceiling pass's for draws that add light) on the pipeline thread, and runs again when
  path tracing is turned on. Warm runs had no game frame over 40 ms.
- **The game waits for the drawing, not for the hand-over** (`sb4_hw::set_field_gate`,
  `sb4_render::frames_full`): where drawing fell behind the game (path tracing at 20 frames a
  second), the guest's video field came on time and the game thread then blocked handing its
  frame over, inside a field, while the sound it had queued for that field ran out: the sound
  cut out, or a track played only its start (title to the Starship). Now the video field
  interrupt itself waits, 1 ms at a time and at most 1 s, while the renderer holds as many of
  the game's frames as it takes (`QUEUE`), so the game's time and its sound slow down together.
  At 20 frames a second: 740 buffers the game had not queued in time and 314 silent 20 ms
  windows in a 60 s recording before, 1 and 0 after; at 58 frames a second nothing changes.
  `SB4_FIELD_GATE=off` hands over as before. A buffer the DSP starts that the game did not queue
  (`Dsp::queued`) is played as silence, not as what was left in memory, and the log says how
  many in a row (`[audio] the game queued no sound for ...`).
- **Frame generation**: it starts over (no frame made between a picture and one from long
  before) after a gap of more than 250 ms and when the menu closes, makes no frames while the
  menu is open, and presents without waiting for the screen with FSR's as with DLSS's. While it
  makes none (it failed) the frames between the game's are Starship's again, and its again once
  it does; a minimised window, which has no swapchain, changes neither (it had turned Starship's
  back on for good, so both ran after it was restored). Along the route with path tracing (70 s,
  the window behind others): DLSS's made no picture at all before (2632 shown, all the game's,
  29 game frames a second) and 1583 now (5087 shown for 3504, 49.5 a second); FSR's 3054 (6780 for
  3726, 52.5 a second). Why DLSS's makes one for under half of the game's frames is not known: it
  says nothing keeps it from them (its state's status is clear).
- **The count of frames waiting** (`WAITING` in `window.rs`, read by the field gate) never goes
  below none: it is set to none when drawing fails, while a frame may still be on its way, and a
  count wrapped round would have held every video field for the gate's second.
- **Watching for a hang**: a stop that no guest thread answers names what the drawing thread
  was doing, for how long, and how many of the game's frames were in its queue
  (`watch::drawing_now`).
- **The boot hang** (the game stood still 10 to 85 frames in, the guest in its frame hand-over
  from the store at 0x804be108, the drawing thread waiting for a frame; Windows then closed the
  game as hung): `App::draw_pending` takes the game's frames from the queue, after the one held
  for its turn, until 50 ms have gone (`MESSAGES_EVERY`), and left the rest to their own
  `WM_FRAMES` messages. A call could use a frame's message up and take no frame (it drew the
  held one first and ran out of time, or held the next again); with two left, as many as the
  queue takes, the game waited for room and posted no other message, nothing was held, and the
  window thread waited for messages for good. A drawing thread slow at the start does it: path
  tracing with the driver's shader cache cold (a new build, or a new program name; a pipeline
  compiled on the drawing thread took half a second), or the validation layer. With
  `bench/run.sh` and a program name the driver had not seen, it stopped 3 times in 3 before
  and 0 in 2 after. Now a call that runs out of time with frames left posts another message,
  and the window's loop never waits for messages while a frame is in the queue.
- **The pointer trailing the hand with path tracing** (a player: slow and stuttering at a low
  frame rate): with the card at its limit (17.2 ms a picture, the game at 57 frames a second),
  the field gate let the game run two frames ahead, and a game frame waited 32 ms in the queue:
  52 ms from the game reading the pointer to its picture shown, against 8 without path tracing.
  The game's next field is now held while one frame waits (`GATE_AT` in `crates/render/src/lib.rs`;
  `SB4_FIELD_GATE=2` holds it at two as before, to compare): 35 ms, at the same 57.5 frames a
  second (two runs of each, alternated, the pointer circling: `bench/latency.py`, from the
  game thread's hand-over log). Without path tracing nothing changed (60 frames a second, 8 ms).
  Frame dumps of the pointer jumping across the screen show it there three game frames later,
  with Ray Reconstruction and without: the denoiser does not smear it. What is left is the
  frame rate itself: with three pictures not fitting in a game frame, none are drawn between
  them (`Pace::keep_up`), so the screen shows the game's 57 a second.

### Sixth pass (15 December 2026, evening): the trace in under a third of the time

The same machine, settings and route as the fifth pass (`bench/run.sh`, seconds 40 to 70), the
build before and after run in turns under one program name, the driver's cache warm:

| | Game fps | Card a picture (median, 90th) | Trace | Parts |
|---|---|---|---|---|
| Before (2c7e8e1) | 57.5 | 17.2 ms, 18.2 | 13.43 ms | 0.54 ms |
| After | 60.0 | 7.0 ms, 7.2 | 3.78 ms | 0.32 ms |

(Two runs of each; the second before-run 57.6 and 17.2 ms. The drawing thread waited on the card
for 15.5 ms of each frame before, 0.5 after.) The game now keeps its 60 frames a second with
9.7 ms of the card's time to spare; frame interpolation still gives way (`Pace::keep_up` wants
three pictures to fit in 85% of a game frame, 4.7 ms each, and Ray Reconstruction alone is 2.35).

- **The game's vertex work once a corner** (`cs_scene`, `made`): every time the tracer shaded a
  surface or alpha-tested what a ray met, it ran the draw's vertex code (`transform`: matrices,
  colour channels, eight texture coordinates) for all three corners of the triangle, for every
  ray of every bounce. Run for one corner and used for all three, the trace took 7.0 ms against
  11.1 in the same run (a test, not a picture): a third of its time. Now `cs_scene` runs it once
  for each of the scene's corners (some 232,000 a frame on the route) and keeps the colours, the
  normal and the texture coordinates the draw makes (11 words, and 3 for each coordinate: the
  renderer lays the records out by transform register 0x3F, `Record::made_words`), and
  `stages_color` and `surface` read them, with the corners' places from `corners`. 11.06 ms to
  3.83 in the same run; then taking the corners' places and normals from there too, 3.84 to 3.79.
- **Material code in one place**: NVIDIA's driver puts a function's code at each place it is called,
  so the texture stages were in the shader at every ray that alpha tests (3.8 MB of code, a minute
  to compile). Each function that meets surfaces or shades them is now called from one place, in a
  loop (`shoot_off`, `light_through`, `shares`): 1.35 MB, 9 s to compile, and the trace some 11.1 ms
  (13.4 before, in separate runs). A ray query no longer runs material code while it is open:
  `gather` holds the four nearest surfaces that are not opaque, and the caller alpha tests them
  after it, nearest first, looking along again past them where there were more (`GATHERS`, 16 times
  at most: 64 such surfaces a ray). Kept as calls instead (`DontInline`), the functions lost the
  graphics device at the first level, every time, and were slower up to then.
- **Fused arithmetic**: the path tracer may fuse multiplications and additions (`//#fuse`, see
  `tools/shaders`), as it has one pipeline and no picture to match exactly.
- **The picture is the same**: a test shader that shaded each camera pixel both ways (the code
  before and after) and marked where any of the surface's colour, normal, place, lift, ambient
  light, highlight or motion differed by over 1/1024 marked no pixel in 15 frames from the title
  to the Starship; the same test with every pixel marked lit 52% of the picture (the rest is
  sky and interface, drawn by the raster pass).
- **Where the rest goes** (each left out in turn, timed side by side): the camera's shadow rays
  0.47 ms, the shadow rays of the surfaces paths meet 0.31, the camera's colour and reflections
  next to nothing; the rest is the rays themselves and the shading of the bounces.
- **Development aids**: `SB4_PT_SHADER=<file>` traces with another build of pathtrace.spv,
  `SB4_PT_SHADER_B=<file>` makes a second tracing pipeline of one, and `SB4_PT_CYCLE` (with
  `SB4_TRACE_TIMER=1`) traces each frame in turn one of a list of ways (`0,b0,16384,0x2`: the
  `b` pipeline, a debug value, `x` paths a pixel) and gives each way's medians apart: two ways
  side by side tell a tenth of a millisecond apart, where the same build's time changed by a
  millisecond from one run to the next. `SB4_PT_DEBUG` has five more parts to leave out (8192
  the colour of a path's first surface, 16384 the camera's, 32768 the camera's shadow rays,
  65536 reflections, 131072 what is cut out in the camera's rays). `SB4_PT_PATHS` (1-4) makes
  each pixel's light from around the average of more paths (see below). Scripts and logs:
  `C:\dev\sb4-test\ptlook`.
- **What the time to spare buys** (asked of the user, not made a default): DLSS Quality in place
  of Performance keeps 60 game frames a second (card 11.1 ms a picture, 11.1 at the 90th; trace
  6.5 ms). Two paths a pixel (`SB4_PT_PATHS=2`) cost 2.0 ms (trace 3.78 to 5.78, side by side):
  without a denoiser the speckle of the light from around is clearly less (the difference of
  each pixel from its neighbours 11% less, texture detail included); under Ray Reconstruction a
  still picture is the same (0.03 of 255 darker on average, 0.5% of pixels over 4 apart, where two
  runs of one path are 0.05% apart). Left at one path.

### Seventh pass (15 December 2026, night): the look, the world maps, and what the user saw

Asked for: the card's time to spare spent on a richer picture, in path tracing only and on by
default; then, from the user's play of that build, the world maps' dark lighting, the textures that
looked wrong, frame interpolation going off, and path tracing coming on late.

- **Glows light what is seen, with shadows** (`glow_light`): the game's glows (see `GLOWS`) are
  taken for surfaces that give the light the console adds where it draws them. Each pixel the
  camera sees is lit by one point on one glow, with a shadow ray to it, picked from eight random
  ones (a glowing draw, one of its triangles, a point on it) by the light each would give with
  nothing in the way, and weighed to be right on average (resampled importance sampling). Before,
  the first bounce of each path added the glows it passed through: the same light on average, but
  found by chance, in specks the denoisers smoothed away, and shaded by nothing.
- **Colour at every bounce**: each surface a path meets tints the light it passes on a little
  (35% of its hue, as the first did alone before): a red wall reddens the floor by it.
- **The world maps' dark clouds**: the game's lights from afar go with the camera. They stand in eye
  space up and behind it (100000 units up and as far behind; in the galaxies too, at places like
  (65088, 100000, 76400)), so that what is seen is lit from where it is seen. Their shadow rays went
  on behind the camera, and on a world map, clouds all round it, never in the picture, shaded all
  that was seen: the part of the lights that reached the clouds was none (`SB4_PT_DEBUG=4`), and
  the map came out grey where the game draws it white. Shadow rays toward lights from afar now end
  at the camera's plane (`direct_light`; `SB4_PT_DEBUG=262144` leaves this out). The straight-edged
  dark shapes on the map's sea of clouds went with it: the outlines of its see-through cloud cards,
  shaded darker than what is behind them. What stays is the shadow of what is in the picture: a
  cloud near the camera darkens the sea of clouds below it.
- **The sky's seams** (Yoshi Star Galaxy's flyover, looking up): the same in the raster picture,
  with HD textures off too (`C:\dev\sb4-test\ptlook\ys-seam*.png`): how the game's sky model is drawn,
  not the light. The black bar is the flyover's own letterbox.
  Looked into on 16 December at 3141x1346 (21:9), in raster and with path tracing, HD textures on
  and off, Yoshi Star's flyover and the Starship hub (walked round and under the ship), with the
  draws of a picture skipped or their textures unbound one by one (a development hook, not kept):
  the sky is two draws of one dome (Yoshi Star: 860 vertices in 540 triangles, a draw's 1620
  indices; the hub: draw 11 of the picture, 1548), both textures read in it (unit 0 clamped down,
  repeated across, unit 1 a projected layer: texture generation from the position through a
  matrix, `STQ`, whose `q` is 100000 minus the height, so below zero on all of the dome). Its
  faint straight-edged patches (3 to 4 levels of 255, seen with the contrast raised 4 times) follow
  the dome's own triangle edges and are gone when unit 1 is sampled without its mip levels, so
  they are the level of detail of that layer, which the game paints (see *Painted mip levels*)
  and which here changes from one flat facet of the dome to the next; they do not change with
  anisotropy 1 against 16, multisampling 1 against 4, or HD textures. The wedges of the dome
  also each have their own texture coordinates for unit 0 (the same place has others in the next
  wedge), which meet only where the texture's clamped edge is one colour. The line in the
  user's picture is the same step, where it is strongest: seen from the ground in Yoshi Star (from
  its start, the top right of a 3424x1346 picture) and in Cloudy Court, a straight line down the
  streaks of cloud, sharper and bluer on one side by up to 16 levels.
  **Mended** (16 December): a sky's layer made from the position picks its mip levels as if the dome
  were round (`as_if_round`, uber.wgsl). How the coordinate changes from pixel to pixel has a part
  that runs along the dome and a part that comes from its flat triangle slanting towards the eye or
  away; the first goes on across an edge and the second jumps there, and is taken away (it needs what
  the coordinate is at the eye, which the vertex shader gives: `Varyings::at_eye`). Only for draws
  with painted mip levels and the eye at their middle. The four skies looked at change nowhere else
  (0 to 0.14 of 255 on average, with the clouds' levels).
- **Frame interpolation goes off with path tracing**: by design (`window.rs`, `Pace::keep_up`):
  frames between take three pictures a game frame, so they need a picture in under 4.7 ms at 60;
  at the user's settings one takes 6.1 ms (the log: "drawing falls behind the game (6.1 ms a
  picture)"), Ray Reconstruction 2.35 of it. DLSS frame generation (*Frame generation*: DLSS,
  with the DLSS upscaler) makes the frames between from two traced ones and was checked with Ray
  Reconstruction on 15 December (6,288 shown for 3,144 drawn).
- **Path tracing comes on late on the first start of a build**: the driver compiles the tracer's
  pipeline once and keeps it (by the program's name): 8.83 s for `cs_trace` alone, the five others
  under a second; the next start takes 0.00 s. The six are now made each in a thread of its own
  (one call made them one after another): 9.71 s to 8.85 s on a cold cache.
- **The yellow box under Yoshi's aiming arrow** (the user's screenshot: Yoshi Star Galaxy, a
  Spiny in Yoshi's mouth, the game's aiming tip on screen): the game draws the line on the ground
  under the arrow as it draws its shadows, a box's faces adding to and taking from the
  framebuffer's alpha so that it is left only where the box meets the ground, then the arrow's
  colour added by that alpha. The pass taking from the alpha is a `shadow_volume`, so it was hidden
  with the shadows, and the colour was added over the whole box. Volumes are now the game's
  shadows only once the first draw after them blended by that alpha into its colour is the
  darkening (`game_shadows`; what is blended by it into alpha alone, as Island Fleet's shadows do
  between their volumes, does not decide); the others are drawn as they are, and the line is back.
  Found by reaching the lesson in a scripted run (scenario 2, `--place` by the egg, a spin, A, the
  stick round the wall, `--point` at the Spiny and B twice; `C:\dev\sb4-test\ptlook\ysrun.sh`).
  The arrow, a solid model, now also casts a traced shadow, as everything in the scene does.
  Checked on the same frames: under the arrow the ground is as raster has it (yellowness 25.3
  against raster's 24.4 and 28.6 before); the route and six levels as before (0.13 to 0.60 apart on
  average, no 64-pixel block more than 3.4 darker but Kachikochi Lava's pulsing sky). A first try,
  ending a run at any other draw blended by that alpha, drew a Luma's round shadow in Island Fleet
  as the game does (a block 20 darker): its shadows multiply that alpha by itself between their
  volumes, in alpha alone.
- **Measured** (the user's settings; before is play7's tracer, `spv\r11.spv`): the look changes cost
  0.51 ms of the trace on the route (3.79 to 4.30, side by side) and 0.27 in Kachikochi Lava; the
  route stays at 60 game frames a second, the card 7.52 ms a picture (7.58 at the 90th). The same
  frames of the route and six levels (`C:\dev\sb4-test\ptlook\look-pictures`): World 1's map went from
  110 to 144 of 255 on average (raster 150; 40 apart from it before, 6 after); Island Fleet 0.4
  brighter; the route, Kachikochi Lava, the haunted labyrinth, the waterfall and Yoshi Star Galaxy's
  start are what they were (0.15 to 0.75 apart on average, as two runs of one build are).

### Eighth pass (16 December 2026): path tracing on an AMD card, and what its player saw

A player on a Radeon RX 7900 XT (3424x1346, FSR Quality, so 2283x898 drawn, four bounces, HDR10):
ledges and characters grainy, shadows that come in late, edges with a second outline beside them.

- **The trace in two, and a new denoiser** (*Path tracing*, "Two kinds of light"). The old denoiser
  told a surface by its distance from the camera, 1% of it a pixel: a ledge or a floor at a slant
  found nothing like itself round it and stayed as traced; shadows were gathered with the light
  from around, over 32 pictures. The card's times, the same view of the Starship, medians:

| | Structures | Trace | Denoiser | Picture | Game fps |
|---|---|---|---|---|---|
| Before | 0.24 ms | 11.5 ms | 2.1 ms | some 16 ms | 50 to 57 |
| After | 0.24 ms | 3.0 + 2.0 ms | 1.0 ms | 8.0 ms | 60 |

  (Structures built to be fast to trace took 0.76 ms more to make and gave back 0.44.) The driver's first compile of the tracer:
  37 s before, 18 after (a busy PC; the parts side by side).
- **Pictures between two traced ones are not traced** (`Upscale::plan`, `Renderer::traces_some`,
  `light_before`): with an upscaler that makes one picture in several, only its own are traced, the
  first shown of each game frame; the others are lit by that light, taken where each surface was
  then (the motion vectors), and moved on from it as ever. Their count is held to the screen's
  refresh rate. Nor is a picture traced that is drawn for the game's copies alone: each had started
  the light's history over. Not with DLSS Ray Reconstruction, which is as it was.
- **The main lights stay the same** (`far_lights`, `main_lights`): the lights that light what the
  game does not were those of the largest lit surface in sight, whichever that was.
- **The upscalers had no depth** (`Renderer::scene_depth`, `fills_depth`): before its interface's
  models and the pointer, the game writes one depth over the whole picture, and the upscaler, run
  where the picture is shown, was given that: the same everywhere. So FSR could not tell what had
  been hidden, and left the outlines of whatever moved behind it, four or five deep, and cut its
  edges into steps (XeSS, which goes by the colours more, showed little of it); DLSS and frame
  generation were given the same. The scene's depth is copied before that draw now (0.03 ms), and
  all of them go by it: the trails are gone with FSR as it comes.
- **The pictures between two upscaled ones** (`moved.wgsl`) had such outlines too: what was hidden
  in the last is told by its depth now, kept for that (`Upscale::keep_depth`): another thing was
  there where the two depths are further apart than the surface's slant explains, over nine pixels
  here and a pixel wider there, and, where this pixel stands still, what was there has moved off.
  Colours are held within those of nine pixels, not four, which had cut the upscaler's smooth
  edges back into steps.
- **All 52 galaxies looked at** (contact sheets, path traced beside raster, in motion), and what
  came of it: the light from around is at least 0.4 of a surface's light in the open and half of
  its own colour (shade came out black, or blue on wood), and up to 0.75 where the game's lights
  reach next to nothing of what is seen (`openness`, counted as it is traced, followed slowly: the
  game lights its caves as if they had no roof); lava and embers, told by their colour
  (`glows_by_color`: next to no blue), are not shaded and light what is near them; what is seen
  through shades a third of what its alpha says and nothing further off than 600 units (thin water
  made a dungeon's floor black), and smoke is shaded half as much as a solid; ropes and ribbons the
  game draws as it goes do not shade themselves (`NOT_BY_ITSELF`: Honeybloom's vine is drawn inside
  out and was black); undersides that lie flat over a surface, culled from above, are passed
  (`is_lid`).
- **A pipeline waited for a minute**: the threads that make pipelines run a step below everything
  else; on a PC busy with other work the drawing thread waited for one of them 62 and 118 seconds.
  They take their turn with it while it waits (`Pool::hurry`).

**What stands just outside the picture.** The game leaves out what its camera does not see (a
sphere round each thing against six planes, at one of eight distances: `80231210`), and what is left
out is not in the traced scene either, so a shadow came and went at the picture's edge with the thing
that cast it. With path tracing on, `hook 80231210 cull_frustum` moves the six planes out by 2000
units (Mario is about 170 tall): nearer than that, a thing is drawn, and moves, though only its shadow
is seen. It changes with the setting while the game runs. `SB4_CULL_MARGIN` sets another distance, 0
the console's.

**Under a roof.** Slimy Spring's cave had a floor as dark as the shade all over: its roof, thousands
of units up, stood between it and the main light, which the game shines as if there were none. One
pixel in 64 now sends a ray to all sides of the main light; where next to none of them see the sky
(`Openness::roofed`), what shades from that light shades the less the further off it is, and not at
all from 1400 units on (`ROOF`): what stands in a cave has its shadow, and the roof none. The crust
on lava (a dark red with no green or blue, `glows_by_color`) is not shaded either, as its bright
cracks were not: Melty Monster's planets had a black patch under each other.

**What the game shows only near the player.** Haunty Halls draws its whole path first, then volumes
into the framebuffer's alpha (as its shadows' are drawn), copies and blurs that alpha, and cuts away all
of the path the volumes do not hold (`cuts_by_alpha`: over the whole picture, blended by the copy,
depth written whatever is there), then draws the rest of the scene. With path tracing on, the volumes
were taken for shadows and left out, as the next darkening by alpha was a shadow's, and the whole path
was seen. They are drawn now; what is cut is lit where it is seen and is met by no other ray
(`trace::CUT_OFF`), so that the part that is not there casts no shadow.
With no volume before the cut nothing of it is seen, and it is not in the traced scene at all: Sweet
Mystery's hidden floor (a Bulb Berry's glow shows it) lies just over its tables, and laid the shadows of
its panels on them as thin streaks.

**Shade, when much of what is seen lies in it.** The shade's least light goes from `LEAST_AROUND` to
`LEAST_AROUND_INSIDE` as the part of the picture the game's lights reach goes from three quarters to a
fifth (`openness.open`; it was from a half to a tenth), and out of doors up to half of the main light
comes round what stands far off (from 1000 to 4000 units, `ROUND_FAR`): the main light's ray finds the
nearest thing in its way and not any, which took no more time that could be measured. Chaos Gravity's
rooms and Flower Highland's cliffs were the darkest against the game's own picture.

**What it comes to** (RX 7900 XT, the player's settings: 3424x1346 in a window, FSR Quality, path
tracing with four bounces, HDR10, a 175 Hz screen; nothing else on the card; two runs each in the hub,
one in Yoshi Star): main 6750e67 showed 60.0 pictures a second, 8.55 ms of the card each, as pictures
between the game's own were off. This shows 175.1, the screen's rate, the game at 60: a traced picture
takes about 7.9 ms (the 90th of a hundred), one made between them 1.0, and from one picture shown to
the next it is 5.7 ms in the middle and 7.1 at the 99th. With FSR's frame generation on, each picture is
traced and the screen gets 120 a second, so it is better left off on such a card. What is left in a
traced picture is mostly rays: 3.0 ms for the light that comes straight and 2.0 for the light from
around, at 2283x898.

### Ninth pass (16 December 2026): starting, restarting, and the Now playing screen

Asked for: the launcher's Now playing screen, which ran at a few frames a second, smooth; the game's
start, from Play to the title, and Restart Game, as fast as they can be, with nothing lost. The
machine was shared with other work (compiles, other helpers' games), so figures come from runs one
after the other on the card alone (`g.sh -x`), 2 to 6 of each, and the spread is said; the
processor was not alone, and a run beside a compile is two to three times slower. `[start]` and
`[closing]` lines in the game's log say when each step came, in milliseconds after the process was
created (the launcher writes its own, `[start] launcher:`, first).

- **Now playing** (`launcher/src/app.rs`, `drawing`): the cause was a deliberate throttle. While a
  game ran and the launcher's window was not the one in front, it drew four times a second, to
  leave the card to the game. But the window is often not covered (another monitor, or the part
  of the screen the game's window leaves), and there it showed the screen at four frames a second.
  Now the launcher asks Windows whether any of its window is seen (`window_in_view`: not
  minimised or on another desktop, and at one of 54 points over it the window on top is its own;
  four times a second at most) and draws smoothly where it is, as it always did in front.
  Beside a running game every frame it draws takes some of the card from the game: hub with path
  tracing, the game's GPU time a frame 14.8 ms alone (14.9, 14.6), 15.4 ms with the launcher at
  175 frames a second (+4.5%), 15.2 ms at 60 (+2.7%). So where a game runs, the frames come an
  even share of the refreshes apart that leaves 60 a second or more (`refreshes_per_frame`: a
  screen of 144 gets 72, 175 gets 87, 120 gets 60). The game's frame rate was 59.9 in all of
  them (that scene is held at 60 by the game's own frames, with 1.3 ms to spare), so the cost shows
  in the card's time, not in the rate there; in a scene that fills the card it is about that share.
  Measured through the launcher starting the game: beside its small window 60.0 frames a second,
  under its big window (covered) 4.3, and minimised only the clock is read. Frames are given their
  times from `DwmGetCompositionTimingInfo` and `request_repaint_after`, not by waiting in
  `DwmFlush`, which does not return while the desktop does not compose (a locked screen; the
  hidden test desktop) and held the launcher's whole window thread: it saw the game end seconds
  late. The launcher also wakes at once when the game ends (a thread waits on the process,
  `wake_when_ended`), where it looked every quarter second behind the game. (The frame rates of
  this bullet were counted with a line per drawn frame in the launcher and a switch back to the old
  behaviour, which were in the working copy only and are not in the repository: they cannot be
  repeated from it. What the repository has is the choice itself, `drawing`, `window_in_view` and
  `refreshes_per_frame`, with tests; the desktop's own composing, a real screen, was not tried
  with the launcher beside a game, only on the hidden desktop.)
- **The start, in order** (warm, FSR and path tracing as played, 3424x1346). Before: arguments
  40, settings 45, game program and boot files 50, console 70, HD pack listed (3,057 files) 80,
  upscaler kit 180, Vulkan device 370, swapchain 840 (its one call to the driver), `pipelines.bin`
  890, renderer 1150, **game code starts 1160**; its first frame at 1500, FSR's upscaler made on
  the drawing thread for it (0.3 s warm, 1.7 s when the driver has not seen the program), **first
  picture 1300 to 3300**; then the game's black screens and loading, 70 frames of real time,
  **the title at 2700 to 4800**. The game's start was the longest wait there is, and it waited
  for nothing but the clock.
- **What was changed.** The game starts as soon as the window's shape is known (`Start`,
  `sb4_render::EarlyStart`, 90 ms), in the middle of the renderer's making; its frames are kept in
  order until the renderer is there (`Late`, passed on by a thread of its own, since a frame may
  wait for the renderer's answer). Its black screens and loading (frames with fewer than 10
  draws; there are 2 to 4) run at 8 times its speed (`sb4_render::boot_fast`, the fast-forward's
  clock; there is no sound to speed); from the first frame that draws something it is at its own
  speed, and the title waits (the clock held) for the renderer, so that nothing a player is to see
  is skipped. A run that must come the same each time (scripted, `--stage`, dumped, traced) starts
  at its own speed. At 8 times the speed the game's start takes more frames (the first title
  frame is 170, not 71: what it waits for, like loading, takes the same real time). FSR's upscaler
  is made on a thread of its own from the device on (`Upscale::warming`, for the sizes the first
  picture has, checked when it is used). The launcher counts the game's files on a thread
  (`State::check`; at Play it waits for it, with 8 threads: 140 to 600 ms before) and lists the
  sound devices on a thread beside its start (`State::list_devices`) and no longer before its
  first picture (0.3 s and more); the list is there before the Settings screen is opened. A
  scripted screenshot waits for the list, so that it shows the same each time.
- **Measured, warm, the game alone, same program, taking turns** (milliseconds after process
  creation): first picture 1639, 1313, 747 before; 1060, 576, 688 after; the title's first
  picture 3040, 2723, 1970 before; 1515, 790, 896 after. **Cold** (the program under a name the
  driver has not seen, no `pipelines.bin`; the first start of a build; 2 each): first picture
  6976, 3943 before; 2583, 2511 after (FSR's 3.3 s of shaders made from nothing now beside the
  start); the title 16471, 5883 before; 5582, 5368 after: the title then waits for the pipelines
  the driver compiles, which the start does not shorten.
- **The title's first seconds ran at half the game's pace, and no longer do.** After the faster
  start the title's opening came at 27 to 29 game frames a second for about 1.5 seconds and took
  2.25 s to reach 60 (game frames after each 250 ms from the title's first picture, the window's
  frame log, alone on the card: 8, 15, 22, 30, 37, 46, 56, 69, 82, 97; at 60 a second it is 15 for
  each). It was not the compiling of pipelines, as first guessed. The cause: the window starts
  drawing towards a game frame as long after its time as nearly all of the latest 120 came
  (`Pace::start_time`, so that the picture moves evenly), and the 170 frames of the start, kept
  until the renderer was there (`Late`) and taken from it long after their time, were among those
  120: every frame after them was held 50 ms (the most there is) before it was drawn, a frame
  waiting for its turn holds the display's next field back (`frames_full`), and the game ran at
  half pace until the 120 had gone by. Now the frames that waited for the renderer have no time
  to be shown at (`Late::hand_over` takes it from them; they are drawn at once, as they were),
  and frames that come while the game runs at another speed than its own (the start's 8 times, or
  a held fast-forward, which did the same on letting go) are not counted (`Pace::start_time`).
  After: 16, 31, 46, 61, 75, 90, 105, 120, 135, 150 (3 runs, the first 4 steps equal in all, 15 to
  16 each step): 60 a second from the first moment, the title's first picture at 197 to 214 ms
  after the first picture.
- **Restart Game** (F2, Restart, Yes; exit code 64, the launcher starts the game again), the
  launcher running it, shutdown to the new first picture, quiet machine: 891, 1075, 923 ms before;
  741, 1145, 720, 783, 959, 1241 after: a median of the same size, since the first picture was
  not the slow part when warm; the title is (above). What moved: the game's own close, from the
  choice to the end of its work (compile threads stopped, `pipelines.bin` written, the card idle,
  the save), 65 ms (130 to 1,190 under load) to 13 ms; the launcher's work before it starts the
  game again, 55 to 85 ms to 25 to 40 (the files are not counted again); seeing the old game end,
  up to a quarter second late, to the process itself; the new game's first picture, 700 ms to
  600. The renderer's objects are not given back one by one at the end any more
  (`Renderer::settle_for_exit`; not where Streamline's DLSS has to be shut down in order, nor in
  a headset) and the process ends with `TerminateProcess` once the save is whole (`before_exit`
  runs beside the pipeline cache's writing): the work of giving the card's memory back goes to
  the system, which takes 95 ms of it in the title and 260 to 430 ms in the hub, where the old end
  took 197 ms in one run and 1,041 in another (2 each: the whole end is no quicker on the
  median, but it no longer grows with what is in the card). Nothing is lost: the save and
  `pipelines.bin` are written before the process ends, the settings by the menu as it closes.
- **The new game starts while the old one is taken apart.** The system's taking of the old
  process apart (the card's memory, the windows) takes 120 ms or more in the title and 120 ms to a
  second in the hub (median 270 there, from the save being whole to the process being gone), and
  the launcher used to wait for it. Now the game raises an event the launcher made
  (`sb4_settings::restart_event_name`, from the launcher's process id; the launcher's thread waits
  on it and the process) once everything is on disk: the save whole (`before_exit`), the pipeline
  cache written, the game held still so that it starts no save (`sb4_hw::hand_over_saves`), and the
  save's storage let go (`nand::release`: its `.in-use` file, which keeps two games out, would
  otherwise be held until the process is gone, and the next game would wait for it in steps of 250
  ms). The launcher then starts the game again at once, not counting the process that is leaving
  (`process_running_besides`); a launcher that does not look for the event sees the process end, as
  before. The window is hidden when the closing begins, so that it is gone from the screen at once.
  Measured in the hub (the F2 menu opened there by a script, path tracing, FSR, HDR; 10 each,
  taking turns, the machine shared with other work, so the tails are long), from the choice to
  the new game's first picture: median 1082 ms, mean 1183, range 823 to 2023 before; median
  878, mean 998, range 730 to 1711 after. The new game's process is created 281 ms after the choice
  (median) before and 89 ms after. In the title the gain is not to be seen (12 each: median 969
  before, 1096 after, created 176 and 80 ms after the choice): a close that takes 100 ms is the
  first part of a start that takes longer while it is going on, as the new process's own start-up
  and the old one's end share the processor and the driver. The cost of the first picture itself
  is the new game's start (below). The game's log of the game that ended is kept beside the new
  one as `game.previous.log` (the first of its `[closing]` lines, and the first `[start]` line of
  the new log, say when by the wall clock, so that the two can be put on one line of time).
- **Where the new game's 650 ms go** (warm, alone on the card; the `[start]` lines): arguments and
  settings 25, the game's files and the console 75, the window's shape known 75 (the game starts
  there), the Vulkan instance 280 (200 ms in the driver's first instance of the program), device 310,
  **the swapchain 590 (280 ms in `vkCreateSwapchainKHR`; the surface's questions before it take
  nothing)**, `pipelines.bin` 630, the rest of the renderer 650, the first picture 675 to 695.
  Tried and left: making an instance on a thread from the program's start and letting go of it (to
  have the driver loaded when the renderer's own is made): the second instance still took 55 ms and
  the first was ready as late as the renderer would have made its own (instance made 277 to 287 ms
  against 277 before), since the window's shape is known only 50 ms after the start. Making the
  renderer's own instance there and passing it on would save at most those 50 ms. The swapchain's
  call is one call to the driver, with nothing in the renderer's set-up after it that does not
  need it, but the 40 ms of reading `pipelines.bin`. The new gpu lines (`Vulkan instance made`,
  `surface asked what it offers`, `swapchain created by the driver`) are there for the next try.
- **The launcher's own start** (hidden desktop, warm): 100 ms of state, 160 for the game's look, 540
  for the window and Vulkan (eframe), 330 to 980 for the sound devices (gone from the way), the
  first update 1,100 ms after it begins; the first picture comes at the end of that. Not changed:
  the look is still read before the window opens, because the window's icon is made from it (a
  window opened with another icon and given this one later would flash the system's), and the
  swapchain (about 250 ms, one call to the driver) is still made before the rest of the window's
  setup, which holds nothing for it to be made beside.
- **`--game-arg <argument>`** gives the game one more argument when the launcher starts it, and the
  launcher's `--nand` is now the game's too (it was only the Game Files screen's).
- **Tests.** The updater's tests (`updates::`) wait up to 4,000 ticks of 10 ms or more for a git
  clone and a build script, and fail with "the update never finished" when the machine is loaded
  with other builds and games (two did, once, while the card was shared); nothing of the updater
  was changed here, and they passed in all of the full runs on a quieter machine (4 runs, 171 to
  172 tests). New: the drawing choice and pacing, `window_in_view`, the files count, the order of
  the frames kept for the renderer (and that they carry no time), the pace not counting
  fast-forwarded frames, the devices listed at the start, the event of a game that is leaving, the
  storage let go of.

## Graphics API

The PC build renders with **Vulkan only**: no Direct3D, OpenGL or Metal path, and no API choice
in the settings. This applies to the game and the launcher.

- **Game renderer** (`crates/render`): Vulkan used directly through `ash`, not through a portability
  layer. GX uses framebuffer logic ops, which wgpu does not expose, and the uncapped framerate
  needs direct control of present modes (immediate / mailbox / FIFO) and frame pacing.
- **Baseline**: Vulkan 1.3 (dynamic rendering, synchronization2), with `logicOp`,
  `dualSrcBlend` and `samplerAnisotropy` required. This machine's driver reports Vulkan 1.4
  (RTX 5090).
- **Shaders**: one "uber" shader pair reads each draw's raw GX registers and decodes them the
  way the hardware does, so every material uses the same shaders and nothing is compiled while
  the game runs (no stutter). Written in WGSL and compiled ahead of time to SPIR-V with `naga`
  (pure Rust) by `tools/shaders`; the `.spv` is checked in next to the source. Pipelines vary
  by blend/logic-op state and primitive type, and are specialised per material in the
  background (see *Pipelines made for one material*).
- **Launcher**: egui drawn through eframe's wgpu renderer restricted to the Vulkan backend
  (`Backends::VULKAN`), so it never falls back to OpenGL or DirectX.
- **MSAA**: with 2×, 4× or 8× (the most the GPU offers up to the setting) the render target is
  multisampled; before a framebuffer copy, the screen or a dumped frame reads it, the region
  read (and a pixel around it) is resolved into single-sample images with a dynamic-rendering
  resolve (colour averaged, depth from sample zero).
- **Picture options** (Graphics page): MSAA is the only anti-aliasing offered (FXAA and SMAA
  were taken out on 14 December 2026, by the user's choice; a settings file that still has
  `post_aa` loads, the word left out), besides an upscaler's own. *Sharpening* (0 to 100) is
  contrast-adaptive sharpening after AMD's CAS, in the present pass, so on the picture shown
  only. It does not touch the framebuffer, so what the game copies back from it is as it was.
  *Internal resolution*: Native (the window's own size), a named size (480p to 4320p: that many
  lines, the width by the picture's shape, which the list shows beside it) or Custom, a multiple
  of the window's set by the Resolution multiple slider under it (the Ultra preset's 2x). *Preset*: Performance,
  Balanced, Quality (what a new settings file has) and Ultra set the internal resolution, MSAA
  (off for Performance, which had FXAA until it was taken out), anisotropic filtering and HD
  textures together; nothing is stored for a preset, the settings that match one show it.
  *Graphics card*: by the name Vulkan gives it; unnamed, or named and not there, a discrete
  card before a built-in one, as before.
- **What the window is sent** (`gpu.rs`, `pick_format`): 8 bits a channel by default
  (`B8G8R8A8_UNORM`), 10 where the settings ask and the surface offers it
  (`A2B10G10R10_UNORM_PACK32`), and with HDR an HDR10 swapchain (the same format with the
  `HDR10_ST2084` colour space: PQ in BT.2020 primaries) or, where the surface offers only
  that, scRGB (`R16G16B16A16_SFLOAT`, `EXTENDED_SRGB_LINEAR`). The HDR colour spaces are listed
  through `VK_EXT_swapchain_colorspace`; `VK_EXT_hdr_metadata`, where the GPU has it, tells the
  screen the peak and paper-white settings. See *HDR*.
- **The present pass** (`shaders/present.wgsl`): the default picture is copied to the window
  with a blit, as before. With HDR, when the picture is sharpened, and to dither a 16-bit
  render target into an 8-bit window, a pass of its own puts it there instead.
- **Vsync** (`off` / `on` / `half`): `half` shows each picture for two refreshes, through
  `VK_KHR_present_wait` and the screen's refresh rate; where either is missing it is the frame
  cap at half the refresh rate (or 30). The wait holds the drawing thread until the picture
  before is on screen, so the processor and the graphics card take turns: that is the point
  of it (even pacing), not a fault.
- **Upscalers and Reflex**: see *Upscalers, motion vectors and Reflex*. An upscaler's kit can
  ask more of Vulkan, and only while it is chosen: XeSS its instance and device extensions and
  features (`VK_EXT_mutable_descriptor_type` and `shaderStorageImageWriteWithoutFormat` among
  them, as `libxess.dll` lists them), FSR the optional compute features its shaders use where
  the card has them (16-bit and 8-bit numbers, `VK_KHR_compute_shader_derivatives`), DLSS the
  instance and device extensions and Vulkan 1.2 and 1.3 features NVIDIA Streamline lists for it
  (`slGetFeatureRequirements`). Each is checked against what the system and card have: one
  that lacks any is drawn without the upscaler; nothing changes with no upscaler. With DLSS the
  swapchain's functions are taken through Streamline's `vkGetDeviceProcAddr` (its present hook);
  the rest of Vulkan is the game's own, through `vulkan-1.dll`.

## HDR

Display, HDR in the settings (`[display] hdr`), where Windows has HDR on for the window's screen
(asked through the display configuration API, `crates/look/src/hdr.rs`; where it has not, the
picture is SDR and the menu says why). Not in a VR headset, whose images are 8-bit.

**Where brightness above paper white comes from.** The game's picture is a display signal:
gamma-encoded colours with white as the top. Every material is held to white by the hardware
(each TEV stage clamps), so no surface is brighter than white, and none is made so here. What
passes white is what the console cuts off: the sums of the game's own blending. The game draws
glows, sparkles, flames, magic and its bloom by adding light to what is already in the
framebuffer, and on the console, as in the 8-bit picture here, the sum stops at white. With
HDR the render target keeps the sum (`renderer.rs`, `Color::Hdr`), and the output pass shows
it, the world and the interface each in its own way (`hdr::Tone`):

- **The world** (the 3D scene, its sky and its effects) is shown by a midpoint: at 1.00 its
  white is HDR's reference white, 203 nits (ITU-R BT.2408), and its middle grey 37; everything
  scales with it. Automatic (0, the default since settings version 4) puts the world's white at
  paper white, as the picture is without HDR: at 1.00 under a 480-nit Windows white the world
  had looked dimmer than its own HUD and than SDR, which is why a player set 2.00 by hand (a
  version 3 file's 1.00 was everyone's default and becomes automatic; any other value stays).
  Its colours are the console's: what is darker than half of white is shown as
  it is, nit for nit. From there up the highlights setting raises luminance smoothly (white by
  a quarter of its strength, so to 1.4 times at the default 40 % and to twice at 100 %) and the
  light the game adds over white goes on up from there, all three channels by the same factor,
  so hue and saturation stay; a screen with little room over the world's white is raised less,
  or not at all. How bright a colour counts as is the larger of its luminance and three
  quarters of its brightest channel (`highlight_key`): by luminance alone a pure red is a fifth
  of white and a pure blue a fourteenth, so lava, fire, magic and blue sparkles were never
  raised and coloured scenes looked as flat as SDR. The shadows setting (`hdr_black_level`, -50
  to 50) bends the world's darks below a tenth of white's light by a power of how deep they
  are (`Tone::toe`): black stays black, the curve meets the rest at the same slope, and 0 is
  the console's. Then the brightest channel is eased into max brightness, the others in
  proportion: nothing is ever brighter than that, by the output code itself.
- **The interface** (the game's HUD, menus, text and fades, and the port's own) is shown as an
  SDR screen shows it, with white at paper white, and never raised.

Raising the whole finished picture was decided against: it brightens the HUD's lettering, white
paper and clouds as much as a sun. The interface is kept apart so that only the world is, and
the highlights setting says how much.

- **The interface's coverage** (`Renderer::hud_kinds`, `fs_cover` in `uber.wgsl`, `cover_at` in
  `present.wgsl`): the game draws each picture in one order, seen in every scene looked at (title,
  file select, the hub, the world map, dark, bright and snowy galaxies, the pause menu): a flat
  backdrop, the world in perspective (with screen effects among it, which are flat but read copies
  of the framebuffer, or blend as no interface does), then its interface, flat. So a flat draw that
  comes after the last of the picture's draws in perspective, writes colour, reads no framebuffer
  copy and blends as the interface does (solid, over by alpha, or added) is the interface; a picture
  with nothing drawn in perspective, nor from a copy of the framebuffer (which shows the world too),
  is all interface (`mark_interface`). The frame's list of draws is known before it is drawn, so
  this is worked out first. Each such draw is drawn a second time writing no colour but how much of
  each pixel it covers (by its alpha, or the light it adds) into a storage buffer, a word for each 2
  by 2 pixels; the most of all draws stays (an atomic maximum, so their order does not matter). Each
  mark carries the number of the picture it is for, above its amount, so a newer picture's always
  wins and an older one's counts for nothing: the buffer is emptied only when it is made and when
  the numbers run out. Each frame in flight has a buffer of its own, free once its slot is, so no
  frame's marks wait for the one before to be shown. The HUD lays panes over the whole screen, all
  but clear, so a quad over all of its viewport, where that shows over at least half the picture
  (`is_pane`, worked out from its corners), is marked half as large, a pixel for each word, its
  edges taken out to whole pixels there; everything else is marked in full, as lines a pixel wide
  and the edges of letters would fall between such pixels. All of it, marking and reading, takes
  about 0.1 ms a picture at 3424 by 1346 on an RX 7900 XT (measured: 468 pictures a second become
  447 in play, 551 become 525 in a fly-in). The output pass mixes the two kinds of light by the most
  of the words its signal was read from (`cover_reach`: one where the picture is shown as large as
  it is; those around it where it is scaled, sharpened, made by an upscaler or has its lines mixed),
  so that the interface's edges are never raised. A transparent margin covers nothing, so there is
  no box of unraised world around a HUD element. Without `fragmentStoresAndAtomics` (no card this
  runs on is known to lack it) or where there is no room for the buffers, a picture with any world
  in it is shown as the world, its interface with it.
  `SB4_HDR_DEBUG=hud` tints the interface magenta; `SB4_HDR_HUD=off` turns the coverage off.

- **The render target** is `R16G16B16A16_UNORM` whose colour channels hold the signal divided
  by 8 (`hdr::HEADROOM`; alpha is not divided, the game uses it as data). A normalised format,
  not a float one: sums stop at its top and differences at zero as the console's do
  (subtractive blending, which the game's shadows use, would go negative in a float target and
  darken what is added later), destination alpha stays within 0 to 1, and GX's logic
  operations still apply. A signal of 8 is 97 times paper white through the display's gamma,
  more than any peak over any paper white; 13 bits are left for the range up to white.
- **Blending** (`Builder::build`, `hdr_out_scale`, `outputs` in `uber.wgsl`): a draw writes its
  colour divided by 8, so sums and alpha blends come out as on the console, only without the
  cut at white. A draw whose colour is multiplied by the framebuffer's (source factor
  "destination colour") writes it undivided, the framebuffer's being divided already; where the
  source's colour is the destination's factor, the shader's second blend output gives it
  undivided (`SRC1_COLOR`; that output's alpha is the blending alpha, as before). The one blend
  that cannot be had exactly is a source factor of one minus the destination's colour, which no
  draw seen in the game uses.
- **What may pass white, and what may not** (`Renderer::draw`): a draw that adds its colour to
  the picture (blend factors one and one, or source alpha and one) passes white when it is
  drawn in perspective (light in the 3D scene) or reads a copy of the framebuffer (an effect
  made of the picture itself: the game's bloom). Any other flat draw that adds is the HUD's or
  a screen effect's, and stops at white as on the console: the title's fade to white is
  additive layout panes, and unclipped it was a full-screen flash at the screen's peak
  (measured: 1,000 nits over the whole picture; now 480, paper white). Such a draw is followed
  by a second pass of the same shape that writes a ceiling with the `MIN` blend operation: the
  top of the range where the draw added nothing, white where it added a sixteenth of white or
  more.
- **Framebuffer copies** are kept as 16-bit textures in the same encoding (`copy.wgsl`,
  `copy_gain`): the copy is made of the colour up to white in the copy's format, as the console
  makes it, and what the picture held over white is put back on it (a channel for the colour
  formats, the brightness for the intensity ones; alpha and the two-channel formats, read as
  data, not at all; depth copies are the depth's bytes as ever). A draw that reads such a copy
  runs its TEV stages on the colour up to white and puts the rest back on what it writes
  (`sampled_gain`, `hdr_gain` in `uber.wgsl`), so a picture drawn back from a copy (heat haze,
  the paused screen, a wipe) keeps its highlights. A copy handed back to the game's memory is
  the console's 8 bits.
- **The glow setting** (`hdr_glow`, 100 to 400 %): how much light the light added in the 3D
  scene is (the signal it is drawn with is multiplied by the 2.2th root). 100 %, the default,
  is as the game draws it; more is a taste, not the game's.
- **The output pass** (`present.wgsl`, the arithmetic again in `crates/render/src/hdr.rs`, which
  the tests check): signal to light with gamma 2.2 (a television's; the sRGB curve Windows
  decodes SDR programs with is what makes their blacks grey in HDR), so black is no light at
  all; the saturation setting, which moves colours away from grey at the same luminance as far
  as no channel goes below 0; then the world's and the interface's light as above, mixed by the
  coverage; then BT.2020 and PQ (HDR10), dithered to 10 bits (a step either way, less within
  half a step of black so it adds no light there on average; not past the peak's code), or
  divided by 80 (scRGB, held to the peak too). The metadata the screen is given says the peak as
  both its mastering and content maximum, which is true, the primaries of the signal sent, and
  as the frame average (MaxFALL) the brighter whites, at most what the screen says it sustains
  over the whole picture (DXGI's full-frame luminance, not below 203): told of more, a screen
  that tone-maps dims everything to make room. New brightness settings reach the present pass
  at once but the screen only once they have stayed the same for 250 ms (`METADATA_SETTLE`), and
  kept scenes are recorded again only for a new glow, the one setting recorded into them: a
  slider dragged in the calibration had sent the metadata, and recorded every kept scene again,
  at each step.
- **The interface** (the settings menu, the FPS counter and panel) is drawn into an 8-bit layer
  of its own, as the SDR picture it always was, and laid over the game in the signal's own
  units before the light is worked out: it looks as it does without HDR, dims the game under
  the menu as it does without HDR, and its white is paper white. The title bar of a framed
  window is a window of Windows' own, shown at Windows' SDR brightness, which is what
  "automatic" paper white is, so the two agree unless paper white is set by hand.
- **Settings** (`[display]`): `hdr`; `hdr_signal` (`"hdr10"`, or `"scrgb"` for a screen or driver
  that shows HDR10 wrongly: the same light either way); `hdr_peak` (max brightness: 0,
  automatic, is what the screen says it shows, from DXGI, where its EDID or Windows' HDR
  Calibration app says so; else 200 to 4000 nits); `hdr_paper_white` (0: automatic, as bright
  as Windows shows its own windows on that screen; else 80 to 500 nits); `hdr_midpoint` (10 to
  300 hundredths, 0 automatic); `hdr_highlights` and `hdr_saturation` (0 to 100 %); `hdr_glow`;
  `hdr_black_level` (the shadows, -50 to 50 hundredths). HDR and the
  signal change at the next start (the render target and every pipeline are made for one
  format); the rest changes at once, HDR on or not, and while the game runs, automatic values
  follow Windows and the screen the window is on (asked once a second on a thread of its own).
  A version 2 file's peak of 1000 was written for everyone, never chosen, and becomes automatic.
  What Windows says (peak, full-frame, SDR white) is in the log with what it came to.
- **Calibration** (Display, Calibrate HDR; `settings::draw_calibration`), always there to open,
  its settings always there to change: a panel down the left in four steps, with the game's own
  picture beside it (the settings page is not drawn under it, and nothing dims the picture).
  Each step has Back (Close on the first; the B button too), Reset (that step's settings to
  their defaults) and Next (Done on the last). 1, max brightness: a box at the top of the HDR
  signal (10,000 nits, brighter than any screen) with a star as bright as the setting, which
  cannot be seen while the setting is above what the screen shows, and what Windows says of the
  screen. 2, paper white: a box of the interface's white beside one of Windows' own. 3, shadows:
  five of the game's stars on the world's black, at 0.02 to 0.11 of the signal shown as the world
  is (all seen on a screen that shows the console's darks, the first only just). 4, the world:
  midpoint, highlights, saturation, glow and Compare, which shows the left half of the picture
  as without HDR (all of it as the interface is: white at paper white, nothing over it) beside
  the right half in HDR. The test pictures are patches of the page whose brightness the output
  pass replaces with the levels asked for; Compare is mode bit 14 with patch 1's rectangle, and
  the shadows setting rides in mode bits 16-23, so the push constants stay at 128 bytes, what
  every Vulkan device takes. Where the picture is not in HDR they mean nothing, and the page says why
  instead of what to do with them. In the game the F2 menu opens it over the
  picture; the launcher, whose own window is not HDR, starts the game with `--hdr-calibration`,
  which runs the game silent and deaf under it, not held, so the title screen (sky, clouds, the
  logo, a passing planet; reached by frame 450 with no press) is what it is seen on, and ends
  the program when it is closed. `SB4_CALIBRATION_STEP=<1-4>[c]` opens it on a step (`c`:
  compared).
- **Not done, from the 15 December review** (hypotheses, untested): the upscalers get the HDR
  target as it is, the signal over 8 (DLSS SR told it is not HDR, so it sees white at 0.125;
  Ray Reconstruction told it is, but given a gamma-encoded signal, not light); and frame
  generation is given the finished picture with the HUD in it, no HUD-less or interface buffer.
  Both want a comparison of dumped pictures before anything is changed.
- **10-bit colour without HDR** (`color_depth = "10"`): the render target is the 16-bit one
  with nothing divided, so nothing is rounded to 8 bits between one blend and the next, shown
  through a 10-bit swapchain where the surface offers one (dithered to 8 bits where it does
  not). Off by default: the default picture is the console's bit for bit.
- **Measured** (RX 7900 XT, a screen that says 1000 nits, Windows' SDR white at 240; every 300th
  frame of the title, the file select, the hub and six galaxies, dark (GhostConveyorGalaxy,
  TeresaLabyrinthGalaxy), dim (HoneyBeeVillageGalaxy), bright (WhiteSnowGalaxy,
  CloudGardenGalaxy) and fiery (KachikochiLavaGalaxy), against the same frames with HDR off):
  the brightest value sent was 999 nits; black is 0; the HUD's white is 240 and the world's
  darker colours are the SDR frame's light at 203 (ratio 1.00) and saturation (0.98 to 1.01 of
  it); raised highlights keep theirs (1.00); the title's fade to white is 240 nits; the
  calibration's patches read 10,000, 999, 240, 0 and 0.28 nits. Earlier (RTX 5090, 480 nits SDR
  white; dumped frames are the swapchain image read back, written as 16-bit PNGs marked
  PQ/BT.2020 with a `cICP` chunk), before the world and the interface were told apart: the HDR10 swapchain is `A2B10G10R10_UNORM_PACK32`; the validation layer is silent
  through the title, a level, the menu, the FPS panel and the calibration; with HDR off, 25
  dumped frames from the logos to the file select are the unchanged build's pixel for pixel;
  with HDR on, a file-select frame is the SDR frame's signal to 0.4 to 1.0 of 255 a channel on
  average with no bias (the 10-bit signal's own steps and dither); the calibration's patches
  read 10,000, 999 (set: 1,000), 477 (480) and 0.66 nits; the title's fade to white is 480
  nits over the whole picture; in the first galaxy 0.2 to 3 % of a frame is over paper white
  (the sling stars' trails, Kamek's magic, the volcano's glow), up to the peak.
- **Not seen by eye**: everything above was read from dumped frames. How it looks on an HDR
  screen (whether the highlights suit at 40 %, the calibration's patches) is for the player to
  judge.

## Upscalers, motion vectors and Reflex

**Where it stands (2026-12-15):** AMD FSR 3.1 (the upscaler program reports 3.1.6), Intel
XeSS (SDK 3.0.2, its program reporting 2.0.2) and NVIDIA DLSS super resolution and DLAA
(through NVIDIA Streamline 2.14.16) are bound and run on Vulkan, each from its kit, which
`sb4 build` fetches; the Graphics page offers each where its kit was fetched (DLSS where an
NVIDIA card is there too). AMD FSR 3 frame generation is bound too (*Frame generation* below).
With no upscaler the default picture is drawn as before.

- **What an upscaler is given** (`crates/render/src/upscale.rs`), at the display copy
  (`Command::Present`) of a game picture shown on the window, copied out at the size of the
  copy's region: the picture (after the copy's own filter and gamma), depth (0 near to 1 far,
  as the hardware has it), motion vectors and a mask of where not to trust the pictures before;
  and the picture's jitter, the camera (near, far and vertical field of view, out of the last
  solid perspective draw's projection), the time since the picture before, and whether to
  forget the pictures before. What it makes, the size of the window's picture, is shown as the
  picture is otherwise (the present pass, sharpening included, or a blit).
- **While one is on**: the render target is the window's picture divided by the quality's
  ratio (Native 1, Quality 1.5, Balanced 1.7, Performance 2, Ultra Performance 3), with one
  sample; MSAA is left off, the upscaler being the anti-aliasing. Not in a VR
  headset. What the game copies back from the framebuffer is of the smaller picture, as with a
  lower internal resolution.
  The drawn size is the shown one over the ratio rounded up to whole pixels (`efb_scale`,
  `whole`): XeSS refuses a picture a pixel short of it, and did at most window sizes (1141x449
  for 1712x673), which left the picture only stretched.
- **How often a kit runs** (`Upscale::plan`). A kit's work takes as long as the game's whole
  picture: on a Radeon RX 7900 XT at 3424x1346, FSR 3.1 0.64 ms and XeSS 1.35 ms, where the game
  takes 1.03 ms with 4x MSAA. Uncapped, pictures come several times as often as the screen shows
  one, so a kit makes one and a half for each refresh of the screen, and a picture between two of
  those is the last of them moved to where things are now, by the motion vectors it was drawn with
  (`crates/render/src/moved.rs`, `shaders/moved.wgsl`): the movement of the nearest of the four drawn
  pixels round a shown one, the last picture read there through a Catmull-Rom filter, and the colour
  kept near those drawn now, so what has changed is not a ghost; what has come into sight is told by
  the last picture's depth (eighth pass). That takes
  0.05 ms or less. Motion vectors are from the kit's last picture then, not from the last one shown
  (`Renderer::upscaled_last`), for its own next picture too, and a picture between has no jitter.
  Where each picture is far enough from the one before (a frame cap, vsync, interpolation off) the
  kit makes them all, as it does while frames are dumped; `SB4_UPSCALE_EVERY=<n>` has every nth
  picture go through it whatever the time. DLSS makes every picture: this has not been tried with it.
- **FSR's version**: FidelityFX takes the newest upscaler the card can run unless asked for
  another, which on recent Radeons is FSR 4, a network: 3.9 ms a picture on an RX 7900 XT (the game
  fell from 663 to 178 frames a second). It is asked for 3.1 by name (`Ffx::versions`;
  `SB4_FSR=<start of a version>` asks for another, `SB4_FSR_SET=<key>=<value>,...` sets its settings).
- **A window being dragged** has a new size each picture, and FSR takes 70 to 130 ms to be made for
  one: the picture is stretched until a size has stayed for 150 ms (`Upscale::settled`).
- **Jitter**: Halton (2, 3) less half a pixel, ceil(8 × ratio²) pictures before it comes round
  (8 to 72), added in the vertex shader as a shift in clip space, so every draw of the picture
  has it, flat ones too. It is among the words written anew for each picture, not in the draws'
  push constants, as those are kept for several pictures (see *Fourth pass*).
- **Motion vectors** (`motion_out` in `uber.wgsl`; beside the colour, a second attachment
  `R16G16_SFLOAT`, motion in render-target pixels from here to where it was, and a third
  `R8_UNORM`, the mask). Per draw (`Renderer::draw`):
  - a solid draw in perspective writes its own motion: where its vertices are, against where
    they were in the picture shown before (the same draw's matrices then); mask 0, but 0.95 for a
    draw that is new or jumped between the two game frames (`DrawJobs::alone`; Mario in a spin
    turns by more than is blended), as it was not where its motion says: told that it stood
    still, the kits smeared it;
  - a solid flat draw (not of the picture itself) writes none; mask 0;
  - the interface, flat and blended over the scene with alpha (not drawn from a framebuffer
    copy), writes none and mask 1, as much as it covers. These draws blend with the shader's
    second output (dual-source blending), which allows no other outputs, so each is drawn again
    for its motion alone, with depth compared for equality and not written, as the HDR ceiling
    pass is;
  - anything else (blended in perspective, logic operations, the picture drawn back from a
    copy, an effect added on) leaves what is there, so it moves with what it lies on.
  Both are cleared (no motion, full trust) as a frame begins and with each colour clear. What is
  solid writes them without blending, and what leaves them alone has their writing masked off
  (`motion_mode`, `MOTION_SOLID`, `MOTION_LEFT`, `MOTION_PASS`).
  The game draws its interface into the same picture as the scene, so, drawn there, it is upscaled
  with it (the mask tells the upscaler to take it as it is now) and shifted by the jitter with it.
  Where it can be it is drawn over the upscaled picture instead (next).
- **The interface over the upscaled picture** (`Split`, `split_run`, `Renderer::draw_over`): the
  jittered, upscaled interface smeared and shimmered (text prompts flickered), however the mask
  was set. Where the picture is shown on the window through a kit (or the stretch stand-in), the
  draws `mark_interface` takes for the interface (HDR's list, worked out for the upscaler too:
  `hud_kinds`) are left out of the scene's pass and drawn after the upscaler, in a pass of their
  own over the picture it made, at the shown size: viewport and scissor scaled to it (a console
  pixel is as many of its pixels as it is wide over the console picture), one sample, no motion
  vectors (the pipelines are those of a draw with no upscaler, made ahead too), no jitter, and
  textures with no upscaler bias, so their level of detail is the shown size's own. The
  upscaler's picture is copied first into an image of its own for the frame slot (the kit's own
  stays what pictures between are made of; one image for all pictures would have each wait for
  the one before to be shown), which is what the interface is drawn on and the present pass
  shows; for a picture between two of the kit's it is `Upscale::moved`, where it was made.
  - *Which pictures*: `split_run` (tests in `renderer.rs`) takes the first picture of a frame
    when its interface is a run of draws up to where it is shown, with no draw the game marked as
    interface left before it, no copy of the framebuffer or pixel the game reads back after the
    run's first draw (they would be of a picture without it), and a display copy that leaves the
    picture as it is (no filter or gamma). Draws held against depth (the game draws the pointer
    and some HUD models so) go over it where the run first writes depth over all the picture
    with a flat draw of a z texture (`Fills`), which is drawn again with them on a depth
    attachment of the shown size. Any other picture has its interface drawn with the scene as
    before, per picture: where it must, as the run is not at the picture's end (a draw that gives
    its own depth, a copy after the interface) and while the upscaler has no picture of the
    shown size to draw on (a first picture, a new size). A scene kept for pictures between two
    game frames is made without the interface's draws, the choice being a part of its key; the
    draws are recorded apart as well (`KeptUi`, a secondary command buffer run inside the pass
    over the picture), for the pictures drawn alike, and read each picture's own words from the
    GPU's memory, so they move between game frames as before (recorded for each picture, they
    cost the render thread about a third as much again as the scene). Should the upscaler give
    no picture after all, they are drawn into the render target at that point.
  - *HDR*: the coverage marks (`hud_cover`) of such a picture are made at the shown size, in the
    same buffers (made large enough for either; `Cover::stride` tells the present pass which
    size a picture's marks are at), and the present pass reads them without the margin an
    upscaler's reading needed.
  - `SB4_UI_SPLIT=off` draws the interface with the scene as before (to compare).
  - **Measured** (RX 7900 XT, FSR Quality, 1280x720 window, the game's own frames dumped one after
    another: how much a pixel changes from one picture to the next, in 8-bit levels, on the
    pixels of the interface's lettering and the one around each; a still scene, so what is left is
    the jitter's doing and the scene's own motion). The hub's HUD over 71 pictures (life meter,
    coin and star counts, star count top left, lives bottom left): before 8.33, 6.01, 9.98,
    2.99; after 0.014, 0.91, 1.77, 0.72; with no upscaler 0.014, 0.91, 1.77, 0.70. In HDR 5.09,
    4.57, 6.74, 2.31 -> 0.006, 0.71, 1.22, 0.57 (no upscaler 0.006, 0.70, 1.22, 0.56). XeSS 14.3,
    10.8, 16.7, 5.3 -> 0.017, 0.98, 1.77, 0.78. FSR with path tracing (4 bounces, Ray
    Reconstruction on) 8.33, 5.84, 9.98, 2.96 -> 0.014, 0.94, 1.77, 0.72; path tracing without an
    upscaler is as without it (0.014, 0.94, 1.77, 0.70): the interface does not shimmer there,
    since the tracer leaves flat draws out and nothing is jittered. A level's HUD (Honeyhop
    Galaxy) 7.0, 8.2, 2.0, 6.4, 3.6 -> 0.03, 1.8, 0.4, 1.6, 0.7 (no upscaler 0.02, 1.8, 0.4, 1.6,
    0.7). The title's copyright line over 41 pictures 19.1 -> 0.13 (no upscaler 0.12); its "Press"
    prompt, which pulses by itself, 13.5 -> 4.5 (4.5). Enlarged crops of the lettering are as
    smooth as without an upscaler, where they had been grainy. The same frame with the interface
    over an FSR picture and with no upscaler in HDR is the same to 0.06 to 0.43 levels in the
    interface's areas (paper white is kept), and pictures between two of the kit's (dumped with
    `--dump-blend` and `SB4_DUMP_STEPS`) are the same with the scene kept or not. 95.6% of the
    4,717 pictures from the title to the hub (FSR, SDR) had it drawn over the picture; the rest
    (the opening logos, whose draws give their own depth, and pictures with no interface) had it
    as before.
    Speed (`-x`, the hub's game frames 2900 to 3400, FSR Quality, pictures shown a second as the
    uncapped game makes them between its frames; the machine was busy with other work throughout,
    so runs of one build differed by up to a factor of two or three, and pairs are given as
    before -> after): at 1280x720 in SDR 699 -> 720 and 506 -> 1,708; at 3440x1440 in HDR 789 ->
    789 (the card's median time a picture 755 -> 778 us) and 364 -> 572; at 3440x1440 in SDR
    1,145 and 1,156 -> 779 (the card's median 441 -> 487 us, +11%, and 800 to 1,000 -> 1,000 to
    1,500 us for the pictures the kit makes, which cost a copy of the picture and a pass over it
    at 3424x1346; 19 -> 13 pictures for each game frame). So where the card is the limit, the
    interface over the picture costs it about a tenth more on a picture between two of the kit's
    and a third more on one the kit makes, and uncapped, fewer of the surplus pictures (those the
    screen does not show) are drawn; in HDR that did not show in these runs. The render thread's time a picture did not
    rise (median 210 -> 231 us at 1280x720; kept scenes record the interface once).
    With no upscaler the title's frames in SDR are byte for byte the build before's; HDR dumps of
    one build differ from run to run (2.7 levels on average, a build against itself), so those
    cannot be compared so.
  - Not tried: DLSS (no NVIDIA card here); the Vulkan validation layer (not installed on this
    machine).
  - Tried since: the pause menu over Yoshi Star with path tracing and FSR at 3424x1346 (30 pictures,
    the game held still: 0.87 to 1.54 levels of change a picture on its panels and buttons before,
    with 2.1 to 2.9% of their pixels jumping by over 12, and 0.007 to 0.014 and none now); speech
    bubbles in a dozen galaxies; the window resized, maximised, minimised and moved between two
    monitors with it on (`stressrun.sh`).
- **Where things were**: `interpolate::Pairing` pairs each draw with the same draw of the game
  frame before. With interpolation the picture shown before was some way between two game
  frames (`Pace::shown_at`, a game frame further back each time one arrives), and
  `Pairing::blend_more` blends the draws' registers there, after the frame's own words (before
  the earlier frame, things go on as they were moving). Without it, the picture before is the
  game frame before. A camera cut, the first picture, a gap of more than one and a half game
  frames or a new size tells the upscaler to forget.
- **The bindings** (`crates/render/src/kits/`): the kits' C interfaces declared by hand as
  their headers lay them out (`ffx_api.h`, `ffx_api_vk.h`, `ffx_upscale.h`; `xess.h`,
  `xess_vk.h`; Streamline's `sl.h`, `sl_struct.h`, `sl_consts.h`, `sl_core_types.h`,
  `sl_core_api.h`, `sl_dlss.h`), nothing of theirs copied into the repository, with tests of
  the structures' sizes and offsets. The game finds the kits in `hd/kits` of its checkout, else beside its program
  (`game/app`, `kits_dir`), and loads a kit's program only when its upscaler is chosen, before
  the Vulkan device is made, since XeSS and DLSS ask for more of it (see *Graphics API*); a kit that is
  missing, fails to load or fails as it runs is said in the log, and the picture is stretched
  instead (a failure as it runs stops the kit for the rest of the run).
  - The inputs are the copies described above in the kit's formats: the picture as it is for an
    8-bit render target, converted to `R16G16B16A16_SFLOAT` for a 16-bit one (FidelityFX has
    no 16-bit UNORM), and FSR's output then a picture of that format, stretched into the
    output; depth `D32_SFLOAT`. Inputs in `SHADER_READ_ONLY_OPTIMAL`, the output in `GENERAL`
    with storage use, on the compute stage.
  - The picture is perceptual (gamma), not linear light: FSR is made with
    `NON_LINEAR_COLORSPACE` and dispatched with `NON_LINEAR_COLOR_SRGB`; XeSS is readied with
    `LDR_INPUT_COLOR` and the reactive mask (`RESPONSIVE_PIXEL_MASK`). FSR is given an exposure
    of 1 (a 1x1 image), as it otherwise warns each picture.
  - Jitter and motion: the picture's content is shifted by + the jitter (x right, y down), as
    both kits take it, so it is passed as it is; motion vectors are in render-target pixels
    (scale 1, 1). FSR is told 1 unit is 1 cm (`viewSpaceToMetersFactor` 0.01), and takes the
    camera's near, far and field of view.
  - DLSS (`kits/dlss.rs`) through Streamline, as its guide calls manual hooking: the game
    loads `sl.interposer.dll` (its Windows signature checked first, offline, with
    `WinVerifyTrust`), starts it (`slInit`) before the Vulkan instance is made, makes the
    instance and device with what DLSS needs, tells it of the device (`slSetVulkanInfo`), and
    takes only the swapchain's functions through it. Streamline's own updates over the
    internet (`eAllowOTA`, `eLoadDownloadedPlugins`) are off, so only the fetched files load;
    its log goes to the game's (warnings and errors), no files of its own. Engine "custom" with
    a project id of the project's own, as there is no NVIDIA application id. Each picture:
    a frame token, the constants (jitter as it is; motion in pixels, scaled by 1 over the drawn
    size; depth not inverted; the camera's motion in the vectors, which are not jittered;
    near, far, field of view and a projection from them), the images tagged (picture, output,
    depth, motion, the mask as `BiasCurrentColorHint`, exposure 1), then `slEvaluateFeature`.
    The mode is the one whose ratio the quality has (Native: DLAA), the drawn size checked
    against its range (`slDLSSGetOptimalSettings`); a new size lets go of what DLSS made
    (`slFreeResources`, the GPU idle). Streamline shuts down with the swapchain gone and before
    the device is. The game restores its own command-buffer state after DLSS (Streamline's
    state tracking off), as after the other kits.
  - FSR's context is made for one pair of sizes, again when they change; XeSS's once, readied
    again (`xessVKInit`, with the GPU idle) for new sizes, its quality mode the one whose range
    holds the ratio (Native: its anti-aliasing mode, ratio 1).
  - Texture LOD bias while an upscaler is on: −log2(ratio) (as fine as at the window's own
    size: XeSS's rule, its guide's −1 at twice the size), and with FSR and DLSS one level finer
    still: FSR's guide gives `log2(render / display) − 1`, and NVIDIA's Streamline sample uses
    the same as "the formula of the DLSS programming guide". None while no kit is at work (stretched), and
    none on painted mip levels, which are picked as at the console's resolution: a texture
    whose colour's are painted has no bias, and one whose alpha's are takes it back for the
    alpha (the top byte of the shader's `native_lod`).
  - The jitter: Halton 2 and 3 from index 1, less 0.5, over `ceil(8 × ratio²)` pictures
    (FSR's header and guide; its code rounds down, which differs only at ratios like 1.7). It
    moves the scene right and down by the offset the kits are told of, as the projection
    examples of all three (FSR's guide, XeSS's guide, NVIDIA's Donut) move it. Motion vectors in
    render-target pixels, from this picture to the one before, without the jitter.
  - The interface's reactive mask is 0.9 at most: FSR's guide finds values near 1 rarely look
    good and asks for about 0.9 (XeSS holds its own at 0.8; DLSS takes 1 as no history).
  - A flat draw of a copy of the picture (a glow, a blur) is not jittered: the copy was taken
    from the jittered picture already. The picture drawn again under the settings menu is
    drawn with nothing moved, so a kit gathers it up instead of starting over each time.
  - A kit is never given a drawn size larger than the shown one (a pixel over, from rounding,
    at Native, is left out). A size a kit cannot be made or readied for is stretched while it
    lasts; a kit that fails as it runs is stretched for the rest of the run. Jitter only while
    a kit is at work.
  - A kit that cannot be started is said once in the log and the game goes on: tried on 15 Dec
    with each kit's main DLL cut short in a copy of the game (`C:\dev\sb4-test\kitfail`, 30 s
    runs, each ending normally): FSR's runtime refused (FidelityFX code 2) and the picture was
    stretched; XeSS's DLL could not be loaded (os error 193) and DLSS's interposer had no valid
    signature, and both were drawn without the kit. No crash, and the title drawn in each.
  - With HDR the picture the kits are given is the signal over the headroom, not linear light:
    they take it as a perceptual picture within 0 to 1, as without HDR.
- **Menus**: *Upscaler* (Off and each fetched kit's) and *Upscaler quality* (a list: Native,
  Quality, Balanced, Performance, Ultra performance: the game drawn 1, 1.5, 1.7, 2 and 3 times
  smaller across and down; the list says only the names, at the player's asking) on the Graphics page,
  in the launcher and the F2 menu (`crates/look/src/settings.rs`, `Kits`); while one is on,
  Internal resolution and MSAA are greyed, as the upscaler sets both. In the game a change of
  quality takes effect at once (the render target is made again at its new size, and the
  upscaler starts its pictures over; `Renderer::set_upscale_quality`); a change of upscaler
  at the next start, as each kit is part of how the graphics card was set up (its device
  extensions, and Streamline's own swapchain functions), and the page says so. The quality
  change was tried in a running game through all five, with FSR and XeSS (15 December 2026; FSR
  3.1 at 1280x720, Quality to Balanced to Performance from the F2 menu: the log has 853x480,
  then 753x424, then 640x360 drawn, the frames after each whole and sharp, the settings copy
  saying "performance"). The launcher offers a kit where it finds
  `hd/kits/<kit>/kit.txt` beside itself or in its checkout, as the game does.
- **Development aids**: `SB4_UPSCALER=stretch` turns on a stand-in that only stretches the
  picture, to try everything above without a kit; `SB4_DUMP_MOTION` writes each dumped frame's
  motion vectors and mask beside it (`motion-NNNNNN.png`: red and green the motion, 8 pixels
  either way, blue the mask).
- **Measured** (RTX 5090, 2026-12-14, the level route of `C:\dev\sb4-test-rf`): with no
  upscaler, the level's dumped frames are the unchanged build's pixel for pixel, with MSAA 4 and
  without, wherever the two runs' warp to the level landed on the same frame (a run that warps
  a frame late, as one with a cold shader cache or a busy machine can, shows the level a frame
  on throughout). The
  stand-in at quality 1.5x (1280x720 shown at 1920x1080): the validation layer silent with frame
  interpolation, without it, and through the present pass (sharpening). Reflex on and with
  boost: the validation layer silent, the frame rate as without it (4,306 game frames in 75 s
  with boost against 4,305 off), the pictures unchanged. The kits (same route, 1920x1080):
  FSR and XeSS at Native, Quality, Performance and Ultra performance, with frame interpolation
  and without, at 8 and 10 bits a channel: no validation errors and no fallback. XeSS is
  silent; FSR's own shaders draw the layer's warning
  `Undefined-Value-StorageImage-FormatMismatch` throughout (they declare 32-bit formats for
  their own 16- and 8-bit images as for ours), which on this card does not show in the
  picture. It is the kit's own (its internal `rw_dilated_motion_vectors` is made 16-bit and
  read as 32-bit) and cannot be changed from here; the layer's own repeat limit (on unless
  `VK_KHRONOS_VALIDATION_ENABLE_MESSAGE_LIMIT=false`, as the test scripts set it) says it ten
  times. Both pictures are clean: edges smooth where the stretch steps, the title text and
  Kamek sharp, 10-bit within 0.2 levels of 8-bit. FSR with HDR10: an HDR picture (highlights to
  959 nits under a 1,000-nit peak), the layer as above. Native in a 1366x768 window (1365x768):
  both clean. With the kits fetched and no upscaler, the pictures are the unchanged build's,
  MSAA 4 and none (11 of 11 frames against five runs each). DLSS (310.9.16 through Streamline
  2.14.16): Quality, Ultra performance, DLAA in a 1366x768 window, HDR10 and with frame
  interpolation, each in its mode with no fallback; the validation layer silent and no
  Streamline errors. As sharp as XeSS and FSR at Quality, cleaner than XeSS at Ultra
  performance; HDR highlights to 918 nits (FSR 910 at the same frame). With its kit there and
  no upscaler, the pictures are the unchanged build's (12 of 12).
  - What Streamline does of its own: its release build starts NVIDIA's driver updater
    (`NGX updater -api update`) at `slInit` whatever the game's flags (they stop only the
    optional updates), and where the NVIDIA app's DLSS override is on it loads NVIDIA's own
    signed copies of its plugins from `C:\ProgramData\NVIDIA\NGX\models` in place of the
    kit's. Neither can be turned off by the game. Over the test runs the updater reached
    NVIDIA's servers: it rewrote three small configuration files in
    `C:\ProgramData\NVIDIA\NGX\models\config` (a deny list, a mapping and a server
    configuration, 4.5 KB in all); no programs or models were downloaded (all else there dates
    from 2026-12-01). The user, told of this, chose to keep DLSS (2026-12-14) and to say so
    in the menu: with DLSS chosen (and able to run), the Graphics page, in the launcher and the
    F2 menu alike, notes under the Upscaler row "While DLSS is on, NVIDIA's driver updater runs
    at each start and contacts NVIDIA." (`Kits::upscaler_note` in `crates/look`).
- **Kits** (`crates/kits`, shared by `sb4` and `sb4-hd-pack`; `sb4 kits`; a step of `sb4 build`
  that runs beside the launcher's and the game's compile, whose failure leaves the game built
  without the kit): each kit is fetched into `hd/kits/<kit>/` (git ignores `hd/`, so the makers'
  programs are never in the repository), every file checked against its pin and kept only if it
  matches, and `kit.txt` written last. Fetching them used to be `sb4-hd-pack kits`, which built the
  pack builder's whole neural network stack (about 5 minutes) to download files; it is a crate of
  its own now, and `sb4-hd-pack kits` is the same code. Which kits `sb4 build` fetches is the
  player's choice (`--fsr`, `--xess`, `--dlss` and their `--no-` forms; see "Build choices"
  below); `sb4 kits --all` fetches every one. All three were fetched on 2026-12-14 and matched
  their pins (Streamline's on the user's yes for its 276 MB). Fetching DLSS's 276 MB archive
  (and unpacking it) was not tried again after the move into the crate: the code is the same
  but no network was used in testing, which went through the pins' checks on local files, the
  unpacking of a made-up archive, and local servers for the download limits.
  - AMD FidelityFX SDK 2.4.0 (FSR 3.1 upscaling for Vulkan; MIT): `amd_fidelityfx_loader_vk.dll`,
    `amd_fidelityfx_upscaler_vk.dll` and `license.md`, from the repository at the tag v2.4.0
    (the release has no downloads of its own), each by its git blob id and size. Its frame
    generation program (`amd_fidelityfx_framegeneration_vk.dll`, 36 MB) comes back with its
    bindings; FSR runs without it.
  - Intel XeSS SDK 3.0.2 (Vulkan; the Intel Simplified Software License): the release's
    `XeSS_SDK_3.0.2.zip` (77 MB) by its SHA-256, and `libxess.dll` (78 MB) and `LICENSE.txt` out
    of it.
  - NVIDIA Streamline SDK 2.14.16 (DLSS super resolution and Ray Reconstruction on Vulkan;
    Streamline MIT, DLSS under NVIDIA's RTX SDK licence, `nvngx_dlss.license.txt`, the one NGX
    licence of the archive, for both of NVIDIA's programs): the release's
    `streamline-sdk-v2.14.16.zip` (276 MB, SHA-256
    `32041e51db0cab709a271b72a352281b690c2abbd669a827809401a5dd23956b`), and out of it, by
    their paths (the release programs, not the development ones beside them),
    `bin/x64/sl.interposer.dll`, `sl.common.dll`, `sl.dlss.dll`, `sl.dlss_d.dll` (Ray
    Reconstruction's plugin), `nvngx_dlss.dll` (59 MB), `nvngx_dlssd.dll` (Ray Reconstruction,
    48 MB) and `nvngx_dlss.license.txt`, `license.txt` and `3rd-party-licenses.md` (a kit
    fetched before Ray Reconstruction is put together again from the archive kept in
    `hd/kits/downloads`, with no download). Kept a separate,
    optional folder, as the user chose: nothing of NVIDIA's is linked into the game. The DLSS
    licence asks for NVIDIA's credit where DLSS is used: the launcher's Updates screen (its
    version and commit) has a *Credits* line naming NVIDIA DLSS wherever the kit is there (the
    user's choice of a text line, no NVIDIA logo).
- **Left out, and why**:
  - The DLSS SDK itself (rather than Streamline): its functions come from a static library
    (`nvsdk_ngx_s.lib`) linked into the program, which the user's choice of a separate,
    optional file rules out (and its licence, 4e, forbids making it subject to an open-source
    licence). Streamline's programs are NVIDIA-signed and loaded at run time.
  - Intel's frame generation (XeSS-FG) and XeLL: XeSS 3.0.2 (July 2026, the latest) still has
    them for DirectX 12 only; Intel's release notes say frame generation is not on Vulkan.
- **Frame generation** (`[graphics] frame_generation`: `off`, `fsr`, `dlss`; the Graphics page's
  *Frame generation* row, under the upscaler; applied at the next start). A picture made between
  each two the game draws, so the screen shows twice as many: 60 drawn, 120 shown.
  - It needs an upscaler of its maker's kit or one it takes, as it uses what the upscaler is
    given (depth, motion vectors, jitter, camera): FSR's with the FSR or XeSS upscaler, DLSS's
    with DLSS. Without one, or with another, the row is greyed with a note and the game is shown
    without it. Starship's own frame interpolation is off while it is at work (one or the other).
  - It is handed what the upscaler's kit read (`Upscale::record`'s `then`): the copies, or the
    render target's own depth and motion vectors where the kit reads them in place
    (`Upscale::copied`: the picture drawn from the top left, not with DLSS), with the size drawn.
    While it is at work every picture goes through the kit (`Upscale::plan` is not allowed to
    move the last one on instead): one moved would have nothing to make a picture from, and be
    shown alone.
  - **AMD FSR 3** (`crates/render/src/framegen.rs`, the bindings in `kits/ffx.rs`): its program,
    `amd_fidelityfx_framegeneration_vk.dll` (36.8 MB, git blob `ed7b4c75…`), comes with the FSR
    kit and is found by the FidelityFX loader beside itself. On Vulkan it puts a swapchain of its
    own in place of the game's: the handle it gives back is a stand-in, and every call (images,
    acquire, present, HDR metadata, made again on a resize or vsync change, destroyed) goes
    through the functions it gives (`gpu.rs`, `FsrChain`). It presents from queues of its own:
    the device is made with two more queues (one that can present, one to take the window's
    images with; `frame_generation_queues`), where the card has them. Each frame, after the
    upscaler has run, the swapchain is configured (frame number, where the picture is on the
    window, the callback that records the generated picture's work) and the upscaler's depth and
    motion vectors are handed over (`PrepareV2`); a frame without the upscaler (a menu with no
    game picture) is shown alone. The game's picture is handed back in
    `SHADER_READ_ONLY_OPTIMAL`, as AMD's swapchain reads it in shaders. Reflex, present-wait and
    the half-rate hold are off with it (the stand-in is not Vulkan's handle; it paces itself).
    The FPS counter counts the pictures the screen gets: FSR's swapchain's own count of
    those shown, not the pictures asked for (see *Performance overlay*).
  - Checked on the RTX 5090 with the validation layer, windowed: 2,074 drawn, 4,148 shown, through
    three window resizes; HDR10 (A2B10G10R10) and vsync (FIFO) the same, two shown for each drawn.
    What the layer still reports is AMD's: its output shader writes three components into a
    four-component image (`VUID-vkCmdDispatch-OpImageWrite-08795`), one of its graphics
    pipelines has a line width of 0 (`…pDynamicStates-00749`), and 13 of its objects (three
    semaphores, a render pass and pipelines) are left at the end; the count stays 13 however
    often the swapchain is made again.
  - With XeSS's upscaler (15 Dec): the device is made with FidelityFX's optional compute
    features whenever FSR frame generation is on, not only with FSR's upscaler (its shaders
    declare derivatives in compute shaders: the layer said so 12 times before). And the device
    is waited on (`Gpu::wait_idle`, as when the upscaler's quality or the window's size
    changes) only once AMD's swapchain has shown all it was given, as its threads submit on the
    device's queues. Tried at 1280x720 with the layer, the quality changed twice in the game
    (753x318, then 640x270 drawn): 6,653 shown, 4,538 drawn, only AMD's three messages above.
  - **The interface stays still in a generated picture** (16 Dec): where the game's interface is
    drawn over the upscaled picture (see *The interface over the upscaled picture*), or the dev
    overlay is on, the picture as it is before that is drawn as the window's image is (the present
    pass, or the copy) into an image of its own (`Renderer::hudless_for`), and FSR is given it
    (`hudless_color`): what differs from it on the window is the interface, and is shown as it is.
    Six generated pictures of the hub while Mario ran, read back from AMD's own image: the counter's
    pixels were off by 1.23 levels on average, 3.59% of them by over 12, and are now off by 0.06,
    none by over 12. `SB4_FG_HUDLESS=off` leaves it out. DLSS's frame generation is not given one
    (no NVIDIA card to try it on).
  - **NVIDIA DLSS** (`FrameGen::Dlss` in `framegen.rs`, the bindings in `kits/dlss.rs`): through
    Streamline 2.14.16 like the upscaler. The DLSS kit takes `sl.dlss_g.dll`, `nvngx_dlssg.dll`,
    `sl.reflex.dll`, `sl.pcl.dll` and Reflex's licence from the same SDK zip; the row offers
    DLSS where they are there (`frame_generation_fetched`). Streamline is loaded with DLSS-G,
    Reflex and PCL (its latency markers) only when it is chosen, so DLSS alone runs as before.
    Before the device is made, Streamline is asked what each feature needs (instance and device
    extensions, Vulkan 1.2 and 1.3 features, graphics and compute queues): the device is made
    with them (`plan_queues`: its queues after the game's and FSR's in each family, compute in a
    family of its own where there is one), and with the card's own optical flow
    (`VK_NV_optical_flow`, a queue alone in its family) where the card has it, else DLSS-G's
    interop mode; where the card cannot give them all, frame generation is let go and the log
    says why. The window's surface is made again through Streamline's `vkGetInstanceProcAddr`
    once it has the instance (DLSS-G finds the window by the surface it saw made), and the
    swapchain's functions and `vkDeviceWaitIdle` go through its `vkGetDeviceProcAddr`, as it
    presents from a thread of its own. Reflex is Streamline's while it is there (its sleep and
    PCL markers with the frame's token, set once a frame); the game's own `VK_NV_low_latency2`
    is not used with it. Each frame the upscaler's depth and motion vectors are tagged as valid
    only then (Streamline copies them, as the upscaler moves them afterwards) and the window's
    region as the backbuffer; DLSS-G is turned on at present while the frame had the upscaler,
    and off for a frame without it (a menu with no game picture), a failed tag and the window
    being made again. Without vsync the swapchain presents at once (DLSS-G has no vsync of its
    own on Vulkan); with vsync, FIFO. The FPS counter counts what Streamline says it presented.
    A state DLSS-G reports that passes (the window too small, Reflex not seen yet, one frame's
    camera values) pauses it, said once in the log; one that lasts (an HDR kind it does not
    take, the swapchain's picture not asked for) or a failed call stops it until the swapchain
    is made again. Given up before Streamline has the device (a feature it cannot run, too few
    queues), its plugins are let go of once it has it, and the game's own Reflex is used: the
    device is made with `VK_NV_low_latency2` either way.
  - Checked on the RTX 5090 (driver 621.47) with the validation layer, windowed, with the card's
    optical flow: 1,553 drawn and 3,106 shown in 30 seconds; with vsync (FIFO) 1,587 and 3,174;
    HDR10 (A2B10G10R10) through three window resizes, 1,595 and 3,048 (none generated while the
    window was being made again). What the layer still reports is Streamline's: semaphores of
    its own submits (`vkQueueSubmit`, which the game never calls; `…pSignalSemaphores-00067`,
    `…pWaitSemaphores-03238`), its first copies into images of its own that it never moved
    out of `UNDEFINED` (`VUID-vkCmdDraw-None-09600`, once per image), and its Reflex calling
    `vkLatencySleepNV` and `vkSetLatencyMarkerNV` on the game's thread while its pacing thread
    presents (`UNASSIGNED-Threading-…`).
  - Not understood: on the morning of 15 Dec, for about half an hour, DLSS-G presented one
    picture for each drawn (2,753 for 2,753; its state said nothing was wrong), in every run,
    with or without the validation layer, at 1280x720 or 1920x1080, by the build of the night
    before as well; then two for each again (4,386 for 2,193 by the same build, the same run),
    with nothing changed in the game, its kits, the driver or Windows' GPU scheduling. The
    display may have been asleep (nobody was at the computer). FSR's count, two for each in
    those runs, is of the pictures it is asked to make, not of those the screen gets, so it
    would not have shown the same.
  - Before the window's swapchain is made again, and at the end, frame generation is stopped
    and its presents waited for first, then the whole GPU (FSR's threads present on queues of
    their own, which a wait for the whole GPU must not overlap); a swapchain whose images or
    views fail to be made is let go of whole, FSR's own with it.
- **Reflex** (`[graphics] reflex`: `off`, `on`, `boost`; `VK_NV_low_latency2`, no kit):
  where the graphics card, its driver, present-wait and timeline semaphores have it, the
  swapchain is put in low-latency mode (with boost, the card kept at full clock), the drawing
  thread sleeps in `vkLatencySleepNV` before it takes the next frame, and the frame's markers
  are set: simulation and render submission around recording, present around
  `vkQueuePresentKHR` (after the half-rate hold). The F2 menu shows the row where the extension
  is there; the launcher, which cannot ask Vulkan, where an NVIDIA card is listed.
- **What is left**: the interface kept out of FSR 3's and DLSS's generated pictures (above;
  DLSS-G takes it as a picture with alpha, `UIColorAndAlpha`); the kits on Intel cards (an RTX
  5090 has run all three, a Radeon RX 7900 XT FSR and XeSS); DLSS with pictures between its own
  (above); play with each, beyond frame dumps. The DLSS programming guide is a
  PDF and was not read itself: its bias is as NVIDIA's Streamline sample quotes it.

## Path tracing

**Where it stands (2026-12-15):** an option on the Graphics page (Lighting: Path tracing, Light
bounces 1-4), off by default and shown only where the graphics card traces rays: in the game,
where the device has `VK_KHR_acceleration_structure`, `VK_KHR_ray_query`, buffer device
addresses, non-uniform descriptor indexing and the limits below; in the launcher, which cannot
ask Vulkan itself, where wgpu lists a Vulkan adapter with ray queries. It changes at once. It
works in the levels: checked in scripted runs, set against the raster picture, in Yoshi Star
Galaxy, Sky Station, and the galaxies `KachikochiLavaGalaxy` (lava), `TeresaLabyrinthGalaxy` (a
dark maze), `BigWaterFallGalaxy` and `KoopaJrLv2Galaxy` (Bowser Jr.'s airship), and in the
Starship hub; Vulkan only, as the rest.
With DLSS as the upscaler, NVIDIA's DLSS Ray Reconstruction denoises the light where it can run
(a switch under Lighting, on by default); otherwise, and on AMD and Intel cards, the game's own
denoiser does.

**Joined with HDR, the kept scenes and frame generation (15 Dec):** the uber shader's layout keeps
HDR's interface coverage at binding 17 and has the light traced at 18-20; no scene is kept while
tracing (each picture's light is traced anew, after the coverage is emptied, before the render
pass); the motion of the picture before is kept for the tracer as for an upscaler; Streamline
loads Ray Reconstruction beside DLSS-G, Reflex and PCL, and DLSS's evaluation takes frame
generation's frame token and Ray Reconstruction's guides together; the interface's coverage pass
never takes a traced pipeline. Checked in Yoshi Star Galaxy at 1920x1080: the traced pictures are
those of the path-tracing build (0.06 of 255 apart on average); DLSS with Ray Reconstruction and
DLSS frame generation together, 6,288 shown for 3,144 drawn, the validation layer reporting only
Streamline's (above); FSR with FSR frame generation in HDR10, 6,470 for 3,240, only AMD's 13;
path tracing alone and FSR without it, nothing reported.

**When drawing falls behind (15 Dec):** the first play of the joined build (5120x2160 borderless,
DLSS Performance with Ray Reconstruction, 4 bounces, HDR10, frame interpolation on) was closed by
Windows as hung (exit code 0xCFFFFFFF, an Application Hang event) in the Starship hub: with frame
interpolation each game frame was drawn twice (as the game made it, unshown, then one between
shown), each taking some 20 ms of the card, so the game came down to 22 frames a second and the
window's `draw_pending` always found the next game frame waiting and never went back to its
messages. Now the window looks at its messages, input first, at least every 50 ms
(`MESSAGES_EVERY`), and frame interpolation gives way where it cannot keep up (`Pace::keep_up`,
from `Renderer::picture_cost`: the card's time for a picture, timed while path tracing, or the
drawing thread's for one shown where longer): where two pictures take more than 85% of the time
between game frames for 10 game frames, the game's frames are drawn as they come; frames between
come back where three fit, after 2 s, twice as long each time they fall behind again soon after.
A picture between two game frames costs the thread far more than one drawn as it came while path
tracing (8.7 ms against 1.8 ms at 1280x720: its scene is found and laid out again), which slowed
the game to 49 frames a second at 1920x1080, DLSS Quality, 2 bounces, before. Checked with the
user's save in the hub: their settings 48 game frames a second (was 22) with the window answering
throughout; 2 bounces at their size 59.5; 1920x1080 with DLSS Quality and 2 bounces 60 (was 49).

**The main choices, and why** (made while the user was away; each is described further below):

- *The scene is taken from the GX draws*, not from the game's objects: the draws are all the
  renderer is given, and they hold everything the raster pass uses (vertices, matrices, texture
  stages, light settings), so the tracer sees just what is drawn, in any level, with nothing
  known of the level beforehand.
- *Built again each frame, in the camera's eye space, fast to build; never refitted*: GX has no
  world space and no lasting objects, the draws' matrices change each frame for everything that
  moves (and for all of it when the camera moves or a frame is interpolated), and a refit would
  need each frame's triangles matched to the last's. At a level's size (some 400 draws) a full
  build is a small part of the frame times below.
- *Materials are the draws' own texture stages*, run where a ray meets a surface (the raster
  shader's code, built again for the tracer), so textures, vertex colours and alpha tests are
  the raster pass's, with no conversion of materials to keep in step.
- *Lights are the game's own GX lights* of each draw, worked out as the console does (its
  attenuation, spotlights and diffuse functions); no lights are added. *Every surface is relit
  relative to its light in the open*: the picture is the game's own colours times the part of
  the open light that reaches the surface, so a surface's look in the open is the game's and
  only shadows, corners and bounced light change it. (Lit with the traced light itself, the
  game's lit objects came out bluer or darker than it draws them, as the Sky Station's floor and
  coins did: its lights and ambient colours are made for the console's clamped, per-vertex way
  of lighting. The levels, whose light is baked, could only be relit this way.)
- *The light from around is the game's ambient light, which the scene hides in part*: a bounce
  that leaves into the open brings all of it (in a closed room too: it is all the light the game
  gives a room from around); a surface a bounce meets passes it on as much as that surface is
  lit itself (as a part of its own light in the open), with a little of its colour; what stands
  close takes some. (Taken as light, what the bounces met came out much darker than the game in
  closed rooms such as `TeresaLabyrinthGalaxy`'s maze: its walls, lit by little but the
  ambient light, gave far less than the ambient light, which already counts them.)
- *Of the lights from afar, only the brightest casts shadows*: the others are the levels' fill
  lights (one from below on Sky Station), which stand for light from around; shadowed by the
  ground, they made walls a sixth darker than the game. Nearby lights (Mario's lamp in the maze)
  all cast shadows.
- *Only surfaces with the game's specular lighting reflect the traced scene, as much as the
  game's highlights shine*: what is textured by the direction it faces is the game's own
  reflection, drawn from a picture, or a lighting ramp; reflecting the scene too, grass came out
  a quarter brighter and grey stone bluer. A reflection is as strong as the specular channel's
  material colour (the game's highlights are that colour times its lights'): Sky Station's
  grass, which the game gives a faint highlight, reflected the sky at full strength, seen from
  low down, and came out a fifth brighter and paler.
- *The game's own shadows are left out where the light is traced*: its shadow volumes (drawn
  into the framebuffer's alpha) and the darkening by them, which fell straight down, over the
  traced shadows, which fall from the light.
- *What is seen through and the game's glows are in the scene too*: grass cards, leaves, smoke,
  particles and water let the light through as much as what is behind them shows through them
  (what their alpha leaves, and their colour in the rest, as the console blends them: a dark
  leaf casts a shadow, a pale bubble of water hardly any; taken for whole shadows where their
  alpha was half or more, a sea level's bubble put its fish in shadow), and are lit as the
  nearest of them at each pixel is; glows (a lamp's halo, sparkles) hide nothing and light what
  is near them, gathered by each pixel's first bounce.
- *The traced light goes into the raster pass*, which still draws the picture: only the lit part
  of each traced draw is replaced, so the HUD, effects and framebuffer copies, which the tracer
  cannot stand for, stay as they are.
- *One path per pixel, at the upscaler's input size with its jitter*, then denoised: a cost that
  stays near 3-5 ms at 1080p on an RTX 5090.
- *Denoisers*: the game's own (over time, then à-trous filtering, see below), as it needs no
  download and runs on every card; DLSS Ray Reconstruction on NVIDIA cards as the user asked,
  from NVIDIA's files where its driver has them (nothing was downloaded for it).

- **The scene** (`Renderer::find_scene`), from the frame's GX draws, each frame: triangle
  draws in perspective that write colour, test depth and are drawn over what is behind
  (unblended, or blended by alpha or ONE/ZERO, as the levels' own models are) and write depth;
  not those drawn from a framebuffer copy. The camera is the viewport and projection with the
  most such triangles; the draws of others (a picture in a picture) are left as they are.
  Five parts: solid one-sided, solid two-sided, the sky (drawn with no depth write, or with its
  first position matrix where the eye is: a sky that goes with the camera), what is seen
  through (blended by its alpha over what is behind, depth tested and not written) and glows
  (added, by their alpha or as they are, depth tested and not written); neither of the last two
  round the camera (a sky's clouds). A draw's
  record is its blocks (the push constants the raster draws it with), where its vertices and
  indices are (the kept-geometry arenas, at most 16, or the frame's own), its texture units as
  slots in a bindless list (4096 views, 512 samplers) and flags: alpha tested (its alpha test
  can drop a pixel), front faces culled, its matrices of the picture before known, lit by the
  game's lights, seen through, a glow added by its alpha. The game's own shadows are found here
  too (`shadow_volume`: blended into the alpha only, adding or taking away, depth tested and not
  written; then, after them, what is blended by the framebuffer's alpha) and not drawn.
- **Acceleration structures** (`trace.rs`): rebuilt each frame, fast to build rather than to
  trace (the scene moves all the time, and an interpolated frame moves all of it): `cs_scene`
  transforms every corner into the camera's eye space with the draws' own vertex code
  (`transform` in `uber.wgsl`, the shader built again with `PATHTRACE`) and keeps the rest of
  that work for the shading (each corner's colours, normal and texture coordinates: `made`, see
  the sixth pass), a bottom-level structure per part, and a top-level one of the five, each
  with its own mask. Alpha-tested, see-through and glowing draws are not opaque: a ray that
  meets one runs its texture stages and alpha test after its query, the nearest four at a time
  (`gather`; a see-through surface stops a ray where its alpha is half or more, and takes its
  part of a shadow ray's light, `light_through`; a glow never stops one).
- **Shading** (`pathtrace.wgsl`, `cs_trace`, one path per pixel at the render target's size):
  what the pixel shows is found by a ray, with the upscaler's jitter. Its colour is the draw's
  own texture stages with the lit colour channels giving the material's colour (albedo).
  - *Lit draws* (a colour channel with the game's lights in its mask: Mario, the objects): the
    light of each of the draw's lights (`light_factor`, as the console works it out) where a
    shadow ray (a cone of 0.02 radians, for soft edges) reaches it, as a part of the light
    there would be in the open (`shares`). Shadow rays are cast for every nearby light and for
    the brightest of those from afar; the other lights from afar (fill lights) light without
    shadows. The light from around is the game's ambient light (as a part of the open light
    too), which the bounces hide in part: up to the set number of bounces, cosine-weighted,
    each looking 600 units (Mario is some 150 tall) for a surface; one that finds none brings
    the light from around as in the open; a surface met passes on its own parts (its lights'
    part, and its share of the light from around, on to the next bounce), tinted a little
    (35%) by its colour's hue (each surface's, since the seventh pass: the first's alone before),
    and less when it is closer than 120 units (down to 60%). What
    is seen through shades the light only for what the camera sees: bounces go through it, and
    the surfaces they meet are shaded by what is solid only (each of their shadow rays met grass
    cards and particles). Past its first surface a path goes on only by chance where that
    surface is lit much as in the open (at least a quarter of the time; always where it is lit
    a quarter less, or more, and carries half the light from around, as in closed rooms), and
    ends as in the open otherwise; what one that goes on finds past that end counts the more
    for it, so the noise is small (the end is near what is found) and the light is unchanged.
  - *Unlit draws* (the levels: their light is baked into their vertex colours): lit the same
    way by the lights of the scene's largest lit draw, those of them that light from afar (no
    fall-off with distance or angle). A light that falls off is an object's own (a Luma's glow,
    Mario's lamp in a dark level): the levels were never lit by it, and traced it cast its
    object's shadow on them (Mario's, of the Luma's yellow light, a blue streak on Sky Station's
    floor). A scene with no lit draw leaves them as the game draws them (they still cast
    shadows and pass light on).
  - A light is where what gives it is, inside it: what is within 80 units of a light (Mario is
    some 150 tall) does not shade it. (The Luma beside Mario on Sky Station hid its own light
    from every shadow ray, so the light in the open counted it and the light traced never did:
    the level came out blue, missing the light's red and green.)
  - Either way the parts found add up to the part of the open light that reaches the surface
    (at most 1.2), which multiplies the game's own colours.
  - *Seen through* (`see_through_light`): each pixel also finds the nearest surface seen
    through in front of what it shows (alpha an eighth or more), lit the same way but with the
    light from around as in the open (no bounces: no noise, so it needs no denoiser), into a
    picture of its own with its distance in front of the camera. A thin surface lets the light
    behind it through, and others seen through do not shade it (a column of smoke shaded
    itself grey).
  - *Glows* (`glow_light`, since the seventh pass): each glow is taken for a surface that gives
    the light the console adds to the picture where it is drawn (its colour, by its alpha where
    it is added by it; cut out by its alpha test, where it has one), within 600 units. What the
    camera sees is lit by one point on one glow a pixel, with a shadow ray to it: picked from
    eight (a glowing draw, one of its triangles, a point on it, each at random) by the light each
    would give with nothing in the way, and weighed so that the light is right on average
    (resampled importance sampling). That light, times the surface's colour, is added to what
    the surface shows (as reflections are), so a surface the game draws dark is lit by it too.
    (Before, the first bounce of each path added up the glows it went through, the nearest four:
    the same light on average, but found by chance, in specks the denoisers smoothed away, and
    shaded only by what that bounce met.) A surface the game does not light that the first
    bounce meets (lava,
    a lit window) glows by what its colour is past the light that reaches it in the open, or
    past three quarters of white if that is less (a level's light is baked into its colours, and
    the game's lights do not show all of it).
  - Surfaces with a specular channel also send a glossy reflection ray, its light times the
    channel's material colour (and Fresnel's); their highlights are the console's own, from
    those channels.
  - Light is added in the console's way, to the display's values, not in linear light (that
    made the lit surfaces a third darker than the game's).
- **Two kinds of light, traced apart** (since the eighth pass): `cs_direct` finds what each pixel
  shows and how much of the game's lights reaches it, for every pixel of every picture; `cs_bounce`
  traces the light from around, the glows and the reflections for one pixel of each two by two, in
  turn (`PHASES`), where the game's own denoiser follows, and for every pixel for Ray
  Reconstruction. What `cs_direct` met is handed on in a buffer (`met`). The first bounce's
  direction, the point of the light a shadow ray goes to and the reflection's spread are taken from
  a sequence that fills the square evenly over the pixels around and over the frames (`even_pair`).
- **Denoiser** (`denoise.wgsl`, written here): the game's lights' part is kept over the pictures
  before only within the least and the most of it that the pixels round it on the same surface show
  now (3x3), so a shadow is where it is now and only its soft edge is smoothed, with a 5x5 filter
  where such an edge is near. The light from around takes a pixel's from those traced round it
  (3x3 of them, the same surface), is gathered over up to 48 pictures (fewer where it changed by
  more than its noise), then 4 à-trous steps (3x3, steps 1 to 8) weighted by normal, by how far a
  place is off the other's plane, and by luminance against the variance. `cs_finish` puts the two
  together, with the surface's distance in alpha: the raster pass (`traced_light`) takes the light
  of the pixel round it whose surface is its own, where the one at its centre is not (an edge), and
  with none, lights it as in the open.
- **DLSS Ray Reconstruction** (`kits/dlss.rs`, `upscale.rs`): Streamline is asked for
  `kFeatureDLSS_RR` beside DLSS. Where its plugin loads (`sl.dlss_d.dll`, which loads
  `nvngx_dlssd.dll`: both in the DLSS kit, or NVIDIA's own newer copies where the NVIDIA app's
  DLSS override has put them in the driver's folder), runs on the card and the device has what it needs (else DLSS goes on
  without it, and the log says why), and Ray Reconstruction is on with DLSS upscaling: the
  tracer skips its own denoiser and writes three guides (albedo, specular albedo, and the normal
  with the roughness in w, in eye space, which is the tracer's world, so both of its matrices
  are the identity); the raster pass composes the light as traced; and the upscaler runs DLSS-D
  in place of DLSS, in the same modes (DLAA too), with the guides tagged at the drawn region. The
  picture is given as HDR light. A frame with nothing traced (no 3D scene, or the pipelines
  still compiling) gives it guides that change nothing (white, no specular, facing the camera),
  so that it is not swapped for DLSS and readied again at each (a wait for the GPU). If DLSS-D
  cannot be readied, or fails as it runs, DLSS upscales and the game's denoiser takes over from
  the next frame, for the rest of the run.
- **Into the picture**: the raster pass draws each traced draw with `fs_traced*`, its texture
  stages run twice (lit as the console lights it, and with the lit channels black: what the
  surface shows of itself, a glow), and the part of the light read at the pixel: own + (lit -
  own) x part + reflection and glow light (for an unlit draw, own is nothing: all of its colour
  is light). A draw seen through (bit 20 of its flags) takes the part of the nearest surface
  seen through at the pixel where it is that surface (its distance in front of the camera, the
  w its vertices give, within 3%), and is drawn as in the open where it is one further back.
  The game's own shadows are not drawn. Everything else (the HUD, 2D layouts, other blended
  draws, the glows themselves, framebuffer copies, screen effects) is drawn as before, over or
  with it. The upscalers (DLSS, FSR 3, XeSS) get the picture, depth and motion
  as before: the tracer runs at their smaller size with their jitter.
- **Pipelines** are compiled on a thread of their own when path tracing is first wanted (the
  path tracer's is large: some 6 s the first time, the driver keeps it after); the game draws
  as ever until they are ready.
- **Limits checked**: 4096 + 16 sampled images and 512 + 16 samplers per stage, 40 storage
  buffers, 9 storage images, a storage buffer range of 256 MiB (the geometry arenas are read
  whole).
- **Development aids** (environment): `SB4_PT_DEBUG` (1 normals, 2 facing, 3 draw, 4 the
  lights' part, 5 the part from around, 6 albedo, 7 no reflections, 8 reflections alone with
  shiny surfaces red, 9 the glows' light alone; each times the surface's colour, as the light
  is; plus, to time each part, 16 without the layer seen through, 32 without the glows, 64
  without what is seen through in shadow rays, 128 without the draws seen through and the
  glows in the scene, 256 and 512 without what is cut out in the shadow rays and the rays of
  the paths past the first surface, 1024 and 2048 with their shadow rays at most 600 units
  long, or none, 4096 with no path ending by chance, and the five of the sixth pass),
  `SB4_PT_LOG` (what was taken, by part,
  and why the rest was not, the blended draws left out by their blend and depth modes, the
  draws of framebuffer copies, and the main lights: their channels and each light's colour and
  place),
  `SB4_PT_LIST=<records>` (the large draws once), `SB4_PT_FLIP=0`, `SB4_PT_LIGHT`, `SB4_PT_SKY`
  (gains), `SB4_PT_DENOISE=0`; to time and compare builds of the tracer, `SB4_TRACE_TIMER`,
  `SB4_PT_SHADER`, `SB4_PT_SHADER_B`, `SB4_PT_CYCLE` and `SB4_PT_PATHS` (see the sixth pass).
- **Facing**: on an RTX 5090 the ray tracer takes a triangle's front from the other winding
  than GX's (found with `SB4_PT_DEBUG=2`), so it is turned by default.

**Frame times** (RTX 5090, driver 621.47, 1920x1080 window, Yoshi Star Galaxy from its start,
frames 2500 to the end of a 56 s run; GPU time per frame, median):

| Picture | Raster | Path traced, 2 bounces | Before closed rooms, see-through and glows |
|---|---|---|---|
| 1920x1080, MSAA 4x, no upscaler | 0.14 ms | 6.73 ms | 4.63 ms |
| DLSS, Quality (1280x720 drawn) | 0.47 ms | 3.75 ms | 2.79 ms |
| DLSS, Quality, with Ray Reconstruction | - | 4.09 ms | 3.11 ms |
| FSR 3.1, Quality (1280x720 drawn) | 0.24 ms | 3.53 ms | 2.56 ms |
| XeSS 2, Quality (1280x720 drawn) | 0.65 ms | 3.95 ms | 2.98 ms |

(The frame log's `gpu_us`: the graphics card's time for the whole frame, upscaler included. The
runs drew the game's own 60 frames a second and none between, each alone on the graphics card;
95% of frames are within 0.1 ms of the median. What the light of closed rooms, see-through
draws and glows added, timed part by part with DLSS Quality (`SB4_PT_DEBUG`'s timing switches,
on the build before reflections were scaled by the game's highlights, 4.7 ms): the see-through
draws and glows 0.3 ms, the shadow rays of the surfaces paths meet 0.4 ms, the second bounce
0.85 ms (0.6 ms with paths ending by chance), the rest the shading of the surfaces paths meet,
with their lights, which the game's levels' surfaces had none of before; reflections only where
the game's highlights are not dark then took a millisecond off. Scripts and logs:
`C:\dev\sb4-test\pt` (`t7-runs.sh`, `p5-runs.sh`, `levels.sh`). The Vulkan
validation layer says nothing, with the game's denoiser, with Ray Reconstruction and with XeSS.)

**Approximate or missing**

- Only the nearest surface seen through at a pixel takes the traced light; those further back
  in the same pixel are drawn as in the open. Surfaces seen through get no bounces (the light
  from around as in the open), and are lit from the side the light is. They cast shadows on
  what the camera sees, not on what is seen in a bounce, and hide none of the light from
  around.
- Glows light only what the camera sees (not the surfaces bounces meet), and glowing surfaces
  (lava) others through each pixel's first bounce only (no shadow rays toward them: their light
  is gathered by chance and smoothed by the denoiser). A lit surface's own glow (an emissive
  colour in a lit material) does not light others.
- What shows a framebuffer copy (the game's screen effects, a picture of the screen) is drawn
  as it is, not traced.
- The levels' baked light is relit by the lights of the scene's largest lit draw: a level whose
  lit draws are lit otherwise than the level looks lit gets shadows in the wrong direction.
- Corners and narrow passages are darker than the game draws them (by up to two fifths, as what
  stands within 120 units takes some of the light from around): the game has no such
  shading.
- Only the main camera's view: a picture in a picture is drawn as before.
- Kept geometry past the first 16 arenas is left out of the scene (not reached in the levels
  played).
- Not in a VR headset (the picture made for it is drawn as before).
- AMD's own denoiser (FSR's "Ray Regeneration") is for DirectX 12 only, so AMD cards keep the
  game's denoiser (with FSR 3 as the upscaler). Run on a Radeon RX 7900 XT (the eighth pass); not
  on Intel cards.
- The shadows are of what the game draws: it does not draw what is out of sight, so a thing just
  past the picture's edge casts none into it.

## HD texture pack

Built on the player's machine from their own files, never shipped: `tools/hd-pack` (its own
cargo workspace, for its GPU inference stack) finds every texture in `extracted/` (J3D models,
TPL layout pictures, BRFNT font sheets, JPA particles, BTI files, inside Yaz0/RARC/U8
archives, and the parts of Mii faces), 3,553 distinct ones. Every one with a picture in it gets
a copy four times as large each way (recipe 8): 3,399 copies, and 99 more for textures with
painted mip levels, 1.31 GB, about 50 minutes on a Radeon RX 7900 XT (80 before the builder was made faster, see *Build speed* below). The 154 without are of one colour
(78) or would be the same picture (76), see *What has no copy*. Until recipe 6, 257 textures were left as the originals because their copies were bad
and 25 because they were small; all of them have copies now.

- **The original, cleaned first**: most of the game's colour textures carry ordered dither from
  when their colours were cut down for the console: one checkerboard of a few 255ths, in step
  over the whole texture (a single sharp peak at the corner of its spectrum). A network takes it
  for drawn detail and turns it into hatching, weave and brush strokes, which is what earlier
  recipes' copies were most often found wrong for. So it is taken out before anything is made
  (`clean::without_checker`, by up to two and a half times its strength over the whole texture;
  a texture without one is left alone), and the 5- and 6-bit formats are unrounded by half a
  step (`clean::unrounded`: the smoothest picture that still stores to the same texels). The
  copy is made from, and measured against, that cleaned original.
- **Upscaling**: 4x models run on the GPU with Burn (Vulkan), in tiles of up to 256 texels with
  16 of padding that follows each texture's wrap mode (clamp, repeat, mirror), so tiles and
  repeating edges meet without seams. Alpha is upscaled on its own; cut-out alpha stays cut-out.
  Intensity and gray textures go through once.
- **Build speed**: nearly all of the time is the graphics card's, in the networks (the checks, the
  mip levels and the cleaning are about a twentieth; BC7 compression runs on other threads), and
  DAT, the surface network, is about half of it. What makes it quicker, all of it without
  changing the recipe (a pack half built by the older builder goes on with this one, and the
  stamp is the same): the networks run in half precision where the card supports it (the two
  ESRGANs and the transparency network wholly; DAT in the layers that hold its work, with the
  norms, the sums over a whole image and the stream that runs through its blocks in full
  precision, because every part of it in half precision draws noise), checked at the start of the
  build by drawing a test picture both ways (a card or driver whose half precision differs is
  run in full precision, as is a build with `--full-precision`; and a tile that comes out of half
  precision with values that are not numbers is drawn again in full precision); the networks' drawings of a
  texture are kept when its copy is made again gentler, so they are not drawn twice; and two
  textures are made at once, so the card has the next one's tiles queued while the first one's
  checks and mip levels are on the processor, within a budget of texels in the making
  (`pack::TEXELS_AT_ONCE`) that keeps large textures from filling the memory. A copy in half
  precision differs from one in full precision by under 1/255 in 99.97% of its texels (6 at
  most), and all 36 copies of a test slice came out the same way (network, gentle, smooth).
  Measured on the Radeon RX 7900 XT with other work running on the card, the old and the new
  builder back to back on slices of 28 and 47 textures (0.7 and 1.3 M texels), five pairs: the
  copies took 1.6 to 2.7 times less time (the middle one 2.0), about 9k texels a second before
  and about 18k after. The model start-up is longer by the half-precision check (35 to 90 s with
  the card busy), which a build of the whole pack does not notice. From that, the whole pack
  takes about 50 minutes there, against 80.
  Not done: persisting the tuning of the card's kernels between runs (the library needs a new
  crate for that), fewer distinct tile shapes (square tiles would cost a fifth more work), and
  tiles of small textures in one run (the card's per-run cost shows on the 64-texel ones, about
  a tenth of the time).
- **Which model**: four share the work (`tools/hd-pack/src/upscale.rs`, `Upscaler::make`).
  Alpha channels and the letter sheets of fonts go through 4xHDcube-Alpha. Colour is drawn by
  three: the faithful 4xHDcube3, 4x-PBRify_UpscalerV4 (made for material surfaces) and
  4xHDcubeDigital-A, and on a texture of one value per texel (a mask, a glow, a shade map) by
  the alpha model as well. Each of them invents things of its own on some textures (HDcube3
  cells on smooth stone and specks in grass, PBRify strokes, scratches and jagged outlines on
  drawn art), and no two the same; what they draw alike is what the texture has. So a copy
  starts from the original enlarged smoothly (a cubic through the texels, `clean::cubic`), takes
  strong lines (rough, and running one way: an outline, a letter's stroke, the rim of an eye;
  `clean::lines`) from HDcube3 alone, which draws their whole length one way, and takes
  everything finer only where every network differs from the smooth enlargement the same way,
  by the least of them (`clean::agreed`).
- **Held to the original**: a copy may differ from the smooth enlargement by twice the
  original's roughness around the texel and no more (`clean::gate`): a hard edge has the
  roughness for being drawn as sharp as it can be, a glow or an even gradient has none and stays
  as soft as it is. And no texel of a copy may leave the range of the original's 3x3 texels
  around it by more than 15% of that range (`clean::within_range`): no bright fringe beside an
  edge, no outline darker than what it outlines. CMPR textures get their colour spread under
  transparent texels first, so edges do not darken. Only black see-through texels are filled this way and stay
  black in the copy: a CMPR block's see-through texel has the colour half-way between the block's two, the
  game's decoder keeps it, and a surface that ignores alpha shows it. Hundreds of the game's opaque textures
  have such texels, most often a one-texel border in the surface's own colour (the miniature galaxies' grass
  and stone); painted black, as every see-through texel was until recipe 3, they drew a grid of black lines
  wherever the texture repeats. The weights are downloaded at build time, pinned by SHA-256,
  into `hd/models`; DAT, ESRGAN and Compact networks are implemented in Rust.
- **Fidelity, and no refusals**: each copy is brought back to the original's size and compared with it
  (`tools/hd-pack/src/fidelity.rs`). Colour or brightness the networks shifted over areas is put
  back in every copy; where they smoothed away fine grain (keeping under three quarters of what
  plain magnification keeps), the cleaned original's fine detail is put back too, leaving out
  differences of 2/255 or less. Until recipe 6 a copy that differed from the original by over
  5.75/255 more than plain magnification does was refused and the game kept the original; now
  it is made again *gentle* (the gate at three tenths: sharper than the original drawn larger,
  but a soft thing stays soft), and if that strays too, *smooth* (the smooth enlargement alone,
  which cannot stray). A smooth copy is the cleaned texture drawn larger and nothing
  else: nothing is put back into it. A texture that is noise from texel to texel (fine detail of 25/255 or
  more making up most of its variation) goes straight to the smooth copy: a network can only
  invent something else there. `made.txt` in the pack says how each copy came out.
- **By hand** (`tools/hd-pack/src/reviewed.txt`): no measure tells a soft glow that should stay
  soft from a blurred shape that should come out crisp when both have the same texels, so the
  textures whose copy by the rule was found wrong (on review sheets, or in the game) are listed
  by key with how they are made instead: `gentle` or `smooth`, or `leave` for one the game
  reads as numbers or one that cannot be told from another: a copy is known by the largest level
  alone, and three gratings have other levels below it in one model than in another (a fence of
  Bowser Jr.'s fleet has twice the bars from its second level on, and showed every other one
  missing). Recipe 7's copies were all laid out beside their originals
  (`sb4-hd-pack audit --worst 4000 --min-detail 0 --sheets`) and looked through by fourteen
  Sonnet viewers, each flag checked by a second: 142 flagged (4%), 126 confirmed, mostly soft
  effects drawn crisp (steam, sparkles, clouds) and patches with hard borders on a few rocks.
  Those were made again gentle and looked through once more; the 29 still found wrong are made
  smooth. A last pass over the finished pack flagged 57 more (56 confirmed, six of them plain
  at a glance): its gentle ones went to smooth and its 22 others were listed as gentle, and
  those 22 have not been looked at again. A viewer's row number is checked against the key
  printed on the sheet: eight flags in all named the right texture on the wrong sheet. Viewers
  do not agree with themselves from pass to pass (each pass flags about one copy in a hundred
  the pass before let through), so "a pass with nothing flagged" is not to be had; what is
  flagged and confirmed steps down a level, and a smooth copy cannot be wrong that way. The
  list has 166 textures (94 gentle, 69 smooth, 3 gratings left): one of the smooth ones is from the
  game, a miniature's water effect whose softness is what the effect is made of, and six are from
  recorded frames of every level drawn with the pack and without (see *Checking pictures against the
  console's*), reflection maps whose soft spots of light came out as hard dots. (Recipe 6 drew 42 such
  maps wrong, small in a picture that is faithful otherwise: the shine on the glass of Bowser Jr.'s
  machines. Recipe 7 draws the other 36 as soft as they are.) Before those nine were listed, the pack had 3,061
  copies by the networks, 102 gentle and 103 smooth (19 of those noise, the rest listed or of a
  listed one's group).
- **What has no copy** (the game keeps the original): a texture of one colour; a texture whose
  copy would be the same picture (no texel differing from the original drawn larger by more
  than 2/255: even gradients, soft fills; `pack::same_picture`); a texture the list says to
  leave. In the game, whatever the pack holds: a draw that reads a texture as numbers (an
  indirect map's offsets, a depth texture) binds the exact original, and framebuffer copies
  and textures the game makes while it runs are not in the pack at all.
- **Mipmaps**: the HD texture has two more levels than the original. Level 0 is the copy and
  level 1 halves it. From level 2, the original's size, the levels are the original's own: each
  halves the one above, except levels the game drew differently from a filtered copy (some are),
  which are kept as drawn. Surfaces no larger on screen than the console drew them look as they
  did. Below the original's smallest level the chain goes on down to one texel (plain means for
  the intensity formats, whose alpha is brightness; colour weighted by alpha otherwise): the game
  never samples that far, but the VR theater's room draws its scenery much smaller than the
  console did, and without those levels a sky's stars sparkle as the head moves.
- **Painted mip levels** (see *Painted mip levels* under graphics): a texture whose levels are
  painted to change with distance is picked level by level as the console picks them, so the
  chain above is no use to it. Such textures (101, among them cloud layers, lava and the
  Starship's turf) get a second copy (recipe 8): the game's own levels, each four times the
  size of the game's level, under `sb4_hd::painted_key`, a hash of the usual key and every one
  of the game's levels. The game asks for it and samples it at the console's levels (where the
  colour is painted the sampler's bias takes back the two levels a texture four times the size
  answers further down; where only the alpha is, the shader names the level itself), when the
  picture is at least 1.75 times the console's size; smaller, such a copy is finer than the
  pixels, and the texture shows its original. The key holds every level because one largest
  level comes with different smaller ones: Yoshi Star's far cloud layer is two textures with the
  same largest level (`W1SkyFarCloud`), whose levels 3 to 5 are painted two ways (an average grey
  of 195, 240 and 255 in one, 145, 162 and 164 in the other); one copy, known by the largest
  level, stood in for both, and the layer came out thinner. The scanner keeps every texture that
  shares a largest level with others, and the builder makes a copy for each way its levels are
  painted (99 copies for 95 textures; the other six are of one colour or keep the game's own
  for the usual reasons). With them, the sky's average colour over the clouds is the original's to
  a tenth of a level (frames 2,800 to 3,200 of a Yoshi Star run at 1920x1080), and the Starship's
  far clouds are the same clouds, sharper. `SB4_PAINTED_HD=0` leaves the copies unused; a pack
  built without them (recipe 7) says so in the log, and the textures keep the game's own.
- **Files**: one BC7 DDS per texture in `hd/pack`, named by a 64-bit XXH3 of the texture's format, size, palette and largest level's
  bytes, the same key the game computes from the bytes it uploads. `pack.toml` is written last
  and marks the pack complete; `build.txt` holds the layout version, how copies are made (the recipe),
  the four models and their SHA-256, the treatment and the fidelity thresholds, and a pack
  built with different ones starts over (every copy of recipe 7 differs from
  recipe 6's). Recipe 8 only adds to recipe 7 (the Mii face parts and the copies for painted
  mip levels), so a recipe 7 pack is brought up to it in place: `sb4 build` keeps its 3,160
  copies and makes the 320 textures' worth that recipe 8 adds, about 8 minutes (measured before the builder was made faster). A texture left without a copy leaves an empty `<key>.original` file, so a
  repeated build does not make it again. A build that only adds to a pack, or makes some of it
  again (*A change to the list*, below), works in its folder and keeps its manifest meanwhile. A pack
  that has to start over (another recipe, layout or models) is built beside a finished one, in
  `hd/pack.next`, so the old one stays in use for the hour or so it takes and after a build that
  breaks off; a build cut off there is picked up when its stamp fits, else cleared. When it is
  finished `hd/pack` is renamed to `hd/pack.old`, `pack.next` to `pack`, and the old one deleted.
  A rename refused (a running game has a file open) leaves the finished `pack.next`, and the next
  build puts it in place first thing, making nothing again; a build killed between the renames is
  put right the same way. One build at a time works on a pack (`hd/pack.lock`, beside the folder so
  that renaming it is not blocked; held by the running program, so a build that is killed leaves
  none). The launcher's updater builds the pack when `sb4_hd::is_wanted` (one finished, or begun
  in `hd/pack` or `hd/pack.next`), so a pack broken off is finished by the next update.
- **In the game**: the texture cache keeps the original and the HD copy as separate GPU images.
  Copies are read and decoded on four background threads and swapped in, about 6 MB (and 16
  copies) a game frame, less in one that has textures and models of its own to put in place, so
  loading never stalls a frame and a texture shows its original until its copy is ready (the
  copies of a whole level take a few tenths of a second to come in). One copy always goes in. The
  sampler's LOD range is moved down by the levels the copy adds (two for the pack's 4x; worked out
  from the copy's size, see *Texture packs and texture dumping*), so the game's own LOD bias and clamps keep their
  meaning. Indirect-texture maps and textures read as depth always use the exact original, and so
  does a draw that reads a texture without smoothing, texel by texel: the wall of lights behind the
  bosses' tower has one for the colour of each light, and its copy put several colours in each (a
  picture of the player's own pack is shown there all the same, and where that picture is refused
  the texture keeps its own texels, never the built copy). GPUs
  without BC7 get the copies decoded to RGBA8. `SB4_HD_PACK=<folder>` names another pack to
  try, and `SB4_TEX_LOG=<file>` lists every texture the game binds with its key and whether it
  is shown as a picture or read as numbers (with `SB4_TEX_LOG_BYTES=<folder>` beside it, the raw
  bytes of each one's largest level too, for `sb4-hd-pack find`: a development aid for the
  builder, not the texture dump of *Texture packs and texture dumping*, which writes pictures).
- **In the launcher**: every game picture and font sheet it draws takes its copy from the same
  pack, uploaded at 4x and 2x beside the original; with no mipmaps in egui, each draw picks the
  sharpest one that is not shrunk by more than half again. It follows the HD textures switch as
  it is flipped. A picture the look uses twice (its font for two faces, a sky in two layers) is
  uploaded once, matched by its pixels; with the pack the launcher settles at the same working
  set as without it (about 230 MB), and starts in about 1.2 s.
- **A change to the list**: `made.txt` records, beside how each copy came out, what the list
  asked for it then; a build compares that with what the list asks now (a texture's own entry or
  the gentlest of its group's) and makes again the textures for which it differs, and no
  others, so an entry added, changed or taken off reaches a finished pack with the next build.
  What decides a copy and is in neither the list nor `build.txt` (the flatness and line
  thresholds, the noise share, the most dither taken out) is tied to the recipe by a test:
  changing one without raising the recipe fails it. A group is made alike in as many passes as
  it takes: a copy made again gentle can come out smooth, and the rest of its group follows.
- **Mii faces**: the parts of Mii faces (eyes, brows, mouths and the rest) are stored in the Mii
  library's own resource file (`ObjectData/MiiFaceDatabase.arc:RFL_Res.dat`): its size, then
  eighteen sections' offsets, and in each section a count, a largest size and the parts'
  offsets; the parts of eight of the sections are BTI pictures. The game puts faces together
  from them while it runs. The scanner reads them (141 textures) and the builder draws them as
  the game's drawn art (136 copies; the other five are blank). Of 638 textures the game bound in
  eleven runs (title, hub, a world map, eight galaxies), 628 were ones the scanner listed before
  it read the Mii parts; the other ten were such parts, blank buffers, a 4x4 built into the
  program and textures made while the game runs. In a run through the file select and the
  Starship, six of the seven textures bound that the scanner did not list were Mii parts, found
  in the file at the offsets the reader gives them.
- **Tools for looking**: `sb4-hd-pack stock` lists every texture and what the pack holds for
  it; `try` makes some textures' copies several ways side by side; `audit --sheets` lays every
  copy beside its original; `find` says which game file holds given bytes.

## Texture packs and texture dumping

Beside the pack it builds, the game shows a texture pack made by other people, and writes its
own textures out for people who make one. Both use the Dolphin emulator's format, taken from
Dolphin's source (`VideoCommon/TextureInfo.cpp`, `HiresTextures.cpp`,
`Assets/TextureAssetUtils.cpp`, `Assets/CustomTextureData.cpp`, `TextureUtils.cpp`), so a pack
made for the game in Dolphin works here and a dump made here suits a pack for Dolphin.

- **Names** (`crates/hd/src/dolphin.rs`): `tex1_<width>x<height>[_m]_<texture hash>[_<palette
  hash>]_<format>`. `_m` is there when the game samples the texture with a mipmap filter,
  whatever number of levels that leaves it (the texture cache's key carries it, `mipmapped`).
  The texture hash is XXH64, seed 0, of the largest level's bytes as the console stores them
  (the same bytes the built pack's key is made of); the palette hash, for the paletted formats
  only, is XXH64 of the palette's entries from the lowest to the highest index the texture
  uses (for the 14-bit format Dolphin reads one byte of each texel there, and so does this).
  Sixteen lower-case hex digits each; the format is the console's number in decimal. A pack
  may put `$` for the palette hash (any palette) or for the texture hash (any texture with that
  palette); a file is looked for by the exact name first, then those two, as Dolphin does.
  Then, which Dolphin does not do, the same two as the other way of sampling would name the
  texture (`_m` taken off or put on: one texture is drawn both ways by different models, and a
  pack made by hand holds one picture of it, which would otherwise show in some places and the
  built pack's copy or the original in others), and last the wildcard for any texture of the
  size (not carried over to the other name: too broad). Capitals in a file's name make no
  difference (a pack made on Windows may have its hashes in capitals).
- **A pack** (`crates/hd/src/community.rs`) is a folder with any folders inside it: every
  `tex1_*.png` and `tex1_*.dds` is a texture's picture, of any size. Where two files have one
  name the first by path is used. PNG of any kind (palette, grey, 16-bit) is read as RGBA8.
  DDS is read as BC1, BC2, BC3 or BC7 blocks (the old DXT1/3/5 headers or the DX10 one) or as
  plain texels of 24 or 32 bits, with the levels the file holds. Smaller levels may also be
  files of their own, `<name>_mip1`, `_mip2` and so on, each half the one before; a level of
  another size ends the chain, as in Dolphin. Levels still missing are made by halving,
  colours weighted by how opaque they are, for which a compressed picture without all its
  levels is decoded (Dolphin shows such a picture with the levels it has, so a lone PNG
  shimmers in the distance there; here it does not).
- **In the game.** The setting names a folder (`graphics.texture_pack_folder`) and a switch
  (`graphics.texture_pack`); the folder is read once at the start. A texture the pack has a
  picture for shows that; any other keeps the built pack's copy if that is on and has one, or
  the original (`TextureCache::resolve`, `HdCopy::Community` before `HdCopy::Built`). The
  rules for what must stay as the game has it are the built pack's own: a draw that reads a
  texture as data (an indirect map, a depth texture) gets the exact bytes, framebuffer copies
  are never replaced, and a texture with painted mip levels keeps its own levels unless the
  picture has one painted by its maker for each of them: a file marked `_arb` (as Dolphin
  marks them) whose levels, in the file or in its `_mip<n>` files, reach the texture's
  smallest (a `_mip<n>` file whose header gives another size ends them, as reading it does;
  one damaged further in is found when it is loaded, and the picture is then turned away, said
  in the log, for the built copy where there is one). Such a picture is sampled level for
  level, the game's level n its level n (as the built pack's copies for those textures are,
  `HdShown::Painted`), and like them only while the picture is drawn at 1.75 times the
  console's size or more: below that the game's own levels are kept. One with fewer levels,
  or not marked `_arb`, leaves the game's own. The pictures are read
  and decoded on the threads that read the built pack's copies (`crates/render/src/hd.rs`),
  PNG included, and put in place within the same budget a frame; the original shows until
  then. A picture that cannot be read or is larger than a picture may be (said in the log), or
  that the GPU does not take once read (no room for its image or for staging it), gives way
  to the built pack's copy, as if the pack had no picture for that texture; where a draw reads
  the texture without smoothing, to the game's own (see *HD texture pack*).
- **A pack is a stranger's files**, so what one picture may cost is bounded before anything is
  decoded (`community::Limits`): at most 16 times its texture each way, 4096 by 4096 texels
  (the game's largest texture is 512 by 512), the GPU's largest side, and a file of 96 MiB,
  asked of the file system before the file is read. A PNG's rows are decoded into the buffer
  they stay in. The loading threads read far faster than a frame takes copies in, so all they
  hold, copies being read and copies read and not yet put in place, stays within 128 MiB
  (`hd::WAITING_BYTES`): before reading a copy a thread sets aside what it will take, worked
  out from the file's size and its header alone (`community::bytes_to_read`), and waits while
  that does not fit; a copy larger than all of it is read once nothing else is held. The
  renderer says when a copy has left its hands. A frame slot that made a very large staging
  buffer for one copy lets go of it once frames need far less. Measured with 18 pictures of
  4096 by 4096 in Yoshi Star Galaxy: the process's private memory grows by about what the GPU
  holds for them (85 MiB each with their levels; the NVIDIA driver counts its images there),
  and the rest comes and goes with the staging. A button-prompt texture is repainted on the
  pack's picture as it is on the built pack's. The VR room's scenery takes the pack's pictures
  too.
- **Any size.** A copy's sampler no longer assumes two extra levels: when a copy is put in
  place the renderer works out how far above the texture's own its largest level is
  (`hd::lod_shift`: the base-2 logarithm of the larger of the two enlargements, in eighths of a
  level) and moves the game's least and most level of detail by that, so 2x, 3x, 4x, 8x and
  pictures enlarged more one way than the other are all sampled where the game's own levels
  would be. The built pack's copies go the same way and come out as before (two levels).
- **The launcher's own art** does not take a pack's pictures, nor does the settings menu in
  the game: both show the game's own pictures or the built pack's enlargements of them and
  nothing made by anyone else (the launcher's rule), and their drawing needs copies of exactly
  four times the size with a matching half-size one.
- **Not read**: Dolphin's graphics mods and anything else that is not a `tex1_` picture (`efb1_`, `xfb1_`
  dumps, materials, shaders, meshes, `gameids` text files, which need no reading: the folder is
  chosen by hand); DDS with other compressions (BC4, BC5, BC6H, ASTC, premultiplied DXT2 and
  DXT4) or rows padded out, cube maps, volumes and arrays; pictures past the limits above (the
  built pack's copy or the original stays). Left so on purpose (15 Dec): Dolphin's own loader
  takes none of these (its custom textures are DXT1, DXT3, DXT5, BC7 and plain texels), so no
  pack made for it holds them, and the one-channel and HDR compressions would need a meaning
  for the game's colour textures that no pack maker has been given. Graphics mods change how
  Dolphin draws (its shaders, materials and mesh replacements) and `efb1_`/`xfb1_` files are
  dumps, not replacements: nothing in this renderer could take them as they are.
- **While the game runs.** Switching the pack on or off in the F2 menu, or its **Read Again**
  button (for a pack being made: the folder's files changed), reads the folder on a thread of
  its own and puts the pack in place: the texture cache takes it at the start of its next
  frame (`TextureCache::set_community_pack`) and lets go of every texture then, so each is
  decided afresh with the new pack as it is used; the ids decided before are let go of a frame
  later, as a draw of that frame can hold one it was given just before the frame began (a
  frame can end while a draw's maps are bound). That frame carries the pack to the renderer
  (`Frame::texture_pack`, from the game's frames only); each copy asked for names the pack it
  was decided with (`HdLoader::request`; a loader is started if the game had none), so copies
  still on their way from the pack before are read from it and passed over when they come.
  A pack read after a later one was asked for is not put in place. The menu shows the folder's
  new count. The VR room keeps the pack its scenery was made with, and its copies are read from
  that one. Tested in parts (the cache's swap, the loader's, the button), and in a game
  (14 Dec, `lfcmp` batch9: a red-tinted pack of 163 textures switched on from the F2 menu at
  25 s turned those textures red from then on, the rest unchanged). Read Again tried in a game
  on 15 Dec (`C:\dev\sb4-test\readagain`): a pack of 20 files at the start, its other 162
  put in the folder at 20 s, Read Again pressed from the F2 menu at about 40 s: the menu said
  20 textures before, the log "163 textures ... (read while the game runs)" after, and the
  frames after it show the whole pack.
- **GPU memory.** The copies shown, the built pack's and a texture pack's together, take at most
  half of the graphics card's largest memory heap of its own (no less than 256 MiB;
  `SB4_HD_MEMORY=<MiB>` sets another figure). A copy that would take them past it is not put
  in place, and its texture keeps its original until it is put in place again (when its copy
  is asked for anew); the log says so once. The built pack takes about 130 MB in a level, so
  only a texture pack at a large scale comes near it. Tested for the figure, and in a game with
  the built pack and `SB4_HD_MEMORY=48` (14 Dec): said once, the game went on, the textures
  past it kept their originals.
  The game has no paletted textures (none in its
  files, none seen at run time), so palette names are held to Dolphin's rule by tests alone; and
  textures the console keeps loaded in its texture memory, which Dolphin names by those bytes,
  are not something this renderer reads (the game was not seen to use them).
- **Dumping** (`crates/hd/src/dump.rs`, `graphics.dump_textures`): every texture the game
  decodes is written once as a PNG under its name, as the game decodes it, to `texture-dump`
  beside the settings file, on two threads of its own. The folder is worked out from where the
  settings file really is and is never inside a git repository: a settings file kept in a
  checkout sends the dump to the usual settings folder, and with none of those to the system's
  temporary folder (`Settings::texture_dump_dir`; the `.gitignore` line is a second guard).
  Switched on or off in the F2 menu it starts or stops at once; started, every texture in use
  is let go of at the next frame and decoded again, so the ones on screen are written too
  (`TextureCache::set_texture_dump`). Tried in a game (14 Dec): switched on from the F2 menu
  at 25 s, 182 textures were written, the ones on screen among them.
  The game's thread never waits for the disk: pictures wait in memory up to 256 MiB, past
  which a texture is left out until the game decodes it anew (after it has gone unused a
  while, or changed). A run writes 20,000 files at most, and the first file that cannot be written (a full disk) stops the dump for the run;
  both are said once in the log. A file that is already in the folder, or in a folder
  inside it, is not written again, so a pack maker can sort them. A texture the player's pack
  has a picture for is left out, as in Dolphin. A texture with painted smaller levels is written with
  them, `<name>_arb.png` and `<name>_arb_mip<n>.png`; others with their largest level alone
  (Dolphin writes every level of every texture by default, and marks `_arb` by a measure of
  its own, so the two can differ in which textures carry the mark; a pack's file is found with
  or without it). A texture the game redraws every frame gets a file for each state, as in
  Dolphin, until the run's limit. The builder's `SB4_TEX_LOG` and `SB4_TEX_LOG_BYTES` (see *HD
  texture pack*) are development aids of another kind: a list and raw bytes, not pictures.
- **All of them at once**: `sb4-hd-pack export <game-folder> <out-folder>` writes every
  texture the scanner finds in the game's files the same way, with `index.tsv` saying where
  each is stored (3,412 textures, 3,771 files, under three seconds). A folder that already
  holds an export is filled in: files there are left alone and the index keeps their lines. `_m` is the mipmap filter
  the file that stores the texture names for it (`sb4_assets::textures::textures_and_filters_in`),
  not whether smaller levels are stored: some models store them and sample the largest alone,
  and a texture that different files sample differently is written under both names. Of 322
  textures a run into Yoshi Star Galaxy dumped, the 315 that are in the game's files all have
  the export's name; the other seven are made at run time. It refuses a folder inside a git
  repository that is not ignored there: the pictures are game data.
- **Checked in the game** with a pack made by hand from dumped textures (Mario's cap at 4x, his
  body at 2x, interface icons at 3x, 4x and 2x by 4x, a rock as a one-level DXT5 DDS, walls
  whose every level is painted a colour of its own through `_mip<n>` files, a file that is not
  a picture, and a magenta picture for a painted-level grass that must not show), with the
  built pack on and off: the pictures show, the rest keeps the built pack's copies or the
  originals, the grass keeps its own, and the walls show the same level's colour whether the
  pack's picture is 1x, 2x or 4x.
- **Overlaps with the built pack, checked in the game on 16 Dec** (Starship Mario's hub, frame
  3100 at 1280x720, MSAA 4, HD pack on or off; two runs of the same settings gave the same picture
  to the pixel where nothing moves). A pack made from a dump of the 209 textures in view, one way
  for each twelfth of them (same size, 2x, 3x, 4x, 8x, 4x wide by 2x tall as PNG; DDS BC1 at 4x and
  BC3 at 2x with all their levels, BC1 with only two levels; a file of random bytes; a PNG cut in
  half; the same texture in two folders), each tinted to tell them apart: every picture shows
  at its own size and tint, none twice or beside the built copy, no seam or flicker seen. A
  pack with only the random and cut files: the picture is identical to the one without a pack,
  on every pixel of three frames, i.e. each such texture shows the built pack's copy (the log
  says "is not used" for each, again when the texture is let go of and drawn again); with the HD
  pack off the parts that do not move equal the picture without a pack (the original). A wildcard
  `tex1_32x32_$_1.png` took the one texture of that size and format in view (the Luma's body).
  Button prompts: a pack holding every texture of the title screen in the intensity formats with
  a quarter of its alpha made the text faint, and the keyboard and mouse pictures the game paints
  into the line "Press Space and the mouse" stayed at full strength: the buttons are painted over
  the player's picture as over the built copy. Switched on from the F2 menu while the game ran
  (Graphics, Texture pack, 60 s in): the picture after the menu closed had the whole pack, as
  with it from the start; switched off again 3.5 s later: the one without a pack, as at the
  start. Names with capitals, and the other way of sampling, are in unit
  tests. With both packs and `SB4_HD_MEMORY=24` the log said once that the copies had reached
  24 MiB and the game went on through the run (4,400 pictures, no error). Not tried: a BC7 file of
  the player's in the game (a built copy's file reads the same in a test), the F2 menu's Read
  Again with a pack being changed (tried on 15 Dec).

## Launcher contract

The launcher and runtime share `crates/settings` (TOML at `%APPDATA%\sb4-recomp\settings.toml`):

- **Game**: disc image path, common-key file path or extracted-folder path.
- **Display**: window mode (windowed / borderless / fullscreen), resolution, monitor, aspect ratio
  (auto / 4:3 / 16:10 / 16:9 / 21:9 / 32:9 / custom), HUD placement (centered 16:9 / stretched to edges), HDR
  (`hdr`, `hdr_signal`, `hdr_peak`, `hdr_paper_white`, `hdr_midpoint`, `hdr_highlights`,
  `hdr_saturation`, `hdr_glow`) and the colour depth
  without it (`color_depth`: `"8"` or `"10"`); see *HDR*. The monitor is known by its own device
  path (`monitor_id`), not by `\\.\DISPLAY1`: Windows gives those names out anew as monitors come
  and go, and a game set to the wide monitor opened on the upright one beside it
  (`DisplaySettings::choose_monitor`).
- **Graphics**: framerate cap (uncapped / monitor refresh / custom), vsync (`off` / `on` /
  `half`; a file from when it was a switch says `true` or `false`, which read as on and off),
  internal resolution (`internal_resolution`: `auto`, `480p` to `4320p`, or `scale` with the
  `internal_scale` multiple, which is what a file without the key means), MSAA level (the only
  anti-aliasing; an old file's `post_aa` is left out), sharpening (0 to 100), the graphics card
  (`gpu`, by name; empty: automatic), Reflex (`reflex`: `off` / `on` / `boost`), an upscaler
  (`upscaler`: `off` / `fsr` / `xess` / `dlss`, and `upscale_quality`: `native`, `quality`, `balanced`,
  `performance`, `ultra_performance`; an unknown word reads as off and quality; offered where
  `sb4 build` fetched the kit, `hd/kits/<kit>/kit.txt` beside the launcher or in its checkout;
  see *Upscalers, motion vectors and Reflex*), anisotropic filtering, texture filtering, interpolation on/off, the FPS counter
  (`performance_overlay`: off / on / dev, see "Performance overlay"); HD textures on/off, a
  texture pack of the player's own (`texture_pack`, `texture_pack_folder`) and dumping textures
  (`dump_textures`), see "Texture packs and texture dumping". There is no graphics API
  choice: the PC build renders with Vulkan only.
- **Audio**: master, music, and effects volume; output device. The game applies all four: the
  master volume and the device at its sound output, the music and the effects volume inside
  its own sound system, where the two kinds of sound are still apart (see *Phase 6: what
  exists (audio)*).
- **Input**: for every action two bindings on the keyboard and mouse and two on the gamepad
  (`name` and `name_alt` in `[input.keyboard]` and `[input.gamepad]`), the pointer's source
  (`auto`, `mouse`, `right_stick`), the shake binding, dead zones, the trigger threshold, and
  which buttons prompts show (`prompts`: `auto`, `xbox`, `playstation`, `switch`, `keyboard`, `vr`,
  `wii`),
  what plays the second player (`co_star`: `off`, `mouse`, `gamepad`, `headset`; see *Co-Star Mode*),
  whether and how hard the gamepad shakes (`rumble`, `rumble_strength`), and an inverted stick
  pointer (`invert_pointer`).
- **Versions**: `version` is 2. A version 1 file is brought up to date as it is read
  (`InputSettings::from_version_1`): whatever still has version 1's default takes today's
  (a layout never changed, the pointer on the mouse, 15% dead zones, the 50% trigger threshold);
  everything the player changed stays, and a changed layout gains only the alternates whose
  inputs it left free. A binding the file states always keeps its input from a default the file
  does not mention, so no input ends up doing two things. A word a setting does not know
  reads as `auto`. Nothing fails on an older file, and the file is only rewritten when
  something is changed. A value that cannot be used at all (a word of a newer version, a number
  written as text) reads as its default and costs none of the others; a file that is no TOML any
  more is kept as `settings.unreadable.toml` before a new one takes its place.

- **Updates** (`[updates]`, launcher only): `check_at_start` (on), `install_by_itself` (on) and
  `follow` (`releases`, or `nightly` for the newest commit of `main`). The launcher asks
  GitHub through the git program (the repository is private and git is signed in on the player's
  PC; the launcher holds no token), and an update is the new source fast-forwarded into the
  checkout and built there with `sb4 build` from the player's own game files, since the game's
  program holds code made from the disc and can never be a release. Releases are annotated tags
  `vMAJOR.MINOR.PATCH` on `main` whose message is the notes. See `launcher/README.md`, "Updates".
  Each release on GitHub also carries a setup program for each system and `SHA256SUMS.txt`
  (GitHub adds the source at the tag itself). A setup program is `sb4` built with
  `SB4_SETUP_SOURCE` naming a zip of the tag's source (`git archive --format=zip`, so only what git
  tracks), which `tools/sb4/build.rs` puts inside it. Built with the `gui` feature (as the
  setup programs are), started with nothing it opens a small window (egui, drawn with Vulkan, Metal
  on macOS; `tools/sb4/src/gui.rs`) that asks everything on one page and says what it installs
  first, then runs itself out of sight as `sb4 setup --yes ...` and shows how far that has got;
  where no window can open, it asks in a terminal. It installs what building needs (Rust through
  rustup, its installer checked against rust-lang.org's `.sha256`; on Windows the C++ build tools
  through winget; on Linux the system's packages, with pkexec, or sudo in a terminal; on macOS
  Homebrew's), unpacks the source into a folder
  (`~/Starship` by default; `.setup-files` lists what it wrote, so that a newer one removes what
  is gone), puts the game's files in `extracted/`, builds as `sb4 build` does, makes Windows'
  shortcuts and starts the launcher (`tools/sb4/src/setup.rs`). Such a folder is not a git
  checkout, so the launcher's updates do not reach it: a newer setup program updates it. The
  Windows and Linux setup programs are built on this PC (Linux's under WSL 1, Ubuntu 24.04, so it
  needs glibc 2.39 or newer), with the crates vendored and `--remap-path-prefix`, so that no
  folder of the PC that built them is in them; the macOS one by `.github/workflows/setup-macos.yml`,
  started by hand with the tag. Never the game's program, the HD pack, the kits, the icons or
  anything else made from the game's files.
  What an update builds is chosen on the same screen (*HD Texture Pack*, *NVIDIA DLSS*) and kept in
  the checkout's `hd/choices.txt`, not in the settings (see "Build choices and build speed").
  Tried end to end on 15 Dec with a copy one commit behind a local copy of the repository
  (`C:\dev\sb4-test\upd`): following releases, `--check-updates` said no release has been
  published yet; following nightly, it named the new commit, and `--install-update` went
  through its ten steps (the HD pack and the kits already in place, so nothing was fetched),
  ending "Updated to 7918cb5 in 4 min 51 s", with the launcher, the game and SDL built anew and
  the old launcher kept as `sb4-launcher.exe.old`. That was main's updater; this branch's
  changes to it are in its texts only.

The launcher starts the game executable with `--settings <path> --from-launcher <its process
id>` and stays out of the way; when the game ends with exit code 64 (Restart Game), it starts
it again.

- **Play** (`[play]`): `in_background` (`keep_running`, `pause`, `mute`: what the game does while
  its window is not the one in use), `language` (`english`, `french`, `spanish`: the
  languages the USA disc has, see *Language*), `fast_forward_speed` (2, 3, 4 or 8, see
  *Fast-forward*; its two inputs are `[input] fast_forward_key` and `fast_forward_button`) and
  `text_speed` (`normal`, `fast`, `faster`, `instant`, see *Text speed*). On
  the Game page of the settings screen, in the launcher and in the game.

**Disc images and the game folder.** The game plays from an extracted folder and never from
the image itself. `sb4 extract`, and the launcher's Extract Disc (Game Files; and at start-up,
where with no folder the launcher asks for the folder or a disc image), write Dolphin's whole
layout: `sys/` and `files/`, and from outside the encrypted data `disc/header.bin`,
`disc/region.bin`, `ticket.bin`, `tmd.bin`, `cert.bin` and `h3.bin`, read where the partition
header says (`crates/disc/src/extract.rs`, `extract_image`). Files are written in the order they
lie on the disc: in the list's order a compressed image unpacked the same group again at each
jump (an RVZ of 8 MiB groups took ten times as long). The launcher extracts beside its program
into `game-files` (or `game-files-2`, …: never into a folder that is there), first into
`<name>.partial` with a marker file, renamed when whole; a failed one clears it away. Extract
Disc is offered only while no game folder plays. Closing the launcher during one asks first, and
Close Anyway stops it and waits up to 10 s while it clears what it wrote; restarting the
launcher is refused until it ends. A `.partial` folder left all the same (a crash, a power cut,
a clearing that outlasted those 10 s) is removed by the next extraction when it has the marker
or is empty; one that has anything else is the user's, and is left. When an extraction ends, its
folder becomes the game folder unless another was chosen meanwhile (`launcher/src/extract.rs`).
A folder counts as ready only when it has `sys/main.dol`, `sys/boot.bin`, `sys/bi2.bin`,
`sys/fst.bin`, `tmd.bin` and `ticket.bin`, none of them empty, and every file the disc's list names is there, no shorter than the list says
(a longer one is read up to that size, as a changed file may be); otherwise Game Files
says which file and to extract again (`crates/look/src/gamefiles.rs`, `missing_files`). The
game says the same in its log (`[disc] … missing or cut short …`), since it reads zeros for a
missing file. The user's own folder lacked one of the disc's 3,935 files
(`StageData/TimerSwitchingPlatformGalaxy/TimerSwitchingPlatformGalaxyUseResource.arc`), never
extracted, which is what turned this up.

Checked on 14 December 2026 against Dolphin 2609b's DolphinTool, from the USA disc: 12 RVZ
images (Zstandard levels 3 to 19, LZMA, LZMA2, bzip2 and none; groups of 32 KiB to 8 MiB; one
scrubbed) and 4 WIA images (groups of 2 MiB; none, bzip2, LZMA, LZMA2) give a folder identical
to Dolphin's own extraction, all 3,946 files; the game plays from it. Half-written images are
refused with the reason. An extraction takes 2 to 7 s for an RVZ in Zstandard or a WIA with no
compression, 40 to 45 s in bzip2 or LZMA (Dolphin itself: 150 s for the bzip2 WIA, 49 s for
the LZMA2 RVZ). Two of Dolphin's own faults, which images made with them carry: converting a
WBFS straight to RVZ or WIA asserts (`DataSizeType::Accurate`, `WIABlob.cpp`) and, if told to
go on, records the size of a dual-layer disc (9,399,959,552 bytes); convert from an ISO
instead. And DolphinTool crashes writing a WIA with groups over 2 MiB, in every compression,
leaving a half-written file. Not checked: a `.wbfs` or `.iso` with a real common key, as none
was set on this PC.

The launcher also looks after the game's save (Game Files: Import Save, Save Options;
`launcher/src/saves.rs`). The save is `GameData.bin` in the console's storage (12,448 bytes,
big-endian): a check number (the sum of the 16-bit words after it in its upper half, the sum
of their complements in its lower half), version 3, seven blocks named `user1`, `config1`, `user2`,
`config2`, `user3`, `config3`, `sysconf`, each of chunks (tag, a word, total length, contents). What the
game's file select shows of a file is in `configN` (`CONF`'s byte: begun; `MISC`: the time of the
last save as 64-bit timer ticks at 60.75 MHz since 2000-01-01) and in `userN`'s `GALA` chunk (a
record per galaxy; a mission's Power Star is the lowest bit of its record's last 6-byte entry).
These were found by changing bytes of a copy and looking at the file select. The game also
refuses a save without `banner.bin` beside it ("the data is corrupted"), so an import makes
one when there is none. The save is only ever written whole (beside, flushed, renamed), after
a dated copy of what it replaces in `saves` beside the settings file; nothing is changed while any
`sb4-game` runs.

Saves from elsewhere (checked 16 Dec 2026; no Dolphin save was on this machine, so all with
made-up files of the real layout, and the PC's own save for the game): a save is found as
`GameData.bin` in the places a console or Dolphin keeps it under a folder the player picks
(Dolphin's user folder, its `Wii`, a portable Dolphin's folder with `User` inside, the title's
folder, `data`), else in the nearest folder below it that has such places (a backup of a whole Wii
is some folders down; the search is breadth first, in name order, seven folders deep and at most
3,000 folders), or as a file of any name; the places the launcher offers as Dolphin's are the registry's `UserConfigPath`, the
system's Documents folder as the system names it (OneDrive moves it), `%APPDATA%`, and each
one's `NANDRootPath` from `Config/Dolphin.ini`. A console's `data.bin` (a Wii's SD card,
`private/wii/title/SB4E`, or exported by Dolphin) has 0xF0C0 locked bytes, then a header of its
length (0x70) and `Bk`, then locked files: the launcher recognised it by those letters at the
file's start before, which no real one has, and so called a real one "not a save of this game".
It is opened with a key file the player supplies (`wiisave.rs`; Game Files, Save Options, Save
Key File; `save_key` in the settings): 32 raw bytes or 64 hex digits, the AES key and then the
starting value that lock the first 0xF0C0 bytes. The rest of the format (the "Bk" header, then each
file as a 0x80-byte header that is not locked and its bytes, padded to 0x40 and locked with the
starting value its header holds) is read from the published description of the archive, never
tried on a real console's file (none was on this machine), and is tested against archives built
by the tests with made-up keys (`Aes128::encrypt_cbc` was added to the disc crate for that). The
file's picture file (banner.bin) comes from its locked first part. With no key, or a wrong one,
the message says so and names the other way, Dolphin's Import Wii Save; a key chosen after a
refused file tries that file again. A save marked read-only (a card's or an archive's files
come so) could not be replaced by the launcher on Windows (renaming over it is refused, deleting
it is not); the mark now comes off first, the old save being backed up before. Another program holding the file
open is said so, a zip and a `SYSCONF` are said to be what they are, and an export called
`GameData.bin` takes `banner.bin` along. The region folders 53423450, 5342344A and 5342344B are
read as the North American game's file is; whether the game takes such a save is not known.
Tried in the game (16 Dec, file select at 640x360, frames 640 to 1100): the PC's save copied
from a folder laid out as Dolphin's (`Wii/title/00010000/53423445/data`), from a portable
Dolphin's (`Dolphin-x64/User/Wii/...`), from the European folder's `GameData.bin`, and from a
file called `odd-name.bin`, each imported with the launcher's own code into a copy of an empty
storage, shows file 1 with its name, one star and date, as the storage that has the save from the
start does, and an empty storage shows none; a save cut to 5,000 bytes, or with one byte
changed, gets the game's own "The file cannot be used because the data is corrupted. Would you
like to delete the file?", which is what the launcher says of such a file before it is imported.
A save copied into the storage by hand with no `banner.bin` beside it (what one does with
Dolphin's folder open) got the same message from the game though it is whole; the game now puts
a plain picture file of the size it checks beside such a save at its start
(`hw::nand::stand_in_banner`; one of 0x72A0 bytes holding only `WIBN` was enough in a run), and
writes the real one at its next save. The game only needs the file to be there: with a `banner.bin` of
5,000 bytes, and with an empty one, beside a whole save, the game went on to the hub
as it does with a real one (frame 1380, no corrupt-save question), so a short or empty one is left alone.

**How the game saves, and how that is made safe** (`crates/hw/src/ios/fs.rs`,
`crates/hw/src/saves.rs`). Seen with file logging (`-v`) on a run that makes a save and saves
again: each time, the game creates `/tmp/banner.bin`, writes it, closes it; opens
`GameData.bin` where it is (creating it first if there is none) and writes all 12,448 bytes
into it with one write; then renames `/tmp/banner.bin` over the title's `banner.bin`. So the
picture goes through `/tmp` and a move, but the save itself is written in place. On the host:

- A file opened for writing is a copy beside the real one (`<name>.<n>.writing`, one of its
  own for each open); reads, writes and
  seeks through that handle go to the copy, and closing it flushes the copy to the disk and
  renames it over the real file in one step. A crash or power cut leaves the file as it was or
  as the game wrote it, never a mixture. A handle let go without being closed (the game ended)
  puts nothing in the file's place; a copy left by a crash is removed at a later start (once it
  is a minute old: a younger one may be another game's on the same storage), with a line in
  the log. The game never sees the copies (they are left out of folder lists and of
  the space used). If the file cannot be replaced in one step (another program holds it open
  and does not let go within a quarter of a second), the bytes are written into it as before
  (over what is there, then cut to length: never emptied first), rather than lost; if that
  fails too, closing the file fails, so the game knows.
- **The game hears what it heard before there were copies.** Every failure the file service
  reported before keeps its code: opening fails with "not found" (-106) where opening the file
  itself did (not there, a folder, marked read-only, a mode that asks for nothing, or a copy
  that cannot be made), and "invalid" (-101) for a path outside storage; a write that fails
  fails with -101; closing is fine. A handle opened only for writing reads nothing. A rename
  still replaces a target marked read-only, and a folder moved onto a file still takes its
  place, as deleting the target first did. The only new answers: a file open for writing is not deleted or moved
  (-111, "in use"), and a close fails if what was written cannot be put in place at all.
- **A full disk** (or a full quota). With no room for the copy, the file opens as it did and every write to it
  fails as it did then; with room for the copy but not for what is written, that write and
  every one after it fail. Either way closing the file puts nothing in its place: the save
  stays as it was, nothing is backed up, and the log says "the save could not be written: the
  disk is full. It is kept as it was." The same line goes into a crash report if the run later
  crashes. (Before there were copies the save was written in place, which usually needs no new
  room; now it needs room for one more copy of the save, 12 KB.)
- A rename replaces its target in one step (it used to delete the target first).
- **Backups while playing.** Before the game replaces its save, the save as it was is copied to
  `saves` beside the settings file (the launcher's folder of backups) as
  `playing-YYYYMMDD-HHMMSS.bin`: at the first save of a run, so each is the save as it stood
  before a play session, and again when the run's last one is over an hour old. Not when the
  run itself created the save, nor when what is written is what was there. The newest ten (by
  when they were written) are kept; the launcher's own (`automatic-`, `by-hand-`) are never touched. The launcher lists them
  with its own under Save Options, Restore a Backup, as "before playing". A backup that cannot
  be made is reported in the log and never fails a save.
- Checked in runs: a save made through the copy is the same file as one made in place (the
  picture byte for byte, the save but for its time and check number); with the development aid
  `SB4_DIE_IN_SAVE=<n>` (the program ends in the middle of its nth save, written and not yet in
  place) the save is afterwards the one from before, the next start clears the copy away and the
  game reads the save.

## Settings menu in the game

F2, or both sticks pressed and held a moment, opens the launcher's settings screen over the
darkened game: the same menu of pages down the left under the game's logo, the open page in
its window on the right, the button hints at the foot. It is not a copy: the screen, its pages
and the prompt that takes a key or button for a binding are one piece of code
(`crates/look/src/settings.rs`, with the rows, lists and the VR page in `page.rs`) that the
launcher draws over its sky and the game over its own picture
(`crates/render/src/settings_menu.rs`), laid out with egui as the launcher lays it out at
1280x720 (wider for a wider picture) and painted by the renderer (`painter.rs`) as the
launcher's egui renderer paints it. The look is read from the game's files on a thread of its
own (`assets::load_menu`: the fonts, the logo, the window pieces and one world sky for the
Display page's preview; the HD pack's copies when it is on), with the launcher's look
overrides.

- **Pages.** In a normal game: Display, Graphics, Audio, Controls and Game, every option the
  launcher's pages have. The VR page is offered only while the game is played in a headset,
  where the menu opens on it (see *VR theater mode*); a normal game never shows it. The Game
  page (`crates/look/src/play_page.rs`, the `[play]` table) has what the game does in the
  background, its language, the text speed, and fast-forward's speed and inputs.
- **The game holds still while it is open** (`crates/render/src/hold.rs`, applied by the window):
  the guest's clock stops (see *Threads and timing*), so the game's 60 Hz tick, its alarms and
  its sound all stop, and nothing can happen to Mario while a setting is changed. The game's own
  sound and the remote's fade out over 25 ms at the sound output (`Output::hush`: within what is
  queued there, about 40 ms, so the fade is over before the queue runs dry, which is then no
  "gap") and back in when the game goes on, once the queue has refilled; the menu's own sounds
  play all the while. The rumble stops as it does under any of the port's menus and behind
  another window (*Host input*, phase 6), and runs again afterwards if the game still wants it;
  a headset whose session is not focused takes no vibration from the game. The picture under the
  menu is the game's last frame, drawn again each time the menu's screen changes (the frame
  kept for the frames between, or, where frames are drawn as they come, the last whole one:
  `Pace::whole`). A frame the game cut in parts (seven at start-up, none seen after) is not
  drawn again, since its parts' textures and copies were made for one drawing; until there is
  a frame to draw again (F2 in the first moments) the game runs on, since the menu could not
  be drawn, and is held from the next whole frame. Frame-dump runs and windows opened with `--background` never hold
  (development aids). In a headset it is the same: the headset's frames go on showing the room
  and the screen with the menu over the kept picture.
- **In the background** (Game page, `play.in_background`): `keep_running` (the default: the game
  goes on with its sound, as before), `pause` (it holds still, as under the menu) or `mute` (it
  goes on, its sound faded out). The background is the window not being the one in use
  (`WM_KILLFOCUS`, acted on at once, not at the message loop's next turn); in a headset the
  window does not count, and the game is in the background while the player is in the headset's
  own menu (the session not focused) or the headset is not showing the game. Input is dropped
  and the rumble stops in the background whatever is chosen, as before.
- **Working it.** Up and down choose, left and right change, A, Enter or Space selects (steps
  into a page, opens a list, asks for a binding), B, Escape or Backspace goes back: out of a
  list, then from the page to the menu of pages, then out of the menu; Resume, first in the
  menu (the launcher has Back after the pages instead), and F2 close it too. The bar stays on
  the item the pointer was last over, and the keys go on from there; the open page follows only
  keys and clicks. Quit Game, last, in the window and in a headset, asks "Quit the game?"
  (what was done since the game last saved is lost) with Keep Playing chosen, and on a yes ends
  the game as closing its window does. Restart Game, above it, asks the same way and then starts
  the game again from its beginning: the window closes and the renderer is settled as for
  quitting (the pipeline cache written, the card idle; its objects are left to the system),
  then, started by the launcher (which passes `--from-launcher` and its process id), the game ends with exit code 64 and the launcher starts it again, staying behind it as it
  was, after taking in what the game's menu last wrote to the settings file; started on its
  own, or with the launcher closed since, it starts itself again with the options it was given
  (`MenuHost::restart`). Tried on 15 Dec by posting the menu's keys to the game's window: with
  `--from-launcher` the game ended with 64 and said so in its log; without, it started itself
  again with the same options. The launcher's side (64 starts the game again) has not been
  tried, as the launcher reads keys only while its window is in front. A long
  menu (the headset's, with the VR page) is set a little smaller so that it ends above the
  button hints. The mouse clicks, drags and scrolls in the window. On Controls a binding is
  taken from the next key, mouse button, gamepad button, stick or trigger. While the menu is
  open the game hears nothing, nor does it hear the press that closed it.
  The hints at the foot show the buttons of what is played on (A and B, Cross and Circle, Enter
  and Esc, a headset's controllers' A and B or, where they have no B, their menu button, or the game's own A and B), as the game's prompts do.
- **Its sounds** are the launcher's, at the launcher's levels: the same four of the game's menu
  sound effects (and a fifth for popping up, below), read with the look (`assets::load_menu`), asked for by the same page code
  (`Cx::sfx`), handed to the program through `MenuHost::play_sound` and added to the game's
  sound at its output, at the effects volume times the master volume (`crates/audio`,
  `oneshot.rs`). Popping up, however it was opened (F2, both sticks held, in a headset or
  not), it makes the game's own sound for its pause menu appearing (`SE_SY_PAUSE_ON`; the look
  has it as `open`, and the override file's `[sounds] open` can name another). The launcher
  has no such moment and never plays it. A run that plays no sound plays none of these either. The Audio page's "Test
  effects" row with its "Play a Sound" button is the launcher's alone: in the game its own
  sound is the test.
- **What changes at once**, while the game runs: the frame-rate cap, vsync, frame
  interpolation and the FPS counter (the window's pacing and overlay), internal resolution
  (the render target is made again), sharpening (in the present pass), anisotropic and texture
  filtering (the samplers are made again, `Renderer::set_quality`; forced linear filtering
  applies to the textures a draw shows as pictures, while framebuffer copies and the textures
  read as data, indirect offsets and depth,
  keep the game's own filtering, which its blurs, glows and warps are made with; a copy the game
  reads back from memory in another format becomes an ordinary texture and is filtered like one,
  which nothing in the game has been seen to do), HUD placement (the layout hooks read it every frame),
  HDR's brightness settings (max brightness, paper white, midpoint, highlights, saturation,
  glow: the output pass and the draws read them every frame),
  master volume (ramped over about 10 ms), music and effects volume (the game's own sound
  system applies them to its music and to its effects, there within about 100 ms), the sound
  output device (opened on a thread of its own while the old one plays on), every control
  setting and binding
  (`sb4_input::configure`), the player's own texture pack switched on or off and Read Again
  (read on a thread of its own, then every texture decided afresh at a frame's start, so a
  frame's textures all come from one pack), dumping textures started or stopped, HD textures
  switched off and on again in a game that started with them (the same: every texture decided
  afresh at the next frame, with the pack's copies or without), the upscaler's quality, and
  in a headset the VR settings as before. And, 400 ms after the last change to them (and
  once no mouse button holds a slider), the monitor, the resolution and the refresh rate
  (`App::place`): a framed window takes the new size in the middle of the chosen monitor, a
  borderless one covers that monitor, and a fullscreen one switches that monitor to the new
  mode, the desktop's mode going back on a monitor it leaves; the swapchain follows the
  window as when it is resized by hand, and the pace follows the monitor's refresh rate (HDR
  follows the monitor the window is then on, as when it is dragged there: its brightness, and
  HDR turned off there; see *HDR*). Tried
  on 15 Dec in a framed window (1280x720 to 1360x720 to 1360x672 from the Display page, the
  picture following); borderless and fullscreen not tried, as they take a whole monitor.
- **What waits for the next start**, each saying so in the launcher's orange note under the
  option while it differs from what the game started with: window mode (framed, borderless
  or fullscreen draw on different windows: with the title bar the game is drawn in a window
  under it), aspect ratio (the game
  reads its layout width while it sets up its cameras and layouts, and the wipe models are
  widened once), anti-aliasing (the render targets and every pipeline are made for one sample
  count), HD textures switched on in a game that started without them (no reader for the
  pack's copies was started; the note says they come on at the next start), the texture
  pack's folder (chosen in the launcher, whose folder dialog the game does not have), HDR, its format and
  the colour depth (the render target, the swapchain and every pipeline are made for one
  colour format), the upscaler and frame generation (their kits are started with the
  swapchain), the graphics card, the speakers (stereo or surround: the game's sound program
  is told once, at its start), and the game's language (the console setting the game reads
  once, at its start).
  The launcher's music switch is saved for the launcher.
- **Saving.** A change is written to the settings file at once (changes that follow each
  other within 100 ms, a slider being dragged, are written together, and whatever is left
  when the menu closes or the game ends; a write that fails is tried again a second later).
  Only the values changed are written, into the file
  as it is then (`Settings::apply_changes`), so everything else in it stays. An open launcher
  looks at the file once a second and takes in each page the game changed, unless that page
  has unsaved changes of its own (`State::follow_disk`). The menu opens on the file as it is
  then, with the FPS counter as F3 left it.
- **Development aids**: `SB4_MENU=<page>` opens the menu at the start on that page
  (`display`, `graphics`, `audio`, `controls`); `SB4_MENU_KEYS=<seconds>:<press>,...` makes
  presses (`up down left right accept back`) once the menu has been open that long, for frame
  dumps of it being worked in runs where the keyboard is not read; each press is written to
  the log with where the keys are then (page, row, and the label of the row). Presses in the
  menu's first seconds can be lost while its look is still being read: start them 4 s in. On
  the Graphics page of a game with a graphics card listed, the last rows are Dump textures,
  (where the card traces rays, Path tracing and Light bounces,) Graphics card and the page's reset. `SB4_WATCH_MS=<ms>` has the drawing thread's stage
  watch report waits from that long (400 ms otherwise); `SB4_TEX_LOG` also writes, for a frame
  of the game's that took over 50 ms to draw, how long each step took (fence, letting go,
  textures, geometry, recording, submitting, presenting), and for uploads over 20 ms where
  their time went. With `SB4_PIPELINES=wait` (as the test scripts run) the first frames of a
  new scene take 200 ms or so, waiting for their pipelines; as played they do not. `SB4_VR_MENU=1` opens the
  menu as a headset has it, with the VR page, without one; `SB4_MENU_TOGGLE=<seconds>,...`
  opens or closes it, as F2 does, at each of those times after the window opened. The game's
  log says when it holds still and for how long (`[hold]`).

## Checking pictures against the console's

A frame the game drew can be taken out and drawn by something else, so that the pictures show how
each draws and nothing of what the game was doing. `SB4_RECORD=<folder>` with
`SB4_RECORD_FRAMES=<n>,<n>,...` in the environment writes those shown frames as `<n>.dff`: the
registers at the frame's start, its commands with the display lists in place of the calls to them,
and the memory they read, where they read it (`crates/gx/src/record.rs`). They are Dolphin's FIFO logs,
so Dolphin opens them; `sb4-game --replay <folder>` draws them here, each six times
(`SB4_REPLAYS=<n>` for more: HD textures load meanwhile; what a picture takes from the one
before it settles, so compare as many times on both sides), and prints which dumped pictures are
whose. Three comparisons are worth making, each finding what the others cannot:

- Dolphin's hardware renderer at the same resolution, pixel by pixel, for wrong materials, textures
  and geometry. The two agree but for hairline edges.
- Dolphin's software renderer at the console's resolution, by large areas, for what depends on the
  resolution (the glows, painted mip levels): Dolphin drawn larger is off in the same way.
- The same frame here with the HD textures, anti-aliasing and filtering on and off.

The two renderers of Dolphin's disagree on one thing nobody seems to have measured on a console:
the software renderer spreads the colours of a triangle's corners straight across the screen, the
hardware ones in perspective, as this port does. It shows on large triangles close to the camera, as
a soft difference of up to 20 of 255 (a rock face of GoroRockGalaxy, the grass of a close-up).

Every mission but the green stars' was gone through this way on 2026-12-14 (each star and 20 to 30
places of it), with the title, the file select, the opening story, the Starship, the eight world
maps and the credits.

A frame's draws can be left out by overwriting their commands in the file with zeros (no-ops):
drawing ever more of a frame with both finds the first draw that differs.

## Phases

| # | Phase | Done when | Status |
|---|---|---|---|
| 0 | Plan, workspace, launcher kicked off in its own session | This document; launcher session running | Done |
| 1 | Disc ingestion | `sb4 info` reads the WBFS; game files extracted | Done (extracted with DolphinTool; built-in extraction also works given a key file) |
| 2 | Instruction decoding | Every instruction in the executable's text sections decodes | Done: 1,637,736 words, none undecoded in the main code section |
| 3 | Function discovery and code generation | All functions found, jump tables resolved; generated crates compile | Done: 50,013 functions, 157 switch tables, 96 code crates |
| 4 | Runtime core | Boots to the game's main loop headless, guest debug prints visible in the console | Done: the main loop runs at 60 frames per second and the game's own debug output prints |
| 5 | Graphics | GX to Vulkan: first logos, then title screen, then a full level with correct materials | Done: the title screen, file select, the opening story's 3D scenes, the Starship, the World 1 map and the first galaxy (Yoshi Star Galaxy) render at 60 game frames a second; materials were checked in every level against recorded frames (see *Checking pictures against the console's*) |
| 6 | Input, audio, saves | Playable with a controller, music and effects, saving works | In progress: input done (one Wii Remote with Nunchuk from keyboard and mouse, Xbox pads, PlayStation and other pads; prompts show the buttons of what is played on); music and effects play; saves open |
| 7 | Ultrawide | 21:9 and 32:9 with no stretching, no edge pop-in, HUD placed correctly | Done for the menus, the Starship, the World 1 map, the scenario select and the first galaxy, checked at 21:9 and 32:9 |
| 8 | Uncapped framerate | Smooth at 144/240 Hz with game speed unchanged | Done: frames between game frames by blending transforms; caps and vsync hold (144, 30, 165 Hz measured) |
| 9 | Launcher integration and polish | Launcher starts the game with its settings; performance pass | Done: the display, graphics (MSAA added), control and audio settings (the device and the master, music and effects volumes) reach the game; about 560 frames a second uncapped |
| 10 | HD texture pack | Every texture upscaled 4x per side at build time, on by default, switchable in the launcher; the launcher uses it too | Done: recipe 8 gives every texture with a picture in it a copy (3,399, the Mii face parts among them; 78 of one colour and 76 that would be the same picture keep the game's own), and the 95 of them with painted mip levels a copy for each way their levels are painted (99), made from the texture with the console's dither taken out, by four models (HDcube3 for strong lines; finer detail only where it, PBRify V4 and HDcubeDigital-A agree; HDcube-Alpha for transparency and font letters), held to what the original supports; about 50 minutes on a Radeon RX 7900 XT (1.31 GB), and a recipe 7 pack is brought up to recipe 8 in place in about 8; game and launcher load it, and the switch turns it off for both |

Honest scale: phases 1–3 are tooling and can move quickly. Phases 4–6 are the bulk of the work —
on the order of an emulator's high-level layer for this one game. Phases 7–8 build on a working
renderer. Each phase ends with something you can run.

## Build and run

```
cargo build --release -p sb4                      # the tools
target/release/sb4 info <disc image>              # disc header and partitions
target/release/sb4 extract <disc image> [--out extracted] [--common-key <file>]   # the game folder, as Dolphin lays it out
target/release/sb4 functions extracted            # function discovery statistics
target/release/sb4 recompile extracted            # writes game/code (generated, git-ignored)
cd game && cargo build --release                  # compiles the generated crates + sb4-game
cd game && target/release/sb4-game                # opens the game window (from game/)
```

**Closing does not wait for shaders half made** (16 Dec, the stress run with the game drawn as ever:
"did not close"): the compile threads were waited for, 7.2 s in one run, as one pipeline can take the
driver many seconds, and a restart waited with them. Where the program ends right after
(`Renderer::settle_for_exit(true)`) they get a tenth of a second (`Pool::leave`); what they are at goes
with the process. The pipeline cache is written all the same: it may be read while they add to theirs.
From "the window is closing" to the save whole on disk: 7,192 ms before, 114 ms after.

### Build choices and build speed

`sb4 build` builds and fetches what the player chose: the HD texture pack (`--hd`/`--no-hd`;
about 50 minutes on a fast graphics card) and each upscaler kit (`--dlss`, `--fsr`, `--xess` and their
`--no-` forms; 276, 73 and 77 MB). The choices are kept in `hd/choices.txt` (`crates/hd/src/choices.rs`;
git ignores `hd/`), written by `sb4 build` once it can begin and by the launcher's Updates screen
(the *HD Texture Pack* and *NVIDIA DLSS* rows). A part with no line is not chosen yet: on a
terminal the first build asks about each plainly, with what it is for, its size or time and a
default; with no terminal (the launcher's update, a script) nothing is asked and a part not chosen
is the HD pack where one is finished or begun (updates always went on with it, and do not start one
the player never asked for), a kit where it is fetched already, FSR and XeSS (any card), and DLSS only
on a PC with an NVIDIA card (`reg query` of the display adapters; elsewhere the NVIDIA driver's
folder). Where DLSS is chosen (the question, the launcher's rows) NVIDIA's words are said: its
licences are kept with it in `hd/kits/dlss`, its driver updater runs at each start of the game and
contacts NVIDIA, and it needs a GeForce RTX card. Turning a part off never removes anything: a
finished pack stays in use and untouched, a kit stays fetched; turning the pack on goes on in
`hd/pack.next` where its last build stopped. The update passes the build command each choice that
was made, so what the launcher shows is what is built. `sb4 build` says at its end what was
installed and what not, and how to add it; `--dry-run` says what it would build.

Before a long build starts `sb4 build` checks what has a plain remedy: cargo (also found in
`~/.cargo/bin` when the terminal's path lacks it), the game files, room on the drive for what is not on it yet (a
clean build of the three workspaces came to 3.3 GB, so 3.7 with a margin; 1 GB for a rebuild or an
update; each kit and the pack add theirs, 4 GB for the pack, only while they are missing), a folder shallow enough for Windows' 260 characters (the longest file path of the
checkout's own folders, with a short folder for cargo's files when the checkout is deeper than
110), and the launcher or game not running (their program files cannot be replaced). A cargo
step that fails anyway is read for the same causes (a full drive, a running program, a path too
long, no C++ build tools, no network) and the error says what to do.

**What a build does at the same time.** `sb4 build` fetches the kits in the process itself (the
shared `sb4-kits` crate; a step that built the pack builder's whole neural network stack, 4,082
CPU seconds, to download files), then builds the launcher (a quarter of the cores) and the game
(the rest; fewer when the free memory would not hold one compiler per core: 1 GB each, 0.85 GB
was the most seen) side by side with the kits downloading, writes both icons with the launcher as
built (not through `cargo run`, which would build it first), and builds both again, which is nothing
where an icon is as it was. Building the game's code crates alone first (`--exclude sb4-game`) left
its renderer and interface crates to the last step, serially: 88 s of a 250 s build; the game is
built whole instead. The game's build script ran `git status` without `--no-optional-locks`, which
writes the refreshed index back, a change in a file the script watches: the game's program was
compiled and linked again (10 s) at the next build after any change to a file. `game/code`
keeps a note of the game file, configuration and `sb4` it was made from, and a build with the
same ones skips the recompiler (1 to 5 s). `--sequential`, or fewer than six cores, builds one
program at a time; `SB4_BUILD_SEQUENTIAL` does the same.

Measured on this PC (Ryzen 7 5800X3D, 16 threads, shared with other builds, so the wall times
are padded and the CPU seconds, the user and kernel time of the whole process tree, are what to
compare), HD pack off, DLSS off:

| | before (main 6750e67) | after |
|---|---|---|
| tools (`cargo build -p sb4`), clean | 51 s, 332 CPU s | 112 s, 405 CPU s (+ `sb4-hd`, `zip`) |
| kits, 2 already fetched, through `cargo run` of the pack builder, clean | 587 s, 4,082 CPU s | 0.2 s |
| launcher, clean | 181 s, 851 CPU s | beside the game |
| game, clean | 291 s, 1,800 CPU s | beside the launcher |
| icons, and the programs again for them | 20 s, 47 CPU s (the launcher only) | 27 s (both programs, side by side) |
| everything above, clean | 1,142 s, 7,113 CPU s | 419 s, 3,160 CPU s |
| `sb4 build` after a change in `sb4-look` | about 70 s, 207 CPU s (+ 10 s the next time) | 52 s, 205 CPU s |
| `sb4 build`, nothing changed | 13 s | 6 s |

Tried and left as it was: `opt-level = 1` for the whole game (a clean build: 1,564 CPU s against 1,800, 13% less; but the game thread's busy time, the route from the title to the Starship with `-x`, was 5.68 ms against 5.30 ms per game frame, 7% more, one run each on a quiet PC: the generated code is the game's hot path, so the profile stays `opt-level = 2`; `codegen-units` was not tried, as the 97 code crates already fill the cores until the last 54 s, the renderer and the program itself); `debug = "line-tables-only"` in place of `debug = 1` (a clean launcher:
877 CPU s against 851, no gain); `rust-lld` (`rust-lld.exe` links the game here, with no `LIB`
set, 5.9 to 7.6 s against 7.3 to 8.2 s for the relink of the game's program with `link.exe`:
1.5 s; set as the target's linker it rebuilds every crate once, as it does build scripts, 844
CPU s for the launcher, so it was left out, and no fallback is needed); combining the tools' and the
launcher's `cargo build` (8 small crates are built twice, not the launcher's graphics stack);
one target folder for both workspaces (the game's flags, `target-cpu=x86-64-v3`, and its profile are
not the launcher's, so nothing is shared).

Game options for development: `--headless` (no window; frame-numbered presses, `--point`,
`--stick`, `--trace-gx`, `--trace-panes` and `--dump-frames` need the window and are refused
with it), `--scale <0.25-8>`
(internal resolution as a multiple of the picture's size on screen, over the settings
file's), `--aspect <w:h>` (the picture's aspect ratio, as `21:9` or a number, over the
settings file's), `--window <w>x<h>` (a framed window with that client size, over the
settings file's window mode), `--trace-panes <frame>[-<last>]` (prints every 2D layout pane laid
out in those frames, and each one the centred HUD leaves undrawn), `--vsync`, `--dump-frames <dir> [--dump-every <n>] [--dump-from <frame>] [--dump-to <frame>]`
(PNG of every n-th shown frame, starting at a frame and optionally ending at one; frames are the game's own, unless
`--dump-blend <0-1>` asks for each to be drawn that share of the way from the frame before, as
frames between game frames are; with `SB4_DUMP_STEPS=0.25,0.5,1` in the environment each is
dumped again at those shares, as `frame-<n>-0.25.png`: at 0.001 and 1, each frame should start
where the one before ended, and what does not flickers; `SB4_DUMP_ONLY=100-106,900-906` dumps
only those of the frames), `--replay <folder or .dff file>` (draws recorded frames instead of
running the game: see *Checking pictures against the console's*), `--vk-validation` (Khronos validation layer;
set `VK_LAYER_VALIDATE_SYNC=1` as well for synchronization checks), `--timeout <s>`,
`--settings <file>` (the launcher's settings file; default is the launcher's own),
`--overlay <off|fps|dev>` (the performance overlay, over the settings file's; F3 steps through them in the game),
`--hdr-calibration` (opens the window on the HDR calibration alone, in HDR whatever the settings
say, and ends when it is closed: what the launcher's Calibrate HDR starts; with HDR on, dumped
frames are what the screen is sent, 16-bit PNGs marked as PQ in BT.2020, and `SB4_HDR_SIGNAL=scrgb`
asks for scRGB where the surface offers both; `SB4_DUMP_SCREEN=1` dumps what is on the window,
scaled and sharpened, in place of the game's picture as it left the render target),
`--mute` (no sound; runs with `--headless`, scripted presses or pointing are silent anyway), `--sound`
(sound in a scripted run too), `--dump-audio <file.wav>` (writes the game's sound to a WAV
file as it plays, whether or not it is heard: with the music and effects volumes in it, and the
settings menu's sounds, but before the master volume; and what it sends to the
Wii Remote's speaker to `<file name>.speaker.wav`),
`--press <button>@<seconds>` or `--press <button>@f<frame>` (presses a Wii Remote button once
at that time or when that frame is shown, for scripted runs: `A B 1 2 + - UP DOWN LEFT RIGHT Z
C`, and `SPIN`, a shake of the remote; give several to press buttons together),
`--hold <button>:<frames>@f<frame>` (holds a button, not `SPIN`, for that many frames from that
frame on), `--point <x>,<y>@f<frame>` (from that frame on,
the remote points at x, y, each from -1 to 1 across the picture, x right and y down; until
then it points away from the screen), `--stick <x>,<y>@f<frame>` (from that frame on, the
Nunchuk stick is at x, y, each from -1 to 1, y up; any `--press`, `--point` or `--stick` makes
the run scripted only, so the keyboard, mouse and gamepad are ignored; so does `--hold`),
`--point2 <x>,<y>@f<frame>` and `--hold2 <button>:<frames>@f<frame>` (a second player, there
from the first of them on, whose remote points and holds buttons as `--point` and `--hold` make
the first player's; `--leave2 f<frame>` takes that player away again),
`--stage <galaxy>[:<scenario>][@f<frame>]` (once Mario has stood on the Starship for a few seconds,
and not before that main loop frame (counted in the game's own main loop frames, unlike the shown frames of
the other options; the hub script's request goes out at 1313), goes to that galaxy and scenario, 1 when not given, as the world
map does: the game's own request for a galaxy, then the scenario select answered as a click on
the scenario's star would; the level loads, its intro camera plays and Mario can then be moved.
Galaxy names are the folders of `StageData`, as `IslandFleetGalaxy` (Sky Station) or `YosshiHomeGalaxy` (Yoshi Star);
it needs a save that has reached the Starship hub (the scenario need not be open in it); a galaxy
that is not on the disc, or a scenario beyond the galaxy's own, is refused before the game starts;
the world maps, `WorldMap01Galaxy` to `WorldMap08Galaxy`, are gone to as the game goes to them, without a select;
it is `game/app/src/warp.rs`), `--place <x>,<y>,<z>@f<frame>` (puts Mario at that place in the
level, in the game's own coordinates, when that frame is shown; give several), `--trace-mario <frame>[-<last>]`
(prints where Mario is in those frames, for finding such coordinates), `--trace-gx <frame>[-<last>]`
(prints every draw, its textures and render state, and every framebuffer copy, with its filter and gamma, in those frames;
for draws of up to 12 indices also the screen rectangle, the TEV stages and the indirect
setup). Frame-numbered presses land at the same point every run, as long as the run keeps
pace: tracing hundreds of frames slows the game so much that parts timed in real time drift
and the route goes elsewhere, so trace a few frames per run. From storage with no saved game
(copy `game/nand`, empty `title/00010000/53423445/data` in the copy, and pass it with `--nand`),
this creates file 2 with the Mario icon and plays the opening to Peach's letter (settled from
about frame 2840): `--press A@f530 --press B@f530 --press LEFT@f770 --press RIGHT@f830
--press A@f890 --press RIGHT@f1070 --press A@f1130 --point -0.55,-0.33@f1380 --press A@f1440
--point 0.28,0.6@f1500 --press A@f1560 --point 0.5,0.78@f1800 --press A@f1860 --press A@f2300
--press A@f2600`.

**Commands to a running game.** With `SB4_CTL=<path>` in the environment, the game reads
commands from that path, one per line, so that a run is looked at and steered where it is, by a
person or an agent, instead of in a new run with other options (`game/app/src/ctl.rs`, after
mkw-recomp's `ctl.c`). On Linux and macOS the path is a named pipe, made if missing
(`echo frame > <path>`); on Windows a file whose lines the game takes and removes
(`echo frame >> <path>`). Each command answers with a `ctl:` line in the log: `frame` (the last
shown frame, as frame-numbered presses count them), `shot <file>` (the next game frame drawn, as
a PNG, as `--dump-frames` writes one, with no dump folder needed), `press <frames> <buttons>
[<held>]` (that many frames from now, the buttons, as `A` or `A+B`, pressed once, or held for
that many frames; a hold that ends lets go only of its own buttons, not of what a `--hold`
still holds) and `exit` (ends the game as closing its window does). The commands go by the
window's frames, so `--headless` reads none. The channel's first line says the game's process
(`ctl: reading commands from <path> (process <n>)`), and on Linux `SB4_PTRACER=<pid>` lets that
process and its children read the game's stacks where Yama's `ptrace_scope` is 1 (most
distributions), which otherwise lets only the game's parents in.

**Watching a run.** `sb4 watch [--log <file>] [--match <text>]... -- <game> [<its options>]`
runs the game with everything it prints in the log (`watch.log` by default) and says on the
terminal only what changes what to do next, for a person or an agent who cannot sit and look
at it (`tools/sb4/src/watch.rs`, after mkw-recomp's `tools/runner/watch.py`): the log's lines of
a failure (a crash report, a panic, a lost graphics device) and of each `--match` text;
`STALLED` when the frame has not moved on for 60 s while the game is not paused, with every
thread's stack written beside the log by `gdb` on Linux; `BLACK` when the picture has stayed
black for 2 minutes while frames come; and a last line with how the game ended. It asks through
`SB4_CTL` (a pipe of its own, removed at the end, unless one is given), `frame` every 15 s and
`shot` every 30 s, and passes `SB4_PTRACER` so that the stacks come out even when the game runs
inside another program such as gamescope.

**Path length.** Windows' linker cannot open files whose full path passes 260 characters. This
workspace sits in a deep folder, so crates with long names (naga's `codespan-reporting`,
winit's `unicode-segmentation`) push paths over the limit. The game build avoids them (shaders
are precompiled, the window is plain Win32). Build the main workspace with a short target
folder, e.g. `CARGO_TARGET_DIR=<short path> cargo test --workspace`.

`extracted/` holds the files from your own disc image (`DATA/sys/main.dol`, `DATA/files/…`),
laid out as Dolphin's Extract Entire Disc lays it out, `tmd.bin` and `ticket.bin` included: the
game does not start without them.

## Linux

The game, the launcher and the builder kit build for x86-64 Linux (`x86_64-unknown-linux-gnu`),
on Wayland or X11, with the same code as on Windows wherever the system does not matter. Where it
does, the Windows code is kept as it was and Linux has a branch of its own:

- **SDL 3, loaded at run time** (`crates/sdl`). The game's window, sound and gamepads, and the
  launcher's sound and screens, go through the system's `libSDL3.so.0` (3.2 or newer). It is
  opened with `dlopen` (one beside the program first), never linked, so nothing of SDL is needed
  to build. SDL's video is started on the thread that draws the window (SDL takes that one as its
  main thread). Its other parts (sound, gamepads) start from any thread, one at a time. Gamepad
  events are left off for the window's event loop, and the gamepad thread updates the pads
  itself.
- **The window** (`crates/render/src/window.rs`). The pacing, the menus, VR and the frame logic
  are shared. Windows' message loop and window procedure are in `window/win32.rs`, unchanged,
  and SDL's event loop is in `window/sdl.rs`. The SDL window is made with `SDL_WINDOW_VULKAN`.
  Its Wayland surface (`wl_display`, `wl_surface`) or X11 window (`Display`, `Window`) is handed
  to the renderer, which makes the Vulkan surface itself (`VK_KHR_wayland_surface`,
  `VK_KHR_xlib_surface`), as it does `VK_KHR_win32_surface` on Windows. Exclusive fullscreen
  takes the screen's mode nearest the settings, borderless covers the screen, and a framed
  window is sized in the screen's pixels. A minimised, hidden or covered window draws nothing
  until it is seen again. Keys come as USB usages (`scancode::usb`), the same physical keys as
  Windows' scan codes. The program's icon is `sb4-game.png` beside it, and the window's app id is
  `sb4-game`. SDL catches SIGINT and SIGTERM as a request to close.
- **Screens** (`crates/look/src/monitors.rs`): read through SDL, named as SDL names them (a
  second screen of the same name gets " (2)"), with the modes in pixels. The launcher starts
  SDL's video on its main thread before its own window, with SDL's signal handlers off.
- **Sound** (`crates/audio/src/sdl.rs`): 32-bit float at the device's own rate, stereo or the
  console's surround on four channels where the device has rear speakers (else folded into the
  front, as on Windows). Both Wii Remote speakers are mixed in. On the default device it follows
  the desktop's default, and opens the stream again where the new one has rear speakers and the
  last did not (or the other way). A named device that is missing, or will not take the sound,
  is played on the default until it comes back (or, as on Windows, for 30 s before it is tried
  again). SDL's sound is started again later where the desktop's sound server was not up yet.
  The launcher's own sound goes through SDL too (`sb4_sdl::Playback`), so its device list is the
  game's. On Windows it is cpal on WASAPI, as before.
- **Gamepads** (`crates/input/src/sdl.rs`): XInput is Windows', so on Linux every pad is read
  through SDL (motion, touchpad and vibration where the pad has them). The launcher reads pads
  through gilrs (evdev), as on Windows.
- **Upscaler kits**: DLSS, ray reconstruction and frame generation through Streamline, FSR 3 and
  XeSS are Windows programs. `kit_program` gives none on Linux, so the rows are not shown, and a
  settings file from Windows that names one is drawn without it, with a note saying why. Path
  tracing uses the port's own denoiser. Reflex stays wherever the driver has
  `VK_NV_low_latency2` (NVIDIA's). NVIDIA's Linux DLSS SDK was not fetched: that needs the user's
  yes.
- **HDR**: Vulkan's HDR10 colour space where the surface offers it (KDE Plasma 6 on Wayland, or
  gamescope), with the brightness the settings and the calibration give. Linux does not say
  whether a screen can show HDR, so the settings say that and leave HDR to the surface.
- **VR**: the OpenXR runtime is found the Linux way, from `active_runtime.x86_64.json`, then
  `active_runtime.json`, under `$XDG_CONFIG_HOME/openxr/1` and then each of `$XDG_CONFIG_DIRS`
  (`/etc/xdg`). `XR_RUNTIME_JSON` still comes first. Time goes through
  `XR_KHR_convert_timespec_time`. The launcher's Recenter writes a file the game looks for
  (`$XDG_RUNTIME_DIR/sb4-recomp-vr-recenter`), where Windows uses a named event.
- **Crash reports** (`crates/hw/src/crash.rs`): SIGSEGV, SIGBUS, SIGILL and SIGFPE are reported
  with the faulting address and the thread's guest state. The handler then puts back the one
  before it (Rust's, which tells a stack overflow) and lets the fault happen again. A fault on
  another thread meanwhile waits for the first one's report, as on Windows. The same signal
  sent by another program (`kill`) is not a fault: it goes on, unreported, to the handler
  before. `abort()` is
  reported too. The log's last lines are read from the file the error output goes to
  (`/proc/self/fd/2`), as the launcher sets it up (`game.log`).
- **Guest memory** (`crates/runtime/src/mem.rs`): the guest's 1 GiB of address space is
  reserved as on Windows (`mmap` with no access, then the console's two memories made readable
  and writable). An access outside them faults and is reported, as on Windows, instead of
  reading zeros.
- **Other**: the storage lock (`nand/.in-use`) uses `flock` (`File::try_lock`). Local time and
  the save's clock come from the system's time zone (`localtime_r`). The performance overlay's
  numbers come from `/proc`: processor time, memory, and the GPU's busy time where the kernel
  driver counts its time (`drm-engine-*` in `fdinfo`: amdgpu, i915; not NVIDIA's driver, nor
  Intel's xe, which counts cycles). The launcher finds a running game through `/proc/<pid>/exe`
  (one moved aside or replaced by an update included). It cannot bring the game's window to the
  front: Wayland lets no program do that.
- **The builder kit**: `sb4.sh` builds `sb4` and runs it. `sb4 build` leaves out the kits and
  SDL3.dll. It writes each program's icon as a PNG beside it (`--write-icon` and
  `--write-game-icon` take a `.png`), says where the game's SDL 3 is, and puts
  `sb4-launcher.desktop` (in the app menu) and `sb4-game.desktop` (hidden: it names the game's
  window) in `$XDG_DATA_HOME/applications` unless given `--no-desktop`. README.md lists the
  packages to install.

**What was tried, and what was not.** This PC has no Linux with a graphics card. Everything was
built and tested under WSL 1 (Ubuntu 24.04), which has no display, no GPU and no SDL 3. The
launcher's gamepads (gilrs) need libudev's headers to build: libudev-dev was installed there with
the user's yes (a link to the system's `libudev.so.1` stood in until then). The first test
machine with a GPU is to be the user's Xbox Ally X20, over SSH. Done:

- The workspace checks with no warnings for Linux, and so do its tests (`cargo check --workspace
  --all-targets --target x86_64-unknown-linux-gnu`).
- The game's own workspace, the 96 recompiled crates and the app, checks for Linux.
- Every workspace test passes for Linux (973; 6 ignored), as on Windows (985; 7 ignored), with
  the shader crate's.
- `sb4 build --no-hd` runs from start to end, in a scratch copy of the checkout. It recompiles
  the code and builds the launcher and the game in release. It writes both icons as PNGs from
  the game's files, says SDL 3 is missing, and writes the two desktop entries (into a scratch
  data folder).
- The game built for Linux runs headless (`--headless --mute`, a fresh `nand` and settings of
  its own). It boots, the DSP and the sound start, and it makes about 1100 frames in 20 s.
- Every deliberate crash (`SB4_CRASH`: `panic`, `fault`, `overflow`, `guest-fault`) leaves a
  report naming the thread. The guest's read outside its memory is told as that, so the
  reserve works. A stack overflow's report is written on the signal stack, before Rust's own
  message. A SIGSEGV sent with `kill` goes on unreported. (WSL 1 does not give the page fault's
  error code, so there a write is reported as a read.)

Not tried: opening the window (X11 or Wayland), drawing, sound, keyboard, mouse and pads, the
launcher's window and its "Playing now", HDR, VR (no headset on Linux) and the HD texture pack
builder (its crates were not fetched for Linux). Those need a Linux machine with a GPU and SDL 3.
Known risks to look at there:

- With FIFO (VSync on) on Wayland, a compositor that stops a hidden window's frame callbacks
  without telling SDL (no `suspended` state) could hold the drawing thread at present until the
  window shows again.
- The launcher starts SDL's X11 connection before winit's. libX11 1.8 and newer make itself
  thread-safe on its own, but an older one may not.
- On X11 the launcher's first size is the screen's room divided by SDL's content scale (from
  `Xft.dpi`), which is meant to be the scale winit takes too. That match has not been seen on a
  scaled X11 desktop.
- The launcher's screen list is read again only while its settings are open, as on Windows.
- Two screens with the same name are told apart by SDL's order ("X", "X (2)"), which may not
  hold from one run to the next.
- A fault is reported on Rust's signal stack (about 8 KiB, less the kernel's frame). A stack
  overflow's report fitted under WSL 1, but a processor with AVX-512 has a larger frame.

## macOS

The macOS port (Apple Silicon) came in on its own branch, `macos-port`, whose commit says what
it does. The game draws with Vulkan through MoltenVK (the loader found where Homebrew and the
Vulkan SDK put it, or `SB4_VULKAN_LIB`), in a winit window with a Metal layer. The launcher draws
with Metal through wgpu, which has no Vulkan there: the one place the port is not Vulkan only.
Sound goes through CoreAudio (cpal), gamepads through SDL 3 (`libSDL3.dylib`) or gilrs, and the
HD pack builder through Metal. Left out: path tracing (MoltenVK has no ray tracing), the
upscaler kits and frame generation, Reflex and VR.

**The macOS release work** (merged from `macos-release`): `sb4 build` ends by making
`target/release/Starship.app` (`tools/sb4/src/bundle.rs`, also `sb4 app`), with the Vulkan
loader, MoltenVK and SDL copied in, signed ad hoc; HDR through EDR (extended linear sRGB, the
headroom from AppKit); a Low latency mode in Reflex's place (two drawables, each frame started
as the one before is shown); fullscreen that switches the display to the chosen mode, given back
whenever the game is not in front; and the overlay's GPU load from the system's whole-GPU figure.
These were checked with the examples (`display_modes`, `hdr_probe`) and the tests, not yet with
the full game on a Mac.

**What was tried.** By that commit, the game, the launcher and the tools were built and run on
an Apple Silicon Mac with a stand-in for the generated code only, there being no disc on that
Mac; `crates/render/examples` (`gpu_probe`, `window_smoke`), `crates/audio/examples/sound_probe`
and `crates/input/examples/pads_probe` check the Vulkan device, the window, the sound and SDL
without the game's files. The full game, the HD pack builder and the launcher's update have not
been run on a Mac.

## Phase 4: what exists (runtime core)

`crates/hw` is the console behind the recompiled code. Run it with
`game/target/release/sb4-game [--timeout <s>] [-v]` from `game/`.

- **Guest threads** (`sched.rs`): each guest thread runs on its own host thread and a baton lets
  one run at a time. The OS's save-context, load-context and init-context routines are hooked
  (`game/sb4.cfg`); a suspended thread resumes by re-entering the scheduler function at the
  instruction after its save call. The game currently runs 13 guest threads.
- **Interrupts** (`irq.rs`, `sched.rs`): delivered at poll points (loop back-edges, interrupt
  re-enable) as nested calls to the guest's own dispatcher; the scheduler's idle spin blocks the
  host thread instead of burning a core.
- **Timers** (`timers.rs`): video field at 59.94 Hz, the decrementer (OS alarms), audio DMA.
- **Hardware registers** (`bus.rs`, `exi.rs`, `dsp.rs`, and `crates/gx`): processor interface, video
  interface, expansion interface with the clock and settings block, serial interface (no pads),
  audio interface, DSP mailboxes with boot ROM and program upload, the audio DMA (see phase 6),
  the graphics command pipe with
  full command framing (vertex sizes from the descriptors), pixel-engine finish/token interrupts.
- **System software** (`ipc.rs`, `ios/`): the IPC request/acknowledge/reply handshake, with
  services for internal storage (host folder `game/nand`, default system configuration generated
  on first run; one game at a time, which holds `.in-use` in it open; quitting waits until a save
  being written is whole, `finish_saving`), title services, the disc drive (reads served from `extracted/`), the state
  manager, idle network services, and a Bluetooth adapter that answers setup and reports no
  remotes (the controller is injected above it, see phase 6).
- **The clock**: the CPU's time base is the date to a game (ticks since 2000-01-01), and the
  console's menu sets it before it starts one. It starts at the player's own local time
  (`set_clock`), so a save has the date and time it was made, on the game's file select and in
  the launcher. It then runs with the guest clock: the time the settings menu holds the game is
  missing from it, and fast-forwarding moves it on faster, so after those a save's time is that
  much off (the date and time of the next start are right again).
- **Boot state** (`boot.rs`): the low-memory globals IOS 56 leaves for the game, including its
  MEM2 layout (arena to 0x935E0000, IPC buffer up to 0x93600000). The game sizes its largest
  resident heap from the free MEM2, so a smaller arena makes it run out of memory as soon as it
  loads its resident objects during boot.
- **Diagnostics** (`diag.rs`): guest call stacks, a listing of every guest thread and what it
  waits on, the game's own debug prints (`[game] …`), and on Windows a crash report: a host
  access violation inside guest memory prints the guest physical address and the faulting guest
  thread's registers and call stack before the process ends.
- **Crash reports that are kept** (`crash.rs`). A failure leaves a file,
  `crashes\crash-YYYYMMDD-HHMMSS.txt` beside the settings file (the newest ten are kept): when,
  the program's version (the package's, and the commit it was built from, with `+` if files
  were changed since: `game/app/build.rs`), the program and its options, what happened, the
  guest state (the failing thread's registers and guest call stack when it was running the
  game's code, and every guest thread), the settings the game started with, and the last 200
  lines of the log. Things that went wrong earlier in the run without ending it (a save that
  could not be written because the disk is full) are listed under "Noted during the run". A
  report is meant to be passed on, so the player's home folder (`C:\Users\<name>`) is written
  `%USERPROFILE%` everywhere in it: the program's place and options, the settings (also with
  TOML's doubled backslashes, forward slashes or other capitals), the log, and in its short
  8.3 form too (`C:\Users\ALSMIT~1`, which the temporary folder's path can have). Only where
  the name ends: `C:\Users\Al` leaves `C:\Users\Alex`, `Al.Smith`, `Al-Smith` alone. Checked with a crash run from a folder
  inside the home folder: no part of the home path was left in the report. What counts as a
  failure: a panic (the panic hook; the game's own fatal
  errors arrive as panics too) and any exception no handler takes (Windows' top-level filter:
  an access violation, told as a guest access when the address is in the guest's reserved
  space, a stack overflow, an illegal instruction and so on). The report is put together on
  a thread that waits for it from the start, since a thread out of stack cannot do it; the
  failing thread only hands over what happened and waits (up to five seconds; the report is
  written without a lock held, so a stalled write cannot hold the failing thread longer, and a
  second thread that fails meanwhile waits for the first report rather than ending the program
  under it). The log's last
  lines are read back from where the log goes: the file it is sent to (the launcher's
  `game.log`, a shell's redirect) or the console's own screen buffer, so nothing stands between
  the program and its log while it runs; a log piped to another program is not read. It is
  written whether or not the launcher started the game. The launcher's "The game stopped"
  message names the report the game just left (the newest in `crashes` written since it
  started the game) above the log's path. Only the first failure of a run is reported. Errors
  the game ends itself over with a message and exit code 1 leave a report too, from as soon as
  the settings are read: the game's files not found, the console that cannot be set up, sound
  or a window that cannot be had, and the renderer giving up while it runs (through
  `sb4_render::on_failure`); the guest threads are in it once the guest's memory exists. A
  panic is reported from then on too, before the machine's own hook (which adds the guest's
  state) takes over. So does the C runtime's `abort()`, which code that is not ours may call
  (a driver). Not
  covered: Rust's own abort (a panic while panicking, memory that cannot be had), which on
  Windows is a fast fail that no handler in the program sees, and anything before the
  settings are read (options that make no sense, a settings file that cannot be read: both
  say so on their own).
  Development aid: `SB4_CRASH=<panic|fault|overflow|guest-panic|guest-fault>@<seconds>` fails
  on purpose that long after the start; all five leave a report (checked from a log file and
  from a console).

## Phase 5: what exists (graphics)

Run `game/target/release/sb4-game` from `game/`: a window opens and, after about a second of
black while the game loads, shows the title screen at 60 frames per second, the same rate as a
headless run. The Khronos validation layer reports no
errors.

- **Command stream** (`crates/gx/src/stream.rs`): framing for every command, BP write masks,
  indexed transform loads, display lists, palette (TLUT) loads into texture memory, TEV colour
  and konstant registers. Register state goes to the renderer as raw word blocks (matrices,
  normal matrices, post matrices, lights, transform registers, BP registers), appended to the
  frame only when they change. Consecutive draws with identical state are merged. Display lists
  the game builds at run time are stored, not drawn: while the command processor is unlinked
  from the CPU FIFO (`GXBeginDisplayList`), writes to the pipe go to memory at the FIFO write
  pointer. The pointer wraps from the end of the FIFO to its base and raises the wrap flag
  (bit 29 of the write-pointer register), so `GXEndDisplayList` reports a list that overflowed
  its buffer, as on the console. On an unknown command byte the stream reports the last
  commands and pipe bytes.
- **Vertices** (`vertex.rs`): every attribute type, direct or indexed, fixed-point scaling,
  normal/binormal/tangent with one or three indices, matrix indices resolved per vertex; quads,
  strips and fans become triangle lists, and so do lines and points (see below).
- **Lines and points**: the hardware draws a line as a rectangle as wide as the line width
  register says and a point as a square of the point size, both in sixths of a pixel (register
  0x22), so they are not lines and points to Vulkan. The command stream makes each line segment
  (of a list or a strip) and each point two triangles whose vertices all sit on the line or the
  point and say which corner they are (`vertex::primitive`; a spare byte of the vertex), and the
  vertex shader moves the corners apart on screen (`vs_line`, `vs_point` in `uber.wgsl`). A
  line's ends are cut square to the screen, not to the line: a segment that runs more across
  than down (in console pixels) is widened up and down, any other left and right, half its
  width each way. To tell, the shader reads the segment's other end, which follows each corner
  in the buffer: a line's pipeline binds the vertex buffer a second time, one vertex on. The
  texture offset (a sixteenth, eighth, quarter, half or all of a texture, for the coordinates
  whose scale register asks for it) is added to s on a line's right or lower side and to s and
  t at a point's right and bottom, so a texture lies across them. A console pixel's width goes
  by the 16:9 picture, so lines are as wide on screen in an ultrawide picture as in a 16:9 one.
  Lines and points are never culled. All of this is as Dolphin has it from hardware tests; which
  side of a line takes the texture offset is as its hardware backends have it (its software
  renderer goes by the line's direction), and no test settles it. In the game: Mario's spin
  draws its ring as two line strips, 6 and 3 pixels wide, on every spin (before, the ring was
  disjoint Vulkan line segments). The particle library can draw points and lines with a full
  texture offset; one effect in the game's files is such a point (`SearchBeamerAttackSign00`),
  and it has not been seen drawn.
- **Kept geometry** (`geometry.rs`): most draws come from display lists over arrays that never
  change, so a run of consecutive draw commands in a list (nothing but no-ops between them) is
  decoded once, sent to the renderer as an upload into device-local buffers, and drawn from
  there in later frames by one draw per run. A run is found by the address it starts at and the
  registers it reads (descriptors, formats, matrix indices, base and stride of the arrays it
  indexes); it stays valid while its own bytes and the parts of the arrays it read are
  unchanged. Memory is watched in 256-byte chunks, hashed when first needed after each display
  list call (the game's code runs between calls and may write). A run is kept the first time it
  is seen, as the memory a level has just loaded is written once and then stays as it is
  (decoding the Starship's models again in each of ten frames, as waiting for them to settle
  did, made the game miss ten frames as it appeared). Memory that changes again soon after it
  changed (skinned vertices, lists built every frame) is not kept again until it has gone 10
  frames unchanged: those runs are decoded into the frame each time. Kept runs unused for 600
  frames are dropped, and 24 MiB a frame are added at most. `SB4_CHECK_GEOMETRY=1` decodes every kept run again on
  each use and reports differences, `SB4_NO_GEOMETRY_CACHE=1` turns the cache off, and
  `SB4_GX_TIMING=1` prints the time the command stream and the renderer's recording take, and
  each second the frames shown, their 1% low and the slowest.
  Frames hand their buffers back when dropped (`FramePool`), so building one does not allocate.
- **Textures** (`texture.rs`): all formats including CMPR and the three palette formats,
  mipmaps, decoded to RGBA8 once and re-decoded only when their bytes change (hash checked
  once per frame); unused textures are released after 600 frames. CMPR's in-between colours are
  mixed in eighths (5:3), and the see-through colour of its three-colour blocks keeps the colour
  half way between its two, as on the console: black there showed as black lines along the
  edges of leaves and grass once filtered.
- **Painted mip levels**: many of the game's textures have mip levels that are not smaller
  copies of the largest but are painted to change with distance: clouds that thin out into haze,
  cracks and grass blades that fade out over another layer. A higher resolution and anisotropic
  filtering both pick larger levels than the console does, which put the near painting in the
  distance (streaks across the skies). They are known by the average colour or alpha of a level
  being more than 12 from the largest level's (`PaintedMips`; shrinking keeps the average).
  Where the colour is painted, the level is the one a console pixel would get; where only the
  alpha is, the colour keeps its detail and the alpha alone comes from that level. The console
  works a level out its own way (`console_lod` in `uber.wgsl`): by the steps across and down the
  picture added up, along each axis of the texture, and a logarithm that goes in straight lines
  between powers of two. A GPU's formula gave another shade of haze in the skies by the angle they
  were seen at, up to half a level off. Measured with a recorded frame in which every level of a
  sky was painted its own shade: Dolphin's software renderer and the port agree to 0.01 of a level.
  The HD texture pack gives such textures a copy of each painted level (recipe 8, see *HD
  texture pack*), sampled at the console's levels in the same way.
- **Renderer** (`crates/render`): Vulkan 1.3 with dynamic rendering and push descriptors. The
  embedded framebuffer is a colour + depth render target scaled across and down to the
  picture's shape and size on screen (see Ultrawide); display copies are letterboxed in the
  window at the chosen aspect; clears from framebuffer copies; viewport, scissor (with
  offset), cull mode, depth test/write/compare, blend factors including dual-source for the
  constant-alpha path, logic ops, colour/alpha write masks.
- **Uber shaders** (`crates/render/shaders/uber.wgsl`): position/normal transform, perspective
  and orthographic projection, GX depth range, both lighting channels with all eight lights
  (diffuse, specular and spot attenuation), all texture coordinate generation modes with
  post-transform matrices, up to 16 TEV stages with swap tables, konstant selection, every
  colour/alpha input, bias/scale/clamp and the compare modes, and the alpha test. A light's
  attenuation term with a factor of zero is left out rather than multiplied: the game leaves
  garbage in the directions of lights that do not use them, and infinity times zero made those
  enemies and trees go dark now and then.
- **Emboss** (texture coordinates of kind `GX_TG_BUMP0` to `7`): an earlier coordinate, as its
  own generation left it, moved along the direction from the vertex to a light as the surface
  sees it: s by that direction's share along the binormal and t by its share along the tangent,
  both through the normal matrix and not made unit length, so their length sets how far the
  texture moves. Drawn over the unmoved texture and subtracted, that shades a relief. The light
  is one of the eight, by the coordinate's own field, which a specialised pipeline has among its
  words. As Dolphin has it. Nothing in the game uses it: none of the 1,520 models in its files
  has such a coordinate, and the game's code only ever asks for plain ones; it is checked on
  the test card (below).
- **Cut-outs** (leaves, grass, fences: an alpha test on an opaque draw): with MSAA the alpha
  test decides how many of a pixel's samples are covered, by how far the alpha is from the
  threshold over the pixel's width, instead of all or none (`fs_cutout`). Magnified textures are
  read for the test through a cubic B-spline, so the outline is a smooth curve rather than the
  texture's own steps. `tools/shaders` makes the sample mask an array in the compiled shader,
  as Vulkan requires: naga writes a single number, which crashed AMD's driver.
- **Pipelines made for one material** (`specialize.rs`): the uber shader reads what a draw does
  from the raw registers, which costs a loop and a switch at every step. The registers that decide
  the shape of the work (stages, their inputs and operations, lights, coordinate generators, the
  alpha test's comparisons, fog's kind) are also Vulkan specialisation constants; what is only a
  value is not, so one pipeline serves every draw of a material. A draw asks for its material's
  pipeline and uses the generic one until it is ready; threads of a lower priority (half the
  processors, 3 to 8) make them, three at once and those most wanted first, into a pipeline cache
  they share, apart from the drawing thread's so that it never waits for theirs. The generic ones for the kinds of
  draw the game makes (`renderer.rs`, `KINDS`) are made first of all and on every thread, as a draw has to
  wait for its own; one that no thread has begun yet is made by the drawing thread itself. All are kept in
  `pipelines.bin` beside the settings file, for this device, driver and shader only, written as the
  game ends. Should the drawing thread still stand still for longer than 0.4 s, `watch.rs` writes down
  in the log what it was doing, and whether the whole program stood still with it. WGSL has no
  such constants in naga's SPIR-V writer, so `tools/shaders` makes them out of marked private
  variables, and marks the arithmetic `NoContraction`, so that folding cannot change rounding:
  pictures are the same bit for bit either way. `SB4_PIPELINES=generic` leaves them out, and
  `SB4_PIPELINES=wait` waits for each (for frame dumps). At 3440×1440 with 4× MSAA on an RX 7900 XT
  the heaviest places found went from about 75 to 360 frames a second (Haunty Halls) and from 130
  to 700 (Space Storm).
- **Framebuffer offset** (register 0x59): taken from the viewport and the scissor, and it wraps
  around at 2048 (`wrapped_offset`). For the soft focus of its cut scenes the game draws a small
  copy of the picture at line 464, below what is shown, with an offset of 1926 for -122, copies it
  from there and blends it over the next picture. Without the wrap nothing was drawn there, and the
  pictures of those scenes were a third too dark.
- **Whole numbers**: the console multiplies colours by blend factors in whole numbers and drops
  what is left over, where a GPU rounds to the nearest, and its factor for an alpha is 0 to 256 in
  256ths. One see-through layer differs by up to 1 of 255, but a glow is dozens of them over each
  other: twenty-four around the Lumas of ChildRoomGalaxy came out 18 of 255 too bright. So the
  shader gives blending a colour for which the sum comes out as the console's: exactly where a
  layer is added to what is there (the product is known in the shader), on average where it is mixed with
  it (`rounded_down` in `uber.wgsl`). This, and the glows' six bits below, holds on every render
  target: on the 16-bit one of 10-bit colour and HDR too, since what it changes is how bright a
  glow builds up, not only how finely. (Whole numbers of 255ths are exact in 16 bits, 65535 being
  257 times 255.) HDR lights the colour as written.
- **Constant alpha** (register 0x42): the alpha that goes into the framebuffer is the constant as
  it is, also where colours are blended (`CONSTANT_ALPHA`), and blending goes by the material's own.
  The game writes alpha 0 that way with nearly everything see-through, as it counts its shadows'
  volumes in the framebuffer's alpha. Blended like the colours it left some of the count behind,
  which showed as dark wedges on the floor of Haunty Halls.
- **Depth textures** (Z textures): the last TEV stage's texel, as an 8, 16 or 24-bit value,
  replaces or offsets the fragment's depth when depth is tested after texturing. The title
  screen's first draw clears depth this way; without it nothing behind the logo was visible.
- **Framebuffer copies to textures**: a copy to memory becomes a GPU texture rendered from the
  framebuffer at the internal resolution, converted to the copy's format (all colour, intensity
  and depth formats, half-size averaging). Two-channel formats give their first channel as
  intensity and their second as alpha, depth included: a depth RG8 copy is the high depth byte
  as intensity and the middle byte as alpha, which effects such as the sky haze behind Peach's
  letter combine into a 16-bit depth (swapped, it drew a line and bands across the sky). Copies
  from a framebuffer without alpha store alpha 255. A copy replaces earlier copies it overlaps
  in memory. When the game binds a texture at the copy's address, in the format and size the
  copy is stored as, and the memory there is unchanged since the copy, the draw samples the
  copy. Copies unused for 600 frames are released. The game makes its copies in formats 7 (alpha,
  for bloom), 4 (RGB565), 5 (RGB5A3, shadows), 6 (RGBA8), 1 (intensity) and, from depth, 11; it
  reads every one back as it made it.
- **Depth copies**: a depth copy is a copy of a pixel whose red, green and blue are the depth's
  high, middle and low byte and whose alpha is 255, in any of the thirteen formats, as Dolphin's
  encoder of copies into memory has it (the one it checks against hardware). So format 3 (RA8)
  is the high byte as intensity with alpha 255, and format 6 is the 24 bits with alpha 255. The
  SDK itself never asks for format 3 from depth: its `GX_TF_Z16` is sent as format 11. Dolphin's
  older path that keeps copies on the GPU gives format 3 the middle byte with the high byte as
  alpha; the two disagree and no hardware test of this one is on record. Formats 13 to 15 are
  not formats: no copy is made of them. The game only makes format 11.
- **Copies written to memory** (`CommandStream::write_back`): the console writes every copy
  into memory, where it can be read as another texture than it was made as (a palette format
  over an intensity copy, a larger texture the copy is a part of), or by the game's own code.
  Here a copy is written to memory when a texture is bound that reads the copy's memory some
  other way than as the copy itself (another format or size, or only overlapping it), and
  nothing else has been written there since the copy was made (its memory is hashed when it is
  made): the renderer hands the copy back at the console's size, each texel the average of what
  it keeps for it (`Command::ReadCopy`, `fs_read` in `copy.wgsl`), the command stream encodes it
  in the copy's format (`texture::encode_level`) and writes it, and the texture is then read
  from memory like any other; the copy still stands in for the texture it was made as. This
  costs the game a wait for the renderer: the frame so far is sent off (before anything of the
  draw that asked is in it) and drawn first, and the frames between the game's own stop for
  that game frame. (A frame cut short is paced like a whole one, which would tell on how the
  pictures are spaced if frames were cut all the time.) If the renderer does not answer within
  two seconds three times running, no more copies are asked for. If memory under the copy has changed, the copy is gone, as on the console,
  where that would have overwritten it: in Honeyhive Galaxy the game loads small textures into
  the memory an old full-screen copy went to, the only texture seen to overlap a copy in 51
  galaxies. `SB4_COPIES=ram` writes every copy to memory as it is made and reads all textures
  from there, the console's own way (slower, and at the console's resolution): for finding a
  copy the game's code reads, and it checks the way back: on the Starship at 640×456 its picture
  is the default's but for what moves between two runs. `SB4_COPIES=gpu` never writes one. A
  frame cut short this way does not count as a picture: dumps, scripted presses and traces go
  by display copies (`Frame::picture`).
- **Glows** (`CopyDetail::Console`): for the glow of bright places the game copies its picture at
  half size, draws that small into a corner of the framebuffer, copies it, keeps what is over a
  limit, and blurs that by drawing it over itself six and eight times shifted, copying again in
  between. Made at the internal resolution, as everything else is, this came out stronger the
  higher the resolution, because fine bright detail the console averages away went over the limit:
  in Tall Trunk Galaxy the dark forest behind the tree turned white. So a copy of a part of the
  framebuffer in which nothing but earlier copies was drawn, flat, since the last copy is made at
  the console's resolution, and those draws are cut to six bits a channel where the framebuffer
  keeps six (`Draw::six_bits`), as each of them loses up to 3 of 255 on the console and they add up.
  No other copies of the game's are made that way. Compared with Dolphin's software renderer, which
  works the console's integers out, the mean difference of the picture went from 42 of 255 to 7.
- **Copy filter**: each line of a copy is a weighted sum of the line above, itself and the line
  below (registers 0x53 and 0x54: seven weights in 64ths, of which the first two lie over the
  line above, the next three over the line itself and the last two over the line below), in the
  hardware's integers, on red, green and blue (for depth: its three bytes) and not on alpha;
  with the copy's two clamp bits the line above the first is the first again and the line below
  the last the last, otherwise the framebuffer beyond the copy is read (`CopyFilter`,
  `filtered_color` in `copy.wgsl`). As Dolphin has it from hardware tests. Texture copies are
  always filtered so. (At the console's resolution this is exact; drawn finer, the lines above
  and below are read a console line away, between the render target's own rows.) The game sets a filter of its own, half the line above and half the line
  itself, for two things. One is a few alpha copies (bloom in Shiverburn and Sweet Mystery
  galaxies), which the filter leaves alone, alpha not being filtered. The other is every picture
  it shows: on the console the whole picture is blended so, one console line into the next. Drawn
  finer than the console's 456 lines that softens the picture by a console line's height, so by
  default a display copy's lines are not mixed: the weights of the lines above and below go to
  the line itself, which keeps how bright the filter makes the picture and nothing else (as
  Dolphin does by default). `SB4_COPY_FILTER=console` mixes them as the console does.
- **Gamma**: a display copy raises each colour channel to the power 1 / gamma (bits 7 and 8 of
  the copy command: 1.0, 1.7 or 2.2); Dolphin finds the hardware does not do this for copies to
  textures. The game never sets one. A display copy goes through one more pass (`fs_show`) when
  it has a gamma, when its filter makes the picture brighter or darker, or when its lines are
  to be mixed; any other, the game's own among them, is shown as it was drawn, at no cost.
- **Test card** (`SB4_GX_CARD=1`, `crates/gx/src/card.rs`): draws, over every picture shown, what
  the game itself seldom or never draws: fans of lines 1, 3, 6 and 10 pixels wide, a strip,
  blended lines, lines and points with texture offsets, points of five sizes, and an embossed
  rectangle, with a texture it copies from the framebuffer. Its pictures are the same bit for
  bit with generic and with specialised pipelines. `SB4_GX_CENSUS=1` prints, once each, the
  less common things a run meets: line and point draws with their sizes and offsets, emboss and
  colour coordinates, every kind of copy with its filter and gamma, and copies written to memory.
- **Indirect texturing**: the four indirect lookups, the three matrices with their scales, the
  S and T dynamic matrices, biases, wrapping, adding the previous stage's offset, and the
  bump-alpha raster channels, all in the hardware's fixed point. The opening story uses it on
  most surfaces and for heat-haze effects over a framebuffer copy.
- **Fog**: all five fog functions, perspective and orthographic, and range adjustment. None of
  the screens reached so far turns fog on, so it has not been compared against the console.
- **Shutdown**: exit requests from any thread go to the window thread, which waits for the GPU
  and destroys every Vulkan object before the process ends. (Exiting while the window thread
  was inside the driver left processes that Windows could not finish terminating.)
- **Framebuffer reads by the CPU** (physical 0x08000000–0x08FFFFFF, `GXPeekZ`/`GXPeekARGB`;
  `crates/gx/src/peek.rs`). The game reads its own picture as it is drawn, from three callbacks
  the graphics processor's tokens call: the alpha of 17 points on the sun (how much of it is
  hidden, which the lens flare goes by) and the depth under each star pointer (what it points at).
  What is asked goes with the frame, at the token's place among its commands; the renderer reads
  the pixels as it draws the frame the first time (a resolve of their area with MSAA) and hands
  them back once the card has drawn it, so the game does not wait: it is given the answer to the
  same question two or three frames ago, or far away and black where there is none. Before
  (until 15 December 2026) the answer was always far away and opaque: a sun behind a planet shone
  through it. `SB4_GX_CENSUS=1` prints the kinds of answers as they first come. Writes are ignored.

### Performance overlay

The FPS counter (`graphics.performance_overlay`: `off`, `fps` or `dev`; F3 in the game steps through
them, and `--overlay` sets it for a run) is drawn by `crates/render/src/overlay` over the finished
picture, on the swapchain image of every frame that is shown, so it is sharp at the window's own
resolution, appears between game frames too, and is never part of a framebuffer copy or of a frame
dump of the game's own picture. With a dump running, the overlay's frames are dumped as they are on
screen instead. Everything it draws comes from the game's files, read when it is first switched on:
the HUD's gold numerals (`NumberFont`) and the menu lettering (`MenuFont64`) for the compact counter,
the message font (`MessageFont26`), the name plate, its outline and the dotted rule for the panel, and
the white fill texture for bars and the graph. If a piece cannot be read the overlay stays off and the
log says which, and nothing is measured then either. An unknown word in the settings file reads as `off`. While it is off nothing is measured (unless
`--frame-log` is writing a log, which reads the same GPU timestamps); on, it costs about 35 µs of the
render thread's time a frame.

- `fps`: the frame rate (frames shown a second over the last second), in the top left
  corner, refreshed
  four times a second.
- `dev`: a panel at the left with the frame rate now and on average, the 1% and 0.1% lows (the
  average frame rate of the slowest 1% and 0.1% of the frames of the last 8 seconds, at least one
  frame; `crates/perf/src/stats.rs`), game speed (game frames a second against 60), the pictures
  the renderer draws a second (*Drawn*) and what makes the rest where there is frame generation
  (*Frame gen*: `FSR x2`, `DLSS x2`, `FSR idle` while it makes no pictures, `off`), frame time now,
  on average and worst, a graph of the last frame times with lines at 16.7 ms and at the display's
  refresh interval (the top of the axis is printed), where the time goes per frame (the game thread, its hand-over waiting for room in
  the renderer's queue, the render thread, the GPU), processor use of the process and of its
  busiest thread, graphics card use and memory, memory committed by the game (its private bytes) and used by the system, and
  resolution, MSAA, presentation mode, draws and triangles.
- Measuring (`crates/perf`): the game thread's time for a frame is the time from the end of its last
  hand-over to the start of the next, less the time all guest threads were idle (`sched::idle`, waiting
  for the retrace); the hand-over's own wait is the queue wait. The render thread's time is that of
  its frame call less its waits (for the GPU, the swapchain image, the screen). The GPU's time is
  from timestamp queries: the work of the frame up to the picture being put on the swapchain image
  plus the rest from after the wait for that image. GPU use is Windows' own per-process counter
  (the busiest engine, as Task Manager shows), or those timestamps over wall time where Windows
  has none. Memory budget is `VK_EXT_memory_budget`. Processor, memory and graphics counters are read
  twice a second by a thread that runs only while the overlay is on.
- **With frame generation** (see *Frame generation*): everything but *Drawn* and the game's own
  speed counts the pictures the screen is given, the generated ones too: the rate, the average,
  the lows, the frame time and the graph (a generated picture is half the time between two drawn
  ones, so the frame time reads 8.3 ms for 60 drawn, not 16.7). *Drawn* is the renderer's own
  pictures, those between game frames from Starship's interpolation counted (each is shown).
  Which pictures were generated comes from what the swapchain says it has shown since the last:
  FSR's swapchain gives a running count of the pictures it has handed on, generated ones with the
  game's (`FsrChain::shown`; the count the log at the end gives), read after each present; where
  the count runs a picture behind, the next report is for two, and the time between is shared out
  between the pictures (`generated_flags`, `FrameGen::presented`), so a frame generation that
  pauses (no picture from the upscaler, as with the settings menu open) is one picture a frame
  again at once and is said so (`FSR idle`). DLSS's is Streamline's own count. Frame generation
  that fails shows `off`. The count is of pictures handed to FSR's own presenting thread, which
  paces them: what the screen finally shows of them cannot be asked of it, and no counter of the
  operating system's was read. While frame generation makes pictures, the graph is drawn once
  with the numbers (four times a second) and not moved with every picture, as the picture made
  between two others from their pictures would carry the bars twice, blended.
  Checked on the RX 7900 XT, 1700x720, FSR with FSR frame generation, the hub, 100 s
  (`--frame-log`): the panel read 120.6 shown, 59.4 drawn, `FSR x2`, and the log's own last
  second 59.5 drawn; the average over its 8 seconds 116.4 against 2 x 58.2 from the log, and the
  log at the end 9,296 shown for 4,683 drawn. Without it `Drawn` and the rate agree and the share
  generated is 0. Not seen: the generated pictures themselves (a frame dump has the game's pictures
  only, and the runs are on a hidden desktop), so that the overlay stays sharp and does not ghost in
  them is by its design (it is left unmoved between two numbers' readings), not by looking; the
  proper way, composing the interface over the generated picture in FSR's present callback, is not
  done.

### Still open in phase 5

- **A copy read by the game's own code** is only in memory with `SB4_COPIES=ram`: nothing tells
  when the game's code reads memory. No such read is known. Likewise what is left of a copy
  that a later copy covers in part is not in memory without it.
- **The console's blend of the pictures it shows** (see the copy filter) stays off by default,
  by the user's decision. The Graphics page's **Console line blending** (`console_line_blend`)
  turns it on, in the launcher and at once in the F2 menu (`Renderer::set_line_blend`); not yet
  looked at in a running game.
- **Not seen in the game**: points, texture offsets on lines and points, emboss, a copy read
  another way than it was made, a gamma. They are checked on the test card and by unit tests,
  not against a picture from the game.
- **HDR by eye**: HDR output is built and measured from dumped frames (see *HDR*), not yet
  seen on a screen. With HDR off the output is 8-bit SDR as before, and with Windows HDR on,
  Windows maps that into HDR itself (screenshots of the window come out grey).
- **HDR, a logic operation on the render target** works on the divided signal, not on the
  console's bits; no draw seen in the game uses one. **Fog** and the colour a copy clears to
  are the console's, up to white.

## Phase 6: what exists (input)

One Wii Remote with a Nunchuk on channel 0, played with the keyboard and mouse or a gamepad,
and for a second player a remote alone on channel 1 (see *Co-Star Mode*).

- **Host input** (`crates/input`): the window thread reports keys, mouse buttons, cursor and
  focus; gamepads are read when the game reads its controller. Each action counts by whichever
  of its bindings is pushed furthest. Rumble goes to XInput gamepads, if the console's rumble
  setting is on and the port's own is (`[input] rumble`, Controls' "Vibration"), at the strength
  of `rumble_strength` (10 to 100% of the motors' speeds). It stops while the port's menu is
  open or the window is behind another, and starts again after if the game still runs the
  motor. A headset's controller follows the switch and the menu too, whatever window is in
  front, at its own fixed strength. The second player's gamepad is left
  still: the motor is the first player's remote's. `invert_pointer` ("Invert stick pointer up
  and down") turns the stick's pointing over for both players. Checked by unit tests of when it
  shakes; the motors' speeds are not tested, and it was not felt on a gamepad.
- **Gamepads**: Xbox pads and whatever presents itself as one through XInput (`xinput.rs`), up
  to four, combined. DualShock, DualSense and other controllers Windows knows as game
  controllers but XInput does not serve are read through gilrs (`other.rs`), as the launcher
  reads its gamepads: it names their buttons by position from its table of controllers, so
  Cross is where A is. A pad the system itself presents with the Xbox layout is left to XInput,
  so it is not read twice. A pad's kind (`PadKind`: Xbox, PlayStation or Switch) comes from its
  USB vendor (Sony's, Nintendo's) or its name. Plugging in and pulling out work while the game runs: an empty
  XInput slot is asked again every second, gilrs reports arrivals, a pad that arrives starts
  with the motor as the game wants it, and nothing stays held from a pad that left. When the
  pad being played on (one that was touched, not merely connected) has been gone for a second
  and a half with no other connected, + is pressed once, which pauses the game (it also closes
  the pause menu if that happens to be open). A pad that fails to answer once and is back
  within that time pauses nothing.
- **The device in use** (`device.rs`): the one touched last, where a touch is something done
  on purpose: a key or mouse button, a pad's button, a trigger past 30%, a stick past half way.
  Moving the mouse is not one, nor a stick resting off centre. Another device takes over only
  once the one in use has been left alone for three quarters of a second, so a stick held
  while the mouse shoots does not make prompts flicker. Before anything is touched, a connected
  gamepad is taken to be what will be played on. A PlayStation or Switch pad touched in the same
  moment as an Xbox pad counts as the one in use: the Xbox pad moving with it is a tool (Steam Input
  and the like) presenting that same pad as one.
- **Pointer**: `auto` (the default) follows whichever of the mouse and the right stick moved
  last; the stick, pushed past half way, takes the pointer over from where the cursor had it,
  and the mouse takes it back by moving while the stick is not pushed so. A tremble of the
  mouse (under a pixel and a half) or a stick resting off centre does neither. Played on a gamepad with the mouse
  not over the picture, there is a pointer from the start, in the middle, since the game's
  menus are worked by pointing. The stick moves the pointer at up to 1.2 picture widths a
  second, by the push to the power 1.8 (a small push is slow enough to stop on a star bit),
  as far on screen down as across, times the pointer speed setting; its click puts the
  pointer back in the middle unless it is bound. The pointer setting's `right_stick` is called
  "Gamepad" on the page: the gamepad's turning and touchpad move that pointer too (below).
- **Motion and touchpad** (`crates/input/src/motion.rs`, `sdl.rs`; the Controls page's "Motion
  and touchpad"): a PlayStation or Switch pad's motion sensors and touchpad do what the Wii
  Remote's did. They are read through SDL 3, loaded at run time from `SDL3.dll` beside the
  program and from nowhere else (not linked; 3.2 or later). `sb4 build` puts it there as its
  last step (`tools/sb4/src/sdl.rs`; alone, `sb4 sdl`). It downloads SDL 3.4.22's official
  Windows release once into `sdl/`, checks the zip against a pinned SHA-256, unpacks the DLL,
  and copies it beside `game/target/release` (and `debug` when that folder exists) only where
  the file there differs. A failed download leaves the build done, with a note. No copy is in
  the repository. With SDL there, SDL reads every
  gamepad XInput does not, and their motors run as XInput's do; without it, gilrs reads them as
  before, with no motion, touchpad or vibration, and the log says so once. XInput's own pads
  are left out of SDL's (those SDL marks in their GUID as read through XInput, and those it
  calls Xbox pads), so none is read twice; whether every third-party XInput pad is caught so
  is taken from SDL's source, not seen. SDL runs on a thread of its own that reads the pads
  every 4 ms: SDL watches for pads coming and going through a window only its own thread can
  look at, and the input host is asked for pads from both the game's thread and the window's.
  The game is given the mean turning since its last read and the push furthest from the pad's
  weight (so no shake between two reads is lost). Two pads of one name are told apart, the
  second called "… (2)", so the second player's is known by name. A running motor's order
  (a quarter second long) is given again every 0.1 s, and the motors stop when the game has not
  read its controller for half a second; meanwhile nothing is gathered either, so a swing or a
  shake in a menu is not the first thing read after it. A pad whose motor SDL refuses is not
  asked again. Only the loading of the library is waited for: SDL starts its drivers on its
  thread, and if it fails to start, gilrs takes over at the next read. At exit the program waits
  (at most a twentieth of a second) for the motors' stop to be given. While the gamepad points:
  - `motion_pointer`: turning the pad moves the pointer. A turn of 35 degrees crosses the
    picture at `motion_speed` 1 (0.25 to 4); up and down by the same angle on screen. The turn
    to the side is taken about the room's up (from the accelerometer, followed over a quarter
    second, from pushes within 0.3 g of the pad's weight: a swing or shake is no news of up),
    not the pad's own, so a pad held tipped up or stood on end still points across when turned
    to the side; up and down is the pad's own pitch (a pad rolled right onto its side is not
    followed across). Turns slower than 2 degrees a
    second are shrunk (the slower the more), so a held hand's tremble does not shake the
    pointer. The gyro's own error is learnt while the pad lies still (under 2.3 degrees a
    second, feeling only its weight, for 0.6 seconds), following over two seconds. With the
    automatic pointer, a turn faster than 40 degrees a second takes the pointer from the mouse.
  - `touchpad_pointer`: a finger drawn across the touchpad drags the pointer, the whole pad
    being the whole picture; a finger put down does not move it, so lifting and putting down
    again carries on from where it was (a trackpad, not a second screen).
  - `motion_shake`: a push more than 1.4 g beyond the pad's weight (2.4 g in all) is the
    remote's shake, held 0.15 seconds.
  The second player's gamepad points by its own turning and touchpad the same way, and shakes
  by its own shake. Checked by unit tests only (the axes and signs from SDL's own description
  of them); not tried with a pad in hand.
- **Status records** (`crates/input/src/kpad.rs`): the game reads its controller only through
  the Wii Remote library's `KPADReadEx`, which is native (`game/app/src/remote.rs`). Each read
  returns the samples since the last read at the library's 200 Hz: buttons with press/release
  edges and auto-repeat (KPAD's own counter, kept in its block so `KPADSetBtnRepeat` resets
  it), the accelerometers at rest or in a
  shake burst, the pointer gliding to the target, and the Nunchuk stick and its shake.
- **Tilt** (`crates/input/src/tilt.rs`, `hle_core_pad_acceleration` in `game/app/src/remote.rs`):
  the Star Ball is rolled by tilting the remote held upright, and Fluzzard is flown by tilting
  it held flat. The stick that moves Mario (or the keys bound to it) stands in: it says how far
  the remote is tilted. The records above keep saying "at rest", so a push of the stick is never
  taken for a shake. Instead the one function the game's code asks the remote's acceleration
  through (`MR::getCorePadAcceleration`, 80029f20) is hooked. It has four callers in the whole
  game and each is known by where the call returns to: the Star Ball's tilt reader (through a
  jump from 804407c0, so the return is 80440974) and the picture in its lesson (804480d0),
  Fluzzard's flight (80430808) and his lesson (80432258). Each is given the acceleration of a
  remote held its own way and tilted as far as the stick is pushed; any other caller gets the
  game's own answer. The numbers are the game's: the Star Ball's reader (804408c0) measures two
  angles, with nothing under 5 degrees and everything at 25, about a rest position that leans
  10 degrees towards the screen; Fluzzard's pitch is the remote's nose between 49 degrees up and
  37 down, level flight being 25 up, and his bank the sine of the roll, of which a full push
  gives 0.9 (0.8 in a full dive, where the nose takes more of the one g). Stick forward rolls the ball forward and puts Fluzzard's nose down. The tilt
  follows the stick at six full pushes a second, so a key does not throw the remote over in
  one frame. Checked in the game with scripted runs (`--stage TamakoroSliderGalaxy` and
  `JungleGliderGalaxy`): the ball rolls forward and to the right with the stick, and
  Fluzzard's lesson ticks off "level" with the stick at rest, "tilt left" with it pushed left
  and the nosedive with it pushed forward. Not checked: a whole glide to the goal, the two
  other tilt galaxies, and how it feels in the hand.
  - **A gamepad that feels which way is up** (a PlayStation or Switch pad through SDL;
    `motion_tilt`, "Tilt the gamepad to steer", on by default) tilts the remote too: its lean
    (rolled right, tipped forwards: `motion::lean`) from how it was held when the ride began
    (the first read after a second without one, so after a menu or a cutscene too) is a push
    of the stick, 25 degrees (the Star Ball's full tilt) a full push, the first 2 degrees
    nothing (`tilt::stick_of_lean`); added to the stick's own push, as far as a full one.
    Which way is up follows the pad's turns at once by its gyro, and settles on its weight
    over a quarter second (a swing or a shake is no news of it), so a quick lean is not a
    quarter second late. Not tried with a pad in hand: the feel, and the 25 degrees, are the
    remote's numbers, not tuned for a pad.
  - **A headset's right hand** tilts it the same way, under the same setting: its lean is read
    from the turn of its aim pose (`lean_of` in `crates/xr/src/controls.rs`: which way is up as
    the controller sees it, with a pad's axes: x to its right, y out of its top, z back to the
    hand), so rolling it right is a push right and tipping its nose down a push forwards, from
    how it was held when the ride began. Turning it left or right, as when pointing, is no
    lean. Played in a headset its lean is taken before a gamepad's, which left lying beside
    it would lean the same way all the while. Not tried with a headset on.
- **Connection**: on the first read the game's own connect and Nunchuk callbacks are called,
  as the library would when a remote pairs. `WPADProbe`, `WPADGetInfoAsync` (full battery, the
  speaker as the game switched it), `WPADControlMotor` and the speaker functions (see the audio
  part) answer for channel 0, and for channel 1 while there is a second player; channels 2 and 3
  have no remote. The Bluetooth stack underneath never sees a remote.
- **Co-Star Mode** (`[input] co_star`, the Controls page's "Co-Star Luma"; `Host::sample_second`
  in `crates/input`, channel 1 in `game/app/src/remote.rs`): the game's own second player, who
  points at the screen and whose Co-Star Luma holds enemies still and brings Mario coins (A),
  shoots Star Bits (B) and spins (a shake). All of that is the game's; the port only gives it a
  second Wii Remote, one with no Nunchuk. `mouse`: the cursor is that remote's pointer, the left
  button A, the right button B, the middle button the shake; the first player keeps the keyboard
  and every gamepad, bindings to mouse buttons do nothing meanwhile, and the first pointer is
  the right stick's. `gamepad`: the second gamepad connected is the second player's and no
  longer the first's: either stick moves the pointer (a stick's click puts it back in the
  middle), A (Cross), the right bumper or the right trigger is A, B (Circle), the left bumper or
  the left trigger is B, X or Y (Square or Triangle) the shake. `headset`: a VR headset's hand
  controllers, for a second player who wears the headset while the first plays on the
  computer's screen with everything else: the right hand points at the screen in it, its lower
  button (A on Touch and Index, the trackpad's press on a wand) is A, its trigger B, its upper
  button or a swing of either hand the shake, as they are for a first player in the headset
  (`Host::hands` hands the reading to the second player, so the device in use is never the
  headset then, and the first remote gets nothing of it). These are fixed, not bindings.
  While the port's menu is open or the window is behind another, the second remote is there and
  does nothing (the mouse's points away from the screen, the gamepad's pointer stays put); the
  headset's goes on with another window in front, as the first player's does. The
  second player's gamepad is known by its name from then on, so it stays that player's while
  the first player's is pulled out and put back. Two gamepads of one make are told apart by
  the names they are read with, through SDL and through gilrs alike: the second connected is
  "… (2)" for as long as it stays connected.
  A gamepad that joins the one being played on is the second player's wherever it comes in
  the list (XInput's gamepads come first): the first player's is the one that was connected
  alone, or failing that the one played on last. With the mouse as the second player the
  system's cursor is hidden over the picture, whatever the pointer setting. The remote is announced to the game on channel 1 as the first is on channel 0 (the
  connect callback in KPAD's block for the channel, `0x80750a00 + 1672 * channel`, then the
  extension callback of WPAD's block, found through the table at `0x80791c10`, saying "nothing
  plugged in"), its records say "remote alone" (`Synth::core`), and when the player goes (the
  setting is switched off, or the gamepad is pulled out) the same connect callback is called
  with "no controller". Each channel has its own auto-repeat state, record builder and speaker
  link; only the first remote's speaker is heard (the PC has one queue for it, and two remotes'
  packets end to end in it would stretch and cut each other), the second's takes its commands
  and packets silently. Checked in the game with a
  scripted second player (`--point2`, `--hold2`, `--leave2`): on connecting, the game shows its
  own "Things you can do in Co-Star Mode" card, then the P1 and P2 pointers and the orange Luma;
  pointed at a coin with A held, the Luma fetched it and Mario's coin count went up; on leaving,
  the second pointer goes. Not checked: the mouse and a second gamepad in the hand (their
  mapping is covered by unit tests only), freezing an enemy, shooting Star Bits and the spin.
  With the mouse as the second player, a first player on the keyboard moves the first pointer
  with I, J, K and L (`POINTER_KEYS`), where they are not bound.
  - **The second player's buttons** in the game's text: the messages that tell that player
    what to press use the first player's pictures of A, B and the remote (the shake). Seven
    do: the pause menu's five pages on Co-Star Mode (`Layout_P2Manual`), the guide shown as
    the second player joins (`SupportPlayGuidance_Text`) and the Starship Luma's word on what a
    friend can do (`Tico061`). While there is a second player they are handed to the game
    (as the rewritten messages are, see *The game's text* under *Button prompts*) with three
    other pictures in those places, and in the words for that player's kind of controller.
    The three are glyphs of the picture font that nothing of the game's uses (pictures 34, a
    blank cell; 22, the Home button; 20, a party hat): found by going through every message
    in the three languages, and every layout, model and the program for a text code that
    draws them. The prompts paint them with what plays the second player
    (`sb4_input::second_prompts`, `prompts::second_symbol`): the mouse's left, right and
    middle buttons; the second gamepad's A, B and X, in its make's pictures (or the make the
    prompt setting names); a headset's controllers as for the first player. With the `wii`
    setting both players have the game's own pictures, and with no second player the
    messages are the first player's and the three glyphs keep the game's art. Checked by unit
    tests (the glyphs painted, the messages' pictures); not yet looked at in a run.
  Not done: the second remote's speaker sounds are not played.
- **The remote counts as used at every read.** The console dims the picture five minutes after a
  remote was last used (`VIGetDimmingCount`, 805c5ad0, reaches 0), and the game then turns its
  sound down, the music to a third and effects and voices to a quarter (800799f0). On the
  console the Wii Remote library resets that clock (`VIResetRFIdle`, 805c5c80); here it sees no
  remote, so the sound went down five minutes into play and stayed down.

### The default layouts, and why

Every action has a main binding and an alternate, on each device (`crates/settings/src/
bindings.rs`). What changed from the first layouts, with the reason:

| Action | Keyboard and mouse | Gamepad (Xbox / PlayStation names; a Switch pad's go by position) |
|---|---|---|
| Move | W A S D; the arrow keys | Left stick |
| Jump (A) | Space; Enter | A / Cross; RB / R1 |
| Star bits, Yoshi's tongue (B) | Left click; Backspace | RT / R2; B / Circle |
| Spin (shake) | Right click; E | X / Square; Y / Triangle |
| Crouch (Z) | Left Shift; Left Ctrl | LT / L2 |
| Camera behind Mario (C) | C; middle click | LB / L1 |
| Camera left, right (D-pad) | Z, X | D-pad |
| Look around, camera back (D-pad up, down) | R, F | D-pad |
| Pause (+) | Esc | Menu / Options |
| Minus | Tab | View / Create |
| 1, 2 | 1, 2 | not bound (the left stick's click is fast-forward, held) |
| Pointer | the mouse | Right stick; its click re-centres |

- **Pause on Esc** (was Enter): where a PC player looks for it. F2, F3 and Alt+F4 are the
  port's own and no default uses them.
- **The camera on Z, X, R, F** (was the arrow keys): the right hand is on the mouse, which
  points, so the camera has to be under the left one, beside WASD and C.
- **The arrow keys move, Enter is A, Backspace is B** (alternates): the game's menus and the
  walk to a level can be done from the keyboard alone, and B goes back in the game's menus as
  Backspace does in the port's.
- **E spins, Left Ctrl crouches** (alternates): the spin is the most used move after the jump
  and should not hang on a mouse button alone.
- **The gamepad after the game's own release for a gamepad**: two buttons jump and two spin,
  the triggers crouch and shoot. Y and B were the 1 and 2 buttons before, which the game does
  not use with one player: none of its 1,807 English messages shows either. They stay
  bindable, and unbound on the pad.
- **B / Circle is B**: it shoots, and it is the button the game's menus go back with. The
  trigger is the main binding, so that is what prompts show ("RT Back" in a menu, "RT" where
  star bits are taught); swapped in the Controls page, they show B instead.
- **RB / R1 is A as well**: with the right thumb on the stick that points, it is the only
  way to hold A on what the pointer is over, which Pull Stars need.
- **Pointer `auto`** (was `mouse`): a gamepad player had no pointer until they found the
  setting. See above.
- **Dead zones 20%** (were 15%): a worn stick rests further out than 15% (XInput's own advice
  is 24% and 27%), and a drifting stick walks Mario and pushes the pointer. The travel beyond
  is rescaled, so nothing is lost at the rim.
- **Trigger threshold 35%** (was 50%): star bits are shot by tapping the trigger.

The Controls page (launcher and F2 menu) lists the actions by what they do, each with the
game's picture of the Wii control it is, and four fields: the keyboard's two and the gamepad's
two, named as the connected pad names them (A or Cross). An input taken for one action leaves
the action that had it, and a message says which and whether that action has another input
left; under the table a line names any action nothing does. Each device has its own reset.
"Swap A and B", under the gamepad's columns, swaps the pad's bottom and right face buttons
wherever they are bound (`sb4_settings::swap_face_buttons`): on a Switch pad, whose A is on
the right, the A button then jumps as the Wii Remote's A does, and the prompts say A. Pressed
again, they go back.
F2, F3 and F4 are not taken as bindings (the prompt says so and waits for another key).

## Phase 6: what exists (audio)

At boot the game uploads its audio program to the DSP. Its hash (`d643001f`, by Dolphin's
"HashEctor") marks it as Nintendo's "DAC" program in the version Super Mario Galaxy 1 and 2 use
(samples in main memory, six mixing channels per voice). `crates/audio` runs it at a high level,
ported from Dolphin's `Zelda.cpp` (GPL-2.0-or-later).

- **Mail protocol** (`dac/mod.rs`): command batches acknowledged with a sync mail each; a render
  command mixes 0x50-sample frames (seven per command here) as the game releases each group of
  16 voices, acknowledges every frame, then sends "frame end" and waits for "continue". The
  mailbox raises the DSP interrupt the way Dolphin's does.
- **Voices** (`dac/renderer.rs`, `dac/decode.rs`, `dac/vpb.rs`): 64 voice blocks in main
  memory. Sources: 4-bit and 2-bit ADPCM (AFC), PCM8 and PCM16 from the game's audio area in
  MEM2, with loops, and the program's own square, saw and pattern waves. Resampling through the
  game's 4-tap filter table, optional low-pass and biquad filters, volume ramps into six mixing
  buffers per voice or the positional (Dolby) path, and the fade on an end request.
- **Mixes**: front, back and reverb buffers; four reverb blocks with delay lines in main memory
  and 8-tap filters, returned into the front mix; the output volume; the result goes to the
  game's left and right buffers, which the game interleaves for the audio interface.
- **Audio DMA** (`crates/hw/src/dsp.rs`, `bus.rs`): when a buffer starts (560 samples, 17.5 ms
  at 32 kHz) its samples go to the host and the DSP's audio interrupt lets the game queue the
  next one; the blocks-left register counts down in real time.
- **Output** (`crates/audio/src/output.rs`, `wasapi.rs`): WASAPI shared mode on its own thread,
  event driven, 32-bit float stereo at the device's own rate with a 20 ms buffer. A queue of
  about 40 ms absorbs the 17.5 ms bursts, and playback leans up to 0.5 % faster or slower to
  keep that queue level, so the console's clock and the device's never meet in a gap. Sound the
  game has made is not thrown away to keep the delay short: where the device was away (its
  thread not run for a while, the stream lost and opened again) the sound made meanwhile waits
  in the queue, up to a second of it, and is caught up with afterwards (stretches of silence
  in it are cut out first, then it is played up to an eighth faster, 12.6 % with the queue's own lean, for about ten
  seconds for each second the device was away, until the delay is normal again). Before, a backlog of more than a quarter of a second was cut down to its
  newest 40 ms at once, which took the start off a sound that began while the device was away
  (measured under "Sound lost while the device is away" below). The
  launcher's master volume and output device apply (the default device if the named one is
  missing or does not take the sound). Every two seconds it looks, on a thread of its own, whether the
  sound belongs on another device, because another was made the system's default or the named one is
  back, and moves there; the old stream goes only once the new one plays. A device that is there but
  does not take the sound (in use on its own by another program, say) is let be for 30 s
  (`REFUSED_FOR`). With no device at all when the game starts, one is looked for until there is one.
  None of this has been tried with a device in hand yet. `--headless`, scripted runs and `--mute` play
  nothing; `--dump-audio` writes a WAV.
- **The device is kept awake** (`Awake`, 16 Dec): its player missed the first half second of the
  sound as the Starship loads. The sound the game makes is whole there, and its player listens
  through monitors on DisplayPort and HDMI and over S/PDIF, which commonly mute on a stream of
  nothing but zeros (a load is silent) and take about half a second to come back. A silence is now
  given a hiss of a step or two of a 16-bit sample, some 90 dB below full. Not heard to help yet:
  nothing here can listen to such a device.
- **Sounds over the game's** (`oneshot.rs`): the settings menu's interface sounds are short
  mono recordings, each played once: resampled to the device's rate (4-point cubic), added to
  both sides after the game's stream has been filled, at the sound's level times the effects
  volume times the master volume (a new gain is reached over about 10 ms), twelve at most at
  once. They take no part in the stream's pacing and play whether or not the game has sound
  queued. `--dump-audio`'s file gets them too, mixed at the game's rate, at the effects volume.
- **Music and effects volume** (`volumes.rs`, `hle_sound_mix` in `game/app/src/hooks.rs`): the
  DSP only sees voices of samples, and sequenced music and effects both play instrument
  samples there, so the two are told apart one level up, in the game's sound system (JAudio2).
  It has three kinds of sound, which are also the three sections of the game's sound table:
  sound effects (`SE_`, 5,525 of them: everything the player, enemies, objects and menus do,
  voices and ambience included), sequences (`BGM_` and `MBGM_`, 203: tunes played from
  instrument samples, the jingles among them) and streams (`STM_`, 94: the recorded tracks).
  Each frame it works out every playing sound's volume in one routine (80596440: the sound's
  own parameters, its kind's, and its fade level), called from one place for each kind. The
  hook multiplies the fade level by the music volume for sequences and streams and by the
  effects volume for sound effects, so the volume acts on the sound before anything is mixed,
  reverb sends included. Four sound effects are music by the game's own names and follow the
  music volume: the tune of the title screen and file select, which the game plays as two
  system sound effects (`SE_SY_LV_TITLE_BGM` and `..._RHYTHM`), and the two star jingles
  (`SE_SY_STAR_GET_JINGLE`, `SE_SY_GRAND_STAR_GET_JINGLE`). A new volume is reached in steps
  over about 100 ms, and the DSP ramps each voice from one of its frames to the next, so
  nothing clicks; at 100 % the hook changes nothing.

Checked with `--dump-audio` on a trip from the title screen through the file select and the
Starship into the first galaxy: every sound's number was in the section its call came from
(effects 0, sequences 1, streams 2); at full volumes the dump is the unchanged game's sample for
sample (over the title screen, where two runs can be lined up; later the effects fall on
different samples of the music from run to run, with or without the hook); with the music at 0
the title screen is silent and the effects remain, with the effects at 0 the music is the full
run's sample for sample and the stretches with effects alone are silent; a slider moved in the
menu moves the gain by at most 4 % from one 2.5 ms DSP frame to the next, and back at 100 % the
sound is the full run's again, sample for sample. The menu's sounds arrive in the dump as the
launcher's samples times the launcher's level times the effects volume, exact to a unit of the
last place.
- **The Wii Remote's speaker** (`game/app/src/remote.rs`, `crates/audio/src/speaker.rs`): the
  game mixes the sounds it sends only to the remote (menu clicks, star bits shot and caught,
  the pointer notice, spin hits; 41 waves of 16-bit PCM at 6000 Hz in
  `AudioRes/SpkRes/SpkRes.arc`) itself. An alarm every 6.7 ms mixes 40 samples for each remote
  with a sound running, encodes them with WENC to 20 bytes of 4-bit ADPCM and sends them with
  `WPADSendStreamData` once `WPADCanSendStreamData` allows it. The virtual remote on channel 0
  takes the game's `WPADControlSpeaker` commands (off, on, mute, unmute, play), answers each
  through its callback at the game's next controller read after 30 ms (100 ms for "on"), as
  the Bluetooth link would, and reports the speaker in the info reply. The 16-bit samples are
  taken in `WENCGetEncodeData`, just before they are encoded (the ADPCM is not decoded), and
  played at the speaker volume the console's settings hold (`BT.SPKV`, 88 of 127 by default).
  The host plays them (`speaker.rs`, a second input of the same stream) centred, at half the
  level the game sends, through a 64-point windowed sinc to the device's rate (the star bit
  shot and the coin are tones at 2.7 to 2.9 kHz of 3 kHz, which cubic interpolation turns to
  60 % of their level and noise); they start once 27 ms are queued (in a run the packets were up to 14 ms apart) and
  the queue never holds more than 80 ms. The effects and the master volume apply; `--dump-audio` also keeps
  what the game sends, at 6000 Hz with silence for the pauses, in the `.speaker.wav` file.

**Sound lost while the device is away** (the report: the first half second of the sound is missing
when Starship Mario loads, from the file select and back from a world map or a level, with path
tracing and FSR, where the drawing thread stalls at exactly that load). Everything up to the audio
interface was checked and is whole whatever the drawing does: with a tap on the DSP's voices, the
music's stream voices (PCM16 at ratio 0x0FFC, one for each side) start at the stream file's first
sample, with the same first frames in a raster run, a warm path-traced one and a path-traced one
with the driver's cache cold (a pipeline compiled for 1 to 2 s). The DSP runs in frames of its own
count, not the host's clock; a buffer the game did not queue in time is silence in its place and
what it queues late plays one slot later, nothing is overwritten. The one place where finished sound
was thrown away is the output's catch-up rule (more than a quarter of a second waiting was cut to
its newest 40 ms) and the two `drop_waiting` calls where the stream was lost or moved, and in
runs with the machine busy it did go off: 218, 416 and 434 ms of sound in two of six runs, in which
the thread that stood in for the device was not run for that long (those runs also wrote a lot of
log, which may have held it up). To see what that does to a
sound, a stand-in device (a debugging tap, not kept: the real feeder on a thread woken every 10 ms,
a 20 ms buffer, what it hands over written to a WAV) was kept from running for 400 ms every 6 s
from the eighth, along the title, file select and Starship route, path tracing on, 100 s, three
runs each. Before: 6.3, 6.6 and 6.3 s of the game's sound thrown away, and at all 44 stalls that
could be matched against the DSP's own dump the device came back at the content 0.39 s on (all of
what was made while it was away but the newest 40 ms was gone). After: nothing thrown away (20,000
to 27,000 frames of silence cut), and at all 41 stalls the device came back at the content where
the stall began (0.01 to 0.04 s before it), played faster for some seconds (how fast and for how long: below; the match of the device's
first 100 ms with the dump is a weak one in some stalls, correlation 0.53 to 0.89 where the old
build's was 0.92 to 1.00, so the exact offsets are good to a few hundredths of a second only,
the direction is not in doubt). Without a
stall the device's sound is the game's as before (one run: 0.99 to 1.00 of its energy in each ten seconds,
no cut). The same on the way into a level (Yoshi Star, 140 s, 19 and 21 stalls): 8.7 s thrown away and
the device back at the content 0.38 to 0.41 s on before, nothing thrown away and back at the stall's
start after. The fix is in `output.rs` (catch up by cutting silence and leaning up to an eighth faster,
never by throwing sound away below a second's worth; tests `a_sound_that_starts_while_the_device_is_away_is_heard_from_its_first_sample`,
`silence_that_piled_up_is_cut_not_played_faster` and the others beside them) and `wasapi.rs` (a
lost or moved stream keeps the game's sound waiting). Not shown: that this is what the player's
half second is. The real WASAPI path was not run (every run here is muted), and with the stand-in
thread at the audio class's priority a cold-cache run had no wake-up later than 25 ms; what starves
the real thread on the player's machine at a load (a lock held by a preempted thread, a device
reset when the display mode changes) is not known. The 17.5 ms of silence put where the game
queued late (up to ten a minute in a loaded run) are as they were. What the catch-up costs in
pitch (test `music_is_caught_up_within_a_pitch_and_a_time_that_are_known`, continuous music with
the device away from the first second): the pitch goes up to 12.6 % (the eighth and the queue's own
lean of 0.5 %, 2 semitones) after any stall of 0.3 s or more, and stays more than 2 % up for 3.3 s
after 0.3 s away, 6.0 s after 0.6 s and 8.8 s after 0.9 s: about ten seconds for each second away.
It is the price of keeping the start of the sound; a gentler lean would take as much longer. Not
run: pausing and the star get fanfare with a stalled device, and a cold-cache run with stalls (the
tap that stood in for the device was removed from the commit); the feeder's rule does not look at
what the sound is, and the hush for a pause only scales what is played.

Checked against the game's own files: in a dumped run the title music (the stream
`AudioRes/Stream/SMG2_title_strm.ast`, PCM at 32 kHz) plays in order without skips, at the
resampling ratio the game sets (0x0FFC, 0.1 % slow, as on the console), and matches the file to
25–50 dB once aligned. There are no discontinuities at frame or buffer boundaries, and a
windowed run with sound logged no playback gaps.

## Fast-forward

Holding the fast-forward input runs the game several times faster: 2, 3, 4 (the default) or 8
times (Game page: Speed, and one input on the keyboard and one on the gamepad; the key is `` ` ``
to start with, the gamepad's the left stick's click, which no action has; in a headset the left
controller's stick held down). It needs to know nothing about the game: the guest's
clock runs that many times as fast (`sb4_runtime::clock::set_speed`), so the display's fields,
the alarms, the audio DMA and the time base all do, and the game plays cutscenes, text, star
dances and loading screens through at that speed, taking its input as usual.

- **The input** is not a Wii Remote action, so it is not in the bindings tables: `[input]
  fast_forward_key` and `fast_forward_button`, written as bindings are. The Game page's prompt
  for it (the Controls page's own, `Capture::fast_forward`) takes only an input no action has,
  and an action bound to it later takes it away, so one input still does one thing (a settings
  file in which an action already has fast-forward's input reads with fast-forward unbound:
  `InputSettings::keep_fast_forward_apart`). A settings file from before the gamepad had one
  (`fast_forward_button = ""`) keeps it unbound: an unbound button cannot be told from one the
  player cleared. A stick's click as the button counts only held on its own for 0.15 s
  (`sb4_input::StickAlone`): both sticks pressed together open the settings menu, and that
  press is never also fast-forward, whichever stick goes down first. In a headset the left
  controller's stick held down is fast-forward, guarded the same way against the press of
  both (Touch, Index, Windows Mixed Reality; a Vive wand's left trackpad click; the simple
  controller has none), and the 2 button, which the game does not use, has no input there; the
  keyboard and gamepad keep working beside it while the game's window on the desktop is the
  one in use. The window
  reads it every 5 ms (`Menu::fast_forward`; the gamepads only if a button is bound); it does
  nothing while the settings menu is open or the window is in the background.
- **Pictures**: every game frame is still drawn (the next may read its framebuffer copies),
  as it comes, without frames between; one is shown about sixty times a second (`Pace::fast`).
- If the game's last frame before it stops making any (a loading screen begins, the input is
  let go) was one of those not shown, it is shown once a frame is overdue (one 15 ms turn after
  its own). Not at its own turn: the game's next frame is then a few milliseconds away, and
  showing the last one again there drew every shown frame twice and left the title's frame
  rate at 0.
- **Sound** (`crates/audio/src/compress.rs`): the game makes several seconds of sound a
  second. As much of it is played as the time that passes takes, at its own pitch: of every
  stretch, the first 40 ms, each grain faded into the next over 8 ms, so nothing piles up in
  the queue and no join clicks; going in and out of fast-forward is joined the same way. The
  remote's speaker is silent meanwhile. `--dump-audio` still gets everything the game made.
- **Measured** (title screen, 1280x720): 240 game frames a second at 4x, each drawn once, with
  60 different ones shown 16.7 ms apart, no gap in the sound's playback, and 60 again
  afterwards; the same in a level (the Star Ball, Mario running), with the sound on. At 8x through the scripted opening (making
  a file, the story's 3D scenes) 345 to 455 a second on a machine busy with other work: where
  the game cannot make 480, it runs as fast as it can and nothing queues up.
- **Development aid**: `SB4_FAST=<from>-<to>,...` holds the input between those times, in
  seconds after the window opened.

## Text speed

Game page, `play.text_speed`: `normal`, `fast` (twice), `faster` (four times) or `instant`; it
changes at once, in the launcher's settings and in the F2 menu. How it was found and what it
does (`game/app/src/text.rs`, hook `text_appear` at 80466870):

- The talk balloon's per-frame update (80377950) plays the looping sound `SE_SY_LV_TALK_MESSAGE`
  while its text has not all appeared, and then calls its text former's update (8037d830, which
  walks the layout's text boxes: 8037d4a0). For a text box that is appearing, that calls one
  routine on the text's state (80466870): it adds one to a frame counter (`state + 8`), up to
  the frame the last letter has come by (`(a constant + letters x the delay per letter) / the
  fade's speed`, past the start). Each letter's opacity is worked out from that counter as the
  letter is drawn (804667a0), and "has all of it appeared" (80466900, which brings the A
  button's picture and lets a press turn the page) reads the same counter. The routine has one
  caller.
- The hook runs the game's routine 2 or 4 times a frame, or, for instant, until the counter
  stops moving. Nothing else is changed: the game's own code moves the counter, and whatever
  reads it sees a text that appeared sooner.
- Checked in runs of the opening (the Toads' balloons, the story's lines): with `-v` the log
  says when a text begins to appear and how far its first frame took it (1 frame of it at
  normal; all 10 of an 11-letter text's at instant); two runs frame for frame alike differ only
  inside the balloons, where a Toad's first line, 11 characters long, shows 8 of them at
  normal and all 11 at instant in the same frame. In a level too (Sky Station, the Luma's
  first lines): at instant the whole two lines and the A to go on are there as the balloon
  opens, where a run at normal shows only its first few words at the same moment. Not looked
  at: every other kind of text box in the game (signboards, the
  letters, the bank Toad), which either use the same routine and follow the setting, or do not appear
  letter by letter.

## Cutscene skip: looked for, not built

Fast-forward is what gets through cutscenes. A true skip was looked for in the game's code and
not found in a form that can be switched on safely:

- The `DemoSkip` column of the stages' `DemoObjInfo` tables is read by 8002d090 (true when it
  is above zero) into the demo executor (80136ad0, byte `+0x20`), and used in one place: when
  the demo ends (80136dac), it notes the demo as seen (`<object name><demo name>` into the
  game's flags, 800205b0). Of the 272 stage map archives' tables, 257 have the column and all
  of their rows (seven) have -1: no table demo uses it.
- What the game does skip is a demo the player has already seen, and only where the actor's own
  code asks (six callers of 80020600, the bosses' entrances): if `<object><demo>` is noted as
  seen (80020690), the director goes into a skip mode (its byte `+0x13`), the screen wipes, and
  the actor's code puts everything where the demo would have left it. There is no press that
  asks for it and nothing that ends a demo part-way; each skippable demo has code written for
  being skipped. (801474a0 also skips table demos outright, but only in one stage,
  `PeachCastleGalaxy`, under a condition of the game's own, and never three it names.)
- So ending an arbitrary cutscene early would mean jumping the demo's time sheet to its end
  without the game's own code for it: cameras, actors and the flags a cutscene sets on its way
  would be left wherever they were. That would be a guess, and it is not built.
- Where to go on from, if it is wanted later: the director (80138110 returns it), the
  executor's start (80136de0) and end (80136d10), and the six actor callers of 80020600, whose
  skip path could be offered for a first viewing too (making 800249e0 say "seen"); that part
  uses only code the game runs itself, and would cover the bosses' entrances, not the story.

## Language

The USA disc has the game in English, French and Spanish (`LocalizeData/UsEnglish`,
`UsFrench`, `UsSpanish`: the message files, the fonts and a few layouts), and picks by the
console's language setting, which it asks the system configuration for once, as it starts
(`IPL.LNG` in `shared2/sys/SYSCONF`: 1 English, 3 French, 4 Spanish). The Game page of the
settings screen has the choice (`play.language`), in the launcher and in the F2 menu, where
it says that it changes at the next start (Restart Game does that). The game program sets the
one byte in the configuration file at every start (`nand::set_language`; the rest of the
file, which may be a console's own, is left as it is, and the file is written whole or not at
all), where it used to be English from the day the file was first made. Checked in runs: with
`french` and `spanish` the game reads its files from `UsFrench` and `UsSpanish` and none from
`UsEnglish`, and the title, the file select and the opening's letter are in that language; so
are a level's galaxy and mission names and its dialogue (Sky Station, reached with `--stage
IslandFleetGalaxy`: "Galaxie de la Station stellaire", "Galaxia Jardines Siderales").

The launcher's and the F2 menu's own words follow the same setting. `sb4_look::words` has them
in the three languages, all of them the port's own (none of the game's text is in the
repository): each English text with its French and Spanish, about 800 in all, and `format!`
texts as templates whose values (`{}`, `{n}`) are kept and looked up too, one deep, so a line
like the save page's "1: 12 stars, ...   2: empty" is said piece by piece. Every text the look
draws, measures or wraps is said first (`Theme::say`; a wrapped or shortened line is kept as
said, not said again), so a page needs nothing of its own. The launcher says what is chosen at
once; the F2 menu, like the game, is in the language the game started in. The operating
system's file dialogs get their titles and filters said too (`words::say_in`). The fonts are
the language's own (`LocalizeData/UsFrench` and `UsSpanish`), which have every letter the
table uses (a test checks the table against the message font's 808 letters: no ◀▶, so stick
directions are arrows, "Stick G ←"); the title font has no accents, and a title it can't write
falls back to the text font. Texts built from English pieces ("is"/"are", "change"/"changes")
were made whole sentences, and the delete question's button says "Delete Save" (a bare "Delete"
is the key's name, "Suppr" on a French keyboard). The label column of a page is as wide as its
widest label in that language (from the frame before, up to half the page), and the launcher's
every-text-in-full sweep and the F2 menu's run in French and Spanish as well as English, at
every window size and shape: nothing is cut, shrunk or overlapped. Left in English: names
(devices, monitors, headsets, upscalers, the music's tracks), commit subjects, Git's and
Windows' own messages, and the sound roles in the list of what the launcher found.

## Button prompts

The game shows its controls as pictures of the Wii Remote and Nunchuk. With the prompt setting
(Controls page; `[input] prompts`) they become those of what is played on: `auto` (the
default) follows the device in use and its kind, `xbox`, `playstation`, `switch`, `keyboard` and
`vr` fix them, `wii` leaves the game's own. A Nintendo Switch pad's buttons are named and drawn
by where they sit, as every pad's are: the bottom face button, which jumps by default, is its B,
the right one its A, with X at the top and Y on the left, L, ZL, R and ZR for the shoulders, and
its plus and minus drawn as a plus and a minus. Each prompt shows the input that does the thing under the
player's bindings: a rebound jump shows the new button, an action with only its alternate
left shows that, an action with nothing bound a question mark.

- **VR hand controllers** are a device like the others: played in a headset, the prompts and
  the settings menu's hints show their inputs (before anything is touched too, whatever else
  is connected), and a gamepad or the keyboard picked up takes over as between any two
  devices. Their inputs are not bindings, each does one thing (`crates/xr/src/controls.rs`),
  so what a prompt shows is fixed by the kind of controller (`sb4_settings::VrPad::shown`; a
  test in `crates/xr` holds the two tables together): Touch (X and Y, A and B), Index (A and B
  on both hands: the left ones are shown as LA and LB), Vive wands (trackpads, no lettered
  buttons), Windows Mixed Reality, and the simple controller. The kind is the OpenXR
  interaction profile the runtime says is current, asked for every 120 readings; until it
  says, and for a runtime that names one this does not know, Touch. Shown: the right hand's A
  for A and its trigger for B, the left trigger for Z and grip for C, the left stick, the
  right stick with an arrow on the side it is pushed to for the D-pad, the right stick's press
  for 1 (RS; the left one's is fast-forward, so 2 has none), X for minus and Y for plus, B for the spin where there is one, else the
  controller itself (a swing of the hand), which is also "on the Nunchuk" for the left hand.
  An input a kind does not have shows the question mark (a wand has nothing for 1 or minus).
  With the `vr` setting and no headset the pictures are Touch's. The launcher has no headset
  input, so its own hints show VR pictures only with that setting.

- **The pictures** (`crates/look/src/prompts.rs`) are built in code from the game's own art:
  the round button is the game's `-` button with its sign taken off (the dark texels well
  inside its outline, filled in from what is beside them), the key is its Z button, the
  trigger its B button, the stick and the D-pad its own (the D-pad's left and right arms are
  the game's lit up arm, turned). Letters come from the message font. Drawn as plain outlines:
  the four PlayStation shapes, the three lines, two windows and three rays of the menu
  buttons, a mouse with one button lit in the blue the game lights a D-pad arm with, a
  trackpad's ring (lit inside when pressed), the arrow beside a stick pushed one way, and a
  gamepad, a keyboard and a hand controller for "on the Nunchuk". Xbox and PlayStation face buttons carry their pads' colours (a Switch pad's are lettered plainly), toned
  down. With the HD texture pack everything is made the same way from the pack's copies of
  the two fonts, four times the size, so the prompts are as sharp as the glyphs beside them.
- **In the game** (`crates/render/src/prompts.rs`): the texture cache hands every texture it
  uploads that is one of the prompt textures to be painted over (`sb4_gx::texture::
  Replacements`), and the HD pack's copy of it is painted as it is loaded, at each of its
  levels down to the smallest. A prompt texture the pack has no copy of is painted at the
  game's own size; if the pack lacks a sheet of either font, all the art is built at the
  game's size and enlarged where a copy is painted. The textures are known by the keys the HD pack knows them by, computed from the
  player's files at start on a thread of its own; nothing about them is in the program. When
  the device in use, a binding or the setting changes, they are made again (a few textures,
  in the frame they are next drawn). Covered this way:
  - The picture font (`PictureFont.brfnt`), three of its four sheets: A, B, C, Z, 1, 2, +, -,
    the stick, the D-pad and its lit up and down arms, the Wii Remote and the Nunchuk. This
    is every button in the game's message text, tutorials, signboards and menus: 136 uses
    in its 1,807 English messages.
  - Layout pictures of one button: the A over someone to talk to and at the end of a page of
    text (`IconAButton`, its pressed picture too), the A on the pointer and on the sight
    (`MyPointerAButton`), the B on Yoshi's target (`MyPointerBButton`).
  - The card of a hand shaking the remote where the spin is taught (`SpinGuidance`, three
    pictures): the spin's button on the card's own blue.
  - The cards of a hand tilting the remote in Fluzzard's and the Star Ball's lessons
    (`TiltGuidance`, five pictures, `BallGuidance`, eight), as the stick steers both: the
    stick where the remote is held level or upright, the stick pushed the way the hand tilts
    (a pad's stick with the arrow a headset's has, a key, a headset's stick), and A where the
    thumb is on it. Which picture is which was read from the guides' own animations.
- **The game's text** (`crates/look/src/messages.rs`, `game/app/src/messages.rs`): with
  another kind of controller than the Wii's, the messages that speak of the remote in a way
  the others do not fit are handed to the game in a form for that controller, in English,
  French and Spanish. The game takes every message through one routine of its message
  library (`LMS_GetText`, 804df960, hooked in `game/sb4.cfg`); when the text it returns is one
  of those messages, the text for the controller in use is put in memory the game never uses
  (`sb4_hw::boot::PORT_MEMORY`, the top 256 KiB of MEM2) and handed back instead. The message
  files are never changed. Nothing of the game's text is in the program: the messages are
  found by archive, file and label, each checked for the number of remote pictures it
  should have (one that does not is left as it is and logged), and what changes is said by
  position (the n-th picture, the clause around it, the remote's name, the words for the
  Nunchuk's stick) and filled with our own words, or the stick's or the pointer's picture.
  Lines are kept no wider than the message's widest and a page at four lines at most. Text
  differs by kind only (a gamepad, the keyboard and mouse, a headset), as the pictures in it
  are painted per pad and binding:
  - Fluzzard and the Star Ball (8 messages: a signboard, the lessons, a tip): the stick for the
    remote, its tilt as a push forward, back or a let-go.
  - The pointer (3, among them the notice when it is off the screen): "with the right stick", "with
    the mouse" or "with the controller", the cursor's own picture where it is named.
  - Another controller for a second player (3): the word "controller" for the remote.
  - The batteries running low (2), the remote not answering (2, which also name the
    Nunchuk's stick) and Rock Mario's notice (1): the controller, the stick, the remote's name
    taken out (in English with the "the" before the shake's picture, which the game's other
    "shake [remote]" do without; Spanish keeps "agita el", as its others do). The port's remote
    never runs low or stops answering, so of these only Rock Mario's is seen.
  `SB4_MESSAGE_DUMP=<file>` writes every message changed and what it says for each kind (it
  holds the game's text: keep it beside the game files, never in the repository); the log
  says how many messages have text for the controller and which were left as they are.
  Looked at in windowed runs: Fluzzard's lesson with each kind of pad, the keyboard, VR and
  `wii` in English, and with an Xbox pad in French and the keyboard in Spanish; the Star
  Ball's lesson and its cards with each of them in English; the race's signboard with the
  keyboard and an Xbox pad in English, a Switch pad in French and an Xbox pad in Spanish; the
  off-screen pointer notice with the mouse; Rock Mario's notice with an Xbox pad, the
  keyboard, VR and `wii` in English, a Switch pad in French and a PlayStation pad in Spanish.
  The rest (the Starship's three Lumas, which a save this early does not have yet, the
  castle's Toad in the opening, the second player's page) only in the message dump.
- **In the launcher and the F2 menu**: the hints at the foot (`page::button_hints`) show A and
  B, Cross and Circle, or Enter and Esc. Those are what work the port's menus, whatever the
  bindings; with `wii` they are the game's A and B.
- **Not covered**:
  - The Wii Remote's picture stands for the spin's input, since 28 of its 45 uses are "shake
    [remote]", and "shake" stays "shake" beside the button. The other 17 are rewritten (see
    *The game's text*).
  - The notice that the Nunchuk is not connected (`CONT_01`): the port's remote always has
    one, and there is nothing to say in its place.
  - The camera notice's D-pad (`CameraInfo`, which shows the camera's state rather than a
    button to press).
  - Text shown by a test stage of the game's own, never played.
- **French and Spanish** are painted the same way: their picture fonts are found by the same
  keys (ten prompt textures in each language, as in English). Looked at in runs of the opening
  in each language with the Xbox pictures: the title's prompt to press A and RT, in each
  language's own words, and the A at the end of a page of Peach's letter; in Sky Station the A that
  ends the Luma's first line of dialogue, the same painted picture in all three languages (the
  game's thinner Wii A with `wii`). Fluzzard's lesson and the race's signboard were looked at
  in all three languages with the rewritten text (see *The game's text*).
- **Development aid**: `sb4-launcher --dump-prompts <game folder> <out folder> [<pack folder>]`
  writes every prompt picture on one sheet, at the game's size and at the pack's.

### Still open in phase 6

- **Tilt by a real motion sensor**: a PlayStation or Switch pad's lean tilts the remote (see
  *Tilt* above), not yet tried with a pad in hand, nor the turn of a headset's right hand
  with a headset on. The lessons' text and pictures show the stick (see *Button prompts*),
  which works beside the lean.
- **Distance** from the screen is fixed; the game uses it little.
- **PlayStation pads on real hardware**: read through SDL when `SDL3.dll` is beside the
  program, else through gilrs as the launcher reads them, and told from Xbox pads by Sony's
  vendor id (or SDL's own word); not tried with a pad in hand. Without SDL they do not rumble
  and their motion sensors and touchpad are not read (see *Motion and touchpad*).
- **Switch controllers** are read the same way and have their own names and prompts (see
  *Button prompts*); not tried with one in hand. Through gilrs a left and a right Joy-Con are
  two gamepads; SDL joins them into one by its own default.
- **Saves**: tried on 15 Dec in a copy of a save (`C:\dev\sb4-test\savecheck`): a new file
  begun from the file select was written to the copy's save (it changed, and the save as it was
  is kept beside the settings first), a second start showed the file, and the launcher's import
  question read the new file as "0 stars" with its time, in English and in French.
- **Surround** (the Audio page's *Speakers*: `[audio] speakers = "stereo" | "surround" |
  "pro_logic_ii"`, from the next start). The game reads the console's sound setting
  (`SCGetSoundMode`, 805e29a0) as its sound system starts (804c78e8) and hands it to the sound
  driver (`JASDriver::setOutputMode`, 805926a0; the mode is kept at 807d08e4). In mode 2 the
  driver works out how far behind the listener each sound is and the sound program mixes it
  into the back buffers (0x0F40 and 0x0CA0) by that much, and voices keep the back bus their
  mix names (bus 8, 0x0F40: in stereo it is moved to bus 11). Checked in Yoshi Star with Mario
  running about: the positional voices sit from 0x2C to 0x35 of 0x7F towards the back, the
  music stream at 0x16, and the back channels reach 8,000 of 32,768. In stereo the driver puts
  every voice at 0, in front (it reads how far behind only in mode 2, 8058f584), and on the
  file select nothing is behind in either mode. The
  console is set to surround for both surround choices (`IPL.SND` = 2; `nand::set_sound` at
  every start, stereo otherwise), and what the sound program would do with the back buffers at
  the end of its frame (fold them into its two outputs as Pro Logic II; how is not known, and
  Dolphin's port leaves the same step out) is done here in one of two ways, by the choice:
  - *Pro Logic II* encodes them into the two outputs with Dolby's published matrix (`dac/
    prologic.rs`): Lt = L − j(0.8718 BL + 0.4899 BR), Rt = R + j(0.4899 BL + 0.8718 BR), the
    quarter turn from a pair of all-pass chains 90° ± 0.7° apart from 20 Hz to 15.5 kHz at
    32 kHz, held at the ends of the range. For a receiver that decodes it. In the level the two
    channels' correlation goes from 0.75 (stereo) to 0.69, the out-of-phase back in them.
  - *Surround* sends them to the device's rear speakers. The program writes only its two
    outputs to memory, which the game's code interleaves into the audio interface's buffer, so
    the back samples go another way: the sound program keeps each frame's four channels, and as
    the audio interface starts a buffer, the back samples whose front ones are the buffer's
    are found (`dac/rear.rs`: the earliest place the fronts match exactly, checked on a few
    samples first) and go with it (4,092 of 4,096 buffers in the level; the four not found are
    the first, before the program has run). The stream is then four channels, front and the
    side pair (5.1 and 7.1 as Windows sets them up) or the back pair, where the device has
    speakers behind; on a stereo device (and in `--dump-audio`'s file), each back channel is
    added into the front one on its side at 0.71, as on a device that will not start a stream
    of those four channels (it is then opened again as two, and says so). Not heard on rear speakers here (the test
    machine's device is stereo).
- **Audio gaps**: with stereo, the back buffers are mixed (into nothing: the game puts no sound
  behind) and dropped, as in Dolphin. The reverb blocks also feed each
  other through buffer ids eight samples into the reverb buffers (0x0DC8, 0x0E28, 0x0E88,
  0x0EE8); where that lands against each block's own delay-line read is not known, so those
  feeds are dropped, as in Dolphin. (The sound follows the system default when that changes
  while the game runs: see *Output*.)

## VR theater mode

With VR on (the launcher's VR page, `[vr]` in the settings) and a headset's OpenXR runtime
present, the game is played on a big screen in a room made of the game's own models; without a
headset, or where the runtime's GPU cannot drive the window, it is played on the monitor as
usual.

- **Runtime** (`crates/xr`): the runtime the system names as active (SteamVR, Meta's, Windows
  Mixed Reality's; on Linux Monado or SteamVR, from the XDG `openxr/1` folders, see *Linux*), or
  the manifest in `XR_RUNTIME_JSON`, is loaded by `crates/xr/src/loader.rs` itself, without the
  Khronos loader. The runtime makes the Vulkan device and paces the frames.
- **The screen**: the game in its own 16:9 (native ultrawide is off in VR), 1 to 8 m wide, 0.6 to
  6 m away, flat or curved (Slight, Curved, Strong, Around you), recentred in front of where the
  player looks (both grips held a second, or the launcher's Recenter). Each eye's resolution is the
  runtime's recommendation (`auto`) or a fixed size from the common per-eye sizes.
- **The room** (`crates/render/src/room.rs`): one of the seven world maps or Starship Mario, read
  from the player's copy of the game, lit with the stage's own lights, animated as the game animates
  them, and drawn as GX commands into a command stream of its own (so the HD texture pack applies).
  Every galaxy of a world map is shown open. Starship Mario is the room a new settings file starts
  with (`[vr] theme = "starship"`; a word the file has that is not a room reads as it too).
- **The seat** is where the player's head is when the view is put straight, and the screen stands
  straight ahead of it at eye height, hiding what is behind it. Each room has its own
  (`WORLD_SEATS`, `SHIP_SEAT`). A world map is a strip of galaxies about 400 m long and 60 m deep
  at the room's size: seen from its near side looking in, as the room first had it, the galaxies
  in view stood behind the screen, the rest were specks to the sides and nothing was behind the
  seat. Now each world's seat is among the galaxies and about level with them, where the most of
  them stand large to both sides of the screen, none behind it and none within three metres, and
  it faces a calm part of the sky (World 2's sun, World 3's nebula, World 4's swirl and World
  6's black hole are found by looking round). The seats were found by scoring every place and
  direction on a 4 m grid for that and picking from pictures of the best three of each world; a
  test (`every_seat_has_the_galaxies_round_the_screen_and_none_behind_it`) holds them to it. On
  Starship Mario the seat is on the ship itself, as the player asked: standing on the main deck
  (level at 2120 from the bow garden to the helm, by the ship's collision file; the eyes 1.6 m
  over it), on the path by the middle garden, facing across the ship to port. The screen stands
  against the open sky over the rail, Lubba is to its left seven metres off with the wheel beyond
  him, a Luma and the chimney to its right with the bow garden, the star list board and the tree
  behind. It was found as the worlds' seats were, over every level spot of the deck. At the helm
  facing the bow, where the seat first was, the screen hid the deck with its chimney and tree,
  Lubba stood over the seat and the wheel was at the player's back; a seat above the stern,
  looking over the whole deck as the game's camera does, the player turned down in the headset
  (they liked the worlds' seats). The Starship's new seat was judged on the headset-free preview.
  The room's stream starts from zeroed XF memory, so `sb4_j3d::feed::Picture::begin` loads the
  identity texture and post-transform matrices (`GX_IDENTITY`, `GX_PTIDENTITY`) that the game's
  `GXInit` would. On a world map the scenery all round is `WorldMapNNSky`: the world's suns, planets
  and galaxies as the game sets them round Starship Mario while the ship is in that world, made to
  be looked at in every direction from the middle (the Starship theme uses World 1's). The map
  screen's own backdrop (`WorldMapNNModel` under the stars of `VR_GrandGalaxy`) is the same scenery
  built as a stage set for the map's camera, far off and facing one way: from a seat among the
  routes its textures are stretched into streaks, its sheets of cloud and bands of stars end in
  straight cuts behind the seat, and its largest pieces (World 6's black hole, World 4's swirl) fill
  the view. The room first drew both: everything was there twice, and two shells of deep space at
  almost one distance flickered against each other as the head moved. See-through shapes are drawn
  in the game's order (`sb4_j3d::feed::Picture`): the game never orders them by distance, each model
  draws its own in its material order whatever the view (many write depth and count on the layer
  drawn before them, and the artists name materials to set the order: `AWingMat`, `GalaxyMat`,
  `GlowMat`), and the sky is drawn whole before everything else. The room keeps that order inside a
  model and orders only whole models, far to near by their origins, since it is seen from every side
  and the game's one fixed order of models suits only its map camera. Ordered shape by shape by
  distance, as the room first had it, a model's layers swapped as the head moved: World 4's glow was
  drawn before the swirl it lies on and cut a flat disc with a hard rim out of it, the swirl's own
  rim turned hard, and a warp point's backing glow covered its swirl. Star gates are not placed, and
  that is the map as the room shows it: every world finished, each galaxy and route open, and an
  opened gate is gone from the map (its `Open.bck` ends with nothing). Placed waiting
  (`Standby.bck`), World S's first gate filled the view below the seat. Gates by the player's own
  save would need the room to read the save, and then the galaxies and routes too.
  The streaks overhead in World 1's sky (the Starship theme's too, which is that sky) and round
  World 6's black hole are the skies as the game has them, a texture projected through the dome
  (texture matrix mode 8): the game's first-person view on the Starship shows the same when it
  looks up. World 2's pale beams are its sun's rays and World S's flat green its sky's own colour.
  A review of frames from a video of the theater named a straight horizontal cut across the top
  of a night sky on the game's screen, darker above it; it is not in the room previews, and in a
  window the opening's starry sky (the scene before the Star Festival, 1600x900, from a new file)
  darkens smoothly from the frame's soft top edge down, with no step between any two rows, so
  it was not found again and no change was made for it.
  A skinned model's normals are turned into model space for its pose before each picture and read
  from the room's memory in place of the file's (`Model::posed_normals`, as J3D skins normals on the
  CPU): the file keeps each normal in its joint's space, and a highlight mapped by the normals is
  looked up with one matrix for a whole shape, so with the file's own the hungry Lumas and Lubba
  broke into bands and patches wherever their joints are turned differently. For models that are not
  skinned, the texture matrices that follow the view or the model are made from each packet's first
  matrix, joint and all. Animations that are not motion but a list of looks of which the game shows
  one are held at that look (`Anims::held`): the dressing room's three ring colours (played, the
  ring flashed red and green 20 times a second) and a star bit's six colours (`StarPieceCC.bpk`, a
  material colour animation). A hungry Luma holds the game's star bit model on the two joints its
  model has for them, in the star bit's first two colours (which two the game picks is not in its
  files). Lubba waits as in the game, mouth shut (`Close.bva`) and eyes open (his texture pattern,
  `Meister.btp`; the model's eye material names the shut eye).
  The room's textures get every mip level down to one texel as they are uploaded, and its draws
  blend between them: the game shows most of them at one size and stores no smaller levels, and from
  a seat that turns, a sky's stars or clouds drawn smaller than their texels sparkled. Textures with
  painted mip levels are left as the game samples them; an HD copy brings its own levels down to one
  texel (pack recipe 4). A new room is read on a thread of its own, one at a time, and
  the old one stays until it is ready.
- **Controls**: the headset's controllers are a Wii Remote (right hand, pointing at the screen)
  and Nunchuk (left hand); the keyboard, mouse and gamepad keep working beside them. The right
  controller points whenever it aims at the screen, and the mouse or right stick points otherwise
  (`crates/xr/src/controls.rs` has the layout).
- **VR options in the game**: a page of the game's settings menu (see *Settings menu in the
  game*) that only a game played in a headset has; a normal game's menu never shows it. There
  F2, or both sticks pressed and held a moment (a gamepad's, or controllers with a click on
  both sticks: Touch, Index, Windows Mixed Reality; Vive wands and the simple controller,
  which have none, hold both menu buttons instead: a menu button there counts a tenth of a
  second late, so that two pressed together are neither plus for the game nor back),
  opens the menu on the headset's screen and in the window, on the VR page at the place: VR
  mode (from the next start), place, screen width (with the degrees of view it fills),
  distance, curve, position (recenter), resolution per eye and Reset This Page (the defaults,
  VR mode kept). The headset's controllers work it as the keys do (A or X selects, B, Y or a
  menu button goes back: from the page to the menu of pages, where the other pages are, then
  out; the menu button is what a Vive wand or a simple controller goes back with).
  Changes take effect at once and are written to the settings file as the menu's other
  changes are.
- **Development aids**: `cargo test -p sb4-render lists_every_rooms_pieces -- --ignored
  --nocapture` lists every room's seat and where each thing in it is, for working out a seat;
  `SB4_VR_PREVIEW=<theme>` with `--dump-frames` draws the room without a
  headset every two seconds from the seat, turned 30° further each time, as `room-NNNNNN.png`;
  `SB4_VR_PREVIEW_STEP=<degrees>[,<milliseconds>[,<first degrees>[,<pitch degrees>[,<half view
  degrees>]]]]` sets the turn between pictures, the time between them, the first turn, how far the
  eye looks up and half the view's width (50 unless given; less looks closer; small turns close
  together show what flickers as the head moves); `SB4_VR_PREVIEW_AT=<right>,<up>,<back>` puts the
  eye that many metres from the seat, to see one thing from where the game's own camera saw it;
  `SB4_ROOM_LIST=<theme> cargo test -p sb4-render lists_a_themes_shapes -- --ignored --nocapture`
  lists a theme's sky and backdrop shape by shape, with where each lies as seen from the seat;
  `SB4_VR_TRACE=<first>-<last>` traces the room's own frames in that range; `SB4_VR_MENU=1` opens
  the settings menu at the start as a headset has it (on the VR page), for frame dumps.
