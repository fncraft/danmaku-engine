//! Interface drawing on a fixed composition canvas (e.g. 1280 × 720,
//! scaled to fit the window by the renderer).
//!
//! [`Ui`] accumulates sprites for one frame: rectangles, gauges, text with
//! a drop shadow, atlas images and simple vertical menus. Its colours come
//! from a [`UiStyle`]. [`Layout`] maps playfield coordinates onto the
//! canvas for interface elements that follow things in the playfield.

use crate::atlas::Frame;
use engine_render::{Shape, SpriteInstance, rgba, text};

/// Where the playfield sits on the composition canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Canvas size in canvas units.
    pub canvas: [f32; 2],
    /// The playfield on the canvas: `[x, y, width, height]`.
    pub playfield_rect: [f32; 4],
    /// The playfield's size in simulation units.
    pub playfield_size: [f32; 2],
}

impl Layout {
    /// A canvas with the playfield centred and as tall as the canvas.
    pub fn centred(canvas: [f32; 2], playfield_size: [f32; 2]) -> Layout {
        let scale = canvas[1] / playfield_size[1];
        let width = playfield_size[0] * scale;
        Layout {
            canvas,
            playfield_rect: [(canvas[0] - width) * 0.5, 0.0, width, canvas[1]],
            playfield_size,
        }
    }

    /// The whole canvas, for full-screen menus.
    pub fn full_rect(&self) -> [f32; 4] {
        [0.0, 0.0, self.canvas[0], self.canvas[1]]
    }

    /// Canvas units per playfield unit.
    pub fn scale(&self) -> f32 {
        self.playfield_rect[2] / self.playfield_size[0]
    }

    /// Convert a playfield position to canvas coordinates.
    pub fn to_canvas(&self, p: [f32; 2]) -> [f32; 2] {
        let s = self.scale();
        [
            self.playfield_rect[0] + p[0] * s,
            self.playfield_rect[1] + p[1] * s,
        ]
    }
}

/// Colours the interface draws with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UiStyle {
    /// Text drop shadow.
    pub shadow: u32,
    /// The highlighted menu item and its cursor.
    pub selected: u32,
    /// Other menu items.
    pub unselected: u32,
}

impl Default for UiStyle {
    fn default() -> Self {
        UiStyle {
            shadow: rgba(8, 6, 16, 220),
            selected: rgba(255, 214, 120, 255),
            unselected: rgba(160, 150, 190, 255),
        }
    }
}

/// Scale a colour's alpha by `alpha` (0..1).
pub fn with_alpha(colour: u32, alpha: f32) -> u32 {
    let a = ((colour >> 24) as f32 * alpha.clamp(0.0, 1.0)) as u32;
    (colour & 0x00FF_FFFF) | (a << 24)
}

/// Thousands separators: 1234567 → "1,234,567".
pub fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Accumulates interface sprites for one frame.
#[derive(Default)]
pub struct Ui {
    pub out: Vec<SpriteInstance>,
    pub style: UiStyle,
}

impl Ui {
    pub fn new(style: UiStyle) -> Self {
        Ui {
            out: Vec::new(),
            style,
        }
    }

    /// Draw a bottom-anchored panel inside [x, y, width, height].
    /// Call after the HUD with `ui.dialogue(run.dialogue.as_ref(), layout.full_rect(), 3.0)`.
    /// Long lines scroll as they type. Reserve at least three rows plus padding.
    pub fn dialogue(
        &mut self,
        scene: Option<&danmaku_game::dialogue::Dialogue>,
        rect: [f32; 4],
        scale: f32,
    ) {
        self.dialogue_with_atlas(scene, rect, scale, None);
    }

    /// Draw the active speaker above the text box on their chosen side.
    pub fn dialogue_with_atlas(
        &mut self,
        scene: Option<&danmaku_game::dialogue::Dialogue>,
        rect: [f32; 4],
        scale: f32,
        atlas: Option<&crate::Atlas>,
    ) {
        let Some(scene) = scene else { return };
        let [x, y, w, h] = rect;
        if scale <= 0.0 {
            return;
        }
        let pad = 5.0 * scale;
        let step = (text::LINE_HEIGHT + 2.0) * scale;
        let cols = ((w - 2.0 * pad) / (text::ADVANCE * scale)) as usize;
        let line = scene.line();
        let portrait = line
            .portrait
            .as_deref()
            .and_then(|key| atlas?.frame(key).ok())
            .filter(|f| f.size[0] <= w && f.size[1] + 2.0 * (pad + step) <= h);
        let space = portrait.map_or(0.0, |f| f.size[1]);
        let rows = ((h - space - 2.0 * pad) / step) as usize;
        if cols < 2 || rows < 2 {
            return;
        }
        let lines = dialogue_rows(&line.text, cols);
        let count = lines.len().min(rows - 1);
        let height = 2.0 * pad + (count + 1) as f32 * step;
        let top = y + h - height;
        if let Some(frame) = portrait {
            let left = if line.right { x + w - frame.size[0] } else { x };
            self.image(frame, left + frame.pivot[0], top, rgba(255, 255, 255, 255));
        }
        self.rect(x, top, w, height, rgba(12, 10, 28, 235));
        self.rect(x, top, w, scale, self.style.selected);
        let name: String = line.speaker.chars().take(cols - 1).collect();
        self.text(&name, x + pad, top + pad, scale, self.style.selected);
        if scene.complete() {
            self.text_right(">", x + w - pad, top + pad, scale, self.style.selected);
        }
        let end = scene.visible().len();
        let first = lines
            .partition_point(|r| r.start <= end)
            .saturating_sub(count);
        for (i, row) in lines.iter().skip(first).take(count).enumerate() {
            if row.start > end {
                break;
            }
            self.text(
                &line.text[row.start..row.end.min(end)],
                x + pad,
                top + pad + (i + 1) as f32 * step,
                scale,
                rgba(248, 245, 255, 255),
            );
        }
    }

    /// Compact playfield dialogue. Portraits sit behind a fixed-height
    /// window so their positions stay steady as the text wraps and scrolls.
    pub fn hud_dialogue(
        &mut self,
        scene: &danmaku_game::dialogue::Dialogue,
        rect: [f32; 4],
        portraits: [Option<Frame>; 2],
        hints: bool,
    ) {
        self.hud_dialogue_with(
            scene,
            rect,
            portraits,
            hints,
            crate::script::PortraitLayout::Behind,
            None,
        );
    }

    /// [`hud_dialogue`](Self::hud_dialogue) with the portraits placed by
    /// `layout` and, if given, `size` units tall.
    pub fn hud_dialogue_with(
        &mut self,
        scene: &danmaku_game::dialogue::Dialogue,
        [x, y, w, h]: [f32; 4],
        portraits: [Option<Frame>; 2],
        hints: bool,
        layout: crate::script::PortraitLayout,
        size: Option<f32>,
    ) {
        let line = scene.line();
        let scale = 2.;
        let left = x + 12.;
        let width = w - 24.;
        let height = 152.;
        let top = y + h - height - 12.;
        let pad = 16.;
        let cols = ((width - 2. * pad) / (text::ADVANCE * scale)) as usize;
        if cols < 2 || h < height + 48. {
            return;
        }

        let auto = (w * 0.25).min((top - y - 40.) * 0.5);
        let above = layout == crate::script::PortraitLayout::Above;
        let half = match (above, size) {
            // Standing on the name tab, inside the playfield.
            (true, _) => (size.unwrap_or(2. * auto) * 0.5)
                .min((top - 28. - y - 16.) * 0.5)
                .min(w * 0.25 - 6.),
            (false, Some(size)) => (size * 0.5).min(top - y - 40.),
            (false, None) => auto,
        };
        for (i, frame) in portraits.into_iter().enumerate() {
            if let Some(frame) = frame {
                let active = i == usize::from(line.right);
                let (cx, cy) = if above {
                    // Both stand on the same line; the tint marks the speaker.
                    let cx = if i == 0 {
                        left + half
                    } else {
                        left + width - half
                    };
                    (cx, top - 28. - half)
                } else {
                    let cx = if i == 0 { x + half } else { x + w - half };
                    (cx, top - if active { 40. } else { 30. })
                };
                let tint = if active {
                    u32::MAX
                } else {
                    rgba(139, 143, 181, 210)
                };
                self.out.push(SpriteInstance::image(
                    [cx, cy],
                    [half; 2],
                    frame.index,
                    tint,
                ));
            }
        }

        let border = rgba(155, 191, 255, 220);
        let ink = rgba(248, 245, 255, 255);
        let panel = rgba(9, 10, 30, 203);
        if !line.speaker.is_empty() {
            let name: String = line.speaker.chars().take(cols - 1).collect();
            let tab = text::measure(&name, scale) + 24.;
            let tx = if line.right {
                left + width - tab - 10.
            } else {
                left + 10.
            };
            self.rect(tx, top - 28., tab, 28., panel);
            self.rect(tx, top - 28., tab, 2., border);
            self.text(&name, tx + 12., top - 25., scale, ink);
        }
        self.rect(left, top, width, height, panel);
        for dx in [0., width - 2.] {
            self.rect(left + dx, top, 2., height, border);
        }
        for dy in [0., height - 2.] {
            self.rect(left, top + dy, width, 2., border);
        }

        let rows = dialogue_rows(&line.text, cols);
        let end = scene.visible().len();
        let first = rows.partition_point(|r| r.start <= end).saturating_sub(4);
        for (i, row) in rows.iter().skip(first).take(4).enumerate() {
            if row.start > end {
                break;
            }
            self.text(
                &line.text[row.start..row.end.min(end)],
                left + pad,
                top + pad + 26. * i as f32,
                scale,
                ink,
            );
        }
        if hints {
            let action = if scene.complete() {
                "Z  next  >"
            } else {
                "Z  reveal"
            };
            self.text(action, left + pad, top + height - 24., 1.5, border);
        }
    }

    pub fn clear(&mut self) {
        self.out.clear();
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, colour: u32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.out.push(SpriteInstance::new(
            [x + w * 0.5, y + h * 0.5],
            [w * 0.5, h * 0.5],
            0.0,
            Shape::Rect,
            colour,
        ));
    }

    /// A gauge: background plus a fill of `fraction`.
    /// `rect` is `[x, y, width, height]`.
    pub fn bar(&mut self, rect: [f32; 4], fraction: f32, bg: u32, fg: u32) {
        let [x, y, w, h] = rect;
        self.rect(x, y, w, h, bg);
        self.rect(x, y, w * fraction.clamp(0.0, 1.0), h, fg);
    }

    /// Text with a drop shadow for legibility over anything. Returns the
    /// x after the last glyph.
    pub fn text(&mut self, s: &str, x: f32, y: f32, scale: f32, colour: u32) -> f32 {
        let shadow = with_alpha(self.style.shadow, (colour >> 24) as f32 / 255.0);
        text::draw(&mut self.out, s, [x + scale, y + scale], scale, shadow);
        text::draw(&mut self.out, s, [x, y], scale, colour)
    }

    pub fn text_centered(&mut self, s: &str, cx: f32, y: f32, scale: f32, colour: u32) {
        let w = text::measure(s, scale);
        self.text(s, cx - w * 0.5, y, scale, colour);
    }

    pub fn text_right(&mut self, s: &str, right: f32, y: f32, scale: f32, colour: u32) {
        let w = text::measure(s, scale);
        self.text(s, right - w, y, scale, colour);
    }

    /// An atlas frame with its pivot at `(x, y)`, one frame pixel per
    /// canvas unit.
    pub fn image(&mut self, frame: Frame, x: f32, y: f32, tint: u32) {
        let half = frame.size.map(|v| v * 0.5);
        let center = [
            (x - frame.pivot[0]).round() + half[0],
            (y - frame.pivot[1]).round() + half[1],
        ];
        self.out
            .push(SpriteInstance::image(center, half, frame.index, tint));
    }

    /// A vertical menu with a `▶` cursor.
    pub fn menu(&mut self, items: &[String], cursor: usize, x: f32, y: f32, scale: f32) {
        let line = text::LINE_HEIGHT * scale * 1.35;
        let UiStyle {
            selected,
            unselected,
            ..
        } = self.style;
        for (i, item) in items.iter().enumerate() {
            let yy = y + i as f32 * line;
            if i == cursor {
                self.text("▶", x - 9.0 * scale, yy, scale, selected);
                self.text(item, x, yy, scale, selected);
            } else {
                self.text(item, x, yy, scale, unselected);
            }
        }
    }
}

/// Break `s` into lines no wider than `width` at `scale`, at spaces.
/// A single word wider than `width` gets a line of its own.
pub fn wrap(s: &str, scale: f32, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in s.split_whitespace() {
        let candidate = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if !line.is_empty() && text::measure(&candidate, scale) > width {
            lines.push(std::mem::replace(&mut line, word.to_string()));
        } else {
            line = candidate;
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Move a menu cursor by one step, wrapping round `len` items.
pub fn step_cursor(cursor: usize, len: usize, down: bool) -> usize {
    if len == 0 {
        0
    } else if down {
        (cursor + 1) % len
    } else {
        (cursor + len - 1) % len
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrapping_respects_the_width() {
        let s = "the quick brown fox jumps over the lazy dog";
        let lines = wrap(s, 2.0, 120.0);
        assert!(lines.len() > 1);
        assert!(lines.iter().all(|l| text::measure(l, 2.0) <= 120.0));
        assert_eq!(lines.join(" "), s);
    }

    #[test]
    fn digits_are_grouped() {
        assert_eq!(group_digits(0), "0");
        assert_eq!(group_digits(999), "999");
        assert_eq!(group_digits(1000), "1,000");
        assert_eq!(group_digits(12_345_678), "12,345,678");
    }

    #[test]
    fn a_centred_playfield_maps_into_its_rect() {
        let l = Layout::centred([1280.0, 720.0], [720.0, 960.0]);
        assert_eq!(l.playfield_rect, [370.0, 0.0, 540.0, 720.0]);
        assert_eq!(l.to_canvas([0.0, 0.0]), [370.0, 0.0]);
        assert_eq!(l.to_canvas([720.0, 960.0]), [910.0, 720.0]);
    }

    #[test]
    fn cursors_wrap() {
        assert_eq!(step_cursor(0, 3, false), 2);
        assert_eq!(step_cursor(2, 3, true), 0);
        assert_eq!(step_cursor(0, 0, true), 0);
    }
}

// Lay out the complete text so partially revealed words never jump rows.
// Byte offsets preserve the mapping to the simulation's visible prefix.
fn dialogue_rows(s: &str, cols: usize) -> Vec<std::ops::Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    for paragraph in s.split('\n') {
        let end = start + paragraph.len();
        while let Some((cut, ch)) = s[start..end].char_indices().nth(cols) {
            let cut = start + cut;
            if let Some(space) = s[start..cut + ch.len_utf8()].rfind(' ').filter(|&i| i > 0) {
                rows.push(start..start + space);
                start += space + 1;
            } else {
                rows.push(start..cut);
                start = cut;
            }
        }
        rows.push(start..end);
        start = end + 1;
    }
    rows
}

#[test]
fn dialogue_wraps_on_words_and_character_boundaries() {
    let s = "one two\n\nİşİşİş";
    let rows: Vec<_> = dialogue_rows(s, 4).into_iter().map(|r| &s[r]).collect();
    assert_eq!(rows, ["one", "two", "", "İşİş", "İş"]);
}
