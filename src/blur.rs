//! Speed blur: the 3D scene is drawn into an off-screen image, then drawn to the
//! screen through a short radial / sideways smear. Only used while it would show
//! (boosting, fast turns), so normal play pays nothing for it.

use macroquad::miniquad::UniformType;
use macroquad::prelude::*;

const VERT: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying vec2 uv;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    uv = texcoord;
}
"#;

const FRAG: &str = r#"#version 100
precision mediump float;
varying vec2 uv;
uniform sampler2D Texture;
uniform vec4 P; // x radial strength, y sideways strength, zw focus point
void main() {
    vec2 dir = uv - P.zw;
    vec3 c = vec3(0.0);
    for (int i = 0; i < 8; i++) {
        float f = float(i) / 7.0;
        vec2 o = -dir * (P.x * 0.025 * f) + vec2(P.y * 0.012 * (f - 0.5), 0.0);
        c += texture2D(Texture, uv + o).rgb;
    }
    gl_FragColor = vec4(c / 8.0, 1.0);
}
"#;

pub struct MotionBlur {
    material: Option<Material>,
    rt: Option<RenderTarget>,
    size: (u32, u32),
}

impl MotionBlur {
    pub fn new() -> MotionBlur {
        let material = load_material(
            ShaderSource::Glsl { vertex: VERT, fragment: FRAG },
            MaterialParams { uniforms: vec![macroquad::miniquad::UniformDesc::new("P", UniformType::Float4)], ..Default::default() },
        )
        .map_err(|e| eprintln!("motion blur unavailable: {e:?}"))
        .ok();
        MotionBlur { material, rt: None, size: (0, 0) }
    }

    pub fn available(&self) -> bool {
        self.material.is_some()
    }

    /// The image to draw the scene into (re-made when the window size changes).
    pub fn target(&mut self) -> Option<RenderTarget> {
        self.material.as_ref()?;
        let size = (screen_width().max(2.0) as u32, screen_height().max(2.0) as u32);
        if self.rt.is_none() || self.size != size {
            // the 3D scene needs a depth buffer here too; `render_target` has none
            let rt = render_target_ex(size.0, size.1, RenderTargetParams { sample_count: 1, depth: true });
            rt.texture.set_filter(FilterMode::Linear);
            self.rt = Some(rt);
            self.size = size;
        }
        self.rt.clone()
    }

    /// Draws the captured scene to the screen with the blur applied.
    pub fn present(&self, radial: f32, sideways: f32) {
        let (Some(mat), Some(rt)) = (&self.material, &self.rt) else { return };
        set_default_camera();
        mat.set_uniform("P", vec4(radial, sideways, 0.5, 0.45));
        gl_use_material(mat);
        draw_texture_ex(&rt.texture, 0.0, 0.0, WHITE, DrawTextureParams { dest_size: Some(vec2(screen_width(), screen_height())), flip_y: true, ..Default::default() });
        gl_use_default_material();
    }
}
