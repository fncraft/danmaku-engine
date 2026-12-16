# Lua API reference

[First game](README.md) · [Assets](#assets) · [Effects](#effects) · [Levels](#level) · [Difficulty](#difficulty) · [UI](#ui) · [Player](#player) · [Weapons](#weapon) · [Abilities](#ability) · [Rewards](#on) · [Patterns](#pattern) · [Enemies](#enemy) · [Stages](#stage) · [Bosses](#boss) · [Dialogue](#dialogue-and-say) · [Music](#music) · [Modules](#require) · [Limits](#limits)

These defaults apply to the `danmaku` runner. A different host can supply other settings, sprites, enemy templates and built-in patterns.

## Where calls belong

| Context | Calls |
|---|---|
| Before the first stage | `assets`, `barrage`, `game`, `difficulty`, `effects`, `ui`, `player`, `weapon`, `ability`, `on`, `enemy`, `pattern` |
| Outside stage and pattern bodies | Define a named conversation with `dialogue(name, body)`. Use `level { title = "...", steps = { ... } }` or declare each stage with `stage(title, body, subtitle)`. |
| Before the first stage, for art | `sprite`, `animation`, `background` |
| Inside a pattern | `ring`, `fan`, `rain`, `line`, `circle`, `square`, `spiral`, `move`, `wait`, `wait_ticks` |
| Inside a stage or a conversation it calls | `wave`, `row`, `wait_clear`, `boss`, `say`, `dialogue(name)`, `music`, `wait`, `wait_ticks`. Use `stage_clear()` to end the stage. |
| Anywhere | `seconds`, `print` |

A body is a Lua function called at load time. Use finite loops and functions to generate commands. Options are copied when you call a function, so you can reuse one table. Numeric options are rounded to whole numbers, so `x = 100 * math.cos(a)` works. `wait(seconds)` keeps fractions to the nearest tick.

Errors start with the file and line to fix, such as `main.lua:12: ring() has no option "speeed". Did you mean "speed"?`. `print(...)` writes values to the terminal, prefixed by its file and line.

The playfield measures **720 × 960**. The origin is at the upper left. Positive x moves right and positive y moves down. Speeds are in units per second, angles in degrees clockwise and durations in ticks unless specified. **120 ticks = 1 second.**

## game

`game { title = "Beacon", subtitle = "Watch the gaps" }` sets the window and menu title. Use once at most. If supplied, `title` must be a nonblank string. The subtitle defaults to an empty string. Omitting the call keeps the Starfall title. A stage has its own title card.

## barrage

Use `barrage` before the stages to combine presets into one looping custom pattern. Set `every = 0` and `repeats = 1` to fire a volley at the same time as the next one.

```lua
barrage("mirror", {
    { style = "petals", x = -120, repeats = 1, every = 0 },
    { style = "petals", x = 120, repeats = 1, curve = -14 },
    { style = "burst", repeats = 3, every = 0.6 }
})
```

Use `pattern = "mirror"` in any wave, enemy or boss phase.

## effects

Call `effects` once before the first stage. Every option is independent. With no call, shots leave short trails, bombs send out a nova, and combat events produce sparks and rings. Use the same settings for manual and automatic bombs.

```lua
effects {
    attack = "ribbon",
    bomb = "lotus",
    duration = seconds(1),
    attack_colour = "#68FFE0",
    bomb_colour = "#FF8ABC"
}
```

<img src="lotus.png" width="324" alt="Mint ribbon trails passing through the pink petals and expanding rings of a lotus bomb">

| Field | Default | What you see |
|---|---|---|
| `attack` | `"comet"` | A short glow behind each player shot. Choose `"ribbon"` to add a winding trail of diamonds or `"none"` for just the shot. |
| `bomb` | `"nova"` | `"nova"` sends rays outward, `"lotus"` rotates two layers of petals, and `"pillars"` lights up columns across the playfield. All three send out expanding rings. `"none"` hides the bomb animation. |
| `duration` | 96 ticks | Bomb animation length, 1–600 ticks. At 120 ticks per second the default lasts 0.8 seconds. |
| `attack_colour` | Cyan | Trail and impact spark color, quoted as `"#RRGGBB"`. |
| `bomb_colour` | Cyan | Main color for bomb waves, rays, petals and pillars. |
| `impacts` | true | Sparks where player shots connect with enemies and vulnerable bosses. |
| `defeats` | true | Gold bursts when stage enemies are defeated. |
| `phases` | true | A contracting halo before each boss attack and a burst at phase end and boss defeat. |

### Bomb gameplay

Set gameplay values in your existing [player](#player) table. For example, `player { bombs = 3, bomb_damage = 35, bomb_ticks = 150, bomb_clear = true }` deals 35 damage once to every active enemy and the vulnerable boss, grants 1.25 seconds of protection and turns enemy projectiles into items. Survival phases ignore damage. A bomb still spends stock and triggers [bomb rewards](#on) even when its animation is hidden.

The default damage is zero. A bomb's animation length and protection time can differ. The columns in `"pillars"` and the petals in `"lotus"` are visual only. They do not determine what gets hit.

### Custom effect artwork

With [`assets("art")`](#assets), drop a transparent square PNG or a horizontal strip of equal square frames into the art folder. The runner plays each strip once from left to right, stretching playback over the event's duration. A still image expands and fades. Custom images keep their original colors.

| File | Replaces | Duration |
|---|---|---|
| `art/bomb.png` | Bomb preset | `effects.duration` |
| `art/impact.png` | Impact sparks | 15 ticks |
| `art/defeat.png` | Enemy defeat burst | 42 ticks |
| `art/phase.png` | Phase-end and boss defeat bursts | 72 ticks |

For example, a **384 × 64** `bomb.png` supplies six frames. At `duration = seconds(1)`, each frame lasts 20 ticks. Remove the file and reload to return to the preset. The corresponding effect must be enabled.

To remove the extra combat visuals, use this single call.

```lua
effects { attack = "none", bomb = "none", impacts = false, defeats = false, phases = false }
```

## ui

Use `ui { sides = false }` for a playfield-only layout with the usual HUD. You can keep `game.hero` for dialogue. Call `ui` at most once before the first stage. Omit any field to keep its default.

```lua
ui {
    sides = false,
    numbers = true,       -- one heart or star followed by the count
    graze = false,
    accent = "#80eaff",
    stage_title = false
}
```

| Option | Default | Effect |
|---|---|---|
| `sides` | Wide canvas with panels when a hero is named | `true` forces panels. `false` fits the 540 × 720 gameplay canvas to the window. Wide windows can still have empty margins. Menus stay wide. |
| `hud` | true | Show the player counters and boss display. Dialogue, hints, panels and stage titles work independently. |
| `score`, `lives`, `bombs`, `graze` | true each | Toggle individual counters. |
| `items`, `bonus` | false each | Show the collected item count and boss bonus eligibility. |
| `numbers` | false | Show numeric life and bomb counts instead of repeated icons. |
| `boss`, `timer` | true each | Hide the whole boss display or just its countdown. The health bar expands into the timer space. |
| `stage_title` | true | Show the opening title and subtitle over the playfield. |
| `hints`, `portraits` | true each | Show gameplay key hints and character portraits independently. In HUD-only mode, [both speakers appear behind the dialogue box](#hud-only-dialogue). |
| `portrait_layout` | `"behind"` | In HUD-only mode, `"behind"` tucks the portraits behind the dialogue box. `"above"` stands them on top of it, fully visible. |
| `portrait_size` | 192 | Portrait size in pixels, 64–256. Sets both the stored resolution and the size in HUD-only dialogue. Unset, HUD-only portraits fit the space automatically. |
| `abilities` | true | Show each [ability](#ability)'s key, name and charges in the lower right of the playfield. |
| `ink` | White and muted lavender | Override score, graze, countdown and subtitle text. |
| `accent` | Gold | Override bombs, boss health and name, and the opening stage title. |
| `highlight` | Rose | Override lives and attack names. |

Use quoted `"#RRGGBB"` colors. These settings affect presentation only. For a clear playfield during action, try `ui { sides = false, hud = false, stage_title = false, hints = false }`.

## assets

Call `assets("art")` at the top of **main.lua**, before `game` and the stages. Put the files you want in **art/**. Each file is optional. Missing artwork keeps the usual built-in visuals. A missing stage track leaves the current music unchanged. Explicit definitions take priority.

| Inside art/ | What it controls |
|---|---|
| `player.png` | Default character |
| `player_left.png`, `player_right.png` | Moving sideways |
| `player_focused.png` | Holding Shift, including while moving |
| `shot.png`, `focus.png`, `option.png` | Player projectile, hitbox marker and satellite |
| `bomb.png`, `impact.png`, `defeat.png`, `phase.png` | [Custom combat animations](#custom-effect-artwork) |
| `pickup.png`, `star.png`, `blue_orb.png`, `pearl.png` | Score item and three enemy projectile styles |
| `enemies/big_moth.png` | Enemy named `"Big Moth"` |
| `bosses/iris.png`, `portraits/iris.png` | Battle sprite and dialogue portrait for Iris |
| `title.png`, `stage1.png`, `stage2.png`, … | Wide cover with stage selection and scrolling playfield backgrounds |
| `title.ogg`, `stage1.ogg`, `stage2.ogg`, … | Menu and stage music. WAV is also supported. Ogg takes precedence. |

Use lowercase names and replace spaces with underscores for enemies, bosses and portraits. Use square PNGs for still sprites. A row of 2–32 square frames animates automatically, so **192 × 48** means four frames. Portraits and backgrounds remain still images. Sprites and portraits share a budget of 128 frames including up to ten portraits.

To choose individual files directly, use paths relative to **main.lua**. These work without `assets()`. Set `frames = 1` for a wide still sprite or specify the frame count and speed for a custom strip.

```lua
player {
    sprite = "pilot.png",
    left = "bank-left.png", right = "bank-right.png",
    focused_sprite = { file = "glow.png", frames = 4, ticks = 8 },
    shot_sprite = "bolt.png", option_sprite = "orb.png",
    loadout = "satellites", size = 68, tilt = 12
}
enemy("moth", { sprite = "moth.png", pattern = "drone.aim" })
level { title = "Dusk", steps = {
    { row = "moth" }, { clear = true },
    { boss = "Iris", sprite = "iris-flying.png", attack = "petals" }
} }
```

Set a player picture option to `false` to skip automatic loading for that slot. For an atlas with multiple rows or unequal frames see [animated sprites](#animated-sprites-and-stage-art).

## level

`level` builds a stage from a list of steps. Copy this into an empty **main.lua** for a playable encounter with built-in art.

```lua
game { title = "Cloud Ferry" }
level {
    title = "Last Crossing",
    steps = {
        { row = "drone", formation = "v", count = 5 },
        { clear = true },
        { say = "Tickets, please!", speaker = "Penny" },
        { boss = "Penny", phases = {
            { attack = "spiral", health = 200 },
            { name = "Loose Change", attack = "boxes", survival = true, seconds = 12 }
        } }
    }
}
```

Add another `level` for the next stage. Each level takes `title`, `steps` and optional `subtitle`, `music` and `background`. Use one action per step. Add `after = 1.5` to pause for 1.5 seconds after any action.

| Step | What happens |
|---|---|
| `{ wave = "warden", x = "left" }` | Send one enemy. Built-in drones use burst and wardens use spiral. Custom enemies keep their template patterns. |
| `{ row = "drone", formation = "arc", every = 0.3 }` | Send a group. Choose `"row"`, `"v"`, `"arc"` or `"cross"`. Set `count` and the gap in seconds. V and arc use `to_y` as the top of the formation. Cross sends enemies to the opposite side. |
| `{ clear = true }` | Wait for all enemies to leave or be defeated. A final row or wave gets this wait automatically. |
| `{ wait = 2 }` | Let play continue for two seconds before the next step. |
| `{ say = "A bell rings." }` | Show narration. Add `speaker`, `portrait`, `side` or `speed` for character dialogue. |
| `{ dialogue = "intro" }` | Play a previously defined conversation. |
| `{ music = "boss.ogg" }` | Change tracks. Use `false` to fade out. |
| `{ boss = "Penny", attack = "spiral" }` | Fight a boss. Use a `phases` list for several attacks. Insert another boss later for a mid-stage encounter. |

### Attack presets

Use `attack` on a level's wave, row, single-phase boss or individual boss phase. For a custom pattern, use `pattern = "my-pattern"` instead. All the usual [wave](#wave) and [boss](#boss) settings work.

| Preset | Formation | Behavior |
|---|---|---|
| `burst` | fan | A five-shot spread aimed at the player |
| `stream` | fan | A rapid stream that tracks the player |
| `spiral` | ring | Five rotating arms |
| `petals` | ring | Curving rings that rotate between volleys |
| `drizzle` | rain | Falling pearls with varying speed and gravity |
| `lanterns` | circle | A hollow circle that drifts toward the player |
| `boxes` | square | Expanding squares at changing angles |
| `curtain` | line | A horizontal line of falling pearls |

Change only the values you need. For example, `attack = { style = "petals", turn = -8, count = 16, sprite = "blue_orb" }` reverses the rotation, adds four shots and changes the sprite. Each preset accepts its formation's [volley options](#pattern). Difficulty scaling applies after these edits.

## difficulty

Use `difficulty("easy", { ... })` once per level before the first stage. Choose `"easy"`, `"normal"`, `"hard"` or `"lunatic"`. Each level starts from the common `player` settings and original patterns. Overrides apply only to that level, regardless of declaration order.

```lua
player { lives = 3, bombs = 2 }

difficulty("easy", {
    default = true,
    lives = 6, bombs = 4, hitbox = 3,
    auto_fire = true, auto_bomb = true,
    protection = 360, bomb_ticks = 180,
    bullet_speed = 80, density = 75,
    enemy_health = 80, boss_health = 85
})
difficulty("hard", { density = 125, boss_health = 120 })
```

With these settings, Easy turns an eight-shot ring at speed 150 into six shots at speed 120. Normal keeps the original eight shots. Hard fires ten.

| Field | Effect |
|---|---|
| `default` | Select this level on launch. Only one level may set this to `true`. Otherwise the game starts on Normal. |
| `lives`, `bombs`, `hitbox`, `shot_interval`, `protection`, `bomb_ticks` | Override the corresponding [player](#player) values. |
| `auto_fire` | Fire at the usual cadence without holding Z. Dialogue still waits for input. |
| `auto_bomb` | Spend one available bomb to prevent a hit. Uses normal bomb effects and rewards. Without bombs, a hit costs a life as usual. |
| `bullet_speed`, `density` | Percent of starting speed and projectile count per Lua volley. Built-in attacks use their own difficulty settings. |
| `enemy_health`, `boss_health` | Percent of each enemy's health and each boss phase's health. |

Percentages range from 10 to 200 and default to 100. Results round to the nearest integer, keeping positive values at least one. All levels must fit the usual speed and projectile limits.

On a cover menu or stage selector, use Left and Right to switch levels. Without cover art, the title menu lists all four levels. For direct testing, run `danmaku run my-game --difficulty easy`. The command-line choice takes priority over the script default.

## player

`player { lives = 4, bombs = 2 }` overrides selected settings once for the campaign. All fields are optional.

| Field | Default | Meaning and range |
|---|---|---|
| `loadout` | Standard volley | `"spread"` gives a five-way fan, `"needle"` gives three fast parallel shots, and `"satellites"` gives twin shots plus two companion emitters. Additional weapons stack with the named loadout. |
| `sprite`, `left`, `right`, `focused_sprite` | Automatic or built-in | [Character pictures](#assets) for idle, movement and focus |
| `shot_sprite`, `focus_sprite`, `option_sprite` | Automatic or built-in | Projectile, hitbox marker and satellite pictures |
| `size` | 64 with artwork, 28 without | Width and height in playfield units, 8–160. Independent of collision radius. |
| `tilt` | 0 | Degrees to lean during horizontal movement, 0–60 |
| `show_hitbox` | false | Show the hitbox marker even while unfocused |
| `spawn_x`, `spawn_y` | 360, 840 | Starting and respawn position. Horizontal range 12–708, vertical range 12–948. |
| `lives` | 5 on Easy, 3 otherwise | Starting lives, 1–12. A difficulty override takes precedence. |
| `bombs` | 3 | Bombs at start and after a miss, 0–12 |
| `speed` | 340 | Movement speed, 0–3000 |
| `focus_speed` | 150 | Movement speed while holding Shift, 0–3000 |
| `hitbox` | 4 | Collision radius, 1–12 |
| `graze_radius` | 24 | Extra distance beyond the hitbox for a graze, 0–255 |
| `shot_interval` | 5 | Ticks between volleys while shooting, 1–65535 |
| `protection` | 240 | Respawn protection in ticks, 0–65535 |
| `bomb_ticks` | 120 | Protection granted by a bomb, 0–65535 |
| `auto_fire`, `auto_bomb` | false each | Enable the [difficulty assists](#difficulty) for all levels |
| `bomb_damage` | 0 | Damage per bomb to each active enemy and vulnerable boss, 0–65535. See [bomb gameplay](#bomb-gameplay). |
| `bomb_clear` | true | Convert enemy bullets into score items on bomb use |
| `graze_points` | 50 | Base points per graze, nonnegative |

## weapon

`weapon { x = -12, angle = -10, focus_angle = -2 }` adds one projectile to every player volley. Supply up to 32 emitters. Without any calls, the runner fires three shots that narrow while focused. Defining just one emitter replaces that entire default volley.

| Field | Default | Meaning |
|---|---|---|
| `x`, `y` | 0, −16 | Offset from the player, −256 to 256 on each axis |
| `angle` | 0 | Relative to **straight up**. Positive angles point toward the right. |
| `focus_x`, `focus_angle` | `x`, `angle` | Replacement values while focused |
| `speed` | 1500 | Shot speed, 1–3000 |
| `radius` | 6 | Collision radius, 1–32 |
| `items` | 0 | Activate this emitter once the player has collected this many score items. Keep a starting emitter available at zero. |
| `option` | false | Draw a satellite at the active emitter position. It follows `focus_x` and any item unlock requirement. |
| `focused` | Both | Use `true` for focus only or `false` for unfocused fire only. |

`weapon { shots = 5, spread = 40, focus_spread = 6 }` adds a fan of emitters in one call. `spread` is the full width in degrees (default 0), `focus_spread` the width while focused (default: unchanged) and `gap` the sideways distance between neighbouring shots (default 8). Other fields apply to every shot, with `angle` and `x` moving the whole fan.

Each hit deals one damage. Use `player.shot_interval` in the player options to set the cadence for all emitters.

## ability

`ability { ... }` adds a special move on its own key with a limited number of charges. Define up to four, one per key.

```lua
ability {
    name = "Crown Shift",
    key = "x",               -- replaces the bomb
    duration = 1.25,         -- seconds
    invincible = true,
    fire_rate = 2,           -- shoot twice as fast
    charges = 3,
    recharge_grazes = 60,    -- one charge back every 60 grazes
    effect = "halo"
}
```

| Field | Default | Meaning |
|---|---|---|
| `name` | Required | Shown in the HUD, up to 32 characters |
| `key` | `"c"` | `"x"`, `"c"`, `"v"` or `"b"`. **X is the bomb key**, so an ability on X replaces the bomb: the player gets no bombs and the bomb counter is hidden. |
| `duration` | 1 | Seconds the ability lasts, above 0 and up to 60 |
| `invincible` | false | Protect the player for the whole duration. Enemy bullets stay on screen. |
| `fire_rate` | 1 | Multiply shooting speed while active, 0.25–10. The shot interval cannot drop below one tick. |
| `clear` | false | Turn enemy bullets into score items on use, like a bomb |
| `charges` | 1 | Charges at the start and the most the player can hold, 1–9 |
| `recharge_grazes` | None | Grazes that restore one charge. Grazes made at full charge do not count. |
| `effect` | `"halo"` | `"halo"` draws a ring of light around the player while active. `"none"` draws nothing. The halo uses the `attack_colour` from [effects](#effects). |

Pressing the key uses one charge. An ability that is already active cannot be used again until it ends. Charges persist across misses and stages. Grazes do not count while the player is invincible, so an invincible ability cannot recharge itself while it lasts.

## on

`on("graze", { every = 20, points = 500, bombs = 1 })` grants an extra 500 points and a bomb on grazes 20, 40, 60 and so on. The second argument is a table of effects. The engine evaluates up to 64 rules in declaration order. Counters start at one and continue across stages.

| Event | When it counts |
|---|---|
| `"graze"` | A bullet grazes a vulnerable player for the first time. Base points are already awarded. |
| `"bomb"` | A bomb is successfully spent, after its normal effects. |
| `"item"` | Each collected score item. A batch can cross several reward thresholds. |
| `"kill"` | Each defeated stage enemy. |
| `"capture"` | Each boss phase completed with bonus eligibility, including survival phases. |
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

### Volley formations

| Call | Formation |
|---|---|
| `ring { count = 8 }` | Even spacing around a full circle, starting at the chosen angle |
| `fan { count = 5, spread = 60, aimed = true }` | Arc centred on the chosen direction |
| `line { count = 8, dx = 24, dy = 0 }` | Parallel shots starting at the emitter, stepped by `dx` and `dy` |
| `circle { count = 12, size = 48 }` | Shots start on a circle of radius `size` and travel together |
| `square { count = 5, size = 48 }` | Expanding box with `count` shots **per side** and initial half-width `size` |
| `rain { count = 3 }` | Independent, seeded horizontal positions along the top edge |

| Field | Default | Meaning |
|---|---|---|
| `count` | 8 for rings, 5 for fans, 3 for rain | Positive number of bullets per volley |
| `speed` | 120 | Initial speed, 0–3000 |
| `x`, `y` | 0 | Offset from the emitter, −2048 to 2048. Unavailable for rain. |
| `size` | 48 | Circle radius or square half-width, 1–1024 |
| `jitter` | 0 | Seeded random extra speed per volley, or per raindrop. Speed plus jitter must stay within 3000. |
| `gravity_x`, `gravity_y` | 0 | Horizontal and vertical acceleration in units per second squared |
| `lifetime` | 0 | Expire after this many ticks. Zero keeps shots until they leave the playfield. |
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
| `after` | None | Seconds before each bullet changes. See [delayed changes](#delayed-changes). |

The following definition fires four six-bullet rings at ticks 0, 12, 24 and 36. At tick 48 the fan and rain fire together. The next cycle starts at tick 120. Put this definition before a stage and use `pattern = "crosswind"` in an enemy or phase.

```lua
pattern("crosswind", function()
    ring { count = 6, repeats = 4, turn = 15, wait = 12 }
    fan { count = 5, aimed = true, spread = 60, speed = 180 }
    rain { count = 3, acceleration = 30, sprite = "pearl" }
    wait_ticks(72)
end)
```

### Delayed changes

`after` makes every bullet of a volley change once it has flown that long. Describe the new bullets in a table:

```lua
pattern("crown", function()
    ring { count = 24, speed = 180, after = { time = 1.5, split = 3, aimed = true } }
    wait(1)
end)
```

After 1.5 seconds, each of the 24 bullets becomes three bullets fanned toward the player. Inside the `after` table, `aimed` refers to the new bullets. Outside it, `aimed` still aims the volley itself.

| `after` field | Flat spelling | Default | Meaning |
|---|---|---|---|
| `time` | `after = 1.5` | Required | Seconds of flight before the change, above 0 and up to 500 |
| `split` | `split` | 1 | Bullets each one becomes, 1–32. With 1 it only changes course or speed. |
| `spread` | `then_spread` | 30 when splitting | Total width of the new fan in degrees, 0–360. 360 spaces them evenly around a full circle. |
| `speed` | `then_speed` | Current speed | New speed, 0–3000 |
| `aimed` | `then_aimed` | false | Point the new bullets at the player. Otherwise they continue along the current heading. |
| `turn` | `then_turn` | 0 | Degrees added to the new heading, or to the player direction when aimed |
| `sprite` | `then_sprite` | Unchanged | New look: `"star"`, `"blue_orb"` or `"pearl"` |

The flat spelling puts the same options beside the others: `ring { count = 24, after = 1.5, split = 3, then_aimed = true }`. New bullets keep the size and layer of the original, fly straight and do not change again. Difficulty `bullet_speed` scales `speed` as well. Splits count toward the per-loop projectile limit.

### move

`move { x = 120, y = 180, time = 1.2, ease = "smooth" }` glides a boss to a position from inside its pattern. The pattern continues at once, so the next volley fires on the way. Put a `wait` after `move` to fire on arrival:

```lua
pattern("court", function()
    move { x = "left", y = 180, time = 1.2 }
    wait(1.2)
    ring { count = 24, speed = 150 }
    move { x = "right", time = 1.2 }
    wait(1.2)
    ring { count = 24, speed = 150 }
    wait(0.5)
end)
```

| Field | Default | Meaning |
|---|---|---|
| `x`, `y` | Current position | Target on the playfield, x 0–720 and y 0–960. `x` also accepts `"left"`, `"center"` and `"right"`. Give at least one. |
| `time` | 1 | Seconds the glide takes |
| `ease` | `"smooth"` | `"smooth"` starts and ends slowly, `"out"` starts fast, `"in"` ends fast and `"linear"` keeps one speed. |

Once a pattern moves the boss, the script controls movement for the rest of that phase and `sway` and `wander` stop. Between phases the boss returns home. Enemies ignore `move` and follow their wave paths.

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
| `bonus` | 50000 | Points for completing the phase without a miss or prohibited bomb |
| `survival` | false | The boss ignores damage. Survive the entire timer to complete this phase. |
| `no_bomb` | false | Spending a bomb during combat forfeits the phase bonus, including automatic bombs. |
| `wander` | Off | Glide toward a seeded random position near home every N ticks. Use without `sway` or `period`. |
| `sway` | Still | Horizontal amplitude, 0–4096 |
| `period` | 480 | Ticks per sway cycle, 1–65535 |

A timeout awards no bonus unless the phase is a survival challenge. The engine converts enemy bullets into score items at phase end.

## dialogue and say

`dialogue(name, body)` registers a reusable scene outside a stage. Call `dialogue(name)` inside a stage to insert its commands. Define it before you use it. You can also call `say` directly inside a stage.

`say(speaker, text, options)` takes two strings and an optional table. Consecutive lines pause combat. Each fresh Z press finishes the line or advances. A stage wait between lines resumes combat during that interval.

| Field | Default | Meaning |
|---|---|---|
| `portrait` | Found by name | Relative path to a PNG file. `false` for none. |
| `side` | Automatic | `"left"` or `"right"` above the dialogue box |
| `speed` | 30 | Characters per second, 1–120, rounded to whole ticks per character. Zero reveals instantly. |

A speaker keeps the portrait, side and speed of their earlier lines, so you set them once. Without a portrait, the loader looks for the speaker's name in lowercase with spaces as underscores: `pip.png`, `portraits/pip.png`, then `cast/pip.png`. The `hero` from `game`, or else the first speaker, stands on the left and every other speaker on the right. A blank speaker is narration and gets neither.

### HUD-only dialogue

Use `ui { sides = false }` to place portraits behind a translucent dialogue box, or add `portrait_layout = "above"` to stand them on top of it. `portrait_size` sets their size in pixels. The speaker appears in full color with a nameplate on their side. The listener is dimmed. A conversation uses the previous speaker on the opposite side, or the next reply when the conversation begins. For a solo line, the hero or current boss can fill the opposite side. Narration clears both portraits.

```lua
assets("art")
game { title = "Moon Garden", hero = "Fern" }
ui { sides = false }
level { title = "Mirror Canal", steps = {
    { speaker = "Rill", say = "Tickets, please." },
    { speaker = "Fern", say = "Two for the last ferry." }
} }
```

Save the portraits as `art/portraits/fern.png` and `art/portraits/rill.png`. Use `portraits = false` in the UI table for text only, or `portrait = false` on a line to hide that character. Set `hints = false` to hide the Z prompt.

<img src="hud-dialogue.png" width="324" alt="Rill speaks on the right while Fern listens on the left behind the dialogue box">

Use `\n` for line breaks. Speaker names may use up to 256 UTF-8 bytes and text up to 4096 bytes per line. The font supports English and Turkish. Unsupported glyphs appear as question marks. Use square PNGs with visible pixels. The runner fits up to ten unique portraits at `portrait_size` (192 by default) each.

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

`animation` with a picture splits it into `frames` equal columns and `rows` equal rows (default 1), using row `row` (default 1). Frames last `ticks` ticks (default 10) and accept `pixels` and `filter`. Pictures must be PNG files in the game folder. Use the full forms when your frames have different sizes or positions:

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

Frame rectangles use source pixels measured from the top left. The `pixels` field sets the resolution the art is stored at, 1–256 (default 48). It does not change the size on screen: bosses and enemies are drawn to fit their `radius`. Higher values keep large, detailed art sharp. `filter = "nearest"` keeps pixel art crisp when it is resized; the default `"smooth"` averages pixels, which suits painted art.

```lua
animation("boss.King", "king.png", { frames = 8, pixels = 192, filter = "nearest" })
```

Sprites up to 64 pixels take one cell of the sprite atlas; larger ones take a square block of cells. The atlas holds 2048 × 2048 pixels, room for about forty-five 192-pixel frames alongside ordinary sprites and a row of portraits. The loader explains when art does not fit. Animations loop in order and take a tick count per frame (10 ticks at 120 Hz gives 12 frames per second). The game clock stops during pause. Changing the art leaves collision sizes unchanged.

Use `player`, `player.left`, `player.right`, `player.focused`, `option`, `shot`, `pickup`, `focus`, `star`, `blue_orb`, `pearl`, `enemy.<wave name>` or `boss.<boss name>` as the first argument. See [the complete sprite definitions](../../games/thirteenth-bell/sprites.lua) for examples.
