//! Physically based shading and a sun shadow map.
//!
//! Every vertex the game draws carries a normal and a packed material code in
//! macroquad's spare `normal: Vec4` slot (xyz = normal, w = roughness + 16 *
//! metalness, both in sixteenths). The fragment shader does Cook-Torrance
//! (GGX, Smith-Schlick, Fresnel-Schlick) for one sun plus a sky/ground
//! hemisphere, and looks the sun up in a depth map rendered from the sun's
//! point of view. Plain GLSL 100, so it runs on phones (GLES2) as well.

use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Comparison, Equation, PipelineParams, UniformDesc, UniformType};
use macroquad::prelude::*;

const VERT: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
attribute vec4 normal;

varying vec2 uv;
varying vec4 vcol;
varying vec3 wpos;
varying vec4 vnrm;
varying vec3 lpos;

uniform mat4 Model;
uniform mat4 Projection;
uniform mat4 LightVP;
uniform vec4 Params;   // x shadows on, y,z shadow texel size, w normal offset

void main() {
    vec4 p = vec4(position, 1.0);
    gl_Position = Projection * Model * p;
    uv = texcoord;
    vcol = color0 / 255.0;
    wpos = position;
    vnrm = normal;
    vec3 n = vec3(0.0, 1.0, 0.0);
    if (dot(normal.xyz, normal.xyz) > 0.25) n = normalize(normal.xyz);
    // slide the lookup point off the surface so flat faces do not shadow themselves
    vec4 q = LightVP * vec4(position + n * Params.w, 1.0);
    lpos = q.xyz * 0.5 + 0.5;
}
"#;

const FRAG: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif

varying vec2 uv;
varying vec4 vcol;
varying vec3 wpos;
varying vec4 vnrm;
varying vec3 lpos;

uniform sampler2D Texture;
uniform sampler2D ShadowMap;
uniform vec3 CamPos;
uniform vec3 SunDir;     // unit vector towards the sun
uniform vec3 SunCol;
uniform vec3 SkyCol;
uniform vec3 GroundCol;
uniform vec4 Params;     // x shadows on, y,z shadow texel size
uniform vec4 Fog;
uniform vec4 Def;        // roughness, metalness for geometry without a code (the floor)

const float PI = 3.14159265;

float unpackDepth(vec4 c) {
    return dot(c, vec4(1.0, 1.0 / 255.0, 1.0 / 65025.0, 1.0 / 16581375.0));
}

float sunVisible(float bias) {
    if (Params.x < 0.5) return 1.0;
    if (lpos.x <= 0.0 || lpos.x >= 1.0 || lpos.y <= 0.0 || lpos.y >= 1.0) return 1.0;
    float lit = 0.0;
    for (int i = -1; i <= 1; i++) {
        for (int j = -1; j <= 1; j++) {
            vec2 o = vec2(float(i) * Params.y, float(j) * Params.z);
            float d = unpackDepth(texture2D(ShadowMap, lpos.xy + o));
            lit += (lpos.z - bias > d) ? 0.0 : 1.0;
        }
    }
    return lit / 9.0;
}

vec3 aces(vec3 x) {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

void main() {
    vec4 tex = texture2D(Texture, uv);
#ifdef CUTOUT
    if (tex.a < 0.4) discard;
#endif
    vec3 albedo = pow(vcol.rgb * tex.rgb, vec3(2.2));

    vec3 N = vec3(0.0, 1.0, 0.0);
    float rough = Def.x;
    float metal = Def.y;
    if (dot(vnrm.xyz, vnrm.xyz) > 0.25) {
        N = normalize(vnrm.xyz);
        float code = vnrm.w + 0.5;
        float m = floor(code / 16.0);
        rough = (code - m * 16.0 - 0.5) / 15.0;
        metal = m / 15.0;
    }
    rough = clamp(rough, 0.08, 1.0);

    vec3 V = normalize(CamPos - wpos);
    vec3 L = normalize(SunDir);
    vec3 H = normalize(V + L);
    float NL = max(dot(N, L), 0.0);
    float NV = max(dot(N, V), 0.001);
    float NH = max(dot(N, H), 0.0);
    float VH = max(dot(V, H), 0.0);

    vec3 F0 = mix(vec3(0.04), albedo, metal);
    vec3 F = F0 + (1.0 - F0) * pow(1.0 - VH, 5.0);
    float a = rough * rough;
    float a2 = a * a;
    float dd = NH * NH * (a2 - 1.0) + 1.0;
    float D = a2 / (PI * dd * dd);
    float k = (rough + 1.0) * (rough + 1.0) / 8.0;
    float G = (NV / (NV * (1.0 - k) + k)) * (NL / (NL * (1.0 - k) + k));
    vec3 spec = D * G * F / (4.0 * NV * NL + 0.001);
    vec3 diff = (1.0 - F) * (1.0 - metal) * albedo / PI;

    float bias = 0.0025 + 0.004 * (1.0 - NL);
    float vis = sunVisible(bias);
    vec3 direct = (diff + spec) * SunCol * NL * vis;

    // sky / ground bounce, and a cheap environment reflection for shiny things
    vec3 hemi = mix(GroundCol, SkyCol, N.y * 0.5 + 0.5);
    vec3 ambient = hemi * albedo * (1.0 - metal);
    vec3 R = reflect(-V, N);
    vec3 env = mix(GroundCol, SkyCol, clamp(R.y * 0.5 + 0.5, 0.0, 1.0));
    float fr = pow(1.0 - NV, 5.0);
    vec3 Fr = F0 + (max(vec3(1.0 - rough), F0) - F0) * fr;
    vec3 ambSpec = env * Fr * (1.0 - rough * 0.75);

    vec3 col = direct + ambient + ambSpec;
    col = aces(col * 1.05);
    col = pow(col, vec3(1.0 / 2.2));
    // aerial haze: distance washes surfaces towards the horizon colour
    col = mix(col, Fog.rgb, clamp((length(CamPos - wpos) - 18.0) / 80.0, 0.0, 1.0) * Fog.a);
    gl_FragColor = vec4(col, vcol.a * tex.a);
}
"#;

const SHADOW_VERT: &str = r#"#version 100
attribute vec3 position;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
}
"#;

const SHADOW_FRAG: &str = r#"#version 100
#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
void main() {
    float d = gl_FragCoord.z;
    vec4 enc = vec4(1.0, 255.0, 65025.0, 16581375.0) * d;
    enc = fract(enc);
    enc -= enc.yzww * vec4(1.0 / 255.0, 1.0 / 255.0, 1.0 / 255.0, 0.0);
    gl_FragColor = enc;
}
"#;

/// Where the light comes from and how the sky looks, per arena.
pub struct Look {
    pub sun_dir: Vec3,
    pub sun: Vec3,
    pub sky: Vec3,
    pub ground: Vec3,
    /// roughness, metalness of the bare floor
    pub floor: (f32, f32),
    /// haze colour and strength
    pub fog: Vec4,
}

pub fn look(metal_arena: bool) -> Look {
    if metal_arena {
        Look {
            sun_dir: vec3(-0.30, 0.82, 0.48).normalize(),
            sun: vec3(3.0, 3.0, 3.3),
            sky: vec3(0.16, 0.22, 0.34),
            ground: vec3(0.05, 0.06, 0.08),
            floor: (0.42, 0.55),
            fog: vec4(0.07, 0.09, 0.13, 0.7),
        }
    } else {
        Look {
            sun_dir: vec3(-0.35, 0.8, 0.5).normalize(),
            sun: vec3(3.1, 2.8, 2.35),
            sky: vec3(0.30, 0.40, 0.55),
            ground: vec3(0.10, 0.09, 0.06),
            floor: (0.92, 0.0),
            fog: vec4(0.80, 0.88, 0.92, 0.75),
        }
    }
}

pub struct Pbr {
    pub material: Material,
    /// The same lighting, but see-through texels are dropped (leaves, grass).
    cutout: Material,
    shadow_material: Material,
    map: RenderTarget,
    size: (u32, u32),
}

fn pipeline() -> PipelineParams {
    PipelineParams {
        depth_test: Comparison::LessOrEqual,
        depth_write: true,
        color_blend: Some(BlendState::new(
            Equation::Add,
            BlendFactor::Value(BlendValue::SourceAlpha),
            BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
        )),
        ..Default::default()
    }
}

impl Pbr {
    /// `None` when the GPU rejects the shaders; the game then falls back to the old baked look.
    pub fn new() -> Option<Pbr> {
        let u = |n: &str, t: UniformType| UniformDesc::new(n, t);
        let material = match load_material(
            ShaderSource::Glsl { vertex: VERT, fragment: FRAG },
            MaterialParams {
                pipeline_params: pipeline(),
                uniforms: vec![
                    u("LightVP", UniformType::Mat4),
                    u("CamPos", UniformType::Float3),
                    u("SunDir", UniformType::Float3),
                    u("SunCol", UniformType::Float3),
                    u("SkyCol", UniformType::Float3),
                    u("GroundCol", UniformType::Float3),
                    u("Params", UniformType::Float4),
                    u("Def", UniformType::Float4),
                    u("Fog", UniformType::Float4),
                ],
                textures: vec!["ShadowMap".to_string()],
            },
        ) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("PBR shader unavailable: {e:?}");
                return None;
            }
        };
        let cutout = match load_material(
            ShaderSource::Glsl { vertex: VERT, fragment: &FRAG.replacen("#version 100", "#version 100\n#define CUTOUT", 1) },
            MaterialParams {
                pipeline_params: pipeline(),
                uniforms: vec![
                    u("LightVP", UniformType::Mat4),
                    u("CamPos", UniformType::Float3),
                    u("SunDir", UniformType::Float3),
                    u("SunCol", UniformType::Float3),
                    u("SkyCol", UniformType::Float3),
                    u("GroundCol", UniformType::Float3),
                    u("Params", UniformType::Float4),
                    u("Def", UniformType::Float4),
                    u("Fog", UniformType::Float4),
                ],
                textures: vec!["ShadowMap".to_string()],
            },
        ) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("PBR shader unavailable: {e:?}");
                return None;
            }
        };
        let shadow_material = match load_material(
            ShaderSource::Glsl { vertex: SHADOW_VERT, fragment: SHADOW_FRAG },
            MaterialParams {
                pipeline_params: PipelineParams { depth_test: Comparison::LessOrEqual, depth_write: true, ..Default::default() },
                ..Default::default()
            },
        ) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("shadow shader unavailable: {e:?}");
                return None;
            }
        };
        #[cfg(target_os = "android")]
        let size = (1024u32, 768u32);
        #[cfg(not(target_os = "android"))]
        let size = (2048u32, 1536u32);
        let map = render_target(size.0, size.1);
        map.texture.set_filter(FilterMode::Nearest);
        material.set_texture("ShadowMap", map.texture.clone());
        cutout.set_texture("ShadowMap", map.texture.clone());
        Some(Pbr { material, cutout, shadow_material, map, size })
    }

    /// The camera that looks at the arena from the sun, framed tightly around it.
    /// Returns the camera and the matrix that maps world points into its clip space.
    pub fn light_camera(&self, sun_dir: Vec3, hw: f32, hh: f32) -> (Camera3D, Mat4) {
        let fwd = -sun_dir;
        let right = fwd.cross(Vec3::Z).normalize();
        let up = right.cross(fwd).normalize();
        let (mut r0, mut r1, mut u0, mut u1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for sx in [-1.0f32, 1.0] {
            for sz in [-1.0f32, 1.0] {
                for y in [0.0f32, 2.6] {
                    let p = vec3(sx * hw, y, sz * hh);
                    let (r, u) = (p.dot(right), p.dot(up));
                    r0 = r0.min(r);
                    r1 = r1.max(r);
                    u0 = u0.min(u);
                    u1 = u1.max(u);
                }
            }
        }
        let pad = 0.4;
        let (r0, r1, u0, u1) = (r0 - pad, r1 + pad, u0 - pad, u1 + pad);
        let center = right * ((r0 + r1) / 2.0) + up * ((u0 + u1) / 2.0);
        let cam = Camera3D {
            position: center + sun_dir * 70.0,
            target: center,
            up: Vec3::Z,
            fovy: u1 - u0,
            aspect: Some((r1 - r0) / (u1 - u0)),
            projection: Projection::Orthographics,
            render_target: Some(self.map.clone()),
            z_near: 5.0,
            z_far: 130.0,
            ..Default::default()
        };
        let m = cam.matrix();
        (cam, m)
    }

    pub fn begin_shadow_pass(&self, cam: &Camera3D) {
        set_camera(cam);
        clear_background(WHITE);
        gl_use_material(&self.shadow_material);
    }

    pub fn end_shadow_pass(&self) {
        gl_use_default_material();
    }

    /// Switches to the PBR material with this frame's light.
    pub fn use_main(&self, eye: Vec3, lk: &Look, light_vp: Mat4, shadows: bool, floor: (f32, f32)) {
        for m in [&self.cutout, &self.material] {
            m.set_uniform("LightVP", light_vp);
            m.set_uniform("CamPos", eye);
            m.set_uniform("SunDir", lk.sun_dir);
            m.set_uniform("SunCol", lk.sun);
            m.set_uniform("SkyCol", lk.sky);
            m.set_uniform("GroundCol", lk.ground);
            m.set_uniform("Params", vec4(if shadows { 1.0 } else { 0.0 }, 1.0 / self.size.0 as f32, 1.0 / self.size.1 as f32, 0.05));
            m.set_uniform("Def", vec4(floor.0, floor.1, 0.0, 0.0));
            m.set_uniform("Fog", lk.fog);
        }
        gl_use_material(&self.material);
    }

    pub fn use_cutout(&self) {
        gl_use_material(&self.cutout);
    }

    pub fn use_solid(&self) {
        gl_use_material(&self.material);
    }

    pub fn end_main(&self) {
        gl_use_default_material();
    }
}
