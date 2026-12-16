// The playfield backdrop: a painted image when the application supplies one
// (with a 20 % navy veil so projectiles stay readable), otherwise a simple
// procedural night-time sea. Either can turn to marbled ink.

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    // Playfield coordinates normalised to [0, 1].
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VsOut {
    // One oversized triangle covering the viewport.
    let uv = vec2<f32>(f32((index << 1u) & 2u), f32(index & 2u));
    var out: VsOut;
    out.clip = vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0);
    out.uv = uv;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let sky_top = srgb_to_linear(vec3<f32>(0.04, 0.05, 0.13));
    let horizon = srgb_to_linear(vec3<f32>(0.10, 0.08, 0.22));
    let water = srgb_to_linear(vec3<f32>(0.02, 0.07, 0.11));

    let y = in.uv.y;
    var colour = mix(sky_top, horizon, smoothstep(0.0, 0.42, y));
    let sea = smoothstep(0.40, 0.46, y);

    // Slow horizontal swells, compressed toward the horizon.
    let depth = max(y - 0.42, 0.0);
    let phase = in.uv.x * 6.0 + globals.time * 0.35;
    let swell = sin(phase + depth * 90.0 - globals.time * 0.8) * 0.5 + 0.5;
    let moon_path = exp(-pow((in.uv.x - 0.62) * 7.0, 2.0));
    let glint = swell * moon_path * smoothstep(0.0, 0.5, depth) * 0.10;

    colour = mix(colour, water + vec3<f32>(glint * 0.9, glint * 0.85, glint * 1.2), sea);

    if ((globals.flags & 2u) != 0u) {
        let navy = srgb_to_linear(vec3<f32>(0.04, 0.06, 0.18));
        if ((globals.flags & 4u) != 0u) {
            // Overlap the last sixth of the painting with the top sixth.
            let v = fract(in.uv.y * 0.8 - globals.time * 0.036) * (5.0 / 6.0);
            let near = textureSampleLevel(image_texture, image_sampler, vec2<f32>(in.uv.x, v), 0.0).rgb;
            let far = textureSampleLevel(image_texture, image_sampler, vec2<f32>(in.uv.x, v + 5.0/6.0), 0.0).rgb;
            let paint = mix(far, near, smoothstep(0.0, 1.0/6.0, v));
            colour = mix(paint, navy, 0.66);
        } else {
            colour = mix(textureSampleLevel(image_texture, image_sampler, in.uv, 0.0).rgb, navy, 0.20);
        }
    }

    // Supernatural sequences turn the water into marbled paper:
    // domain-warped stripes in ink blue, ochre and rose.
    let k = globals.background_shift;
    if (k > 0.0) {
        let q = in.uv * vec2<f32>(3.0, 4.0);
        let warp = sin(q.y * 3.1 + globals.time * 0.7 + sin(q.x * 2.3 - globals.time * 0.5) * 1.8);
        let swirl = sin((q.x + warp * 0.9) * 5.0 + sin(q.y * 1.7 + globals.time * 0.3) * 2.5);
        let ink = srgb_to_linear(vec3<f32>(0.08, 0.10, 0.30));
        let ochre = srgb_to_linear(vec3<f32>(0.55, 0.38, 0.12));
        let rose = srgb_to_linear(vec3<f32>(0.42, 0.16, 0.26));
        var marbled = mix(ink, ochre, smoothstep(-0.2, 0.9, swirl));
        marbled = mix(marbled, rose, smoothstep(0.55, 1.0, warp) * 0.6);
        // Keep it dark enough that projectiles stay readable.
        colour = mix(colour, marbled * 0.14, k);
    }
    return output(colour, 1.0);
}
