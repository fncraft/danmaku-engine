# danmaku-engine

A Rust engine for danmaku (bullet hell) games. The simulation is
deterministic and headless, and a ready-made application shell runs it
natively or in the browser.

Play [The Thirteenth Bell](games/thirteenth-bell/README.md), a three-stage Lua game with animated sprites, portrait dialogue and scrolling backgrounds. [Easy Mode](games/easy-mode/README.md) is a two-stage game written only with the Lua shortcuts, so it never states a pixel rectangle, a portrait path or an angle.

- **Deterministic.** Q16.16 fixed-point maths, binary angles, 120 Hz ticks
  and seeded random streams. The same inputs give bit-identical runs on
  every machine, with a BLAKE3 state hash to prove it. That makes replays,
  headless tests, bots and balance reports possible.
- **Fast.** Projectiles are stored as a structure of arrays, with swept
  collision in widened integer arithmetic so nothing tunnels. It handles
  100 000 live bullets.
- **Attacks as code.** A pattern builder for rings, fans, lines, circles and
  growing squares: aimed, random or fixed; curving, accelerating, falling,
  changing layer; on parallel timelines with exact rational timing.
  Patterns are validated when the library is built.
- **Batteries included.** Enemies on scripted paths, bosses with timed
  phases and capture bonuses, stage timelines, a campaign, lives, extends,
  score items and grazing. It also includes a wgpu renderer with built-in
  bullet shapes and a sprite atlas, tick-locked music, keyboard bindings,
  menus, saves, screenshots and frame-perfect video recording.

Built for and extracted from
[İSTANBUL ~ The City That Forgot the Dawn](https://github.com/fncraft/istanbul).

## Make a game in Lua

Build the runner once, then start it with no arguments for a menu that
makes game folders and runs, checks and builds games:

```sh
cargo build
./target/debug/danmaku
```

For four stages with one editable Lua file, animated sprites and music, choose **Moon Garden** or run `./target/debug/danmaku new garden --simple`. Replace [art and music by filename](docs/lua/reference.md#assets). Open [the example](examples/moon-garden/main.lua) and arrange [level steps](docs/lua/reference.md#level) to create formations, dialogue and bosses.

Each choice runs one of these commands, which you can also type yourself:

```sh
./target/debug/danmaku new mygame
./target/debug/danmaku check mygame
./target/debug/danmaku run mygame
./target/debug/danmaku build mygame
./target/debug/danmaku build mygame --wasm
```

`danmaku demo` plays the built-in Starfall demo. Builds go to `target/games/`. To try the included campaign, run
`cargo run -- run games/thirteenth-bell`.

In the default Night Shift starter, edit **mygame/setup.lua** for player movement, weapons, bomb and graze
rewards, enemies and attack patterns. Edit **mygame/main.lua** for
dialogue, portraits, waves, bosses and stages. Save and press **R** to
reload. The runner includes Lua 5.4.

- [Build your first Lua stage](docs/lua/README.md) with a complete playable example.
- [Customize shot trails, bomb animations and hit effects](docs/lua/reference.md#effects).
- [Look up Lua functions and defaults](docs/lua/reference.md) for gameplay, attacks, dialogue and music.
- [Export a native or WASM game](docs/lua/README.md#share-your-game) with embedded assets.
- [Browse the starter project](scripts/README.md) and its Lua modules.

## Try making an attack

With Rust installed, run the native pattern preview from this checkout.

```sh
cargo run -- --pattern patterns/spiral.json
```

Edit the JSON, save and press **R** to restart with your changes. Hold
**S** for half speed. The [pattern guide](patterns/README.md)
walks through building an attack and playing it in the campaign.

## Visual Studio (`egui`)

Author full games—setup, player weapons/abilities/reactions, bullet patterns with delayed splits and boss glides, enemies, waves, dialogue, and multi-phase bosses—visually as connected node diagrams with a live playable 120 Hz preview:

```sh
cargo run -p danmaku_editor
```

You can also open an existing diagram, pattern JSON, campaign JSON, or Lua game directly:

```sh
cargo run -p danmaku_editor -- patterns/spiral.json
cargo run -p danmaku_editor -- scripts/first.lua
```

Export directly to idiomatic Lua (`main.lua`), Campaign JSON, or standalone Pattern JSON, or click **Run in Engine** to launch in the full `wgpu` runner.

## Crates

| Crate | What it does |
|---|---|
| `engine_core` | Fixed-point numbers, vectors, angles, ticks, the fixed-step clock, deterministic RNG, state hashing |
| `danmaku` | Projectile storage, motion (curves, acceleration, gravity, layer changes), emitters, swept collision |
| `danmaku_game` | The game framework: `Run`, `GameRules`, `Settings`, the player, enemies, bosses, stages, pickups and the pattern builder |
| `engine_render` | wgpu renderer: viewports, procedural background, instanced procedural shapes and atlas sprites, pixel font, frame capture |
| `engine_audio` | Looping music on kira with crossfades, Ogg/WAV decoding, an offline mixer for recordings |
| `engine_platform` | Window creation and keyboard state on winit, per-application data storage |
| `danmaku_app` | The application shell: window, GPU start-up, game loop, `App` trait, atlas builder, UI, bindings, menus, soundtrack, saves, `--capture` and `--record` |

`engine_core`, `danmaku` and `danmaku_game` never touch a window, GPU or
audio device, so a whole game can run in tests or a terminal.

## Custom Rust hosts

Add the engine as a git dependency (it is not on crates.io):

```toml
[dependencies]
danmaku_app = { git = "https://github.com/fncraft/danmaku-engine" }
```

`danmaku_app` re-exports the other crates (`danmaku_app::danmaku_game`,
`danmaku_app::engine_render`...). A game has two halves:

1. **Rules**: implement `danmaku_game::GameRules`. It supplies the content
   (a `PatternLibrary`, the campaign's stages, its bosses), the `Settings`
   (playfield, player speed and hitbox, lives, extends, item values...)
   and how the player shoots. Optional hooks add the game's own mechanics:
   one-shot actions (bombs, switches), which projectile layers are
   dangerous right now, grazing rewards, what a miss costs, and any per-run
   state, which goes into the state hash. `Run<YourRules>` is then a
   complete, deterministic run: call `tick(input)` 120 times a second.
2. **App**: implement `danmaku_app::App` (`started`, `update`, `draw`) and
   call `danmaku_app::run`. The shell does the rest, in the browser too.

The [root runner](src) includes Starfall, a demo with a title screen, enemy waves, a two-phase boss, bombs,
grazing and pause and game-over screens, all drawn with built-in shapes:

```bash
cargo run --release
cargo test      # a bot clears the stage; runs are deterministic
```

The shell's command-line options work in every game: `--capture
shot.ppm --capture-after 10`, `--record run.mp4 --record-seconds 30`
(needs ffmpeg) and `--no-vsync`.

### Dialogue

Put a conversation in a stage timeline with `(0, StageEvent::Dialogue(INTRO))`.
Combat pauses while the text types. Press Shoot once to reveal a line
and again to continue. Starfall already draws the panel. In your own app,
call `ui.dialogue(game.dialogue.as_ref(), layout.playfield_rect, 2.0)` after the HUD.

```rust
use danmaku_app::danmaku_game::dialogue::Line;
const INTRO: &[Line] = &[
    Line::new("Tower", "Can you see the runway?"),
    Line::new("Pilot", "Only the lights.").with_speed(6),
];
```

Speed is ticks per character (default 4, zero for instant text).
Try the terminal version with `cargo run -p danmaku_game --example dialogue`.

### Art

Without any art, the renderer draws orbs, diamonds, pearls, rings, fish,
rosettes, arrows and hitboxes, coloured per instance. For sprites, give
`danmaku_app::AtlasBuilder` 512 × 512 sheets with an `atlas.json` (frame
rectangles, pivots, collision radii, tick-timed animations; see the
`atlas` module docs). Dialogue portraits can go in a row beneath. Look
frames up by name and draw them with `SpriteInstance::image`.

### Music

`danmaku_app::Soundtrack` plays looping Ogg or WAV tracks and keeps them
locked to the simulation tick. It seeks back after a stall, pauses with
the game and re-anchors after cutscenes. Use 48 kHz, which is exactly 400
frames per tick, and loops a whole number of ticks long.

### The web

Build with [trunk](https://trunkrs.dev). The shell sets up WebGPU or
WebGL2 asynchronously, reads options from the page's query string
(`?--play`), stores saves in `localStorage`, and leaves the audio device
to be opened on the first key press (`App::key_event`).

## Status

Unlicensed for now: all rights reserved by the author.
