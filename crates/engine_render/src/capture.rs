//! Reading a presented frame back to the CPU.
//!
//! Used for screenshots and, later, golden-image tests (PLAN.md §18). The
//! swapchain is created with `COPY_SRC` when the surface supports it; if it
//! does not, captures quietly return nothing.

use crate::gpu::GpuContext;
use std::io::Write;
use std::path::Path;

/// An RGB8 image, top row first.
pub struct Capture {
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Capture {
    /// Write as a binary PPM (no image crate needed; `sips`/`convert` read it).
    pub fn write_ppm(&self, path: &Path) -> std::io::Result<()> {
        let mut file = std::io::BufWriter::new(std::fs::File::create(path)?);
        write!(file, "P6\n{} {}\n255\n", self.width, self.height)?;
        file.write_all(&self.rgb)?;
        file.flush()
    }
}

pub(crate) enum CaptureRequest {
    Pending,
    Done(Capture),
}

pub(crate) struct Readback {
    buffer: wgpu::Buffer,
    width: u32,
    height: u32,
    padded_row: u32,
    bgra: bool,
}

/// Record a copy of `texture` into a mappable buffer.
pub(crate) fn encode_copy(
    gpu: &GpuContext,
    encoder: &mut wgpu::CommandEncoder,
    texture: &wgpu::Texture,
) -> Option<Readback> {
    if !gpu.config.usage.contains(wgpu::TextureUsages::COPY_SRC) {
        return None;
    }
    let bgra = match gpu.config.format {
        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb => true,
        wgpu::TextureFormat::Rgba8Unorm | wgpu::TextureFormat::Rgba8UnormSrgb => false,
        other => {
            log::warn!("cannot capture surface format {other:?}");
            return None;
        }
    };
    let (width, height) = gpu.size();
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_row = (width * 4).div_ceil(align) * align;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("capture"),
        size: padded_row as u64 * height as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    Some(Readback {
        buffer,
        width,
        height,
        padded_row,
        bgra,
    })
}

impl Readback {
    /// Block until the copy is done and convert to RGB8.
    pub(crate) fn finish(self, gpu: &GpuContext) -> Option<Capture> {
        let slice = self.buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let data = slice.get_mapped_range().ok()?;
        let mut rgb = Vec::with_capacity((self.width * self.height * 3) as usize);
        for row in data
            .chunks(self.padded_row as usize)
            .take(self.height as usize)
        {
            for px in row[..(self.width * 4) as usize].as_chunks::<4>().0 {
                if self.bgra {
                    rgb.extend_from_slice(&[px[2], px[1], px[0]]);
                } else {
                    rgb.extend_from_slice(&px[..3]);
                }
            }
        }
        Some(Capture {
            width: self.width,
            height: self.height,
            rgb,
        })
    }
}
