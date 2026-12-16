# Lua API reference

[First game](README.md) · [Player](#player) · [Weapons](#weapon) · [Rewards](#on) · [Patterns](#pattern) · [Enemies](#enemy) · [Stages](#stage) · [Bosses](#boss) · [Dialogue](#dialogue-and-say) · [Music](#music) · [Modules](#require) · [Limits](#limits)

These defaults apply to the `danmaku` runner. A different host can supply other settings, sprites, enemy templates and built-in patterns.

## Where calls belong

| Context | Calls |
|---|---|
| Before the first stage | `game`, `player`, `weapon`, `on`, `enemy`, `pattern` |
| Outside stage and pattern bodies | Define a named conversation with `dialogue(name, body)`. Declare each stage with `stage(title, body, subtitle)`. |
| Before the first stage, for art | `sprite`, `animation`, `background` |
| Inside a pattern | `ring`, `fan`, `rain`, `spiral`, `wait`, `wait_ticks` |
| Inside a stage or a conversation it calls | `wave`, `row`, `wait_clear`, `boss`, `say`, `dialogue(name)`, `music`, `wait`, `wait_ticks`. Use `stage_clear()` to end the stage. |
| Anywhere | `seconds`, `print` |

A body is a Lua function called at load time. Use finite loops and functions to generate commands. Options are copied when you call a function, so you can reuse one table. Numeric options are rounded to whole numbers, so `x = 100 * math.cos(a)` works. `wait(seconds)` keeps fractions to the nearest tick.

Errors start with the file and line to fix, such as `main.lua:12: ring() has no option "speeed". Did you mean "speed"?`. `print(...)` writes values to the terminal, prefixed by its file and line.

The playfield measures **720 × 960**. The origin is at the upper left. Positive x moves right and positive y moves down. Speeds are in units per second, angles in degrees clockwise and durations in ticks unless specified. **120 ticks = 1 second.**

## game

`game { title = "Beacon", subtitle = "Watch the gaps" }` sets the window and menu title. Use once at most. If supplied, `title` must be a nonblank string. The subtitle defaults to an empty string. Omitting the call keeps the Starfall title. A stage has its own title card.

## player

`player { lives = 4, bombs = 2 }` overrides selected settings once for the campaign. All fields are optional.

| Field | Default | Meaning and range |
|---|---|---|
| `lives` | 5 on Easy, 3 otherwise | Starting lives, 1–12. An override applies to every difficulty. |
| `bombs` | 3 | Bombs at start and after a miss, 0–12 |
| `speed` | 340 | Movement speed, 0–3000 |
| `focus_speed` | 150 | Movement speed while holding Shift, 0–3000 |
| `hitbox` | 4 | Collision radius, 1–12 |
| `graze_radius` | 24 | Extra distance beyond the hitbox for a graze, 0–255 |
| `shot_interval` | 5 | Ticks between volleys while shooting, 1–65535 |
| `protection` | 240 | Respawn protection in ticks, 0–65535 |
| `bomb_ticks` | 120 | Protection granted by a bomb, 0–65535 |
| `bomb_clear` | true | Convert enemy bullets into score items on bomb use |
| `graze_points` | 50 | Base points per graze, nonnegative |

## weapon

`weapon { x = -12, angle = -10, focus_angle = -2 }` adds one projectile to every player volley. Supply up to 32 emitters. Without any calls, The runner fires three shots that narrow while focused. Defining just one emitter replaces that entire default volley.

| Field | Default | Meaning |
|---|---|---|
| `x`, `y` | 0, −16 | Offset from the player, −256 to 256 on each axis |
| `angle` | 0 | Relative to **straight up**. Positive angles point toward the right. |
| `focus_x`, `focus_angle` | `x`, `angle` | Replacement values while focused |
| `speed` | 1500 | Shot speed, 1–3000 |
| `radius` | 6 | Collision radius, 1–32 |

`weapon { shots = 5, spread = 40, focus_spread = 6 }` adds a fan of emitters in one call. `spread` is the full width in degrees (default 0), `focus_spread` the width while focused (default: unchanged) and `gap` the sideways distance between neighbouring shots (default 8). Other fields apply to every shot, with `angle` and `x` moving the whole fan.

Each hit deals one damage. Use `player.shot_interval` in the player options to set the cadence for all emitters.

## on

`on("graze", { every = 20, points = 500, bombs = 1 })` grants an extra 500 points and a bomb on grazes 20, 40, 60 and so on. The second argument is a table of effects. The engine evaluates up to 64 rules in declaration order. Counters start at one and continue across stages.

| Event | When it counts |
|---|---|
| `"graze"` | A bullet grazes a vulnerable player for the first time. Base points are already awarded. |
| `"bomb"` | A bomb is successfully spent, after its normal effects. |
| `"miss"` | The player respawns and bombs reset. The final game-over hit cannot trigger a rescue. |

| Field | Default | Effect |
|---|---|---|
| `every` | 1 | Trigger on multiples of this positive integer |
| `points` | 0 | Add points |
| `lives`, `bombs` | 0 | Add to the corresponding stock, up to 12 each |
| `shield` | 0 | Ensure at least this many ticks of invulnerability remain, up to 65535 |
| `cancel` | false | Turn all current enemy bullets into score items |

## pattern

`pattern(name, body)` defines a named attack that loops independently for each enemy or boss phase. Scripted pattern names must be unique. The runner also supplies `drone.aim`, `warden.spiral`, `nova.bloom` and `nova.starfall`.

### ring, fan and rain

| Call | Formation |
|---|---|
| `ring { count = 8 }` | Even spacing around a full circle, starting at the chosen angle |
| `fan { count = 5, spread = 60, aimed = true }` | Arc centred on the chosen direction |
| `rain { count = 3 }` | Independent, seeded horizontal positions along the top edge |

| Field | Default | Meaning |
|---|---|---|
| `count` | 8 for rings, 5 for fans, 3 for rain | Positive number of bullets per volley |
| `speed` | 120 | Initial speed, 0–3000 |
| `radius` | 6 | Collision radius, 1–255 |
| `sprite` | `"star"` | Orange diamond (`"star"` or 0), blue orb (`"blue_orb"` or 1), purple pearl (`"pearl"` or 2) |
| `angle` | 90 or 0 when aimed | **0 points right**, 90 down, 180 left, −90 up. When aimed, this becomes an offset from the player direction. |
| `aimed` | false | Aim at the player's position when the volley fires |
| `spread` | 45 | Total fan width, 0–359. Only valid on fans. |
| `curve` | 0 | Change in heading during flight, degrees per second |
| `acceleration` | 0 | Change in speed per second |
| `repeats` | 1 | Total volleys, including the first. Use `repeats` because `repeat` is a Lua keyword. |
| `turn` | 0 | Angle added between successive repeats of this volley |
| `every` | None | Seconds after **each** repeat. A friendlier spelling of `wait`. Use one or the other. |
| `wait` | 0 | Ticks after **each** repeat, including the last. A subsequent wait call adds to this value. |

The following definition fires four six-bullet rings at ticks 0, 12, 24 and 36. At tick 48 the fan and rain fire together. The next cycle starts at tick 120. Put this definition before a stage and use `pattern = "crosswind"` in an enemy or phase.

```lua
pattern("crosswind", function()
    ring { count = 6, repeats = 4, turn = 15, wait = 12 }
    fan { count = 5, aimed = true, spread = 60, speed = 180 }
    rain { count = 3, acceleration = 30, sprite = "pearl" }
    wait_ticks(72)
end)
```

### spiral

`spiral { count = 6 }` is a ring that turns each time, without angle arithmetic. It takes the ring fields with different defaults: `repeats = 30`, `turn = 12` and `every = 0.1`. Pass `turn = -12` to reverse it or `wait` in ticks in place of `every`.

### wait and wait_ticks

`wait(0.25)` and `wait_ticks(30)` are equivalent. Seconds round to the nearest tick, with ties rounded up. Each call rounds independently.

- Inside a pattern, wait after firing. Every pattern needs a volley. If the last volley has no wait, the pattern rests for one second (120 ticks) before it repeats. The combined wait on one volley can be at most 65535 ticks.
- `seconds(1.5)` returns 180, for options counted in ticks such as `hold = seconds(1.5)`.
- Inside a stage, a wait delays the next event while enemies and bullets keep moving. Successive waits add together.

## enemy

`enemy("moth", { health = 15, radius = 12, pattern = "drone.aim" })` defines a reusable template. Use a unique nonblank name of up to 80 bytes. A scripted template takes precedence over a built-in template with the same name.

| Field | Default | Meaning |
|---|---|---|
| `health` | 10 | Positive number of hits |
| `radius` | 14 | Radius for collisions with player shots, 1–255 |
| `score` | 500 | Points on defeat |
| `drops` | 1 | Number of score items dropped on defeat, 0–64 |
| `pattern` | None | Default pattern name. Supply one in the wave if omitted here. |

The runner's built-in `drone` has 20 health and `warden` has 140. Supply a pattern when spawning either.

## stage

`stage(title, body, subtitle)` appends one stage to the campaign. Supply a title string and a function. The final subtitle string is optional. In place of the subtitle, an options table can come before or after the body: `stage("Dusk", { subtitle = "Act one", background = "sky.png", music = "dusk.ogg" }, function() ... end)`. The background is that stage's scrolling art, and the music starts with the stage. Define at least one stage. The player carries score and lives into the next stage.

### wave

`wave("moth", { x = 360, y = -20, to_y = 150 })` spawns **one** enemy. It glides to its destination, holds, then drifts until it leaves. `wave("moth")` alone enters from the top centre. Use `row` or a Lua loop and stage waits to stagger a formation.

| Field | Default | Meaning |
|---|---|---|
| `x` | 360 | Starting x. Also `"left"` (180), `"center"` (360) or `"right"` (540), which `to_x` accepts too. |
| `y` | −24 | Starting y. When you leave out `y`, `to_y` defaults to 160. |
| `pattern` | Template's pattern | Name of the attack to fire |
| `to_x`, `to_y` | Starting coordinates | Destination of the glide |
| `travel` | 90 | Glide duration in ticks, with a minimum of one tick |
| `hold` | 180 | Ticks to remain at the destination |
| `vx`, `vy` | 0, −120 | Exit velocity in units per second |
| `fire_delay` | 60 | Age in ticks at which firing becomes possible |

`row("moth", { count = 4, every = 0.5 })` spawns `count` enemies (default 4) spread evenly across the width, `every` seconds apart (default 0.4). Other options go to each `wave`. The row ends without a wait after the last enemy.

Enemies fire while on screen and above y = 640. An enemy that spawns outside the playfield must enter it before the engine can remove it for departing.

### wait_clear and stage_clear

`wait_clear()` pauses the timeline until every stage enemy is gone. Bullets can still be in flight. A boss already blocks the timeline until defeated.

`stage_clear()` ends the current stage. The engine adds it automatically if you omit it. Put it last and call `wait_clear()` first if the player must defeat the remaining enemies.

## boss

`boss { name = "Keeper", phases = { ... } }` starts an encounter. List phases consecutively in a Lua array starting at index 1. A boss with one phase can skip the list: `boss { name = "Keeper", pattern = "spin", sway = 80 }` takes the phase fields directly.

| Boss field | Default | Meaning |
|---|---|---|
| `name` | Required | Boss name shown in the HUD |
| `title` | Empty string | Additional title metadata |
| `x`, `y` | 360, 220 | Home position |
| `radius` | 32 | Collision radius, 1–255 |
| `phases` | One phase from the boss fields | At least one phase table |
| `portrait` | Found by name | Side-panel portrait when the boss has none from dialogue. `false` for none. |

| Phase field | Default | Meaning |
|---|---|---|
| `pattern` | Required | Attack name |
| `health` | 400 | Positive number of hits |
| `seconds` | 30 | Time limit in whole seconds, 1–65535 |
| `name` | None | Optional named attack shown in the HUD |
| `bonus` | 50000 | Points for depleting health without a miss during the phase |
| `sway` | Still | Horizontal amplitude, 0–4096 |
| `period` | 480 | Ticks per sway cycle, 1–65535 |

A timeout advances the phase without the capture bonus. The engine converts enemy bullets into score items at phase end.

## dialogue and say

`dialogue(name, body)` registers a reusable scene outside a stage. Call `dialogue(name)` inside a stage to insert its commands. Define it before you use it. You can also call `say` directly inside a stage.

`say(speaker, text, options)` takes two strings and an optional table. Consecutive lines pause combat. Each fresh Z press finishes the line or advances. A stage wait between lines resumes combat during that interval.

| Field | Default | Meaning |
|---|---|---|
| `portrait` | Found by name | Relative path to a PNG file. `false` for none. |
| `side` | Automatic | `"left"` or `"right"` above the dialogue box |
| `speed` | 30 | Characters per second, 1–120, rounded to whole ticks per character. Zero reveals instantly. |

A speaker keeps the portrait, side and speed of their earlier lines, so you set them once. Without a portrait, the loader looks for the speaker's name in lowercase with spaces as underscores: `pip.png`, `portraits/pip.png`, then `cast/pip.png`. The `hero` from `game`, or else the first speaker, stands on the left and every other speaker on the right. A blank speaker is narration and gets neither.

Use `\n` for line breaks. Speaker names may use up to 256 UTF-8 bytes and text up to 4096 bytes per line. The font supports English and Turkish. Unsupported glyphs appear as question marks. Use square PNGs with visible pixels. The runner fits up to ten unique portraits at 192 × 192 each.

## music

`music("audio/theme.ogg")` switches to a looping track. `music()` fades out the current track. Supply 48 kHz Ogg Vorbis or 16-bit PCM WAV files with lowercase `.ogg` or `.wav` extensions. Keep assets inside the entry script's folder or its subdirectories.

## require

`local cast = require("story.cast")` loads **story/cast.lua** relative to the entry file. Each module runs once per load. Its return value is cached, or `true` if it returns nothing. Use ASCII letters, digits and underscores in each component. Cycles are errors.

The file runner exposes Lua functions, tables, loops, `ipairs`, `assert`, `error`, `select`, `type`, `tostring`, `tonumber`, `print`, project-local `require`, `math` (`abs`, `ceil`, `floor`, `min`, `max`, `sqrt`, `sin`, `cos`, `tan`, `atan`, `rad`, `deg`, `fmod`, `pi`, `huge`), `string` (`format`, `rep`, `sub`, `upper`, `lower`, `len`, `find`, `gsub`, `match`) and `table` (`insert`, `remove`, `concat`, `unpack`, `sort`). `pairs`, `math.random`, `io`, `os` and `debug` are unavailable so that a game loads the same way every time. The in-memory host function `export_lua` does not provide project imports.

## Limits

| Resource | Limit |
|---|---|
| Lua source including modules | 1 MiB |
| Lua VM memory | 16 MiB |
| Execution budget | About 2 million Lua instructions per load |
| Generated commands | 16000, with a separate 1 MiB field budget |
| Projectiles per pattern tick | 1500 |
| Projectiles per pattern loop | 65536 |
| Projectiles summed over one loop of each scripted pattern | 262144 |

Use trusted project files. The loader checks content before play. Lua defines the timeline and reactions at load time. New collision behaviour or arbitrary per-tick callbacks require host changes.

## Animated sprites and stage art

The runner reads these definitions before the first stage. Add `hero` and `theme` to your existing `game` call to enable portrait side panels and menu music. Match the hero name to a speaker with a portrait.

The short forms measure the picture for you:

```lua
background("title", "title.png")                 -- the title screen
background(1, "sky.png")                         -- stage 1
sprite("shot", "needle.png")                     -- the whole picture
sprite("pickup", "gem.png", { pixels = 16 })
animation("player", "walk.png", { frames = 4 })  -- four equal frames side by side
animation("enemy.moth", "moths.png", { frames = 3, rows = 2, row = 2, ticks = 8 })
```

`animation` with a picture splits it into `frames` equal columns and `rows` equal rows (default 1), using row `row` (default 1). Frames last `ticks` ticks (default 10) and accept `pixels`. Pictures must be PNG files in the game folder. Use the full forms when your frames have different sizes or positions:

```lua
game { title = "The Thirteenth Bell", hero = "Suzu", theme = "music/river.ogg" }
background { stage = 0, file = "title.png" }
background { stage = 1, file = "scenery.png", column = 1, columns = 3 }

sprite("shot", { file = "objects.png", x = 170, y = 865, w = 100, h = 342, pixels = 32 })
animation("player", 10, {
    { file = "motion.png", x = 29,  y = 0, w = 274, h = 292, pixels = 48 },
    { file = "motion.png", x = 339, y = 0, w = 274, h = 292, pixels = 48 }
})
```

Stage zero enables the title menu, stage selector and controls screen. Positive stage numbers select scrolling playfield art. For equal-width strips, count columns from 1 on the left. Omit both column fields for a whole image.

Frame rectangles use source pixels measured from the top left. The `pixels` field sets the pixel-art resolution. Animations loop in order and take a tick count per frame (10 ticks at 120 Hz gives 12 frames per second). The game clock stops during pause. Changing the art leaves collision sizes unchanged.

Use `player`, `shot`, `pickup`, `focus`, `star`, `blue_orb`, `pearl`, `enemy.<wave name>` or `boss.<boss name>` as the first argument. See [the complete sprite definitions](../../games/thirteenth-bell/sprites.lua) for examples.
