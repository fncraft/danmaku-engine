//! Lazy PNG loader, egui texture cache, and frame UV slicer for live asset
//! previews in both the Sprite Slicer and the 120 Hz simulation viewport.

use crate::model::{BackgroundAsset, SpriteAsset};
use egui::{ColorImage, Context, Pos2, Rect, TextureHandle, TextureOptions};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub struct CachedTexture {
    pub handle: TextureHandle,
    pub size: [u32; 2],
}

#[derive(Default)]
pub struct AssetCache {
    pub project_dir: Option<PathBuf>,
    textures: BTreeMap<(String, bool), Option<CachedTexture>>,
    pub discovered_pngs: Vec<String>,
    pub discovered_audio: Vec<String>,
}

impl AssetCache {
    pub fn set_project_dir(&mut self, dir: Option<PathBuf>) {
        if self.project_dir == dir {
            return;
        }
        self.project_dir = dir;
        self.textures.clear();
        self.rescan_files();
    }

    pub fn clear_textures(&mut self) {
        self.textures.clear();
        self.rescan_files();
    }

    pub fn rescan_files(&mut self) {
        self.discovered_pngs.clear();
        self.discovered_audio.clear();
        let Some(root) = self.project_dir.clone() else {
            return;
        };
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if let Some(name) = path.file_name().and_then(|s| s.to_str())
                        && !name.starts_with('.')
                        && name != "target"
                    {
                        stack.push(path);
                    }
                } else if let Ok(rel) = path.strip_prefix(&root) {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    let lower = rel_str.to_ascii_lowercase();
                    if lower.ends_with(".png") {
                        self.discovered_pngs.push(rel_str);
                    } else if lower.ends_with(".ogg") || lower.ends_with(".wav") {
                        self.discovered_audio.push(rel_str);
                    }
                }
            }
        }
        self.discovered_pngs.sort();
        self.discovered_audio.sort();
    }

    /// Read PNG dimensions from disk without needing an `egui::Context` (used by compiler/tests).
    pub fn png_dimensions(project_dir: Option<&Path>, rel_file: &str) -> Option<[u32; 2]> {
        let root = project_dir?;
        let path = root.join(rel_file);
        let bytes = std::fs::read(path).ok()?;
        let img = danmaku_app::decode_png(&bytes).ok()?;
        Some([img.width, img.height])
    }

    /// Lazily load and upload a PNG texture relative to `project_dir`.
    pub fn get_texture(
        &mut self,
        ctx: &Context,
        rel_file: &str,
        nearest: bool,
    ) -> Option<&CachedTexture> {
        if rel_file.trim().is_empty() {
            return None;
        }
        let key = (rel_file.to_owned(), nearest);
        if !self.textures.contains_key(&key) {
            let loaded = self.load_texture(ctx, rel_file, nearest);
            self.textures.insert(key.clone(), loaded);
        }
        self.textures.get(&key).and_then(|opt| opt.as_ref())
    }

    fn load_texture(
        &self,
        ctx: &Context,
        rel_file: &str,
        nearest: bool,
    ) -> Option<CachedTexture> {
        let root = self.project_dir.as_ref()?;
        let path = root.join(rel_file);
        let bytes = std::fs::read(&path).ok()?;
        let decoded = danmaku_app::decode_png(&bytes).ok()?;
        let color_img = ColorImage::from_rgba_unmultiplied(
            [decoded.width as usize, decoded.height as usize],
            &decoded.rgba,
        );
        let opts = if nearest {
            TextureOptions::NEAREST
        } else {
            TextureOptions::LINEAR
        };
        let handle = ctx.load_texture(format!("asset:{rel_file}:{nearest}"), color_img, opts);
        Some(CachedTexture {
            handle,
            size: [decoded.width, decoded.height],
        })
    }

    /// Compute the pixel rectangle `[x, y, w, h]` for frame `frame_idx` of a [`SpriteAsset`].
    pub fn frame_rect_px(sprite: &SpriteAsset, img_size: [u32; 2], frame_idx: usize) -> [f32; 4] {
        let [w, h] = img_size;
        if !sprite.frame_rects.is_empty() {
            let r = sprite.frame_rects[frame_idx % sprite.frame_rects.len()];
            return [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
        }
        if let Some(r) = sprite.custom_rect {
            return [r[0] as f32, r[1] as f32, r[2] as f32, r[3] as f32];
        }
        let frames = sprite.frames.max(1) as u32;
        let rows = sprite.rows.max(1) as u32;
        let row = sprite.row.clamp(1, sprite.rows.max(1)) as u32 - 1;
        let fw = (w / frames).max(1);
        let fh = (h / rows).max(1);
        let col = (frame_idx as u32) % frames;
        [(col * fw) as f32, (row * fh) as f32, fw as f32, fh as f32]
    }

    /// Resolve a [`SpriteAsset`] at simulation `tick` into `(TextureId, UV Rect)`.
    pub fn resolve_sprite(
        &mut self,
        ctx: &Context,
        sprite: &SpriteAsset,
        tick: u64,
    ) -> Option<(egui::TextureId, Rect)> {
        let tex = self.get_texture(ctx, &sprite.file, sprite.pixel_art)?;
        let count = if !sprite.frame_rects.is_empty() {
            sprite.frame_rects.len()
        } else {
            usize::from(sprite.frames.max(1))
        };
        let ticks = u64::from(sprite.ticks.max(1));
        let frame_idx = if count > 1 {
            ((tick / ticks) as usize) % count
        } else {
            0
        };
        let [x, y, fw, fh] = Self::frame_rect_px(sprite, tex.size, frame_idx);
        let iw = tex.size[0].max(1) as f32;
        let ih = tex.size[1].max(1) as f32;
        let uv = Rect::from_min_max(
            Pos2::new(x / iw, y / ih),
            Pos2::new((x + fw) / iw, (y + fh) / ih),
        );
        Some((tex.handle.id(), uv))
    }

    /// Resolve a stage [`BackgroundAsset`] into `(TextureId, UV Rect for its column)`.
    pub fn resolve_background(
        &mut self,
        ctx: &Context,
        bg: &BackgroundAsset,
    ) -> Option<(egui::TextureId, Rect)> {
        let tex = self.get_texture(ctx, &bg.file, false)?;
        let cols = bg.columns.max(1) as f32;
        let col = (bg.column.clamp(1, bg.columns.max(1)) - 1) as f32;
        let uv = Rect::from_min_max(Pos2::new(col / cols, 0.0), Pos2::new((col + 1.0) / cols, 1.0));
        Some((tex.handle.id(), uv))
    }
}
