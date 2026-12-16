# The Thirteenth Bell

A bell rings thirteen times. Suzu, the valley's bell tuner, watches the same leaf land in her tea again and again. Follow the sound through Maple Pass, Ink River and Hour Tower to find out who borrowed a minute of autumn.

From the repository root, run

```sh
cargo run -- run games/thirteenth-bell
```

Choose **Start Story** for all three stages, or **Stage Select** to begin a fresh run at any stage. Append `--play` to skip the title screen.

Use the arrows to move and Z or Enter to select. Tap Z to advance dialogue, then hold Z to shoot. Hold Shift to slow down, tighten the shot spread and reveal Suzu's four-pixel hitbox. X spends a bomb. Esc pauses. Press R during play to restart and reload the Lua files.

A close dodge counts as a graze. Every 35 grazes earns a bomb and every 130 earns a life. Every third bomb grants an extra shield.

## Make your own version

- Edit `main.lua` for starting lives, shots, rewards and stage order.
- Change the speakers in `cast.lua` and the conversations, waves and boss phases in `stages/`.
- Tune the seven named attacks in `patterns.lua`.
- Edit `sprites.lua` to adjust frame rectangles and animation speeds or replace the title and scrolling scenery.

To check the campaign without opening a window, run

```sh
cargo run -- check games/thirteenth-bell
```

To embed all referenced art and music directly from Lua, run

```sh
cargo run -- build games/thirteenth-bell
cargo run -- build games/thirteenth-bell --wasm
```

Find the outputs in `target/games/`. See the [Lua guide](../../docs/lua/README.md) for the scripting workflow.
