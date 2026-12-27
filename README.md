# OpenInfestation

OpenInfestation is an open-source Rust reimplementation of **Infestation**
(Frontier Developments, 2000), rebuilt from reverse engineering of the
original executable, its data formats and observed retail runtime behavior.
It is not a matching decompilation: it reads the original game's files and
plays them with its own code.

> **Unofficial fan project.** OpenInfestation is not affiliated with,
> endorsed by, or connected to Frontier Developments or Ubisoft.
> "Infestation" and related names belong to their respective owners.
> **You need an original copy of Infestation to play.** This repository and
> its releases contain no original game data, executables, videos or music.
> The game loads those from your own installation, and the launcher checks
> them against known retail checksums.

## Status

The whole single-player campaign plays, from the title video through the
menus, briefings and every world. The software and OpenGL renderers play
retail's game; Vulkan adds a remastered look. **Network play works over LAN
only** and is not finished yet, so it may still have glitches
([network layer](docs/re/NETWORK_RUNTIME.md)). Online play is planned.

<!-- progress:start -->
[![RE coverage](https://img.shields.io/badge/RE%20coverage-100.0%25%20code%20%2F%20100.0%25%20notes-orange)](docs/progress/README.md)

Of the **2,916** game functions in retail `Infest.exe` the port
covers (865 not needed are [omitted](docs/progress/README.md#omitted)),
**2,916 (100.0%)** are referenced by the port's code and
**2,916 (100.0%)** by its code or RE notes.
[How this is measured](docs/progress/README.md).

[![Map of the retail functions, one square each](docs/progress/map.svg)](docs/progress/README.md#map)
<!-- progress:end -->

## Playing

Releases have Windows and Linux (x86-64) builds: a `windows-x64` zip with
`OpenInfestation.exe` and a Linux tarball with `openinfestation`. SDL2 and
`Remastered.pak`, the port's own sounds, are built into the binary. (A build
made without the pak reads `Remastered.pak` beside the executable or beside
the game's data.) The Windows zip also carries the upscalers' libraries
beside the executable (see [Renderers](#renderers)).

**What you need from your copy.** The launcher checks the installation
before Play turns on:

- `Infest.exe`: the port reads the game's tables from it (it is never run);
- `PreLoad.dat`, which lists every scene and the overlays it loads;
- `Overlay/`, with every overlay the scenes request;
- optional: `Title.avi` for the intro video and `cdaudio/` with the disc's
  music tracks (2 to 9). Without `Title.avi` the game skips the intro;
  without the tracks it plays with no music, as retail does with no CD in
  the drive.

**Installing from your CD.** No installation yet? While game files are
missing, the launcher offers **Install from disc image...** in place of
Play: pick an image of your disc (a CloneCD `Infestation.ccd` with its
`.img`, a BIN/CUE `.cue`, or an `.iso`), then a folder, and it copies
`Infest.exe`, `PreLoad.dat`, `Title.avi` and `Overlay/` off the disc's data
track, then the music as below. Retail's own installer is never run. The
copy is checked against the disc and by the launcher's own file check
before anything in the folder changes; files it replaces are kept in
`infestation-backups/`. The launcher then opens that folder and remembers
it. An `.iso` holds no music. From a shell:
`OpenInfestation.exe install --image D:\Discs\Infestation.ccd --destination D:\Games\Infestation`.

**Music from your CD.** Retail plays its music straight off the CD, so an
installation has none. While tracks are missing, the launcher's Options
offer **Extract music...**: pick an image of your disc, a CloneCD
`Infestation.ccd` (with its `.img` beside it; the `.sub` isn't needed) or a
BIN/CUE `.cue`, and it copies tracks 2 to 9 into `cdaudio/` as
`track02.wav` to `track09.wav`: lossless 44.1 kHz stereo, the CD's own
audio, about 300 MB. No encoder or other tool is needed. Each track must
have the Infestation disc's exact length, so another disc's tracks are
refused. The game plays `trackNN.ogg` as well (Ogg Vorbis at 44.1 kHz
stereo, the full track); where both are there, a valid OGG wins and the
extraction leaves it alone. From a shell:
`OpenInfestation.exe extract-music --image D:\Discs\Infestation.ccd --data-root D:\Games\Infestation`.

File-name case doesn't matter (`preload.dat` or `OVERLAY/` work too). A
data file whose checksum no known release has only warns, since another
build may play fine ([`retail-checksums.json`](crates/inf-game/src/retail-checksums.json)).

**Windows**

1. Extract the zip.
2. Run `OpenInfestation.exe`. Place it beside the installed game, or press
   Change in the launcher and pick the installation; it is remembered.
   Without one, press **Install from disc image...** and pick your disc's
   image.
3. Press Play.

Releases are unsigned, so Windows SmartScreen may warn on first launch.

**Linux**

The launcher is the same window, drawn with egui over OpenGL (X11 or
Wayland). It has been tested on CachyOS under KDE Plasma (Wayland). Change
opens the desktop's folder chooser through the xdg portal; without one,
type the folder into the path field and press Enter. On integrated graphics
the OpenGL renderer is the recommended choice.

```sh
tar -xzf OpenInfestation-*-linux-x64.tar.gz && cd OpenInfestation-*-linux-x64
./openinfestation                                  # launcher
./openinfestation --data-root /path/to/Infestation  # or point at the game directly
```

**Saves and settings.** Saving writes retail's own `Infest.sav` beside the
game's data, so retail and the port share one save list. The port's
settings are `settings.json` beside the executable (`--settings PATH`
chooses another). A settings file the game cannot read stops the game with
the error; the launcher offers **Repair settings** (or **Reset settings**)
and keeps the old file as `settings.json.broken`.

**Controllers**

A game controller plays as retail's joystick: left stick to steer and
pitch, triggers for thrust, and its buttons are the key configuration's
Joystick 1 to 16. The launcher's Controller layout, or
`--controller-layout console`, switches to the PlayStation release's pad
layout, whose tables the PC executable carries unused
([the PlayStation release](docs/re/INPUT_RUNTIME.md#the-playstation-release)).
`--controller-layout remastered` plays a modern pad with the Remastered
bindings: the left stick steers and pitches, the right trigger is analog
thrust (the left trigger reverses), and the face buttons and shoulders take
the play and menu actions
([the Remastered pad](docs/re/REMASTERED_PAD.md)).
The launcher's Controller hints row, or
`--controller-hints follow-last-input`, words hints with the controller's
buttons after the player last used the pad;
that wording is the PlayStation release's, so it applies under the Console
layout only, and never in a network game. Retail, the default, keeps the PC
keyboard wording. Retail never reads the mouse.

**Controls overlay.** H during play opens a list of the controls that work
right now on the right of the screen, and H again closes it. It lists the
current vehicle form's controls and only the forms, weapons and lights you
own, with the bindings from the key configuration, so a rebound key shows
its new name; the weapon keys share one line (Guns F1-F7) and the form keys
another (Modes 1-5). After the pad was used last it names the pad's buttons
and sticks under the chosen Controller layout instead. The game keeps
running underneath: H is no game key, so it never reaches the game, and a
replay plays the same with the overlay open or closed. If you bind a game
action to H, H does that action and the overlay and its hint are off. A pad
has no free button, so the overlay opens from the keyboard only. The list
sits on a see-through dark panel, with the action names in yellow and their
keys in green under a "Controls" title, and ends with "Hide this list H".
It stays above the radar and the turbo gauge; when it does not fit, the text
shrinks step by step down to 70% of its size, and only a list that no size
fits in one column splits into two even columns. Every list fits 800x600 and
above, and 640x480 too except the PlayStation-layout pad's list in French,
Italian, Spanish and Dutch while a message shows or in an online game; a
list that does not fit even at 70% does not show. When play
starts, a hint says "H for controls" and counts down from five. Opening the
list yourself turns the hint off for later games; the launcher's **Show
controller hint** option brings it back.

**Fixes for the original's bugs**

The game runs retail's own rules. Where retail breaks, mostly at high frame
rates, the port adds a fix, **on by default**. The launcher's Options list
each one; turning it off (or passing its flag as `false`) restores pure
retail:

| Fix | Flag |
|---|---|
| The ACAM keeps to the ground at high frame rates | `--vehicle-position-carry` |
| No black band crosses the ACAM's roof as the hovercraft morphs | `--vehicle-gun-mounts` |
| The hovercraft's rear fans are not drawn inside out (black) | `--hovercraft-fans` |
| The world keeps its speed at high frame rates | `--exact-world-ticks` |
| Name entry and language animations keep their speed | `--exact-frontend-ticks` |
| The computer's database draws every entry's model | `--database-models` |
| The guided missiles' launchers fold away between forms | `--guided-mounts` |
| A finished campaign in the saves gives every game its bonus | `--completion-bonus` |
| Scientists, alien ships and creatures move as at 30 fps | `--paced-actors` |
| Water splashes take at most 12 of the 24 sound voices | `--splash-voice-cap` |
| A rescue (Pillier Stren's) completes when its last scientist boards | `--mission-completion` |
| A factory's dock or a new world releases the pad's controls | `--factory-dock-releases-pad` |
| The laser mine's HUD icon shows its grey top, not a black patch | `--hud-laser-top` |

The Cheats and extras group adds:

- **Every cheat in the Cheats Menu** (`--all-cheats`, off by default).
- **Pelagia**, the prototype world (`--prototype-world`, on): the Command
  Centre's dead warpgate wakes for a scientist dropped by it and leads to
  world 1, with a name, a briefing and a way back.
- **Pelagia rework** (`--pelagia-rework`, on, needs Pelagia): world 1
  gains its lagoon, crystals, return gate and factory stock.
- **Warpgate jolt** (`--gate-bend`, on, Vulkan only): a warpgate tearing
  open, crossed or snapping shut yanks and shakes the picture for a
  moment; the HUD stays put. Off, the gate keeps the rest of its look.

## Renderers

Choose the renderer in the launcher's Options or
with `--renderer`:

- **Automatic** (the default) uses OpenGL and falls back to Software when
  OpenGL cannot start.
- **OpenGL** and **Software** play retail's game. Software is the CPU
  pixel reference: identical frames on every machine. Widescreen shows more
  to each side, and the game plays all of it: objects out at the sides act
  as they would in front. At 4:3 with the Normal camera the game is
  retail's exactly ([widescreen](docs/re/PRESENTATION_POLICY.md#widescreen)).
- **Vulkan** is the remaster. With a ray-tracing GPU it path traces the
  world, and the power transformers' plasma flows, swells and shimmers;
  on any Vulkan GPU it adds a modern sky and clouds, new water,
  rain with puddles and wet ground, and reflections on water and metal. A
  warpgate wakes with sparks and bolts, tears open into a window on the
  world it leads to behind a film of liquid, draws in the scenery behind
  it, arcs along its ring, now and then strikes the ground, and tears into
  strands as it shuts, with a sound for each stage and its light on the
  ground (path traced, also in water and metal). It
  offers SMAA, FXAA, TAA and SSAA, and the upscalers your GPU supports:
  NVIDIA DLSS and DLSS Ray Reconstruction (RTX), Intel XeSS and AMD FSR 3.1.
  Only what the GPU can run is listed. Vulkan falls back to OpenGL, then
  Software. See [the remaster's design](docs/INFESTATION-RT-IMPLEMENTATION.md).

Network games play retail's game on every renderer.

The upscalers are libraries beside the executable. The Windows release
zip includes them; for a build of your own,
[`scripts/build-upscalers.ps1`](scripts/build-upscalers.ps1) builds the DLSS
bridge ([`ngx-bridge/`](ngx-bridge/)) and copies them:

- FSR 3.1: AMD's `amd_fidelityfx_vk.dll` (FidelityFX SDK 1.1.4, MIT);
- XeSS: Intel's `libxess.dll` 2.0.2 (Intel Simplified Software License);
- DLSS: the port's `inf_ngx.dll` plus NVIDIA's `nvngx_dlss.dll` and
  `nvngx_dlssd.dll` 310.9.16 (NVIDIA RTX SDK license).

A missing library makes its upscaler unavailable, and the log says so once.

The remastered ambience under Vulkan plays from the `Remastered.pak` built
into release executables; a build without one reads it beside the game's
data. Without a pak retail's sound plays as always. The pak is built from
your own sound files ([`ambience/`](ambience/README.md)); see
[Building](#building).

**Display.** Display offers In a Window, Full Screen (a real mode change)
and Borderless. Resolution offers retail's 512x384 to 1024x768 plus every
mode the monitor reports, in physical pixels. Image scaling
(`--scaling`) is `widescreen` (the default), `four-three`, `stretched` or
`integer`. Camera Style offers Normal, Cinematic and Remastered.

## Performance

The game is CPU-bound and needs an x86-64-v2 processor (SSE4.2: Intel
since 2008, AMD since 2011). On an RTX 5080 desktop at 3840x2160
widescreen, the released Windows build runs OpenGL at 240 to 325 fps and
the Vulkan raster at 210 to 290 fps in the measured scenes, with the GPU
mostly idle. Measurements and method are in
[`docs/PERFORMANCE.md`](docs/PERFORMANCE.md).

## Reverse-engineering notes

[`docs/re/`](docs/re/) holds the writeups behind the port: file formats,
the renderer, actors, missions, audio, input, saves and the network layer.
Start with [`FORMAT_DOCUMENTATION.md`](docs/re/FORMAT_DOCUMENTATION.md),
[`GAMEPLAY_RUNTIME.md`](docs/re/GAMEPLAY_RUNTIME.md) and
[`PIXEL_RUNTIME.md`](docs/re/PIXEL_RUNTIME.md). The notes cite retail
functions and addresses. [`docs/progress/`](docs/progress/README.md) counts
which retail functions the port's code and notes cite;
`scripts/progress.ps1` regenerates it.

Infestation is the successor of V2000: its source tree was named `V3000`,
and it runs on a C++ port of V2000's engine. The V2000 reimplementation is
the sibling project [OpenV2K](https://github.com/xndbogdan/OpenV2K). The
two ports share no format code: the games have different `PreLoad.dat`
grammars, handler framing and render-command streams.

## Building

Requirements on Windows: Rust (`stable-x86_64-pc-windows-gnu`) and MinGW-w64
GCC on `PATH`. Run everything from the repository root.

```sh
cargo build --release                 # target/release/inf-game(.exe)
cargo check --workspace --all-targets
```

On Linux, bundle SDL2 as the releases do (CMake and the X11, Wayland, GL and
audio development packages listed in
[`.github/workflows/release.yml`](.github/workflows/release.yml)):

```sh
cargo build --release -p inf-game --features sdl2/bundled,sdl2/static-link
```

**Remastered.pak.** `python -I scripts/build-remastered-pak.py` builds the
pak from the sound folders [`ambience/manifest.json`](ambience/manifest.json)
names (it needs ffmpeg). `--release` leaves out every sound no licence lets
the port ship. The sounds themselves are not in this repository. Release
builds embed the pak in the executable (`INF_REMASTERED_PAK` names it while
building, read by `build.rs`); other builds read `Remastered.pak` beside the
game's data or executable.

**Releases.** `scripts/release.ps1` builds the Windows package and, in an
`ubuntu:22.04` Docker container, the Linux one, each with the release
`Remastered.pak` (from your sound folders, `-Packs4` and `-Splice`) built
into the executable, the third-party licences and a checksum file; the
Windows zip adds the upscalers' libraries. Each build takes the Sentry DSN
its crash reports go
to from `-SentryDsn`, `OPENINFESTATION_SENTRY_DSN` or the ignored
`.sentry-dsn` file; a build without one cannot send them. `-Publish` creates
the GitHub Release from a clean `main`. The GitHub workflows run only when started by hand.

### Tests and retail data

Most tests read a retail installation copied into the ignored
[`retail/`](retail/README.md) folder (a junction or symlink works). Tests
that can run without it skip; the full suite needs it.

```sh
cargo test -p inf-game --lib    # debug builds test faster
cargo test --workspace --release
```

After cloning, enable the repository hooks once, so each commit refreshes
the progress numbers:

```sh
git config core.hooksPath .githooks
```

## Running and inspecting

```sh
cargo run --release                                  # launcher
cargo run --release -- --data-root retail --no-launcher
cargo run --release -- --data-root retail --renderer software --hidden --frames 600 --fixed-step-micros 16000 --snapshot frontend.png
cargo run --release -- --data-root retail --mode resident --activate 47,48,11 --json
```

`--data-root` always wins; otherwise the game uses the executable's folder
when it holds `PreLoad.dat`, then the launcher's remembered installation,
then `retail/`. `.\scripts\ensure-title-video.ps1` transcodes `Title.avi`
once so the intro video shows in development runs.

Direct runs skip the launcher: `--hidden` (silent, no window),
`--frames`, `--fixed-step-micros`, `--snapshot`, `--input-replay` (a JSON
list of SDL scancode presses by frame) and `--start [STATE.json]`, which
drops straight into a world with a chosen position, inventory and progress
([`harness_start.rs`](crates/inf-game/src/harness_start.rs) maps each field
to [its save slot](docs/re/SAVE_FORMAT.md)). `--director FILE` takes orders
while the world runs: a camera anywhere, held frames, pictures, objects
placed and moved ([`director.rs`](crates/inf-game/src/director.rs) lists
them, `scripts/direct.py` gives them). Use scratch `--settings` and
`--profiles` copies for these, since a results screen saves into the real
`Infest.sav`. `--mode independent` and `--mode resident` print headless
resource reports for one scene.

Other workspace tools: `inf-extract` exports every resource family to an
ignored `extracted/` folder ([asset coverage](docs/re/ASSET_COVERAGE.md));
`inf-viewer` browses models, sprites and terrain straight from the OVLs;
`inf-original-inspect` reads a running retail `Infest.exe`'s memory without
writing to it.

### Discord

While Discord runs on the same computer, your profile shows the level you are
in, how long your campaign has run and the time since you started the game.
The launcher's **Show my level on Discord** option, on by default, turns it
off.

### Bug reports

Start the game with `--session-log` to write `<data-root>/logs/run-<time>.log`
with every key, phase change and a status line every 600 frames, plus a
`.replay` beside it. `--replay-session PATH` replays that run exactly;
`--resume` plays on live from where it ends. Every desktop start keeps a
replay of its own in `logs/replays/` (the newest ten). When the game stops
on a failure, or a frame hangs for 15 seconds, it writes
`infest-crash-log-<time>.txt` in the log folder, naming the failure, the
game state and the last 300 lines printed. Attach the crash log and replay
to a report. With Options' **Send crash reports** ticked (off until you tick
it; its tooltip says what goes), the next start sends each new crash log to the project's Sentry with its
run's replay, settings and saves; the same failure goes once a version.

## Verification harness

The [FGDK harness](https://github.com/xndbogdan/fgdk-harness) is an agent
skill shared by OpenV2K and OpenInfestation. It runs either port headless
and repeatable with the probe flags above, reproduces a player's bug report
from its replay, sweeps every world for regressions and, with
[REA](https://github.com/morluto/rea), compares the port against your own
copy of the retail executable.

## Crate structure

| Crate | Purpose |
|---|---|
| `inf-formats` | `PreLoad.dat`, OVL and resource handler parsers, following the retail loader |
| `inf-game` | The game: launcher, frontend, worlds, renderers, audio, input |
| `inf-extract` | Byte-exact bulk exporter |
| `inf-viewer` | Model, sprite and terrain workbench over the installed OVLs |
| `inf-inspect` | Read-only memory inspector for the retail executable |

## License

OpenInfestation's source code, documentation and authored artwork
(including its icon and launcher header) are licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE)), or
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you explicitly state otherwise, any contribution you
intentionally submit for inclusion in this work, as defined in the
Apache-2.0 license, is dual licensed as above, without any additional terms
or conditions.

This license does not cover Infestation itself. The original game's data,
executable, audio and video remain the property of their respective owners
and are not distributed with this project.

### A note to Frontier Developments

OpenInfestation is modelled on Frontier Developments' own retail code. If
Frontier wants to make use of anything here, for example to polish it up and
release a remaster of Infestation, they are welcome to do whatever they like
with it, without asking and without the conditions of the licences above.
Third-party content (the remastered sounds, libraries and other components
listed in [DISCLOSURE.md](DISCLOSURE.md)) keeps its own terms.

### Credits and third-party notices

- The Vulkan renderer's SMAA is the reference implementation by Jorge
  Jimenez, Jose I. Echevarria, Belen Masia, Fernando Navarro and Diego
  Gutierrez, under its MIT license
  ([details](crates/inf-game/shaders/smaa/README.md)).
- The remastered ambience is made from recordings in the Sonniss GDC Game
  Audio Bundles and from Splice's royalty-free sounds; the full list of
  artists is in [`ambience/manifest.json`](ambience/manifest.json) and goes
  into the pak's `credits.txt`.
- The upscaler libraries in the Windows zip stay under their vendors'
  terms: AMD FidelityFX SDK (MIT), Intel XeSS SDK (Intel Simplified
  Software License) and NVIDIA DLSS (NVIDIA RTX SDK license). NVIDIA, DLSS
  and RTX are trademarks of NVIDIA Corporation. NVIDIA's SDK is not in this
  repository.
- Release packages include `THIRD_PARTY_LICENSES.html` for the Rust
  dependencies, and in the Windows zip the upscalers' licence texts.
- [`DISCLOSURE.md`](DISCLOSURE.md) lists the third-party content release
  executables carry (the remastered sounds in `Remastered.pak`, and the
  runtime components) and the terms each comes under.
