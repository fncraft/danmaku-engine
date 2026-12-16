//! Sprite atlases built from sheets described by `atlas.json`.
//!
//! Each sheet is a square PNG (512 × 512 by default) plus a manifest:
//!
//! ```json
//! {
//!   "size": [512, 512],
//!   "frames": {
//!     "player_0": { "x": 0, "y": 0, "w": 64, "h": 64, "pivot": [32, 40], "radius": 3 },
//!     "spark":    { "x": 64, "y": 0, "w": 16, "h": 16, "pivot": [8, 8], "radius": null }
//!   },
//!   "animations": {
//!     "player_idle": { "frames": ["player_0"], "ticks_per_frame": 8, "loop": true }
//!   }
//! }
//! ```
//!
//! An [`AtlasBuilder`] places the sheets side by side along the top of one
//! texture (each sheet's frames shifted right by its column), and can add a
//! row of larger images beneath — dialogue portraits, downscaled and
//! pivoted at their lowest opaque row so they share a baseline. One sprite
//! pixel is one playfield unit. A `radius` of `null` or `0` marks
//! decoration; otherwise it is the collision radius the art was drawn for,
//! so the presentation can scale a frame to the simulation's radius.
//!
//! The finished [`Atlas`] goes to `Renderer::set_atlas`; look frames and
//! animations up by name with [`Atlas::frame`] and [`Atlas::animation`].

use anyhow::{Context, Result, bail, ensure};
use engine_render::{Image, MAX_ATLAS_FRAMES};
use serde_json::{Map, Value};
use std::io::Cursor;

/// The widest texture WebGL2 guarantees.
pub const MAX_ATLAS_WIDTH: u32 = 2048;
/// The tallest texture WebGL2 guarantees.
pub const MAX_ATLAS_HEIGHT: u32 = 2048;
/// Lua sprites are packed into square cells of this many pixels; larger
/// sprites take a square block of cells.
pub const SPRITE_CELL: u32 = 64;
/// The largest Lua sprite, in atlas pixels.
pub const MAX_SPRITE_PIXELS: u16 = 256;
/// Source pixels this transparent or fainter are dropped when downscaling
/// portraits (painted haze around a figure).
pub const PORTRAIT_ALPHA_FLOOR: u8 = 8;

/// One atlas frame, as the presentation layer needs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Index into the frame table given to the renderer.
    pub index: u16,
    /// Quad size in playfield units (whole frame, padding included).
    pub size: [f32; 2],
    /// The point placed at the entity's position, from the frame's top left.
    pub pivot: [f32; 2],
    /// Collision radius the art was drawn for; `None` for decoration.
    pub radius: Option<f32>,
}

/// A frame sequence timed in simulation ticks.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub frames: Vec<Frame>,
    pub ticks_per_frame: u32,
    pub looping: bool,
}

impl Animation {
    /// The frame shown `ticks` after the animation started; `None` once a
    /// non-looping animation has finished.
    pub fn at(&self, ticks: u64) -> Option<Frame> {
        let i = (ticks / self.ticks_per_frame.max(1) as u64) as usize;
        if self.looping {
            Some(self.frames[i % self.frames.len()])
        } else {
            self.frames.get(i).copied()
        }
    }

    /// Ticks until a non-looping animation finishes.
    pub fn duration(&self) -> u64 {
        self.frames.len() as u64 * self.ticks_per_frame as u64
    }
}

/// One source rectangle in a Lua sprite sheet, centred on a square pixel grid.
#[derive(Clone, Debug)]
pub struct SpriteRegion {
    pub name: String,
    pub rect: [u16; 4],
    /// Size in the atlas: 1 to [`MAX_SPRITE_PIXELS`].
    pub pixels: u16,
    pub filter: Filter,
}

/// How artwork is resized into the atlas.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter {
    /// Average the source pixels: soft edges, good for painted art.
    #[default]
    Smooth,
    /// Pick the nearest source pixel: crisp edges, good for pixel art.
    Nearest,
}

/// Collects sheets and portraits, then composes them into one [`Atlas`].
pub struct AtlasBuilder {
    sheet_size: u32,
    sheets: Vec<Image>,
    /// Sheets holding Lua sprites, with their occupied cells.
    loose: Vec<(usize, Vec<bool>)>,
    /// Bottom-row images with their size.
    row: Vec<Image>,
    row_size: u32,
    names: Vec<String>,
    rects: Vec<[u32; 4]>,
    frames: Vec<Frame>,
    animations: Map<String, Value>,
}

/// A composed atlas texture with its frames and animations.
pub struct Atlas {
    pub image: Image,
    /// `[x, y, width, height]` per frame, indexed by [`Frame::index`].
    pub rects: Vec<[u32; 4]>,
    names: Vec<String>,
    frames: Vec<Frame>,
    animations: Map<String, Value>,
}

impl Default for AtlasBuilder {
    fn default() -> Self {
        AtlasBuilder::new(512)
    }
}

impl AtlasBuilder {
    /// Sheets will be `sheet_size` × `sheet_size` pixels.
    pub fn new(sheet_size: u32) -> Self {
        AtlasBuilder {
            sheet_size,
            sheets: Vec::new(),
            loose: Vec::new(),
            row: Vec::new(),
            row_size: 0,
            names: Vec::new(),
            rects: Vec::new(),
            frames: Vec::new(),
            animations: Map::new(),
        }
    }

    /// Add a sheet: its PNG and `atlas.json`. `label` names it in errors.
    pub fn add_sheet(&mut self, label: &str, png: &[u8], json: &str) -> Result<&mut Self> {
        let image = decode_png(png).with_context(|| format!("decoding {label}"))?;
        self.add_sheet_image(label, image, json)
    }

    /// Add an already decoded sheet.
    pub fn add_sheet_image(&mut self, label: &str, image: Image, json: &str) -> Result<&mut Self> {
        let size = self.sheet_size;
        ensure!(
            (image.width, image.height) == (size, size),
            "{label}: expected a {size} × {size} image, found {} × {}",
            image.width,
            image.height
        );
        let x_offset = size * self.sheets.len() as u32;
        let json: Value =
            serde_json::from_str(json).with_context(|| format!("{label}: parsing atlas.json"))?;
        let declared = json["size"].as_array().map(|s| {
            s.iter()
                .map(|v| v.as_u64().unwrap_or(0) as u32)
                .collect::<Vec<_>>()
        });
        ensure!(
            declared.as_deref() == Some(&[size, size]),
            "{label}: atlas.json must declare a {size} × {size} atlas"
        );
        let entries = json["frames"]
            .as_object()
            .with_context(|| format!("{label}: no frames"))?;
        for (name, f) in entries {
            ensure!(
                !self.names.contains(name),
                "{label}: frame {name} is defined twice"
            );
            let num = |key: &str| -> Result<u32> {
                f[key]
                    .as_u64()
                    .and_then(|v| u32::try_from(v).ok())
                    .with_context(|| format!("{label}: {name}.{key}"))
            };
            let rect = [num("x")?, num("y")?, num("w")?, num("h")?];
            ensure!(
                rect[0] + rect[2] <= size && rect[1] + rect[3] <= size,
                "{label}: {name} lies outside the sheet"
            );
            let pivot = f["pivot"]
                .as_array()
                .filter(|p| p.len() == 2)
                .and_then(|p| Some([p[0].as_f64()? as f32, p[1].as_f64()? as f32]))
                .with_context(|| format!("{label}: {name}.pivot"))?;
            self.push(
                name,
                [rect[0] + x_offset, rect[1], rect[2], rect[3]],
                pivot,
                f["radius"].as_f64().filter(|&r| r > 0.0).map(|r| r as f32),
            );
        }
        if let Some(animations) = json["animations"].as_object() {
            for (name, a) in animations {
                ensure!(
                    !self.animations.contains_key(name),
                    "{label}: animation {name} is defined twice"
                );
                self.animations.insert(name.clone(), a.clone());
            }
        }
        self.sheets.push(image);
        Ok(self)
    }

    /// Repack arbitrary artwork into 64-pixel cells; larger sprites take a
    /// square block of cells. A transparent square around each source
    /// rectangle preserves its aspect ratio at draw time.
    pub fn add_regions(&mut self, label: &str, png: &[u8], regions: &[SpriteRegion]) -> Result<()> {
        let cols = self.sheet_size / SPRITE_CELL;
        ensure!(
            cols > 0 && self.rects.len() + regions.len() <= MAX_ATLAS_FRAMES,
            "{label}: too many sprite frames (maximum {MAX_ATLAS_FRAMES})"
        );
        let src = decode_png(png).with_context(|| format!("decoding {label}"))?;
        for region in regions {
            let name = &region.name;
            let [x, y, w, h] = region.rect.map(u32::from);
            let side = w.max(h);
            let px = u32::from(region.pixels);
            ensure!(
                w > 0 && h > 0 && side <= 2048 && x + w <= src.width && y + h <= src.height,
                "{label}: invalid source rectangle for {name}"
            );
            ensure!(
                (1..=u32::from(MAX_SPRITE_PIXELS)).contains(&px) && !self.names.contains(name),
                "{label}: invalid or duplicate sprite {name}"
            );
            let span = px.div_ceil(SPRITE_CELL);
            ensure!(
                span <= cols,
                "{label}: {name} is {px} pixels, larger than a {} pixel sheet",
                self.sheet_size
            );
            let mut cell = Image::transparent(side, side);
            for row in 0..h {
                let from = (4 * ((y + row) * src.width + x)) as usize;
                let to = (4 * (((side - h) / 2 + row) * side + (side - w) / 2)) as usize;
                let bytes = 4 * w as usize;
                cell.rgba[to..to + bytes].copy_from_slice(&src.rgba[from..from + bytes]);
            }
            let tile = match region.filter {
                Filter::Smooth => downscale(&cell, px, 0),
                Filter::Nearest => resize_nearest(&cell, px),
            };
            ensure!(
                lowest_opaque_row(&tile).is_some(),
                "{label}: empty sprite {name}"
            );
            let (sheet, left, top) = self.place(span);
            blit(&mut self.sheets[sheet], &tile, left, top)?;
            self.push(
                name,
                [self.sheet_size * sheet as u32 + left, top, px, px],
                [(px / 2) as f32; 2],
                None,
            );
        }
        Ok(())
    }

    /// Reserve a `span` × `span` block of cells, first fit, row by row.
    /// Cells are shared across files, so artists can keep each character
    /// in a separate PNG without wasting a whole sheet.
    fn place(&mut self, span: u32) -> (usize, u32, u32) {
        let cols = self.sheet_size / SPRITE_CELL;
        let free = |used: &[bool], at: u32| {
            let (cx, cy) = (at % cols, at / cols);
            cx + span <= cols
                && cy + span <= cols
                && (0..span)
                    .all(|dy| (0..span).all(|dx| !used[((cy + dy) * cols + cx + dx) as usize]))
        };
        let found = self.loose.iter().enumerate().find_map(|(i, (_, used))| {
            (0..cols * cols)
                .find(|&at| free(used, at))
                .map(|at| (i, at))
        });
        let (i, at) = found.unwrap_or_else(|| {
            self.loose
                .push((self.sheets.len(), vec![false; (cols * cols) as usize]));
            self.sheets
                .push(Image::transparent(self.sheet_size, self.sheet_size));
            (self.loose.len() - 1, 0)
        });
        let (sheet, used) = &mut self.loose[i];
        let (cx, cy) = (at % cols, at / cols);
        for dy in 0..span {
            for dx in 0..span {
                used[((cy + dy) * cols + cx + dx) as usize] = true;
            }
        }
        (*sheet, cx * SPRITE_CELL, cy * SPRITE_CELL)
    }

    /// Add a portrait to the row beneath the sheets, downscaled to `size`
    /// × `size` and pivoted at the middle of its lowest opaque row (its
    /// feet). All portraits must share one size. Returns its frame, also
    /// available by `name`.
    pub fn add_portrait(&mut self, name: &str, png: &[u8], size: u32) -> Result<Frame> {
        ensure!(
            self.row.is_empty() || self.row_size == size,
            "{name}: portraits must all be {} pixels",
            self.row_size
        );
        ensure!(
            !self.names.iter().any(|n| n == name),
            "{name} is defined twice"
        );
        let image = decode_png(png).with_context(|| format!("decoding {name}"))?;
        let small = downscale(&image, size, PORTRAIT_ALPHA_FLOOR);
        let feet = lowest_opaque_row(&small).with_context(|| format!("{name} is empty"))?;
        let x = size * self.row.len() as u32;
        // The row's y is only known once every sheet is in; rows are
        // relocated in `finish`.
        let frame = self.push(
            name,
            [x, u32::MAX, size, size],
            [size as f32 / 2.0, feet as f32 + 1.0],
            None,
        );
        self.row.push(small);
        self.row_size = size;
        Ok(frame)
    }

    fn push(&mut self, name: &str, rect: [u32; 4], pivot: [f32; 2], radius: Option<f32>) -> Frame {
        let frame = Frame {
            index: self.rects.len() as u16,
            size: [rect[2] as f32, rect[3] as f32],
            pivot,
            radius,
        };
        self.names.push(name.into());
        self.rects.push(rect);
        self.frames.push(frame);
        frame
    }

    /// Compose the texture. Sheets sit side by side, wrapping into further
    /// rows past [`MAX_ATLAS_WIDTH`]; portraits go in rows beneath them.
    pub fn finish(self) -> Result<Atlas> {
        let size = self.sheet_size;
        ensure!(
            size <= MAX_ATLAS_WIDTH && self.row_size <= MAX_ATLAS_WIDTH,
            "atlas sheets and portraits must be at most {MAX_ATLAS_WIDTH} pixels"
        );
        let per_row = (MAX_ATLAS_WIDTH / size.max(1)) as usize;
        let faces_per_row = (MAX_ATLAS_WIDTH / self.row_size.max(1)) as usize;
        let row_y = size * self.sheets.len().div_ceil(per_row) as u32;
        let width = (size * self.sheets.len().min(per_row) as u32)
            .max(self.row_size * self.row.len().min(faces_per_row) as u32)
            .max(1);
        let height = (row_y + self.row_size * self.row.len().div_ceil(faces_per_row) as u32).max(1);
        ensure!(
            height <= MAX_ATLAS_HEIGHT,
            "the sprites and portraits need a {width} × {height} atlas; WebGL2 only guarantees {MAX_ATLAS_WIDTH} × {MAX_ATLAS_HEIGHT}. Use fewer or smaller sprites (lower `pixels`) or a smaller portrait_size"
        );
        // Sheet `i` and portrait `i` in the finished texture.
        let sheet_at = |i: usize| (size * (i % per_row) as u32, size * (i / per_row) as u32);
        let face_at = |i: usize| {
            (
                self.row_size * (i % faces_per_row) as u32,
                row_y + self.row_size * (i / faces_per_row) as u32,
            )
        };
        ensure!(
            self.rects.len() <= MAX_ATLAS_FRAMES,
            "too many atlas frames ({}; at most {MAX_ATLAS_FRAMES})",
            self.rects.len()
        );
        let mut image = Image::transparent(width, height);
        for (i, sheet) in self.sheets.iter().enumerate() {
            let (x, y) = sheet_at(i);
            blit(&mut image, sheet, x, y)?;
        }
        for (i, portrait) in self.row.iter().enumerate() {
            let (x, y) = face_at(i);
            blit(&mut image, portrait, x, y)?;
        }
        // Rectangles were recorded as if every sheet and portrait sat in
        // one long strip.
        let rects = self
            .rects
            .into_iter()
            .map(|[x, y, w, h]| {
                if y == u32::MAX {
                    let (fx, fy) = face_at((x / self.row_size) as usize);
                    [fx, fy, w, h]
                } else {
                    let (sx, sy) = sheet_at((x / size) as usize);
                    [sx + x % size, sy + y, w, h]
                }
            })
            .collect();
        Ok(Atlas {
            image,
            rects,
            names: self.names,
            frames: self.frames,
            animations: self.animations,
        })
    }
}

impl Atlas {
    /// The frame called `name`.
    pub fn frame(&self, name: &str) -> Result<Frame> {
        self.names
            .iter()
            .position(|n| n == name)
            .map(|i| self.frames[i])
            .with_context(|| format!("atlas: no frame {name}"))
    }

    /// The animation called `name`.
    pub fn animation(&self, name: &str) -> Result<Animation> {
        let a = self
            .animations
            .get(name)
            .with_context(|| format!("atlas: no animation {name}"))?;
        let frames = a["frames"]
            .as_array()
            .with_context(|| format!("atlas: {name}.frames"))?
            .iter()
            .map(|n| self.frame(n.as_str().unwrap_or_default()))
            .collect::<Result<Vec<_>>>()?;
        ensure!(!frames.is_empty(), "atlas: {name} has no frames");
        Ok(Animation {
            frames,
            ticks_per_frame: a["ticks_per_frame"]
                .as_u64()
                .with_context(|| format!("atlas: {name}.ticks_per_frame"))?
                as u32,
            looping: a["loop"].as_bool().unwrap_or(true),
        })
    }

    /// Every frame name, in index order.
    pub fn names(&self) -> &[String] {
        &self.names
    }
}

/// Copy `image` into `atlas` with its top-left corner at `(x, y)`.
fn blit(atlas: &mut Image, image: &Image, x: u32, y: u32) -> Result<()> {
    ensure!(
        x + image.width <= atlas.width && y + image.height <= atlas.height,
        "image does not fit in the atlas"
    );
    let row = (image.width * 4) as usize;
    for r in 0..image.height as usize {
        let dst = ((y as usize + r) * atlas.width as usize + x as usize) * 4;
        atlas.rgba[dst..dst + row].copy_from_slice(&image.rgba[r * row..(r + 1) * row]);
    }
    Ok(())
}

/// Shrink an image to `size` × `size` by averaging each output pixel's
/// footprint, weighted by alpha so transparent pixels don't darken edges.
/// Source pixels with alpha below `alpha_floor` count as empty.
pub fn downscale(image: &Image, size: u32, alpha_floor: u8) -> Image {
    let mut out = Image::transparent(size, size);
    let (sw, sh) = (image.width as f64, image.height as f64);
    for oy in 0..size {
        let (y0, y1) = (
            (oy as f64 * sh / size as f64) as u32,
            (((oy + 1) as f64 * sh / size as f64).ceil() as u32).min(image.height),
        );
        for ox in 0..size {
            let (x0, x1) = (
                (ox as f64 * sw / size as f64) as u32,
                (((ox + 1) as f64 * sw / size as f64).ceil() as u32).min(image.width),
            );
            let (mut r, mut g, mut b, mut a, mut n) = (0u64, 0u64, 0u64, 0u64, 0u64);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * image.width + x) * 4) as usize;
                    let px = &image.rgba[i..i + 4];
                    n += 1;
                    if px[3] < alpha_floor {
                        continue;
                    }
                    let w = px[3] as u64;
                    r += px[0] as u64 * w;
                    g += px[1] as u64 * w;
                    b += px[2] as u64 * w;
                    a += w;
                }
            }
            if a == 0 {
                continue;
            }
            let o = ((oy * size + ox) * 4) as usize;
            out.rgba[o..o + 4].copy_from_slice(&[
                (r / a) as u8,
                (g / a) as u8,
                (b / a) as u8,
                (a / n.max(1)) as u8,
            ]);
        }
    }
    out
}

/// Resize an image to `size` × `size` by taking the source pixel under
/// the centre of each output pixel. Keeps pixel art crisp.
pub fn resize_nearest(image: &Image, size: u32) -> Image {
    let mut out = Image::transparent(size, size);
    for oy in 0..size {
        let sy = ((2 * oy + 1) as u64 * image.height as u64 / (2 * size as u64)) as u32;
        for ox in 0..size {
            let sx = ((2 * ox + 1) as u64 * image.width as u64 / (2 * size as u64)) as u32;
            let i = ((sy * image.width + sx) * 4) as usize;
            let o = ((oy * size + ox) * 4) as usize;
            out.rgba[o..o + 4].copy_from_slice(&image.rgba[i..i + 4]);
        }
    }
    out
}

/// The lowest row with a mostly opaque pixel.
fn lowest_opaque_row(image: &Image) -> Option<u32> {
    (0..image.height).rev().find(|&y| {
        (0..image.width).any(|x| image.rgba[((y * image.width + x) * 4 + 3) as usize] > 128)
    })
}

/// Decode a PNG into 8-bit RGBA with straight alpha (backdrops, sheets).
pub fn decode_png(bytes: &[u8]) -> Result<Image> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().context("image too large")?];
    let info = reader.next_frame(&mut buf)?;
    let pixels = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => pixels.to_vec(),
        png::ColorType::Rgb => pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[r, g, b]| [r, g, b, 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[g, a]| [g, g, g, a])
            .collect(),
        png::ColorType::Grayscale => pixels.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        other => bail!("unsupported PNG colour type {other:?}"),
    };
    Ok(Image {
        width: info.width,
        height: info.height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const JSON: &str = r#"{
        "size": [8, 8],
        "frames": {
            "a": { "x": 0, "y": 0, "w": 4, "h": 4, "pivot": [2, 2], "radius": 1.5 },
            "b": { "x": 4, "y": 0, "w": 4, "h": 4, "pivot": [2, 3], "radius": 0 }
        },
        "animations": { "spin": { "frames": ["a", "b"], "ticks_per_frame": 3, "loop": false } }
    }"#;

    fn sheet(colour: [u8; 4]) -> Image {
        let mut image = Image::transparent(8, 8);
        for px in image.rgba.as_chunks_mut::<4>().0 {
            *px = colour;
        }
        image
    }

    fn portrait_png() -> Vec<u8> {
        // 4 × 4, opaque in the top three rows only.
        let mut rgba = vec![0u8; 4 * 4 * 4];
        for px in rgba.as_chunks_mut::<4>().0.iter_mut().take(12) {
            *px = [9, 9, 9, 255];
        }
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, 4, 4);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba)
            .unwrap();
        out
    }

    #[test]
    fn sheets_sit_side_by_side_with_portraits_beneath() {
        let mut b = AtlasBuilder::new(8);
        b.add_sheet_image("one", sheet([1, 0, 0, 255]), JSON)
            .unwrap();
        let second = JSON.replace("\"a\"", "\"c\"").replace("\"b\"", "\"d\"");
        let second = second.replace("\"spin\"", "\"turn\"");
        b.add_sheet_image("two", sheet([2, 0, 0, 255]), &second)
            .unwrap();
        let p = b.add_portrait("face", &portrait_png(), 4).unwrap();
        let atlas = b.finish().unwrap();

        assert_eq!((atlas.image.width, atlas.image.height), (16, 12));
        let c = atlas.frame("c").unwrap();
        assert_eq!(atlas.rects[c.index as usize], [8, 0, 4, 4]);
        assert_eq!(atlas.rects[p.index as usize], [0, 8, 4, 4]);
        assert_eq!(p.pivot, [2.0, 3.0], "pivoted at its feet");
        assert_eq!(
            atlas.image.rgba[(8 * 4) as usize],
            2,
            "second sheet at x = 8"
        );

        let a = atlas.frame("a").unwrap();
        assert_eq!(a.radius, Some(1.5));
        assert_eq!(atlas.frame("b").unwrap().radius, None, "0 is decoration");
        let spin = atlas.animation("spin").unwrap();
        assert_eq!(spin.duration(), 6);
        assert_eq!(spin.at(4).unwrap().index, 1);
        assert!(spin.at(6).is_none());
    }

    #[test]
    fn mistakes_are_reported() {
        let mut b = AtlasBuilder::new(8);
        assert!(
            b.add_sheet_image("big", Image::transparent(16, 16), JSON)
                .is_err()
        );
        b.add_sheet_image("one", sheet([0; 4]), JSON).unwrap();
        assert!(
            b.add_sheet_image("again", sheet([0; 4]), JSON).is_err(),
            "duplicate frame names"
        );
        let atlas = b.finish().unwrap();
        assert!(atlas.frame("missing").is_err());
        assert!(atlas.animation("missing").is_err());
    }

    #[test]
    fn downscaling_ignores_faint_haze_and_keeps_opaque_colour() {
        let mut img = Image::transparent(4, 4);
        for px in img.rgba.as_chunks_mut::<4>().0 {
            *px = [200, 200, 200, 3]; // haze
        }
        img.rgba[0..4].copy_from_slice(&[10, 20, 30, 255]);
        let small = downscale(&img, 2, PORTRAIT_ALPHA_FLOOR);
        assert_eq!(&small.rgba[0..3], &[10, 20, 30]);
        assert_eq!(small.rgba[4 + 3], 0, "haze-only pixel must be empty");
    }

    fn solid_png(side: u32) -> Vec<u8> {
        let mut rgba = vec![0u8; (4 * side * side) as usize];
        for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            // A checkerboard, so smoothing would blur it to grey.
            let on = (i as u32 % side + i as u32 / side).is_multiple_of(2);
            *px = if on {
                [255, 255, 255, 255]
            } else {
                [0, 0, 0, 255]
            };
        }
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, side, side);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(&rgba)
            .unwrap();
        out
    }

    #[test]
    fn large_sprites_take_blocks_of_cells_and_sheets_wrap_into_rows() {
        let region = |name: &str, pixels, filter| SpriteRegion {
            name: name.into(),
            rect: [0, 0, 8, 8],
            pixels,
            filter,
        };
        let mut b = AtlasBuilder::default();
        let png = solid_png(8);
        b.add_regions("small", &png, &[region("a", 32, Filter::Smooth)])
            .unwrap();
        // 192 pixels take 3 × 3 cells beside the first one.
        b.add_regions("big", &png, &[region("big", 192, Filter::Nearest)])
            .unwrap();
        b.add_regions("small", &png, &[region("b", 32, Filter::Smooth)])
            .unwrap();
        // Four 256-pixel sprites fill a sheet each from here on.
        let huge: Vec<_> = (0..20)
            .map(|i| region(&format!("h{i}"), 256, Filter::Nearest))
            .collect();
        b.add_regions("huge", &png, &huge).unwrap();
        let atlas = b.finish().unwrap();
        let rect = |name: &str| atlas.rects[atlas.frame(name).unwrap().index as usize];
        assert_eq!(rect("a"), [0, 0, 32, 32]);
        assert_eq!(rect("big"), [64, 0, 192, 192]);
        assert_eq!(rect("b"), [256, 0, 32, 32]);
        // Twenty 256-pixel sprites: four in the first sheet's free corner
        // rows, then four per sheet, wrapping after four sheets.
        assert!(atlas.image.width <= MAX_ATLAS_WIDTH);
        assert!(atlas.image.height > 512);
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..20 {
            let [x, y, w, h] = rect(&format!("h{i}"));
            assert!(x + w <= atlas.image.width && y + h <= atlas.image.height);
            assert!(seen.insert((x, y)), "no two sprites share a block");
        }
        // Nearest keeps a hard checkerboard; one texel is pure white or black.
        let [x, y, ..] = rect("big");
        let i = ((y * atlas.image.width + x) * 4) as usize;
        assert!(matches!(atlas.image.rgba[i], 0 | 255));
        let too_many: Vec<_> = (0..80)
            .map(|i| region(&format!("x{i}"), 256, Filter::Smooth))
            .collect();
        let mut b = AtlasBuilder::default();
        b.add_regions("many", &png, &too_many).unwrap();
        assert!(b.finish().is_err(), "past 2048 × 2048");
    }

    #[test]
    fn portraits_wrap_into_rows() {
        let mut b = AtlasBuilder::new(8);
        for i in 0..9 {
            b.add_portrait(&format!("p{i}"), &portrait_png(), 256)
                .unwrap();
        }
        let atlas = b.finish().unwrap();
        assert_eq!((atlas.image.width, atlas.image.height), (2048, 512));
        let p8 = atlas.frame("p8").unwrap();
        assert_eq!(atlas.rects[p8.index as usize], [0, 256, 256, 256]);
    }
}
