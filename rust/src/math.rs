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
        let mag = self.target.abs();
        let (dist_tol, vel_tol) = if mag > 2.0 {
            let ulp = (mag * f32::EPSILON).max(1e-6);
            let dtol = (mag * 5e-5).clamp(0.005, 0.02).max(ulp * 4.0);
            let vtol = (dtol * 4.0).max(ulp * 120.0);
            (dtol, vtol)
        } else {
            (0.0005, 0.0005)
        };
        if dist < dist_tol && speed < vel_tol {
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

/// Computes `(full_mean_luma, dock_mean_luma)` in `0.0..=1.0` from an RGBA top-down frame,
/// subsampled every 2nd pixel in X and Y. The dock band covers the bottom 28% (`y >= 0.72 * h`).
pub fn compute_frame_luma_summary(rgba: &[u8], width: u32, height: u32) -> (f32, f32) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return (0.0, 0.0);
    }

    let dock_y0 = h * 72 / 100;
    let mut full_sum = 0.0f32;
    let mut full_n = 0u32;
    let mut dock_sum = 0.0f32;
    let mut dock_n = 0u32;

    let mut y = 0usize;
    while y < h {
        let row = y * w * 4;
        let in_dock = y >= dock_y0;
        let mut x = 0usize;
        while x < w {
            let i = row + x * 4;
            let l = (0.299 * rgba[i] as f32
                + 0.587 * rgba[i + 1] as f32
                + 0.114 * rgba[i + 2] as f32)
                / 255.0;
            full_sum += l;
            full_n += 1;
            if in_dock {
                dock_sum += l;
                dock_n += 1;
            }
            x += 2;
        }
        y += 2;
    }

    let full_mean = if full_n > 0 { full_sum / full_n as f32 } else { 0.0 };
    let dock_mean = if dock_n > 0 { dock_sum / dock_n as f32 } else { full_mean };
    (full_mean, dock_mean)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackdropFilterDecision {
    Accept,
    HoldCandidate,
    AcceptAfterRejectedGlitch,
}

/// Rejects isolated single-sample luminance spikes (e.g. MediaTek `PixelCopy` `BT.709 -> sRGB`
/// glitches) while accepting smooth drift immediately and genuine scene cuts on confirmation.
#[derive(Clone, Copy, Debug)]
pub struct BackdropStabilityFilter {
    accepted: Option<(f32, f32)>,
    pending: Option<(f32, f32)>,
}

impl BackdropStabilityFilter {
    pub const FULL_JUMP_THRESHOLD: f32 = 0.010;
    pub const DOCK_JUMP_THRESHOLD: f32 = 0.015;

    pub const fn new() -> Self {
        Self {
            accepted: None,
            pending: None,
        }
    }

    pub fn reset(&mut self) {
        self.accepted = None;
        self.pending = None;
    }

    pub fn evaluate(&mut self, full_luma: f32, dock_luma: f32) -> BackdropFilterDecision {
        let Some((af, ad)) = self.accepted else {
            self.accepted = Some((full_luma, dock_luma));
            self.pending = None;
            return BackdropFilterDecision::Accept;
        };

        let df = full_luma - af;
        let dd = dock_luma - ad;
        let full_jump = df.abs() > Self::FULL_JUMP_THRESHOLD;
        let dock_jump = dd.abs() > Self::DOCK_JUMP_THRESHOLD;

        if !full_jump && !dock_jump {
            let dropped = self.pending.take().is_some();
            self.accepted = Some((full_luma, dock_luma));
            return if dropped {
                BackdropFilterDecision::AcceptAfterRejectedGlitch
            } else {
                BackdropFilterDecision::Accept
            };
        }

        let confirmed = match self.pending {
            Some((pf, pd)) => {
                let p_df = pf - af;
                let p_dd = pd - ad;
                let confirm_full =
                    full_jump && p_df.abs() > Self::FULL_JUMP_THRESHOLD && df.signum() == p_df.signum();
                let confirm_dock =
                    dock_jump && p_dd.abs() > Self::DOCK_JUMP_THRESHOLD && dd.signum() == p_dd.signum();
                confirm_full || confirm_dock
            }
            None => false,
        };

        if confirmed {
            self.accepted = Some((full_luma, dock_luma));
            self.pending = None;
            BackdropFilterDecision::Accept
        } else {
            self.pending = Some((full_luma, dock_luma));
            BackdropFilterDecision::HoldCandidate
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_frame_always_accepted() {
        let mut f = BackdropStabilityFilter::new();
        assert_eq!(f.evaluate(0.42, 0.31), BackdropFilterDecision::Accept);
    }

    #[test]
    fn smooth_drift_accepted_immediately() {
        let mut f = BackdropStabilityFilter::new();
        assert_eq!(f.evaluate(0.20, 0.20), BackdropFilterDecision::Accept);
        assert_eq!(f.evaluate(0.204, 0.204), BackdropFilterDecision::Accept);
        assert_eq!(f.evaluate(0.208, 0.208), BackdropFilterDecision::Accept);
        assert_eq!(f.evaluate(0.212, 0.212), BackdropFilterDecision::Accept);
    }

    #[test]
    fn isolated_single_sample_spikes_rejected() {
        let mut f = BackdropStabilityFilter::new();
        // Dark scene spike
        assert_eq!(f.evaluate(0.25, 0.25), BackdropFilterDecision::Accept);
        assert_eq!(f.evaluate(0.30, 0.30), BackdropFilterDecision::HoldCandidate);
        assert_eq!(
            f.evaluate(0.25, 0.25),
            BackdropFilterDecision::AcceptAfterRejectedGlitch
        );

        // Bright scene spike
        assert_eq!(f.evaluate(0.72, 0.72), BackdropFilterDecision::HoldCandidate);
        assert_eq!(f.evaluate(0.72, 0.72), BackdropFilterDecision::Accept);
        assert_eq!(f.evaluate(0.75, 0.75), BackdropFilterDecision::HoldCandidate);
        assert_eq!(
            f.evaluate(0.72, 0.72),
            BackdropFilterDecision::AcceptAfterRejectedGlitch
        );

        // Dock-only spike
        assert_eq!(f.evaluate(0.72, 0.76), BackdropFilterDecision::HoldCandidate);
        assert_eq!(
            f.evaluate(0.72, 0.72),
            BackdropFilterDecision::AcceptAfterRejectedGlitch
        );
    }

    #[test]
    fn genuine_scene_cut_confirms_on_second_sample() {
        let mut f = BackdropStabilityFilter::new();
        assert_eq!(f.evaluate(0.25, 0.25), BackdropFilterDecision::Accept);
        assert_eq!(f.evaluate(0.65, 0.65), BackdropFilterDecision::HoldCandidate);
        assert_eq!(f.evaluate(0.65, 0.65), BackdropFilterDecision::Accept);
    }

    #[test]
    fn fast_continuous_ramp_confirms_on_second_sample() {
        let mut f = BackdropStabilityFilter::new();
        assert_eq!(f.evaluate(0.30, 0.30), BackdropFilterDecision::Accept);
        assert_eq!(f.evaluate(0.32, 0.32), BackdropFilterDecision::HoldCandidate);
        assert_eq!(f.evaluate(0.34, 0.34), BackdropFilterDecision::Accept);
    }

    #[test]
    fn opposing_glitches_are_never_accepted() {
        let mut f = BackdropStabilityFilter::new();
        assert_eq!(f.evaluate(0.50, 0.50), BackdropFilterDecision::Accept);
        assert_eq!(f.evaluate(0.54, 0.54), BackdropFilterDecision::HoldCandidate);
        assert_eq!(f.evaluate(0.46, 0.46), BackdropFilterDecision::HoldCandidate);
        assert_eq!(
            f.evaluate(0.50, 0.50),
            BackdropFilterDecision::AcceptAfterRejectedGlitch
        );
    }

    #[test]
    fn reset_accepts_next_frame_immediately() {
        let mut f = BackdropStabilityFilter::new();
        assert_eq!(f.evaluate(0.20, 0.20), BackdropFilterDecision::Accept);
        assert_eq!(f.evaluate(0.80, 0.80), BackdropFilterDecision::HoldCandidate);
        f.reset();
        assert_eq!(f.evaluate(0.85, 0.85), BackdropFilterDecision::Accept);
    }

    #[test]
    fn luma_summary_computes_full_and_dock_bands() {
        // 4x10 image: top 7 rows = 0, bottom 3 rows (y=7,8,9, dock_y0=7) = 255
        let w = 4u32;
        let h = 10u32;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        for y in 7..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                rgba[i] = 255;
                rgba[i + 1] = 255;
                rgba[i + 2] = 255;
                rgba[i + 3] = 255;
            }
        }
        let (full, dock) = compute_frame_luma_summary(&rgba, w, h);
        // Sampled y rows: 0, 2, 4, 6 (dark) and 8 (bright) -> full = 1/5 = 0.2, dock = 1.0
        assert!((full - 0.2).abs() < 1e-4, "full={full}");
        assert!((dock - 1.0).abs() < 1e-4, "dock={dock}");
    }

    #[test]
    fn large_target_scroll_spring_settles_in_f32() {
        let mut scroll = Spring::new(0.0, 190.0, 27.0);
        scroll.target = 362.0;
        let mut settled = false;
        for _ in 0..120 {
            if !scroll.step(1.0 / 60.0) {
                settled = true;
                break;
            }
        }
        assert!(settled, "362.0 did not settle: val={} vel={}", scroll.value, scroll.velocity);
        assert_eq!(scroll.value, 362.0);
        assert_eq!(scroll.velocity, 0.0);

        scroll.target = 0.0;
        settled = false;
        for _ in 0..120 {
            if !scroll.step(1.0 / 60.0) {
                settled = true;
                break;
            }
        }
        assert!(settled, "return to 0.0 did not settle: val={} vel={}", scroll.value, scroll.velocity);
        assert_eq!(scroll.value, 0.0);
        assert_eq!(scroll.velocity, 0.0);

        let mut big = Spring::new(0.0, 190.0, 27.0);
        big.target = 2500.0;
        settled = false;
        for _ in 0..150 {
            if !big.step(1.0 / 60.0) {
                settled = true;
                break;
            }
        }
        assert!(settled, "2500.0 did not settle: val={} vel={}", big.value, big.velocity);
        assert_eq!(big.value, 2500.0);
        assert_eq!(big.velocity, 0.0);
    }
}
