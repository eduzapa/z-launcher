use crate::engine::{
    CANVAS_H, CANVAS_W, DEFAULT_LAUNCHER_ACCESSIBILITY, DEFAULT_LAUNCHER_NONE,
    DEFAULT_LAUNCHER_SYSTEM, KEYCODE_BACK, KEYCODE_DPAD_DOWN, KEYCODE_DPAD_LEFT,
    KEYCODE_DPAD_RIGHT, KEYCODE_DPAD_UP, KEY_BACK, KEY_BUMP, KEY_CLICK, KEY_DEFAULT_LAUNCHER,
    KEY_HANDLED, KEY_INSTALL_AERIAL_VIEWS, KEY_PUSH, KEY_SELECT_WALLPAPER_AERIAL,
    KEY_SELECT_WALLPAPER_STATIC, KEY_TICK_SMALL, WALLPAPER_AERIAL, WALLPAPER_STATIC,
};
use crate::math::Spring;
use crate::renderer::{GlassParams, Renderer, SdfCardParams};
use crate::text::{FontPack, FontWeight, TextAtlas};

pub(crate) const ONB_W: f32 = 592.0;
pub(crate) const ONB_H: f32 = 408.0;
const ONB_RADIUS: f32 = 30.0;
const ONB_PAD_X: f32 = 28.0;
const ONB_INNER_W: f32 = ONB_W - ONB_PAD_X * 2.0; // 536.0 dp

const CARD_GAP: f32 = 16.0;
const SOURCE_CARD_W: f32 = (ONB_INNER_W - CARD_GAP) * 0.5; // 260.0 dp
const SOURCE_CARD_H: f32 = 172.0;
const SOURCE_CARD_Y: f32 = 140.0;

const ACTION_Y: f32 = 334.0;
const ACTION_H: f32 = 46.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OnboardingStep {
    DefaultLauncher,
    Wallpapers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OnboardingFocus {
    ConfigureDefault,
    SkipDefault,
    ContinueFromDefault,
    SourceAerial,
    SourceStatic,
    StepBack,
    InstallAerial,
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OnboardingSelectResult {
    Action(i32),
    Complete,
}

pub(crate) struct OnboardingState {
    pub step: OnboardingStep,
    pub focus: OnboardingFocus,
    pub open: Spring,
    pub step_anim: Spring,
    pub s1_lit: [Spring; 2],
    pub s1_dip: [Spring; 2],
    pub s2_lit: [Spring; 5],
    pub s2_dip: [Spring; 5],
}

pub(crate) struct OnboardingDrawData {
    pub open_raw: f32,
    pub step_t: f32,
    pub s1_lits: [f32; 2],
    pub s1_dips: [f32; 2],
    pub s2_lits: [f32; 5],
    pub s2_dips: [f32; 5],
    pub default_launcher_mode: i32,
    pub uses_accessibility_fallback: bool,
    pub wallpaper_source: i32,
    pub aerial_installed: bool,
    pub static_pack_count: i32,
    pub wallpaper_status: String,
}

#[derive(Clone, Copy)]
enum BadgeTone {
    Green,
    Amber,
    Blue,
}

impl OnboardingState {
    pub fn new() -> Self {
        Self {
            step: OnboardingStep::DefaultLauncher,
            focus: OnboardingFocus::ConfigureDefault,
            open: Spring::new(0.0, 280.0, 26.5),
            step_anim: Spring::new(0.0, 340.0, 32.0),
            s1_lit: std::array::from_fn(|i| Spring::new(if i == 0 { 1.0 } else { 0.0 }, 360.0, 30.0)),
            s1_dip: std::array::from_fn(|_| Spring::new(1.0, 420.0, 30.0)),
            s2_lit: std::array::from_fn(|i| Spring::new(if i == 0 { 1.0 } else { 0.0 }, 360.0, 30.0)),
            s2_dip: std::array::from_fn(|_| Spring::new(1.0, 420.0, 30.0)),
        }
    }

    pub fn activate(&mut self, is_default_launcher: bool) {
        self.step = OnboardingStep::DefaultLauncher;
        self.focus = if is_default_launcher {
            OnboardingFocus::ContinueFromDefault
        } else {
            OnboardingFocus::ConfigureDefault
        };
        self.open.snap(1.0);
        self.step_anim.snap(0.0);
        for i in 0..2 {
            self.s1_lit[i].snap(if i == 0 { 1.0 } else { 0.0 });
            self.s1_dip[i].snap(1.0);
        }
        for i in 0..5 {
            self.s2_lit[i].snap(0.0);
            self.s2_dip[i].snap(1.0);
        }
    }

    pub fn update_targets(&mut self, active: bool) {
        if active {
            self.open.stiffness = 280.0;
            self.open.damping = 26.5;
            self.open.target = 1.0;
        } else {
            self.open.stiffness = 380.0;
            self.open.damping = 38.0;
            self.open.target = 0.0;
        }

        self.step_anim.target = if self.step == OnboardingStep::Wallpapers {
            1.0
        } else {
            0.0
        };

        let on_s1 = active && self.step == OnboardingStep::DefaultLauncher;
        self.s1_lit[0].target = if on_s1
            && matches!(
                self.focus,
                OnboardingFocus::ConfigureDefault | OnboardingFocus::ContinueFromDefault
            ) {
            1.0
        } else {
            0.0
        };
        self.s1_lit[1].target = if on_s1 && self.focus == OnboardingFocus::SkipDefault {
            1.0
        } else {
            0.0
        };

        let on_s2 = active && self.step == OnboardingStep::Wallpapers;
        let s2_slot = match self.focus {
            OnboardingFocus::SourceAerial => Some(0),
            OnboardingFocus::SourceStatic => Some(1),
            OnboardingFocus::StepBack => Some(2),
            OnboardingFocus::InstallAerial => Some(3),
            OnboardingFocus::Finish => Some(4),
            _ => None,
        };
        for i in 0..5 {
            self.s2_lit[i].target = if on_s2 && s2_slot == Some(i) { 1.0 } else { 0.0 };
        }
    }

    pub fn step_springs(&mut self, dt: f32) {
        self.open.step(dt);
        self.step_anim.step(dt);
        for i in 0..2 {
            self.s1_lit[i].step(dt);
            self.s1_dip[i].step(dt);
        }
        for i in 0..5 {
            self.s2_lit[i].step(dt);
            self.s2_dip[i].step(dt);
        }
    }

    pub fn on_press_down(&mut self) {
        match self.focus {
            OnboardingFocus::ConfigureDefault | OnboardingFocus::ContinueFromDefault => {
                self.s1_dip[0].target = 0.95;
            }
            OnboardingFocus::SkipDefault => self.s1_dip[1].target = 0.95,
            OnboardingFocus::SourceAerial => self.s2_dip[0].target = 0.95,
            OnboardingFocus::SourceStatic => self.s2_dip[1].target = 0.95,
            OnboardingFocus::StepBack => self.s2_dip[2].target = 0.95,
            OnboardingFocus::InstallAerial => self.s2_dip[3].target = 0.95,
            OnboardingFocus::Finish => self.s2_dip[4].target = 0.95,
        }
    }

    pub fn release_dips(&mut self) {
        for i in 0..2 {
            self.s1_dip[i].target = 1.0;
        }
        for i in 0..5 {
            self.s2_dip[i].target = 1.0;
        }
    }

    pub fn sync_device_status(&mut self, active: bool, is_default_launcher: bool) {
        if !active || self.step != OnboardingStep::DefaultLauncher {
            return;
        }
        if is_default_launcher
            && matches!(
                self.focus,
                OnboardingFocus::ConfigureDefault | OnboardingFocus::SkipDefault
            )
        {
            self.focus = OnboardingFocus::ContinueFromDefault;
            self.s1_lit[0].snap(1.0);
            self.s1_lit[1].snap(0.0);
        } else if !is_default_launcher && self.focus == OnboardingFocus::ContinueFromDefault {
            self.focus = OnboardingFocus::ConfigureDefault;
            self.s1_lit[0].snap(1.0);
            self.s1_lit[1].snap(0.0);
        }
    }

    pub fn sync_wallpaper_flags(&mut self, active: bool, wallpaper_source: i32, aerial_installed: bool) {
        if !active || self.step != OnboardingStep::Wallpapers {
            return;
        }
        let show_install = wallpaper_source == WALLPAPER_AERIAL && !aerial_installed;
        if !show_install && self.focus == OnboardingFocus::InstallAerial {
            self.focus = OnboardingFocus::Finish;
        }
    }

    pub fn focus_pan(&self) -> f32 {
        match self.focus {
            OnboardingFocus::ConfigureDefault => -0.22,
            OnboardingFocus::SkipDefault => 0.22,
            OnboardingFocus::ContinueFromDefault => 0.0,
            OnboardingFocus::SourceAerial => -0.28,
            OnboardingFocus::SourceStatic => 0.28,
            OnboardingFocus::StepBack => -0.38,
            OnboardingFocus::InstallAerial => 0.0,
            OnboardingFocus::Finish => 0.34,
        }
    }

    pub fn enter_wallpapers_step(&mut self, wallpaper_source: i32) {
        self.step = OnboardingStep::Wallpapers;
        let initial_slot = if wallpaper_source == WALLPAPER_STATIC {
            self.focus = OnboardingFocus::SourceStatic;
            1
        } else {
            self.focus = OnboardingFocus::SourceAerial;
            0
        };
        for i in 0..5 {
            self.s2_lit[i].snap(if i == initial_slot { 1.0 } else { 0.0 });
            self.s2_dip[i].snap(1.0);
        }
    }

    pub fn enter_default_step(&mut self, is_default_launcher: bool) {
        self.step = OnboardingStep::DefaultLauncher;
        self.focus = if is_default_launcher {
            OnboardingFocus::ContinueFromDefault
        } else {
            OnboardingFocus::ConfigureDefault
        };
        for i in 0..2 {
            self.s1_lit[i].snap(if i == 0 { 1.0 } else { 0.0 });
            self.s1_dip[i].snap(1.0);
        }
    }

    pub fn handle_dpad(
        &mut self,
        key_code: i32,
        repeat_count: i32,
        is_default_launcher: bool,
        wallpaper_source: i32,
        aerial_installed: bool,
    ) -> i32 {
        let edge_code = if repeat_count == 0 { KEY_BUMP } else { KEY_HANDLED };

        match self.step {
            OnboardingStep::DefaultLauncher => match key_code {
                KEYCODE_DPAD_LEFT => {
                    if !is_default_launcher && self.focus == OnboardingFocus::SkipDefault {
                        self.focus = OnboardingFocus::ConfigureDefault;
                        KEY_TICK_SMALL
                    } else {
                        edge_code
                    }
                }
                KEYCODE_DPAD_RIGHT => {
                    if !is_default_launcher && self.focus == OnboardingFocus::ConfigureDefault {
                        self.focus = OnboardingFocus::SkipDefault;
                        KEY_TICK_SMALL
                    } else {
                        edge_code
                    }
                }
                KEYCODE_DPAD_UP | KEYCODE_DPAD_DOWN | KEYCODE_BACK => edge_code,
                _ => KEY_HANDLED,
            },
            OnboardingStep::Wallpapers => {
                let show_install = wallpaper_source == WALLPAPER_AERIAL && !aerial_installed;
                match key_code {
                    KEYCODE_BACK => {
                        self.enter_default_step(is_default_launcher);
                        KEY_BACK
                    }
                    KEYCODE_DPAD_LEFT => match self.focus {
                        OnboardingFocus::SourceStatic => {
                            self.focus = OnboardingFocus::SourceAerial;
                            KEY_TICK_SMALL
                        }
                        OnboardingFocus::Finish => {
                            self.focus = if show_install {
                                OnboardingFocus::InstallAerial
                            } else {
                                OnboardingFocus::StepBack
                            };
                            KEY_TICK_SMALL
                        }
                        OnboardingFocus::InstallAerial => {
                            self.focus = OnboardingFocus::StepBack;
                            KEY_TICK_SMALL
                        }
                        _ => edge_code,
                    },
                    KEYCODE_DPAD_RIGHT => match self.focus {
                        OnboardingFocus::SourceAerial => {
                            self.focus = OnboardingFocus::SourceStatic;
                            KEY_TICK_SMALL
                        }
                        OnboardingFocus::StepBack => {
                            self.focus = if show_install {
                                OnboardingFocus::InstallAerial
                            } else {
                                OnboardingFocus::Finish
                            };
                            KEY_TICK_SMALL
                        }
                        OnboardingFocus::InstallAerial => {
                            self.focus = OnboardingFocus::Finish;
                            KEY_TICK_SMALL
                        }
                        _ => edge_code,
                    },
                    KEYCODE_DPAD_DOWN => match self.focus {
                        OnboardingFocus::SourceAerial => {
                            self.focus = if show_install {
                                OnboardingFocus::InstallAerial
                            } else {
                                OnboardingFocus::Finish
                            };
                            KEY_TICK_SMALL
                        }
                        OnboardingFocus::SourceStatic => {
                            self.focus = OnboardingFocus::Finish;
                            KEY_TICK_SMALL
                        }
                        _ => edge_code,
                    },
                    KEYCODE_DPAD_UP => match self.focus {
                        OnboardingFocus::StepBack | OnboardingFocus::InstallAerial => {
                            self.focus = OnboardingFocus::SourceAerial;
                            KEY_TICK_SMALL
                        }
                        OnboardingFocus::Finish => {
                            self.focus = OnboardingFocus::SourceStatic;
                            KEY_TICK_SMALL
                        }
                        _ => edge_code,
                    },
                    _ => KEY_HANDLED,
                }
            }
        }
    }

    pub fn handle_select(
        &mut self,
        is_default_launcher: bool,
        wallpaper_source: i32,
    ) -> OnboardingSelectResult {
        match self.focus {
            OnboardingFocus::ConfigureDefault => OnboardingSelectResult::Action(KEY_DEFAULT_LAUNCHER),
            OnboardingFocus::SkipDefault | OnboardingFocus::ContinueFromDefault => {
                self.enter_wallpapers_step(wallpaper_source);
                OnboardingSelectResult::Action(KEY_PUSH)
            }
            OnboardingFocus::SourceAerial => OnboardingSelectResult::Action(
                if wallpaper_source == WALLPAPER_AERIAL {
                    KEY_CLICK
                } else {
                    KEY_SELECT_WALLPAPER_AERIAL
                },
            ),
            OnboardingFocus::SourceStatic => OnboardingSelectResult::Action(
                if wallpaper_source == WALLPAPER_STATIC {
                    KEY_CLICK
                } else {
                    KEY_SELECT_WALLPAPER_STATIC
                },
            ),
            OnboardingFocus::StepBack => {
                self.enter_default_step(is_default_launcher);
                OnboardingSelectResult::Action(KEY_BACK)
            }
            OnboardingFocus::InstallAerial => {
                OnboardingSelectResult::Action(KEY_INSTALL_AERIAL_VIEWS)
            }
            OnboardingFocus::Finish => OnboardingSelectResult::Complete,
        }
    }

    pub fn draw_data(
        &self,
        default_launcher_mode: i32,
        uses_accessibility_fallback: bool,
        wallpaper_source: i32,
        aerial_installed: bool,
        static_pack_count: i32,
        wallpaper_status: String,
    ) -> OnboardingDrawData {
        OnboardingDrawData {
            open_raw: self.open.value,
            step_t: self.step_anim.value.clamp(0.0, 1.0),
            s1_lits: std::array::from_fn(|i| self.s1_lit[i].value),
            s1_dips: std::array::from_fn(|i| self.s1_dip[i].value),
            s2_lits: std::array::from_fn(|i| self.s2_lit[i].value),
            s2_dips: std::array::from_fn(|i| self.s2_dip[i].value),
            default_launcher_mode,
            uses_accessibility_fallback,
            wallpaper_source,
            aerial_installed,
            static_pack_count,
            wallpaper_status,
        }
    }
}

pub(crate) unsafe fn draw_onboarding(
    r: &mut Renderer,
    fonts: Option<&FontPack>,
    d: &OnboardingDrawData,
) {
    let alpha = d.open_raw.clamp(0.0, 1.0);
    if alpha <= 0.005 {
        return;
    }
    let scale = (0.90 + 0.10 * d.open_raw).max(0.5);
    let mw = ONB_W * scale;
    let mh = ONB_H * scale;
    let mx = (CANVAS_W - mw) * 0.5;
    let my = (CANVAS_H - mh) * 0.5 + (1.0 - d.open_raw) * 14.0;

    r.draw_solid_rect(
        [0.0, 0.0, CANVAS_W, CANVAS_H],
        [0.0, 0.0, 0.0, 0.42 * alpha],
    );

    r.draw_glass(&GlassParams {
        rect: [mx, my, mw, mh],
        radius: ONB_RADIUS * scale,
        margin: 28.0 * scale,
        tint: 0.46,
        alpha,
        rim_strength: 1.0,
        shadow_alpha: 0.42,
        shadow_blur: 24.0 * scale,
        shadow_drop_y: 8.0 * scale,
        sheen_alpha: 0.09,
        heavy: false,
    });

    // Animated 2-pill step indicator (top right).
    let w0 = 20.0 - 13.0 * d.step_t;
    let w1 = 7.0 + 13.0 * d.step_t;
    let pill_gap = 5.0;
    let pills_total = w0 + pill_gap + w1;
    let pill_x0 = mx + (ONB_W - ONB_PAD_X - pills_total) * scale;
    let pill_x1 = pill_x0 + (w0 + pill_gap) * scale;
    let pill_y = my + 24.5 * scale;
    let pill_h = 5.0 * scale;
    let a0 = (0.30 + 0.65 * (1.0 - d.step_t)) * alpha;
    let a1 = (0.30 + 0.65 * d.step_t) * alpha;
    r.draw_sdf_card(&SdfCardParams {
        rect: [pill_x0, pill_y, w0 * scale, pill_h],
        radius: 2.5 * scale,
        margin: 1.0,
        tilt: [0.0, 0.0],
        top_color: [1.0, 1.0, 1.0, a0],
        bot_color: [1.0, 1.0, 1.0, a0],
        fill_alpha: 1.0,
        sheen_alpha: 0.0,
        rim_bright: 0.0,
        rim_dim: 0.0,
        rim_width: 0.0,
        rim_alpha: 0.0,
        shadow_alpha: 0.0,
        shadow_blur: 0.0,
        shadow_drop_y: 0.0,
        glow_color: [1.0, 1.0, 1.0],
        glow_alpha: 0.0,
    });
    r.draw_sdf_card(&SdfCardParams {
        rect: [pill_x1, pill_y, w1 * scale, pill_h],
        radius: 2.5 * scale,
        margin: 1.0,
        tilt: [0.0, 0.0],
        top_color: [1.0, 1.0, 1.0, a1],
        bot_color: [1.0, 1.0, 1.0, a1],
        fill_alpha: 1.0,
        sheen_alpha: 0.0,
        rim_bright: 0.0,
        rim_dim: 0.0,
        rim_width: 0.0,
        rim_alpha: 0.0,
        shadow_alpha: 0.0,
        shadow_blur: 0.0,
        shadow_drop_y: 0.0,
        glow_color: [1.0, 1.0, 1.0],
        glow_alpha: 0.0,
    });

    let Some(fonts) = fonts else {
        return;
    };

    // Step 1 layer: Launcher por defecto.
    let s1_fade = ((0.46 - d.step_t) / 0.46).clamp(0.0, 1.0);
    if s1_fade > 0.005 {
        let dx = -24.0 * (1.0 - s1_fade);
        let s1_a = alpha * s1_fade;
        let base_x = mx + (ONB_PAD_X + dx) * scale;

        r.draw_text(
            fonts,
            FontWeight::Medium,
            11.5,
            scale,
            "CONFIGURACIÓN INICIAL · PASO 1 DE 2",
            base_x,
            my + (22.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 11.5) * 0.80) * scale,
            0.4,
            [1.0, 1.0, 1.0, 0.58 * s1_a],
            0.0,
            0.0,
        );
        r.draw_text(
            fonts,
            FontWeight::SemiBold,
            21.0,
            scale,
            "Bienvenido a Z-Launcher",
            base_x,
            my + (44.0 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 21.0) * 0.88) * scale,
            -0.3,
            [1.0, 1.0, 1.0, s1_a],
            0.22,
            1.0,
        );

        let is_default_launcher = d.default_launcher_mode != DEFAULT_LAUNCHER_NONE;
        let sub_text = match d.default_launcher_mode {
            DEFAULT_LAUNCHER_SYSTEM => {
                "Z-Launcher ya es tu pantalla de inicio del sistema. Pulsa Continuar para elegir los fondos de pantalla."
            }
            DEFAULT_LAUNCHER_ACCESSIBILITY => {
                "Z-Launcher ya está activo vía Accesibilidad al pulsar Home. Pulsa Continuar para elegir los fondos."
            }
            _ if d.uses_accessibility_fallback => {
                "Tu TV bloquea el selector de inicio. Activa accesibilidad para redirigir el botón Home sin leer tu pantalla."
            }
            _ => {
                "Configura Z-Launcher como pantalla de inicio predeterminada para abrirlo al encender tu TV o pulsar Home."
            }
        };
        let sub_lines = r.atlas.wrap_lines(fonts, FontWeight::Medium, 13.5, r.scale, sub_text, ONB_INNER_W, 2);
        let sub_base_y = my + (76.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 13.5) * 0.85) * scale;
        for (li, line) in sub_lines.iter().enumerate() {
            r.draw_text(
                fonts,
                FontWeight::Medium,
                13.5,
                scale,
                line,
                base_x,
                sub_base_y + (li as f32 * 18.0) * scale,
                0.0,
                [1.0, 1.0, 1.0, 0.78 * s1_a],
                0.0,
                0.0,
            );
        }

        r.draw_solid_rect(
            [base_x, my + 124.0 * scale, ONB_INNER_W * scale, 1.0],
            [1.0, 1.0, 1.0, 0.14 * s1_a],
        );

        // Info card explaining the exact setup step.
        let card_x = base_x;
        let card_y = my + 142.0 * scale;
        let card_w = ONB_INNER_W * scale;
        let card_h = 166.0 * scale;
        r.draw_sdf_card(&SdfCardParams {
            rect: [card_x, card_y, card_w, card_h],
            radius: 18.0 * scale,
            margin: 1.0,
            tilt: [0.0, 0.0],
            top_color: [1.0, 1.0, 1.0, 0.10 * s1_a],
            bot_color: [0.92, 0.94, 0.98, 0.06 * s1_a],
            fill_alpha: 1.0,
            sheen_alpha: 0.0,
            rim_bright: 0.28,
            rim_dim: 0.12,
            rim_width: 0.8,
            rim_alpha: 0.62 * s1_a,
            shadow_alpha: 0.0,
            shadow_blur: 0.0,
            shadow_drop_y: 0.0,
            glow_color: [1.0, 1.0, 1.0],
            glow_alpha: 0.0,
        });

        let pad_in = 20.0;
        let inner_w = ONB_INNER_W - pad_in * 2.0;
        r.draw_text(
            fonts,
            FontWeight::SemiBold,
            15.0,
            scale,
            "Launcher por defecto",
            card_x + pad_in * scale,
            card_y + (18.0 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 15.0) * 0.85) * scale,
            -0.15,
            [1.0, 1.0, 1.0, s1_a],
            0.0,
            0.0,
        );

        let (status_label, status_tone) = match d.default_launcher_mode {
            DEFAULT_LAUNCHER_SYSTEM => ("✓ Sistema", BadgeTone::Green),
            DEFAULT_LAUNCHER_ACCESSIBILITY => ("✓ Accesibilidad", BadgeTone::Green),
            _ => ("Pendiente", BadgeTone::Amber),
        };
        draw_badge_right(
            r,
            fonts,
            status_label,
            status_tone,
            0.0,
            card_x + card_w - pad_in * scale,
            card_y + 15.0 * scale,
            scale,
            s1_a,
        );

        r.draw_solid_rect(
            [card_x + pad_in * scale, card_y + 52.0 * scale, inner_w * scale, 1.0],
            [1.0, 1.0, 1.0, 0.10 * s1_a],
        );

        let steps: [&str; 3] = match d.default_launcher_mode {
            DEFAULT_LAUNCHER_SYSTEM => [
                "✓ El botón Home del mando ya abre Z-Launcher de forma nativa.",
                "Puedes cambiar este ajuste cuando quieras en el Centro de Control.",
                "Pulsa Continuar para revisar los fondos de pantalla.",
            ],
            DEFAULT_LAUNCHER_ACCESSIBILITY => [
                "✓ El botón Home del mando ya abre Z-Launcher vía Accesibilidad.",
                "Puedes cambiar este ajuste cuando quieras en el Centro de Control.",
                "Pulsa Continuar para revisar los fondos de pantalla.",
            ],
            _ if d.uses_accessibility_fallback => [
                "1. Pulsa Configurar ahora para abrir Ajustes de Accesibilidad.",
                "2. Activa \"Z-Launcher (Botón Home)\" en Servicios instalados.",
                "3. Vuelve con Atrás o pulsa Home: se detectará al instante.",
            ],
            _ => [
                "1. Pulsa Configurar ahora para abrir el selector del sistema.",
                "2. Elige Z-Launcher y pulsa Establecer como predeterminada.",
                "3. Si tu TV no muestra el selector, se abrirá Accesibilidad.",
            ],
        };
        let line_start_y = card_y + (68.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 12.5) * 0.85) * scale;
        for (idx, raw) in steps.iter().enumerate() {
            let text = r.atlas.ellipsize(fonts, FontWeight::Medium, 12.5, r.scale, raw, inner_w);
            let line_alpha = if is_default_launcher && idx == 0 { 0.94 } else { 0.82 };
            let line_c = if is_default_launcher && idx == 0 {
                [0.62, 0.96, 0.74, line_alpha * s1_a]
            } else {
                [1.0, 1.0, 1.0, line_alpha * s1_a]
            };
            r.draw_text(
                fonts,
                FontWeight::Medium,
                12.5,
                scale,
                &text,
                card_x + pad_in * scale,
                line_start_y + (idx as f32 * 24.0) * scale,
                0.0,
                line_c,
                0.0,
                0.0,
            );
        }

        // Step 1 action buttons.
        if is_default_launcher {
            let bw = 260.0;
            let bx = mx + ((ONB_W - bw) * 0.5 + dx) * scale;
            draw_button(
                r,
                fonts,
                "Continuar",
                bx,
                my + ACTION_Y * scale,
                bw,
                ACTION_H,
                scale,
                d.s1_lits[0],
                d.s1_dips[0],
                s1_a,
                true,
            );
        } else {
            let bw = 260.0;
            draw_button(
                r,
                fonts,
                "Configurar ahora",
                base_x,
                my + ACTION_Y * scale,
                bw,
                ACTION_H,
                scale,
                d.s1_lits[0],
                d.s1_dips[0],
                s1_a,
                true,
            );
            draw_button(
                r,
                fonts,
                "Más tarde",
                base_x + (bw + CARD_GAP) * scale,
                my + ACTION_Y * scale,
                bw,
                ACTION_H,
                scale,
                d.s1_lits[1],
                d.s1_dips[1],
                s1_a,
                false,
            );
        }
    }

    // Step 2 layer: Wallpaper sources (optional).
    let s2_fade = ((d.step_t - 0.44) / 0.56).clamp(0.0, 1.0);
    if s2_fade > 0.005 {
        let dx = 24.0 * (1.0 - s2_fade);
        let s2_a = alpha * s2_fade;
        let base_x = mx + (ONB_PAD_X + dx) * scale;

        r.draw_text(
            fonts,
            FontWeight::Medium,
            11.5,
            scale,
            "OPCIONAL · PASO 2 DE 2",
            base_x,
            my + (22.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 11.5) * 0.80) * scale,
            0.4,
            [1.0, 1.0, 1.0, 0.58 * s2_a],
            0.0,
            0.0,
        );
        r.draw_text(
            fonts,
            FontWeight::SemiBold,
            21.0,
            scale,
            "Fondos de pantalla",
            base_x,
            my + (44.0 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 21.0) * 0.88) * scale,
            -0.3,
            [1.0, 1.0, 1.0, s2_a],
            0.22,
            1.0,
        );

        let sub_text = "Puedes elegir entre vídeos 4K en directo o fotos 4K integradas. Podrás cambiarlo siempre en el Centro de Control.";
        let sub_lines = r.atlas.wrap_lines(fonts, FontWeight::Medium, 13.5, r.scale, sub_text, ONB_INNER_W, 2);
        let sub_base_y = my + (76.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 13.5) * 0.85) * scale;
        for (li, line) in sub_lines.iter().enumerate() {
            r.draw_text(
                fonts,
                FontWeight::Medium,
                13.5,
                scale,
                line,
                base_x,
                sub_base_y + (li as f32 * 18.0) * scale,
                0.0,
                [1.0, 1.0, 1.0, 0.78 * s2_a],
                0.0,
                0.0,
            );
        }

        r.draw_solid_rect(
            [base_x, my + 124.0 * scale, ONB_INNER_W * scale, 1.0],
            [1.0, 1.0, 1.0, 0.14 * s2_a],
        );

        let aerial_selected = d.wallpaper_source == WALLPAPER_AERIAL;
        let aerial_badge = if d.aerial_installed {
            ("✓ App instalada", BadgeTone::Green)
        } else {
            ("Requiere app aparte", BadgeTone::Amber)
        };
        let aerial_body = if d.aerial_installed {
            "Vídeos aéreos 4K en movimiento en el fondo de inicio, pausados al abrir la cuadrícula."
        } else {
            "Vídeos aéreos 4K en movimiento. Requiere instalar la app gratuita Aerial Views aparte."
        };

        let static_selected = d.wallpaper_source == WALLPAPER_STATIC;
        let static_badge_owned;
        let (static_badge_text, static_badge_tone) = if d.wallpaper_status.starts_with("Descargando") {
            (d.wallpaper_status.as_str(), BadgeTone::Blue)
        } else if d.static_pack_count > 1 {
            static_badge_owned = format!("✓ {} fotos 4K listas", d.static_pack_count);
            (static_badge_owned.as_str(), BadgeTone::Green)
        } else {
            ("Sin apps extra · ~13 MB", BadgeTone::Blue)
        };
        let static_body = "Colección integrada de fotos 4K de paisajes que funciona al instante sin apps adicionales.";

        draw_source_card(
            r,
            fonts,
            "Aerial Views",
            aerial_badge.0,
            aerial_badge.1,
            aerial_body,
            aerial_selected,
            base_x,
            my + SOURCE_CARD_Y * scale,
            SOURCE_CARD_W,
            SOURCE_CARD_H,
            scale,
            d.s2_lits[0],
            d.s2_dips[0],
            s2_a,
        );
        draw_source_card(
            r,
            fonts,
            "Static Pack",
            static_badge_text,
            static_badge_tone,
            static_body,
            static_selected,
            base_x + (SOURCE_CARD_W + CARD_GAP) * scale,
            my + SOURCE_CARD_Y * scale,
            SOURCE_CARD_W,
            SOURCE_CARD_H,
            scale,
            d.s2_lits[1],
            d.s2_dips[1],
            s2_a,
        );

        // Step 2 bottom action bar.
        let show_install = d.wallpaper_source == WALLPAPER_AERIAL && !d.aerial_installed;
        if show_install {
            draw_button(
                r,
                fonts,
                "‹ Atrás",
                base_x,
                my + ACTION_Y * scale,
                112.0,
                ACTION_H,
                scale,
                d.s2_lits[2],
                d.s2_dips[2],
                s2_a,
                false,
            );
            draw_button(
                r,
                fonts,
                "Instalar Aerial Views",
                base_x + 124.0 * scale,
                my + ACTION_Y * scale,
                236.0,
                ACTION_H,
                scale,
                d.s2_lits[3],
                d.s2_dips[3],
                s2_a,
                true,
            );
            draw_button(
                r,
                fonts,
                "Empezar",
                base_x + 372.0 * scale,
                my + ACTION_Y * scale,
                164.0,
                ACTION_H,
                scale,
                d.s2_lits[4],
                d.s2_dips[4],
                s2_a,
                false,
            );
        } else {
            draw_button(
                r,
                fonts,
                "‹ Atrás",
                base_x,
                my + ACTION_Y * scale,
                140.0,
                ACTION_H,
                scale,
                d.s2_lits[2],
                d.s2_dips[2],
                s2_a,
                false,
            );
            draw_button(
                r,
                fonts,
                "Empezar",
                base_x + 156.0 * scale,
                my + ACTION_Y * scale,
                380.0,
                ACTION_H,
                scale,
                d.s2_lits[4],
                d.s2_dips[4],
                s2_a,
                true,
            );
        }
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn badge_colors(tone: BadgeTone, lit: f32) -> ([f32; 4], [f32; 4]) {
    let (ubg, fbg, uink, fink) = match tone {
        BadgeTone::Green => (
            [0.16, 0.78, 0.44, 0.24],
            [0.10, 0.62, 0.34, 0.18],
            [0.56, 0.96, 0.70, 0.96],
            [0.05, 0.40, 0.20, 0.98],
        ),
        BadgeTone::Amber => (
            [0.95, 0.68, 0.22, 0.22],
            [0.85, 0.52, 0.06, 0.16],
            [1.00, 0.84, 0.50, 0.96],
            [0.54, 0.30, 0.02, 0.98],
        ),
        BadgeTone::Blue => (
            [0.18, 0.58, 1.00, 0.24],
            [0.06, 0.44, 0.92, 0.16],
            [0.66, 0.86, 1.00, 0.96],
            [0.04, 0.30, 0.68, 0.98],
        ),
    };
    (
        [
            lerp(ubg[0], fbg[0], lit),
            lerp(ubg[1], fbg[1], lit),
            lerp(ubg[2], fbg[2], lit),
            lerp(ubg[3], fbg[3], lit),
        ],
        [
            lerp(uink[0], fink[0], lit),
            lerp(uink[1], fink[1], lit),
            lerp(uink[2], fink[2], lit),
            lerp(uink[3], fink[3], lit),
        ],
    )
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_badge_right(
    r: &mut Renderer,
    fonts: &FontPack,
    label: &str,
    tone: BadgeTone,
    lit: f32,
    right_x: f32,
    y: f32,
    scale: f32,
    alpha: f32,
) {
    let text_w = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 11.0, r.scale, label, 0.0);
    let pw = text_w + 18.0;
    let ph = 20.0;
    let (bg, ink) = badge_colors(tone, lit);
    let bx = right_x - pw * scale;
    r.draw_sdf_card(&SdfCardParams {
        rect: [bx, y, pw * scale, ph * scale],
        radius: 10.0 * scale,
        margin: 1.0,
        tilt: [0.0, 0.0],
        top_color: [bg[0], bg[1], bg[2], bg[3] * alpha],
        bot_color: [bg[0], bg[1], bg[2], bg[3] * alpha],
        fill_alpha: 1.0,
        sheen_alpha: 0.0,
        rim_bright: 0.0,
        rim_dim: 0.0,
        rim_width: 0.0,
        rim_alpha: 0.0,
        shadow_alpha: 0.0,
        shadow_blur: 0.0,
        shadow_drop_y: 0.0,
        glow_color: [1.0, 1.0, 1.0],
        glow_alpha: 0.0,
    });
    let ty = y + (ph * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 11.0) * 0.36) * scale;
    r.draw_text(
        fonts,
        FontWeight::SemiBold,
        11.0,
        scale,
        label,
        bx + 9.0 * scale,
        ty,
        0.0,
        [ink[0], ink[1], ink[2], ink[3] * alpha],
        0.0,
        0.0,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_source_card(
    r: &mut Renderer,
    fonts: &FontPack,
    title: &str,
    badge_text: &str,
    badge_tone: BadgeTone,
    body: &str,
    selected: bool,
    base_x: f32,
    base_y: f32,
    w: f32,
    h: f32,
    panel_scale: f32,
    lit_raw: f32,
    dip: f32,
    alpha: f32,
) {
    let lit = lit_raw.clamp(0.0, 1.0);
    let item_scale = (1.0 + 0.03 * lit) * dip;
    let total_scale = item_scale * panel_scale;
    let cw = w * total_scale;
    let ch = h * total_scale;
    let cx = base_x + (w * panel_scale - cw) * 0.5;
    let cy = base_y + (h * panel_scale - ch) * 0.5;
    let focused = lit >= 0.01;

    let (utop, ubot, rim_b, rim_d, rim_a) = if selected {
        (
            [0.16, 0.54, 1.00, 0.24],
            [0.08, 0.40, 0.92, 0.18],
            0.50,
            0.24,
            0.85,
        )
    } else {
        (
            [0.97, 0.98, 1.00, 0.09],
            [0.92, 0.94, 0.98, 0.06],
            0.28,
            0.12,
            0.62,
        )
    };

    let top_color = [
        lerp(utop[0], 0.97, lit),
        lerp(utop[1], 0.98, lit),
        lerp(utop[2], 1.00, lit),
        lerp(utop[3], 0.94, lit) * alpha,
    ];
    let bot_color = [
        lerp(ubot[0], 0.91, lit),
        lerp(ubot[1], 0.92, lit),
        lerp(ubot[2], 0.95, lit),
        lerp(ubot[3], 0.94, lit) * alpha,
    ];

    r.draw_sdf_card(&SdfCardParams {
        rect: [cx, cy, cw, ch],
        radius: 18.0 * total_scale,
        margin: if focused { 18.0 * panel_scale } else { 1.0 },
        tilt: [0.0, 0.0],
        top_color,
        bot_color,
        fill_alpha: 1.0,
        sheen_alpha: 0.0,
        rim_bright: rim_b,
        rim_dim: rim_d,
        rim_width: 0.9,
        rim_alpha: (1.0 - lit) * rim_a * alpha,
        shadow_alpha: if focused { 0.42 * lit * alpha } else { 0.0 },
        shadow_blur: 14.0 * panel_scale,
        shadow_drop_y: 5.0 * panel_scale,
        glow_color: [1.0, 1.0, 1.0],
        glow_alpha: 0.0,
    });

    let pad = 16.0;
    let inner_w = w - pad * 2.0;
    let tx = cx + pad * total_scale;
    let title_c = [1.0 - 0.93 * lit, 1.0 - 0.93 * lit, 1.0 - 0.91 * lit, alpha];
    let title_y = cy + (16.0 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 15.0) * 0.85) * total_scale;
    r.draw_text(fonts, FontWeight::SemiBold, 15.0, total_scale, title, tx, title_y, -0.15, title_c, 0.0, 0.0);

    if selected {
        let check = "✓";
        let cw_txt = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 14.5, r.scale, check, 0.0) * total_scale;
        let check_c = [
            lerp(0.58, 0.04, lit),
            lerp(0.84, 0.40, lit),
            lerp(1.00, 0.92, lit),
            alpha,
        ];
        r.draw_text(
            fonts,
            FontWeight::SemiBold,
            14.5,
            total_scale,
            check,
            cx + cw - pad * total_scale - cw_txt,
            title_y,
            0.0,
            check_c,
            0.0,
            0.0,
        );
    }

    // Left-aligned badge pill with smooth focus contrast interpolation.
    let badge_label = r.atlas.ellipsize(fonts, FontWeight::SemiBold, 11.0, r.scale, badge_text, inner_w - 18.0);
    let badge_tw = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 11.0, r.scale, &badge_label, 0.0);
    let badge_w = (badge_tw + 16.0).min(inner_w);
    let badge_h = 20.0;
    let (bg, ink) = badge_colors(badge_tone, lit);
    let by = cy + 44.0 * total_scale;
    r.draw_sdf_card(&SdfCardParams {
        rect: [tx, by, badge_w * total_scale, badge_h * total_scale],
        radius: 10.0 * total_scale,
        margin: 1.0,
        tilt: [0.0, 0.0],
        top_color: [bg[0], bg[1], bg[2], bg[3] * alpha],
        bot_color: [bg[0], bg[1], bg[2], bg[3] * alpha],
        fill_alpha: 1.0,
        sheen_alpha: 0.0,
        rim_bright: 0.0,
        rim_dim: 0.0,
        rim_width: 0.0,
        rim_alpha: 0.0,
        shadow_alpha: 0.0,
        shadow_blur: 0.0,
        shadow_drop_y: 0.0,
        glow_color: [1.0, 1.0, 1.0],
        glow_alpha: 0.0,
    });
    let badge_ty = by + (badge_h * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 11.0) * 0.36) * total_scale;
    r.draw_text(
        fonts,
        FontWeight::SemiBold,
        11.0,
        total_scale,
        &badge_label,
        tx + 8.0 * total_scale,
        badge_ty,
        0.0,
        [ink[0], ink[1], ink[2], ink[3] * alpha],
        0.0,
        0.0,
    );

    // Body copy (up to 3 wrapped lines).
    let lines = r.atlas.wrap_lines(fonts, FontWeight::Medium, 12.5, r.scale, body, inner_w, 3);
    let body_c = [
        1.0 - 0.72 * lit,
        1.0 - 0.71 * lit,
        1.0 - 0.68 * lit,
        (0.78 + 0.10 * lit) * alpha,
    ];
    let body_y0 = cy + (78.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 12.5) * 0.85) * total_scale;
    for (li, line) in lines.iter().enumerate() {
        r.draw_text(
            fonts,
            FontWeight::Medium,
            12.5,
            total_scale,
            line,
            tx,
            body_y0 + (li as f32 * 16.5) * total_scale,
            0.0,
            body_c,
            0.0,
            0.0,
        );
    }

    // Footer status label.
    let footer_text = if selected { "Activa ahora" } else { "Pulsa OK para elegir" };
    let footer_c = if selected {
        [
            lerp(0.68, 0.04, lit),
            lerp(0.88, 0.36, lit),
            lerp(1.00, 0.84, lit),
            (0.92 + 0.06 * lit) * alpha,
        ]
    } else {
        [
            1.0 - 0.66 * lit,
            1.0 - 0.65 * lit,
            1.0 - 0.62 * lit,
            (0.58 + 0.16 * lit) * alpha,
        ]
    };
    let footer_y = cy + (146.0 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 11.5) * 0.82) * total_scale;
    r.draw_text(
        fonts,
        FontWeight::SemiBold,
        11.5,
        total_scale,
        footer_text,
        tx,
        footer_y,
        0.0,
        footer_c,
        0.0,
        0.0,
    );
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_button(
    r: &mut Renderer,
    fonts: &FontPack,
    label: &str,
    base_x: f32,
    base_y: f32,
    w: f32,
    h: f32,
    panel_scale: f32,
    lit_raw: f32,
    dip: f32,
    alpha: f32,
    primary: bool,
) {
    let lit = lit_raw.clamp(0.0, 1.0);
    let item_scale = (1.0 + 0.035 * lit) * dip;
    let total_scale = item_scale * panel_scale;
    let cw = w * total_scale;
    let ch = h * total_scale;
    let cx = base_x + (w * panel_scale - cw) * 0.5;
    let cy = base_y + (h * panel_scale - ch) * 0.5;
    let focused = lit >= 0.01;

    let (top_color, bot_color, rim_bright, rim_dim, rim_alpha) = if primary {
        (
            [0.14 + 0.83 * lit, 0.52 + 0.46 * lit, 1.0, (0.38 + 0.56 * lit) * alpha],
            [0.06 + 0.85 * lit, 0.40 + 0.52 * lit, 0.96 - 0.01 * lit, (0.34 + 0.60 * lit) * alpha],
            0.48,
            0.20,
            (1.0 - lit) * 0.80 * alpha,
        )
    } else {
        (
            [0.97, 0.98, 1.0, (0.12 + 0.80 * lit) * alpha],
            [
                0.97 - 0.06 * lit,
                0.98 - 0.06 * lit,
                1.0 - 0.05 * lit,
                (0.09 + 0.83 * lit) * alpha,
            ],
            0.30,
            0.14,
            (1.0 - lit) * 0.65 * alpha,
        )
    };

    r.draw_sdf_card(&SdfCardParams {
        rect: [cx, cy, cw, ch],
        radius: 14.0 * total_scale,
        margin: if focused { 16.0 * panel_scale } else { 1.0 },
        tilt: [0.0, 0.0],
        top_color,
        bot_color,
        fill_alpha: 1.0,
        sheen_alpha: 0.0,
        rim_bright,
        rim_dim,
        rim_width: 0.8,
        rim_alpha,
        shadow_alpha: if focused { 0.42 * lit * alpha } else { 0.0 },
        shadow_blur: 13.0 * panel_scale,
        shadow_drop_y: 4.0 * panel_scale,
        glow_color: [1.0, 1.0, 1.0],
        glow_alpha: 0.0,
    });

    let fitted = r.atlas.ellipsize(fonts, FontWeight::SemiBold, 14.5, r.scale, label, w - 24.0);
    let lw = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 14.5, r.scale, &fitted, -0.1) * total_scale;
    let lx = cx + (cw - lw) * 0.5;
    let ly = cy + ch * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * 0.36 * total_scale;
    let text_c = [1.0 - 0.93 * lit, 1.0 - 0.93 * lit, 1.0 - 0.91 * lit, alpha];
    r.draw_text(fonts, FontWeight::SemiBold, 14.5, total_scale, &fitted, lx, ly, -0.1, text_c, 0.0, 0.0);
}
