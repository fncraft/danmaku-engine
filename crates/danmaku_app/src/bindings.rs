//! Keyboard bindings: raw keys → simulation input.

use danmaku_game::InputFrame;
use engine_platform::KeyboardState;
use engine_platform::winit::keyboard::KeyCode;

/// Which keys produce which [`InputFrame`] bits.
#[derive(Clone, Debug, PartialEq)]
pub struct Bindings {
    pub keys: Vec<(KeyCode, InputFrame)>,
}

impl Default for Bindings {
    /// Arrow keys move, Shift focuses, Z shoots, and X, C, V and B are the
    /// game's four actions.
    fn default() -> Self {
        Bindings {
            keys: vec![
                (KeyCode::ArrowLeft, InputFrame::LEFT),
                (KeyCode::ArrowRight, InputFrame::RIGHT),
                (KeyCode::ArrowUp, InputFrame::UP),
                (KeyCode::ArrowDown, InputFrame::DOWN),
                (KeyCode::ShiftLeft, InputFrame::FOCUS),
                (KeyCode::ShiftRight, InputFrame::FOCUS),
                (KeyCode::KeyZ, InputFrame::SHOOT),
                (KeyCode::KeyX, InputFrame::ACTION_1),
                (KeyCode::KeyC, InputFrame::ACTION_2),
                (KeyCode::KeyV, InputFrame::ACTION_3),
                (KeyCode::KeyB, InputFrame::ACTION_4),
            ],
        }
    }
}

impl Bindings {
    /// Sample the keyboard for one simulation tick.
    pub fn sample(&self, keyboard: &KeyboardState) -> InputFrame {
        let mut frame = InputFrame::NONE;
        for &(key, action) in &self.keys {
            if keyboard.is_down(key) {
                frame |= action;
            }
        }
        frame
    }

    /// Sample the keyboard for one tick and consume taps, so each press is
    /// seen by exactly one tick.
    pub fn take(&self, keyboard: &mut KeyboardState) -> InputFrame {
        let frame = self.sample(keyboard);
        keyboard.end_sample();
        frame
    }
}

/// What a menu key tap means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuInput {
    None,
    /// Z, Enter or Space.
    Confirm,
    /// X, Escape or Backspace.
    Back,
}

impl MenuInput {
    /// Read the keys tapped since the last sample for a vertical menu of
    /// `len` items: the arrow keys move `cursor` (wrapping round), and the
    /// result says whether an item was chosen or the menu left.
    pub fn read(keyboard: &KeyboardState, cursor: &mut usize, len: usize) -> MenuInput {
        if keyboard.was_pressed(KeyCode::ArrowUp) {
            *cursor = crate::ui::step_cursor(*cursor, len, false);
        }
        if keyboard.was_pressed(KeyCode::ArrowDown) {
            *cursor = crate::ui::step_cursor(*cursor, len, true);
        }
        let tapped = |keys: &[KeyCode]| keys.iter().any(|&k| keyboard.was_pressed(k));
        if tapped(&[KeyCode::KeyZ, KeyCode::Enter, KeyCode::Space]) {
            MenuInput::Confirm
        } else if tapped(&[KeyCode::KeyX, KeyCode::Escape, KeyCode::Backspace]) {
            MenuInput::Back
        } else {
            MenuInput::None
        }
    }

    /// Z, Enter or Space was tapped.
    pub fn confirmed(keyboard: &KeyboardState) -> bool {
        [KeyCode::KeyZ, KeyCode::Enter, KeyCode::Space]
            .iter()
            .any(|&k| keyboard.was_pressed(k))
    }
}
