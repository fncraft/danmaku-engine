# Make a game with Lua 5.4

[First stage tutorial](../../../docs/lua/README.md) · [Lua API reference](../../../docs/lua/reference.md) · [Troubleshooting](../../../docs/lua/README.md#troubleshooting)

From the repository root, build the runner once and create a fresh game.
With a prebuilt runner you can skip Cargo entirely.

```sh
cargo build -p starfall
./target/debug/starfall --new mygame
./target/debug/starfall --game mygame
```

The new directory contains **main.lua** for the campaign, **setup.lua**
for gameplay and attacks, and two PNG portraits. The starter comes from
[first.lua](first.lua) and [setup.lua](setup.lua). The runner refuses
to overwrite an existing directory.

Press **Z** once to finish typing or again to advance. Arrows move, Shift
focuses, Z shoots, X bombs and Esc pauses. Try changing the first line,
save and press **R**. A successful reload restarts at stage one with the
new script and art. On errors, the current game stays loaded. See the
terminal for the full diagnostic.

## Change the rules in setup.lua

Try making the player faster or changing how often a graze grants a bomb.
Define game settings, enemy templates, player shots, reactions and patterns
before the first stage. All are optional.

```lua
game { title = "Moonrise", subtitle = "One last flight" }
player {
    lives = 4, bombs = 2,
    speed = 360, focus_speed = 145, hitbox = 4, graze_radius = 24,
    shot_interval = 6, protection = 240, bomb_ticks = 150,
    bomb_clear = true, graze_points = 75
}

for i = -2, 2 do
    weapon {
        x = i * 12, y = -16, angle = i * 8, speed = 1400, radius = 5,
        focus_x = i * 5, focus_angle = i * 2
    }
end

on("graze", { every = 20, bombs = 1, points = 1000 })
on("miss", { shield = 300 })
on("bomb", { every = 3, points = 500 })
```

Movement and projectile speeds are in playfield units per second.
Durations here are in ticks (120 per second). Lives range from 1 to 12,
bombs from 0 to 12 and hitbox radius from 1 to 12. Lives apply across
difficulties. A miss restores the starting bombs. Set `bomb_clear = false`
to keep bullets when bombing and `bomb_ticks = 0` to remove bomb protection.

Each `weapon` adds a projectile to the volley, up to 32. The first
replaces the built-in volley. Angles start at straight up and increase
clockwise. Holding Shift substitutes `focus_x` and `focus_angle` if set.
Offsets are relative to the player. Omit all weapon calls for the default.

Each `on` defines a response in addition to the basic action. Counts
start at one and carry across stages. `every` defaults to one. Available
effects are extra `points`, `bombs`, `lives`, `shield` ticks and
`cancel = true` to convert enemy bullets into items. A graze counts once
per bullet. Miss responses run after respawn and cannot undo a game over.

## Split large games into files

`require("setup")` loads setup.lua once per reload. Use dotted names for
subdirectories. For instance, put the following in **mygame/cast/pip.lua**.

```lua
return { portrait = "pip.png", side = "left", speed = 30 }
```

In main.lua, use `local pip = require("cast.pip")`. Modules resolve
from the project root and may return functions or tables. Use letters,
digits and underscores for path components. The loader rejects cycles
and files outside the project. The entry script and modules share 1 MiB
of source and a single execution budget.

## Start small

This whole file is playable. Stage functions run once at load time to build
a timeline. Multiple stages play in declaration order.

```lua
local pip = { portrait = "pip.png", side = "left", speed = 30 }

dialogue("hello", function()
    say("Pip", "You're early.", pip)
    say("Lux", "Check your clock!", { portrait = "lux.png", side = "right" })
end)

stage("Late Again", function()
    dialogue("hello")
    wave("drone", { x = 360, y = -20, to_y = 140, pattern = "drone.aim" })
    wait_clear()
    say("Pip", "Oh.", pip)
end)
```

- Call `say(speaker, text, options)` directly in a stage or inside a named
  conversation. Options are optional. Consecutive lines freeze combat.
  Use `\n` for line breaks. The pixel font supports English and Turkish.
- Use square PNGs with transparent backgrounds. Starfall fits up to ten
  unique portraits into its atlas at 192 × 192 each. Paths are relative to
  the script and must stay inside its directory. Omit `portrait` for text
  alone. The default side is left.
- `speed` defaults to 30 characters per second. Speeds 1–120 round to a
  whole number of ticks per character. Zero displays the line instantly.
- `music("theme.ogg")` switches to a looping 48 kHz Ogg Vorbis or 16-bit
  PCM WAV file. Supply your own audio. `music()` fades out.
- `wait(0.5)` advances the timeline by half a second. `wait_ticks(60)`
  does the same at 120 Hz. A stage wait **allows combat to run**.
  `stage_clear()` is implicit at the end of each stage.

## Design an attack

Define patterns before the first stage. This one loops every two seconds.

```lua
pattern("lighthouse", function()
    for i = 0, 19 do
        ring { count = 8, angle = i * 9, sprite = "blue_orb", speed = 160 }
        wait(0.1)
    end
end)
```

Use `ring`, `fan` or `rain`. Follow each volley with a wait, or leave
out the wait to stack volleys on one tick. End with a positive wait.
The [pattern fields](../patterns/README.md) also work here. Use `repeats`
in Lua because `repeat` is a keyword. Sprite aliases are `star`,
`blue_orb` and `pearl`. Angles increase clockwise from right. For an
aimed attack use `aimed = true` and an optional angle offset.

## Spawn enemies and bosses

Starfall uses a 720 × 960 playfield. A wave call spawns one enemy.
Use a Lua loop for a formation. Choose a built-in `drone` or `warden`
and supply `x`, `y` and `pattern`, or define your own enemy before
the stages. A wave can override the template's default pattern.

```lua
enemy("moth", { health = 15, radius = 12, score = 400, drops = 2,
                pattern = "drone.aim" })

stage("First Light", function()
    wave("moth", { x = 360, y = -20, to_y = 150 })
    wait_clear()
end)
```

Templates require positive health and radius. Score defaults to 500,
drops to one (maximum 64). Optional wave fields control the path.

| Field | Default | Meaning |
|---|---|---|
| to_x, to_y | spawn position | Glide destination |
| travel | 90 | Ticks for the glide |
| hold | 180 | Ticks to remain there |
| vx, vy | 0, -120 | Exit velocity in units per second |
| fire_delay | 60 | Ticks from spawn until shooting |

`wait_clear()` waits for all enemies to leave or be defeated. A boss
automatically holds the timeline until its last phase ends. For example,
put this inside a stage after defining the lighthouse pattern.

```lua
boss {
    name = "Lux", x = 360, y = 220, radius = 32,
    phases = {
        { name = "Beacon", pattern = "lighthouse", health = 500,
          seconds = 20, sway = 100, period = 480, bonus = 50000 }
    }
}
```

Every phase requires a known pattern, positive health and a timeout in
seconds. Omit sway for a stationary boss. Period is in ticks.

## Validate and ship

Validate a game without a window or run its exported data.

```sh
./target/debug/starfall --check-script mygame/main.lua
./target/debug/starfall --game mygame --export mygame/game.json
./target/debug/starfall --script mygame/game.json
```

Use a new output filename for each export. Keep the JSON beside main.lua
so asset paths still resolve. Modules are compiled into the JSON. Players
using the native runner can also play the Lua folder directly.

For a standalone build, set `DANMAKU_GAME` to the absolute path of your
exported JSON. Cargo embeds the campaign and referenced PNG, WAV and Ogg
files. The game opens on its own title screen. Pass `--play` to skip it.

```sh
DANMAKU_GAME="$PWD/mygame/game.json" cargo build --release -p starfall
DANMAKU_GAME="$PWD/mygame/game.json" cargo build --release -p starfall --target wasm32-unknown-unknown
```

The native executable is in target/release. The WASM artifact goes in
target/wasm32-unknown-unknown/release and needs the usual browser loader.
Without the variable, Starfall keeps its original menu and `--story`
plays the bundled example. The browser uses `?--story` for that option.

## How playback works

Lua runs at load time. Rust handles input, collisions, bullets and the
declared responses each tick. WASM runs the exported commands without Lua.
For replay playback keep the same content, rules, input and seed.

Available Lua features include functions, loops, tables, `ipairs`, `assert`,
project-local `require` and math functions floor, ceil, min, max and abs.
There is no general file I/O, OS access or random number API. Use trusted
content. Custom physics, new kinds of event effects and arbitrary live
tick callbacks require extending the host.

For a custom host, use `danmaku_app::script::export_file` on native for
projects or `export_lua` for a single in-memory script. Call
`Campaign::from_json` on either target. Its `start` method applies player
settings to a stage run. Use [rules.rs](../src/rules.rs) as a reference
for calling `Gameplay::fire` and `Gameplay::react`, and [story.rs](../src/story.rs)
for asset loading.
