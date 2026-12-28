# Twin Karumba: Rust prototype (level 1)

By Glen Ogilvie. **Beta: not yet free to copy or change.** See [LICENSE](LICENSE) and [AUTHORS](AUTHORS).

This is the first of the three bake-off prototypes (Rust + macroquad, then Go + Ebitengine, then C++ + raylib). It plays the whole of level 1 from `levels/level1.txt`, from the coastline through the cave to the Base Core boss, in 1 or 2 players.

## Run it

Ready-made builds for Windows, macOS and Linux are on the [releases page](https://github.com/nelg/twin-karumba/releases) and the [website](https://nelg.github.io/twin-karumba/). Each download holds just the game, a single file with everything built in:

- **Windows:** unzip `twin-karumba-windows-x86_64.zip` and run `twin-karumba.exe`. It isn't signed yet, so Windows may say "Windows protected your PC": choose *More info*, then *Run anyway*.
- **macOS** (Apple Silicon and Intel): unzip `twin-karumba-macos-universal.zip` and open *Twin Karumba*. The first time, right-click it and choose *Open*, because it isn't signed yet.
- **Linux** (x86-64): unpack `twin-karumba-linux-x86_64.tar.gz` and run `./twin-karumba`.
- **Android** (8.0 or newer, 64-bit ARM): open `twin-karumba-android.apk` on the phone and allow installing from that app when asked. It isn't on Google Play.

The builds come from `.github/workflows/build.yml` on every push. To publish a release, add a `## v<version>` section to CHANGELOG.md (it becomes the release notes), set `version` in Cargo.toml and run `git push origin main:release`: the pipeline creates release `v<version>` with the three files.

Build it yourself (any OS):

```sh
# one-off: install Rust from https://rustup.rs
# Ubuntu/Debian also needs:
sudo apt install build-essential pkg-config libasound2-dev libx11-dev libxi-dev libgl1-mesa-dev
cargo run --release
```

The first build downloads and compiles the dependencies, which takes about a minute. After that a rebuild takes a few seconds.

**Android build:** `android/build-apk.sh` makes `target/android-apk/twin-karumba.apk` (it needs the Android SDK and NDK; the comments at the top list what else). The pipeline runs it as the `android` job. The game code is the same; `src/touch.rs` adds the touch controls.

**Single-file build** (for packaging): `cargo build --release --features embed` packs everything in `assets/` into the executable (about 5.4 MB instead of 1.9 MB), so `target/release/twin-karumba-rs` runs on its own with no `assets/` folder. The high score is then saved next to the executable (or in `~/.local/share/twin-karumba/` when it's installed under `/usr`). Without the flag the game reads the `assets/` folder as usual, which is handier while editing art, levels or tuning.json. `build.rs` does the packing; no extra libraries are needed.

## Play it in a browser

The same game also builds to WebAssembly and runs in a web page (WebGL and Web Audio), with nothing to install:

```sh
rustup target add wasm32-unknown-unknown   # one-off
web/build.sh
python3 -m http.server -d dist/web 8000    # then open http://localhost:8000
```

`web/build.sh` puts four files in `dist/web/`: the page, the game (`twin-karumba.wasm`, about 4.7 MB with `assets/` packed inside), macroquad's loader, and `web/twin-karumba.js`, which gives the game what a browser doesn't have built in. Any static web server can host the folder. What's different from the desktop game:

- **Sound** starts on your first key press or click, because browsers don't let a page make sound before that. The game still mixes everything itself, once per frame instead of in a background thread, and hands the result to Web Audio.
- **Ctrl isn't a fire key**, because Ctrl with a move key is a browser shortcut (Ctrl+W closes the tab). In 1 player fire with Z, Space or F; P2 fires with Enter or K.
- **Full screen** is the browser's own (F11), or Alt+Enter. **Esc** on the title does nothing, as there's nothing to quit to.
- **The high score** is kept in the browser's local storage.
- **Test switches** go in the page address instead of the environment: `TK_PLAY=1 TK_START_SECTION=4 TK_GOD=1` becomes `?play=1&start_section=4&god=1`. The ones that write files or quit (`TK_SHOTS`, `TK_QUIT`, `TK_RENDER_XM`) are desktop only.

## Controls

| | Move | Fire | Bomb | Crane |
| --- | --- | --- | --- | --- |
| 1 player | Arrows or WASD | Z, Space, F or Left Ctrl | X, C, G or Left Shift | E, H, / or Right Alt |
| 2 players: P1 | WASD | Space or F | Left Shift or G | E |
| 2 players: P2 | Arrows | Right Ctrl, Enter or K | Right Shift or L | / or Right Alt |
| Mouse (M toggles) | Heli chases the cursor | Left button | Right button | Middle button |

**Touch (Android):** drag a finger anywhere to fly, like a trackpad: the heli moves as far as your finger does, from wherever it is, so your finger never has to cover it. It hovers when you let go. FIRE and BOMB are see-through buttons stacked on the right (FIRE at the bottom, BOMB above it), so the left hand steers and the right thumb shoots. Hold FIRE to fire. (`TK_FIRE_MODE=auto` tries auto-fire instead: the guns fire by themselves while steering when something is on screen ahead, and a tap on FIRE switches it off and on.) The crane is automatic: hover in range for a quarter of a second. The phone's Back button or the pause button under the HUD pauses (Back again: title). The picture is stretched to fill the phone's screen. The level code gets its own full-screen number pad. With no keyboard, high scores go on the board without typing, under the owner's name from the phone's device name ("Glen's Pixel" gives GLEN, else PILOT). Pushing the finger ahead of the heli at the right-hand limit hurries the scroll, like holding right on the keys. It's 1 player until a keyboard or game controller is used; a controller plays as P2's keys (stick or D-pad, A/R1 fire, B/L1 bomb, X/Y crane, Start pause), so in 1-player mode it flies P1.

Hold fire for the cannon and hold bomb to keep dropping torpedoes as they reload. P2 can drop in any time by pressing their fire key.

Debug keys: **1** to **9** (top row or keypad) jump to that section. A level with a jump in it doesn't count for the hall of fame. Compile with `TK_NO_SECTION_SKIP=1` in the environment to leave out skipping, both these keys and the buttons in the touch pause menu. **F3** swaps the music to level 2's song (Fifth Rotor) and back.

The title logo is the chrome style; set `title.logo` to `sunset` in tuning.json for the sunset racer one. The game opens full screen in CRT mode. Other keys: **V** or **F2** toggles CRT mode, **N** toggles sound, **P** pauses, **F11** toggles full screen, **Esc** returns to the title (or quits from the title).

**Linux packages:** `packing/` builds an Arch package and an RPM, both with a menu entry and the Android icon. Run `makepkg -si` in `packing/arch`, or see the top of `packing/rpm/twin-karumba.spec`. The version is in `Cargo.toml`, `packing/arch/PKGBUILD` and the spec: change all three together (the GitHub build checks they match).

**Level 4:** the briefing asks if you want your laser angled, up to 35° up or down (up / down keys, fire to take off; each player sets their own, and it only lasts for level 4). Solar panels are mirrors for the laser, and bombs break them. In the level file `/` is a panel at 45° on the ground, `\` the same under a roof, and the digits 0 to 8 are panels with a slope of 20° each (they hang when the tile above is solid); the header's `shield: gallium` and `laser_adjust: 35` switch on the stronger shield and the choice.

Test switches for it: `TK_LEVEL=4`, `TK_LASER_ANGLE=-10` (minus is up), `TK_AUTOPILOT=low` (skims the ground with the laser on) and `TK_STEPS=50` (plays 50 steps per drawn frame).

**Level 5:** a tall map like level 3. `c` in the level file is a base's pad, which waits for a gallium canister from the crane. The header's `bases:` names them in order, `captured: 5` is the one the enemy holds, and a `|` within 8 tiles of a pad holds the camera there until the base's shield is up.

**Recordings:** `src/replay.rs` records the controls of every frame, and plays them back through the same code. `TK_RECORD=run.tkr` keeps the run when the game quits, and `TK_REPLAY=run.tkr` plays it (`?replay=run.tkr` in the browser); hold right to run it 4 times as fast. A recording plays on later versions too, as long as its level files and the rules of the game stay the same. The test `old_recordings_still_play` flies `tests/all-levels.tkr` through all five levels and fails when a change breaks that. If the change is worth it, add 1 to `RULES` in `src/replay.rs` and make that file again (`cargo test --release record_all_levels -- --ignored`); players then lose the runs they kept. To keep it exact, game code uses the sines in `src/det.rs`, and nothing that only draws may use macroquad's random numbers. A run made with test switches such as `TK_GOD` needs the same switches to play back.

**Level codes:** a build made on your own machine has fixed ones for testing: 4721 (level 2), 8352 (3), 6194 (4) and 3057 (5). The GitHub builds are compiled with `TK_RANDOM_CODES=1` in the environment, and then `src/codes.rs` makes the codes from a random number, saved in `level-codes.txt` next to the high scores at the first start, so they differ on every device. To try that yourself: `TK_RANDOM_CODES=1 cargo run --release`. A browser build for the website needs it too: `TK_RANDOM_CODES=1 web/build.sh`.

**Hall of fame:** after the winner screen, `src/hall.rs` offers to publish the run and its recording. The service, and how to put it online, is in [hall/](hall/README.md). The best finished run of each level is kept in `level1.run` to `level5.run` next to the high scores (`src/history.rs`), and joined into one recording when a run began from a level code. If a level has no finished run, the game says which, and the run can't go in. The start menu and the high score board open the hall inside the game (`src/world.rs`): only then does the game go online, and after 5 seconds without an answer it shows the address of the web page (`hall.page`) with a QR code. Picking a run there fetches its recording and plays it. The service's address is `hall.url` in `assets/tuning.json`; while that's empty the game doesn't offer it.

## What's in

- **Level:** reads the shared ASCII file and smooths it like `level_render.py`. Meadows roll, rock slopes, while cliffs and metal keep hard edges. The `<` and `>` markers slow the scroll in the cave, and the section digits act as checkpoints.
- **Land:** baked on the fly, 512 px at a time, from the 64 px palette textures. It has a lit rim, grass tufts, cave drips, snow caps on high peaks, metal decks, and a dithered 40 px palette blend at section changes. The three parallax layers crossfade between palettes.
- **KX-2:** direct flight with a 7° visual tilt. It's limited to 3/4 of the screen forward, and holding back slows the scroll to 60%. The lives digit is drawn on the hull. The mounted torpedo reloads with the slide and bounce, and the shield force field shows while the shield has charge.
- **Weapons:**
  - Cannon: up to 5 bullets on screen, fired along the ship's tilt.
  - Torpedo bombs: arc, jitter, wobble and pitch as in tuning.json, up to 3 falling.
  - Laser pickup: kills any enemy after 0.1 s of contact (`player.laser.dwell_to_kill`), armoured ones too, and balloons at once.
- **Enemies:** all 16 types from the level, plus the boss.
  - Fuel depot, rocket, tank, flak, ceiling turret and whirler swarms.
  - Scout chopper, rocket truck, gun tower, drone pad with its drones, and fighter.
  - H2 balloon, whose blast chains. Mine, radar dish (shuts down flak) and falling rocks.
  - Base Core: two gun pods, and a core that opens between volleys.
- **Rules:**
  - Fuel drains over 45 s, with an alarm under 20%. With an empty tank the heli falls.
  - Bullets destroy everything. Armoured ground targets (tank, rocket truck, turrets, gun tower, flak, radar, drone pad, rockets on their pad, rocks) take 2 bullets (`level_flow.armour_bullet_hits`). A bomb kills anything at once.
  - One hit kills unless the shield is up. Shots cost a third of the shield, and rams cost what tuning.json says.
  - In 1 player, a lost life restarts the section. In co-op, a downed player comes back in place while the other is still flying.
  - Extra life at 10,000 points, then every 30,000.
  - Pickups are per player in their colour: S, F, 1UP and L.
  - Hover low over a stranded pilot (@), a supply cache (+) or a crane fuel tank (fuel C) and press the crane key to run a short hoist. "CRANE" blinks over the item when you're close enough. The scroll stops, and the crew door or cargo door frame plays. Each rescued pilot is +1 life, and a cache fills fuel and shield.
- **Art variants:** fuel A is shot for fuel, fuel B sits on airstrip metal, and fuel C is lifted with the crane. Radar B appears where enemies are dense. Ceiling turrets (3 kinds), mines (2), rocks (3) and pilots (2) are picked at random. Turret barrels swing to track you.
- **Sound output:** our own mixer. On Linux it sends sound to PulseAudio, so it works with PipeWire's Pulse layer, and falls back to ALSA if there's no Pulse server (`TK_AUDIO=alsa` forces ALSA). On Windows and macOS it plays through `cpal` (WASAPI / CoreAudio), and in a browser through Web Audio. The game prints which one it uses at start.
- **Look and sound:** additive glow, layered explosions with sparks, smoke and debris, and screen shake. HUD bar, title screen and the 27 sound effects.
- **Music:** the .xm songs play live through our own small XM player (`src/xm.rs`, no extra library), so the music follows the game (`src/music.rs`):
  - Each section starts its own part of Karumba Beach. Flying into the next section changes at the end of the current pattern, so it stays in time.
  - Player 1's lead is the chip in sections 1 and 3, the accordion in 2, the twang guitar in 4, and chip plus twang in 5.
  - Player 2's lead is a flute (or a harp: `music.p2_lead` in tuning.json) while P2 is flying. In co-op each lead only plays while its player is alive.
  - In the cave, kick and snare drop out, the hats go quiet and the tempo eases.
  - The title screen plays Karumba Beach with the twang guitar lead. The boss has no song of its own yet.
  - Pausing turns the music right down.
  - Level 2 (not built yet) will play Fifth Rotor (`assets/music/fifth-rotor.xm`, set by `music.level2_song`), Beethoven's 5th as a techno chip tune that loops. Press **F3** in level 1 to hear it.

## Not yet / placeholders

- **Placeholder art:** only the Base Core boss is still painted in code (`src/pixel.rs`), while new boss ideas are being picked.
- **Not in this level:** clouds, the radar pickup, airport landing and enemy airfields aren't in `level1.txt` yet, so they aren't coded.
- **Hoist:** a short version of the crane scene. There's no swinging arm animation yet.
- **Music:** no boss song yet, no low-fuel cue, and no victory or game-over sting.
- **No gamepad support yet.**

## Tuning

Every number comes from `assets/tuning.json`, so you can edit it without recompiling. The prototype added its own guesses under `player.flight` and a new `level_flow` block:

- `player.flight.speed_x`, `speed_y` and `mouse_speed`: flight speed (260, 240 and 300 art px/s)
- Fuel tank time and refill amounts
- `hitbox_half`
- Pickup drop chance, extra-life scores, hoist time, crane reach (`hoist_max_height`, now 152 art px) and boss hit points

## Code tour (src/)

| File | What it does |
| --- | --- |
| `build.rs` (project root) | with `--features embed`, lists assets/ so they're packed into the executable |
| `main.rs` | window, title screen, input mapping, render target, CRT shader |
| `level.rs` | parses the ASCII level and builds the ground and roof height maps |
| `terrain.rs` | bakes land chunks and draws the parallax sky |
| `game.rs` | players, enemies, weapons, pickups, boss, checkpoints (the big one) |
| `replay.rs` | records a run's controls and plays it back |
| `det.rs` | sines that are the same on every system, for recordings |
| `run.rs` | how a whole game was flown, and the winner screen |
| `fx.rs` | explosions, particles, glow flashes |
| `hud.rs` | the HUD bar |
| `touch.rs` | touch controls: steering finger, FIRE/BOMB buttons, pause menu and number pad |
| `xm.rs` | the .xm tracker player |
| `music.rs` | picks songs and channel mixes from the game state |
| `pixel.rs` | placeholder sprites painted in code, glow texture, the 5x5 HUD font |
| `assets.rs` | file loading, sprite sheets, sound effects |
| `tuning.rs` | tuning.json to a typed `Cfg` struct |
| `platform.rs` | what differs in the browser build: test switches, high score, the page's functions |
| `web/` (project root) | the browser build: page, `twin-karumba.js` (sound, high score, input fixes) and `build.sh` |

Comments marked "Rust note" explain the Rust-specific parts.

## Test switches (environment variables)

In the browser build these go in the page address, e.g. `?play=1&god=1` (see *Play it in a browser*).

| Variable | Effect |
| --- | --- |
| `TK_PLAY=1` or `TK_PLAY=2` | skip the title |
| `TK_START_SECTION=4` | start at section 4 |
| `TK_GOD=1` | can't die |
| `TK_LASER=1` | P1 starts with the laser |
| `TK_AUTOPILOT=1` | the game flies P1 |
| `TK_MUTE=1` | no sound |
| `TK_AUDIO=alsa` | skip PulseAudio and use ALSA |
| `TK_CRT=0` | start without CRT mode (it's on by default) |
| `TK_WINDOWED=1` | start in a window instead of full screen |
| `TK_SHOTS=5:a.png,9:b.png` | save 1080p screenshots at those times |
| `TK_QUIT=10` | quit after 10 seconds |
| `TK_RECORD=run.tkr` | keep the recording of the run when the game quits |
| `TK_REPLAY=run.tkr` | play a recording |
| `TK_HALL=http://localhost:8787` | use a hall of fame running on this computer, for test runs too |
| `TK_TOUCH=1` | touch controls on a desktop (left mouse button = finger) |
| `TK_FILL=1` | stretch the picture to fill the window, as on phones |
| `TK_TOUCH_FINGER=300,330` | with `TK_TOUCH`: hold a finger down there (art px) |
| `TK_TOUCH_TAPS=1:500,230;2:403,358` | with `TK_TOUCH`: tap there at those times |
| `TK_FIRE_MODE=auto` or `sticky` | touch fire: auto-fire while steering, or tap FIRE to start/stop (default: hold FIRE) |
| `TK_RENDER_XM=song.xm:out.raw:30` | render 30 s of a song to raw 16-bit stereo and quit |
| `TK_RENDER_MUTE=6,7,8,9` | with `TK_RENDER_XM`: silence those channels (6-9 are Karumba Beach's extra in-game leads) |
