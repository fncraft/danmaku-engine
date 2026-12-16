// Derivatives (`fwidth`, for antialiased edges) are taken inside the
// per-shape `switch` in sprites.wgsl. The shape is constant across each
// sprite's quad, so they are well defined, but browsers' WGSL compilers
// reject them under strict uniformity analysis unless this is relaxed.
// Directives must come first, so this file is prepended to every shader.
diagnostic(off, derivative_uniformity);

// Shared declarations, prepended to every shader module.

struct Globals {
    // Logical playfield size in units (e.g. 720 x 960).
    playfield_size: vec2<f32>,
    // Seconds of presentation time; cosmetic only.
    time: f32,
    // Bit 0: the surface is not sRGB, so encode manually.
    flags: u32,
    // 0 = ordinary night water, 1 = fully transformed into marbled ink.
    background_shift: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;

// Sampled image (the sprite atlas, or the backdrop for the background pass),
// with the atlas frame table: [x, y, width, height] in texture pixels.
@group(1) @binding(0) var image_texture: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;
@group(1) @binding(2) var<uniform> atlas_frames: array<vec4<f32>, 128>;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(c, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

// Final output: premultiplied alpha, encoded for the surface.
fn output(rgb_linear: vec3<f32>, alpha: f32) -> vec4<f32> {
    var rgb = rgb_linear;
    if ((globals.flags & 1u) != 0u) {
        rgb = linear_to_srgb(rgb);
    }
    return vec4<f32>(rgb * alpha, alpha);
}

// Playfield units (origin top-left, y down) to clip space.
fn playfield_to_clip(p: vec2<f32>) -> vec4<f32> {
    let ndc = p / globals.playfield_size * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0);
    return vec4<f32>(ndc, 0.0, 1.0);
}
