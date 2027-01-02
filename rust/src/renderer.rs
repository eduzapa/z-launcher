use std::collections::HashMap;
use std::ptr;

use log::{error, info};

use crate::gl::*;
use crate::math::cover_uv_rect;
use crate::shaders::*;
use crate::text::{FontPack, FontWeight, TextAtlas};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpuTier {
    Standard,
    Legacy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuProfile {
    pub tier: GpuTier,
    pub blur_w: u32,
    pub blur_h: u32,
    pub light_blur_only: bool,
    pub video_sample_interval_ns: u64,
    pub max_texture_size: u32,
}

pub fn classify_gpu_profile(version: &str, renderer: &str, max_texture_size: u32) -> GpuProfile {
    let ver_lower = version.to_ascii_lowercase();
    let ren_lower = renderer.to_ascii_lowercase();
    let is_es2_only = ver_lower.contains("opengl es 2.") && !ver_lower.contains("opengl es 3.");
    let legacy_patterns = [
        "mali-400",
        "mali-450",
        "mali-470",
        "mali-300",
        "powervr sgx",
        "adreno (tm) 2",
        "adreno (tm) 30",
        "videocore iv",
        "vivante",
        "swiftshader",
        "llvmpipe",
        "emulator",
    ];
    let is_legacy_renderer = legacy_patterns.iter().any(|p| ren_lower.contains(p));
    let safe_max_tex = max_texture_size.max(512);
    if is_es2_only || is_legacy_renderer {
        GpuProfile {
            tier: GpuTier::Legacy,
            blur_w: 128,
            blur_h: 64,
            light_blur_only: true,
            video_sample_interval_ns: 1_200_000_000,
            max_texture_size: safe_max_tex,
        }
    } else {
        GpuProfile {
            tier: GpuTier::Standard,
            blur_w: 160,
            blur_h: 90,
            light_blur_only: false,
            video_sample_interval_ns: 650_000_000,
            max_texture_size: safe_max_tex,
        }
    }
}

unsafe fn init_video_layer(
    gpu_profile: &GpuProfile,
    blur_a: Option<FboTarget>,
    blur_b: Option<FboTarget>,
) -> Result<VideoLayer, String> {
    let program = compile_program(VIDEO_VERT, VIDEO_FRAG, &[(0, "a_pos")], "aerial")?;
    glUseProgram(program);
    glUniform1i(uniform_loc(program, "u_video"), 0);
    let sample = create_fbo_target(gpu_profile.blur_w, gpu_profile.blur_h)
        .ok()
        .or_else(|| {
            if gpu_profile.blur_w != 128 || gpu_profile.blur_h != 64 {
                create_fbo_target(128, 64).ok()
            } else {
                None
            }
        });
    let read_target = blur_b.or(blur_a).or(sample);
    let pixels = read_target
        .map(|t| vec![0u8; (t.width * t.height * 4) as usize])
        .unwrap_or_default();
    Ok(VideoLayer {
        program,
        transform_loc: uniform_loc(program, "u_transform"),
        readback_loc: uniform_loc(program, "u_readback"),
        top_dim_loc: uniform_loc(program, "u_top_dim"),
        dim_cutoff_loc: uniform_loc(program, "u_dim_cutoff"),
        texture: 0,
        transform: [
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ],
        sample,
        last_sample: 0,
        pixels,
    })
}

pub struct GlTexture {
    pub id: GLuint,
    pub width: u32,
    pub height: u32,
}

struct VideoLayer {
    program: GLuint,
    transform_loc: GLint,
    readback_loc: GLint,
    top_dim_loc: GLint,
    dim_cutoff_loc: GLint,
    texture: GLuint,
    transform: [f32; 16],
    sample: Option<FboTarget>,
    last_sample: u64,
    pixels: Vec<u8>,
}

pub struct Renderer {
    quad_vbo: GLuint,
    pub gpu_profile: GpuProfile,
    video_shader_failed: bool,

    sdf_prog: GLuint,
    sdf_loc: SdfLocs,

    glass_prog: GLuint,
    glass_loc: GlassLocs,

    fast_tile_prog: GLuint,
    fast_tile_loc: FastTileLocs,

    backdrop_prog: GLuint,
    backdrop_loc: BackdropLocs,

    tex_prog: GLuint,
    tex_loc: TexLocs,

    blur_down_prog: GLuint,
    blur_down_loc: BlurLocs,

    blur_up_prog: GLuint,
    blur_up_loc: BlurLocs,

    blur_mix_prog: GLuint,
    blur_mix_loc: BlurMixLocs,

    text_prog: GLuint,
    text_loc: TextLocs,

    solid_prog: GLuint,
    solid_loc: SolidLocs,

    wallpaper_prog: GLuint,
    wallpaper_loc: WallpaperLocs,

    raw_backdrop: Option<GlTexture>,
    video: Option<VideoLayer>,
    hb_video_tex: GLuint,
    pub hardware_buffer_backdrop_supported: bool,
    last_video_frame: Option<FboTarget>,
    pub has_last_video_frame: bool,
    blur_a: Option<FboTarget>,
    blur_b: Option<FboTarget>,
    blur_prev: Option<FboTarget>,
    blur_curr: Option<FboTarget>,
    blur_mixed: Option<FboTarget>,
    heavy_blur: Option<FboTarget>,
    pub has_backdrop: bool,
    pub heavy_blur_dirty: bool,
    pub blur_mix_dirty: bool,
    pub blur_blend: f32,
    pub backdrop_upload_buf: Vec<u8>,

    pub wallpaper_prev: Option<GlTexture>,
    pub wallpaper_curr: Option<GlTexture>,
    pub wallpaper_blend: f32,
    pub tile_textures: HashMap<String, GlTexture>,
    pub atlas: TextAtlas,
    pub glyphs_prewarmed: bool,

    pub canvas_w: f32,
    pub canvas_h: f32,
    pub surface_w: u32,
    pub surface_h: u32,
    pub scale: f32,
    pub aa_dp: f32,
}

struct SdfLocs {
    canvas: GLint,
    rect: GLint,
    margin: GLint,
    tilt: GLint,
    size: GLint,
    radius: GLint,
    aa: GLint,
    top_color: GLint,
    bot_color: GLint,
    fill_alpha: GLint,
    sheen_alpha: GLint,
    rim_bright: GLint,
    rim_dim: GLint,
    rim_width: GLint,
    rim_alpha: GLint,
    shadow_alpha: GLint,
    shadow_blur: GLint,
    shadow_drop_y: GLint,
    glow_color: GLint,
    glow_alpha: GLint,
}

struct GlassLocs {
    canvas: GLint,
    rect: GLint,
    margin: GLint,
    size: GLint,
    radius: GLint,
    aa: GLint,
    blur: GLint,
    has_backdrop: GLint,
    tint: GLint,
    alpha: GLint,
    rim_strength: GLint,
    shadow_alpha: GLint,
    shadow_blur: GLint,
    shadow_drop_y: GLint,
    sheen_alpha: GLint,
}

struct FastTileLocs {
    canvas: GLint,
    rect: GLint,
    uv_rect: GLint,
    margin: GLint,
    tex: GLint,
    size: GLint,
    radius: GLint,
    aa: GLint,
    alpha: GLint,
}

struct BackdropLocs {
    tex: GLint,
    has_backdrop: GLint,
    tint: GLint,
    alpha: GLint,
}

struct TexLocs {
    canvas: GLint,
    rect: GLint,
    uv_rect: GLint,
    tilt: GLint,
    tex: GLint,
    size: GLint,
    radius: GLint,
    aa: GLint,
    alpha: GLint,
    specular: GLint,
}

struct BlurLocs {
    flip_y: GLint,
    tex: GLint,
    halfpixel: GLint,
    offset: GLint,
}

struct BlurMixLocs {
    flip_y: GLint,
    blur_prev: GLint,
    blur_curr: GLint,
    blend: GLint,
    sat: GLint,
}

struct TextLocs {
    canvas: GLint,
    offset: GLint,
    atlas: GLint,
    color: GLint,
}

struct SolidLocs {
    canvas: GLint,
    rect: GLint,
    color: GLint,
}

struct WallpaperLocs {
    uv_rect: GLint,
    tex0: GLint,
    tex1: GLint,
    blend: GLint,
    alpha: GLint,
    top_dim: GLint,
    dim_cutoff: GLint,
}

pub struct SdfCardParams {
    pub rect: [f32; 4],
    pub radius: f32,
    pub margin: f32,
    pub tilt: [f32; 2],
    pub top_color: [f32; 4],
    pub bot_color: [f32; 4],
    pub fill_alpha: f32,
    pub sheen_alpha: f32,
    pub rim_bright: f32,
    pub rim_dim: f32,
    pub rim_width: f32,
    pub rim_alpha: f32,
    pub shadow_alpha: f32,
    pub shadow_blur: f32,
    pub shadow_drop_y: f32,
    pub glow_color: [f32; 3],
    pub glow_alpha: f32,
}

pub struct GlassParams {
    pub rect: [f32; 4],
    pub radius: f32,
    pub margin: f32,
    pub tint: f32,
    pub alpha: f32,
    pub rim_strength: f32,
    pub shadow_alpha: f32,
    pub shadow_blur: f32,
    pub shadow_drop_y: f32,
    pub sheen_alpha: f32,
    pub heavy: bool,
}

impl Renderer {
    pub unsafe fn new(canvas_w: f32, canvas_h: f32) -> Result<Self, String> {
        let vendor = gl_string(GL_VENDOR);
        let renderer = gl_string(GL_RENDERER);
        let version = gl_string(GL_VERSION);
        let max_tex = gl_integer(GL_MAX_TEXTURE_SIZE).max(512) as u32;
        let mut gpu_profile = classify_gpu_profile(&version, &renderer, max_tex);

        let quad_verts: [f32; 12] = [
            0.0, 0.0, 1.0, 0.0, 0.0, 1.0,
            0.0, 1.0, 1.0, 0.0, 1.0, 1.0,
        ];
        let mut quad_vbo = 0;
        glGenBuffers(1, &mut quad_vbo);
        glBindBuffer(GL_ARRAY_BUFFER, quad_vbo);
        glBufferData(
            GL_ARRAY_BUFFER,
            (quad_verts.len() * std::mem::size_of::<f32>()) as GLsizeiptr,
            quad_verts.as_ptr() as *const std::os::raw::c_void,
            GL_STATIC_DRAW,
        );
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, ptr::null());
        glDisableVertexAttribArray(1);

        let pos_only = &[(0, "a_pos")];
        let pos_uv = &[(0, "a_pos"), (1, "a_uv")];
        let sdf_prog = compile_program(SDF_CARD_VERT, SDF_CARD_FRAG, pos_only, "sdf")?;
        let glass_prog = compile_program(GLASS_VERT, GLASS_FRAG, pos_only, "glass")?;
        let fast_tile_prog = compile_program(FAST_TILE_VERT, FAST_TILE_FRAG, pos_only, "fast_tile")?;
        let backdrop_prog = compile_program(BACKDROP_VERT, BACKDROP_FRAG, pos_only, "backdrop")?;
        let tex_prog = compile_program(TILE_TEX_VERT, TILE_TEX_FRAG, pos_only, "tex")?;
        let blur_down_prog = compile_program(FULLSCREEN_VERT, BLUR_DOWN_FRAG, pos_only, "blur_down")?;
        let blur_up_prog = compile_program(FULLSCREEN_VERT, BLUR_UP_FRAG, pos_only, "blur_up")?;
        let blur_mix_prog = compile_program(FULLSCREEN_VERT, BLUR_MIX_FRAG, pos_only, "blur_mix")?;
        let text_prog = compile_program(TEXT_VERT, TEXT_FRAG, pos_uv, "text")?;
        let solid_prog = compile_program(SOLID_VERT, SOLID_FRAG, pos_only, "solid")?;
        let wallpaper_prog = compile_program(WALLPAPER_VERT, WALLPAPER_FRAG, pos_only, "wallpaper")?;

        let sdf_loc = SdfLocs {
            canvas: uniform_loc(sdf_prog, "u_canvas"),
            rect: uniform_loc(sdf_prog, "u_rect"),
            margin: uniform_loc(sdf_prog, "u_margin"),
            tilt: uniform_loc(sdf_prog, "u_tilt"),
            size: uniform_loc(sdf_prog, "u_size"),
            radius: uniform_loc(sdf_prog, "u_radius"),
            aa: uniform_loc(sdf_prog, "u_aa"),
            top_color: uniform_loc(sdf_prog, "u_top_color"),
            bot_color: uniform_loc(sdf_prog, "u_bot_color"),
            fill_alpha: uniform_loc(sdf_prog, "u_fill_alpha"),
            sheen_alpha: uniform_loc(sdf_prog, "u_sheen_alpha"),
            rim_bright: uniform_loc(sdf_prog, "u_rim_bright"),
            rim_dim: uniform_loc(sdf_prog, "u_rim_dim"),
            rim_width: uniform_loc(sdf_prog, "u_rim_width"),
            rim_alpha: uniform_loc(sdf_prog, "u_rim_alpha"),
            shadow_alpha: uniform_loc(sdf_prog, "u_shadow_alpha"),
            shadow_blur: uniform_loc(sdf_prog, "u_shadow_blur"),
            shadow_drop_y: uniform_loc(sdf_prog, "u_shadow_drop_y"),
            glow_color: uniform_loc(sdf_prog, "u_glow_color"),
            glow_alpha: uniform_loc(sdf_prog, "u_glow_alpha"),
        };

        let glass_loc = GlassLocs {
            canvas: uniform_loc(glass_prog, "u_canvas"),
            rect: uniform_loc(glass_prog, "u_rect"),
            margin: uniform_loc(glass_prog, "u_margin"),
            size: uniform_loc(glass_prog, "u_size"),
            radius: uniform_loc(glass_prog, "u_radius"),
            aa: uniform_loc(glass_prog, "u_aa"),
            blur: uniform_loc(glass_prog, "u_blur"),
            has_backdrop: uniform_loc(glass_prog, "u_has_backdrop"),
            tint: uniform_loc(glass_prog, "u_tint"),
            alpha: uniform_loc(glass_prog, "u_alpha"),
            rim_strength: uniform_loc(glass_prog, "u_rim_strength"),
            shadow_alpha: uniform_loc(glass_prog, "u_shadow_alpha"),
            shadow_blur: uniform_loc(glass_prog, "u_shadow_blur"),
            shadow_drop_y: uniform_loc(glass_prog, "u_shadow_drop_y"),
            sheen_alpha: uniform_loc(glass_prog, "u_sheen_alpha"),
        };

        let fast_tile_loc = FastTileLocs {
            canvas: uniform_loc(fast_tile_prog, "u_canvas"),
            rect: uniform_loc(fast_tile_prog, "u_rect"),
            uv_rect: uniform_loc(fast_tile_prog, "u_uv_rect"),
            margin: uniform_loc(fast_tile_prog, "u_margin"),
            tex: uniform_loc(fast_tile_prog, "u_tex"),
            size: uniform_loc(fast_tile_prog, "u_size"),
            radius: uniform_loc(fast_tile_prog, "u_radius"),
            aa: uniform_loc(fast_tile_prog, "u_aa"),
            alpha: uniform_loc(fast_tile_prog, "u_alpha"),
        };

        let backdrop_loc = BackdropLocs {
            tex: uniform_loc(backdrop_prog, "u_tex"),
            has_backdrop: uniform_loc(backdrop_prog, "u_has_backdrop"),
            tint: uniform_loc(backdrop_prog, "u_tint"),
            alpha: uniform_loc(backdrop_prog, "u_alpha"),
        };

        let tex_loc = TexLocs {
            canvas: uniform_loc(tex_prog, "u_canvas"),
            rect: uniform_loc(tex_prog, "u_rect"),
            uv_rect: uniform_loc(tex_prog, "u_uv_rect"),
            tilt: uniform_loc(tex_prog, "u_tilt"),
            tex: uniform_loc(tex_prog, "u_tex"),
            size: uniform_loc(tex_prog, "u_size"),
            radius: uniform_loc(tex_prog, "u_radius"),
            aa: uniform_loc(tex_prog, "u_aa"),
            alpha: uniform_loc(tex_prog, "u_alpha"),
            specular: uniform_loc(tex_prog, "u_specular"),
        };

        let blur_down_loc = BlurLocs {
            flip_y: uniform_loc(blur_down_prog, "u_flip_y"),
            tex: uniform_loc(blur_down_prog, "u_tex"),
            halfpixel: uniform_loc(blur_down_prog, "u_halfpixel"),
            offset: uniform_loc(blur_down_prog, "u_offset"),
        };

        let blur_up_loc = BlurLocs {
            flip_y: uniform_loc(blur_up_prog, "u_flip_y"),
            tex: uniform_loc(blur_up_prog, "u_tex"),
            halfpixel: uniform_loc(blur_up_prog, "u_halfpixel"),
            offset: uniform_loc(blur_up_prog, "u_offset"),
        };

        let blur_mix_loc = BlurMixLocs {
            flip_y: uniform_loc(blur_mix_prog, "u_flip_y"),
            blur_prev: uniform_loc(blur_mix_prog, "u_blur_prev"),
            blur_curr: uniform_loc(blur_mix_prog, "u_blur_curr"),
            blend: uniform_loc(blur_mix_prog, "u_blend"),
            sat: uniform_loc(blur_mix_prog, "u_sat"),
        };

        let text_loc = TextLocs {
            canvas: uniform_loc(text_prog, "u_canvas"),
            offset: uniform_loc(text_prog, "u_offset"),
            atlas: uniform_loc(text_prog, "u_atlas"),
            color: uniform_loc(text_prog, "u_color"),
        };

        let solid_loc = SolidLocs {
            canvas: uniform_loc(solid_prog, "u_canvas"),
            rect: uniform_loc(solid_prog, "u_rect"),
            color: uniform_loc(solid_prog, "u_color"),
        };

        let wallpaper_loc = WallpaperLocs {
            uv_rect: uniform_loc(wallpaper_prog, "u_uv_rect"),
            tex0: uniform_loc(wallpaper_prog, "u_tex0"),
            tex1: uniform_loc(wallpaper_prog, "u_tex1"),
            blend: uniform_loc(wallpaper_prog, "u_blend"),
            alpha: uniform_loc(wallpaper_prog, "u_alpha"),
            top_dim: uniform_loc(wallpaper_prog, "u_top_dim"),
            dim_cutoff: uniform_loc(wallpaper_prog, "u_dim_cutoff"),
        };

        let (blur_a, blur_b, blur_prev, blur_curr, blur_mixed, heavy_blur) =
            if gpu_profile.light_blur_only {
                let a = create_fbo_target(64, 32).ok();
                let prev = create_fbo_target(128, 64).ok();
                let curr = create_fbo_target(128, 64).ok();
                let mixed = create_fbo_target(128, 64).ok();
                if a.is_none() || prev.is_none() || curr.is_none() || mixed.is_none() {
                    error!("Failed to create one or more Legacy POT blur FBOs");
                }
                (a, None, prev, curr, mixed, None)
            } else {
                let a = create_fbo_target(80, 45).ok();
                let b = create_fbo_target(40, 22).ok();
                let prev = create_fbo_target(160, 90).ok();
                let curr = create_fbo_target(160, 90).ok();
                let mixed = create_fbo_target(160, 90).ok();
                let heavy = create_fbo_target(160, 90).ok();
                if a.is_some() && b.is_some() && prev.is_some() && curr.is_some() && mixed.is_some() && heavy.is_some() {
                    (a, b, prev, curr, mixed, heavy)
                } else {
                    for target in [a, b, prev, curr, mixed, heavy].into_iter().flatten() {
                        delete_fbo_target(target);
                    }
                    info!("NPOT blur FBOs unavailable, falling back to POT 128x64 blur targets");
                    gpu_profile.blur_w = 128;
                    gpu_profile.blur_h = 64;
                    let pa = create_fbo_target(64, 32).ok();
                    let pb = create_fbo_target(32, 16).ok();
                    let pprev = create_fbo_target(128, 64).ok();
                    let pcurr = create_fbo_target(128, 64).ok();
                    let pmixed = create_fbo_target(128, 64).ok();
                    let pheavy = create_fbo_target(128, 64).ok();
                    if pa.is_none() || pb.is_none() || pprev.is_none() || pcurr.is_none() || pmixed.is_none() || pheavy.is_none() {
                        error!("Failed to create one or more POT fallback blur FBOs");
                    }
                    (pa, pb, pprev, pcurr, pmixed, pheavy)
                }
            };

        let (video, video_shader_failed) = match init_video_layer(&gpu_profile, blur_a, blur_b) {
            Ok(layer) => (Some(layer), false),
            Err(e) => {
                error!("Video shader unavailable: {e}");
                (None, true)
            }
        };
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glBindBuffer(GL_ARRAY_BUFFER, quad_vbo);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, ptr::null());
        glDisableVertexAttribArray(1);

        let hardware_buffer_backdrop_supported = hardware_buffer_egl_supported();
        let atlas_dim = max_tex.min(1024);
        let atlas = TextAtlas::new(atlas_dim, atlas_dim);
        info!(
            "GL initialized: vendor={vendor} renderer={renderer} version={version} max_tex={max_tex} tier={:?} blur={}x{} ahb_egl={hardware_buffer_backdrop_supported}",
            gpu_profile.tier, gpu_profile.blur_w, gpu_profile.blur_h
        );
        let gl_err = glGetError();
        if gl_err != GL_NO_ERROR {
            error!("GL error after Renderer::new: 0x{gl_err:x}");
        }

        Ok(Self {
            quad_vbo,
            gpu_profile,
            video_shader_failed,
            sdf_prog,
            sdf_loc,
            glass_prog,
            glass_loc,
            fast_tile_prog,
            fast_tile_loc,
            backdrop_prog,
            backdrop_loc,
            tex_prog,
            tex_loc,
            blur_down_prog,
            blur_down_loc,
            blur_up_prog,
            blur_up_loc,
            blur_mix_prog,
            blur_mix_loc,
            text_prog,
            text_loc,
            solid_prog,
            solid_loc,
            wallpaper_prog,
            wallpaper_loc,
            raw_backdrop: None,
            video,
            hb_video_tex: 0,
            hardware_buffer_backdrop_supported,
            last_video_frame: None,
            has_last_video_frame: false,
            blur_a,
            blur_b,
            blur_prev,
            blur_curr,
            blur_mixed,
            heavy_blur,
            has_backdrop: false,
            heavy_blur_dirty: false,
            blur_mix_dirty: false,
            blur_blend: 1.0,
            backdrop_upload_buf: Vec::new(),
            wallpaper_prev: None,
            wallpaper_curr: None,
            wallpaper_blend: 1.0,
            tile_textures: HashMap::new(),
            atlas,
            glyphs_prewarmed: false,
            canvas_w,
            canvas_h,
            surface_w: 1920,
            surface_h: 1080,
            scale: 2.0,
            aa_dp: 0.5,
        })
    }

    unsafe fn bind_quad_vertices(&self) {
        glBindBuffer(GL_ARRAY_BUFFER, self.quad_vbo);
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 8, ptr::null());
        glDisableVertexAttribArray(1);
    }

    pub unsafe fn set_viewport(&mut self, width: u32, height: u32) {
        let old_scale = self.scale;
        self.surface_w = width.max(1);
        self.surface_h = height.max(1);
        self.scale = (self.surface_w as f32 / self.canvas_w).max(0.5);
        self.aa_dp = (1.0 / self.scale).max(0.25);
        glViewport(0, 0, self.surface_w as GLsizei, self.surface_h as GLsizei);
        if self.scale != old_scale {
            self.atlas.clear();
            self.glyphs_prewarmed = false;
        }
        info!(
            "Surface resized: {}x{} (virtual {}x{}, scale={:.2}, aa={:.2}dp)",
            self.surface_w, self.surface_h, self.canvas_w, self.canvas_h, self.scale, self.aa_dp
        );
    }

    pub unsafe fn upload_tile_texture(&mut self, key: &str, width: u32, height: u32, rgba: &[u8]) {
        if let Some(old) = self.tile_textures.remove(key) {
            glDeleteTextures(1, &old.id);
        }
        let id = create_rgba_texture(width, height, Some(rgba));
        self.tile_textures.insert(key.to_string(), GlTexture { id, width, height });
    }

    pub unsafe fn upload_static_wallpaper(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
        crossfade: bool,
        update_blur: bool,
        need_heavy: bool,
    ) {
        let do_fade = crossfade && self.wallpaper_curr.is_some();
        if do_fade {
            if let Some(old) = self.wallpaper_prev.take() {
                glDeleteTextures(1, &old.id);
            }
            self.wallpaper_prev = self.wallpaper_curr.take();
            self.wallpaper_blend = 0.0;
        } else {
            if let Some(old) = self.wallpaper_prev.take() {
                glDeleteTextures(1, &old.id);
            }
            if let Some(old) = self.wallpaper_curr.take() {
                glDeleteTextures(1, &old.id);
            }
            self.wallpaper_blend = 1.0;
        }
        let id = create_rgba_texture(width, height, Some(rgba));
        self.wallpaper_curr = Some(GlTexture { id, width, height });
        if update_blur || !self.has_backdrop {
            let instant = !do_fade || !self.has_backdrop;
            self.blur_from_texture(id, width, height, instant, need_heavy);
        }
    }

    pub unsafe fn step_wallpaper_blend(&mut self, dt: f32) {
        if self.wallpaper_blend < 1.0 {
            self.wallpaper_blend = (self.wallpaper_blend + dt / 0.55).min(1.0);
            if self.wallpaper_blend >= 1.0 {
                if let Some(old) = self.wallpaper_prev.take() {
                    glDeleteTextures(1, &old.id);
                }
            }
        }
    }

    pub unsafe fn upload_backdrop_frame(&mut self, width: u32, height: u32, rgba: &[u8], need_heavy: bool) {
        glActiveTexture(GL_TEXTURE0);
        let reuse = self
            .raw_backdrop
            .as_ref()
            .is_some_and(|t| t.width == width && t.height == height);
        let tex_id = if reuse {
            let id = self.raw_backdrop.as_ref().unwrap().id;
            update_rgba_texture(id, width, height, rgba);
            id
        } else {
            if let Some(old) = self.raw_backdrop.take() {
                glDeleteTextures(1, &old.id);
            }
            let id = create_rgba_texture(width, height, Some(rgba));
            self.raw_backdrop = Some(GlTexture { id, width, height });
            id
        };
        self.blur_from_texture(tex_id, width, height, false, need_heavy);
    }

    unsafe fn blur_from_texture(
        &mut self,
        src_tex: GLuint,
        src_w: u32,
        src_h: u32,
        instant: bool,
        compute_heavy: bool,
    ) {
        if self.has_backdrop && !instant {
            if self.blur_blend < 0.99 {
                if let (Some(prev), Some(curr), Some(mixed)) =
                    (self.blur_prev, self.blur_curr, self.blur_mixed)
                {
                    glDisable(GL_BLEND);
                    self.bind_quad_vertices();
                    // Neutral saturation (1.0) so swapping blur_prev <- blur_mixed never double-saturates.
                    self.run_blur_mix(prev, curr, mixed, self.blur_blend, 1.0);
                    std::mem::swap(&mut self.blur_prev, &mut self.blur_mixed);
                }
            } else {
                std::mem::swap(&mut self.blur_prev, &mut self.blur_curr);
            }
            self.blur_blend = 0.0;
        } else {
            self.blur_blend = 1.0;
        }

        let (Some(a), Some(prev), Some(curr)) = (self.blur_a, self.blur_prev, self.blur_curr) else {
            return;
        };

        glDisable(GL_BLEND);
        self.bind_quad_vertices();

        if let Some(b) = self.blur_b {
            self.run_blur_pass(self.blur_down_prog, &self.blur_down_loc, src_tex, src_w, src_h, a, true, 1.8);
            self.run_blur_pass(self.blur_down_prog, &self.blur_down_loc, a.tex, a.width, a.height, b, false, 2.2);
            self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, b.tex, b.width, b.height, a, false, 2.6);
            self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, a.tex, a.width, a.height, curr, false, 3.0);
            self.heavy_blur_dirty = self.heavy_blur.is_some();
            self.blur_mix_dirty = true;
            if compute_heavy && self.heavy_blur.is_some() {
                self.update_heavy_blur_locked();
            }
        } else {
            // Legacy / Mali-4xx fast 2-pass Kawase blur (POT 64x32 -> 128x64, no heavy pass).
            self.run_blur_pass(self.blur_down_prog, &self.blur_down_loc, src_tex, src_w, src_h, a, true, 2.4);
            self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, a.tex, a.width, a.height, curr, false, 3.2);
            self.heavy_blur_dirty = false;
            self.blur_mix_dirty = true;
        }

        if !self.has_backdrop || instant {
            self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, curr.tex, curr.width, curr.height, prev, false, 0.0);
            self.blur_blend = 1.0;
        }

        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, self.surface_w as GLsizei, self.surface_h as GLsizei);
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        self.has_backdrop = true;
    }

    pub unsafe fn ensure_mixed_blur(&mut self) {
        if !self.blur_mix_dirty || !self.has_backdrop {
            return;
        }
        let (Some(prev), Some(curr), Some(mixed)) = (self.blur_prev, self.blur_curr, self.blur_mixed) else {
            return;
        };
        glDisable(GL_BLEND);
        self.bind_quad_vertices();
        self.run_blur_mix(prev, curr, mixed, self.blur_blend, 1.12);
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, self.surface_w as GLsizei, self.surface_h as GLsizei);
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        self.blur_mix_dirty = false;
    }

    unsafe fn run_blur_mix(
        &self,
        prev: FboTarget,
        curr: FboTarget,
        dst: FboTarget,
        blend: f32,
        sat: f32,
    ) {
        glBindFramebuffer(GL_FRAMEBUFFER, dst.fbo);
        glViewport(0, 0, dst.width as GLsizei, dst.height as GLsizei);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glUseProgram(self.blur_mix_prog);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, prev.tex);
        glUniform1i(self.blur_mix_loc.blur_prev, 0);
        glActiveTexture(GL_TEXTURE1);
        glBindTexture(GL_TEXTURE_2D, curr.tex);
        glUniform1i(self.blur_mix_loc.blur_curr, 1);
        glUniform1f(self.blur_mix_loc.flip_y, 0.0);
        glUniform1f(self.blur_mix_loc.blend, blend);
        glUniform1f(self.blur_mix_loc.sat, sat);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glActiveTexture(GL_TEXTURE1);
        glBindTexture(GL_TEXTURE_2D, 0);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, 0);
    }

    pub unsafe fn ensure_heavy_blur(&mut self) {
        if !self.heavy_blur_dirty || !self.has_backdrop || self.heavy_blur.is_none() {
            return;
        }
        glDisable(GL_BLEND);
        self.bind_quad_vertices();
        self.update_heavy_blur_locked();
        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, self.surface_w as GLsizei, self.surface_h as GLsizei);
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
    }

    unsafe fn update_heavy_blur_locked(&mut self) {
        let (Some(a), Some(b), Some(heavy)) = (self.blur_a, self.blur_b, self.heavy_blur) else {
            return;
        };
        self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, b.tex, b.width, b.height, a, false, 3.4);
        self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, a.tex, a.width, a.height, heavy, false, 3.8);
        self.heavy_blur_dirty = false;
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn run_blur_pass(
        &self,
        prog: GLuint,
        loc: &BlurLocs,
        src_tex: GLuint,
        src_w: u32,
        src_h: u32,
        dst: FboTarget,
        flip_y: bool,
        offset: f32,
    ) {
        glBindFramebuffer(GL_FRAMEBUFFER, dst.fbo);
        glViewport(0, 0, dst.width as GLsizei, dst.height as GLsizei);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        glUseProgram(prog);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, src_tex);
        glUniform1i(loc.tex, 0);
        glUniform1f(loc.flip_y, if flip_y { 1.0 } else { 0.0 });
        glUniform2f(loc.halfpixel, 0.5 / src_w.max(1) as f32, 0.5 / src_h.max(1) as f32);
        glUniform1f(loc.offset, offset);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }

    pub unsafe fn begin_frame(&mut self, transparent: bool) {
        self.atlas.begin_frame();
        glDisable(GL_DEPTH_TEST);
        glDisable(GL_CULL_FACE);
        glClearColor(0.0, 0.0, 0.0, if transparent { 0.0 } else { 1.0 });
        glClear(GL_COLOR_BUFFER_BIT);
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        self.bind_quad_vertices();
    }

    pub unsafe fn set_video_texture(&mut self, texture: GLuint, transform: [f32; 16]) -> bool {
        if self.video_shader_failed {
            return false;
        }
        if let Some(video) = self.video.as_mut() {
            video.texture = texture;
            video.transform = transform;
            return true;
        }
        match init_video_layer(&self.gpu_profile, self.blur_a, self.blur_b) {
            Ok(mut layer) => {
                layer.texture = texture;
                layer.transform = transform;
                self.video = Some(layer);
                true
            }
            Err(e) => {
                error!("Video shader unavailable: {e}");
                self.video_shader_failed = true;
                false
            }
        }
    }

    pub unsafe fn draw_video(&self, readback: bool, top_dim: f32, dim_cutoff: f32) {
        let Some(video) = self.video.as_ref().filter(|v| v.texture != 0) else { return };
        glDisable(GL_BLEND);
        self.bind_quad_vertices();
        glUseProgram(video.program);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_EXTERNAL_OES, video.texture);
        glUniformMatrix4fv(video.transform_loc, 1, GL_FALSE, video.transform.as_ptr());
        glUniform1f(video.readback_loc, if readback { 1.0 } else { 0.0 });
        glUniform1f(video.top_dim_loc, top_dim);
        glUniform1f(video.dim_cutoff_loc, dim_cutoff);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glEnable(GL_BLEND);
    }

    pub unsafe fn ensure_hb_video_texture(&mut self) -> GLuint {
        if self.hb_video_tex != 0 {
            return self.hb_video_tex;
        }
        let mut id = 0;
        glGenTextures(1, &mut id);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_EXTERNAL_OES, id);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        glBindTexture(GL_TEXTURE_EXTERNAL_OES, 0);
        self.hb_video_tex = id;
        id
    }

    pub fn reset_video_sample_timer(&mut self) {
        if let Some(video) = self.video.as_mut() {
            video.last_sample = 0;
        }
    }

    pub fn clear_last_video_frame(&mut self) {
        self.has_last_video_frame = false;
    }

    unsafe fn capture_last_video_frame_locked(&mut self) {
        if !self.video.as_ref().is_some_and(|v| v.texture != 0) {
            return;
        }
        let target_w = self.surface_w.clamp(640, 1920);
        let target_h = self.surface_h.clamp(360, 1080);
        let need_alloc = self
            .last_video_frame
            .is_none_or(|f| f.width != target_w || f.height != target_h);
        if need_alloc {
            if let Some(old) = self.last_video_frame.take() {
                delete_fbo_target(old);
            }
            self.last_video_frame = create_fbo_target(target_w, target_h)
                .ok()
                .or_else(|| create_fbo_target(960, 540).ok());
        }
        let Some(fbo) = self.last_video_frame else {
            return;
        };
        glDisable(GL_BLEND);
        self.bind_quad_vertices();
        glBindFramebuffer(GL_FRAMEBUFFER, fbo.fbo);
        glViewport(0, 0, fbo.width as GLsizei, fbo.height as GLsizei);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        self.draw_video(true, 1.0, 0.0);
        self.has_last_video_frame = true;
    }

    pub unsafe fn draw_last_video_frame(
        &self,
        alpha: f32,
        opaque: bool,
        top_dim: f32,
        dim_cutoff: f32,
    ) -> bool {
        if !self.has_last_video_frame {
            return false;
        }
        let Some(fbo) = self.last_video_frame else {
            return false;
        };
        let tex = GlTexture {
            id: fbo.tex,
            width: fbo.width,
            height: fbo.height,
        };
        self.draw_wallpaper(None, &tex, 1.0, alpha, opaque, top_dim, dim_cutoff);
        true
    }

    // Downsample video directly on the GPU into blur_a/blur_b and read back only the tiny
    // luma target (40x22 on Standard, 64x32 on Legacy) for brightness/tint analysis.
    pub unsafe fn prepare_video_backdrop_sample(
        &mut self,
        now: u64,
        force_immediate: bool,
        capture_last_frame: bool,
    ) -> Option<(&[u8], u32, u32)> {
        let (target, a, b_opt) = {
            let video = self.video.as_ref().filter(|v| v.texture != 0)?;
            let target = video.sample?;
            if !force_immediate
                && now.saturating_sub(video.last_sample) < self.gpu_profile.video_sample_interval_ns
            {
                return None;
            }
            let a = self.blur_a?;
            (target, a, self.blur_b)
        };

        // Run before target/readback so glReadPixels guarantees the GPU finished reading hb_video_tex.
        if capture_last_frame {
            self.capture_last_video_frame_locked();
        }

        glDisable(GL_BLEND);
        self.bind_quad_vertices();
        glBindFramebuffer(GL_FRAMEBUFFER, target.fbo);
        glViewport(0, 0, target.width as GLsizei, target.height as GLsizei);
        glClearColor(0.0, 0.0, 0.0, 1.0);
        glClear(GL_COLOR_BUFFER_BIT);
        self.draw_video(true, 1.0, 0.0);

        // draw_video re-enables GL_BLEND; turn it back off for offscreen downsample passes.
        glDisable(GL_BLEND);
        let first_offset = if b_opt.is_some() { 1.8 } else { 2.4 };
        self.run_blur_pass(
            self.blur_down_prog,
            &self.blur_down_loc,
            target.tex,
            target.width,
            target.height,
            a,
            true,
            first_offset,
        );
        let read_target = if let Some(b) = b_opt {
            self.run_blur_pass(
                self.blur_down_prog,
                &self.blur_down_loc,
                a.tex,
                a.width,
                a.height,
                b,
                false,
                2.2,
            );
            b
        } else {
            a
        };

        let rw = read_target.width;
        let rh = read_target.height;
        let byte_len = (rw * rh * 4) as usize;
        let video = self.video.as_mut()?;
        if video.pixels.len() != byte_len {
            video.pixels.resize(byte_len, 0);
        }
        glBindFramebuffer(GL_FRAMEBUFFER, read_target.fbo);
        glReadPixels(
            0,
            0,
            rw as GLsizei,
            rh as GLsizei,
            GL_RGBA,
            GL_UNSIGNED_BYTE,
            video.pixels.as_mut_ptr().cast(),
        );
        // Flip rows vertically in-place so row 0 is the top of the screen (bottom 28% = Dock).
        let row_bytes = (rw * 4) as usize;
        let h = rh as usize;
        for y in 0..(h / 2) {
            let top = y * row_bytes;
            let bot = (h - 1 - y) * row_bytes;
            let (left, right) = video.pixels.split_at_mut(bot);
            left[top..top + row_bytes].swap_with_slice(&mut right[..row_bytes]);
        }

        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, self.surface_w as GLsizei, self.surface_h as GLsizei);
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        video.last_sample = now;
        Some((&video.pixels, rw, rh))
    }

    pub unsafe fn commit_video_backdrop_blur(&mut self, need_heavy: bool) {
        if self.has_backdrop {
            if self.blur_blend < 0.99 {
                if let (Some(prev), Some(curr), Some(mixed)) =
                    (self.blur_prev, self.blur_curr, self.blur_mixed)
                {
                    glDisable(GL_BLEND);
                    self.bind_quad_vertices();
                    self.run_blur_mix(prev, curr, mixed, self.blur_blend, 1.0);
                    std::mem::swap(&mut self.blur_prev, &mut self.blur_mixed);
                }
            } else {
                std::mem::swap(&mut self.blur_prev, &mut self.blur_curr);
            }
            self.blur_blend = 0.0;
        } else {
            self.blur_blend = 1.0;
        }

        let (Some(a), Some(prev), Some(curr)) = (self.blur_a, self.blur_prev, self.blur_curr) else {
            return;
        };

        glDisable(GL_BLEND);
        self.bind_quad_vertices();
        if let Some(b) = self.blur_b {
            self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, b.tex, b.width, b.height, a, false, 2.6);
            self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, a.tex, a.width, a.height, curr, false, 3.0);
            self.heavy_blur_dirty = self.heavy_blur.is_some();
            self.blur_mix_dirty = true;
            if need_heavy && self.heavy_blur.is_some() {
                self.update_heavy_blur_locked();
            }
        } else {
            self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, a.tex, a.width, a.height, curr, false, 3.2);
            self.heavy_blur_dirty = false;
            self.blur_mix_dirty = true;
        }

        if !self.has_backdrop {
            self.run_blur_pass(self.blur_up_prog, &self.blur_up_loc, curr.tex, curr.width, curr.height, prev, false, 0.0);
            self.blur_blend = 1.0;
        }

        glBindFramebuffer(GL_FRAMEBUFFER, 0);
        glViewport(0, 0, self.surface_w as GLsizei, self.surface_h as GLsizei);
        glEnable(GL_BLEND);
        glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        self.has_backdrop = true;
    }

    pub unsafe fn draw_fast_backdrop(&self, tint: f32, alpha: f32, opaque: bool) {
        let target = self
            .heavy_blur
            .as_ref()
            .or(self.blur_mixed.as_ref())
            .or(self.blur_curr.as_ref());
        self.draw_backdrop(target, tint, alpha, opaque);
    }

    unsafe fn draw_backdrop(&self, target: Option<&FboTarget>, tint: f32, alpha: f32, opaque: bool) {
        if alpha <= 0.004 {
            return;
        }
        if opaque {
            glDisable(GL_BLEND);
        }
        let l = &self.backdrop_loc;
        glUseProgram(self.backdrop_prog);
        let use_bg = self.has_backdrop && target.is_some();
        glUniform1f(l.has_backdrop, if use_bg { 1.0 } else { 0.0 });
        if let Some(t) = target.filter(|_| use_bg) {
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, t.tex);
            glUniform1i(l.tex, 0);
        }
        glUniform1f(l.tint, tint);
        glUniform1f(l.alpha, alpha);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        if opaque {
            glEnable(GL_BLEND);
            glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_wallpaper(
        &self,
        prev: Option<&GlTexture>,
        curr: &GlTexture,
        blend: f32,
        alpha: f32,
        opaque: bool,
        top_dim: f32,
        dim_cutoff: f32,
    ) {
        if alpha <= 0.004 {
            return;
        }
        let uv_rect = cover_uv_rect(curr.width as f32, curr.height as f32, self.canvas_w, self.canvas_h);
        if opaque {
            glDisable(GL_BLEND);
        }
        let l = &self.wallpaper_loc;
        glUseProgram(self.wallpaper_prog);
        glUniform4f(l.uv_rect, uv_rect[0], uv_rect[1], uv_rect[2], uv_rect[3]);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, prev.unwrap_or(curr).id);
        glUniform1i(l.tex0, 0);
        glActiveTexture(GL_TEXTURE1);
        glBindTexture(GL_TEXTURE_2D, curr.id);
        glUniform1i(l.tex1, 1);
        glUniform1f(l.blend, if prev.is_some() { blend.clamp(0.0, 1.0) } else { 1.0 });
        glUniform1f(l.alpha, alpha);
        glUniform1f(l.top_dim, top_dim);
        glUniform1f(l.dim_cutoff, dim_cutoff);
        glDrawArrays(GL_TRIANGLES, 0, 6);
        glActiveTexture(GL_TEXTURE0);
        if opaque {
            glEnable(GL_BLEND);
            glBlendFunc(GL_ONE, GL_ONE_MINUS_SRC_ALPHA);
        }
    }

    pub unsafe fn draw_fast_tile(&self, tex: &GlTexture, rect: [f32; 4], radius: f32, alpha: f32) {
        let uv_rect = cover_uv_rect(tex.width as f32, tex.height as f32, rect[2], rect[3]);
        let l = &self.fast_tile_loc;
        glUseProgram(self.fast_tile_prog);
        glUniform2f(l.canvas, self.canvas_w, self.canvas_h);
        glUniform4f(l.rect, rect[0], rect[1], rect[2], rect[3]);
        glUniform4f(l.uv_rect, uv_rect[0], uv_rect[1], uv_rect[2], uv_rect[3]);
        glUniform1f(l.margin, 12.0);
        glUniform2f(l.size, rect[2], rect[3]);
        glUniform1f(l.radius, radius);
        glUniform1f(l.aa, self.aa_dp);
        glUniform1f(l.alpha, alpha);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex.id);
        glUniform1i(l.tex, 0);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }

    pub unsafe fn draw_sdf_card(&self, p: &SdfCardParams) {
        let l = &self.sdf_loc;
        glUseProgram(self.sdf_prog);
        glUniform2f(l.canvas, self.canvas_w, self.canvas_h);
        glUniform4f(l.rect, p.rect[0], p.rect[1], p.rect[2], p.rect[3]);
        glUniform1f(l.margin, p.margin);
        glUniform2f(l.tilt, p.tilt[0], p.tilt[1]);
        glUniform2f(l.size, p.rect[2], p.rect[3]);
        glUniform1f(l.radius, p.radius);
        glUniform1f(l.aa, self.aa_dp);
        glUniform4f(l.top_color, p.top_color[0], p.top_color[1], p.top_color[2], p.top_color[3]);
        glUniform4f(l.bot_color, p.bot_color[0], p.bot_color[1], p.bot_color[2], p.bot_color[3]);
        glUniform1f(l.fill_alpha, p.fill_alpha);
        glUniform1f(l.sheen_alpha, p.sheen_alpha);
        glUniform1f(l.rim_bright, p.rim_bright);
        glUniform1f(l.rim_dim, p.rim_dim);
        glUniform1f(l.rim_width, p.rim_width);
        glUniform1f(l.rim_alpha, p.rim_alpha);
        glUniform1f(l.shadow_alpha, p.shadow_alpha);
        glUniform1f(l.shadow_blur, p.shadow_blur);
        glUniform1f(l.shadow_drop_y, p.shadow_drop_y);
        glUniform3f(l.glow_color, p.glow_color[0], p.glow_color[1], p.glow_color[2]);
        glUniform1f(l.glow_alpha, p.glow_alpha);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }

    pub unsafe fn draw_glass(&self, p: &GlassParams) {
        let l = &self.glass_loc;
        glUseProgram(self.glass_prog);
        glUniform2f(l.canvas, self.canvas_w, self.canvas_h);
        glUniform4f(l.rect, p.rect[0], p.rect[1], p.rect[2], p.rect[3]);
        glUniform1f(l.margin, p.margin);
        glUniform2f(l.size, p.rect[2], p.rect[3]);
        glUniform1f(l.radius, p.radius);
        glUniform1f(l.aa, self.aa_dp);

        let target_tex = if p.heavy {
            self.heavy_blur
                .as_ref()
                .or(self.blur_mixed.as_ref())
                .or(self.blur_curr.as_ref())
        } else {
            self.blur_mixed.as_ref().or(self.blur_curr.as_ref())
        };
        let use_backdrop = self.has_backdrop && target_tex.is_some();
        glUniform1f(l.has_backdrop, if use_backdrop { 1.0 } else { 0.0 });
        if let Some(t) = target_tex.filter(|_| use_backdrop) {
            glActiveTexture(GL_TEXTURE0);
            glBindTexture(GL_TEXTURE_2D, t.tex);
            glUniform1i(l.blur, 0);
        }

        glUniform1f(l.tint, p.tint);
        glUniform1f(l.alpha, p.alpha);
        glUniform1f(l.rim_strength, p.rim_strength);
        glUniform1f(l.shadow_alpha, p.shadow_alpha);
        glUniform1f(l.shadow_blur, p.shadow_blur);
        glUniform1f(l.shadow_drop_y, p.shadow_drop_y);
        glUniform1f(l.sheen_alpha, p.sheen_alpha);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_texture_rect(
        &self,
        tex: &GlTexture,
        rect: [f32; 4],
        radius: f32,
        alpha: f32,
        specular: f32,
        tilt: [f32; 2],
        cover: bool,
    ) {
        let uv_rect = if cover {
            cover_uv_rect(tex.width as f32, tex.height as f32, rect[2], rect[3])
        } else {
            [0.0, 0.0, 1.0, 1.0]
        };
        let l = &self.tex_loc;
        glUseProgram(self.tex_prog);
        glUniform2f(l.canvas, self.canvas_w, self.canvas_h);
        glUniform4f(l.rect, rect[0], rect[1], rect[2], rect[3]);
        glUniform4f(l.uv_rect, uv_rect[0], uv_rect[1], uv_rect[2], uv_rect[3]);
        glUniform2f(l.tilt, tilt[0], tilt[1]);
        glUniform2f(l.size, rect[2], rect[3]);
        glUniform1f(l.radius, radius);
        glUniform1f(l.aa, self.aa_dp);
        glUniform1f(l.alpha, alpha);
        glUniform1f(l.specular, specular);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, tex.id);
        glUniform1i(l.tex, 0);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }

    pub unsafe fn draw_solid_rect(&self, rect: [f32; 4], color: [f32; 4]) {
        let a = color[3];
        if a <= 0.002 {
            return;
        }
        let l = &self.solid_loc;
        glUseProgram(self.solid_prog);
        glUniform2f(l.canvas, self.canvas_w, self.canvas_h);
        glUniform4f(l.rect, rect[0], rect[1], rect[2], rect[3]);
        glUniform4f(l.color, color[0] * a, color[1] * a, color[2] * a, a);
        glDrawArrays(GL_TRIANGLES, 0, 6);
    }

    pub unsafe fn prewarm_ui_glyphs(&mut self, fonts: &FontPack) {
        const UI_CHARS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzáéíóúñÁÉÍÓÚÑ0123456789 .,-·:+&'()/!…%~‹›✓⌄•";
        self.atlas.prewarm(fonts, FontWeight::SemiBold, 38.0, self.scale, "0123456789: ");
        self.atlas.prewarm(fonts, FontWeight::SemiBold, 17.0, self.scale, UI_CHARS);
        self.atlas.prewarm(fonts, FontWeight::SemiBold, 14.5, self.scale, UI_CHARS);
        self.atlas.prewarm(fonts, FontWeight::SemiBold, 13.5, self.scale, UI_CHARS);
        self.atlas.prewarm(fonts, FontWeight::Medium, 13.5, self.scale, UI_CHARS);
        self.atlas.prewarm(fonts, FontWeight::Medium, 12.5, self.scale, UI_CHARS);
        self.atlas.prewarm(fonts, FontWeight::Medium, 11.5, self.scale, UI_CHARS);
        self.glyphs_prewarmed = true;
        info!("Prewarmed UI glyph atlas");
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_text(
        &mut self,
        fonts: &FontPack,
        weight: FontWeight,
        size_dp: f32,
        render_scale: f32,
        text: &str,
        x_dp: f32,
        baseline_y_dp: f32,
        letter_spacing_dp: f32,
        color: [f32; 4],
        shadow_alpha: f32,
        shadow_offset_y: f32,
    ) {
        if text.is_empty() || color[3] <= 0.005 {
            return;
        }
        let l = &self.text_loc;
        glUseProgram(self.text_prog);
        glUniform2f(l.canvas, self.canvas_w, self.canvas_h);
        glActiveTexture(GL_TEXTURE0);
        glBindTexture(GL_TEXTURE_2D, self.atlas.texture());
        glUniform1i(l.atlas, 0);

        if self.atlas.draw_text_batched(
            fonts,
            weight,
            size_dp,
            self.scale,
            render_scale,
            text,
            x_dp,
            baseline_y_dp,
            letter_spacing_dp,
            color,
            shadow_alpha,
            shadow_offset_y,
            l.offset,
            l.color,
        ) {
            self.bind_quad_vertices();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_mali_470_as_legacy() {
        let p = classify_gpu_profile("OpenGL ES 2.0", "Mali-470 MP", 4096);
        assert_eq!(p.tier, GpuTier::Legacy);
        assert_eq!((p.blur_w, p.blur_h), (128, 64));
        assert!(p.light_blur_only);
        assert_eq!(p.video_sample_interval_ns, 1_200_000_000);
        assert_eq!(p.max_texture_size, 4096);
    }

    #[test]
    fn classifies_older_and_software_gpus_as_legacy() {
        for (ver, ren) in [
            ("OpenGL ES 2.0 build 1.0", "Mali-400 MP"),
            ("OpenGL ES 2.0", "Mali-450 MP"),
            ("OpenGL ES 2.0", "PowerVR SGX 544MP"),
            ("OpenGL ES 3.0", "SwiftShader Device (Subzero)"),
            ("OpenGL ES 2.0", "Unknown Vendor GPU"),
            ("OpenGL ES 3.0", "Vivante GC2000"),
            ("OpenGL ES 2.0", "Adreno (TM) 306"),
        ] {
            let p = classify_gpu_profile(ver, ren, 2048);
            assert_eq!(p.tier, GpuTier::Legacy, "expected Legacy for {ver} / {ren}");
            assert!(p.light_blur_only);
            assert_eq!((p.blur_w, p.blur_h), (128, 64));
        }
    }

    #[test]
    fn classifies_modern_gpus_as_standard() {
        for (ver, ren) in [
            ("OpenGL ES 3.2 v1.r32p1-01eac0.b38a5e0d", "Mali-G52"),
            ("OpenGL ES 3.2 V@0530.0", "Adreno (TM) 610"),
            ("OpenGL ES 3.2 build 1.13@5776728", "PowerVR Rogue GE8300"),
            ("OpenGL ES 3.2 NVIDIA 418.00", "NVIDIA Tegra"),
        ] {
            let p = classify_gpu_profile(ver, ren, 8192);
            assert_eq!(p.tier, GpuTier::Standard, "expected Standard for {ver} / {ren}");
            assert!(!p.light_blur_only);
            assert_eq!((p.blur_w, p.blur_h), (160, 90));
            assert_eq!(p.video_sample_interval_ns, 650_000_000);
        }
    }
}
