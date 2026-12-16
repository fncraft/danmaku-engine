# Easy Mode

A one-stage game written only with the Lua shortcuts. It gives no pixel rectangles, portrait paths or angles: the loader measures the pictures, finds the portraits by speaker name and fills in sensible defaults.

```sh
./target/debug/danmaku run games/easy-mode
```

| File | Used by |
|---|---|
| [main.lua](main.lua) | The whole game |
| title.png | `background("title", "title.png")` |
| sky.png | `stage("Dusk", { background = "sky.png" }, ...)` |
| moth.png | `animation("enemy.moth", "moth.png", { frames = 3, rows = 3 })`, which cuts it into frames |
| portraits/suzu.png, mio.png | Found automatically for `say("Suzu", ...)` and `say("Mio", ...)` |

See [Shortcuts and full control](../../docs/lua/README.md#shortcuts-and-full-control) for the longer form of each shortcut. The art is adapted from [The Thirteenth Bell](../thirteenth-bell).
