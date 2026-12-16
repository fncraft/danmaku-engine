//! Frame composition.

use crate::capture::{Capture, CaptureRequest};
use crate::gpu::GpuContext;
use crate::sprites::SpriteInstance;
use crate::texture::{self, FrameTable, Image, MAX_ATLAS_FRAMES};
use crate::viewport::Viewport;
use bytemuck::{Pod, Zeroable};

const COMMON_WGSL: &str = include_str!("shaders/common.wgsl");

/// Per-frame uniform block; mirrors `Globals` in `common.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Globals {
    playfield_size: [f32; 2],
    time: f32,
    flags: u32,
    background_shift: f32,
    _pad: [f32; 3],
}

const FLAG_ENCODE_SRGB: u32 = 1;
/// The background samples the backdrop image instead of the procedural sky.
const FLAG_BACKGROUND_IMAGE: u32 = 2;

/// Everything the renderer needs to draw one frame.
pub struct FrameDesc<'a> {
    /// Size of the virtual composition canvas (e.g. 1280 × 720). The canvas
    /// is letterboxed into the window; interface sprites use its units.
    pub canvas_size: [f32; 2],
    /// Where the playfield sits on the canvas: `[x, y, width, height]`.
    pub playfield_rect: [f32; 4],
    /// Logical playfield size in units.
    pub playfield_size: [f32; 2],
    /// Presentation time in seconds (cosmetic animation only).
    pub time: f32,
    /// 0..1: how far the background has transformed (cosmetic effect
    /// intensity chosen by the application).
    pub background_shift: f32,
    /// Colour of the area outside the playfield, in sRGB.
    pub panel_colour: [f32; 3],
    /// Backdrop image to draw instead of the procedural sky.
    pub backdrop: Option<Backdrop>,
    /// Playfield sprites in back-to-front order (playfield units).
    pub sprites: &'a [SpriteInstance],
    /// Interface sprites drawn over everything (canvas units).
    pub ui: &'a [SpriteInstance],
}

/// A backdrop image registered with [`Renderer::add_backdrop`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Backdrop(usize, bool);

impl Backdrop {
    /// Pan a vertical landscape down the playfield, blending across the seam.
    pub fn scrolling(self) -> Self {
        Self(self.0, true)
    }
}

/// Initial instance buffer size; it doubles on demand.
const INITIAL_INSTANCE_CAPACITY: usize = 4096;

pub struct Renderer {
    pub gpu: GpuContext,
    globals_buffer: wgpu::Buffer,
    globals_bind_group: wgpu::BindGroup,
    ui_globals_buffer: wgpu::Buffer,
    ui_globals_bind_group: wgpu::BindGroup,
    background: wgpu::RenderPipeline,
    sprites: wgpu::RenderPipeline,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    capture: Option<CaptureRequest>,
    texture_layout: wgpu::BindGroupLayout,
    nearest: wgpu::Sampler,
    linear: wgpu::Sampler,
    frames_buffer: wgpu::Buffer,
    atlas_bind_group: wgpu::BindGroup,
    backdrops: Vec<wgpu::BindGroup>,
    sky_bind_group: wgpu::BindGroup,
}

/// Compile a shader with the shared declarations prepended.
fn shader_module(device: &wgpu::Device, label: &str, source: &str) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(format!("{COMMON_WGSL}\n{source}").into()),
    })
}

impl Renderer {
    pub fn new(gpu: GpuContext) -> Self {
        let device = &gpu.device;

        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });
        let ui_globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ui_globals_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: ui_globals_buffer.as_entire_binding(),
            }],
        });
        let texture_layout = texture::layout(device);
        let nearest = texture::sampler(device, wgpu::FilterMode::Nearest);
        let linear = texture::sampler(device, wgpu::FilterMode::Linear);
        let frames_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("atlas frames"),
            size: std::mem::size_of::<FrameTable>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let placeholder =
            texture::upload(device, &gpu.queue, "placeholder", &Image::transparent(1, 1));
        let atlas_bind_group = texture::bind_group(
            device,
            &texture_layout,
            "atlas",
            &placeholder,
            &nearest,
            &frames_buffer,
        );
        let sky_bind_group = texture::bind_group(
            device,
            &texture_layout,
            "sky",
            &placeholder,
            &linear,
            &frames_buffer,
        );
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("standard layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&texture_layout)],
            immediate_size: 0,
        });

        let background = {
            let module = shader_module(
                device,
                "background",
                include_str!("shaders/background.wgsl"),
            );
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("background"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: gpu.config.format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let sprites = {
            let module = shader_module(device, "sprites", include_str!("shaders/sprites.wgsl"));
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("sprites"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(SpriteInstance::layout())],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: gpu.config.format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let instance_buffer = create_instance_buffer(device, INITIAL_INSTANCE_CAPACITY);

        Renderer {
            gpu,
            globals_buffer,
            globals_bind_group,
            ui_globals_buffer,
            ui_globals_bind_group,
            background,
            sprites,
            instance_buffer,
            instance_capacity: INITIAL_INSTANCE_CAPACITY,
            capture: None,
            texture_layout,
            nearest,
            linear,
            frames_buffer,
            atlas_bind_group,
            backdrops: Vec::new(),
            sky_bind_group,
        }
    }

    /// Use `image` as the sprite atlas, sampled with nearest filtering.
    /// `frames` lists `[x, y, width, height]` rectangles in atlas pixels;
    /// [`SpriteInstance::image`] refers to them by index.
    pub fn set_atlas(&mut self, image: &Image, frames: &[[u32; 4]]) {
        assert!(
            frames.len() <= MAX_ATLAS_FRAMES,
            "at most {MAX_ATLAS_FRAMES} atlas frames"
        );
        let mut table: FrameTable = [[0.0; 4]; MAX_ATLAS_FRAMES];
        for (slot, rect) in table.iter_mut().zip(frames) {
            *slot = rect.map(|v| v as f32);
        }
        let gpu = &self.gpu;
        gpu.queue
            .write_buffer(&self.frames_buffer, 0, bytemuck::cast_slice(&table));
        let view = texture::upload(&gpu.device, &gpu.queue, "atlas", image);
        self.atlas_bind_group = texture::bind_group(
            &gpu.device,
            &self.texture_layout,
            "atlas",
            &view,
            &self.nearest,
            &self.frames_buffer,
        );
    }

    /// Register a backdrop image. A frame naming it stretches it across
    /// its viewport (the playfield, or the whole canvas in menus) with
    /// linear filtering, under a 20 % navy veil.
    pub fn add_backdrop(&mut self, image: &Image) -> Backdrop {
        let gpu = &self.gpu;
        let view = texture::upload(&gpu.device, &gpu.queue, "backdrop", image);
        self.backdrops.push(texture::bind_group(
            &gpu.device,
            &self.texture_layout,
            "backdrop",
            &view,
            &self.linear,
            &self.frames_buffer,
        ));
        Backdrop(self.backdrops.len() - 1, false)
    }

    /// Release the current set on a content reload. Old handles become invalid.
    pub fn clear_backdrops(&mut self) {
        self.backdrops.clear();
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.gpu.resize(width, height);
    }

    /// Copy the next presented frame back to the CPU. Collect it with
    /// [`take_capture`](Self::take_capture) after the next `render`.
    pub fn request_capture(&mut self) {
        self.capture = Some(CaptureRequest::Pending);
    }

    /// The captured frame, once available.
    pub fn take_capture(&mut self) -> Option<Capture> {
        match self.capture.take() {
            Some(CaptureRequest::Done(capture)) => Some(capture),
            other => {
                self.capture = other;
                None
            }
        }
    }

    /// Grow the instance buffer (by doubling) to hold `count` sprites.
    fn reserve_instances(&mut self, count: usize) {
        if count <= self.instance_capacity {
            return;
        }
        let capacity = count.next_power_of_two();
        log::debug!("growing sprite instance buffer to {capacity}");
        self.instance_buffer = create_instance_buffer(&self.gpu.device, capacity);
        self.instance_capacity = capacity;
    }

    /// Draw and present one frame. Transient surface problems skip the frame.
    pub fn render(&mut self, frame: &FrameDesc) {
        let surface_texture = match self.gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                // Draw this frame, then reconfigure for the next one.
                let (w, h) = self.gpu.size();
                self.draw(frame, t);
                self.gpu.resize(w, h);
                return;
            }
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                let (w, h) = self.gpu.size();
                self.gpu.resize(w, h);
                return;
            }
            other => {
                log::debug!("skipping frame: {other:?}");
                return;
            }
        };
        self.draw(frame, surface_texture);
    }

    fn draw(&mut self, frame: &FrameDesc, surface_texture: wgpu::SurfaceTexture) {
        let (n_play, n_ui) = (frame.sprites.len(), frame.ui.len());
        self.reserve_instances(n_play + n_ui);
        let gpu = &self.gpu;
        let stride = std::mem::size_of::<SpriteInstance>() as u64;
        if n_play > 0 {
            gpu.queue.write_buffer(
                &self.instance_buffer,
                0,
                bytemuck::cast_slice(frame.sprites),
            );
        }
        if n_ui > 0 {
            gpu.queue.write_buffer(
                &self.instance_buffer,
                n_play as u64 * stride,
                bytemuck::cast_slice(frame.ui),
            );
        }
        let flags = if gpu.surface_is_srgb {
            0
        } else {
            FLAG_ENCODE_SRGB
        };
        let ui_globals = Globals {
            playfield_size: frame.canvas_size,
            time: frame.time,
            flags,
            background_shift: 0.0,
            _pad: [0.0; 3],
        };
        gpu.queue
            .write_buffer(&self.ui_globals_buffer, 0, bytemuck::bytes_of(&ui_globals));
        let globals = Globals {
            playfield_size: frame.playfield_size,
            time: frame.time,
            flags: if let Some(Backdrop(_, scroll)) = frame.backdrop {
                flags | FLAG_BACKGROUND_IMAGE | if scroll { 4 } else { 0 }
            } else {
                flags
            },
            background_shift: frame.background_shift,
            _pad: [0.0; 3],
        };
        gpu.queue
            .write_buffer(&self.globals_buffer, 0, bytemuck::bytes_of(&globals));

        let view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame"),
            });

        let panel = panel_clear_colour(frame.panel_colour, gpu.surface_is_srgb);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(panel),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            let canvas = Viewport::fit(gpu.size(), frame.canvas_size);
            let vp = canvas.sub_rect(frame.canvas_size, frame.playfield_rect);
            pass.set_viewport(vp.x, vp.y, vp.width, vp.height, 0.0, 1.0);
            pass.set_bind_group(0, &self.globals_bind_group, &[]);

            pass.set_pipeline(&self.background);
            let backdrop = frame.backdrop.map(|Backdrop(i, _)| &self.backdrops[i]);
            pass.set_bind_group(1, backdrop.unwrap_or(&self.sky_bind_group), &[]);
            pass.draw(0..3, 0..1);

            pass.set_pipeline(&self.sprites);
            pass.set_bind_group(1, &self.atlas_bind_group, &[]);
            pass.set_vertex_buffer(0, self.instance_buffer.slice(..));
            if n_play > 0 {
                pass.draw(0..6, 0..n_play as u32);
            }
            if n_ui > 0 {
                pass.set_viewport(canvas.x, canvas.y, canvas.width, canvas.height, 0.0, 1.0);
                pass.set_bind_group(0, &self.ui_globals_bind_group, &[]);
                pass.draw(0..6, n_play as u32..(n_play + n_ui) as u32);
            }
        }

        let readback = match self.capture {
            Some(CaptureRequest::Pending) => {
                crate::capture::encode_copy(gpu, &mut encoder, &surface_texture.texture)
            }
            _ => None,
        };

        gpu.queue.submit([encoder.finish()]);
        if let Some(readback) = readback {
            match readback.finish(gpu) {
                Some(capture) => self.capture = Some(CaptureRequest::Done(capture)),
                None => {
                    log::warn!("frame capture failed");
                    self.capture = None;
                }
            }
        }
        gpu.queue.present(surface_texture);
    }
}

fn create_instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("sprite instances"),
        size: (capacity * std::mem::size_of::<SpriteInstance>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

/// Clear colours bypass the shader, so convert sRGB → linear ourselves when
/// the surface will encode.
fn panel_clear_colour(srgb: [f32; 3], surface_is_srgb: bool) -> wgpu::Color {
    let convert = |c: f32| -> f64 {
        let c = c as f64;
        if !surface_is_srgb {
            c
        } else if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    wgpu::Color {
        r: convert(srgb[0]),
        g: convert(srgb[1]),
        b: convert(srgb[2]),
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::COMMON_WGSL;

    /// Parse and validate a shader exactly as the renderer assembles it.
    pub(crate) fn validate(name: &str, source: &str) {
        let full = format!("{COMMON_WGSL}\n{source}");
        let module = naga::front::wgsl::parse_str(&full)
            .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(&full)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("{name}: {e:?}"));
    }

    #[test]
    fn sprite_shader_is_valid() {
        validate("sprites", include_str!("shaders/sprites.wgsl"));
    }

    #[test]
    fn background_shader_is_valid() {
        validate("background", include_str!("shaders/background.wgsl"));
    }
}
