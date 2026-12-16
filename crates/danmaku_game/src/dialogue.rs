//! Typewriter dialogue for stage timelines and standalone scenes.
//! At 120 Hz the default reveals 30 Unicode scalar values per second.
//! Text is literal, with the same glyph support as the chosen renderer.

use engine_core::StateHasher;
use std::sync::Arc;

#[derive(Clone, Copy, Debug)]
pub struct Line<T = &'static str> {
    pub speaker: T,
    pub text: T,
    pub portrait: Option<T>,
    pub right: bool,
    /// Zero displays the whole line immediately.
    pub ticks_per_char: u32,
}

impl Line {
    pub const fn new(speaker: &'static str, text: &'static str) -> Self {
        Self {
            speaker,
            text,
            ticks_per_char: 4,
            portrait: None,
            right: false,
        }
    }

    pub const fn with_portrait(mut self, key: &'static str, right: bool) -> Self {
        self.portrait = Some(key);
        self.right = right;
        self
    }

    pub const fn with_speed(mut self, ticks_per_char: u32) -> Self {
        self.ticks_per_char = ticks_per_char;
        self
    }
}

#[derive(Clone, Debug)]
pub struct Dialogue {
    lines: Arc<[Line<String>]>,
    index: usize,
    end: usize,
    elapsed: u32,
}

impl Dialogue {
    /// Empty scripts are skipped.
    pub fn new(lines: &'static [Line]) -> Option<Self> {
        Self::from_lines(
            lines
                .iter()
                .map(|l| Line {
                    speaker: l.speaker.into(),
                    text: l.text.into(),
                    portrait: l.portrait.map(String::from),
                    right: l.right,
                    ticks_per_char: l.ticks_per_char,
                })
                .collect(),
        )
    }

    pub fn from_lines(lines: Vec<Line<String>>) -> Option<Self> {
        lines.first()?;
        let mut scene = Self {
            lines: lines.into(),
            index: 0,
            end: 0,
            elapsed: 0,
        };
        scene.start_line();
        Some(scene)
    }

    fn start_line(&mut self) {
        self.elapsed = 0;
        self.end = if self.line().ticks_per_char == 0 {
            self.line().text.len()
        } else {
            0
        };
    }

    pub fn line(&self) -> &Line<String> {
        &self.lines[self.index]
    }

    /// Keep the most recent speaker on the opposite side in view. At the
    /// start of an exchange, use the next reply. Narration separates exchanges.
    pub fn listener(&self) -> Option<&Line<String>> {
        let active = self.line();
        if active.speaker.is_empty() {
            return None;
        }
        let previous = self.lines[..self.index]
            .iter()
            .rev()
            .take_while(|l| !l.speaker.is_empty());
        let next = self.lines[self.index + 1..]
            .iter()
            .take_while(|l| !l.speaker.is_empty());
        previous
            .chain(next)
            .find(|l| l.right != active.right && l.speaker != active.speaker)
    }

    pub fn visible(&self) -> &str {
        &self.line().text[..self.end]
    }

    pub fn complete(&self) -> bool {
        self.end == self.line().text.len()
    }

    /// Pass a fresh button press, not a held button. Returns true when
    /// the player dismisses the last line and the caller should close the scene.
    #[must_use]
    pub fn tick(&mut self, advance: bool) -> bool {
        if advance {
            if !self.complete() {
                self.end = self.line().text.len();
            } else if self.index + 1 == self.lines.len() {
                return true;
            } else {
                self.index += 1;
                self.start_line();
            }
        } else if !self.complete() {
            self.elapsed += 1;
            if self.elapsed == self.line().ticks_per_char {
                self.elapsed = 0;
                self.end += self.line().text[self.end..]
                    .chars()
                    .next()
                    .unwrap()
                    .len_utf8();
            }
        }
        false
    }

    pub(crate) fn hash_into(&self, h: &mut StateHasher) {
        h.write_u64(self.index as u64);
        h.write_u64(self.end as u64);
        h.write_u32(self.elapsed);
    }
}

#[test]
fn typing_and_confirmation() {
    assert!(Dialogue::new(&[]).is_none());
    const SCRIPT: &[Line] = &[
        Line::new("A", "İş!").with_speed(2),
        Line::new("B", "Go").with_speed(0),
    ];
    let mut scene = Dialogue::new(SCRIPT).unwrap();
    assert!(!scene.tick(false));
    assert_eq!(scene.visible(), "");
    assert!(!scene.tick(false));
    assert_eq!(scene.visible(), "İ");
    assert!(!scene.tick(true));
    assert_eq!(scene.visible(), "İş!");
    assert!(!scene.tick(true));
    assert_eq!(scene.visible(), "Go");
    assert!(scene.tick(true));
}
