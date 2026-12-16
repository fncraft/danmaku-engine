//! Letterboxing of the portrait playfield inside the window.

/// A pixel rectangle on the surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Viewport {
    /// The largest rectangle with the playfield's aspect ratio that fits in
    /// the surface, centred. The remaining space is reserved for side panels.
    pub fn fit(surface: (u32, u32), playfield: [f32; 2]) -> Viewport {
        let (sw, sh) = (surface.0 as f32, surface.1 as f32);
        let scale = (sw / playfield[0]).min(sh / playfield[1]);
        let (width, height) = (playfield[0] * scale, playfield[1] * scale);
        Viewport {
            x: ((sw - width) * 0.5).floor(),
            y: ((sh - height) * 0.5).floor(),
            width: width.floor().max(1.0),
            height: height.floor().max(1.0),
        }
    }
}

impl Viewport {
    /// A rectangle given in `canvas` units (`[x, y, w, h]`) mapped into
    /// this viewport, which displays the whole canvas.
    pub fn sub_rect(&self, canvas: [f32; 2], rect: [f32; 4]) -> Viewport {
        let sx = self.width / canvas[0];
        let sy = self.height / canvas[1];
        Viewport {
            x: (self.x + rect[0] * sx).floor(),
            y: (self.y + rect[1] * sy).floor(),
            width: (rect[2] * sx).floor().max(1.0),
            height: (rect[3] * sy).floor().max(1.0),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portrait_playfield_in_landscape_window() {
        let v = Viewport::fit((1920, 1080), [720.0, 960.0]);
        assert_eq!(v.height, 1080.0);
        assert_eq!(v.width, 810.0);
        assert_eq!(v.x, 555.0);
        assert_eq!(v.y, 0.0);
    }

    #[test]
    fn sub_rect_scales_with_the_canvas() {
        let canvas = Viewport::fit((2560, 1440), [1280.0, 720.0]);
        let play = canvas.sub_rect([1280.0, 720.0], [80.0, 0.0, 540.0, 720.0]);
        assert_eq!(
            (play.x, play.y, play.width, play.height),
            (160.0, 0.0, 1080.0, 1440.0)
        );
    }
}
