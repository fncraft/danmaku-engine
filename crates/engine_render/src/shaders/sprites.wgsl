// Instanced procedural sprites: one quad per instance, shape chosen in the
// fragment shader. Used for projectiles, the player and the target.

struct Instance {
    @location(0) center: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) rotation: f32,
    @location(3) shape: u32,
    @location(4) colour: u32,
    @location(5) flags: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    // Local coordinates in [-1, 1] across the quad.
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) shape: u32,
    @location(2) colour: vec4<f32>,
    @location(3) @interpolate(flat) flags: u32,
    // Atlas texture coordinates (image sprites only).
    @location(4) uv: vec2<f32>,
    // Swept fraction for FLAG_SWEEP.
    @location(5) @interpolate(flat) sweep: f32,
};

const SHAPE_ORB: u32 = 0u;
const SHAPE_DIAMOND: u32 = 1u;
const SHAPE_PEARL: u32 = 2u;
const SHAPE_RING: u32 = 3u;
const SHAPE_HITBOX: u32 = 4u;
const SHAPE_SHOT: u32 = 5u;
const SHAPE_ROSETTE: u32 = 6u;
const SHAPE_RECT: u32 = 7u;
const SHAPE_CAT: u32 = 8u;
const SHAPE_TEA_GLASS: u32 = 9u;
const SHAPE_SEAGULL: u32 = 10u;
const SHAPE_BAG: u32 = 11u;
const SHAPE_FISH: u32 = 12u;
const SHAPE_CLOCK_HAND: u32 = 13u;
const SHAPE_IMAGE: u32 = 14u;

const FLAG_INACTIVE: u32 = 1u;
const FLAG_EMPHASIS: u32 = 2u;
const FLAG_FROZEN: u32 = 4u;
const FLAG_FLASH: u32 = 8u;
const FLAG_SWEEP: u32 = 16u;

@vertex
fn vs_main(@builtin(vertex_index) index: u32, inst: Instance) -> VsOut {
    // Two triangles: (0,1,2) (2,1,3) over corners (-1,-1) (1,-1) (-1,1) (1,1).
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let local = corners[index];
    // A sweep carries its fraction in `rotation` and is never rotated.
    let sweeping = (inst.flags & FLAG_SWEEP) != 0u;
    let angle = select(inst.rotation, 0.0, sweeping);
    let c = cos(angle);
    let s = sin(angle);
    let scaled = local * inst.half_size;
    let rotated = vec2<f32>(scaled.x * c - scaled.y * s, scaled.x * s + scaled.y * c);

    var out: VsOut;
    out.clip = playfield_to_clip(inst.center + rotated);
    out.local = local;
    // The high 16 bits carry an atlas frame index for image sprites.
    out.shape = inst.shape & 0xFFFFu;
    let rect = atlas_frames[min(inst.shape >> 16u, 127u)];
    let size = vec2<f32>(textureDimensions(image_texture));
    out.uv = (rect.xy + (local * 0.5 + 0.5) * rect.zw) / size;
    let rgba = unpack4x8unorm(inst.colour);
    out.colour = vec4<f32>(srgb_to_linear(rgba.rgb), rgba.a);
    out.flags = inst.flags;
    out.sweep = select(1.0, inst.rotation, sweeping);
    return out;
}

// Coverage of the region `d <= edge`, antialiased over one pixel.
fn fill(d: f32, edge: f32) -> f32 {
    let w = max(fwidth(d), 1e-4);
    return clamp((edge - d) / w + 0.5, 0.0, 1.0);
}

// Typical bullet shading: bright core, saturated body, dark outline that
// keeps projectiles readable over any background (PLAN.md §2).
fn ornament(d: f32, colour: vec3<f32>) -> vec4<f32> {
    let body = fill(d, 1.0);
    let inner = fill(d, 0.78);
    let core = fill(d, 0.38);
    let outline = vec3<f32>(0.02, 0.01, 0.04);
    var rgb = mix(outline, colour, inner);
    rgb = mix(rgb, mix(colour, vec3<f32>(1.0), 0.75), core);
    return vec4<f32>(rgb, body);
}

// Inactive projectiles keep their silhouette as a translucent outline so the
// geometry of the attack stays readable (PLAN.md §4). Emphasised ones (about
// to become dangerous) get a thicker, brighter outline.
fn inactive_outline(d: f32, colour: vec3<f32>, emphasis: bool) -> vec4<f32> {
    let width = select(0.10, 0.18, emphasis);
    let strength = select(0.40, 0.95, emphasis);
    let band = fill(abs(d - 0.86), width);
    return vec4<f32>(colour, band * strength);
}

// Fish: an elliptical body along +x with a forked tail behind it.
fn fish_distance(p: vec2<f32>) -> f32 {
    let body = length((p - vec2<f32>(0.12, 0.0)) / vec2<f32>(0.62, 0.42));
    // Tail: a wedge opening backwards from x = -0.42 to x = -1.
    let opening = max((-p.x - 0.42) * 1.1, 0.0001);
    let tail = max(abs(p.y) / opening, -p.x);
    return min(body, tail);
}

// Distance field of the ornamental projectile shapes (1.0 at the edge).
fn ornament_distance(shape: u32, p: vec2<f32>) -> f32 {
    if (shape == SHAPE_DIAMOND) {
        return abs(p.x) + abs(p.y);
    }
    if (shape == SHAPE_FISH) {
        return fish_distance(p);
    }
    return length(p);
}

// Flat enemy body with a dark outline.
fn creature(d: f32, colour: vec3<f32>) -> vec4<f32> {
    let body = fill(d, 1.0);
    let inner = fill(d, 0.82);
    let outline = vec3<f32>(0.05, 0.03, 0.08);
    // Soft top-light so shapes read as volumes.
    return vec4<f32>(mix(outline, colour, inner), body);
}

fn eyes(p: vec2<f32>, at: vec2<f32>, size: f32) -> f32 {
    let l = length(p - vec2<f32>(-at.x, at.y));
    let r = length(p - vec2<f32>(at.x, at.y));
    return fill(min(l, r) / size, 1.0);
}

// An atlas frame (straight alpha) tinted by the instance colour.
fn image_sprite(in: VsOut) -> vec4<f32> {
    let texel = textureSampleLevel(image_texture, image_sampler, in.uv, 0.0);
    var rgb = texel.rgb * in.colour.rgb;
    var alpha = texel.a * in.colour.a;
    if ((in.flags & FLAG_SWEEP) != 0u) {
        // Fraction of a clockwise turn from 12 o'clock (y points down).
        let turn = fract(atan2(in.local.x, -in.local.y) / 6.28318530718 + 1.0);
        alpha *= select(0.0, 1.0, turn < in.sweep);
    }
    if ((in.flags & FLAG_FROZEN) != 0u) {
        rgb = mix(rgb, srgb_to_linear(vec3<f32>(0.80, 0.62, 0.30)), 0.45);
    }
    if ((in.flags & FLAG_FLASH) != 0u) {
        rgb = mix(rgb, vec3<f32>(1.0), 0.7);
    }
    if ((in.flags & FLAG_INACTIVE) != 0u) {
        // Same reading as the procedural outlines: faint, firmer when about
        // to become dangerous.
        alpha *= select(0.30, 0.60, (in.flags & FLAG_EMPHASIS) != 0u);
    }
    return output(rgb, alpha);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let p = in.local;
    let r = length(p);
    var result = vec4<f32>(0.0);
    if (in.shape == SHAPE_IMAGE) {
        return image_sprite(in);
    }
    var colour = in.colour.rgb;
    if ((in.flags & FLAG_FROZEN) != 0u) {
        // Suspended by a clock field: tarnished brass.
        colour = mix(colour, srgb_to_linear(vec3<f32>(0.80, 0.62, 0.30)), 0.6);
    }

    let is_ornament = in.shape == SHAPE_ORB || in.shape == SHAPE_DIAMOND
        || in.shape == SHAPE_PEARL || in.shape == SHAPE_FISH;
    if (is_ornament && (in.flags & FLAG_INACTIVE) != 0u) {
        let d = ornament_distance(in.shape, p);
        let o = inactive_outline(d, colour, (in.flags & FLAG_EMPHASIS) != 0u);
        return output(o.rgb, o.a * in.colour.a);
    }

    switch in.shape {
        case SHAPE_ORB: {
            result = ornament(r, colour);
        }
        case SHAPE_DIAMOND: {
            result = ornament(abs(p.x) + abs(p.y), colour);
        }
        case SHAPE_PEARL: {
            // Dark core, luminous shell: "deep water".
            let shell = ornament(r, colour);
            let dark = fill(r, 0.45);
            result = vec4<f32>(mix(shell.rgb, vec3<f32>(0.05, 0.0, 0.10), dark), shell.a);
        }
        case SHAPE_RING: {
            let band = fill(abs(r - 0.86), 0.09);
            result = vec4<f32>(in.colour.rgb, band * 0.9);
        }
        case SHAPE_HITBOX: {
            let body = fill(r, 1.0);
            let white = fill(r, 0.65);
            result = vec4<f32>(mix(vec3<f32>(0.9, 0.1, 0.2), vec3<f32>(1.0), white), body);
        }
        case SHAPE_SHOT: {
            // Soft capsule, brightest along the spine.
            let d = length(vec2<f32>(p.x, max(abs(p.y) - 0.5, 0.0) * 2.0));
            let glow = 1.0 - smoothstep(0.0, 1.0, d);
            result = vec4<f32>(mix(in.colour.rgb, vec3<f32>(1.0), glow * 0.6), glow * 0.7);
        }
        case SHAPE_ROSETTE: {
            // Eight-petalled geometric ornament with a hollow centre.
            let theta = atan2(p.y, p.x);
            let petals = 0.78 + 0.16 * cos(theta * 8.0);
            let outer = fill(r, petals);
            let hole = fill(r, 0.34);
            let line = fill(abs(r - 0.55), 0.04);
            var rgb = mix(in.colour.rgb * 0.55, in.colour.rgb, line);
            result = vec4<f32>(rgb, outer * (1.0 - hole * 0.8));
        }
        case SHAPE_FISH: {
            result = ornament(fish_distance(p), colour);
        }
        case SHAPE_CAT: {
            // Head plus two pointed ears.
            let head = length((p - vec2<f32>(0.0, 0.15)) / vec2<f32>(0.85, 0.75));
            let ear_l = (abs(p.x + 0.5) * 1.6 + (p.y + 0.3) * -1.0 + 0.1) / 0.55;
            let ear_r = (abs(p.x - 0.5) * 1.6 + (p.y + 0.3) * -1.0 + 0.1) / 0.55;
            let ears = max(min(ear_l, ear_r), (p.y + 0.95) * -4.0);
            var c = creature(min(head, max(ears, -p.y - 0.95)), colour);
            let eye = eyes(p, vec2<f32>(0.3, 0.1), 0.12);
            c = vec4<f32>(mix(c.rgb, vec3<f32>(0.95, 0.9, 0.4), eye), c.a);
            result = c;
        }
        case SHAPE_TEA_GLASS: {
            // Tulip glass: narrow waist, flared rim, saucer.
            let width = 0.45 + 0.18 * cos((p.y + 0.1) * 3.2);
            let glass = max(abs(p.x) / width, abs(p.y + 0.05) / 0.8);
            let saucer = max(abs(p.x) / 0.9, abs(p.y - 0.85) / 0.12);
            var c = creature(min(glass, saucer), colour);
            // Tea level: darker red below the waist.
            let tea = step(-0.05, p.y) * fill(glass, 0.8);
            c = vec4<f32>(mix(c.rgb, c.rgb * vec3<f32>(0.75, 0.35, 0.2), tea), c.a);
            result = c;
        }
        case SHAPE_SEAGULL: {
            // A shallow "M" of wings around a small body.
            let wing = abs(p.y + 0.35 * abs(p.x) - 0.2 + 0.35 * abs(sin(p.x * 3.14))) / 0.22;
            let span = abs(p.x) / 1.0;
            let wings = max(wing, span);
            let body = length(p / vec2<f32>(0.28, 0.35));
            result = creature(min(wings, body), colour);
        }
        case SHAPE_BAG: {
            let bag = max(abs(p.x) / 0.72, abs(p.y - 0.18) / 0.72);
            let handle = abs(length((p - vec2<f32>(0.0, -0.5)) / vec2<f32>(0.32, 0.35)) - 1.0) / 0.25;
            let handles = max(handle, (p.y + 0.5) / 0.2);
            var c = creature(min(bag, handles), colour);
            let eye = eyes(p, vec2<f32>(0.25, 0.15), 0.1);
            c = vec4<f32>(mix(c.rgb, vec3<f32>(0.1, 0.05, 0.15), eye), c.a);
            result = c;
        }
        case SHAPE_CLOCK_HAND: {
            // A slender arrow pointing along +x.
            let shaft = max(abs(p.y) / 0.18, abs(p.x + 0.2) / 0.8);
            let head = (abs(p.y) * 2.2 + (p.x - 0.4)) / 0.6;
            let d = min(shaft, max(head, -(p.x - 0.4) / 0.3));
            result = vec4<f32>(mix(colour, vec3<f32>(1.0), 0.3), fill(d, 1.0) * 0.85);
        }
        case SHAPE_RECT: {
            // Solid bar (interface gauges); slightly softened edges.
            let d = max(abs(p.x), abs(p.y));
            result = vec4<f32>(in.colour.rgb, fill(d, 1.0));
        }
        default: {
            result = vec4<f32>(1.0, 0.0, 1.0, fill(r, 1.0));
        }
    }

    if ((in.flags & FLAG_FLASH) != 0u) {
        result = vec4<f32>(mix(result.rgb, vec3<f32>(1.0), 0.65), result.a);
    }
    if ((in.flags & FLAG_INACTIVE) != 0u) {
        // Non-ornament shapes simply fade.
        result.a *= 0.35;
    }
    return output(result.rgb, result.a * in.colour.a);
}
