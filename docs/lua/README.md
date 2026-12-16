# Make a danmaku game in Lua

[API reference](reference.md) · [Project files and modules](#split-your-game-into-modules) · [Export](#share-your-game) · [Troubleshooting](#troubleshooting)

Starfall is the engine's playable Lua runner. It includes the player, collisions, scoring, menus, a pixel font and built-in art. You can make a campaign by editing Lua files and adding your own portraits and music.

## Run your first game

From the repository root, build the runner once. It includes Lua 5.4. If you already have the executable, skip the build and use its path in place of `./target/debug/starfall`.

```sh
cargo build -p starfall
./target/debug/starfall --new mygame
./target/debug/starfall --game mygame
```

Choose a new folder name. The runner creates a playable project with these files.

| File | First thing to try |
|---|---|
| [main.lua](../../examples/starfall/scripts/first.lua) | Change Pip's first line. |
| [setup.lua](../../examples/starfall/scripts/setup.lua) | Change the pinwheel's `count` from 6 to 10. |
| [pip.png](../../examples/starfall/scripts/pip.png) and [lux.png](../../examples/starfall/scripts/lux.png) | Replace one portrait with a square transparent PNG of the same name. |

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

pattern("sweep", function()
    for i = 0, 29 do
        ring { count = 6, speed = 140, angle = i * 12, sprite = "blue_orb" }
        wait(0.1)
    end
end)

enemy("lamp", { health = 12, radius = 14, pattern = "sweep" })

stage("First Light", function()
    say("Tower", "Find the gap between the blue lights.")

    for i = 1, 3 do
        wave("lamp", { x = 180 * i, y = -20, to_y = 150, hold = 180 })
        wait(0.5)
    end
    wait_clear()

    boss {
        name = "Keeper",
        phases = {
            { name = "Signal", pattern = "sweep", health = 400,
              seconds = 20, sway = 100, period = 480 }
        }
    }
    say("Tower", "The channel is clear.")
end)
```

Check the script without opening a window, then play it.

```sh
./target/debug/starfall --check-script beacon/main.lua
./target/debug/starfall --game beacon
```

**What happens when you press Z?** Once the conversation ends, three lamps enter half a second apart. Each fires its own copy of the same looping attack. After the last lamp leaves or is defeated, the Keeper starts a single phase. Deplete its health or survive 20 seconds to finish the fight.

Change one number at a time and reload to see the effect.

| Change | Result |
|---|---|
| `i * 12` to `i * -12` in the ring | Reverse the spiral. |
| `wait(0.1)` to `wait(0.2)` | Fire five rings per second instead of ten. Both the lamps and the boss use this attack. |
| `period = 480` to `period = 240` | Halve the time the boss takes to complete a side-to-side cycle. |
| `every = 20` to `every = 10` | Award a bomb and bonus points twice as often. |

### Why a loop needs a wait

Lua runs when you load or reload a game. The engine records shots and stage events in order, then plays them at 120 ticks per second. Lua loops build that schedule immediately. Use finite loops. A pattern automatically starts again after the last wait.

In a **pattern**, two shots without a wait fire together. In a **stage**, two wave calls without a wait spawn enemies together. Combat continues during a stage wait. Use `wait_clear()` when you need every enemy gone, or `say()` when you want to freeze combat for a conversation.

## Split your game into modules

The generated main.lua starts with `require("setup")`. This runs setup.lua before the stages. For larger projects, put reusable definitions in separate files. For example, create **mygame/cast/pip.lua**.

```lua
local portrait = { portrait = "pip.png", side = "left", speed = 24 }

return function(text)
    say("Pip", text, portrait)
end
```

Then save this as **mygame/scene.lua** to try the module without changing your campaign.

```lua
local pip = require("cast.pip")

stage("Radio Check", function()
    pip("Can you hear me?")
    say("Lux", "Loud and clear.", { portrait = "lux.png", side = "right" })
    pip("Then let's go.")
end)
```

Run `./target/debug/starfall --script mygame/scene.lua`. The dot in `cast.pip` corresponds to a directory separator. Portraits, music and modules resolve from the entry script's folder, even when a nested module refers to them.

## Share your game

**For other authors**, share the project folder. Anyone with the native runner can start it with `--game` and edit the Lua files.

**For a standalone build**, export the project to a new JSON file beside main.lua. This captures the commands generated by every module. Keep the referenced PNG and audio files beside the export at their original relative paths.

```sh
./target/debug/starfall --game mygame --export mygame/game.json
./target/debug/starfall --script mygame/game.json
```

Set `DANMAKU_GAME` to the absolute path of the export when building. These commands use a POSIX shell.

```sh
DANMAKU_GAME="$PWD/mygame/game.json" cargo build --release -p starfall
DANMAKU_GAME="$PWD/mygame/game.json" cargo build --release -p starfall --target wasm32-unknown-unknown
```

The native executable in `target/release` embeds the campaign and referenced assets. It starts at the title screen. Pass `--play` to go straight into the stage. The WASM artifact in `target/wasm32-unknown-unknown/release` needs a browser loader. The browser runs the exported data without loading Lua.

After changing a script, export again under a fresh filename and update the build command. Keep the same export, engine version, difficulty, seed and input sequence when comparing replays.

## Troubleshooting

| Symptom | What to check |
|---|---|
| A module cannot be found | `require("stages.one")` expects `stages/one.lua` under the entry folder. Check spelling and case. |
| Circular module dependency | If two modules load each other, move shared definitions into a third module. |
| A command number appears in an error | This counts generated commands. One Lua loop may produce many commands. Check option names and types inside the loop. |
| Expected a whole number | Use integer option values. Use `wait(0.25)` for a fractional second or `wait_ticks(30)` for exact timing. |
| Last volley needs a positive wait | Add a wait after the final shot. A wait shorter than half a tick rounds to zero. |
| A stage stalls at `wait_clear()` | Check that each enemy enters the playfield and can leave it. A stationary enemy must be defeated. |
| A portrait fails to load | Check the path, PNG extension and visible pixels. The atlas rejects fully transparent images. |
| The browser shows an old version | Re-export, check `DANMAKU_GAME`, and rebuild. Pressing R on an embedded game restarts its embedded data. |

See the [complete API reference](reference.md) for all functions, defaults, limits and timing rules.
