# Make a danmaku game in Lua

[API reference](reference.md) · [Combat effects](#try-a-different-bomb) · [Shortcuts](#shortcuts-and-full-control) · [Project files and modules](#split-your-game-into-modules) · [Export](#share-your-game) · [Troubleshooting](#troubleshooting)

The `danmaku` command runs Lua games. It includes the player, collisions, scoring, menus, a pixel font and built-in art. You can make a campaign by editing Lua files and adding your own portraits and music.

## Start with a four-stage game

```sh
cargo build
./target/debug/danmaku new garden --simple
./target/debug/danmaku run garden
```

[Moon Garden](../../examples/moon-garden/main.lua) has one editable **main.lua** plus an **art/** folder. Choose **Start Story** or **Stage Select**. Left and Right change the difficulty. Easy includes automatic shooting and bombs. Press Z to advance dialogue.

1. Change `loadout = "satellites"` to `"spread"` or `"needle"` in the [player settings](reference.md#player).
2. Replace **art/player.png** with a single square PNG or a horizontal strip of square frames. Add **art/player_left.png** to change the pose while moving left. The [asset guide](reference.md#assets) lists all the automatic filenames.
3. Edit a [level](reference.md#level). Change a formation, swap an attack, or copy a boss phase into another encounter.
4. Save and press **Shift+R** for a fresh run from the current stage. **R** restarts the full campaign. To skip directly to the finale, run `./target/debug/danmaku run garden --stage 4 --difficulty easy`.

## Try a different bomb

In Moon Garden, replace the existing `effects` block near the top of **main.lua**. In the Night Shift starter, add it to **setup.lua**.

```lua
effects {
    attack = "comet", attack_colour = "#97F6FF",
    bomb = "pillars", bomb_colour = "#FFCF68",
    duration = seconds(1.2)
}
```

Save, press **Shift+R**, then hold **Z** to shoot and press **X** during combat. Try `"lotus"` for petals or `"nova"` for rays. Change `bomb_damage` in the existing `player` table to adjust damage. See the [effects reference](reference.md#effects) for the visual presets, a screenshot, and instructions for loading your own artwork.

## Run your first game

From the repository root, build the runner once. It includes Lua 5.4. If you already have the executable, skip the build and use its path in place of `./target/debug/danmaku`.

```sh
cargo build
./target/debug/danmaku new mygame
./target/debug/danmaku run mygame
```

Choose a new folder name. The runner creates a playable project with these files. You can also run `./target/debug/danmaku` with no arguments and pick **Make a new game folder**, **Night Shift** and then **Run it now** from the menu.

| File | First thing to try |
|---|---|
| [main.lua](../../scripts/first.lua) | Change Pip's first line. |
| [setup.lua](../../scripts/setup.lua) | Change the pinwheel's `count` from 6 to 10. |
| [pip.png](../../scripts/pip.png) and [lux.png](../../scripts/lux.png) | Replace one portrait with a square transparent PNG of the same name. |

Save and press **R** in the game. A successful reload restarts at the first stage. If loading fails, your current run stays active. Read the error in the terminal, correct the file and press **R** again.

| Key | Action |
|---|---|
| Arrows | Move |
| Shift | Focus for slower movement and a visible hitbox |
| Z | Shoot during combat. During dialogue, reveal the line or advance with a fresh press. |
| X | Spend a bomb |
| Esc | Pause or resume |
| R | Reload a scripted game |

## Build a stage from scratch

Keep the starter intact. Create a separate folder called `beacon` and save the following as **beacon/main.lua**. This example needs no art or audio files.

```lua
game { title = "Beacon", subtitle = "Watch the gaps" }
player { lives = 4, bombs = 2, shot_interval = 6 }

-- A three-shot volley that narrows when you hold Shift.
for i = -1, 1 do
    weapon { x = i * 10, angle = i * 10, focus_angle = i * 2 }
end

on("graze", { every = 20, bombs = 1, points = 500 })

-- A ring of six that turns a little each time.
pattern("sweep", function()
    spiral { count = 6, speed = 140, sprite = "blue_orb" }
end)

enemy("lamp", { health = 12, pattern = "sweep" })

stage("First Light", function()
    say("Tower", "Find the gap between the blue lights.")

    row("lamp", { count = 3, every = 0.5 })
    wait_clear()

    boss { name = "Keeper", pattern = "sweep", seconds = 20, sway = 100 }
    say("Tower", "The channel is clear.")
end)
```

Check the script without opening a window, then play it.

```sh
./target/debug/danmaku --check-script beacon/main.lua
./target/debug/danmaku run beacon
```

**What happens when you press Z?** Once the conversation ends, three lamps fly in from the top, spread evenly across the screen and half a second apart. Each fires its own copy of the same looping attack. After the last lamp leaves or is defeated, the Keeper starts a single phase. Deplete its 400 health or survive 20 seconds to finish the fight.

You did not have to give positions, health for the boss or any angles. Each of those has a sensible default, and every one can still be set by hand. See [Shortcuts and full control](#shortcuts-and-full-control).

Change one number at a time and reload to see the effect.

| Change | Result |
|---|---|
| Add `turn = -12` to the spiral | Reverse the spiral. It turns 12 degrees per ring by default. |
| Add `every = 0.2` to the spiral | Fire five rings per second instead of ten. Both the lamps and the boss use this attack. |
| `count = 3` to `count = 5` in the row | Send five lamps, still evenly spaced. |
| Add `period = 240` to the boss | Halve the time the boss takes to complete a side-to-side cycle. |
| `every = 20` to `every = 10` | Award a bomb and bonus points twice as often. |

### Why a loop needs a wait

Lua runs when you load or reload a game. The engine records shots and stage events in order, then plays them at 120 ticks per second. Lua loops build that schedule immediately. Use finite loops. A pattern automatically starts again after the last wait.

In a **pattern**, two shots without a wait fire together. If a pattern ends without a wait, it rests for one second before it repeats. In a **stage**, two wave calls without a wait spawn enemies together. Combat continues during a stage wait. Use `wait_clear()` when you need every enemy gone, or `say()` when you want to freeze combat for a conversation.

## Shortcuts and full control

Most things work out their own settings. Whenever you want something different, write the option yourself: an explicit value always wins. [Easy Mode](../../games/easy-mode/main.lua) is a complete game written only with these short forms.

| Write this | It works out | Take control with |
|---|---|---|
| `sprite("player", "me.png")` | The rectangle covers the whole picture. | `{ file = "sheet.png", x = 0, y = 0, w = 32, h = 32 }` |
| `animation("player", "walk.png", { frames = 4 })` | The picture is cut into four equal frames, shown for 10 ticks each. | `ticks`, `rows` and `row` for a multi-row sheet, or a list of frame rectangles |
| `stage("Dusk", { background = "sky.png", music = "dusk.ogg" }, function() ... end)` | The art and music belong to this stage. | `background { stage = 1, file = ..., column = 1, columns = 3 }` and `music()` |
| `say("Pip", "Hello!")` | The portrait is pip.png, portraits/pip.png or cast/pip.png. The hero, or else the first speaker, stands on the left and others on the right. A speaker keeps the options from their earlier lines. | `{ portrait = "faces/p.png", side = "right", speed = 40 }`. Use `portrait = false` for none. |
| `game { hero = "Suzu" }` and `boss { name = "Mio", ... }` | The side panels show their portraits, found by name like dialogue portraits, even if they never speak. | `portrait = "faces/m.png"` or `portrait = false` on the boss, or set the portrait in dialogue |
| `weapon { shots = 5, spread = 40, focus_spread = 6 }` | Five shots fanned over 40 degrees, 8 units apart, closing to 6 degrees while focused. | `gap`, `angle`, `x`, or one `weapon { ... }` per shot |
| `wave("moth")` | The enemy enters from the top centre and stops at y = 160. | `x`, `y`, `to_x`, `to_y`. `x` also accepts `"left"`, `"center"` and `"right"`. |
| `row("moth", { count = 4 })` | Four enemies spread evenly across the screen, 0.4 seconds apart. | `every`, and any `wave` option |
| `enemy("moth", { pattern = "spin" })` | 10 health and a radius of 14. | `health`, `radius` |
| `ring {}`, `fan {}`, `rain {}` | 8, 5 and 3 bullets. | `count` |
| `spiral { count = 6 }` | 30 rings, each turned 12 degrees, 0.1 seconds apart. | `repeats`, `turn`, `every` |
| `boss { name = "Keeper", pattern = "spin" }` | One phase with 400 health and 30 seconds. | `phases = { ... }` with `health` and `seconds` |
| `x = 100 * math.cos(a)` | Numbers are rounded to whole units. | Round them yourself |

Use `every = 0.5` on any shot for the pause after it, in seconds, and `seconds(1.5)` anywhere an option counts ticks. Use `print(...)` to show values in the terminal while you work. Each printed line names the file and line it came from.

## Split your game into modules

The Night Shift starter’s main.lua starts with `require("setup")`. This runs setup.lua before the stages. For larger projects, put reusable definitions in separate files. For example, create **mygame/cast/pip.lua**.

```lua
return function(text)
    say("Pip", text, { speed = 24 })
end
```

Then save this as **mygame/scene.lua** to try the module without changing your campaign.

```lua
local pip = require("cast.pip")

stage("Radio Check", function()
    pip("Can you hear me?")
    say("Lux", "Loud and clear.")
    pip("Then let's go.")
end)
```

Run `./target/debug/danmaku --script mygame/scene.lua`. The dot in `cast.pip` corresponds to a directory separator. Portraits, music and modules resolve from the entry script's folder, even when a nested module refers to them.

## Share your game

Share the project folder with other authors. The runner accepts a directory containing `main.lua` or the path to an entry script.

```sh
./target/debug/danmaku check mygame
./target/debug/danmaku run mygame
./target/debug/danmaku build mygame
./target/debug/danmaku build mygame --wasm
```

Building requires the engine checkout and Cargo. Install the browser target with `rustup target add wasm32-unknown-unknown` for WASM. The builder validates Lua, embeds the campaign and referenced art and audio, then writes an optimized executable to `target/games/mygame` (with `.exe` on Windows) or a browser module to `target/games/mygame.wasm`. The output name comes from the game folder. Rebuilding replaces that output. The WASM module needs a browser loader and runs the exported commands without Lua.

Run `./target/games/mygame --check-embedded` to validate the packaged campaign without opening a window. Use `--play` to skip the title screen. For an explicit JSON snapshot, run `./target/debug/danmaku run mygame --export mygame/game.json` with a fresh filename. Keep assets beside the snapshot at their original relative paths.

## Troubleshooting

| Symptom | What to check |
|---|---|
| A module cannot be found | `require("stages.one")` expects `stages/one.lua` under the entry folder. Check spelling and case. |
| Circular module dependency | If two modules load each other, move shared definitions into a third module. |
| Reading an error | Errors start with the file and line to fix, such as `main.lua:12:`. A misspelt option or name comes with a suggestion. |
| A portrait appears that you did not set | A picture named after the speaker was found. Pass `portrait = false` on their first line. |
| A stage stalls at `wait_clear()` | Check that each enemy enters the playfield and can leave it. A stationary enemy must be defeated. |
| A portrait fails to load | Check the path, PNG extension and visible pixels. The atlas rejects fully transparent images. |
| The browser shows an old version | Rebuild with `build mygame --wasm` and refresh the browser loader. Pressing R on an embedded game restarts its embedded data. |

See the [complete API reference](reference.md) for all functions, defaults, limits and timing rules.
