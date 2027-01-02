use std::collections::HashMap;
use std::os::raw::c_void;

use fontdue::{Font, FontSettings};
use log::{info, warn};

use crate::gl::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontWeight {
    Medium,
    SemiBold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct GlyphKey {
    weight: FontWeight,
    size_px_10: u32,
    ch: char,
}

#[derive(Clone, Copy, Debug)]
struct GlyphEntry {
    u0: f32,
    v0: f32,
    uw: f32,
    vh: f32,
    width: u32,
    height: u32,
    xmin: i32,
    ymin: i32,
    advance: f32,
}

pub struct FontPack {
    pub medium: Font,
    pub semibold: Font,
}

impl FontPack {
    pub fn from_bytes(medium: &[u8], semibold: &[u8]) -> Result<Self, String> {
        let settings = FontSettings::default();
        Ok(Self {
            medium: Font::from_bytes(medium, settings).map_err(|e| format!("medium font: {e}"))?,
            semibold: Font::from_bytes(semibold, settings).map_err(|e| format!("semibold font: {e}"))?,
        })
    }

    pub fn get(&self, weight: FontWeight) -> &Font {
        match weight {
            FontWeight::Medium => &self.medium,
            FontWeight::SemiBold => &self.semibold,
        }
    }
}

const TEXT_VBO_CAP_FLOATS: usize = 16_384; // 64 KB streaming VBO

pub struct TextAtlas {
    tex: GLuint,
    vbo: GLuint,
    vbo_cap_floats: usize,
    vbo_offset_floats: usize,
    vbo_orphaned: bool,
    verts: Vec<f32>,
    atlas_w: u32,
    atlas_h: u32,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
    glyphs: HashMap<GlyphKey, GlyphEntry>,
}

impl TextAtlas {
    pub unsafe fn new(atlas_w: u32, atlas_h: u32) -> Self {
        let tex = create_alpha_texture(atlas_w, atlas_h);
        let mut vbo = 0;
        glGenBuffers(1, &mut vbo);
        glBindBuffer(GL_ARRAY_BUFFER, vbo);
        glBufferData(
            GL_ARRAY_BUFFER,
            (TEXT_VBO_CAP_FLOATS * std::mem::size_of::<f32>()) as GLsizeiptr,
            std::ptr::null(),
            GL_STREAM_DRAW,
        );
        Self {
            tex,
            vbo,
            vbo_cap_floats: TEXT_VBO_CAP_FLOATS,
            vbo_offset_floats: 0,
            vbo_orphaned: false,
            verts: Vec::with_capacity(128 * 24),
            atlas_w,
            atlas_h,
            cursor_x: 1,
            cursor_y: 1,
            row_h: 0,
            glyphs: HashMap::with_capacity(256),
        }
    }

    pub unsafe fn begin_frame(&mut self) {
        self.vbo_offset_floats = 0;
        self.vbo_orphaned = false;
    }

    pub fn texture(&self) -> GLuint {
        self.tex
    }

    pub unsafe fn clear(&mut self) {
        self.cursor_x = 1;
        self.cursor_y = 1;
        self.row_h = 0;
        self.glyphs.clear();
        if self.tex != 0 {
            glDeleteTextures(1, &self.tex);
            self.tex = create_alpha_texture(self.atlas_w, self.atlas_h);
        }
    }

    unsafe fn glyph(
        &mut self,
        fonts: &FontPack,
        weight: FontWeight,
        size_px: f32,
        ch: char,
    ) -> GlyphEntry {
        let size_px_10 = (size_px * 10.0).round().max(10.0) as u32;
        let key = GlyphKey { weight, size_px_10, ch };
        if let Some(entry) = self.glyphs.get(&key) {
            return *entry;
        }

        let font = fonts.get(weight);
        let (metrics, bitmap) = font.rasterize(ch, size_px_10 as f32 / 10.0);
        let gw = metrics.width as u32;
        let gh = metrics.height as u32;

        if gw == 0 || gh == 0 {
            let entry = GlyphEntry {
                u0: 0.0,
                v0: 0.0,
                uw: 0.0,
                vh: 0.0,
                width: 0,
                height: 0,
                xmin: metrics.xmin,
                ymin: metrics.ymin,
                advance: metrics.advance_width,
            };
            self.glyphs.insert(key, entry);
            return entry;
        }

        // Shelf-pack with 1px gutter so linear filtering never bleeds neighbors.
        if self.cursor_x + gw + 1 >= self.atlas_w {
            self.cursor_x = 1;
            self.cursor_y += self.row_h + 1;
            self.row_h = 0;
        }
        if self.cursor_y + gh + 1 >= self.atlas_h {
            warn!("TextAtlas full ({}x{}), resetting shelf", self.atlas_w, self.atlas_h);
            self.clear();
        }

        let x = self.cursor_x;
        let y = self.cursor_y;
        self.cursor_x += gw + 1;
        if gh > self.row_h {
            self.row_h = gh;
        }

        glBindTexture(GL_TEXTURE_2D, self.tex);
        glPixelStorei(GL_UNPACK_ALIGNMENT, 1);
        glTexSubImage2D(
            GL_TEXTURE_2D,
            0,
            x as GLint,
            y as GLint,
            gw as GLsizei,
            gh as GLsizei,
            GL_ALPHA,
            GL_UNSIGNED_BYTE,
            bitmap.as_ptr() as *const c_void,
        );

        let entry = GlyphEntry {
            u0: x as f32 / self.atlas_w as f32,
            v0: y as f32 / self.atlas_h as f32,
            uw: gw as f32 / self.atlas_w as f32,
            vh: gh as f32 / self.atlas_h as f32,
            width: gw,
            height: gh,
            xmin: metrics.xmin,
            ymin: metrics.ymin,
            advance: metrics.advance_width,
        };
        if self.glyphs.len() == 64 {
            info!("TextAtlas warmed with 64 glyphs");
        }
        self.glyphs.insert(key, entry);
        entry
    }

    pub fn measure_width_dp(
        &self,
        fonts: &FontPack,
        weight: FontWeight,
        size_dp: f32,
        scale: f32,
        text: &str,
        letter_spacing_dp: f32,
    ) -> f32 {
        let size_px = size_dp * scale;
        let size_px_10 = (size_px * 10.0).round().max(10.0) as u32;
        let font = fonts.get(weight);
        let mut width_px = 0.0f32;
        let count = text.chars().count();
        for (idx, ch) in text.chars().enumerate() {
            let key = GlyphKey { weight, size_px_10, ch };
            width_px += if let Some(entry) = self.glyphs.get(&key) {
                entry.advance
            } else {
                font.metrics(ch, size_px).advance_width
            };
            if idx + 1 < count {
                width_px += letter_spacing_dp * scale;
            }
        }
        width_px / scale.max(0.01)
    }

    pub fn ellipsize(
        &self,
        fonts: &FontPack,
        weight: FontWeight,
        size_dp: f32,
        scale: f32,
        text: &str,
        max_width_dp: f32,
    ) -> String {
        if self.measure_width_dp(fonts, weight, size_dp, scale, text, 0.0) <= max_width_dp {
            return text.to_string();
        }
        let ellipsis = "…";
        let ell_w = self.measure_width_dp(fonts, weight, size_dp, scale, ellipsis, 0.0);
        let mut out = String::new();
        for ch in text.chars() {
            out.push(ch);
            let w = self.measure_width_dp(fonts, weight, size_dp, scale, &out, 0.0);
            if w + ell_w > max_width_dp {
                out.pop();
                break;
            }
        }
        out.push_str(ellipsis);
        out
    }

    #[allow(clippy::too_many_arguments)]
    pub fn wrap_lines(
        &self,
        fonts: &FontPack,
        weight: FontWeight,
        size_dp: f32,
        scale: f32,
        text: &str,
        max_width_dp: f32,
        max_lines: usize,
    ) -> Vec<String> {
        if max_lines == 0 || text.trim().is_empty() {
            return Vec::new();
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut lines = Vec::with_capacity(max_lines);
        let mut current = String::new();
        for (idx, word) in words.iter().enumerate() {
            let candidate = if current.is_empty() {
                (*word).to_string()
            } else {
                format!("{current} {word}")
            };
            if self.measure_width_dp(fonts, weight, size_dp, scale, &candidate, 0.0) <= max_width_dp {
                current = candidate;
            } else if lines.len() + 1 == max_lines {
                let mut rest = String::new();
                if !current.is_empty() {
                    rest.push_str(&current);
                    rest.push(' ');
                }
                rest.push_str(&words[idx..].join(" "));
                lines.push(self.ellipsize(fonts, weight, size_dp, scale, &rest, max_width_dp));
                return lines;
            } else {
                if !current.is_empty() {
                    lines.push(current);
                }
                if lines.len() + 1 == max_lines && idx + 1 < words.len() {
                    let rest = words[idx..].join(" ");
                    lines.push(self.ellipsize(fonts, weight, size_dp, scale, &rest, max_width_dp));
                    return lines;
                }
                current = if self.measure_width_dp(fonts, weight, size_dp, scale, word, 0.0) > max_width_dp {
                    if lines.len() + 1 == max_lines {
                        lines.push(self.ellipsize(fonts, weight, size_dp, scale, word, max_width_dp));
                        return lines;
                    }
                    self.ellipsize(fonts, weight, size_dp, scale, word, max_width_dp)
                } else {
                    (*word).to_string()
                };
            }
        }
        if !current.is_empty() {
            lines.push(self.ellipsize(fonts, weight, size_dp, scale, &current, max_width_dp));
        }
        lines
    }

    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_text_batched(
        &mut self,
        fonts: &FontPack,
        weight: FontWeight,
        size_dp: f32,
        scale: f32,
        render_scale: f32,
        text: &str,
        x_dp: f32,
        baseline_y_dp: f32,
        letter_spacing_dp: f32,
        color: [f32; 4],
        shadow_alpha: f32,
        shadow_offset_y: f32,
        loc_offset: GLint,
        loc_color: GLint,
    ) -> bool {
        let size_px = size_dp * scale;
        // Pass 1: ensure every glyph in the run is present in the current atlas before emitting UVs.
        for ch in text.chars() {
            let _ = self.glyph(fonts, weight, size_px, ch);
        }

        // Pass 2: pack all visible glyph quads into a single interleaved vertex buffer.
        let size_px_10 = (size_px * 10.0).round().max(10.0) as u32;
        let inv_scale = 1.0 / scale.max(0.01);
        let rs = render_scale.max(0.01);
        let mut pen_offset_px = 0.0f32;
        self.verts.clear();
        for ch in text.chars() {
            let key = GlyphKey { weight, size_px_10, ch };
            let Some(&g) = self.glyphs.get(&key) else {
                continue;
            };
            if g.width > 0 && g.height > 0 {
                let x0 = x_dp + (pen_offset_px + g.xmin as f32) * inv_scale * rs;
                let y0 = baseline_y_dp - (g.ymin as f32 + g.height as f32) * inv_scale * rs;
                let x1 = x0 + g.width as f32 * inv_scale * rs;
                let y1 = y0 + g.height as f32 * inv_scale * rs;
                let u0 = g.u0;
                let v0 = g.v0;
                let u1 = g.u0 + g.uw;
                let v1 = g.v0 + g.vh;
                self.verts.extend_from_slice(&[
                    x0, y0, u0, v0,
                    x1, y0, u1, v0,
                    x0, y1, u0, v1,
                    x0, y1, u0, v1,
                    x1, y0, u1, v0,
                    x1, y1, u1, v1,
                ]);
            }
            pen_offset_px += g.advance + letter_spacing_dp * scale;
        }

        if self.verts.is_empty() {
            return false;
        }

        let n_floats = self.verts.len();
        let vert_count = (n_floats / 4) as GLsizei;
        glBindBuffer(GL_ARRAY_BUFFER, self.vbo);
        if !self.vbo_orphaned {
            glBufferData(
                GL_ARRAY_BUFFER,
                (self.vbo_cap_floats * std::mem::size_of::<f32>()) as GLsizeiptr,
                std::ptr::null(),
                GL_STREAM_DRAW,
            );
            self.vbo_orphaned = true;
        }
        let first_vert = if self.vbo_offset_floats + n_floats <= self.vbo_cap_floats {
            glBufferSubData(
                GL_ARRAY_BUFFER,
                (self.vbo_offset_floats * std::mem::size_of::<f32>()) as GLintptr,
                (n_floats * std::mem::size_of::<f32>()) as GLsizeiptr,
                self.verts.as_ptr() as *const c_void,
            );
            let start = (self.vbo_offset_floats / 4) as GLint;
            self.vbo_offset_floats += n_floats;
            start
        } else {
            self.vbo_cap_floats = self.vbo_cap_floats.max(n_floats);
            glBufferData(
                GL_ARRAY_BUFFER,
                (self.vbo_cap_floats * std::mem::size_of::<f32>()) as GLsizeiptr,
                std::ptr::null(),
                GL_STREAM_DRAW,
            );
            glBufferSubData(
                GL_ARRAY_BUFFER,
                0,
                (n_floats * std::mem::size_of::<f32>()) as GLsizeiptr,
                self.verts.as_ptr() as *const c_void,
            );
            self.vbo_offset_floats = n_floats;
            0
        };
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 2, GL_FLOAT, GL_FALSE, 16, std::ptr::null());
        glEnableVertexAttribArray(1);
        glVertexAttribPointer(1, 2, GL_FLOAT, GL_FALSE, 16, 8 as *const c_void);

        if shadow_alpha > 0.005 {
            glUniform2f(loc_offset, 0.0, shadow_offset_y);
            glUniform4f(loc_color, 0.0, 0.0, 0.0, shadow_alpha * color[3]);
            glDrawArrays(GL_TRIANGLES, first_vert, vert_count);
        }

        glUniform2f(loc_offset, 0.0, 0.0);
        glUniform4f(loc_color, color[0], color[1], color[2], color[3]);
        glDrawArrays(GL_TRIANGLES, first_vert, vert_count);
        true
    }

    pub unsafe fn prewarm(
        &mut self,
        fonts: &FontPack,
        weight: FontWeight,
        size_dp: f32,
        scale: f32,
        chars: &str,
    ) {
        let size_px = size_dp * scale;
        for ch in chars.chars() {
            let _ = self.glyph(fonts, weight, size_px, ch);
        }
    }

    pub fn ascent_dp(fonts: &FontPack, weight: FontWeight, size_dp: f32) -> f32 {
        let font = fonts.get(weight);
        if let Some(lm) = font.horizontal_line_metrics(size_dp) {
            lm.ascent
        } else {
            size_dp * 0.78
        }
    }
}
