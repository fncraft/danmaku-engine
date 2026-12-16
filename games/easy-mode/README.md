# Easy Mode

A two-stage game written only with the Lua shortcuts. It gives no pixel rectangles, portrait paths or angles: the loader measures the pictures, cuts them into animation frames, finds portraits by name and fills in sensible defaults.

Superpowers: a five-way spread shot that closes into a beam while you hold Shift, grazes that refill bombs and occasionally a life, bombs that shield you, and a screen clear when you are hit.

```sh
./target/debug/danmaku run games/easy-mode
```

| File | Used by |
|---|---|
| [main.lua](main.lua) | The whole game |
| title.png | `background("title", "title.png")` |
| sky.png | `stage("Dusk", { background = "sky.png" }, ...)` |
| night.png | `stage("Night", { background = "night.png" }, ...)` |
| motion.png | Suzu, Beni, Mio and Yura, four poses each. `animation("player", "motion.png", { frames = 4, rows = 4, row = 1 })` cuts out Suzu's row |
| moth.png | `animation("enemy.moth", "moth.png", { frames = 3, rows = 3 })` |
| portraits/ | suzu.png, beni.png, mio.png and yura.png, found automatically for dialogue and the side panels |
| music/ | theme.ogg for the title, dusk.ogg and night.ogg for the stages |

See [Shortcuts and full control](../../docs/lua/README.md#shortcuts-and-full-control) for the longer form of each shortcut. The art is adapted from [The Thirteenth Bell](../thirteenth-bell).
