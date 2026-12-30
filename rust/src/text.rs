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

pub struct TextAtlas {
    tex: GLuint,
    atlas_w: u32,
    atlas_h: u32,
    cursor_x: u32,
    cursor_y: u32,
    row_h: u32,
    glyphs: HashMap<GlyphKey, GlyphEntry>,
}

impl TextAtlas {
    pub unsafe fn new(atlas_w: u32, atlas_h: u32) -> Self {
        let tex = create_r8_texture(atlas_w, atlas_h);
        Self {
            tex,
            atlas_w,
            atlas_h,
            cursor_x: 1,
            cursor_y: 1,
            row_h: 0,
            glyphs: HashMap::with_capacity(256),
        }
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
            self.tex = create_r8_texture(self.atlas_w, self.atlas_h);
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
            GL_RED,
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
        let font = fonts.get(weight);
        let mut width_px = 0.0f32;
        let count = text.chars().count();
        for (idx, ch) in text.chars().enumerate() {
            width_px += font.metrics(ch, size_px).advance_width;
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
    pub unsafe fn draw_text_run(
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
        loc_rect: GLint,
        loc_uv: GLint,
        loc_color: GLint,
    ) {
        let size_px = size_dp * scale;
        let inv_scale = 1.0 / scale.max(0.01);
        let rs = render_scale.max(0.01);
        let mut pen_offset_px = 0.0f32;
        glUniform4f(loc_color, color[0], color[1], color[2], color[3]);
        for ch in text.chars() {
            let g = self.glyph(fonts, weight, size_px, ch);
            if g.width > 0 && g.height > 0 {
                let gx = x_dp + (pen_offset_px + g.xmin as f32) * inv_scale * rs;
                let gy = baseline_y_dp - (g.ymin as f32 + g.height as f32) * inv_scale * rs;
                let gw = g.width as f32 * inv_scale * rs;
                let gh = g.height as f32 * inv_scale * rs;
                glUniform4f(loc_rect, gx, gy, gw, gh);
                glUniform4f(loc_uv, g.u0, g.v0, g.uw, g.vh);
                glDrawArrays(GL_TRIANGLES, 0, 6);
            }
            pen_offset_px += g.advance + letter_spacing_dp * scale;
        }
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
