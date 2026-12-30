/// Damped harmonic spring for smooth Apple TV-style motion.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
    pub stiffness: f32,
    pub damping: f32,
}

impl Spring {
    pub const fn new(value: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value,
            velocity: 0.0,
            target: value,
            stiffness,
            damping,
        }
    }

    pub fn snap(&mut self, v: f32) {
        self.value = v;
        self.target = v;
        self.velocity = 0.0;
    }

    pub fn impulse(&mut self, v: f32) {
        self.velocity += v;
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let clamped_dt = dt.clamp(0.0, 0.05);
        if clamped_dt <= 0.0 {
            return false;
        }
        // Semi-implicit Euler in small substeps keeps high-stiffness springs rock solid.
        let steps = if clamped_dt > 0.02 { 2 } else { 1 };
        let h = clamped_dt / steps as f32;
        for _ in 0..steps {
            let accel = -self.stiffness * (self.value - self.target) - self.damping * self.velocity;
            self.velocity += accel * h;
            self.value += self.velocity * h;
        }
        let dist = (self.value - self.target).abs();
        let speed = self.velocity.abs();
        if dist < 0.0005 && speed < 0.0005 {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

pub fn argb_to_rgb(argb: i32) -> [f32; 3] {
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    [r, g, b]
}

fn ramp(value: f32, from: f32, to: f32) -> f32 {
    ((value - from) / (to - from)).clamp(0.0, 1.0)
}

/// Computes MonLauncher-inspired adaptive dock glass darkness (`0.18..0.58`)
/// and clock corner scrim intensity (`0.0..1.0`) from an RGBA top-down frame.
pub fn compute_dock_tint_and_clock_shade(rgba: &[u8], width: u32, height: u32) -> (f32, f32) {
    let w = width as usize;
    let h = height as usize;
    if w < 10 || h < 10 || rgba.len() < w * h * 4 {
        return (0.20, 0.25);
    }

    // Bottom 28% band for the dock (measured in 10 horizontal segments like DockTint.kt).
    let y0 = h * 72 / 100;
    let seg_w = (w / 10).max(1);
    let mut sum_mean = 0.0f32;
    let mut sum_detail = 0.0f32;
    let mut seg_count = 0.0f32;
    for s in 0..10 {
        let x0 = s * seg_w;
        let x1 = if s == 9 { w } else { (x0 + seg_w).min(w) };
        let mut lsum = 0.0f32;
        let mut lsq = 0.0f32;
        let mut n = 0.0f32;
        for y in y0..h {
            let row = y * w * 4;
            for x in x0..x1 {
                let i = row + x * 4;
                let l = (0.299 * rgba[i] as f32
                    + 0.587 * rgba[i + 1] as f32
                    + 0.114 * rgba[i + 2] as f32)
                    / 255.0;
                lsum += l;
                lsq += l * l;
                n += 1.0;
            }
        }
        if n > 0.0 {
            let mean = lsum / n;
            let var = (lsq / n - mean * mean).max(0.0);
            sum_mean += mean;
            sum_detail += var.sqrt();
            seg_count += 1.0;
        }
    }
    let avg_bright = if seg_count > 0.0 { sum_mean / seg_count } else { 0.3 };
    let avg_detail = if seg_count > 0.0 { sum_detail / seg_count } else { 0.02 };
    let dock_tint = (0.10 + 0.12 * ramp(avg_bright, 0.30, 0.78) + 0.08 * ramp(avg_detail, 0.025, 0.09))
        .clamp(0.10, 0.28);

    // Top-right quadrant for clock legibility shade.
    let cx0 = w * 65 / 100;
    let cy1 = h * 30 / 100;
    let mut bright_sum = 0.0f32;
    let mut bright_n = 0.0f32;
    for y in 0..cy1 {
        let row = y * w * 4;
        for x in cx0..w {
            let i = row + x * 4;
            let l = (0.299 * rgba[i] as f32
                + 0.587 * rgba[i + 1] as f32
                + 0.114 * rgba[i + 2] as f32)
                / 255.0;
            bright_sum += l;
            bright_n += 1.0;
        }
    }
    let corner_l = if bright_n > 0.0 { bright_sum / bright_n } else { 0.2 };
    let clock_shade = ramp(corner_l, 0.28, 0.72);

    (dock_tint, clock_shade)
}

/// Computes cover-crop UV rect `(u0, v0, u_scale, v_scale)` to fill `dst_w x dst_h`
/// without stretching a `src_w x src_h` top-down image.
pub fn cover_uv_rect(src_w: f32, src_h: f32, dst_w: f32, dst_h: f32) -> [f32; 4] {
    if src_w <= 0.0 || src_h <= 0.0 || dst_w <= 0.0 || dst_h <= 0.0 {
        return [0.0, 0.0, 1.0, 1.0];
    }
    let src_aspect = src_w / src_h;
    let dst_aspect = dst_w / dst_h;
    if src_aspect > dst_aspect {
        let scale_u = dst_aspect / src_aspect;
        [(1.0 - scale_u) * 0.5, 0.0, scale_u, 1.0]
    } else {
        let scale_v = src_aspect / dst_aspect;
        [0.0, (1.0 - scale_v) * 0.5, 1.0, scale_v]
    }
}
