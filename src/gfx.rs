//! 3D rendering with macroquad. All models are built from shaded boxes and
//! spheres, so there are no model files to ship. The ground texture is
//! generated in code (pixel-art style, nearest-neighbour filtered).

use macroquad::prelude::*;

use crate::pbr::{self, Pbr};
use crate::sim::*;

/// Simulation units per world unit.
pub const UNIT: f32 = 40.0;

pub fn w3(x: f32, y: f32, h: f32) -> Vec3 {
    vec3((x - ARENA_W / 2.0) / UNIT, h, (y - ARENA_H / 2.0) / UNIT)
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393)
        ^ (y as u32).wrapping_mul(668_265_263)
        ^ seed.wrapping_mul(2_246_822_519);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^= h >> 16;
    (h & 0xFFFF) as f32 / 65535.0
}

fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - xi as f32, y - yi as f32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let a = hash(xi, yi, seed);
    let b = hash(xi + 1, yi, seed);
    let c = hash(xi, yi + 1, seed);
    let d = hash(xi + 1, yi + 1, seed);
    (a + (b - a) * sx) + ((c + (d - c) * sx) - (a + (b - a) * sx)) * sy
}

fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

/// Value noise that tiles every `pw` x `ph` lattice cells.
fn tile_noise(x: f32, y: f32, pw: i32, ph: i32, seed: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (smooth(x - xi as f32), smooth(y - yi as f32));
    let h = |a: i32, b: i32| hash(a.rem_euclid(pw), b.rem_euclid(ph), seed);
    let top = h(xi, yi) + (h(xi + 1, yi) - h(xi, yi)) * fx;
    let bot = h(xi, yi + 1) + (h(xi + 1, yi + 1) - h(xi, yi + 1)) * fx;
    top + (bot - top) * fy
}

fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color::new(a.r + (b.r - a.r) * t, a.g + (b.g - a.g) * t, a.b + (b.b - a.b) * t, 1.0)
}

/// Paints a meadow into `img`. Everything wraps at the image edge when
/// `tileable`, so the same image can be repeated across the outer field.
fn paint_meadow(w: u32, h: u32, scale: f32, tileable: bool, seed: u32) -> Image {
    let mut img = Image::gen_image_color(w as u16, h as u16, GREEN);
    let dark = Color::new(0.10, 0.27, 0.07, 1.0);
    let mid = Color::new(0.22, 0.43, 0.11, 1.0);
    let light = Color::new(0.43, 0.60, 0.19, 1.0);
    let dry = Color::new(0.56, 0.55, 0.24, 1.0);
    let dirt_a = Color::new(0.42, 0.30, 0.18, 1.0);
    let dirt_b = Color::new(0.56, 0.43, 0.27, 1.0);
    let (wi, hi) = (w as i32, h as i32);
    // noise lattice sizes in pixels, scaled with the texture resolution
    let cell = |px: f32| (px * scale).max(2.0);
    for py in 0..hi {
        for px in 0..wi {
            let n = |c: f32, sd: u32| {
                let c = cell(c);
                let (pw, ph) = (((w as f32 / c).round() as i32).max(1), ((h as f32 / c).round() as i32).max(1));
                // stretch so the lattice divides the image exactly
                let (sx, sy) = (w as f32 / pw as f32, h as f32 / ph as f32);
                if tileable {
                    tile_noise(px as f32 / sx, py as f32 / sy, pw, ph, seed + sd)
                } else {
                    value_noise(px as f32 / c, py as f32 / c, seed + sd)
                }
            };
            let big = n(70.0, 1);
            let medium = n(24.0, 2);
            let fine = n(7.0, 3);
            let fleck = hash(px, py, seed + 4);
            let t = 0.45 * big + 0.3 * medium + 0.25 * fine;
            let mut c = if t < 0.5 { mix(dark, mid, t * 2.0) } else { mix(mid, light, (t - 0.5) * 2.0) };
            // sun-bleached patches
            c = mix(c, dry, ((n(55.0, 5) - 0.62) * 4.0).clamp(0.0, 0.7));
            // pixel level speckle for blade-like grain
            let g = 0.9 + 0.2 * fleck;
            c = Color::new(c.r * g, c.g * g, c.b * g, 1.0);
            // dirt patches with soft edges and pebbles
            let dm = 0.65 * n(90.0, 7) + 0.35 * n(30.0, 8);
            if dm > 0.6 {
                let k = ((dm - 0.6) * 12.0).clamp(0.0, 1.0);
                let mut d = mix(dirt_a, dirt_b, 0.5 * n(9.0, 9) + 0.5 * fleck);
                if fleck > 0.985 {
                    d = Color::new(0.62, 0.6, 0.57, 1.0);
                } else if fleck < 0.03 {
                    d = Color::new(0.28, 0.2, 0.12, 1.0);
                }
                c = mix(c, d, k);
            }
            if !tileable {
                // soft shade along the walls
                let e = (px.min(wi - 1 - px).min(py).min(hi - 1 - py)) as f32 / (scale * 26.0);
                let ao = 0.72 + 0.28 * smooth(e.clamp(0.0, 1.0));
                c = Color::new(c.r * ao, c.g * ao, c.b * ao, 1.0);
            }
            img.set_pixel(px as u32, py as u32, c);
        }
    }
    // blades of grass: short bright/dark strokes
    let blades = (w * h) as f32 / (scale * scale * 26.0);
    for k in 0..blades as i32 {
        let bx = (hash(k, 1, seed + 20) * w as f32) as i32;
        let by = (hash(k, 2, seed + 20) * h as f32) as i32;
        let lean = (hash(k, 3, seed + 20) - 0.5) * 0.8;
        let len = (3.0 + 4.0 * hash(k, 4, seed + 20)) * scale.max(0.6);
        let tone = hash(k, 5, seed + 20);
        let base = img.get_pixel(bx as u32 % w, by as u32 % h);
        let g = if tone > 0.45 { 1.3 + 0.3 * tone } else { 0.62 };
        let col = Color::new((base.r * g * 0.9).min(1.0), (base.g * g).min(1.0), (base.b * g * 0.8).min(1.0), 1.0);
        for s in 0..len as i32 {
            let (x, y) = (bx as f32 + lean * s as f32, by as f32 - s as f32);
            let (xi, yi) = (x as i32, y as i32);
            if tileable {
                img.set_pixel(xi.rem_euclid(wi) as u32, yi.rem_euclid(hi) as u32, col);
            } else if xi >= 0 && yi >= 0 && xi < wi && yi < hi {
                img.set_pixel(xi as u32, yi as u32, col);
            }
        }
    }
    // wild flowers
    for k in 0..(w * h / (900.0 * scale * scale) as u32) as i32 {
        let x = (hash(k, 7, seed + 30) * w as f32) as u32;
        let y = (hash(k, 8, seed + 30) * h as f32) as u32;
        let base = img.get_pixel(x, y);
        if base.g < base.r * 1.2 {
            continue; // not on bare dirt
        }
        let col = match (hash(k, 9, seed + 30) * 4.0) as u32 {
            0 => Color::new(0.97, 0.96, 0.9, 1.0),
            1 => Color::new(0.98, 0.85, 0.25, 1.0),
            2 => Color::new(0.9, 0.45, 0.6, 1.0),
            _ => Color::new(0.6, 0.55, 0.95, 1.0),
        };
        img.set_pixel(x, y, col);
        if scale >= 1.0 && x + 1 < w {
            img.set_pixel(x + 1, y, col);
        }
    }
    img
}

/// Detailed meadow for the arena floor (40 px per world unit).
pub fn make_ground_texture() -> Texture2D {
    let tex = Texture2D::from_file_with_format(include_bytes!("../assets/textures/ground.png"), None);
    tex.set_filter(FilterMode::Linear);
    tex
}

/// Brick pattern for the arena wall: 4 bricks wide, 3 rows, repeats along the wall.
pub fn make_brick_texture() -> Texture2D {
    let (w, h) = (512u32, 96u32);
    let mut img = Image::gen_image_color(w as u16, h as u16, GRAY);
    let mortar = Color::new(0.50, 0.46, 0.41, 1.0);
    for y in 0..h as i32 {
        for x in 0..w as i32 {
            let row = y / 32;
            let off = if row % 2 == 1 { 64 } else { 0 };
            let xx = (x + off) % w as i32;
            let (bx, by) = (xx % 128, y % 32);
            let id = (xx / 128) + row * 7;
            let c = if bx < 3 || by < 3 {
                let k = 0.92 + 0.16 * hash(x, y, 90);
                Color::new(mortar.r * k, mortar.g * k, mortar.b * k, 1.0)
            } else {
                let tone = 0.78 + 0.34 * hash(id, 1, 91);
                let warm = hash(id, 2, 91);
                let grain = 0.9 + 0.2 * hash(x, y, 92);
                // light edge on top, shade underneath
                let edge = if by < 6 { 1.12 } else if by > 28 { 0.82 } else { 1.0 };
                let k = tone * grain * edge;
                Color::new((0.62 + 0.08 * warm) * k, (0.30 + 0.05 * warm) * k, 0.20 * k, 1.0)
            };
            img.set_pixel(x as u32, y as u32, c);
        }
    }
    let tex = Texture2D::from_image(&img);
    tex.set_filter(FilterMode::Linear);
    tex
}

/// Seamless grass that is repeated across the field outside the arena.
/// Steel-plate floor of the Facility: team-tinted bays at both ends and a grated corridor between.
pub fn make_facility_texture() -> Texture2D {
    let (w, h) = (ARENA_W as i32, ARENA_H as i32);
    let mut img = Image::gen_image_color(w as u16, h as u16, GRAY);
    let plate = 100;
    let seam = Color::new(0.09, 0.10, 0.12, 1.0);
    for py in 0..h {
        for px in 0..w {
            let (tx, ty) = (px / plate, py / plate);
            let (lx, ly) = (px % plate, py % plate);
            let tone = 0.88 + 0.24 * hash(tx, ty, 120);
            let grain = 0.94 + 0.12 * hash(px, py, 121);
            let mut c = Color::new(0.27 * tone, 0.30 * tone, 0.36 * tone, 1.0);
            // bay tint
            let bay = if px < 280 { 0 } else if px > w - 280 { 1 } else { 2 };
            if bay == 0 {
                c = mix(c, Color::new(0.20, 0.36, 0.66, 1.0), 0.45);
            } else if bay == 1 {
                c = mix(c, Color::new(0.66, 0.22, 0.20, 1.0), 0.45);
            }
            // bevel and seams
            if lx < 2 || ly < 2 {
                c = seam;
            } else if lx < 4 || ly < 4 {
                c = Color::new(c.r * 1.18, c.g * 1.18, c.b * 1.18, 1.0);
            } else if lx > plate - 4 || ly > plate - 4 {
                c = Color::new(c.r * 0.82, c.g * 0.82, c.b * 0.82, 1.0);
            }
            // rivets
            for (rx, ry) in [(10, 10), (plate - 10, 10), (10, plate - 10), (plate - 10, plate - 10)] {
                if (lx - rx) * (lx - rx) + (ly - ry) * (ly - ry) <= 7 {
                    c = Color::new(0.55, 0.58, 0.64, 1.0);
                }
            }
            c = Color::new(c.r * grain, c.g * grain, c.b * grain, 1.0);
            // base line where the bay meets the floor
            if (px - 280).abs() < 3 || (px - (w - 280)).abs() < 3 {
                c = if bay == 0 || px < 300 { Color::new(0.30, 0.55, 0.95, 1.0) } else { Color::new(0.95, 0.35, 0.30, 1.0) };
            }
            // the grated corridor
            if px >= 560 && px <= 880 {
                let hole = (px % 12) < 7 && (py % 12) < 7;
                c = if hole { Color::new(0.04, 0.045, 0.06, 1.0) } else { Color::new(0.17, 0.18, 0.21, 1.0) };
                if px < 566 || px > 874 {
                    c = if ((px + py) / 10) % 2 == 0 { Color::new(0.95, 0.78, 0.1, 1.0) } else { Color::new(0.1, 0.1, 0.11, 1.0) };
                }
            }
            img.set_pixel(px as u32, py as u32, c);
        }
    }
    let tex = Texture2D::from_image(&img);
    tex.set_filter(FilterMode::Linear);
    tex
}

/// Dark plating that surrounds the Facility floor.
pub fn make_facility_outer_texture() -> Texture2D {
    let n = 256;
    let mut img = Image::gen_image_color(n as u16, n as u16, GRAY);
    for py in 0..n {
        for px in 0..n {
            let (lx, ly) = (px % 64, py % 64);
            let tone = 0.8 + 0.4 * hash(px / 64, py / 64, 130);
            let grain = 0.92 + 0.16 * hash(px, py, 131);
            let mut c = Color::new(0.13 * tone, 0.15 * tone, 0.19 * tone, 1.0);
            if lx < 2 || ly < 2 {
                c = Color::new(0.05, 0.055, 0.07, 1.0);
            } else if lx < 4 || ly < 4 {
                c = Color::new(c.r * 1.25, c.g * 1.25, c.b * 1.25, 1.0);
            }
            img.set_pixel(px as u32, py as u32, Color::new(c.r * grain, c.g * grain, c.b * grain, 1.0));
        }
    }
    let tex = Texture2D::from_image(&img);
    tex.set_filter(FilterMode::Linear);
    tex
}

pub fn make_outer_texture() -> Texture2D {
    let tex = Texture2D::from_file_with_format(include_bytes!("../assets/textures/outer.png"), None);
    tex.set_filter(FilterMode::Linear);
    tex
}

// ------------------------------------------------------------ primitives ----

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// Ponds: rippling normals, sky reflected more at grazing angles, sun glints, a sandy rim.
fn water_material() -> Option<Material> {
    const V: &str = "#version 100
attribute vec3 position; attribute vec2 texcoord;
uniform mat4 Model; uniform mat4 Projection;
varying vec2 uv; varying vec3 wp;
void main() { uv = texcoord; wp = position; gl_Position = Projection * Model * vec4(position, 1.0); }";
    const F: &str = "#version 100
precision highp float;
varying vec2 uv; varying vec3 wp;
uniform vec3 CamPos; uniform float Time; uniform float Mud;
float hs(vec2 p) { return fract(sin(dot(p, vec2(12.9, 78.2))) * 4375.8); }
float ns(vec2 p) { vec2 i = floor(p), f = fract(p); f = f * f * (3.0 - 2.0 * f); return mix(mix(hs(i), hs(i + vec2(1, 0)), f.x), mix(hs(i + vec2(0, 1)), hs(i + 1.0), f.x), f.y); }
void main() {
    vec2 p = uv * 2.0 - 1.0;
    float edge = pow(pow(abs(p.x), 4.0) + pow(abs(p.y), 4.0), 0.25) + 0.035 * sin(wp.x * 5.0) * sin(wp.z * 6.0);
    if (Mud > 0.5) {
        float n = ns(wp.xz * 2.2), fine = ns(wp.xz * 11.0);
        if (edge + (n - 0.5) * 0.35 + (fine - 0.5) * 0.12 > 0.98) discard;
        vec3 m = mix(vec3(0.20, 0.13, 0.07), vec3(0.37, 0.27, 0.15), n * 0.6 + fine * 0.4);
        float rut = smoothstep(0.55, 1.0, sin(wp.z * 11.0 + n * 3.0)) * step(abs(abs(p.y) - 0.35), 0.18);
        m *= 1.0 - 0.35 * rut;
        float wet = smoothstep(0.58, 0.68, ns(wp.xz * 1.3 + 7.0));
        float gl = 0.25 + 0.6 * pow(1.0 - max(normalize(CamPos - wp).y, 0.0), 3.0);
        gl_FragColor = vec4(mix(m, mix(m * 0.6, vec3(0.55, 0.66, 0.78), gl), wet), 1.0);
        return;
    }
    if (edge > 1.0) discard;
    vec2 s = vec2(0.0);
    s += vec2(0.8, 0.6) * cos(dot(wp.xz, vec2(4.0, 3.0)) + Time * 1.7);
    s += vec2(-0.5, 0.86) * cos(dot(wp.xz, vec2(-3.5, 6.1)) + Time * 2.3);
    s += vec2(0.95, -0.3) * cos(dot(wp.xz, vec2(9.5, -3.0)) + Time * 3.1);
    vec3 n = normalize(vec3(-s.x * 0.06, 1.0, -s.y * 0.06));
    vec3 v = normalize(CamPos - wp);
    vec3 r = reflect(-v, n);
    float fr = 0.08 + 0.92 * pow(1.0 - max(dot(n, v), 0.0), 3.0);
    vec3 sky = mix(vec3(0.80, 0.88, 0.92), vec3(0.22, 0.44, 0.78), pow(clamp(r.y, 0.0, 1.0), 0.5));
    float cloud = smoothstep(0.4, 1.4, sin(r.x * 9.0 + Time * 0.05) + sin(r.z * 7.0));
    sky = mix(sky, vec3(0.95), cloud * 0.5);
    vec3 deep = mix(vec3(0.02, 0.10, 0.11), vec3(0.16, 0.26, 0.18), smoothstep(0.5, 0.9, edge));
    vec3 col = mix(deep, sky, clamp(fr + 0.42, 0.0, 1.0));
    col += vec3(1.0, 0.92, 0.7) * pow(max(dot(r, normalize(vec3(-0.35, 0.8, 0.5))), 0.0), 220.0) * 1.5;
    col = mix(col, vec3(0.42, 0.34, 0.22), smoothstep(0.88, 0.93, edge));
    gl_FragColor = vec4(col, 1.0);
}";
    load_material(
        ShaderSource::Glsl { vertex: V, fragment: F },
        MaterialParams {
            pipeline_params: macroquad::miniquad::PipelineParams { depth_test: macroquad::miniquad::Comparison::LessOrEqual, depth_write: true, ..Default::default() },
            uniforms: vec![macroquad::miniquad::UniformDesc::new("CamPos", macroquad::miniquad::UniformType::Float3), macroquad::miniquad::UniformDesc::new("Time", macroquad::miniquad::UniformType::Float1), macroquad::miniquad::UniformDesc::new("Mud", macroquad::miniquad::UniformType::Float1)],
            ..Default::default()
        },
    )
    .map_err(|e| eprintln!("water shader unavailable: {e:?}"))
    .ok()
}

/// Four sides and a lid standing on `c`.
fn textured_box(out: &mut Vec<[Vertex; 4]>, c: Vec3, size: Vec3, yaw: f32, tone: f32) {
    let q = Quat::from_rotation_y(yaw);
    let (x, z) = (q * vec3(size.x / 2.0, 0.0, 0.0), q * vec3(0.0, 0.0, size.z / 2.0));
    let up = vec3(0.0, size.y, 0.0);
    let col = Color::new(tone, tone, tone, 1.0);
    for (o, r) in [(z, x), (x, -z), (-z, -x), (-x, z)] {
        out.push(card(c + o, r, up, o, col));
    }
    out.push(card(c + up + z, x, -z * 2.0, Vec3::Y, col));
}

/// Textured cut-out quads, split to stay under macroquad's per-draw limits.
fn cards(quads: &[[Vertex; 4]], tex: &Texture2D) -> Vec<Mesh> {
    quads
        .chunks(150)
        .map(|c| Mesh {
            vertices: c.iter().flatten().cloned().collect(),
            indices: (0..c.len() as u16).flat_map(|q| [q * 4, q * 4 + 1, q * 4 + 2, q * 4, q * 4 + 2, q * 4 + 3]).collect(),
            texture: Some(tex.clone()),
        })
        .collect()
}

fn card(foot: Vec3, right: Vec3, up: Vec3, n: Vec3, c: Color) -> [Vertex; 4] {
    let n = n.normalize_or_zero();
    [(-1.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| {
        let mut v = Vertex::new2(foot + right * x + up * y, vec2(x * 0.5 + 0.5, 1.0 - y), c);
        v.normal = vec4(n.x, n.y, n.z, mat_code(0.95, 0.0));
        v
    })
}

/// A crown of leaf clusters around `c`.
fn canopy(out: &mut Vec<[Vertex; 4]>, c: Vec3, r: f32, tone: f32, seed: i32) {
    for k in 0..34 {
        let a = TAU * hash(seed, k, 81);
        let h = hash(seed, k, 82) * 2.0 - 1.0;
        let d = vec3(a.cos() * (1.0 - h * h).sqrt(), h * 0.75, a.sin() * (1.0 - h * h).sqrt());
        let p = c + d * r * (0.45 + 0.45 * hash(seed, k, 83));
        let spin = a + 1.2 + hash(seed, k, 84);
        let s = r * 0.48;
        let up = vec3(d.x * 0.4, 1.0, d.z * 0.4).normalize() * s * 2.0;
        let g = tone * (0.85 + 0.25 * h.max(0.0));
        out.push(card(p - up * 0.5, vec3(spin.cos(), 0.0, spin.sin()) * s, up, d + Vec3::Y, Color::new(g, g, g * 0.95, 1.0)));
    }
}

/// Set once the PBR material compiled; the fixed vertex shading below is then bypassed.
pub static PBR_ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn pbr_on() -> bool {
    PBR_ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

fn light(n: Vec3) -> f32 {
    if pbr_on() {
        return 1.0;
    }
    let l = vec3(-0.35, 0.8, 0.5).normalize();
    (0.5 + 0.6 * n.normalize_or_zero().dot(l).max(0.0)).min(1.0)
}

fn shade(c: Color, f: f32) -> Color {
    Color::new((c.r * f).min(1.0), (c.g * f).min(1.0), (c.b * f).min(1.0), c.a)
}

/// Collects lit triangles from many shapes and draws them in a few calls.
/// Cheap per-run counters for `TA_PROF=1` benchmarking.
pub static PROF_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static PROF_VERTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static PROF_CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub struct Batch {
    v: Vec<Vertex>,
    i: Vec<u16>,
    /// Reused for every flush so a frame does not allocate.
    scratch: Mesh,
    /// When set, finished meshes are collected here instead of being drawn
    /// (used once at start-up to bake the static scenery).
    capture: Option<Vec<Mesh>>,
    /// Material code written into every vertex (see pbr.rs): roughness + 16 * metalness.
    rm: f32,
    /// Leave out the fake blob shadows (the real shadow map replaces them).
    pub no_blobs: bool,
}

/// Packs roughness / metalness (0..1) into the vertex material code.
pub fn mat_code(rough: f32, metal: f32) -> f32 {
    (rough.clamp(0.0, 1.0) * 15.0).round() + 16.0 * (metal.clamp(0.0, 1.0) * 15.0).round()
}

impl Batch {
    /// Material for everything drawn until the next call.
    pub fn mat(&mut self, rough: f32, metal: f32) {
        self.rm = mat_code(rough, metal);
    }

    fn vx(&self, p: Vec3, uv: Vec2, col: Color, n: Vec3) -> Vertex {
        let mut v = Vertex::new2(p, uv, col);
        v.normal = vec4(n.x, n.y, n.z, self.rm);
        v
    }

    pub fn new() -> Batch {
        Batch {
            v: Vec::with_capacity(8192),
            i: Vec::with_capacity(16384),
            scratch: Mesh { vertices: Vec::new(), indices: Vec::new(), texture: None },
            capture: None,
            rm: mat_code(0.75, 0.0),
            no_blobs: false,
        }
    }

    /// A batch that bakes everything into reusable meshes.
    pub fn capturing() -> Batch {
        let mut b = Batch::new();
        b.capture = Some(Vec::new());
        b
    }

    /// The baked meshes (capturing batches only).
    pub fn finish(mut self) -> Vec<Mesh> {
        self.flush();
        self.capture.take().unwrap_or_default()
    }

    pub fn flush(&mut self) {
        if self.v.is_empty() {
            return;
        }
        PROF_VERTS.fetch_add(self.v.len() as u64, std::sync::atomic::Ordering::Relaxed);
        PROF_CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        std::mem::swap(&mut self.scratch.vertices, &mut self.v);
        std::mem::swap(&mut self.scratch.indices, &mut self.i);
        match &mut self.capture {
            Some(done) => done.push(Mesh { vertices: self.scratch.vertices.clone(), indices: self.scratch.indices.clone(), texture: self.scratch.texture.clone() }),
            None => draw_mesh(&self.scratch),
        }
        self.scratch.vertices.clear();
        self.scratch.indices.clear();
        std::mem::swap(&mut self.scratch.vertices, &mut self.v);
        std::mem::swap(&mut self.scratch.indices, &mut self.i);
    }

    /// macroquad silently truncates a single mesh beyond ~10k vertices /
    /// ~5k indices, so flush well before that.
    fn room(&mut self, extra: usize) {
        if self.v.len() + extra > 8000 || self.i.len() + extra * 3 > 4700 {
            self.flush();
        }
    }

    fn quad(&mut self, p: [Vec3; 4], col: Color, n: Vec3) {
        self.room(4);
        let base = self.v.len() as u16;
        let n = n.normalize_or_zero();
        for (k, pt) in p.iter().enumerate() {
            let uv = [vec2(0., 0.), vec2(1., 0.), vec2(1., 1.), vec2(0., 1.)][k];
            let v = self.vx(*pt, uv, col, n);
            self.v.push(v);
        }
        self.i.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Box with local +X forward, +Y up, +Z right, oriented by `q`.
    pub fn box_q(&mut self, c: Vec3, size: Vec3, q: Quat, col: Color) {
        self.box_faces(c, size, q, col, 0b111111);
    }

    /// Like `box_q` but only emits the faces in `mask` (bit 0 top, 1 bottom,
    /// 2 front, 3 back, 4 right, 5 left) - hidden faces cost vertices for nothing.
    pub fn box_faces(&mut self, c: Vec3, size: Vec3, q: Quat, col: Color, mask: u8) {
        let h = size * 0.5;
        let (ax, ay, az) = (q * Vec3::X, q * Vec3::Y, q * Vec3::Z);
        let p = |sx: f32, sy: f32, sz: f32| c + ax * (sx * h.x) + ay * (sy * h.y) + az * (sz * h.z);
        let faces: [(Vec3, [Vec3; 4]); 6] = [
            (ay, [p(-1., 1., -1.), p(1., 1., -1.), p(1., 1., 1.), p(-1., 1., 1.)]),
            (-ay, [p(-1., -1., 1.), p(1., -1., 1.), p(1., -1., -1.), p(-1., -1., -1.)]),
            (ax, [p(1., -1., -1.), p(1., -1., 1.), p(1., 1., 1.), p(1., 1., -1.)]),
            (-ax, [p(-1., -1., 1.), p(-1., -1., -1.), p(-1., 1., -1.), p(-1., 1., 1.)]),
            (az, [p(1., -1., 1.), p(-1., -1., 1.), p(-1., 1., 1.), p(1., 1., 1.)]),
            (-az, [p(-1., -1., -1.), p(1., -1., -1.), p(1., 1., -1.), p(-1., 1., -1.)]),
        ];
        for (i, (n, corners)) in faces.iter().enumerate() {
            if mask & (1 << i) != 0 {
                self.quad(*corners, shade(col, light(*n)), *n);
            }
        }
    }

    /// One lit quad facing `normal` (flat details such as spokes).
    pub fn flat_quad(&mut self, p: [Vec3; 4], col: Color, normal: Vec3) {
        self.quad(p, shade(col, light(normal)), normal);
    }

    /// Box rotated only around the vertical axis (`yaw` as in the simulation).
    pub fn box_y(&mut self, c: Vec3, size: Vec3, yaw: f32, col: Color) {
        self.box_q(c, size, Quat::from_rotation_y(-yaw), col);
    }

    /// Cylinder / wheel whose axis is local Z, `n` rim stripes that alternate
    /// between `a` and `b`. `rot` turns the stripes around the axis, which is
    /// what makes a rolling wheel visibly roll.
    pub fn disc(&mut self, c: Vec3, r: f32, thick: f32, q: Quat, a: Color, b: Color, rot: f32, n: usize) {
        self.room(n * 6 + 4);
        let az = q * Vec3::Z;
        let pt = |ang: f32, z: f32| c + q * vec3(r * ang.cos(), r * ang.sin(), z);
        // caps
        for (sign, col) in [(1.0f32, shade(a, light(az))), (-1.0, shade(a, light(-az)))] {
            let center = self.v.len() as u16;
            let cn = az * sign;
            let v = self.vx(c + az * (sign * thick / 2.0), vec2(0.5, 0.5), col, cn);
            self.v.push(v);
            for j in 0..n {
                let ang = rot + j as f32 * TAU / n as f32;
                let v = self.vx(pt(ang, sign * thick / 2.0), vec2(0.0, 0.0), col, cn);
                self.v.push(v);
            }
            for j in 0..n {
                self.i.extend_from_slice(&[center, center + 1 + j as u16, center + 1 + ((j + 1) % n) as u16]);
            }
        }
        // rim
        for j in 0..n {
            let a0 = rot + j as f32 * TAU / n as f32;
            let a1 = rot + (j + 1) as f32 * TAU / n as f32;
            let mid = (a0 + a1) / 2.0;
            let normal = q * vec3(mid.cos(), mid.sin(), 0.0);
            let col = shade(if j % 2 == 0 { a } else { b }, light(normal));
            self.quad([pt(a0, -thick / 2.0), pt(a1, -thick / 2.0), pt(a1, thick / 2.0), pt(a0, thick / 2.0)], col, normal);
        }
    }

    /// Upright cylinder (turret base, hatch, exhaust pipe).
    pub fn cyl(&mut self, c: Vec3, r: f32, h: f32, col: Color) {
        self.disc(c, r, h, Quat::from_rotation_x(FRAC_PI_2), col, shade(col, 0.9), 0.0, 10);
    }

    /// Smooth-shaded ellipsoid (turret dome, bullets). `sy` squashes it vertically.
    pub fn sphere(&mut self, c: Vec3, r: f32, sy: f32, col: Color) {
        self.sphere_n(c, r, sy, col, 6, 10);
    }

    /// Ellipsoid with an explicit tessellation (low numbers for far-away scenery).
    pub fn sphere_n(&mut self, c: Vec3, r: f32, sy: f32, col: Color, lat: usize, lon: usize) {
        self.room((lat + 1) * (lon + 1));
        let base = self.v.len() as u16;
        for i in 0..=lat {
            let phi = -FRAC_PI_2 + PI * i as f32 / lat as f32;
            for j in 0..=lon {
                let th = TAU * j as f32 / lon as f32;
                let n = vec3(phi.cos() * th.cos(), phi.sin(), phi.cos() * th.sin());
                let pos = c + vec3(n.x * r, n.y * r * sy, n.z * r);
                let v = self.vx(pos, vec2(0., 0.), shade(col, light(n)), vec3(n.x, n.y / sy.max(0.05), n.z));
                self.v.push(v);
            }
        }
        for i in 0..lat {
            for j in 0..lon {
                let a = base + (i * (lon + 1) + j) as u16;
                let b = a + (lon + 1) as u16;
                self.i.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
            }
        }
    }

    /// Single triangle with per-corner colours (grass blades).
    pub fn tri(&mut self, p: [Vec3; 3], c: [Color; 3]) {
        self.room(3);
        let base = self.v.len() as u16;
        let mut n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        if n.y < 0.0 {
            n = -n;
        }
        for k in 0..3 {
            let v = self.vx(p[k], vec2(0., 0.), c[k], n);
            self.v.push(v);
        }
        self.i.extend_from_slice(&[base, base + 1, base + 2]);
    }

    /// Flat soft shadow on the ground.
    pub fn shadow(&mut self, c: Vec3, rx: f32, rz: f32, yaw: f32) {
        if self.no_blobs {
            return;
        }
        self.room(20);
        let col = Color::new(0.0, 0.0, 0.0, 0.32);
        let center = self.v.len() as u16;
        self.v.push(Vertex::new2(c, vec2(0., 0.), col));
        let n = 14usize;
        let (s, co) = yaw.sin_cos();
        for j in 0..n {
            let a = TAU * j as f32 / n as f32;
            let (lx, lz) = (a.cos() * rx, a.sin() * rz);
            self.v.push(Vertex::new2(c + vec3(co * lx - s * lz, 0.0, s * lx + co * lz), vec2(0., 0.), col));
        }
        for j in 0..n {
            self.i.extend_from_slice(&[center, center + 1 + j as u16, center + 1 + ((j + 1) % n) as u16]);
        }
    }
}

pub fn brass_c() -> Color {
    Color::new(0.85, 0.7, 0.25, 1.0)
}

pub fn team_color(team: u8, index_in_team: usize) -> Color {
    let k = 1.0 - 0.14 * index_in_team as f32;
    if team == 0 {
        Color::new(0.20 * k, 0.45 * k, 0.95 * k, 1.0)
    } else {
        Color::new(0.92 * k, 0.25 * k, 0.22 * k, 1.0)
    }
}

pub fn index_in_team(world: &World, id: u32) -> usize {
    let Some(t) = world.tank(id) else { return 0 };
    world.tanks.iter().filter(|o| o.team == t.team).position(|o| o.id == id).unwrap_or(0)
}

// ------------------------------------------------------------ track anim ----

/// How far each side's track has travelled, derived purely from how the
/// tank's position and heading change on screen. Because it only looks at
/// what is drawn, it works the same for local, AI and networked tanks:
/// driving rolls both tracks the same way, spinning in place rolls them in
/// opposite directions.
#[derive(Default)]
pub struct TrackAnim {
    map: HashMap<u32, TrackState>,
}

struct TrackState {
    x: f32,
    y: f32,
    a: f32,
    left: f32,
    right: f32,
    /// Smoothed speed along the hull (sim units/s) and turn rate (rad/s).
    spd: f32,
    spd_prev: f32,
    acc: f32,
    yaw: f32,
    /// Springs for hull pitch (nose up +) and roll (left side down +... see draw_tank).
    pitch: f32,
    pitch_v: f32,
    roll: f32,
    roll_v: f32,
    cd_prev: f32,
    hp_prev: i32,
    kick: f32,
}

/// What the hull is doing on screen: used for the suspension sway, dust and blur.
#[derive(Clone, Copy, Default)]
pub struct Fx {
    pub pitch: f32,
    pub roll: f32,
    pub speed: f32,
}

const TRACK_HALF_GAP: f32 = 0.34;

fn wrap_pi(mut d: f32) -> f32 {
    while d > PI {
        d -= TAU;
    }
    while d < -PI {
        d += TAU;
    }
    d
}

impl TrackAnim {
    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn update(&mut self, world: &World, dt: f32) {
        let dt = dt.clamp(0.001, 0.05);
        for t in &world.tanks {
            match self.map.get_mut(&t.id) {
                Some(s) => {
                    if t.alive {
                        let (dx, dy) = (t.x - s.x, t.y - s.y);
                        let dth = wrap_pi(t.angle - s.a);
                        let jump = dx.hypot(dy) >= 80.0;
                        if !jump {
                            let am = s.a + dth / 2.0;
                            let d = (dx * am.cos() + dy * am.sin()) / UNIT;
                            s.left += d + dth * TRACK_HALF_GAP;
                            s.right += d - dth * TRACK_HALF_GAP;
                        }
                        // mass and follow-through: the hull leans into acceleration and turns
                        let v = if jump { 0.0 } else { (dx * s.a.cos() + dy * s.a.sin()) / dt };
                        let k = 1.0 - (-dt / 0.06).exp();
                        s.spd += (v - s.spd) * k;
                        let acc = (s.spd - s.spd_prev) / dt;
                        s.spd_prev = s.spd;
                        s.acc += (acc - s.acc) * (1.0 - (-dt / 0.1).exp());
                        let yr = if jump { 0.0 } else { dth / dt };
                        s.yaw += (yr - s.yaw) * (1.0 - (-dt / 0.1).exp());
                        let heavy = inertia(t.kind) / 0.17;
                        let pt = (s.acc * 0.00012 * heavy.sqrt()).clamp(-0.07, 0.07);
                        let rt = (-s.spd * s.yaw * 0.00035).clamp(-0.07, 0.07);
                        // a lightly damped spring: overshoots a little and settles
                        let (w, z) = (13.0 / heavy.sqrt(), 0.4);
                        s.pitch_v += (-w * w * (s.pitch - pt) - 2.0 * z * w * s.pitch_v) * dt;
                        s.pitch += s.pitch_v * dt;
                        s.roll_v += (-w * w * (s.roll - rt) - 2.0 * z * w * s.roll_v) * dt;
                        s.roll += s.roll_v * dt;
                        // firing kicks the hull back, a hit shoves it sideways
                        if t.cooldown > s.cd_prev + 0.001 {
                            s.pitch_v += 0.9 / heavy;
                            s.kick = 1.0;
                        }
                        if t.hp < s.hp_prev {
                            s.roll_v += if t.id % 2 == 0 { 1.8 } else { -1.8 };
                        }
                    }
                    s.cd_prev = t.cooldown;
                    s.hp_prev = t.hp;
                    s.kick = (s.kick - dt * 6.0).max(0.0);
                    s.x = t.x;
                    s.y = t.y;
                    s.a = t.angle;
                }
                None => {
                    self.map.insert(
                        t.id,
                        TrackState { x: t.x, y: t.y, a: t.angle, left: 0.0, right: 0.0, spd: 0.0, spd_prev: 0.0, acc: 0.0, yaw: 0.0, pitch: 0.0, pitch_v: 0.0, roll: 0.0, roll_v: 0.0, cd_prev: t.cooldown, hp_prev: t.hp, kick: 0.0 },
                    );
                }
            }
        }
    }

    pub fn fx(&self, id: u32) -> Fx {
        self.map.get(&id).map(|s| Fx { pitch: s.pitch, roll: s.roll, speed: s.spd }).unwrap_or_default()
    }

    /// 1 at the instant of a shot, easing to 0: how far the turret has recoiled.
    pub fn recoil(&self, id: u32) -> f32 {
        self.map.get(&id).map(|s| s.kick * s.kick).unwrap_or(0.0)
    }

    fn get(&self, id: u32) -> (f32, f32) {
        self.map.get(&id).map(|s| (s.left, s.right)).unwrap_or((0.0, 0.0))
    }
}

fn empty_statics() -> Statics {
    Statics { foliage: Vec::new(), sky: Mesh { vertices: Vec::new(), indices: Vec::new(), texture: None }, outer: Vec::new(), solid: Vec::new(), brick: Vec::new(), layout: Vec::new() }
}

// ----------------------------------------------------------------- scene ----

/// Everything that never changes, baked once into meshes at start-up so a
/// frame only has to hand them to the GPU.
struct Statics {
    foliage: Vec<Mesh>,
    sky: Mesh,
    outer: Vec<Mesh>,
    solid: Vec<Mesh>,
    brick: Vec<Mesh>,
    /// The obstacle layout the baked meshes were built from.
    layout: Vec<(f32, f32, f32, f32)>,
}

struct Tuft {
    x: f32,
    y: f32,
    tone: f32,
    a0: f32,
    h: f32,
}

pub struct Scene {
    pub ground: Texture2D,
    pub outer: Texture2D,
    ground_metal: Texture2D,
    outer_metal: Texture2D,
    brick: Texture2D,
    batch: std::cell::RefCell<Batch>,
    pbr: Option<Pbr>,
    /// Real-time sun shadows on or off (settings).
    pub shadows: std::cell::Cell<bool>,
    /// One baked set per arena: 0 = classic, 1 = foundry (gates).
    statics: [Statics; 3],
    tufts: [Vec<Tuft>; 3],
    leaves: Texture2D,
    blades: Texture2D,
    water: Option<Material>,
    crate_tex: Texture2D,
    concrete: Texture2D,
}

const HAZE: Color = Color::new(0.80, 0.88, 0.92, 1.0);
const OUTER_HALF: f32 = 96.0;
const OUTER_TILE: f32 = 8.0;
const WALL_T: f32 = 0.5;
const WALL_H: f32 = 0.78;
/// World length of one repeat of the brick texture (four bricks wide).
const BRICK_TILE: f32 = 3.8;

impl Scene {
    pub fn new() -> Scene {
        let pbr = Pbr::new();
        PBR_ACTIVE.store(pbr.is_some(), std::sync::atomic::Ordering::Relaxed);
        let mut sc = Scene {
            pbr,
            shadows: std::cell::Cell::new(true),
            ground: make_ground_texture(),
            outer: make_outer_texture(),
            ground_metal: make_facility_texture(),
            outer_metal: make_facility_outer_texture(),
            brick: make_brick_texture(),
            batch: std::cell::RefCell::new(Batch::new()),
            leaves: Texture2D::from_file_with_format(include_bytes!("../assets/textures/leaves.png"), None),
            blades: Texture2D::from_file_with_format(include_bytes!("../assets/textures/grass.png"), None),
            water: water_material(),
            crate_tex: Texture2D::from_file_with_format(include_bytes!("../assets/textures/crate.png"), None),
            concrete: Texture2D::from_file_with_format(include_bytes!("../assets/textures/concrete.png"), None),
            statics: [empty_statics(), empty_statics(), empty_statics()],
            tufts: [Vec::new(), Vec::new(), Vec::new()],
        };
        let (classic, foundry, facility) = (default_obstacles(), foundry_obstacles(), facility_obstacles());
        sc.statics = [sc.bake(&classic, false), sc.bake(&foundry, false), sc.bake(&facility, true)];
        sc.tufts = [sc.make_tufts(&classic), sc.make_tufts(&foundry), Vec::new()];
        sc
    }

    /// Builds every static mesh once.
    fn bake(&self, obstacles: &[Obstacle], metal: bool) -> Statics {
        let mut b = Batch::capturing();
        b.mat(if metal { 0.45 } else { 0.8 }, if metal { 0.6 } else { 0.0 });
        if metal {
            self.hazard_border(&mut b);
        } else {
            self.scenery_static(&mut b);
            self.boundary_line(&mut b);
        }
        self.edge_curb(&mut b, metal);
        for (i, o) in obstacles.iter().enumerate() {
            self.draw_obstacle(&mut b, o, i);
        }
        Statics {
            foliage: {
                let mut q = Vec::new();
                for (i, o) in obstacles.iter().enumerate().filter(|(_, o)| o.kind == ObstacleKind::Tree) {
                    canopy(&mut q, w3(o.x + o.w / 2.0, o.y + o.h / 2.0, 1.55), 1.05, 1.0, i as i32);
                }
                if !metal {
                    for k in 0..64 {
                        let (x, z) = ((hash(k, 1, 61) - 0.5) * 156.0, (hash(k, 2, 61) - 0.5) * 128.0);
                        if x.abs() < ARENA_W / UNIT / 2.0 + 4.5 && z.abs() < ARENA_H / UNIT / 2.0 + 4.5 {
                            continue;
                        }
                        let s = 0.8 + 0.7 * hash(k, 3, 61);
                        canopy(&mut q, vec3(x, 2.4 * s, z), 1.5 * s, 0.8 + 0.3 * hash(k, 4, 61), 100 + k);
                    }
                }
                cards(&q, &self.leaves)
            },
            sky: self.sky_mesh(metal),
            outer: self.outer_meshes(metal),
            solid: b.finish(),
            brick: Vec::new(),
            layout: obstacles.iter().map(|o| (o.x, o.y, o.w, o.h)).collect(),
        }
    }

    fn make_tufts(&self, obstacles: &[Obstacle]) -> Vec<Tuft> {
        let mut v = Vec::new();
        for k in 0..if cfg!(target_os = "android") { 400 } else { 650 } {
            let x = 18.0 + hash(k, 1, 70) * (ARENA_W - 36.0);
            let y = 18.0 + hash(k, 2, 70) * (ARENA_H - 36.0);
            if obstacles.iter().any(|o| x > o.x - 14.0 && x < o.x + o.w + 14.0 && y > o.y - 14.0 && y < o.y + o.h + 14.0) {
                continue;
            }
            v.push(Tuft { x, y, tone: 0.85 + 0.3 * hash(k, 3, 70), a0: hash(k, 4, 70) * 6.0, h: 0.16 + 0.12 * hash(k, 5, 70) });
        }
        v
    }

    fn same_layout(world: &World, st: &Statics) -> bool {
        world.obstacles.len() == st.layout.len() && world.obstacles.iter().zip(&st.layout).all(|(o, l)| (o.x, o.y, o.w, o.h) == *l)
    }

    /// Everything that moves or carries game state: gates, pickups, flags, tanks.
    fn draw_actors(&self, b: &mut Batch, world: &World, time: f32, tracks: &TrackAnim, hide_pips_of: Option<u32>, eye: Vec3) {
        self.draw_gates(b, world, time);
        for p in &world.pickups {
            self.draw_pickup(b, p, time);
        }
        if world.ctf.is_some() {
            self.draw_ctf(b, world, time);
        }
        for t in world.tanks.iter() {
            let k = index_in_team(world, t.id);
            // distant tanks are tiny on screen: skip the fine details
            let hi = (eye - w3(t.x, t.y, 0.0)).length() < 16.0;
            b.mat(0.5, 0.3);
            self.draw_tank(b, t, k, time, tracks.get(t.id), tracks.fx(t.id), tracks.recoil(t.id), hide_pips_of != Some(t.id), hi);
        }
        b.mat(0.75, 0.0);
    }

    /// Cues that live in the world instead of on the HUD: ammo / reload / boost rings on the
    /// ground behind your tank, smoke from damaged tanks, exhaust flames and dust when
    /// driving hard.
    fn draw_cues(&self, b: &mut Batch, world: &World, time: f32, tracks: &TrackAnim, mine: Option<u32>) {
        for t in world.tanks.iter().filter(|t| t.alive) {
            let fx = tracks.fx(t.id);
            let base = w3(t.x, t.y, 0.0);
            let fwd = vec3(t.angle.cos(), 0.0, t.angle.sin());
            let side = vec3(-fwd.z, 0.0, fwd.x);
            let seed = t.id as f32 * 1.7;

            // damage: dark smoke, thicker the closer the tank is to dying
            let frac = t.hp as f32 / t.max_hp() as f32;
            if frac <= 0.5 {
                let n = if frac > 0.34 { 3 } else { 5 };
                for i in 0..n {
                    let ph = (time * 0.7 + i as f32 / n as f32 + seed).fract();
                    let drift = vec3((seed + i as f32 * 2.3).sin() * 0.25, 0.0, (seed + i as f32 * 1.1).cos() * 0.25);
                    let p = base + vec3(0.0, 0.55 + ph * 1.3, 0.0) + drift * ph - fwd * (fx.speed / UNIT) * 0.12 * ph;
                    let g = 0.16 + 0.1 * ph;
                    b.sphere_n(p, 0.1 + 0.2 * ph, 1.0, Color::new(g, g, g, 0.55 * (1.0 - ph)), 4, 6);
                }
            }

            // hard driving: exhaust flames when boosting, dust off the tracks
            let v = fx.speed;
            if v > stats(t.kind).speed * 1.25 {
                let flick = 0.7 + 0.3 * (time * 40.0 + seed).sin();
                for sd in [-1.0f32, 1.0] {
                    let p = base + vec3(0.0, 0.34, 0.0) - fwd * 0.62 + side * (sd * 0.18);
                    b.sphere_n(p - fwd * 0.1, 0.1 * flick, 1.0, Color::new(1.0, 0.55, 0.15, 0.9), 4, 6);
                    b.sphere_n(p - fwd * 0.3, 0.06 * flick, 1.0, Color::new(1.0, 0.85, 0.4, 0.8), 4, 6);
                }
            }
            if v.abs() > 35.0 && world.arena != 2 {
                let amt = ((v.abs() - 35.0) / 90.0).clamp(0.0, 1.0);
                for sd in [-1.0f32, 1.0] {
                    for i in 0..3 {
                        let ph = (time * 1.6 + i as f32 / 3.0 + sd * 0.17 + seed).fract();
                        let p = base + side * (sd * 0.36) - fwd * (0.45 + ph * 0.9 * v.signum()) + vec3(0.0, 0.06 + ph * 0.3, 0.0);
                        b.sphere_n(p, 0.07 + 0.12 * ph, 1.0, Color::new(0.62, 0.55, 0.42, 0.4 * amt * (1.0 - ph)), 4, 6);
                    }
                }
            }

            // your own tank's state, mounted on its rear deck
            if mine == Some(t.id) {
                let deck = base + vec3(0.0, 0.6, 0.0) - fwd * 0.5;
                let maxa = t.max_ammo().max(1);
                for i in 0..maxa {
                    let off = (i as f32 - (maxa as f32 - 1.0) / 2.0) * (0.6 / maxa as f32);
                    let col = if i < t.ammo { Color::new(0.95, 0.75, 0.25, 1.0) } else { Color::new(0.12, 0.1, 0.08, 1.0) };
                    b.box_y(deck + side * off, vec3(0.16, 0.07, 0.06), -t.angle, col);
                }
                // one lamp: dim while reloading, then it warms to green; amber when boost is spent
                let ready = if t.reload > 0.0 { (1.0 - t.reload / t.reload_time()).clamp(0.0, 1.0) * 0.6 } else { 1.0 };
                let tired = 1.0 - t.stamina.clamp(0.0, 1.0);
                b.sphere_n(deck - fwd * 0.14, 0.05, 1.0, Color::new(ready * tired, ready, 0.15, 1.0), 4, 6);
            }
        }
    }

    /// Switches to the lit material for things drawn outside `draw_world` (the garage).
    pub fn begin_preview(&self, cam: &Camera3D) {
        if let Some(p) = &self.pbr {
            p.use_main(cam.position, &pbr::look(false), Mat4::IDENTITY, false, (0.9, 0.0));
        }
    }

    pub fn end_preview(&self) {
        if let Some(p) = &self.pbr {
            p.end_main();
        }
    }

    pub fn draw_world(&self, world: &World, time: f32, tracks: &TrackAnim, aim: Option<&(Vec<(f32, f32)>, bool)>, hide_pips_of: Option<u32>, cam: &Camera3D) {
        let t0 = std::time::Instant::now();
        let eye = cam.position;
        let ai = (world.arena % ARENAS) as usize;
        let st = &self.statics[ai];
        let (hw, hh) = (ARENA_W / UNIT / 2.0, ARENA_H / UNIT / 2.0);
        let lk = pbr::look(ai == 2);
        let custom = !Self::same_layout(world, st);

        // ---- sun shadow map: everything that stands up, seen from the sun ----
        let mut light_vp = Mat4::IDENTITY;
        let mut shadows = false;
        if let Some(p) = &self.pbr {
            let (lcam, m) = p.light_camera(lk.sun_dir, hw, hh);
            light_vp = m;
            if self.shadows.get() {
                shadows = true;
            }
            static FRAME: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if shadows && FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 2 == 0 {
                p.begin_shadow_pass(&lcam);
                for m in st.solid.iter().chain(&st.brick) {
                    draw_mesh(m);
                }
                let mut b = self.batch.borrow_mut();
                b.no_blobs = true;
                if custom {
                    for (i, o) in world.obstacles.iter().enumerate() {
                        self.draw_obstacle(&mut b, o, i);
                    }
                }
                self.draw_actors(&mut b, world, time, tracks, hide_pips_of, eye);
                b.flush();
                b.no_blobs = false;
                drop(b);
                p.end_shadow_pass();
                set_camera(cam);
            }
        }

        // the sky first, unlit: everything drawn after it is nearer and covers it
        draw_mesh(&st.sky);
        if let Some(p) = &self.pbr {
            p.use_main(eye, &lk, light_vp, shadows, lk.floor);
        }

        // opaque things: floor and meadow first
        let floor = if ai == 2 { &self.ground_metal } else { &self.ground };
        draw_plane(vec3(0.0, 0.0, 0.0), vec2(hw, hh), Some(floor), WHITE);
        for m in st.outer.iter().chain(&st.solid).chain(&st.brick) {
            draw_mesh(m);
        }
        PROF_CALLS.fetch_add((st.outer.len() + st.solid.len() + st.brick.len()) as u64, std::sync::atomic::Ordering::Relaxed);
        for m in st.solid.iter().chain(&st.outer).chain(&st.brick) {
            PROF_VERTS.fetch_add(m.vertices.len() as u64, std::sync::atomic::Ordering::Relaxed);
        }

        if let Some(p) = &self.pbr {
            p.use_cutout();
        }
        for m in &st.foliage {
            draw_mesh(m);
        }
        if let Some(p) = &self.pbr {
            p.use_solid();
        }
        self.skins(&world.obstacles);

        let mut b = self.batch.borrow_mut();
        b.no_blobs = shadows;
        if custom {
            // a custom layout (tests): draw obstacles the slow way
            for (i, o) in world.obstacles.iter().enumerate() {
                self.draw_obstacle(&mut b, o, i);
            }
        }
        if let Some(p) = &self.pbr {
            p.use_cutout();
        }
        self.draw_grass(&mut b, time, ai);
        if let Some(p) = &self.pbr {
            p.use_solid();
        }
        self.draw_actors(&mut b, world, time, tracks, hide_pips_of, eye);
        b.flush();
        b.no_blobs = false;
        if let Some(p) = &self.pbr {
            p.end_main();
        }

        // glowing and flat things are not lit
        if ai != 2 {
            self.draw_clouds(&mut b, time);
        }
        for bl in &world.bullets {
            // a streak, not a ball: the tail fades so you can see which way it is flying
            let pos = w3(bl.x, bl.y, 0.6);
            b.sphere_n(pos, 0.11, 1.0, Color::new(1.0, 0.85, 0.3, 1.0), 4, 6);
            let back = vec3(-bl.vx, 0.0, -bl.vy).normalize_or_zero();
            for (d, r, a) in [(0.2f32, 0.085f32, 0.8f32), (0.4, 0.065, 0.5), (0.62, 0.045, 0.28)].iter() {
                b.sphere_n(pos + back * *d, *r, 1.0, Color::new(1.0, 0.6, 0.2, *a), 4, 6);
            }
        }
        self.draw_cues(&mut b, world, time, tracks, hide_pips_of);
        if let Some((pts, hit)) = aim {
            self.draw_aim_line(&mut b, pts, *hit);
        }
        b.flush();
        drop(b);

        if let Some(m) = &self.water {
            m.set_uniform("CamPos", eye);
            m.set_uniform("Time", time);
            gl_use_material(m);
            for o in world.obstacles.iter().filter(|o| matches!(o.kind, ObstacleKind::Pond | ObstacleKind::Mud)) {
                let mud = o.kind == ObstacleKind::Mud;
                m.set_uniform("Mud", if mud { 1.0f32 } else { 0.0 });
                let (w, d) = (o.w / UNIT + 0.3, o.h / UNIT + 0.3);
                let c = w3(o.x + o.w / 2.0, o.y + o.h / 2.0, if mud { 0.018 } else { 0.025 });
                draw_mesh(&Mesh {
                    vertices: [(0.0f32, 0.0f32), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].iter().map(|&(u, v)| Vertex::new2(c + vec3((u - 0.5) * w, 0.0, (v - 0.5) * d), vec2(u, v), WHITE)).collect(),
                    indices: vec![0, 1, 2, 0, 2, 3],
                    texture: None,
                });
            }
            gl_use_default_material();
        }

        // translucent things last
        for p in &world.pickups {
            let (r, g, bl) = p.kind.rgb();
            draw_sphere(w3(p.x, p.y, 0.02), 0.5, None, Color::new(r, g, bl, 0.18));
        }
        for t in world.tanks.iter().filter(|t| t.alive && t.shield_t > 0.0) {
            let pulse = 0.22 + 0.08 * (time * 8.0).sin();
            draw_sphere(w3(t.x, t.y, 0.4), 0.78, None, Color::new(0.35, 0.75, 1.0, pulse));
        }
        PROF_NS.fetch_add(t0.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
    }

    /// Dotted trajectory of the next shot, fading with each bounce, ending in
    /// a marker that turns red when the shot would land on an enemy.
    fn draw_aim_line(&self, b: &mut Batch, pts: &[(f32, f32)], hit: bool) {
        let mut carry = 0.0f32;
        for (leg, w) in pts.windows(2).enumerate() {
            let ((ax, ay), (bx, by)) = (w[0], w[1]);
            let len = (bx - ax).hypot(by - ay);
            let alpha = [0.95, 0.6, 0.4, 0.3][leg.min(3)];
            let mut d = carry;
            while d < len {
                let t = d / len;
                b.box_y(w3(ax + (bx - ax) * t, ay + (by - ay) * t, 0.62), vec3(0.06, 0.06, 0.06), 0.0, Color::new(1.0, 0.95, 0.5, alpha));
                d += 16.0;
            }
            carry = d - len;
        }
        if let Some(&(x, y)) = pts.last() {
            let col = if hit { Color::new(1.0, 0.25, 0.2, 1.0) } else { Color::new(1.0, 1.0, 1.0, 0.8) };
            b.sphere(w3(x, y, 0.62), if hit { 0.17 } else { 0.11 }, 1.0, col);
        }
    }

    /// A painted line along the edge of the arena: no fence, just a clear sign of where play stops.
    fn boundary_line(&self, b: &mut Batch) {
        let (hw, hh) = (ARENA_W / UNIT / 2.0, ARENA_H / UNIT / 2.0);
        let col = Color::new(0.95, 0.93, 0.82, 1.0);
        let t = 0.14;
        b.box_q(vec3(0.0, 0.012, -hh + t / 2.0), vec3(hw * 2.0, 0.02, t), Quat::IDENTITY, col);
        b.box_q(vec3(0.0, 0.012, hh - t / 2.0), vec3(hw * 2.0, 0.02, t), Quat::IDENTITY, col);
        b.box_q(vec3(-hw + t / 2.0, 0.012, 0.0), vec3(t, 0.02, hh * 2.0), Quat::IDENTITY, col);
        b.box_q(vec3(hw - t / 2.0, 0.012, 0.0), vec3(t, 0.02, hh * 2.0), Quat::IDENTITY, col);
    }

    /// A low solid kerb just outside the playfield. Tanks and bullets really do stop at
    /// the edge, so the edge has to look like something (phones show a lot of floor
    /// beyond it); shots that bounce here visibly hit a wall.
    fn edge_curb(&self, b: &mut Batch, metal: bool) {
        let (hw, hh) = (ARENA_W / UNIT / 2.0, ARENA_H / UNIT / 2.0);
        let (t, h) = (0.45, 0.42);
        let col = if metal { Color::new(0.30, 0.33, 0.38, 1.0) } else { Color::new(0.55, 0.52, 0.47, 1.0) };
        b.box_q(vec3(0.0, h / 2.0, -hh - t / 2.0), vec3(hw * 2.0 + t * 2.0, h, t), Quat::IDENTITY, col);
        b.box_q(vec3(0.0, h / 2.0, hh + t / 2.0), vec3(hw * 2.0 + t * 2.0, h, t), Quat::IDENTITY, col);
        b.box_q(vec3(-hw - t / 2.0, h / 2.0, 0.0), vec3(t, h, hh * 2.0), Quat::IDENTITY, col);
        b.box_q(vec3(hw + t / 2.0, h / 2.0, 0.0), vec3(t, h, hh * 2.0), Quat::IDENTITY, col);
    }

    /// Yellow and black hazard blocks all round the edge of the Facility floor.
    fn hazard_border(&self, b: &mut Batch) {
        let (hw, hh) = (ARENA_W / UNIT / 2.0, ARENA_H / UNIT / 2.0);
        let t = 0.7;
        let col = |i: i32| if i % 2 == 0 { Color::new(0.95, 0.78, 0.1, 1.0) } else { Color::new(0.12, 0.12, 0.13, 1.0) };
        let nx = (hw * 2.0 / t).round() as i32;
        let nz = (hh * 2.0 / t).round() as i32;
        let (sx, sz) = (hw * 2.0 / nx as f32, hh * 2.0 / nz as f32);
        for i in 0..nx {
            let x = -hw + (i as f32 + 0.5) * sx;
            b.box_q(vec3(x, 0.014, -hh + t / 2.0), vec3(sx, 0.03, t), Quat::IDENTITY, col(i));
            b.box_q(vec3(x, 0.014, hh - t / 2.0), vec3(sx, 0.03, t), Quat::IDENTITY, col(i));
        }
        for j in 1..nz - 1 {
            let z = -hh + (j as f32 + 0.5) * sz;
            b.box_q(vec3(-hw + t / 2.0, 0.014, z), vec3(t, 0.03, sz), Quat::IDENTITY, col(j));
            b.box_q(vec3(hw - t / 2.0, 0.014, z), vec3(t, 0.03, sz), Quat::IDENTITY, col(j));
        }
    }

    /// Machine gates: a barrel in the owner's colour that glows just before each shot.
    fn draw_gates(&self, b: &mut Batch, world: &World, time: f32) {
        for g in &world.gates {
            let col = team_color(g.team, 0);
            let c = w3(g.x, g.y, 0.0);
            // collar and team cap on the housing
            b.box_y(vec3(c.x, 0.7, c.z), vec3(0.62, 0.1, 0.62), 0.0, col);
            let q = Quat::from_rotation_y(-g.angle);
            let dir = vec3(g.angle.cos(), 0.0, g.angle.sin());
            // twin barrels side by side, the shot leaves between them
            let side = vec3(-dir.z, 0.0, dir.x) * 0.13;
            for sgn in [-1.0f32, 1.0] {
                b.box_q(vec3(c.x, 0.9, c.z) + dir * 0.55 + side * sgn, vec3(1.0, 0.16, 0.16), q, Color::new(0.22, 0.23, 0.25, 1.0));
            }
            b.box_q(vec3(c.x, 0.9, c.z) + dir * 0.15, vec3(0.45, 0.34, 0.5), q, col);
            if g.charging() {
                let k = 1.0 - g.timer / crate::sim::GATE_WARN;
                let pulse = 0.12 + 0.2 * k + 0.03 * (time * 30.0).sin();
                b.sphere_n(vec3(c.x, 0.9, c.z) + dir * 1.12, pulse, 1.0, Color::new(1.0, 0.55 + 0.4 * k, 0.2 + 0.6 * k, 1.0), 4, 7);
            }
        }
    }

    /// The brick faces of the wall: a few textured quads instead of hundreds of boxes.
    fn brick_wall_meshes(&self) -> Vec<Mesh> {
        let (hw, hh) = (ARENA_W / UNIT / 2.0, ARENA_H / UNIT / 2.0);
        let t = WALL_T;
        let mut verts: Vec<Vertex> = Vec::new();
        let mut idx: Vec<u16> = Vec::new();
        // (centre x, centre z, length, along_x)
        let sides = [(0.0f32, -hh - t / 2.0, hw * 2.0 + t * 2.0, true), (0.0, hh + t / 2.0, hw * 2.0 + t * 2.0, true), (-hw - t / 2.0, 0.0, hh * 2.0, false), (hw + t / 2.0, 0.0, hh * 2.0, false)];
        for &(cx, cz, len, along_x) in sides.iter() {
            let (d, n) = if along_x { (Vec3::X, Vec3::Z) } else { (Vec3::Z, Vec3::X) };
            for sign in [-1.0f32, 1.0] {
                let normal = n * sign;
                let tint = shade(WHITE, light(normal));
                let mut s0 = -len / 2.0;
                while s0 < len / 2.0 - 1e-4 {
                    let s1 = (s0 + BRICK_TILE).min(len / 2.0);
                    let u1 = (s1 - s0) / BRICK_TILE;
                    let c = vec3(cx, 0.0, cz) + normal * (t / 2.0);
                    let (p0, p1) = (c + d * s0, c + d * s1);
                    let base = verts.len() as u16;
                    for (pt, uv) in [(p0, vec2(0.0, 1.0)), (p1, vec2(u1, 1.0)), (p1 + Vec3::Y * WALL_H, vec2(u1, 0.0)), (p0 + Vec3::Y * WALL_H, vec2(0.0, 0.0))] {
                        verts.push(Vertex::new2(pt, uv, tint));
                    }
                    idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
                    s0 = s1;
                }
            }
        }
        vec![Mesh { vertices: verts, indices: idx, texture: Some(self.brick.clone()) }]
    }

    /// Gradient sky dome with a warm glow around the sun.
    fn sky_mesh(&self, metal: bool) -> Mesh {
        let sun = vec3(-0.35, 0.8, 0.5).normalize();
        let (haze, zenith) = if metal { (Color::new(0.07, 0.09, 0.13, 1.0), Color::new(0.03, 0.04, 0.07, 1.0)) } else { (HAZE, Color::new(0.20, 0.42, 0.78, 1.0)) };
        let elev = [-0.35f32, 0.0, 0.06, 0.16, 0.32, 0.55, 0.85, 1.15, 1.45, FRAC_PI_2];
        let segs = 36usize;
        let r = 400.0;
        let mut v = Vec::new();
        for &e in &elev {
            for j in 0..=segs {
                let a = TAU * j as f32 / segs as f32;
                let dir = vec3(e.cos() * a.cos(), e.sin(), e.cos() * a.sin());
                let up = e.sin().max(0.0).powf(0.6);
                let mut c = mix(haze, zenith, up);
                let glow = dir.dot(sun).max(0.0).powi(12) * if metal { 0.0 } else { 0.35 };
                c = Color::new((c.r + glow).min(1.0), (c.g + glow * 0.85).min(1.0), (c.b + glow * 0.5).min(1.0), 1.0);
                v.push(Vertex::new2(dir * r, vec2(0., 0.), c));
            }
        }
        let mut idx = Vec::new();
        for i in 0..elev.len() - 1 {
            for j in 0..segs {
                let a = (i * (segs + 1) + j) as u16;
                let b = a + (segs + 1) as u16;
                idx.extend_from_slice(&[a, b, a + 1, a + 1, b, b + 1]);
            }
        }
        Mesh { vertices: v, indices: idx, texture: None }
    }

    /// Endless-looking meadow around the arena: a repeated seamless texture
    /// that fades into the haze at the horizon.
    fn outer_meshes(&self, metal: bool) -> Vec<Mesh> {
        let (hw, hh) = (ARENA_W / UNIT / 2.0, ARENA_H / UNIT / 2.0);
        let n = (OUTER_HALF * 2.0 / OUTER_TILE) as i32;
        let fog = |x: f32, z: f32| {
            let d = x.hypot(z);
            let t = ((d - 26.0) / (OUTER_HALF - 26.0)).clamp(0.0, 1.0);
            mix(WHITE, if metal { Color::new(0.07, 0.09, 0.13, 1.0) } else { Color::new(0.74, 0.86, 0.92, 1.0) }, t * t)
        };
        let mut v = Vec::with_capacity((n * n * 4) as usize);
        for iz in 0..n {
            for ix in 0..n {
                let (x0, z0) = (-OUTER_HALF + ix as f32 * OUTER_TILE, -OUTER_HALF + iz as f32 * OUTER_TILE);
                // tiles hidden under the arena floor are never drawn
                if x0 >= -hw && x0 + OUTER_TILE <= hw && z0 >= -hh && z0 + OUTER_TILE <= hh {
                    continue;
                }
                for (dx, dz, u, w) in [(0.0, 0.0, 0.0, 0.0), (1.0, 0.0, 1.0, 0.0), (1.0, 1.0, 1.0, 1.0), (0.0, 1.0, 0.0, 1.0)] {
                    let (x, z) = (x0 + dx * OUTER_TILE, z0 + dz * OUTER_TILE);
                    v.push(Vertex::new2(vec3(x, -0.04, z), vec2(u, w), fog(x, z)));
                }
            }
        }
        // stay under macroquad's per-mesh limits
        let per = 200usize;
        let quads = v.len() / 4;
        (0..(quads + per - 1) / per)
            .map(|chunk| {
                let (a, e) = (chunk * per, ((chunk + 1) * per).min(quads));
                let verts = v[a * 4..e * 4].to_vec();
                let ind: Vec<u16> = (0..(e - a) as u16).flat_map(|q| [q * 4, q * 4 + 1, q * 4 + 2, q * 4, q * 4 + 2, q * 4 + 3]).collect();
                Mesh { vertices: verts, indices: ind, texture: Some(if metal { self.outer_metal.clone() } else { self.outer.clone() }) }
            })
            .collect()
    }

    /// Hills on the horizon, trees, bushes, boulders and drifting clouds.
    fn scenery_static(&self, b: &mut Batch) {
        // hills hide the edge of the meadow
        for k in 0..22 {
            let a = TAU * (k as f32 + 0.4 * hash(k, 1, 60)) / 22.0;
            let rad = OUTER_HALF + 6.0 + 22.0 * hash(k, 2, 60);
            let r = 30.0 + 26.0 * hash(k, 3, 60);
            let tone = 0.85 + 0.2 * hash(k, 4, 60);
            let col = Color::new(0.38 * tone, 0.55 * tone, 0.42 * tone, 1.0);
            b.sphere_n(vec3(a.cos() * rad, -r * 0.18, a.sin() * rad), r, 0.42 + 0.2 * hash(k, 5, 60), col, 4, 9);
        }
        // trees (rounded and pine-like)
        for k in 0..64 {
            let x = (hash(k, 1, 61) - 0.5) * 2.0 * 78.0;
            let z = (hash(k, 2, 61) - 0.5) * 2.0 * 64.0;
            if x.abs() < ARENA_W / UNIT / 2.0 + 4.5 && z.abs() < ARENA_H / UNIT / 2.0 + 4.5 {
                continue;
            }
            let s = 0.8 + 0.7 * hash(k, 3, 61);
            let tone = 0.8 + 0.4 * hash(k, 4, 61);
            b.shadow(vec3(x + 0.5 * s, 0.01, z + 0.4 * s), 1.4 * s, 1.1 * s, 0.0);
            b.box_y(vec3(x, 0.9 * s, z), vec3(0.34 * s, 1.8 * s, 0.34 * s), 0.0, Color::new(0.36, 0.25, 0.16, 1.0));
            
        }
        // bushes and boulders near the walls
        for k in 0..46 {
            let x = (hash(k, 1, 62) - 0.5) * 2.0 * 46.0;
            let z = (hash(k, 2, 62) - 0.5) * 2.0 * 30.0;
            if x.abs() < ARENA_W / UNIT / 2.0 + 1.6 && z.abs() < ARENA_H / UNIT / 2.0 + 1.6 {
                continue;
            }
            let s = 0.4 + 0.5 * hash(k, 3, 62);
            if hash(k, 4, 62) > 0.35 {
                let g = 0.8 + 0.4 * hash(k, 5, 62);
                b.shadow(vec3(x + 0.2, 0.01, z + 0.2), 0.9 * s, 0.8 * s, 0.0);
                b.sphere_n(vec3(x, 0.35 * s, z), 0.8 * s, 0.7, Color::new(0.16 * g, 0.38 * g, 0.12 * g, 1.0), 4, 7);
                b.sphere_n(vec3(x + 0.5 * s, 0.28 * s, z + 0.2 * s), 0.55 * s, 0.7, Color::new(0.2 * g, 0.44 * g, 0.14 * g, 1.0), 4, 7);
            } else {
                let g = 0.8 + 0.3 * hash(k, 5, 62);
                b.box_y(vec3(x, 0.25 * s, z), vec3(1.1 * s, 0.5 * s, 0.8 * s), hash(k, 6, 62) * 3.0, Color::new(0.5 * g, 0.5 * g, 0.52 * g, 1.0));
            }
        }
    }

    /// Slowly drifting clouds (the only moving scenery).
    fn draw_clouds(&self, b: &mut Batch, time: f32) {
        for k in 0..9 {
            let a = TAU * hash(k, 1, 63);
            let rad = 120.0 + 200.0 * hash(k, 2, 63);
            let drift = time * (0.5 + 0.5 * hash(k, 3, 63));
            let (cx, cz) = (a.cos() * rad + drift, a.sin() * rad);
            let cx = (cx + 330.0).rem_euclid(660.0) - 330.0;
            let h = 70.0 + 50.0 * hash(k, 4, 63);
            let r = 16.0 + 14.0 * hash(k, 5, 63);
            for (dx, dz, f) in [(0.0, 0.0, 1.0), (r * 0.9, r * 0.2, 0.7)] {
                b.sphere_n(vec3(cx + dx, h, cz + dz), r * f, 0.28, Color::new(1.0, 1.0, 1.0, 1.0), 4, 8);
            }
        }
    }

    /// Swaying tufts of grass scattered over the arena floor.
    /// Textured faces for crates and concrete barriers.
    fn skins(&self, obstacles: &[Obstacle]) {
        let (mut wood, mut stone) = (Vec::new(), Vec::new());
        for (i, o) in obstacles.iter().enumerate() {
            let c = w3(o.x + o.w / 2.0, o.y + o.h / 2.0, 0.0);
            let (w, d) = (o.w / UNIT, o.h / UNIT);
            match o.kind {
                ObstacleKind::Crate => {
                    let n = (w.min(d) / 0.75).round().max(1.0) as i32;
                    let (cw, cd) = (w / n as f32, d / n as f32);
                    for x in 0..n {
                        for z in 0..n {
                            let at = c + vec3((x as f32 + 0.5) * cw - w / 2.0, 0.0, (z as f32 + 0.5) * cd - d / 2.0);
                            textured_box(&mut wood, at, vec3(cw - 0.04, 0.62, cd - 0.04), 0.0, 0.85 + 0.15 * hash(x + i as i32, z, 21));
                        }
                    }
                    textured_box(&mut wood, c + vec3(0.0, 0.62, 0.0), vec3(w * 0.5, 0.5, d * 0.5), 0.3, 1.0);
                }
                ObstacleKind::Block => textured_box(&mut stone, c, vec3(w, 0.68, d), 0.0, 1.0),
                _ => {}
            }
        }
        for m in cards(&wood, &self.crate_tex).into_iter().chain(cards(&stone, &self.concrete)) {
            draw_mesh(&m);
        }
    }

    fn draw_grass(&self, _b: &mut Batch, time: f32, ai: usize) {
        let mut q = Vec::new();
        for tf in &self.tufts[ai] {
            let p = w3(tf.x, tf.y, 0.0);
            let sway = (time * 1.6 + tf.x * 0.05 + tf.y * 0.03).sin() * 0.05;
            for k in 0..2 {
                let a = tf.a0 + k as f32 * 1.57;
                let right = vec3(a.cos(), 0.0, a.sin()) * tf.h * 1.2;
                q.push(card(p, right, vec3(sway, tf.h * 1.7, sway * 0.5), Vec3::Y, Color::new(tf.tone, tf.tone, tf.tone * 0.9, 1.0)));
            }
        }
        for m in cards(&q, &self.blades) {
            draw_mesh(&m);
        }
    }

    fn draw_obstacle(&self, b: &mut Batch, o: &Obstacle, idx: usize) {
        let (cx, cy) = (o.x + o.w / 2.0, o.y + o.h / 2.0);
        let (w, d) = (o.w / UNIT, o.h / UNIT);
        match o.kind {
            ObstacleKind::Rock => {
                // lumpy boulders with pebbles round the foot
                for k in 0..11 {
                    let h = |n| hash(idx as i32, k * 7 + n, 9);
                    let big = k < 4;
                    let a = h(0) * TAU;
                    let reach = if big { 0.22 } else { 0.62 };
                    let rr = if big { 0.34 + 0.16 * h(1) } else { 0.07 + 0.08 * h(1) };
                    let sh = 0.38 + 0.18 * h(2);
                    let at = w3(cx, cy, rr * 0.5) + vec3(a.cos() * w * reach, 0.0, a.sin() * d * reach);
                    b.sphere_n(at, rr * w.min(d).max(0.8), 0.7 + 0.3 * h(3), Color::new(sh, sh, sh * 0.96, 1.0), 4, 6);
                }
            }
            ObstacleKind::Crate | ObstacleKind::Block => {} // textured, see `skins`
            ObstacleKind::Pond => {
                let c = w3(cx, cy, 0.0);
                for k in 0..7 {
                    let a = k as f32 * 0.9 + idx as f32;
                    let (rx, rz) = (c.x + a.cos() * (w / 2.0 + 0.05), c.z + a.sin() * (d / 2.0 + 0.05));
                    b.box_y(vec3(rx, 0.1, rz), vec3(0.025, 0.2, 0.025), 0.0, Color::new(0.35, 0.5, 0.2, 1.0)); // reeds
                }
            }
            ObstacleKind::Mud => {} // drawn with the water shader
            ObstacleKind::Tree => {
                let c = w3(cx, cy, 0.0);
                let g = 0.85 + 0.3 * hash(idx as i32, 3, 24);
                b.shadow(vec3(c.x + 0.3, 0.01, c.z + 0.25), 0.8, 0.65, 0.0);
                b.box_y(vec3(c.x, 0.5, c.z), vec3(0.3, 1.0, 0.3), 0.0, Color::new(0.38, 0.26, 0.16, 1.0));
            }
            ObstacleKind::Tower => {
                let c = w3(cx, cy, 0.0);
                let wood = Color::new(0.46, 0.32, 0.2, 1.0);
                for (dx, dz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    b.box_y(vec3(c.x + dx * w * 0.4, 1.15, c.z + dz * d * 0.4), vec3(0.14, 2.3, 0.14), 0.0, wood);
                }
                for (y, ex) in [(0.6f32, 1.0f32), (1.4, 0.85)] {
                    b.box_y(vec3(c.x, y, c.z - d * 0.4), vec3(w * ex * 0.8, 0.07, 0.05), 0.0, shade(wood, 0.85));
                    b.box_y(vec3(c.x, y, c.z + d * 0.4), vec3(w * ex * 0.8, 0.07, 0.05), 0.0, shade(wood, 0.85));
                }
                b.box_y(vec3(c.x, 2.35, c.z), vec3(w * 1.05, 0.1, d * 1.05), 0.0, shade(wood, 0.9)); // platform
                for sd in [-1.0f32, 1.0] {
                    b.box_y(vec3(c.x, 2.55, c.z + sd * d * 0.5), vec3(w * 1.05, 0.3, 0.05), 0.0, wood);
                    b.box_y(vec3(c.x + sd * w * 0.5, 2.55, c.z), vec3(0.05, 0.3, d * 1.05), 0.0, wood);
                }
                b.box_y(vec3(c.x, 3.05, c.z), vec3(w * 1.2, 0.08, d * 1.2), 0.0, Color::new(0.6, 0.2, 0.15, 1.0)); // roof
                b.box_y(vec3(c.x, 3.2, c.z), vec3(w * 0.7, 0.14, d * 0.7), 0.0, Color::new(0.68, 0.24, 0.18, 1.0));
                for (dx, dz) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    b.box_y(vec3(c.x + dx * w * 0.5, 2.7, c.z + dz * d * 0.5), vec3(0.06, 0.7, 0.06), 0.0, wood);
                }
                b.shadow(vec3(c.x + 0.6, 0.01, c.z + 0.5), w * 0.8, d * 0.8, 0.0);
            }
            ObstacleKind::Sandbag => {
                let long_x = w >= d;
                let (len, thick) = if long_x { (w, d) } else { (d, w) };
                let n = ((len / 0.5).round() as i32).max(1);
                let cell = len / n as f32;
                for row in 0..2 {
                    let off = if row == 1 { cell / 2.0 } else { 0.0 };
                    let count = if row == 1 { n - 1 } else { n };
                    for i in 0..count.max(0) {
                        let along = -len / 2.0 + cell * (i as f32 + 0.5) + off;
                        let sh = 0.92 + 0.12 * hash(i, row + idx as i32 * 7, 6);
                        let col = Color::new(0.78 * sh, 0.66 * sh, 0.42 * sh, 1.0);
                        let (sx, sz) = if long_x { (cell - 0.04, thick - 0.04) } else { (thick - 0.04, cell - 0.04) };
                        let (px, pz) = if long_x { (along, 0.0) } else { (0.0, along) };
                        let base = w3(cx, cy, 0.0);
                        for o in [-0.26f32, 0.0, 0.26] {
                            let (ox, oz) = if long_x { (o * cell, 0.0) } else { (0.0, o * cell) };
                            b.sphere_n(base + vec3(px + ox, 0.14 + row as f32 * 0.24, pz + oz), thick * 0.45, 0.14 / (thick * 0.45), col, 5, 8);
                        }
                        let _ = (sx, sz);
                    }
                }
            }
        }
    }

    /// Bases, flags and mines for capture the flag.
    fn draw_ctf(&self, b: &mut Batch, world: &World, time: f32) {
        let Some(c) = world.ctf.as_ref() else { return };
        let flat = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
        for (team, f) in c.flags.iter().enumerate() {
            let col = team_color(team as u8, 0);
            let dark = Color::new(col.r * 0.55, col.g * 0.55, col.b * 0.55, 1.0);
            // base pad with a bright ring
            let hp = w3(f.home.0, f.home.1, 0.03);
            b.disc(hp, 1.3, 0.04, flat, dark, col, 0.0, 24);
            b.disc(hp + vec3(0.0, 0.02, 0.0), 1.0, 0.04, flat, Color::new(0.85, 0.85, 0.85, 1.0), Color::new(0.75, 0.75, 0.78, 1.0), 0.0, 20);
            // the flag, standing behind its carrier when taken
            let (mut fx, mut fy, mut tall) = (f.x, f.y, 1.9);
            if let Some(t) = f.carrier.and_then(|id| world.tank(id)) {
                fx -= t.angle.cos() * 14.0;
                fy -= t.angle.sin() * 14.0;
                tall = 2.1;
            }
            let base = w3(fx, fy, 0.0);
            b.box_y(base + vec3(0.0, tall / 2.0, 0.0), vec3(0.07, tall, 0.07), 0.0, Color::new(0.8, 0.8, 0.82, 1.0));
            b.sphere_n(base + vec3(0.0, tall + 0.04, 0.0), 0.07, 1.0, brass_c(), 4, 6);
            for i in 0..5 {
                let w = 0.24;
                let wave = 0.09 * (time * 6.0 - i as f32 * 0.9).sin() * (i as f32 + 1.0) / 3.0;
                let h = 0.72 - i as f32 * 0.07;
                b.box_y(base + vec3(0.12 + i as f32 * w, tall - 0.4, wave), vec3(w, h, 0.03), 0.0, if i == 4 { Color::new(1.0, 1.0, 1.0, 1.0) } else { col });
            }
            // a dropped flag pulses so it is easy to spot and return
            if f.carrier.is_none() && !f.at_home() {
                let r = 0.5 + 0.15 * (time * 5.0).sin();
                b.disc(w3(f.x, f.y, 0.05), r, 0.03, flat, Color::new(1.0, 0.9, 0.3, 1.0), Color::new(1.0, 0.6, 0.2, 1.0), 0.0, 14);
            }
        }
        for m in &c.mines {
            let pos = w3(m.x, m.y, 0.0);
            let team = team_color(m.team, 0);
            let lit = m.armed() && (time * 6.0).sin() > 0.0;
            let iron = Color::new(0.07, 0.07, 0.09, 1.0);
            b.mat(0.3, 0.7);
            b.sphere_n(pos + vec3(0.0, 0.3, 0.0), 0.3, 1.0, iron, 8, 12);
            b.cyl(pos + vec3(0.0, 0.62, 0.0), 0.1, 0.1, Color::new(0.45, 0.45, 0.48, 1.0));
            b.mat(0.8, 0.0);
            for (x, y) in [(0.0, 0.7), (0.04, 0.76), (0.1, 0.8), (0.17, 0.81)] {
                b.box_y(pos + vec3(x, y, 0.0), vec3(0.06, 0.05, 0.04), 0.0, Color::new(0.75, 0.6, 0.35, 1.0));
            }
            let flick = 0.06 + 0.03 * (time * 31.0 + m.id as f32).sin();
            b.sphere_n(pos + vec3(0.22, 0.83, 0.0), flick, 1.0, Color::new(1.0, 0.75, 0.2, 1.0), 4, 6);
            // the painted band shows whose it is; the trigger ring shows where not to drive
            b.cyl(pos + vec3(0.0, 0.3, 0.0), 0.305, 0.07, if lit { Color::new(1.0, 0.15, 0.1, 1.0) } else { team });
            if m.armed() {
                for k in 0..24 {
                    let a = TAU * k as f32 / 24.0;
                    b.box_y(pos + vec3(a.cos(), 0.0, a.sin()) * (crate::ctf::MINE_TRIGGER / UNIT) + vec3(0.0, 0.03, 0.0), vec3(0.1, 0.01, 0.04), -a - FRAC_PI_2, team);
                }
            }
        }
    }

    fn draw_pickup(&self, b: &mut Batch, p: &Pickup, time: f32) {
        let (r, g, bl) = p.kind.rgb();
        let col = Color::new(r, g, bl, 1.0);
        let bob = 0.1 * (time * 3.0 + p.id as f32).sin();
        if p.kind == PickupKind::Mystery {
            // a spinning purple star of two cubes with a white core: "what is it?"
            let c = w3(p.x, p.y, 0.55 + bob);
            b.box_y(c, vec3(0.42, 0.42, 0.42), time * 1.4, col);
            b.box_y(c, vec3(0.42, 0.42, 0.42), time * 1.4 + std::f32::consts::FRAC_PI_4, Color::new(0.55, 0.3, 0.85, 1.0));
            b.sphere_n(c, 0.17, 1.0, Color::new(1.0, 1.0, 1.0, 1.0), 4, 6);
            return;
        }
        let c = w3(p.x, p.y, 0.45 + bob);
        let yaw = time * 1.2;
        let side = vec3(yaw.cos(), 0.0, yaw.sin());
        let white = Color::new(0.95, 0.95, 0.92, 1.0);
        match p.kind {
            PickupKind::Heal => {
                // first-aid case with a red cross on the lid
                b.box_y(c, vec3(0.55, 0.28, 0.4), yaw, white);
                b.box_y(c + vec3(0.0, 0.15, 0.0), vec3(0.3, 0.03, 0.09), yaw, RED);
                b.box_y(c + vec3(0.0, 0.151, 0.0), vec3(0.09, 0.03, 0.3), yaw, RED);
            }
            PickupKind::Ammo | PickupKind::Rapid => {
                let brass = Color::new(0.85, 0.65, 0.22, 1.0);
                for i in -1..=1 {
                    let q = c + side * (i as f32 * 0.17);
                    b.cyl(q, 0.07, 0.34, brass);
                    b.sphere_n(q + vec3(0.0, 0.17, 0.0), 0.069, 1.7, col, 5, 8);
                }
            }
            PickupKind::Shield => {
                b.sphere_n(c, 0.27, 1.2, col, 8, 12);
                b.cyl(c, 0.31, 0.07, white);
            }
            _ => {
                // fuel can
                b.box_y(c, vec3(0.34, 0.46, 0.2), yaw, col);
                b.box_y(c + vec3(0.0, 0.27, 0.0), vec3(0.22, 0.07, 0.07), yaw, col);
                b.cyl(c + side * 0.11 + vec3(0.0, 0.28, 0.0), 0.04, 0.1, white);
            }
        }
    }

    /// A chunky cartoon tank: rolling tracks on real wheels, sloped hull,
    /// fenders, dome turret with a muzzle-braked cannon, headlights,
    /// exhaust, and a waving team flag on the antenna.
    pub fn draw_tank(&self, b: &mut Batch, t: &Tank, k: usize, time: f32, tr: (f32, f32), fx: Fx, recoil: f32, pips: bool, hi: bool) {
        // model scale per class; collision radius stays 0.45
        let S: f32 = match t.kind { 1 => 0.96, 2 => 1.2, _ => 1.1 };
        let q0 = Quat::from_rotation_y(-t.angle);
        // suspension: the hull pitches and rolls on its springs, the turret rides along
        let wt = q0 * Quat::from_rotation_z(fx.pitch) * Quat::from_rotation_x(fx.roll) * q0.inverse();
        let q = wt * q0;
        let base = w3(t.x, t.y, 0.0);
        let at = |l: Vec3| base + q * (l * S);
        let sz = |v: Vec3| v * S;

        b.shadow(base + vec3(0.0, 0.012, 0.0), 0.62 * S, 0.5 * S, t.angle);

        let body = team_color(t.team, k);
        let dark = Color::new(0.13, 0.13, 0.14, 1.0);
        let metal = Color::new(0.30, 0.31, 0.34, 1.0);
        let belt_a = Color::new(0.16, 0.16, 0.17, 1.0);
        let belt_b = Color::new(0.24, 0.24, 0.25, 1.0);

        if !t.alive {
            // burnt-out wreck: no animation, no team colour
            let char_ = Color::new(0.14, 0.14, 0.15, 1.0);
            b.box_q(at(vec3(0.0, 0.2, 0.0)), sz(vec3(0.95, 0.3, 0.7)), q, char_);
            b.box_q(at(vec3(0.1, 0.42, 0.0)), sz(vec3(0.4, 0.14, 0.34)), q * Quat::from_rotation_y(0.5), Color::new(0.2, 0.2, 0.2, 1.0));
            let flicker = 0.5 + 0.5 * (time * 12.0 + t.id as f32).sin();
            b.sphere(at(vec3(0.0, 0.55, 0.0)), 0.09 + 0.05 * flicker, 1.0, Color::new(1.0, 0.45, 0.1, 1.0));
            return;
        }

        // ---- tracks: wheels and belt, one side at a time ----
        let (half_len, wheel_r, belt_r) = (0.33f32, 0.15f32, 0.18f32);
        let straight = half_len * 2.0;
        let perim = 2.0 * straight + TAU * belt_r;
        let segs = if hi { 26usize } else { 14 };
        for (side, phase) in [(-1.0f32, tr.0), (1.0f32, tr.1)] {
            let z = side * TRACK_HALF_GAP;
            let spin = -phase / wheel_r; // forward travel rolls the wheel clockwise
            // belt links riding around the stadium path
            for j in 0..segs {
                let s = (j as f32 * perim / segs as f32 + phase).rem_euclid(perim);
                let (px, py, pitch) = if s < straight {
                    (-half_len + s, 2.0 * belt_r, 0.0) // top run, moving forward
                } else if s < straight + PI * belt_r {
                    let a = FRAC_PI_2 - (s - straight) / belt_r; // front arc, over the top and down
                    (half_len + belt_r * a.cos(), belt_r + belt_r * a.sin(), (-a.cos()).atan2(a.sin()))
                } else if s < 2.0 * straight + PI * belt_r {
                    (half_len - (s - straight - PI * belt_r), 0.0, 0.0) // bottom run, moving backward
                } else {
                    let a = -FRAC_PI_2 - (s - 2.0 * straight - PI * belt_r) / belt_r; // rear arc
                    (-half_len + belt_r * a.cos(), belt_r + belt_r * a.sin(), (-a.cos()).atan2(a.sin()))
                };
                let col = if j % 2 == 0 { belt_a } else { belt_b };
                let seg_len = perim / segs as f32 * 0.86;
                // only the outer faces and the visible side of each link
                let side_bit = if side > 0.0 { 1u8 << 4 } else { 1u8 << 5 };
                b.box_faces(at(vec3(px, py, z)), sz(vec3(seg_len, 0.04, 0.2)), q * Quat::from_rotation_z(pitch), col, 0b000011 | side_bit);
            }
            // drive wheels (front/back) and small road wheels in between
            let mut wheels: Vec<(f32, f32, f32)> = vec![(half_len, belt_r, wheel_r), (-half_len, belt_r, wheel_r)];
            if hi {
                for x in [-0.165f32, 0.0, 0.165] {
                    wheels.push((x, 0.105, 0.095));
                }
            }
            for (wx, wy, r) in wheels {
                let ang = -phase / r;
                let wq = q * Quat::from_rotation_z(0.0);
                b.disc(at(vec3(wx, wy, z)), r * S, 0.17 * S, wq, Color::new(0.1, 0.1, 0.11, 1.0), Color::new(0.2, 0.2, 0.21, 1.0), ang, if hi { 10 } else { 8 });
                if !hi {
                    continue;
                }
                // outer hub plate with three flat spokes that turn with the wheel
                let hz = z + side * 0.105;
                b.disc(at(vec3(wx, wy, hz)), r * 0.7 * S, 0.02 * S, wq, Color::new(0.68, 0.69, 0.72, 1.0), Color::new(0.58, 0.59, 0.62, 1.0), ang, 8);
                for sp in 0..3 {
                    let a = ang + sp as f32 * PI / 3.0;
                    let (dx, dy) = (a.cos() * r * 0.675, a.sin() * r * 0.675);
                    let (px, py) = (-a.sin() * 0.011, a.cos() * 0.011);
                    let c0 = at(vec3(wx, wy, hz + side * 0.012));
                    let o = |l: Vec3| q * (l * S);
                    let quad_pts = [c0 + o(vec3(-dx - px, -dy - py, 0.0)), c0 + o(vec3(dx - px, dy - py, 0.0)), c0 + o(vec3(dx + px, dy + py, 0.0)), c0 + o(vec3(-dx + px, -dy + py, 0.0))];
                    b.flat_quad(quad_pts, Color::new(0.4, 0.41, 0.44, 1.0), q * Vec3::Z * side);
                }
            }
            let _ = spin;
            // fender over the track
            b.box_q(at(vec3(0.0, 0.405, z)), sz(vec3(0.96, 0.03, 0.24)), q, shade(body, 0.7));
        }

        // ---- hull (shared plan, per-class variations) ----
        let camo = shade(body, 0.6);
        let steel = Color::new(0.22, 0.23, 0.25, 1.0);
        let rubber = Color::new(0.09, 0.09, 0.1, 1.0);
        let glass = Color::new(0.5, 0.8, 1.0, 1.0);
        let kind = t.kind;
        let deck = match kind { 1 => 0.45f32, 2 => 0.52, _ => 0.49 };
        b.box_q(at(vec3(0.0, 0.27, 0.0)), sz(vec3(0.9, 0.2, 0.5)), q, shade(body, 0.8)); // lower hull
        b.box_q(at(vec3(-0.04, deck - 0.07, 0.0)), sz(vec3(0.7, 0.14, 0.46)), q, body); // upper hull
        b.box_q(at(vec3(0.44, deck - 0.12, 0.0)), sz(vec3(0.26, 0.12, 0.46)), q * Quat::from_rotation_z(-0.5), shade(body, 0.93)); // glacis
        b.box_q(at(vec3(0.5, 0.2, 0.0)), sz(vec3(0.06, 0.16, 0.5)), q * Quat::from_rotation_z(0.35), shade(body, 0.72)); // lower nose plate
        b.box_q(at(vec3(-0.39, deck + 0.01, 0.0)), sz(vec3(0.2, 0.05, 0.38)), q, shade(body, 0.68)); // engine deck
        for gz in [-0.12f32, -0.04, 0.04, 0.12] {
            b.box_q(at(vec3(-0.39, deck + 0.04, gz)), sz(vec3(0.15, 0.012, 0.025)), q, dark); // louvres
        }
        if hi {
            // camouflage patches
            for (cx, cz, w, d, yw) in [(0.0f32, -0.1f32, 0.24f32, 0.16f32, 0.4f32), (0.18, 0.12, 0.2, 0.14, -0.3), (-0.2, 0.08, 0.18, 0.18, 0.7)] {
                b.box_q(at(vec3(cx, deck + 0.004, cz)), sz(vec3(w, 0.006, d)), q * Quat::from_rotation_y(yw), camo);
            }
            // driver hatch and vision slit on the glacis
            b.cyl(at(vec3(0.33, deck + 0.015, -0.11)), 0.055 * S, 0.03 * S, steel);
            b.box_q(at(vec3(0.5, deck - 0.1, -0.11)), sz(vec3(0.02, 0.025, 0.09)), q * Quat::from_rotation_z(-0.5), dark);
            // lights, mudflaps, tow hooks
            for lz in [-0.17f32, 0.17] {
                b.box_q(at(vec3(0.51, 0.33, lz)), sz(vec3(0.05, 0.065, 0.08)), q, Color::new(1.0, 0.95, 0.55, 1.0));
                b.box_q(at(vec3(-0.47, 0.34, lz)), sz(vec3(0.03, 0.05, 0.07)), q, Color::new(0.9, 0.12, 0.1, 1.0));
                b.box_q(at(vec3(0.5, 0.09, lz * 1.9)), sz(vec3(0.02, 0.1, 0.12)), q, rubber);
            }
            for hz in [-0.12f32, 0.12] {
                b.box_q(at(vec3(0.54, 0.16, hz)), sz(vec3(0.05, 0.03, 0.03)), q, steel);
            }
            // exhaust with muffler, jerry cans, tow cable and stowage on the fenders
            b.cyl(at(vec3(-0.47, 0.46, -0.17)), 0.05 * S, 0.16 * S, steel);
            b.cyl(at(vec3(-0.47, 0.56, -0.17)), 0.032 * S, 0.06 * S, dark);
            for (jz, jc) in [(0.15f32, Color::new(0.35, 0.4, 0.2, 1.0)), (0.25, Color::new(0.5, 0.2, 0.15, 1.0))] {
                b.box_q(at(vec3(-0.42, deck + 0.1, jz - 0.05)), sz(vec3(0.07, 0.12, 0.12)), q, jc);
            }
            for sz_ in [-1.0f32, 1.0] {
                b.box_q(at(vec3(0.0, 0.44, sz_ * 0.3)), sz(vec3(0.74, 0.018, 0.018)), q, Color::new(0.1, 0.09, 0.08, 1.0)); // tow cable
                b.box_q(at(vec3(-0.18, 0.46, sz_ * 0.36)), sz(vec3(0.22, 0.07, 0.07)), q, shade(body, 0.7)); // fender stowage box
            }
            // return rollers above the tracks (the tracks themselves keep animating)
            for rz in [-1.0f32, 1.0] {
                for rx in [-0.15f32, 0.15] {
                    b.disc(at(vec3(rx, 0.37, rz * TRACK_HALF_GAP)), 0.035 * S, 0.06 * S, q, steel, shade(steel, 1.2), 0.0, 8);
                }
            }

        }

        // ---- class-specific armour ----
        match kind {
            2 => {
                // heavy: appliqué plates, side skirts, spare track links
                b.box_q(at(vec3(0.36, deck - 0.01, 0.0)), sz(vec3(0.16, 0.05, 0.46)), q * Quat::from_rotation_z(-0.5), shade(body, 0.86));
                for sd in [-1.0f32, 1.0] {
                    b.box_q(at(vec3(0.0, 0.38, sd * 0.45)), sz(vec3(0.9, 0.1, 0.03)), q, shade(body, 0.65));
                    for i in 0..5 {
                        b.box_q(at(vec3(-0.3 + i as f32 * 0.15, 0.38, sd * 0.468)), sz(vec3(0.012, 0.1, 0.012)), q, dark);
                    }
                }
                for i in 0..4 {
                    b.box_q(at(vec3(0.43 - i as f32 * 0.015, deck - 0.14 + i as f32 * 0.04, 0.0)), sz(vec3(0.03, 0.03, 0.34)), q * Quat::from_rotation_z(-0.5), steel);
                }
            }
            1 => {
                // scout: rear stowage rack and a searchlight
                b.box_q(at(vec3(-0.5, deck + 0.02, 0.0)), sz(vec3(0.03, 0.12, 0.34)), q, steel);
                b.box_q(at(vec3(-0.43, deck + 0.04, 0.0)), sz(vec3(0.14, 0.03, 0.3)), q, steel);
                b.box_q(at(vec3(0.3, deck + 0.05, 0.14)), sz(vec3(0.07, 0.07, 0.07)), q, Color::new(1.0, 0.95, 0.7, 1.0));
            }
            3 => {
                // gunner: rocket pods on the fenders
                for sd in [-1.0f32, 1.0] {
                    b.box_q(at(vec3(-0.05, 0.47, sd * 0.36)), sz(vec3(0.36, 0.12, 0.1)), q, shade(body, 0.6));
                    for i in 0..3 {
                        b.box_q(at(vec3(0.14, 0.47 + (i as f32 - 1.0) * 0.032, sd * 0.36)), sz(vec3(0.02, 0.025, 0.07)), q, dark);
                    }
                }
            }
            _ => {}
        }

        // ---- turret and cannon (rotates on its own with the aim) ----
        let qt = wt * Quat::from_rotation_y(-t.turret);
        // recoil slides the whole turret back along the gun
        let att = |l: Vec3| base + qt * ((l - vec3(recoil * 0.09, 0.0, 0.0)) * S);
        let ty = deck + 0.03; // turret ring height
        b.cyl(att(vec3(0.0, ty, 0.0)), 0.26 * S, 0.06 * S, steel);
        match kind {
            1 => {
                // scout: low wedge turret, long slim gun
                b.box_q(att(vec3(-0.02, ty + 0.08, 0.0)), sz(vec3(0.4, 0.12, 0.34)), qt, body);
                b.box_q(att(vec3(0.2, ty + 0.07, 0.0)), sz(vec3(0.2, 0.1, 0.3)), qt * Quat::from_rotation_z(-0.45), shade(body, 0.92));
                b.box_q(att(vec3(-0.22, ty + 0.1, 0.0)), sz(vec3(0.1, 0.12, 0.3)), qt, shade(body, 0.8));
                b.cyl(att(vec3(-0.08, ty + 0.17, 0.09)), 0.05 * S, 0.03 * S, steel);
                b.box_q(att(vec3(0.07, ty + 0.15, -0.08)), sz(vec3(0.06, 0.035, 0.05)), qt, glass);
                b.box_q(att(vec3(0.4, ty + 0.08, 0.0)), sz(vec3(0.52, 0.055, 0.055)), qt, steel);
                b.box_q(att(vec3(0.68, ty + 0.08, 0.0)), sz(vec3(0.07, 0.085, 0.085)), qt, dark);
                b.box_q(att(vec3(0.15, ty + 0.12, 0.1)), sz(vec3(0.16, 0.025, 0.025)), qt, dark); // coax MG
            }
            2 => {
                // heavy: slab turret with bustle, big mantlet, thick gun
                b.box_q(att(vec3(0.0, ty + 0.12, 0.0)), sz(vec3(0.5, 0.2, 0.5)), qt, body);
                b.box_q(att(vec3(0.27, ty + 0.12, 0.0)), sz(vec3(0.18, 0.2, 0.48)), qt * Quat::from_rotation_z(-0.5), shade(body, 0.9));
                b.box_q(att(vec3(-0.34, ty + 0.1, 0.0)), sz(vec3(0.22, 0.16, 0.44)), qt, shade(body, 0.8)); // bustle
                b.box_q(att(vec3(-0.35, ty + 0.2, 0.0)), sz(vec3(0.2, 0.012, 0.3)), qt, camo);
                b.box_q(att(vec3(0.33, ty + 0.12, 0.0)), sz(vec3(0.1, 0.16, 0.22)), qt, steel); // mantlet
                b.box_q(att(vec3(0.38, ty + 0.12, 0.0)), sz(vec3(0.34, 0.085, 0.085)), qt, steel);
                b.box_q(att(vec3(0.5, ty + 0.12, 0.0)), sz(vec3(0.07, 0.115, 0.115)), qt, shade(steel, 0.8)); // bore evacuator
                b.box_q(att(vec3(0.56, ty + 0.12, 0.0)), sz(vec3(0.1, 0.13, 0.13)), qt, dark); // muzzle brake
                b.cyl(att(vec3(-0.1, ty + 0.25, 0.14)), 0.075 * S, 0.07 * S, steel); // commander cupola
                b.box_q(att(vec3(-0.1, ty + 0.31, 0.14)), sz(vec3(0.2, 0.02, 0.02)), qt, dark); // MG
                b.cyl(att(vec3(-0.12, ty + 0.23, -0.14)), 0.06 * S, 0.03 * S, steel);
                for sd in [-1.0f32, 1.0] {
                    for i in 0..3 {
                        b.box_q(att(vec3(0.18, ty + 0.17, sd * (0.24 + i as f32 * 0.0))), sz(vec3(0.03, 0.03, 0.03)), qt, dark); // smoke launchers
                    }
                }
            }
            3 => {
                // gunner: boxy turret, twin autocannons, drums and a sensor
                b.box_q(att(vec3(0.0, ty + 0.1, 0.0)), sz(vec3(0.42, 0.15, 0.4)), qt, body);
                b.box_q(att(vec3(0.2, ty + 0.1, 0.0)), sz(vec3(0.14, 0.15, 0.38)), qt * Quat::from_rotation_z(-0.4), shade(body, 0.9));
                b.box_q(att(vec3(-0.12, ty + 0.2, 0.0)), sz(vec3(0.2, 0.02, 0.24)), qt, camo);
                for gz in [-0.075f32, 0.075] {
                    b.box_q(att(vec3(0.38, ty + 0.1, gz)), sz(vec3(0.44, 0.05, 0.05)), qt, steel);
                    b.box_q(att(vec3(0.58, ty + 0.1, gz)), sz(vec3(0.06, 0.07, 0.07)), qt, dark);
                    b.box_q(att(vec3(0.3, ty + 0.1, gz)), sz(vec3(0.12, 0.08, 0.08)), qt, shade(steel, 0.8)); // cooling jacket
                }
                for sd in [-1.0f32, 1.0] {
                    b.disc(att(vec3(-0.02, ty + 0.1, sd * 0.25)), 0.1 * S, 0.1 * S, qt, shade(body, 0.7), shade(body, 0.55), 0.0, 10); // ammo drum
                    b.box_q(att(vec3(0.12, ty + 0.1, sd * 0.22)), sz(vec3(0.16, 0.03, 0.03)), qt, brass_c()); // ammo feed
                }
                b.sphere(att(vec3(-0.1, ty + 0.26, -0.1)), 0.07 * S, 0.9, Color::new(0.35, 0.55, 0.7, 1.0)); // sensor ball
                b.cyl(att(vec3(-0.12, ty + 0.23, 0.12)), 0.06 * S, 0.04 * S, steel);
            }
            _ => {
                // standard: cast turret with cupola, mantlet and bore evacuator
                b.sphere(att(vec3(-0.02, ty + 0.06, 0.0)), 0.23 * S, 0.62, body);
                b.box_q(att(vec3(-0.17, ty + 0.1, 0.0)), sz(vec3(0.16, 0.14, 0.34)), qt, shade(body, 0.85)); // bustle bin
                b.box_q(att(vec3(0.0, ty + 0.15, -0.05)), sz(vec3(0.24, 0.006, 0.16)), qt * Quat::from_rotation_y(0.5), camo);
                b.cyl(att(vec3(-0.1, ty + 0.17, 0.09)), 0.065 * S, 0.05 * S, steel); // commander cupola
                b.box_q(att(vec3(-0.06, ty + 0.21, 0.09)), sz(vec3(0.16, 0.02, 0.02)), qt, dark); // MG
                b.cyl(att(vec3(-0.12, ty + 0.15, -0.1)), 0.05 * S, 0.03 * S, steel); // loader hatch
                b.box_q(att(vec3(0.1, ty + 0.14, -0.08)), sz(vec3(0.06, 0.035, 0.045)), qt, glass); // periscope
                b.box_q(att(vec3(0.2, ty + 0.07, 0.0)), sz(vec3(0.08, 0.13, 0.2)), qt, steel); // mantlet
                b.box_q(att(vec3(0.34, ty + 0.07, 0.0)), sz(vec3(0.42, 0.075, 0.075)), qt, steel);
                b.box_q(att(vec3(0.38, ty + 0.07, 0.0)), sz(vec3(0.08, 0.1, 0.1)), qt, shade(steel, 0.8)); // bore evacuator
                b.box_q(att(vec3(0.56, ty + 0.07, 0.0)), sz(vec3(0.08, 0.115, 0.115)), qt, dark); // muzzle brake
                b.box_q(att(vec3(0.17, ty + 0.07, 0.1)), sz(vec3(0.14, 0.025, 0.025)), qt, dark); // coax MG
                for sd in [-1.0f32, 1.0] {
                    b.box_q(att(vec3(0.1, ty + 0.1, sd * 0.2)), sz(vec3(0.04, 0.04, 0.04)), qt, dark); // smoke dischargers
                }
            }
        }

        // ---- antenna and team flag ----
        let (ax, ah) = match kind { 1 => (-0.45, 0.95), 2 => (-0.5, 0.7), _ => (-0.44, 0.78) };
        b.box_q(at(vec3(ax, deck + ah / 2.0, 0.2)), sz(vec3(0.015, ah, 0.015)), q, steel);
        let wave = (time * 7.0 + t.id as f32).sin() * 0.35;
        b.box_q(at(vec3(ax, deck + ah - 0.06, 0.2)), sz(vec3(0.02, 0.1, 0.16)), q * Quat::from_rotation_y(wave), body);

        // ---- hit points as pips above the tank ----
        for i in 0..if pips { t.hp.max(0) } else { 0 } {
            let off = (i as f32 - (t.max_hp() as f32 - 1.0) / 2.0) * 0.2;
            let pos = w3(t.x, t.y, 1.15) + vec3(off, 0.0, 0.0);
            b.box_y(pos, vec3(0.13, 0.13, 0.13), 0.0, Color::new(0.4, 1.0, 0.45, 1.0));
        }
    }
}

// --------------------------------------------------------------- particles ----

pub struct Particle {
    pub pos: Vec3,
    pub vel: Vec3,
    pub life: f32,
    pub max: f32,
    pub color: Color,
    pub size: f32,
}

fn burst(out: &mut Vec<Particle>, at: Vec3, n: usize, speed: (f32, f32), life: (f32, f32), color: Color, size: f32, up: f32) {
    for _ in 0..n {
        let a = rand::gen_range(0.0, std::f32::consts::TAU);
        let s = rand::gen_range(speed.0, speed.1);
        let l = rand::gen_range(life.0, life.1);
        out.push(Particle {
            pos: at,
            vel: vec3(a.cos() * s, rand::gen_range(0.0, up), a.sin() * s),
            life: l,
            max: l,
            color,
            size,
        });
    }
}

pub fn spawn_fx(out: &mut Vec<Particle>, e: &Event) {
    match e.kind {
        EventKind::Fire => {
            let at = w3(e.x, e.y, 0.6);
            for _ in 0..7 {
                let a = e.a + rand::gen_range(-0.35, 0.35);
                let s = rand::gen_range(2.0, 4.5);
                let l = rand::gen_range(0.15, 0.3);
                out.push(Particle { pos: at, vel: vec3(a.cos() * s, rand::gen_range(0.0, 0.8), a.sin() * s), life: l, max: l, color: Color::new(1.0, 0.8, 0.3, 1.0), size: 0.07 });
            }
        }
        EventKind::Bounce => {
            burst(out, w3(e.x, e.y, 0.5), 6, (1.0, 3.0), (0.15, 0.3), Color::new(1.0, 1.0, 0.6, 1.0), 0.05, 2.0);
            burst(out, w3(e.x, e.y, 0.4), 5, (0.3, 1.2), (0.3, 0.6), Color::new(0.6, 0.53, 0.42, 0.7), 0.09, 1.5);
        }
        EventKind::Hit => {
            burst(out, w3(e.x, e.y, 0.55), 12, (1.5, 4.0), (0.2, 0.45), Color::new(1.0, 0.55, 0.2, 1.0), 0.07, 3.0);
            burst(out, w3(e.x, e.y, 0.6), 8, (2.0, 5.0), (0.4, 0.8), Color::new(0.35, 0.36, 0.38, 1.0), 0.06, 4.0);
            burst(out, w3(e.x, e.y, 0.7), 4, (0.2, 0.7), (0.6, 1.1), Color::new(0.2, 0.2, 0.2, 0.6), 0.16, 2.0);
        }
        EventKind::Explode => {
            let at = w3(e.x, e.y, 0.5);
            burst(out, at, 28, (1.0, 6.0), (0.4, 0.9), Color::new(1.0, 0.5, 0.15, 1.0), 0.14, 5.0);
            burst(out, at, 14, (0.5, 2.5), (0.8, 1.5), Color::new(0.25, 0.25, 0.25, 1.0), 0.18, 3.0);
        }
        EventKind::Pickup => {
            let kind = PickupKind::from_code(e.a as u8).unwrap_or(PickupKind::Heal);
            let (r, g, b) = kind.rgb();
            burst(out, w3(e.x, e.y, 0.5), 18, (1.0, 3.0), (0.4, 0.8), Color::new(r, g, b, 1.0), 0.08, 4.0);
        }
    }
}

pub fn update_particles(ps: &mut Vec<Particle>, dt: f32) {
    for p in ps.iter_mut() {
        p.vel.y -= 9.0 * dt;
        p.pos += p.vel * dt;
        if p.pos.y < 0.03 {
            p.pos.y = 0.03;
            p.vel.y = 0.0;
            p.vel.x *= 0.9;
            p.vel.z *= 0.9;
        }
        p.life -= dt;
    }
    ps.retain(|p| p.life > 0.0);
}

pub fn draw_particles(ps: &[Particle]) {
    for p in ps {
        let a = (p.life / p.max).clamp(0.0, 1.0);
        let s = p.size * (0.4 + a);
        draw_cube(p.pos, vec3(s, s, s), None, Color::new(p.color.r, p.color.g, p.color.b, a));
    }
}

// ------------------------------------------------------------------ camera ----

pub struct CamState {
    pub chase: bool,
    pub yaw: f32,
    /// Smoothed speed of the followed tank (sim units/s) and how fast the view is turning (rad/s).
    pub speed: f32,
    pub turn: f32,
    /// How hard the screen is currently shaking (fires and hits add to it, it dies away fast).
    shake: f32,
    last: Option<(f32, f32, f32, i32, f32)>,
}

impl CamState {
    pub fn new(chase: bool) -> Self {
        CamState { chase, yaw: 0.0, speed: 0.0, turn: 0.0, shake: 0.0, last: None }
    }

    /// Shake the view, e.g. for a blast nearby.
    pub fn jolt(&mut self, s: f32) {
        self.shake = (self.shake + s).min(1.5);
    }

    /// Strength of the speed blur (0..1) and its sideways component for quick turns (-1..1).
    pub fn blur(&self, kind: u8) -> (f32, f32) {
        let top = stats(kind).speed;
        let radial = ((self.speed - top * 0.95) / (top * 0.5)).clamp(0.0, 1.0);
        let pan = (self.turn / 5.0).clamp(-1.0, 1.0);
        (radial, if pan.abs() < 0.3 { 0.0 } else { pan })
    }

    /// Tracks how the followed tank moves so the camera can lag, stretch and shake.
    fn follow(&mut self, t: &Tank, dt: f32) {
        let dt = dt.clamp(0.001, 0.05);
        if let Some((lx, ly, lyaw, lhp, lcd)) = self.last {
            let d = (t.x - lx).hypot(t.y - ly);
            let v = if d > 80.0 { 0.0 } else { d / dt };
            self.speed += (v - self.speed) * (1.0 - (-dt / 0.15).exp());
            let mut dy = self.yaw - lyaw;
            while dy > PI {
                dy -= TAU;
            }
            while dy < -PI {
                dy += TAU;
            }
            self.turn += (dy / dt - self.turn) * (1.0 - (-dt / 0.08).exp());
            if t.cooldown > lcd + 0.001 {
                self.shake += 0.35;
            }
            if t.hp < lhp {
                self.shake += 1.0;
            }
        }
        self.shake = (self.shake * (-dt * 7.0).exp()).min(1.5);
        self.last = Some((t.x, t.y, self.yaw, t.hp, t.cooldown));
    }

    pub fn camera(&mut self, world: &World, my_id: u32, dt: f32) -> Camera3D {
        let aspect = screen_width() / screen_height();
        let me = world.tank(my_id).filter(|t| t.alive);
        if self.chase {
            if let Some(t) = me {
                self.follow(t, dt);
                // Over-the-shoulder: the camera looks where the turret aims
                // (`self.yaw` is the aim angle, set by the input code).
                let (sn, c) = self.yaw.sin_cos();
                let tp = w3(t.x, t.y, 0.0);
                let right = vec3(-sn, 0.0, c) * 0.7;
                // Camera collision: pull the boom in when cover is in the way.
                let at = |d: f32| tp + vec3(-c * d, 0.0, -sn * d) + right * (d / 4.4);
                let mut dist = 4.4f32;
                for i in 1..=22 {
                    let d = i as f32 * 0.2;
                    let p = at(d);
                    let (sx, sy) = (p.x * UNIT + ARENA_W / 2.0, p.z * UNIT + ARENA_H / 2.0);
                    let blocked = world
                        .obstacles
                        .iter()
                        .filter(|o| o.tall())
                        .any(|o| sx > o.x - 18.0 && sx < o.x + o.w + 18.0 && sy > o.y - 18.0 && sy < o.y + o.h + 18.0);
                    if blocked {
                        dist = ((i - 1) as f32 * 0.2).max(2.0);
                        break;
                    }
                }
                // speed pulls the camera back and widens the view; shots and hits shake it
                let stretch = (self.speed / UNIT * 0.06).min(0.45);
                let base = at(dist) - vec3(c, 0.0, sn) * stretch;
                let height = 1.9 + 1.2 * (dist / 4.4); // always above the cover
                let tm = get_time() as f32;
                let sh = self.shake * 0.05;
                let jolt = |f: f32| vec3((tm * 57.0 * f).sin(), (tm * 71.0 * f).sin(), (tm * 49.0 * f).sin()) * sh;
                return Camera3D {
                    position: vec3(base.x, height, base.z) + jolt(1.0),
                    target: tp + vec3(c * 4.0, 0.2, sn * 4.0) + right + jolt(0.7) * 0.6,
                    up: vec3(0.0, 1.0, 0.0),
                    fovy: (55.0 + 7.0 * (self.speed / stats(t.kind).speed).clamp(0.0, 1.5)).to_radians(),
                    ..Default::default()
                };
            }
        }
        // Overview: tilted view that fits the whole arena for any aspect ratio.
        let fovy = 45f32.to_radians();
        let tan = (fovy / 2.0).tan();
        // the arena fills the whole screen edge to edge
        let tilt = 66f32.to_radians();
        let dist = ((ARENA_W / UNIT / 2.0 + 1.4) / (tan * aspect)).max((ARENA_H / UNIT / 2.0 + 0.2) / tan).max(12.0);
        Camera3D {
            position: vec3(0.0, tilt.sin() * dist, tilt.cos() * dist),
            target: vec3(0.0, 0.0, 0.3),
            up: vec3(0.0, 1.0, 0.0),
            fovy,
            ..Default::default()
        }
    }
}

/// Project a world position to screen pixels. None if behind the camera.
pub fn project(cam: &Camera3D, p: Vec3) -> Option<Vec2> {
    let aspect = screen_width() / screen_height();
    let proj = Mat4::perspective_rh_gl(cam.fovy, aspect, 0.01, 10000.0);
    let view = Mat4::look_at_rh(cam.position, cam.target, cam.up);
    let c = proj * view * vec4(p.x, p.y, p.z, 1.0);
    if c.w <= 0.0 {
        return None;
    }
    let (nx, ny) = (c.x / c.w, c.y / c.w);
    Some(vec2((nx + 1.0) * 0.5 * screen_width(), (1.0 - ny) * 0.5 * screen_height()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        World::new_match(&[PlayerSpec { id: 0, name: "a".into(), team: 0, ai: false, kind: 0 }], 1)
    }

    #[test]
    fn tracks_roll_together_when_driving_forward() {
        let mut w = world();
        let mut tr = TrackAnim::default();
        tr.update(&w, 0.016);
        for _ in 0..30 {
            let t = w.tank_mut(0).unwrap();
            t.x += t.angle.cos() * 2.0;
            t.y += t.angle.sin() * 2.0;
            tr.update(&w, 0.016);
        }
        let (l, r) = tr.get(0);
        assert!(l > 0.5 && (l - r).abs() < 1e-3, "l={l} r={r}");
    }

    #[test]
    fn tracks_counter_roll_when_spinning_in_place() {
        let mut w = world();
        let mut tr = TrackAnim::default();
        tr.update(&w, 0.016);
        for _ in 0..30 {
            w.tank_mut(0).unwrap().angle += 0.05; // clockwise turn, no travel
            tr.update(&w, 0.016);
        }
        let (l, r) = tr.get(0);
        assert!(l > 0.1 && r < -0.1 && (l + r).abs() < 1e-3, "l={l} r={r}");
    }

    #[test]
    fn tracks_stand_still_when_parked_or_dead() {
        let mut w = world();
        let mut tr = TrackAnim::default();
        tr.update(&w, 0.016);
        tr.update(&w, 0.016);
        assert_eq!(tr.get(0), (0.0, 0.0));
        w.tank_mut(0).unwrap().alive = false;
        w.tank_mut(0).unwrap().x += 30.0;
        tr.update(&w, 0.016);
        assert_eq!(tr.get(0), (0.0, 0.0));
    }
}
