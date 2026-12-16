//! The per-tick input boundary between the platform and the simulation.

use std::ops::{BitOr, BitOrAssign};

/// Everything the player did during one simulation tick, packed in 16 bits.
///
/// This is the *only* input the simulation receives, which is what makes
/// replays a matter of storing two bytes per tick (run-length encoded).
///
/// Bits describe what is *held*. One-shot actions (bombs, abilities)
/// trigger on the tick a bit goes from clear to set; the simulation does the
/// edge detection itself so replays stay self-contained.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct InputFrame(pub u16);

impl InputFrame {
    pub const NONE: InputFrame = InputFrame(0);
    pub const LEFT: InputFrame = InputFrame(1 << 0);
    pub const RIGHT: InputFrame = InputFrame(1 << 1);
    pub const UP: InputFrame = InputFrame(1 << 2);
    pub const DOWN: InputFrame = InputFrame(1 << 3);
    /// Slow, precise movement; shows the hitbox.
    pub const FOCUS: InputFrame = InputFrame(1 << 4);
    pub const SHOOT: InputFrame = InputFrame(1 << 5);
    /// Game-defined actions (a bomb, a layer switch, a special move...).
    /// Each game names its own, e.g. `const BOMB: InputFrame =
    /// InputFrame::ACTION_1;`, and binds keys to them in the app.
    pub const ACTION_1: InputFrame = InputFrame(1 << 6);
    pub const ACTION_2: InputFrame = InputFrame(1 << 7);
    pub const ACTION_3: InputFrame = InputFrame(1 << 8);
    pub const ACTION_4: InputFrame = InputFrame(1 << 9);

    #[inline]
    pub const fn contains(self, other: InputFrame) -> bool {
        self.0 & other.0 == other.0
    }

    /// Bits set in `self` but not in `previous`: actions pressed this tick.
    #[inline]
    pub const fn pressed_since(self, previous: InputFrame) -> InputFrame {
        InputFrame(self.0 & !previous.0)
    }

    #[inline]
    pub fn set(&mut self, other: InputFrame, on: bool) {
        if on {
            self.0 |= other.0;
        } else {
            self.0 &= !other.0;
        }
    }
}

impl BitOr for InputFrame {
    type Output = InputFrame;
    fn bitor(self, rhs: InputFrame) -> InputFrame {
        InputFrame(self.0 | rhs.0)
    }
}

impl BitOrAssign for InputFrame {
    fn bitor_assign(&mut self, rhs: InputFrame) {
        self.0 |= rhs.0;
    }
}
