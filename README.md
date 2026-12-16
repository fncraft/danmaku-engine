# danmaku-engine

A Rust engine for danmaku (bullet hell) games. The simulation is
deterministic and headless, and a ready-made application shell runs it
natively or in the browser.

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

## Making a game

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

[`examples/starfall`](examples/starfall) is a complete small game in about
600 lines. It has a title screen, enemy waves, a two-phase boss, bombs,
grazing and pause and game-over screens, all drawn with built-in shapes:

```bash
cargo run --release -p starfall
cargo test -p starfall      # a bot clears the stage; runs are deterministic
```

The shell's command-line options work in every game: `--capture
shot.ppm --capture-after 10`, `--record run.mp4 --record-seconds 30`
(needs ffmpeg) and `--no-vsync`.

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
