//! GLSL ES 1.00 shaders compatible with OpenGL ES 2.0 and 3.x (Mali-4xx fp16-safe,
//! Mali-G52 mediump ALU, uniform u_aa, branch-gated SDFs, zero fwidth, premultiplied RGBA).

pub const SDF_CARD_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;

uniform vec2 u_canvas;
uniform vec4 u_rect;      // x, y, w, h in virtual dp
uniform float u_margin;   // extra quad margin outside card for shadow/glow
uniform vec2 u_tilt;      // subtle perspective tilt (x, y)

varying vec2 v_p;         // centered coordinates in card space [-w/2..w/2, -h/2..h/2]
varying vec2 v_uv;        // normalized card space [0..1, 0..1]

vec2 apply_tilt(vec2 pos, vec2 center, vec2 half_size, vec2 tilt) {
    vec2 rel = (pos - center) / max(half_size, vec2(1.0));
    float persp = 1.0 + rel.x * tilt.x * 0.09 + rel.y * tilt.y * 0.09;
    vec2 warped = pos + vec2(-rel.y * tilt.x * 1.4, rel.x * tilt.y * 1.4);
    return center + (warped - center) * persp;
}

void main() {
    vec2 padded_pos = u_rect.xy - vec2(u_margin) + a_pos * (u_rect.zw + vec2(u_margin * 2.0));
    vec2 local = padded_pos - u_rect.xy;
    v_p = local - u_rect.zw * 0.5;
    v_uv = local / max(u_rect.zw, vec2(1.0));
    vec2 center = u_rect.xy + u_rect.zw * 0.5;
    vec2 final_pos = apply_tilt(padded_pos, center, u_rect.zw * 0.5, u_tilt);
    vec2 ndc = vec2(
        (final_pos.x / u_canvas.x) * 2.0 - 1.0,
        1.0 - (final_pos.y / u_canvas.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
}
"#;

pub const SDF_CARD_FRAG: &str = r#"#version 100
precision mediump float;
#ifdef GL_FRAGMENT_PRECISION_HIGH
#define HP highp
#else
#define HP mediump
#endif

varying HP vec2 v_p;
varying vec2 v_uv;

uniform HP vec2 u_size;
uniform HP float u_radius;
uniform HP float u_aa;
uniform vec4 u_top_color;    // straight RGBA
uniform vec4 u_bot_color;    // straight RGBA
uniform float u_fill_alpha;
uniform float u_sheen_alpha;
uniform float u_rim_bright;
uniform float u_rim_dim;
uniform float u_rim_width;
uniform float u_rim_alpha;
uniform float u_shadow_alpha;
uniform float u_shadow_blur;
uniform float u_shadow_drop_y;
uniform vec3 u_glow_color;
uniform float u_glow_alpha;

HP float rounded_box_sdf(HP vec2 p, HP vec2 half_ext, HP float r) {
    HP vec2 q = abs(p) - half_ext + vec2(r);
#ifdef GL_FRAGMENT_PRECISION_HIGH
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
#else
    return length(max(q, 0.0) * 0.0625) * 16.0 + min(max(q.x, q.y), 0.0) - r;
#endif
}

void main() {
    HP vec2 half_ext = u_size * 0.5;
    HP float r = min(u_radius, min(half_ext.x, half_ext.y));
    HP vec2 p = v_p;
    HP float dist = rounded_box_sdf(p, half_ext, r);

    vec4 acc = vec4(0.0);

    // Exterior shadow: exact 2nd SDF for smooth focus/unfocus transitions.
    if (dist > -u_aa && u_shadow_alpha > 0.001 && u_shadow_blur > 0.1) {
        HP float sdist = rounded_box_sdf(p - vec2(0.0, u_shadow_drop_y), half_ext, r);
        float sh = 1.0 - smoothstep(-u_shadow_blur * 0.70, u_shadow_blur, sdist);
        float outside = smoothstep(-u_aa, u_aa, dist);
        float sa = sh * sh * sh * u_shadow_alpha * outside;
        acc = vec4(0.0, 0.0, 0.0, sa);
    }

    // Exterior Focus Glow: skipped entirely for interior pixels.
    if (dist > -1.0 && u_glow_alpha > 0.001) {
        float outside = smoothstep(-0.8, 0.6, dist);
        float wide = exp(-max(dist - 1.5, 0.0) * 0.145) * 0.52 * u_glow_alpha * outside;
        float tight = exp(-max(dist, 0.0) * 0.48) * 0.48 * u_glow_alpha * outside;
        vec3 pale = mix(u_glow_color, vec3(1.0), 0.35);
        vec3 g_rgb = u_glow_color * wide + pale * tight;
        float g_a = clamp(wide + tight, 0.0, 1.0);
        acc = vec4(g_rgb, g_a) + acc * (1.0 - g_a);
    }

    // Interior fill + sheen: skipped entirely for exterior shadow/glow pixels.
    if (dist < u_aa && u_fill_alpha > 0.001) {
        float card_mask = 1.0 - smoothstep(-u_aa, u_aa, dist);
        float vy = clamp(v_uv.y, 0.0, 1.0);
        vec4 fill = mix(u_top_color, u_bot_color, vy);
        float fa = fill.a * u_fill_alpha * card_mask;
        vec3 frgb = fill.rgb * fa;
        acc = vec4(frgb, fa) + acc * (1.0 - fa);

        if (u_sheen_alpha > 0.001) {
            float sheen = (1.0 - smoothstep(0.0, 0.48, vy)) * u_sheen_alpha * card_mask;
            acc = vec4(vec3(sheen), sheen) + acc * (1.0 - sheen);
        }
    }

    // Specular rim band: skipped away from card border.
    if (u_rim_alpha > 0.001 && u_rim_width > 0.05) {
        float d_rim = abs(dist + u_rim_width * 0.5);
        float edge_w = u_rim_width + u_aa;
        if (d_rim < edge_w) {
            float rim_band = 1.0 - smoothstep(0.0, edge_w, d_rim);
            vec2 uv = clamp(v_uv, 0.0, 1.0);
            float diag = (uv.x + uv.y) * 0.5;
            float rim_i = mix(u_rim_bright, u_rim_dim, smoothstep(0.0, 0.55, diag));
            rim_i = mix(rim_i, (u_rim_bright + u_rim_dim) * 0.42, smoothstep(0.55, 1.0, diag));
            float ra = rim_band * rim_i * u_rim_alpha;
            acc = vec4(vec3(ra), ra) + acc * (1.0 - ra);
        }
    }

    gl_FragColor = acc;
}
"#;

pub const GLASS_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;

uniform vec2 u_canvas;
uniform vec4 u_rect;
uniform float u_margin;

varying vec2 v_p;
varying vec2 v_uv;
varying vec2 v_bg_uv;

void main() {
    vec2 padded = u_rect.xy - vec2(u_margin) + a_pos * (u_rect.zw + vec2(u_margin * 2.0));
    vec2 local = padded - u_rect.xy;
    v_p = local - u_rect.zw * 0.5;
    v_uv = local / max(u_rect.zw, vec2(1.0));
    v_bg_uv = vec2(padded.x / u_canvas.x, 1.0 - padded.y / u_canvas.y);
    vec2 ndc = vec2(
        (padded.x / u_canvas.x) * 2.0 - 1.0,
        1.0 - (padded.y / u_canvas.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
}
"#;

pub const GLASS_FRAG: &str = r#"#version 100
precision mediump float;
#ifdef GL_FRAGMENT_PRECISION_HIGH
#define HP highp
#else
#define HP mediump
#endif

varying HP vec2 v_p;
varying vec2 v_uv;
varying vec2 v_bg_uv;

uniform HP vec2 u_size;
uniform HP float u_radius;
uniform HP float u_aa;
uniform sampler2D u_blur;
uniform float u_has_backdrop;
uniform float u_tint;          // darkening alpha on glass (0.18..0.68)
uniform float u_alpha;         // overall panel opacity
uniform float u_rim_strength;
uniform float u_shadow_alpha;
uniform float u_shadow_blur;
uniform float u_shadow_drop_y;
uniform float u_sheen_alpha;

HP float rounded_box_sdf(HP vec2 p, HP vec2 half_ext, HP float r) {
    HP vec2 q = abs(p) - half_ext + vec2(r);
#ifdef GL_FRAGMENT_PRECISION_HIGH
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
#else
    return length(max(q, 0.0) * 0.0625) * 16.0 + min(max(q.x, q.y), 0.0) - r;
#endif
}

void main() {
    HP vec2 half_ext = u_size * 0.5;
    HP float r = min(u_radius, min(half_ext.x, half_ext.y));
    HP vec2 p = v_p;
    HP float dist = rounded_box_sdf(p, half_ext, r);

    vec4 acc = vec4(0.0);

    // Exterior floating shadow: single-SDF shifted approximation (zero 2nd highp SDF).
    if (dist > -u_aa && u_shadow_alpha > 0.001 && u_shadow_blur > 0.1) {
        float ny = clamp(v_uv.y * 2.0 - 1.0, -1.0, 1.0);
        float sdist = float(dist) - ny * (u_shadow_drop_y * 0.55);
        float sh = 1.0 - smoothstep(-u_shadow_blur * 0.15, u_shadow_blur, sdist);
        float outside = smoothstep(-u_aa, u_aa, dist);
        float sa = sh * sh * sh * u_shadow_alpha * outside * u_alpha;
        acc = vec4(0.0, 0.0, 0.0, sa);
    }

    // Interior luminous Liquid Glass: subtle edge-lensing refraction + adaptive frost + merged rim.
    if (dist < u_aa) {
        float mask = 1.0 - smoothstep(-u_aa, u_aa, dist);
        float vy = clamp(v_uv.y, 0.0, 1.0);
        vec2 n_dir = vec2(0.0);
        float caustic = 0.0;
        vec2 bg_uv = v_bg_uv;
        if (dist > -18.0) {
            n_dir = v_uv * 2.0 - 1.0;
            float edge_zone = clamp(1.0 + float(dist) / 18.0, 0.0, 1.0);
            float ez2 = edge_zone * edge_zone;
            bg_uv = clamp(v_bg_uv - n_dir * (ez2 * 0.012), 0.0, 1.0);
            caustic = ez2 * edge_zone * 0.03 * u_rim_strength;
        }
        vec3 base_rgb;
        float base_a;
        if (u_has_backdrop > 0.5) {
            vec3 bg = texture2D(u_blur, bg_uv).rgb;
            float luma = dot(bg, vec3(0.299, 0.587, 0.114));
            base_rgb = clamp(bg * (1.0 - u_tint * 0.55) + vec3(0.065 + luma * 0.11), 0.0, 1.0);
            base_a = clamp(0.95 + u_tint * 0.08, 0.95, 0.98);
        } else {
            float edge_frost = clamp(1.0 + float(dist) / 22.0, 0.0, 1.0);
            base_rgb = mix(
                vec3(0.09, 0.10, 0.13),
                vec3(0.20, 0.22, 0.27),
                edge_frost * edge_frost * 0.55 + (1.0 - vy) * 0.28
            );
            base_a = clamp(0.24 + u_tint * 0.85, 0.34, 0.72);
        }

        float sheen = (1.0 - smoothstep(0.0, 0.38, vy)) * u_sheen_alpha;
        vec3 glass_rgb = clamp(base_rgb * (1.0 - sheen) + vec3(sheen + caustic), 0.0, 1.0);
        float ga = base_a * mask * u_alpha;
        acc = vec4(glass_rgb * ga, ga) + acc * (1.0 - ga);

        // Razor-thin inside-masked Liquid Glass hairline rim (~1.5-2px at 1080p).
        if (u_rim_strength > 0.001 && dist > -1.5) {
            float d_rim = abs(float(dist) + 0.35);
            float edge_w = 0.40 + float(u_aa) * 0.75;
            if (d_rim < edge_w) {
                float rim_band = (1.0 - smoothstep(0.0, edge_w, d_rim)) * mask;
                float corner_glint = clamp(abs(n_dir.x * n_dir.y) * 1.4, 0.0, 1.0);
                float ri = (mix(0.32, 0.11, vy) + corner_glint * 0.12) * u_rim_strength;
                float ra = clamp(rim_band * ri * u_alpha, 0.0, 1.0);
                acc = vec4(vec3(ra), ra) + acc * (1.0 - ra);
            }
        }
    }

    gl_FragColor = acc;
}
"#;

/// Ultra-fast single-draw-call shader for unfocused full-bleed banner tiles.
/// Combines rounded-corner texture sampling + cheap exterior resting shadow (1 SDF total).
pub const FAST_TILE_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;

uniform vec2 u_canvas;
uniform vec4 u_rect;      // x, y, w, h in virtual dp
uniform vec4 u_uv_rect;   // cover-crop UV rect (u0, v0, u_scale, v_scale)
uniform float u_margin;

varying vec2 v_p;
varying vec2 v_uv;

void main() {
    vec2 padded = u_rect.xy - vec2(u_margin) + a_pos * (u_rect.zw + vec2(u_margin * 2.0));
    vec2 local = padded - u_rect.xy;
    v_p = local - u_rect.zw * 0.5;
    vec2 card_uv = local / max(u_rect.zw, vec2(1.0));
    v_uv = u_uv_rect.xy + card_uv * u_uv_rect.zw;
    vec2 ndc = vec2(
        (padded.x / u_canvas.x) * 2.0 - 1.0,
        1.0 - (padded.y / u_canvas.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
}
"#;

pub const FAST_TILE_FRAG: &str = r#"#version 100
precision mediump float;

varying vec2 v_p;
varying vec2 v_uv;

uniform sampler2D u_tex;
uniform vec2 u_size;
uniform float u_radius;
uniform float u_aa;
uniform float u_alpha;

float rounded_box_sdf(vec2 p, vec2 half_ext, float r) {
    vec2 q = abs(p) - half_ext + vec2(r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
    vec2 half_ext = u_size * 0.5;
    float r = min(u_radius, min(half_ext.x, half_ext.y));
    float dist = rounded_box_sdf(v_p, half_ext, r);

    vec4 acc = vec4(0.0);
    if (dist > -u_aa) {
        // Match SDF_CARD_FRAG resting shadow at lit = 0.0 (alpha=0.38, blur=10, drop_y=3).
        float ny = clamp(v_p.y / max(half_ext.y, 1.0), -1.0, 1.0);
        float sdist = dist - ny * 3.0;
        float sh = 1.0 - smoothstep(-7.0, 10.0, sdist);
        float outside = smoothstep(-u_aa, u_aa, dist);
        float sa = sh * sh * sh * 0.38 * outside * u_alpha;
        acc = vec4(0.0, 0.0, 0.0, sa);
    }

    if (dist < u_aa) {
        float inside = 1.0 - smoothstep(-u_aa, u_aa, dist);
        vec4 tex = texture2D(u_tex, v_uv);
        float a = u_alpha * inside;
        vec4 card = vec4(tex.rgb * a, tex.a * a);
        acc = card + acc * (1.0 - card.a);
    }

    gl_FragColor = acc;
}
"#;

/// Fast full-screen blurred backdrop shader for the App Grid (single texture tap, zero SDF).
pub const BACKDROP_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;
varying vec2 v_uv;

void main() {
    v_uv = vec2(a_pos.x, 1.0 - a_pos.y);
    gl_Position = vec4(a_pos.x * 2.0 - 1.0, 1.0 - a_pos.y * 2.0, 0.0, 1.0);
}
"#;

pub const BACKDROP_FRAG: &str = r#"#version 100
precision mediump float;

varying vec2 v_uv;
uniform sampler2D u_tex;
uniform float u_has_backdrop;
uniform float u_tint;
uniform float u_alpha;

void main() {
    vec3 rgb;
    if (u_has_backdrop > 0.5) {
        rgb = texture2D(u_tex, v_uv).rgb * (1.0 - u_tint);
    } else {
        rgb = vec3(0.08, 0.085, 0.105);
    }
    gl_FragColor = vec4(rgb * u_alpha, u_alpha);
}
"#;

pub const TILE_TEX_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;

uniform vec2 u_canvas;
uniform vec4 u_rect;      // x, y, w, h in dp
uniform vec4 u_uv_rect;   // u0, v0, u_scale, v_scale
uniform vec2 u_tilt;      // tilt impulse

varying vec2 v_uv;
varying vec2 v_card_uv;
varying vec2 v_p;
varying float v_lx;

vec2 apply_tilt(vec2 pos, vec2 center, vec2 half_size, vec2 tilt) {
    vec2 rel = (pos - center) / max(half_size, vec2(1.0));
    float persp = 1.0 + rel.x * tilt.x * 0.09 + rel.y * tilt.y * 0.09;
    vec2 warped = pos + vec2(-rel.y * tilt.x * 1.4, rel.x * tilt.y * 1.4);
    return center + (warped - center) * persp;
}

void main() {
    vec2 pos = u_rect.xy + a_pos * u_rect.zw;
    v_card_uv = a_pos;
    v_p = (a_pos - vec2(0.5)) * u_rect.zw;
    v_lx = 0.45 + u_tilt.x * 0.16;
    v_uv = u_uv_rect.xy + a_pos * u_uv_rect.zw;
    vec2 center = u_rect.xy + u_rect.zw * 0.5;
    vec2 final_pos = apply_tilt(pos, center, u_rect.zw * 0.5, u_tilt);
    vec2 ndc = vec2(
        (final_pos.x / u_canvas.x) * 2.0 - 1.0,
        1.0 - (final_pos.y / u_canvas.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
}
"#;

pub const TILE_TEX_FRAG: &str = r#"#version 100
precision mediump float;
#ifdef GL_FRAGMENT_PRECISION_HIGH
#define HP highp
#else
#define HP mediump
#endif

varying vec2 v_uv;
varying vec2 v_card_uv;
varying HP vec2 v_p;
varying float v_lx;

uniform sampler2D u_tex;
uniform HP vec2 u_size;
uniform HP float u_radius;
uniform HP float u_aa;
uniform float u_alpha;
uniform float u_specular; // 0..1 glossy glass sheen + specular rim on focus

HP float rounded_box_sdf(HP vec2 p, HP vec2 half_ext, HP float r) {
    HP vec2 q = abs(p) - half_ext + vec2(r);
#ifdef GL_FRAGMENT_PRECISION_HIGH
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
#else
    return length(max(q, 0.0) * 0.0625) * 16.0 + min(max(q.x, q.y), 0.0) - r;
#endif
}

void main() {
    float mask = 1.0;
    HP float dist = -100.0;
    if (u_radius > 0.1) {
        HP vec2 half_ext = u_size * 0.5;
        HP float r = min(u_radius, min(half_ext.x, half_ext.y));
        dist = rounded_box_sdf(v_p, half_ext, r);
        mask = 1.0 - smoothstep(-u_aa, u_aa, dist);
        if (mask <= 0.001) {
            discard;
        }
    }

    vec4 tex = texture2D(u_tex, v_uv);
    float a = u_alpha * mask;
    vec3 rgb = tex.rgb * a;
    float out_a = tex.a * a;

    if (u_specular > 0.001 && out_a > 0.001) {
        vec2 uv = clamp(v_card_uv, 0.0, 1.0);
        float top_gloss = (1.0 - smoothstep(0.0, 0.62, uv.y * 0.85 + abs(uv.x - v_lx) * 0.35)) * 0.18 * u_specular * out_a;
        rgb += vec3(top_gloss);
        if (u_radius > 0.1 && dist > -2.0) {
            float d_rim = abs(dist + 0.40);
            float rim_band = (1.0 - smoothstep(0.0, 0.45 + u_aa * 0.75, d_rim)) * mask;
            float rim_a = rim_band * mix(0.38, 0.11, uv.y) * u_specular * u_alpha;
            rgb += vec3(rim_a);
            out_a = clamp(out_a + rim_a * (1.0 - out_a), 0.0, 1.0);
        }
    }

    gl_FragColor = vec4(rgb, out_a);
}
"#;

pub const FULLSCREEN_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;
uniform float u_flip_y;
varying vec2 v_uv;

void main() {
    v_uv = vec2(a_pos.x, u_flip_y > 0.5 ? (1.0 - a_pos.y) : a_pos.y);
    gl_Position = vec4(a_pos * 2.0 - 1.0, 0.0, 1.0);
}
"#;

pub const BLUR_DOWN_FRAG: &str = r#"#version 100
precision mediump float;

varying vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_halfpixel;
uniform float u_offset;

void main() {
    vec2 o = u_halfpixel * u_offset;
    vec4 sum = texture2D(u_tex, v_uv) * 4.0;
    sum += texture2D(u_tex, v_uv - o);
    sum += texture2D(u_tex, v_uv + o);
    sum += texture2D(u_tex, v_uv + vec2(o.x, -o.y));
    sum += texture2D(u_tex, v_uv - vec2(o.x, -o.y));
    gl_FragColor = sum / 8.0;
}
"#;

pub const BLUR_UP_FRAG: &str = r#"#version 100
precision mediump float;

varying vec2 v_uv;
uniform sampler2D u_tex;
uniform vec2 u_halfpixel;
uniform float u_offset;

void main() {
    vec2 o = u_halfpixel * u_offset;
    vec4 sum = texture2D(u_tex, v_uv + vec2(-o.x * 2.0, 0.0));
    sum += texture2D(u_tex, v_uv + vec2(-o.x, o.y)) * 2.0;
    sum += texture2D(u_tex, v_uv + vec2(0.0, o.y * 2.0));
    sum += texture2D(u_tex, v_uv + vec2(o.x, o.y)) * 2.0;
    sum += texture2D(u_tex, v_uv + vec2(o.x * 2.0, 0.0));
    sum += texture2D(u_tex, v_uv + vec2(o.x, -o.y)) * 2.0;
    sum += texture2D(u_tex, v_uv + vec2(0.0, -o.y * 2.0));
    sum += texture2D(u_tex, v_uv + vec2(-o.x, -o.y)) * 2.0;
    gl_FragColor = sum / 12.0;
}
"#;

/// Pre-blends `u_blur_prev` and `u_blur_curr` and applies saturation boost in a tiny blur FBO.
pub const BLUR_MIX_FRAG: &str = r#"#version 100
precision mediump float;

varying vec2 v_uv;
uniform sampler2D u_blur_prev;
uniform sampler2D u_blur_curr;
uniform float u_blend;
uniform float u_sat;

void main() {
    vec3 c0 = texture2D(u_blur_prev, v_uv).rgb;
    vec3 c1 = texture2D(u_blur_curr, v_uv).rgb;
    vec3 c = mix(c0, c1, clamp(u_blend, 0.0, 1.0));
    float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
    vec3 sat = clamp(mix(vec3(l), c, u_sat), 0.0, 1.0);
    gl_FragColor = vec4(sat, 1.0);
}
"#;

pub const TEXT_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;
attribute vec2 a_uv;

uniform vec2 u_canvas;
uniform vec2 u_offset;

varying vec2 v_uv;

void main() {
    v_uv = a_uv;
    vec2 pos = a_pos + u_offset;
    vec2 ndc = vec2(
        (pos.x / u_canvas.x) * 2.0 - 1.0,
        1.0 - (pos.y / u_canvas.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
}
"#;

pub const TEXT_FRAG: &str = r#"#version 100
precision mediump float;

varying vec2 v_uv;
uniform sampler2D u_atlas;
uniform vec4 u_color; // straight RGBA

void main() {
    float cov = texture2D(u_atlas, v_uv).a;
    float a = cov * u_color.a;
    gl_FragColor = vec4(u_color.rgb * a, a);
}
"#;

/// Ultra-cheap flat-color quad shader (scrims, 1dp dividers; zero SDF ALU).
pub const SOLID_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;

uniform vec2 u_canvas;
uniform vec4 u_rect; // x, y, w, h in virtual dp

void main() {
    vec2 pos = u_rect.xy + a_pos * u_rect.zw;
    vec2 ndc = vec2(
        (pos.x / u_canvas.x) * 2.0 - 1.0,
        1.0 - (pos.y / u_canvas.y) * 2.0
    );
    gl_Position = vec4(ndc, 0.0, 1.0);
}
"#;

pub const SOLID_FRAG: &str = r#"#version 100
precision mediump float;

uniform vec4 u_color; // premultiplied RGBA

void main() {
    gl_FragColor = u_color;
}
"#;

/// Ultra-cheap full-screen wallpaper shader with optional single-pass crossfade (zero SDF).
pub const WALLPAPER_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;
uniform vec4 u_uv_rect;
varying vec2 v_uv;
varying float v_norm_y;

void main() {
    v_uv = u_uv_rect.xy + a_pos * u_uv_rect.zw;
    v_norm_y = a_pos.y;
    gl_Position = vec4(a_pos.x * 2.0 - 1.0, 1.0 - a_pos.y * 2.0, 0.0, 1.0);
}
"#;

pub const WALLPAPER_FRAG: &str = r#"#version 100
precision mediump float;

varying vec2 v_uv;
varying float v_norm_y;
uniform sampler2D u_tex0;
uniform sampler2D u_tex1;
uniform float u_blend;
uniform float u_alpha;
uniform float u_top_dim;
uniform float u_dim_cutoff;

void main() {
    vec3 c;
    if (u_blend > 0.001 && u_blend < 0.999) {
        c = mix(texture2D(u_tex0, v_uv).rgb, texture2D(u_tex1, v_uv).rgb, u_blend);
    } else {
        c = texture2D(u_tex1, v_uv).rgb;
    }
    if (v_norm_y < u_dim_cutoff) {
        c *= u_top_dim;
    }
    gl_FragColor = vec4(c * u_alpha, u_alpha);
}
"#;

// SurfaceTexture supplies both the decoder crop and the buffer orientation.
pub const VIDEO_VERT: &str = r#"#version 100
precision highp float;

attribute vec2 a_pos;
uniform mat4 u_transform;
uniform float u_readback;
varying vec2 v_uv;
varying float v_norm_y;

void main() {
    v_uv = (u_transform * vec4(a_pos.x, 1.0 - a_pos.y, 0.0, 1.0)).xy;
    v_norm_y = a_pos.y;
    float y = (1.0 - 2.0 * a_pos.y) * (1.0 - 2.0 * u_readback);
    gl_Position = vec4(2.0 * a_pos.x - 1.0, y, 0.0, 1.0);
}
"#;

pub const VIDEO_FRAG: &str = r#"#version 100
#extension GL_OES_EGL_image_external : require
precision mediump float;

varying vec2 v_uv;
varying float v_norm_y;
uniform samplerExternalOES u_video;
uniform float u_top_dim;
uniform float u_dim_cutoff;

void main() {
    vec3 rgb = texture2D(u_video, v_uv).rgb;
    if (v_norm_y < u_dim_cutoff) {
        rgb *= u_top_dim;
    }
    gl_FragColor = vec4(rgb, 1.0);
}
"#;
