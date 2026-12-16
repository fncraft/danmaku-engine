# Make a first attack

Run these commands from the repository root with Rust installed. The native
preview uses Starfall's player and boss, so you can begin with just a text editor.

```sh
cp examples/starfall/patterns/spiral.json my-attack.json
cargo run -p starfall -- --pattern my-attack.json
```

Dodge with the arrows and hold Shift for precise movement. Try changing
`turn` from 11 to -11, save, then press **R** in the game. The spiral
reverses. Change `wait` from 8 to 16 to give the player twice as long
between rings. Hold **S** for half speed. **Esc** pauses.

The preview repeats the attack from a stationary boss. You can take hits
without losing lives. Watch the live projectile count, dropped spawns
and misses on the left. A failed reload keeps the current run alive.
Correct the error and press **R** again. A successful reload restarts
from the same seed.

## How to read a file

A JSON array plays from top to bottom and loops. For example, this fires
a ring and an aimed fan together, then waits one second.

```json
[
  { "shape": "ring", "count": 12, "wait": 0 },
  { "shape": "fan", "count": 5, "aimed": true, "spread": 60, "wait": 120 }
]
```

Each volley needs a shape, count and wait. Use whole numbers for numeric fields.

| Field | Meaning | Default |
|---|---|---|
| shape | `ring` distributes shots evenly, `fan` covers an arc, `rain` chooses random positions along the top | required |
| count | Projectiles per volley, at least 1 | required |
| wait | Ticks after **each** volley, including its last repeat. 120 ticks equal one second. The last entry needs a positive wait. | required |
| repeat | Times to fire this volley | 1 |
| turn | Degrees added per repeat, negative for counterclockwise | 0 |
| aimed | Set to `true` to aim at the player at emission time | false |
| angle | Degrees clockwise from right, or offset from aim when aimed | 90 or 0 when aimed |
| spread | Total arc in degrees for fans, 0 to 359 | 45 |
| speed | Units per second, 0 to 3000 | 120 |
| acceleration | Change in speed per second | 0 |
| curve | Degrees per second during flight | 0 |
| radius | Collision radius in playfield units, 1 to 255 | 6 |
| sprite | Starfall uses 0 for orange diamonds, 1 for blue orbs and 2 for purple pearls | 0 |

The compiler allows 1,500 projectiles per tick and 65,536 per JSON loop.
See [rain.json](rain.json) for simultaneous curves and falling shots.

## Check and play

```sh
cargo run -p starfall -- --check-pattern my-attack.json
cargo run -p starfall -- --play --pattern my-attack.json
```

The first command validates the file and reports the shot count and loop
duration without a window. The second runs the campaign with your attack
in Nova's first phase. Nova moves in the campaign. The second phase and
enemy waves are unchanged.

## Use it in your game

Call this inside your rules' library builder before resolving pattern IDs.
Embedding the file works with browser builds too.

```rust
use danmaku_app::{pattern_file, danmaku_game::danmaku::Layer};

pattern_file::add(&mut lib, "my.attack", Layer(1), include_str!("my-attack.json"))
    .expect("valid attack");
```

Reference `my.attack` in a boss phase or with `wave.pattern("my.attack")`.
For native runtime edits, build a fresh library, add the edited source
and pass it to `Run::with_library`. Keep the same file for replay playback.
