use std::collections::VecDeque;
use std::os::raw::c_void;
use std::sync::Mutex;
use std::time::Instant;

use log::{info, warn};

use crate::gl::{hardware_buffer_crop_matrix, BoundHardwareBufferImage};

use crate::math::{
    argb_to_rgb, compute_dock_tint_and_clock_shade, compute_frame_luma_summary,
    BackdropFilterDecision, BackdropStabilityFilter, Spring,
};
use crate::onboarding::{draw_onboarding, OnboardingSelectResult, OnboardingState};
use crate::renderer::{GlassParams, Renderer, SdfCardParams};
use crate::text::{FontPack, FontWeight, TextAtlas};

pub(crate) const CANVAS_W: f32 = 960.0;
pub(crate) const CANVAS_H: f32 = 540.0;

// Authentic Apple TV (tvOS 27) 6-column symmetry shared by unified Dock+Grid and Hidden.
const COLS: usize = 6;
const TILE_W: f32 = 126.0;
const TILE_H: f32 = 75.0;
const TILE_GAP_X: f32 = 20.0;
const TILE_CORNER: f32 = 18.0;
const ROW_W: f32 = COLS as f32 * TILE_W + (COLS - 1) as f32 * TILE_GAP_X; // 856.0 dp
const START_X: f32 = (CANVAS_W - ROW_W) * 0.5; // 52.0 dp

const DOCK_PAD_X: f32 = 18.0;
const DOCK_PAD_Y: f32 = 15.0;
const DOCK_CORNER: f32 = 30.0;
const DOCK_H: f32 = TILE_H + DOCK_PAD_Y * 2.0; // 105.0 dp
const DOCK_MAX_W: f32 = ROW_W + DOCK_PAD_X * 2.0; // 892.0 dp
const DOCK_REST_Y: f32 = 390.0;
const DOCK_TOP_Y: f32 = 28.0;
const DOCK_SCROLL_DIST: f32 = DOCK_REST_Y - DOCK_TOP_Y; // 362.0 dp

const ROW1_BASE_Y: f32 = 524.0; // Peeks top 16dp below Dock at rest; lands at y=162 below Dock when scrolled
const GRID_ROW_PITCH: f32 = 128.0;
const HIDDEN_TOP: f32 = 74.0;
const HIDDEN_ROW_PITCH: f32 = 114.0;

const CC_X: f32 = 656.0;
const CC_Y: f32 = 18.0;
const CC_W: f32 = 280.0;
const CC_H: f32 = 504.0;
const CC_RADIUS: f32 = 28.0;
const CC_MAX_ITEMS: usize = 8;
const CC_SUB_MAX_ITEMS: usize = 6;
const PICKER_MAX_ITEMS: usize = 5;
const POP_W: f32 = 264.0;

const MENU_W: f32 = 310.0;
const MENU_ITEM_H: f32 = 46.0;
const MENU_ITEM_GAP: f32 = 8.0;
const MENU_MAX_ITEMS: usize = 6;

const FOCUS_GROWTH: f32 = 0.13;
const ART_PAD_X: f32 = 0.15;
const ART_PAD_Y: f32 = 0.20;

const MAX_UPLOADS_PER_FRAME: usize = 4;
const RESUME_VEIL_HOLD_SECS: f32 = 0.45;

// Android KeyEvent constants.
const ACTION_DOWN: i32 = 0;
const ACTION_UP: i32 = 1;
pub(crate) const KEYCODE_BACK: i32 = 4;
pub(crate) const KEYCODE_DPAD_UP: i32 = 19;
pub(crate) const KEYCODE_DPAD_DOWN: i32 = 20;
pub(crate) const KEYCODE_DPAD_LEFT: i32 = 21;
pub(crate) const KEYCODE_DPAD_RIGHT: i32 = 22;
const KEYCODE_DPAD_CENTER: i32 = 23;
const KEYCODE_ENTER: i32 = 66;
const KEYCODE_MENU: i32 = 82;
const KEYCODE_MEDIA_NEXT: i32 = 87;
const KEYCODE_NUMPAD_ENTER: i32 = 160;

// Return codes for Kotlin bridge.
pub const KEY_UNHANDLED: i32 = 0;
pub const KEY_HANDLED: i32 = 1;
pub const KEY_TICK: i32 = 2;
pub const KEY_CLICK: i32 = 3;
pub const KEY_OPEN_APP: i32 = 4;
pub const KEY_BACK: i32 = 5;
pub const KEY_OPEN_SETTINGS: i32 = 6;
pub const KEY_NEXT_AERIAL: i32 = 7;
pub const KEY_TOGGLE_GLOW: i32 = 8;
pub const KEY_TOGGLE_SOUNDS: i32 = 9;
pub const KEY_STATE_CHANGED: i32 = 10;
pub const KEY_APP_INFO: i32 = 11;
pub const KEY_UNINSTALL_APP: i32 = 12;
pub const KEY_TOGGLE_ROTATION: i32 = 13;
pub const KEY_DEFAULT_LAUNCHER: i32 = 14;
pub const KEY_INSTALL_UPDATE: i32 = 15;
pub const KEY_SELECT_WALLPAPER_AERIAL: i32 = 16;
pub const KEY_SELECT_WALLPAPER_STATIC: i32 = 17;
pub const KEY_INSTALL_AERIAL_VIEWS: i32 = 18;
pub const KEY_TICK_SMALL: i32 = 19;
pub const KEY_PUSH: i32 = 20;
pub const KEY_BUMP: i32 = 21;
pub const KEY_ONBOARDING_COMPLETE: i32 = 22;
pub const KEY_OPEN_ACCESSIBILITY: i32 = 23;
pub const KEY_TOGGLE_SCREENSAVER: i32 = 24;
pub const KEY_SELECT_VIDEO_MODE_STANDARD: i32 = 25;
pub const KEY_SELECT_VIDEO_MODE_NATIVE_4K: i32 = 26;
pub const KEY_OPEN_AERIAL_VIEWS: i32 = 27;

pub const ACCESSIBILITY_OFF: i32 = 0;
pub const ACCESSIBILITY_ACTIVE: i32 = 1;
pub const ACCESSIBILITY_BLOCKED: i32 = 2;
pub const ACCESSIBILITY_RESTRICTED: i32 = 3;

pub(crate) const WALLPAPER_AERIAL: i32 = 0;
pub(crate) const WALLPAPER_STATIC: i32 = 1;

pub(crate) const VIDEO_MODE_STANDARD: i32 = 0;
pub(crate) const VIDEO_MODE_NATIVE_4K: i32 = 1;

pub const UPDATE_NONE: i32 = 0;
pub const UPDATE_AVAILABLE: i32 = 1;
pub const UPDATE_DOWNLOADING: i32 = 2;
pub const UPDATE_INSTALLING: i32 = 3;
pub const UPDATE_NEED_PERMISSION: i32 = 4;
pub const UPDATE_ERROR: i32 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlCenterItem {
    Update,
    WallpaperMenu,
    FocusStyle,
    Sounds,
    HiddenApps,
    DefaultLauncher,
    AccessibilityHome,
    TvSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ControlCenterPage {
    Main,
    Wallpaper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WallpaperSubItem {
    Source,
    VideoMode,
    InstallAerialViews,
    NextWallpaper,
    Rotation,
    Screensaver,
    OpenAerialViews,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PickerKind {
    WallpaperSource,
    VideoMode,
    Rotation,
    Screensaver,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Dock,
    Grid,
    Hidden,
    ControlCenter,
    ControlCenterPicker,
    ContextMenu,
    MoveDock,
    MoveGrid,
    Onboarding,
    Screensaver,
}

fn normalize_screensaver_delay(sec: i32) -> i32 {
    match sec {
        0 | 15 | 30 | 60 | 120 => sec,
        _ => 30,
    }
}

fn compute_frame_dts(raw_dt: f32, display_hz: i32, just_woke: bool) -> (f32, f32) {
    let nom_dt = 1.0 / (display_hz.max(30) as f32);
    let ambient_dt = if raw_dt > 0.1 {
        nom_dt
    } else {
        raw_dt.clamp(0.001, 0.05)
    };
    let ui_dt = if raw_dt > 0.1 || (just_woke && raw_dt > nom_dt * 1.35) {
        nom_dt
    } else {
        ambient_dt
    };
    (ambient_dt, ui_dt)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MenuAction {
    AddToDock,
    RemoveFromDock,
    Move,
    HideApp,
    UnhideApp,
    AppInfo,
    Uninstall,
}

impl MenuAction {
    fn label(self) -> &'static str {
        match self {
            MenuAction::AddToDock => "Añadir al Dock",
            MenuAction::RemoveFromDock => "Quitar del Dock",
            MenuAction::Move => "Mover",
            MenuAction::HideApp => "Ocultar app",
            MenuAction::UnhideApp => "Mostrar app",
            MenuAction::AppInfo => "Info de la app",
            MenuAction::Uninstall => "Desinstalar",
        }
    }
}

struct TileState {
    package_name: String,
    label: String,
    lit: Spring,
    dip: Spring,
    tilt_x: Spring,
    tilt_y: Spring,
    accent: [f32; 3],
    fill: bool,
    has_image: bool,
}

impl TileState {
    fn new(package_name: String, label: String) -> Self {
        Self {
            package_name,
            label,
            lit: Spring::new(0.0, 270.0, 24.0),
            dip: Spring::new(1.0, 420.0, 30.0),
            tilt_x: Spring::new(0.0, 180.0, 18.0),
            tilt_y: Spring::new(0.0, 180.0, 18.0),
            accent: [1.0, 1.0, 1.0],
            fill: false,
            has_image: false,
        }
    }
}

struct PendingImage {
    package_name: String,
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

struct PendingWallpaper {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    crossfade: bool,
}

struct SharedState {
    fonts: Option<FontPack>,
    mode: Mode,
    cc_return_mode: Mode,
    dock: Vec<TileState>,
    grid: Vec<TileState>,
    hidden: Vec<TileState>,
    dock_idx: usize,
    grid_idx: usize,
    hidden_idx: usize,
    cc_idx: usize,
    cc_lit: [Spring; CC_MAX_ITEMS],
    cc_dip: [Spring; CC_MAX_ITEMS],
    cc_page: ControlCenterPage,
    cc_sub_idx: usize,
    cc_sub_lit: [Spring; CC_SUB_MAX_ITEMS],
    cc_sub_dip: [Spring; CC_SUB_MAX_ITEMS],
    cc_subpage_anim: Spring,

    picker_kind: PickerKind,
    picker_idx: usize,
    picker_anchor_y: f32,
    picker_open: Spring,
    picker_lit: [Spring; PICKER_MAX_ITEMS],
    picker_dip: [Spring; PICKER_MAX_ITEMS],

    // Context menu
    menu_origin: Mode,
    menu_pkg: String,
    menu_label: String,
    menu_items: Vec<MenuAction>,
    menu_idx: usize,
    menu_open: Spring,
    menu_lit: [Spring; MENU_MAX_ITEMS],
    menu_dip: [Spring; MENU_MAX_ITEMS],

    // Move mode
    move_backup_pkgs: Vec<String>,
    move_time: f32,

    dock_scroll: Spring,
    home_scroll: Spring,
    hidden_scroll: Spring,
    hidden_open: Spring,
    cc_open: Spring,
    dock_tint: Spring,
    wallpaper_alpha: Spring,
    aerial_veil: Spring,
    resume_veil_hold_secs: f32,
    ever_rendered_video: bool,
    video_render_mode: i32,
    native_4k_supported: bool,
    press_down_mode: Option<Mode>,
    long_pressed: bool,
    pending_launch: Option<String>,
    video_rendering: bool,
    time_text: String,
    am_pm_text: String,
    date_text: String,

    glow_mode: i32,
    sounds_enabled: bool,
    aerial_interval_min: i32,
    screensaver_delay_sec: i32,
    idle_secs: f32,
    screensaver_hide: Spring,
    aerial_installed: bool,
    wallpaper_source: i32,
    wallpaper_status: String,
    static_pack_count: i32,
    is_system_default: bool,
    accessibility_state: i32,
    display_hz: i32,
    onboarding: OnboardingState,
    app_version: String,
    update_state: i32,
    update_version: String,
    update_subtitle: String,
    update_progress: f32,

    pending_tiles: VecDeque<PendingImage>,
    pending_wallpaper: Option<PendingWallpaper>,
    backdrop_staging: Vec<u8>,
    backdrop_w: u32,
    backdrop_h: u32,
    backdrop_dirty: bool,
    backdrop_defer_secs: f32,
    just_woke_ui: bool,
    backdrop_filter: BackdropStabilityFilter,
    backdrop_glitch_drops: u32,
    trim_requested: bool,
}

impl SharedState {
    fn new() -> Self {
        Self {
            fonts: None,
            mode: Mode::Dock,
            cc_return_mode: Mode::Dock,
            dock: Vec::new(),
            grid: Vec::new(),
            hidden: Vec::new(),
            dock_idx: 0,
            grid_idx: 0,
            hidden_idx: 0,
            cc_idx: 0,
            cc_lit: std::array::from_fn(|i| Spring::new(if i == 0 { 1.0 } else { 0.0 }, 360.0, 30.0)),
            cc_dip: std::array::from_fn(|_| Spring::new(1.0, 420.0, 30.0)),
            cc_page: ControlCenterPage::Main,
            cc_sub_idx: 0,
            cc_sub_lit: std::array::from_fn(|i| Spring::new(if i == 0 { 1.0 } else { 0.0 }, 360.0, 30.0)),
            cc_sub_dip: std::array::from_fn(|_| Spring::new(1.0, 420.0, 30.0)),
            cc_subpage_anim: Spring::new(0.0, 340.0, 32.0),
            picker_kind: PickerKind::WallpaperSource,
            picker_idx: 0,
            picker_anchor_y: 120.0,
            picker_open: Spring::new(0.0, 340.0, 28.5),
            picker_lit: std::array::from_fn(|i| Spring::new(if i == 0 { 1.0 } else { 0.0 }, 360.0, 30.0)),
            picker_dip: std::array::from_fn(|_| Spring::new(1.0, 420.0, 30.0)),

            menu_origin: Mode::Dock,
            menu_pkg: String::new(),
            menu_label: String::new(),
            menu_items: Vec::new(),
            menu_idx: 0,
            menu_open: Spring::new(0.0, 280.0, 26.5),
            menu_lit: std::array::from_fn(|i| Spring::new(if i == 0 { 1.0 } else { 0.0 }, 360.0, 30.0)),
            menu_dip: std::array::from_fn(|_| Spring::new(1.0, 420.0, 30.0)),

            move_backup_pkgs: Vec::new(),
            move_time: 0.0,

            dock_scroll: Spring::new(0.0, 220.0, 26.0),
            home_scroll: Spring::new(0.0, 190.0, 27.0),
            hidden_scroll: Spring::new(0.0, 220.0, 26.0),
            hidden_open: Spring::new(0.0, 220.0, 27.0),
            cc_open: Spring::new(0.0, 380.0, 34.0),
            dock_tint: Spring::new(0.16, 30.0, 10.0),
            wallpaper_alpha: Spring::new(1.0, 140.0, 22.0),
            aerial_veil: Spring::new(0.0, 120.0, 22.0),
            resume_veil_hold_secs: 0.0,
            ever_rendered_video: false,
            video_render_mode: VIDEO_MODE_STANDARD,
            native_4k_supported: false,
            press_down_mode: None,
            long_pressed: false,
            pending_launch: None,
            video_rendering: false,
            time_text: "12:00".to_string(),
            am_pm_text: String::new(),
            date_text: String::new(),
            glow_mode: 0,
            sounds_enabled: true,
            aerial_interval_min: 5,
            screensaver_delay_sec: 30,
            idle_secs: 0.0,
            screensaver_hide: Spring::new(0.0, 22.0, 9.8),
            aerial_installed: true,
            wallpaper_source: WALLPAPER_AERIAL,
            wallpaper_status: "Aerial Views".to_string(),
            static_pack_count: 1,
            is_system_default: false,
            accessibility_state: ACCESSIBILITY_OFF,
            display_hz: 60,
            onboarding: OnboardingState::new(),
            app_version: String::new(),
            update_state: UPDATE_NONE,
            update_version: String::new(),
            update_subtitle: String::new(),
            update_progress: 0.0,
            pending_tiles: VecDeque::new(),
            pending_wallpaper: None,
            backdrop_staging: Vec::new(),
            backdrop_w: 0,
            backdrop_h: 0,
            backdrop_dirty: false,
            backdrop_defer_secs: 0.0,
            just_woke_ui: false,
            backdrop_filter: BackdropStabilityFilter::new(),
            backdrop_glitch_drops: 0,
            trim_requested: false,
        }
    }

    fn cc_items(&self) -> Vec<ControlCenterItem> {
        let mut items = Vec::with_capacity(CC_MAX_ITEMS);
        if self.update_state != UPDATE_NONE {
            items.push(ControlCenterItem::Update);
        }
        items.extend_from_slice(&[
            ControlCenterItem::WallpaperMenu,
            ControlCenterItem::FocusStyle,
            ControlCenterItem::Sounds,
            ControlCenterItem::HiddenApps,
            ControlCenterItem::DefaultLauncher,
            ControlCenterItem::AccessibilityHome,
            ControlCenterItem::TvSettings,
        ]);
        items
    }

    fn cc_sub_items(&self) -> Vec<WallpaperSubItem> {
        if self.wallpaper_source == WALLPAPER_AERIAL && !self.aerial_installed {
            vec![WallpaperSubItem::Source, WallpaperSubItem::InstallAerialViews]
        } else if self.wallpaper_source == WALLPAPER_AERIAL && self.native_4k_supported {
            vec![
                WallpaperSubItem::Source,
                WallpaperSubItem::VideoMode,
                WallpaperSubItem::NextWallpaper,
                WallpaperSubItem::Rotation,
                WallpaperSubItem::Screensaver,
                WallpaperSubItem::OpenAerialViews,
            ]
        } else if self.wallpaper_source == WALLPAPER_AERIAL {
            vec![
                WallpaperSubItem::Source,
                WallpaperSubItem::NextWallpaper,
                WallpaperSubItem::Rotation,
                WallpaperSubItem::Screensaver,
                WallpaperSubItem::OpenAerialViews,
            ]
        } else {
            vec![
                WallpaperSubItem::Source,
                WallpaperSubItem::NextWallpaper,
                WallpaperSubItem::Rotation,
                WallpaperSubItem::Screensaver,
            ]
        }
    }

    fn picker_count(&self) -> usize {
        match self.picker_kind {
            PickerKind::WallpaperSource => 2,
            PickerKind::VideoMode => 2,
            PickerKind::Rotation => 4,
            PickerKind::Screensaver => 5,
        }
    }

    fn focus_pan(&self) -> f32 {
        match self.mode {
            Mode::Dock | Mode::MoveDock => {
                let n = self.dock.len();
                if n <= 1 {
                    return 0.0;
                }
                let content_w = n as f32 * TILE_W + (n - 1) as f32 * TILE_GAP_X;
                let dock_w = (content_w + DOCK_PAD_X * 2.0).min(DOCK_MAX_W);
                let dock_x = (CANVAS_W - dock_w) * 0.5;
                let tile_cx = dock_x
                    + DOCK_PAD_X
                    - self.dock_scroll.target
                    + self.dock_idx as f32 * (TILE_W + TILE_GAP_X)
                    + TILE_W * 0.5;
                ((tile_cx / CANVAS_W) * 2.0 - 1.0).clamp(-1.0, 1.0)
            }
            Mode::Grid | Mode::MoveGrid => {
                let col = self.grid_idx % COLS;
                let tile_cx = START_X + col as f32 * (TILE_W + TILE_GAP_X) + TILE_W * 0.5;
                ((tile_cx / CANVAS_W) * 2.0 - 1.0).clamp(-1.0, 1.0)
            }
            Mode::Hidden => {
                let col = self.hidden_idx % COLS;
                let tile_cx = START_X + col as f32 * (TILE_W + TILE_GAP_X) + TILE_W * 0.5;
                ((tile_cx / CANVAS_W) * 2.0 - 1.0).clamp(-1.0, 1.0)
            }
            Mode::ControlCenter => (((CC_X + CC_W * 0.5) / CANVAS_W) * 2.0 - 1.0).clamp(-1.0, 1.0),
            Mode::ControlCenterPicker => {
                (((CC_X - 14.0 - POP_W * 0.5) / CANVAS_W) * 2.0 - 1.0).clamp(-1.0, 1.0)
            }
            Mode::ContextMenu => 0.0,
            Mode::Onboarding => self.onboarding.focus_pan(),
            Mode::Screensaver => 0.0,
        }
    }

    fn underlying_surface(&self) -> Mode {
        match self.mode {
            Mode::ControlCenter | Mode::ControlCenterPicker => self.cc_return_mode,
            Mode::ContextMenu => self.menu_origin,
            Mode::MoveDock => Mode::Dock,
            Mode::MoveGrid => Mode::Grid,
            Mode::Screensaver => Mode::Dock,
            other => other,
        }
    }

    fn advance_idle(&mut self, dt: f32) {
        if self.mode == Mode::Dock
            && self.screensaver_delay_sec > 0
            && self.press_down_mode.is_none()
            && !self.dock.is_empty()
        {
            self.idle_secs += dt;
            if self.idle_secs >= self.screensaver_delay_sec as f32 {
                self.idle_secs = 0.0;
                self.mode = Mode::Screensaver;
                self.update_focus_targets();
            }
        } else {
            self.idle_secs = 0.0;
        }
    }

    fn update_focus_targets(&mut self) {
        let base = self.underlying_surface();
        self.hidden_open.target = if base == Mode::Hidden { 1.0 } else { 0.0 };
        let in_cc = matches!(self.mode, Mode::ControlCenter | Mode::ControlCenterPicker);
        self.cc_open.target = if in_cc { 1.0 } else { 0.0 };
        self.cc_subpage_anim.target = if self.cc_page == ControlCenterPage::Wallpaper { 1.0 } else { 0.0 };
        if self.mode == Mode::ControlCenterPicker {
            self.picker_open.stiffness = 340.0;
            self.picker_open.damping = 28.5;
            self.picker_open.target = 1.0;
        } else {
            self.picker_open.stiffness = 420.0;
            self.picker_open.damping = 40.0;
            self.picker_open.target = 0.0;
        }
        if self.mode == Mode::ContextMenu {
            self.menu_open.stiffness = 280.0;
            self.menu_open.damping = 26.5;
            self.menu_open.target = 1.0;
        } else {
            self.menu_open.stiffness = 380.0;
            self.menu_open.damping = 38.0;
            self.menu_open.target = 0.0;
        }
        if self.mode == Mode::Screensaver {
            self.screensaver_hide.stiffness = 22.0;
            self.screensaver_hide.damping = 9.8;
            self.screensaver_hide.target = 1.0;
        } else {
            self.screensaver_hide.stiffness = 210.0;
            self.screensaver_hide.damping = 29.5;
            self.screensaver_hide.target = 0.0;
        }

        let dock_focused = self.mode == Mode::Dock || self.mode == Mode::MoveDock;
        let grid_focused = self.mode == Mode::Grid || self.mode == Mode::MoveGrid;
        let hidden_focused = self.mode == Mode::Hidden;

        for (i, t) in self.dock.iter_mut().enumerate() {
            t.lit.target = if dock_focused && i == self.dock_idx { 1.0 } else { 0.0 };
        }
        for (i, t) in self.grid.iter_mut().enumerate() {
            t.lit.target = if grid_focused && i == self.grid_idx { 1.0 } else { 0.0 };
        }
        for (i, t) in self.hidden.iter_mut().enumerate() {
            t.lit.target = if hidden_focused && i == self.hidden_idx { 1.0 } else { 0.0 };
        }
        let cc_count = self.cc_items().len();
        self.cc_idx = self.cc_idx.min(cc_count.saturating_sub(1));
        for i in 0..CC_MAX_ITEMS {
            self.cc_lit[i].target = if self.mode == Mode::ControlCenter && self.cc_page == ControlCenterPage::Main && i == self.cc_idx {
                1.0
            } else {
                0.0
            };
        }
        let sub_count = self.cc_sub_items().len();
        self.cc_sub_idx = self.cc_sub_idx.min(sub_count.saturating_sub(1));
        for i in 0..CC_SUB_MAX_ITEMS {
            self.cc_sub_lit[i].target = if in_cc && self.cc_page == ControlCenterPage::Wallpaper && i == self.cc_sub_idx {
                1.0
            } else {
                0.0
            };
        }
        let p_count = self.picker_count();
        self.picker_idx = self.picker_idx.min(p_count.saturating_sub(1));
        for i in 0..PICKER_MAX_ITEMS {
            self.picker_lit[i].target = if self.mode == Mode::ControlCenterPicker && i == self.picker_idx {
                1.0
            } else {
                0.0
            };
        }
        for i in 0..MENU_MAX_ITEMS {
            self.menu_lit[i].target = if self.mode == Mode::ContextMenu && i == self.menu_idx { 1.0 } else { 0.0 };
        }
        self.onboarding.update_targets(self.mode == Mode::Onboarding);
        self.update_scroll_targets();
    }

    fn update_scroll_targets(&mut self) {
        if !self.dock.is_empty() {
            let content_w = self.dock.len() as f32 * TILE_W
                + (self.dock.len().saturating_sub(1)) as f32 * TILE_GAP_X;
            let visible_w = (DOCK_MAX_W - DOCK_PAD_X * 2.0).max(TILE_W);
            let max_scroll = (content_w - visible_w).max(0.0);
            if max_scroll <= 0.1 {
                self.dock_scroll.target = 0.0;
            } else {
                let tile_left = self.dock_idx as f32 * (TILE_W + TILE_GAP_X);
                let tile_right = tile_left + TILE_W;
                let margin = 12.0;
                let mut target = self.dock_scroll.target;
                if tile_left - margin < target {
                    target = tile_left - margin;
                } else if tile_right + margin > target + visible_w {
                    target = tile_right + margin - visible_w;
                }
                self.dock_scroll.target = target.clamp(0.0, max_scroll);
            }
        } else {
            self.dock_scroll.target = 0.0;
        }

        // Unified tvOS 27 vertical canvas: Dock rests at y=390 (scroll=0), glides to y=28 (scroll=362) on Row 0,
        // keeps Dock + 3 Grid rows on screen, then scrolls Dock off top for Row 3+.
        let base = self.underlying_surface();
        if base == Mode::Grid && !self.grid.is_empty() {
            let rows = (self.grid.len() + COLS - 1) / COLS;
            let row = self.grid_idx / COLS;
            let last_row_bot = ROW1_BASE_Y + (rows - 1) as f32 * GRID_ROW_PITCH + TILE_H + 46.0;
            let max_scroll = (last_row_bot - CANVAS_H).max(DOCK_SCROLL_DIST);
            if row == 0 {
                self.home_scroll.target = DOCK_SCROLL_DIST;
            } else {
                let item_top = ROW1_BASE_Y + row as f32 * GRID_ROW_PITCH;
                let item_bot = item_top + TILE_H + 46.0;
                let mut target = self.home_scroll.target.clamp(DOCK_SCROLL_DIST, max_scroll);
                if item_top - 54.0 < target {
                    target = item_top - 54.0;
                } else if item_bot > target + CANVAS_H {
                    target = item_bot - CANVAS_H;
                }
                self.home_scroll.target = target.clamp(DOCK_SCROLL_DIST, max_scroll);
            }
        } else {
            self.home_scroll.target = 0.0;
        }

        Self::update_grid_scroll(&self.hidden, self.hidden_idx, HIDDEN_TOP, HIDDEN_ROW_PITCH, &mut self.hidden_scroll);
    }

    fn update_grid_scroll(list: &[TileState], idx: usize, top: f32, pitch: f32, scroll: &mut Spring) {
        if list.is_empty() {
            scroll.target = 0.0;
            return;
        }
        let rows = (list.len() + COLS - 1) / COLS;
        let row = idx / COLS;
        let content_h = rows as f32 * pitch;
        let visible_h = CANVAS_H - top - 16.0;
        let max_scroll = (content_h - visible_h).max(0.0);
        let item_top = row as f32 * pitch;
        let item_bot = item_top + TILE_H + 34.0;
        let mut target = scroll.target;
        if item_top - 10.0 < target {
            target = item_top - 10.0;
        } else if item_bot > target + visible_h {
            target = item_bot - visible_h;
        }
        scroll.target = target.clamp(0.0, max_scroll);
    }

    fn open_context_menu(&mut self) -> bool {
        let origin = self.mode;
        let (pkg, label, items) = match origin {
            Mode::Dock => {
                let Some(t) = self.dock.get(self.dock_idx) else { return false };
                (
                    t.package_name.clone(),
                    t.label.clone(),
                    vec![
                        MenuAction::Move,
                        MenuAction::RemoveFromDock,
                        MenuAction::AppInfo,
                        MenuAction::Uninstall,
                    ],
                )
            }
            Mode::Grid => {
                let Some(t) = self.grid.get(self.grid_idx) else { return false };
                (
                    t.package_name.clone(),
                    t.label.clone(),
                    vec![
                        MenuAction::AddToDock,
                        MenuAction::Move,
                        MenuAction::HideApp,
                        MenuAction::AppInfo,
                        MenuAction::Uninstall,
                    ],
                )
            }
            Mode::Hidden => {
                let Some(t) = self.hidden.get(self.hidden_idx) else { return false };
                (
                    t.package_name.clone(),
                    t.label.clone(),
                    vec![
                        MenuAction::UnhideApp,
                        MenuAction::AppInfo,
                        MenuAction::Uninstall,
                    ],
                )
            }
            _ => return false,
        };
        self.menu_origin = origin;
        self.menu_pkg = pkg;
        self.menu_label = label;
        self.menu_items = items;
        self.menu_idx = 0;
        for i in 0..MENU_MAX_ITEMS {
            self.menu_lit[i].snap(if i == 0 { 1.0 } else { 0.0 });
            self.menu_dip[i].snap(1.0);
        }
        if self.menu_open.value < 0.01 {
            self.menu_open.snap(0.0);
            self.menu_open.velocity = 1.2;
        }
        self.mode = Mode::ContextMenu;
        self.update_focus_targets();
        true
    }

    fn restore_order(list: &mut Vec<TileState>, backup_pkgs: &[String]) {
        let mut rebuilt = Vec::with_capacity(list.len());
        for pkg in backup_pkgs {
            if let Some(pos) = list.iter().position(|t| &t.package_name == pkg) {
                rebuilt.push(list.remove(pos));
            }
        }
        rebuilt.append(list);
        *list = rebuilt;
    }

    fn execute_menu_action(&mut self, action: MenuAction) -> i32 {
        let origin = self.menu_origin;
        let pkg = self.menu_pkg.clone();
        match action {
            MenuAction::Move => {
                self.move_time = 0.0;
                match origin {
                    Mode::Dock => {
                        self.move_backup_pkgs = self.dock.iter().map(|t| t.package_name.clone()).collect();
                        self.mode = Mode::MoveDock;
                    }
                    _ => {
                        self.move_backup_pkgs = self.grid.iter().map(|t| t.package_name.clone()).collect();
                        self.mode = Mode::MoveGrid;
                    }
                }
                self.update_focus_targets();
                KEY_CLICK
            }
            MenuAction::RemoveFromDock => {
                if let Some(pos) = self.dock.iter().position(|t| t.package_name == pkg) {
                    let mut tile = self.dock.remove(pos);
                    tile.lit.snap(0.0);
                    tile.dip.snap(1.0);
                    self.grid.insert(0, tile);
                    if self.dock.is_empty() {
                        self.mode = Mode::Grid;
                        self.grid_idx = 0;
                    } else {
                        self.dock_idx = pos.min(self.dock.len() - 1);
                        self.mode = Mode::Dock;
                    }
                    self.update_focus_targets();
                    KEY_STATE_CHANGED
                } else {
                    self.mode = origin;
                    self.update_focus_targets();
                    KEY_CLICK
                }
            }
            MenuAction::AddToDock => {
                if let Some(pos) = self.grid.iter().position(|t| t.package_name == pkg) {
                    let mut tile = self.grid.remove(pos);
                    tile.lit.snap(0.0);
                    tile.dip.snap(1.0);
                    self.dock.push(tile);
                    if self.grid.is_empty() {
                        self.mode = Mode::Dock;
                        self.dock_idx = self.dock.len() - 1;
                    } else {
                        self.grid_idx = pos.min(self.grid.len() - 1);
                        self.mode = Mode::Grid;
                    }
                    self.update_focus_targets();
                    KEY_STATE_CHANGED
                } else {
                    self.mode = origin;
                    self.update_focus_targets();
                    KEY_CLICK
                }
            }
            MenuAction::HideApp => {
                if let Some(pos) = self.grid.iter().position(|t| t.package_name == pkg) {
                    let mut tile = self.grid.remove(pos);
                    tile.lit.snap(0.0);
                    tile.dip.snap(1.0);
                    self.hidden.push(tile);
                    self.hidden.sort_by(|a, b| a.label.to_lowercase().cmp(&b.label.to_lowercase()));
                    if self.grid.is_empty() {
                        self.mode = Mode::Dock;
                    } else {
                        self.grid_idx = pos.min(self.grid.len() - 1);
                        self.mode = Mode::Grid;
                    }
                    self.update_focus_targets();
                    KEY_STATE_CHANGED
                } else {
                    self.mode = origin;
                    self.update_focus_targets();
                    KEY_CLICK
                }
            }
            MenuAction::UnhideApp => {
                if let Some(pos) = self.hidden.iter().position(|t| t.package_name == pkg) {
                    let mut tile = self.hidden.remove(pos);
                    tile.lit.snap(0.0);
                    tile.dip.snap(1.0);
                    self.grid.push(tile);
                    if self.hidden.is_empty() {
                        self.mode = if self.dock.is_empty() { Mode::Grid } else { Mode::Dock };
                    } else {
                        self.hidden_idx = pos.min(self.hidden.len() - 1);
                        self.mode = Mode::Hidden;
                    }
                    self.update_focus_targets();
                    KEY_STATE_CHANGED
                } else {
                    self.mode = origin;
                    self.update_focus_targets();
                    KEY_CLICK
                }
            }
            MenuAction::AppInfo => {
                self.pending_launch = Some(pkg);
                self.mode = origin;
                self.update_focus_targets();
                KEY_APP_INFO
            }
            MenuAction::Uninstall => {
                self.pending_launch = Some(pkg);
                self.mode = origin;
                self.update_focus_targets();
                KEY_UNINSTALL_APP
            }
        }
    }
}

pub struct Engine {
    state: Mutex<SharedState>,
    renderer: Mutex<Option<Renderer>>,
    last_frame_ns: Mutex<u64>,
    telemetry: Mutex<Telemetry>,
}

struct Telemetry {
    window_start_ns: u64,
    frame_times_ms: Vec<f32>,
    cpu_times_ms: Vec<f32>,
}

impl Engine {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(SharedState::new()),
            renderer: Mutex::new(None),
            last_frame_ns: Mutex::new(0),
            telemetry: Mutex::new(Telemetry {
                window_start_ns: 0,
                frame_times_ms: Vec::with_capacity(720),
                cpu_times_ms: Vec::with_capacity(720),
            }),
        }
    }

    pub fn set_fonts(&self, medium: &[u8], semibold: &[u8]) {
        match FontPack::from_bytes(medium, semibold) {
            Ok(pack) => {
                if let Ok(mut s) = self.state.lock() {
                    s.fonts = Some(pack);
                }
                info!("Loaded Inter font pack (medium/semibold)");
            }
            Err(e) => log::error!("Failed to load fonts: {e}"),
        }
    }

    pub fn set_prefs(
        &self,
        glow_mode: i32,
        sounds_enabled: bool,
        aerial_interval_min: i32,
        screensaver_delay_sec: i32,
    ) {
        if let Ok(mut s) = self.state.lock() {
            s.glow_mode = glow_mode.clamp(0, 2);
            s.sounds_enabled = sounds_enabled;
            s.aerial_interval_min = aerial_interval_min;
            s.screensaver_delay_sec = normalize_screensaver_delay(screensaver_delay_sec);
            s.idle_secs = 0.0;
        }
    }

    pub fn set_aerial_installed(&self, installed: bool) {
        if let Ok(mut s) = self.state.lock() {
            let prev_installed = s.aerial_installed;
            let prev_sub_item = s.cc_sub_items().get(s.cc_sub_idx).copied();
            s.aerial_installed = installed;
            if !installed && s.wallpaper_source == WALLPAPER_AERIAL {
                s.video_rendering = false;
                s.ever_rendered_video = false;
                s.resume_veil_hold_secs = 0.0;
                s.aerial_veil.snap(0.0);
                s.backdrop_w = 0;
                s.backdrop_dirty = false;
                s.wallpaper_alpha.target = 1.0;
            }
            if prev_installed != installed {
                if !installed
                    && s.wallpaper_source == WALLPAPER_AERIAL
                    && s.mode == Mode::ControlCenterPicker
                    && matches!(
                        s.picker_kind,
                        PickerKind::VideoMode | PickerKind::Rotation | PickerKind::Screensaver
                    )
                {
                    s.mode = Mode::ControlCenter;
                }
                let new_sub_items = s.cc_sub_items();
                if s.cc_page == ControlCenterPage::Wallpaper {
                    s.cc_sub_idx = prev_sub_item
                        .and_then(|prev| new_sub_items.iter().position(|&it| it == prev))
                        .unwrap_or(0);
                } else {
                    s.cc_sub_idx = s.cc_sub_idx.min(new_sub_items.len().saturating_sub(1));
                }
                let in_onb = s.mode == Mode::Onboarding;
                let wp_src = s.wallpaper_source;
                s.onboarding.sync_wallpaper_flags(in_onb, wp_src, installed);
                s.update_focus_targets();
            }
        }
    }

    pub fn set_onboarding_active(&self, active: bool) {
        if let Ok(mut s) = self.state.lock() {
            if active {
                s.mode = Mode::Onboarding;
                s.idle_secs = 0.0;
                let is_sys = s.is_system_default;
                let is_acc = s.accessibility_state == ACCESSIBILITY_ACTIVE;
                s.onboarding.activate(is_sys, is_acc);
                s.just_woke_ui = true;
                s.update_focus_targets();
            } else if s.mode == Mode::Onboarding {
                s.mode = if s.dock.is_empty() && !s.grid.is_empty() {
                    Mode::Grid
                } else {
                    Mode::Dock
                };
                s.onboarding.open.snap(0.0);
                s.just_woke_ui = true;
                s.update_focus_targets();
            }
        }
    }

    pub fn set_device_status(
        &self,
        is_system_default: bool,
        accessibility_state: i32,
        display_hz: i32,
    ) {
        if let Ok(mut s) = self.state.lock() {
            s.is_system_default = is_system_default;
            s.accessibility_state = accessibility_state;
            s.display_hz = display_hz.max(30);
            if s.mode == Mode::Onboarding {
                s.onboarding.sync_device_status(
                    true,
                    is_system_default,
                    accessibility_state == ACCESSIBILITY_ACTIVE,
                );
                s.update_focus_targets();
            }
        }
    }

    pub fn set_app_version(&self, version_name: String) {
        if let Ok(mut s) = self.state.lock() {
            s.app_version = version_name;
        }
    }

    pub fn set_update_status(&self, state: i32, version_name: String, subtitle: String, progress: f32) {
        if let Ok(mut s) = self.state.lock() {
            let prev_had_update = s.update_state != UPDATE_NONE;
            let new_has_update = state != UPDATE_NONE;
            let prev_focused_item = s.cc_items().get(s.cc_idx).copied();

            s.update_state = state;
            s.update_version = version_name;
            s.update_subtitle = subtitle;
            s.update_progress = progress.clamp(0.0, 1.0);

            let new_items = s.cc_items();
            if s.mode == Mode::ControlCenter {
                if let Some(prev_item) = prev_focused_item {
                    s.cc_idx = new_items.iter().position(|&it| it == prev_item).unwrap_or(0);
                } else {
                    s.cc_idx = 0;
                }
            } else if !prev_had_update && new_has_update {
                s.cc_idx = 0;
            } else {
                s.cc_idx = s.cc_idx.min(new_items.len().saturating_sub(1));
            }
            s.update_focus_targets();
        }
    }

    pub fn get_aerial_interval_min(&self) -> i32 {
        self.state.lock().map(|s| s.aerial_interval_min).unwrap_or(5)
    }

    pub fn get_screensaver_delay_sec(&self) -> i32 {
        self.state.lock().map(|s| s.screensaver_delay_sec).unwrap_or(30)
    }

    pub fn get_focus_pan(&self) -> f32 {
        self.state.lock().map(|s| s.focus_pan()).unwrap_or(0.0)
    }

    pub fn is_video_active(&self) -> bool {
        self.state
            .lock()
            .map(|s| {
                if s.wallpaper_source == WALLPAPER_STATIC {
                    return false;
                }
                let base = s.underlying_surface();
                base != Mode::Grid && base != Mode::Hidden
            })
            .unwrap_or(true)
    }

    pub fn export_state(&self) -> [String; 3] {
        let Ok(s) = self.state.lock() else {
            return [String::new(), String::new(), String::new()];
        };
        let join = |list: &[TileState]| -> String {
            list.iter().map(|t| t.package_name.as_str()).collect::<Vec<_>>().join("\n")
        };
        [join(&s.dock), join(&s.grid), join(&s.hidden)]
    }

    pub fn surface_created(&self) -> bool {
        let ok = if let Ok(mut old) = self.renderer.lock() {
            *old = None;
            match unsafe { Renderer::new(CANVAS_W, CANVAS_H) } {
                Ok(r) => {
                    *old = Some(r);
                    true
                }
                Err(e) => {
                    log::error!("Renderer init failed: {e}");
                    false
                }
            }
        } else {
            false
        };
        if let Ok(mut s) = self.state.lock() {
            s.backdrop_filter.reset();
            // A new context cannot display a texture from the old decoder surface.
            s.video_rendering = false;
            s.wallpaper_alpha.snap(1.0);
            s.resume_veil_hold_secs = 0.0;
            s.aerial_veil.snap(0.0);
            s.backdrop_dirty = s.backdrop_w > 0 && !s.backdrop_staging.is_empty();
        }
        if let Ok(mut last) = self.last_frame_ns.lock() {
            *last = 0;
        }
        ok
    }

    pub fn is_legacy_gpu(&self) -> bool {
        self.renderer
            .lock()
            .ok()
            .and_then(|r| r.as_ref().map(|ren| ren.gpu_profile.tier == crate::renderer::GpuTier::Legacy))
            .unwrap_or(false)
    }

    pub fn max_texture_size(&self) -> i32 {
        self.renderer
            .lock()
            .ok()
            .and_then(|r| r.as_ref().map(|ren| ren.gpu_profile.max_texture_size as i32))
            .unwrap_or(2048)
    }

    pub fn supports_hardware_buffer_backdrop(&self) -> bool {
        self.renderer
            .lock()
            .ok()
            .and_then(|r| r.as_ref().map(|ren| ren.hardware_buffer_backdrop_supported))
            .unwrap_or(false)
    }

    pub fn needs_backdrop_sample(&self) -> bool {
        self.state
            .lock()
            .map(|s| {
                s.video_render_mode == VIDEO_MODE_NATIVE_4K
                    && s.wallpaper_source == WALLPAPER_AERIAL
                    && s.aerial_installed
                    && !(s.mode == Mode::Screensaver && s.screensaver_hide.value >= 0.99)
                    && (s.home_scroll.value / DOCK_SCROLL_DIST) < 0.995
                    && s.hidden_open.value < 0.995
            })
            .unwrap_or(false)
    }

    pub fn surface_changed(&self, width: u32, height: u32) {
        if let Ok(mut r_guard) = self.renderer.lock() {
            if let Some(r) = r_guard.as_mut() {
                unsafe { r.set_viewport(width, height) };
            }
        }
    }

    pub fn set_apps(
        &self,
        dock_pkgs: Vec<String>,
        dock_labels: Vec<String>,
        grid_pkgs: Vec<String>,
        grid_labels: Vec<String>,
        hidden_pkgs: Vec<String>,
        hidden_labels: Vec<String>,
    ) {
        if let Ok(mut s) = self.state.lock() {
            let prev_dock_pkg = s.dock.get(s.dock_idx).map(|t| t.package_name.clone());
            let prev_grid_pkg = s.grid.get(s.grid_idx).map(|t| t.package_name.clone());
            let prev_hidden_pkg = s.hidden.get(s.hidden_idx).map(|t| t.package_name.clone());

            let prev_meta = |pkg: &str, a: &[TileState], b: &[TileState], c: &[TileState]| {
                a.iter()
                    .chain(b.iter())
                    .chain(c.iter())
                    .find(|t| t.package_name == pkg)
                    .map(|t| (t.accent, t.fill, t.has_image))
            };

            let build_list = |pkgs: Vec<String>, labels: Vec<String>, old_d: &[TileState], old_g: &[TileState], old_h: &[TileState]| -> Vec<TileState> {
                pkgs.into_iter()
                    .zip(labels)
                    .map(|(pkg, label)| {
                        let mut t = TileState::new(pkg.clone(), label);
                        if let Some((accent, fill, has_img)) = prev_meta(&pkg, old_d, old_g, old_h) {
                            t.accent = accent;
                            t.fill = fill;
                            t.has_image = has_img;
                        }
                        t
                    })
                    .collect()
            };

            let new_dock = build_list(dock_pkgs, dock_labels, &s.dock, &s.grid, &s.hidden);
            let new_grid = build_list(grid_pkgs, grid_labels, &s.dock, &s.grid, &s.hidden);
            let new_hidden = build_list(hidden_pkgs, hidden_labels, &s.dock, &s.grid, &s.hidden);

            let dock_len = new_dock.len();
            let grid_len = new_grid.len();
            let hidden_len = new_hidden.len();
            s.dock = new_dock;
            s.grid = new_grid;
            s.hidden = new_hidden;

            s.dock_idx = prev_dock_pkg
                .and_then(|pkg| s.dock.iter().position(|t| t.package_name == pkg))
                .unwrap_or(0);
            s.grid_idx = prev_grid_pkg
                .and_then(|pkg| s.grid.iter().position(|t| t.package_name == pkg))
                .unwrap_or(0);
            s.hidden_idx = prev_hidden_pkg
                .and_then(|pkg| s.hidden.iter().position(|t| t.package_name == pkg))
                .unwrap_or(0);

            if dock_len == 0 && !s.grid.is_empty() && matches!(s.mode, Mode::Dock | Mode::Screensaver) {
                s.mode = Mode::Grid;
            }
            if hidden_len == 0 && s.mode == Mode::Hidden {
                s.mode = if dock_len > 0 { Mode::Dock } else { Mode::Grid };
            }
            s.update_focus_targets();
            if s.mode == Mode::Dock {
                let idx = s.dock_idx;
                if let Some(t) = s.dock.get_mut(idx) {
                    t.lit.snap(1.0);
                }
            }
            s.just_woke_ui = true;
            info!("Apps synced: dock={dock_len}, grid={grid_len}, hidden={hidden_len}");
        }
    }

    pub fn submit_tile_image(
        &self,
        pkg: String,
        rgba: Vec<u8>,
        width: u32,
        height: u32,
        fill: bool,
        accent_argb: i32,
    ) {
        if let Ok(mut s) = self.state.lock() {
            let accent = argb_to_rgb(accent_argb);
            let SharedState { dock, grid, hidden, .. } = &mut *s;
            for t in dock.iter_mut().chain(grid.iter_mut()).chain(hidden.iter_mut()) {
                if t.package_name == pkg {
                    t.accent = accent;
                    t.fill = fill;
                    t.has_image = true;
                }
            }
            if let Some(pos) = s.pending_tiles.iter().position(|p| p.package_name == pkg) {
                s.pending_tiles[pos] = PendingImage {
                    package_name: pkg,
                    rgba,
                    width,
                    height,
                };
            } else {
                s.pending_tiles.push_back(PendingImage {
                    package_name: pkg,
                    rgba,
                    width,
                    height,
                });
            }
        }
    }

    pub fn set_wallpaper_mode(&self, source_mode: i32, status_text: String, static_pack_count: i32) {
        let mut r_guard = self.renderer.lock().ok();
        if let Ok(mut s) = self.state.lock() {
            let new_mode = if source_mode == WALLPAPER_STATIC {
                WALLPAPER_STATIC
            } else {
                WALLPAPER_AERIAL
            };
            let mode_changed = s.wallpaper_source != new_mode;
            s.wallpaper_source = new_mode;
            s.wallpaper_status = status_text;
            s.static_pack_count = static_pack_count.max(1);
            if new_mode == WALLPAPER_STATIC {
                s.video_rendering = false;
                s.ever_rendered_video = false;
                s.resume_veil_hold_secs = 0.0;
                s.aerial_veil.snap(0.0);
                s.backdrop_w = 0;
                s.backdrop_dirty = false;
                s.wallpaper_alpha.target = 1.0;
                if mode_changed {
                    s.wallpaper_alpha.snap(1.0);
                }
                if let Some(ren) = r_guard.as_mut().and_then(|g| g.as_mut()) {
                    ren.clear_last_video_frame();
                }
            } else if mode_changed {
                s.ever_rendered_video = false;
                s.resume_veil_hold_secs = 0.0;
                s.aerial_veil.snap(0.0);
                s.backdrop_w = 0;
                s.backdrop_dirty = false;
                s.wallpaper_alpha.snap(1.0);
            }
            if mode_changed {
                s.backdrop_filter.reset();
                if s.mode == Mode::ControlCenterPicker
                    && ((new_mode == WALLPAPER_STATIC && s.picker_kind == PickerKind::VideoMode)
                        || (new_mode == WALLPAPER_AERIAL
                            && !s.aerial_installed
                            && matches!(
                                s.picker_kind,
                                PickerKind::VideoMode
                                    | PickerKind::Rotation
                                    | PickerKind::Screensaver
                            )))
                {
                    s.mode = Mode::ControlCenter;
                }
                if s.cc_page == ControlCenterPage::Wallpaper {
                    s.cc_sub_idx = if new_mode == WALLPAPER_AERIAL && !s.aerial_installed {
                        1
                    } else {
                        0
                    };
                } else {
                    let sub_count = s.cc_sub_items().len();
                    s.cc_sub_idx = s.cc_sub_idx.min(sub_count.saturating_sub(1));
                }
                let in_onb = s.mode == Mode::Onboarding;
                let aerial_inst = s.aerial_installed;
                s.onboarding.sync_wallpaper_flags(in_onb, new_mode, aerial_inst);
                s.just_woke_ui = true;
                s.update_focus_targets();
            }
        }
    }

    pub fn submit_static_wallpaper(&self, rgba: Vec<u8>, width: u32, height: u32, crossfade: bool) {
        let (tint, _) = compute_dock_tint_and_clock_shade(&rgba, width, height);
        if let Ok(mut s) = self.state.lock() {
            let is_static = s.wallpaper_source == WALLPAPER_STATIC;
            s.pending_wallpaper = Some(PendingWallpaper {
                rgba,
                width,
                height,
                crossfade: crossfade && is_static,
            });
            if is_static || !s.video_rendering {
                s.dock_tint.target = tint;
            }
        }
    }

    pub fn set_video_render_mode(&self, mode: i32, supported: bool) {
        let mut r_guard = self.renderer.lock().ok();
        if let Ok(mut s) = self.state.lock() {
            let prev_mode = s.video_render_mode;
            let prev_sub_item = s.cc_sub_items().get(s.cc_sub_idx).copied();
            s.native_4k_supported = supported;
            let clean = if supported && mode == VIDEO_MODE_NATIVE_4K {
                VIDEO_MODE_NATIVE_4K
            } else {
                VIDEO_MODE_STANDARD
            };
            s.video_render_mode = clean;
            if clean != prev_mode {
                s.video_rendering = false;
                s.ever_rendered_video = false;
                s.resume_veil_hold_secs = 0.0;
                s.aerial_veil.snap(0.0);
                s.backdrop_filter.reset();
                if let Some(ren) = r_guard.as_mut().and_then(|g| g.as_mut()) {
                    ren.reset_video_sample_timer();
                    ren.clear_last_video_frame();
                }
                if s.wallpaper_source == WALLPAPER_AERIAL {
                    s.wallpaper_alpha.snap(1.0);
                }
            }
            s.just_woke_ui = true;
            if !supported && s.mode == Mode::ControlCenterPicker && s.picker_kind == PickerKind::VideoMode {
                s.mode = Mode::ControlCenter;
            }
            let new_sub_items = s.cc_sub_items();
            if s.cc_page == ControlCenterPage::Wallpaper {
                s.cc_sub_idx = prev_sub_item
                    .and_then(|prev| new_sub_items.iter().position(|&it| it == prev))
                    .unwrap_or(0);
            } else {
                s.cc_sub_idx = s.cc_sub_idx.min(new_sub_items.len().saturating_sub(1));
            }
            s.update_focus_targets();
        }
    }

    pub fn set_external_video_rendering(&self, rendering: bool) {
        let mut r_guard = if rendering {
            None
        } else {
            self.renderer.lock().ok()
        };
        if let Ok(mut s) = self.state.lock() {
            if s.wallpaper_source != WALLPAPER_AERIAL
                || !s.aerial_installed
                || s.video_render_mode != VIDEO_MODE_NATIVE_4K
            {
                return;
            }
            if rendering {
                s.video_rendering = true;
                s.ever_rendered_video = true;
                s.wallpaper_alpha.target = 0.0;
                if s.resume_veil_hold_secs <= 0.0 {
                    s.aerial_veil.target = 0.0;
                }
                s.just_woke_ui = true;
            } else {
                s.video_rendering = false;
                s.resume_veil_hold_secs = 0.0;
                s.backdrop_filter.reset();
                if let Some(ren) = r_guard.as_mut().and_then(|g| g.as_mut()) {
                    ren.reset_video_sample_timer();
                }
                s.just_woke_ui = true;
                if s.ever_rendered_video {
                    // Hold the last video frame instead of flashing the static startup poster.
                    s.wallpaper_alpha.snap(0.0);
                    s.aerial_veil.snap(1.0);
                } else {
                    s.aerial_veil.snap(0.0);
                    s.wallpaper_alpha.snap(1.0);
                }
            }
        }
    }

    #[cfg(test)]
    pub fn submit_backdrop_slice(&self, rgba: &[u8], width: u32, height: u32) -> bool {
        let Some(needed) = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
        else {
            return false;
        };
        if width == 0 || height == 0 || rgba.len() < needed {
            return false;
        }
        let slice = &rgba[..needed];
        if let Ok(s) = self.state.lock() {
            if s.wallpaper_source == WALLPAPER_STATIC {
                return false;
            }
        }
        let (full_luma, dock_luma) = compute_frame_luma_summary(slice, width, height);
        let (tint, _) = compute_dock_tint_and_clock_shade(slice, width, height);
        if let Ok(mut s) = self.state.lock() {
            if s.wallpaper_source == WALLPAPER_STATIC {
                return false;
            }
            match s.backdrop_filter.evaluate(full_luma, dock_luma) {
                BackdropFilterDecision::HoldCandidate => return false,
                BackdropFilterDecision::AcceptAfterRejectedGlitch => {
                    s.backdrop_glitch_drops = s.backdrop_glitch_drops.saturating_add(1);
                    info!(
                        "Filtered single-frame backdrop brightness glitch (total={})",
                        s.backdrop_glitch_drops
                    );
                }
                BackdropFilterDecision::Accept => {}
            }
            if s.backdrop_staging.len() != slice.len() {
                s.backdrop_staging.resize(slice.len(), 0);
            }
            s.backdrop_staging.copy_from_slice(slice);
            s.backdrop_w = width;
            s.backdrop_h = height;
            s.backdrop_dirty = true;
            s.dock_tint.target = tint;
            true
        } else {
            false
        }
    }

    fn effective_backdrop_defer_secs(&self, s: &SharedState, now_ns: u64) -> f32 {
        if s.backdrop_defer_secs <= 0.0 {
            return 0.0;
        }
        let elapsed = self
            .last_frame_ns
            .lock()
            .ok()
            .map(|last| {
                if *last == 0 || now_ns <= *last {
                    0.0
                } else {
                    ((now_ns - *last) as f64 / 1_000_000_000.0).clamp(0.0, 300.0) as f32
                }
            })
            .unwrap_or(0.0);
        (s.backdrop_defer_secs - elapsed).max(0.0)
    }

    pub fn video_frame(&self, texture: u32, transform: [f32; 16], now: u64) {
        let Ok(mut guard) = self.renderer.lock() else { return };
        let Some(r) = guard.as_mut() else { return };
        let (skip_sample, need_heavy) = {
            let Ok(mut s) = self.state.lock() else { return };
            if s.wallpaper_source != WALLPAPER_AERIAL
                || !s.aerial_installed
                || s.video_render_mode == VIDEO_MODE_NATIVE_4K
            {
                return;
            }
            if !unsafe { r.set_video_texture(texture, transform) } {
                return;
            }
            if !s.video_rendering {
                info!("Aerial texture ready on launcher GL surface");
                s.video_rendering = true;
                s.wallpaper_alpha.snap(0.0);
            }
            let skip = (s.mode == Mode::Screensaver && s.screensaver_hide.value >= 0.99)
                || (r.has_backdrop && self.effective_backdrop_defer_secs(&s, now) > 0.0);
            let heavy = (s.home_scroll.value / DOCK_SCROLL_DIST).clamp(0.0, 1.0) > 0.005
                || s.hidden_open.value > 0.005;
            (skip, heavy)
        };
        if skip_sample {
            return;
        }
        if let Some((sample, w, h)) = unsafe { r.prepare_video_backdrop_sample(now, false, false) } {
            let (full_luma, dock_luma) = compute_frame_luma_summary(sample, w, h);
            let (tint, _clock_shade) = compute_dock_tint_and_clock_shade(sample, w, h);
            let accept = {
                let Ok(mut s) = self.state.lock() else { return };
                if s.wallpaper_source != WALLPAPER_AERIAL {
                    return;
                }
                match s.backdrop_filter.evaluate(full_luma, dock_luma) {
                    BackdropFilterDecision::HoldCandidate => false,
                    BackdropFilterDecision::AcceptAfterRejectedGlitch => {
                        s.backdrop_glitch_drops = s.backdrop_glitch_drops.saturating_add(1);
                        info!(
                            "Filtered single-frame backdrop brightness glitch (total={})",
                            s.backdrop_glitch_drops
                        );
                        s.dock_tint.target = tint;
                        true
                    }
                    BackdropFilterDecision::Accept => {
                        s.dock_tint.target = tint;
                        true
                    }
                }
            };
            if accept {
                unsafe {
                    r.commit_video_backdrop_blur(need_heavy);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn hardware_buffer_backdrop(
        &self,
        env_ptr: *mut c_void,
        hb_obj: *mut c_void,
        crop_left: i32,
        crop_top: i32,
        crop_right: i32,
        crop_bottom: i32,
        buf_w: i32,
        buf_h: i32,
        now_ns: u64,
        force_immediate: bool,
    ) -> bool {
        let Ok(mut guard) = self.renderer.lock() else { return false };
        let Some(r) = guard.as_mut() else { return false };
        if !r.hardware_buffer_backdrop_supported {
            return false;
        }
        let need_heavy = {
            let Ok(s) = self.state.lock() else { return false };
            if s.wallpaper_source != WALLPAPER_AERIAL
                || !s.aerial_installed
                || s.video_render_mode != VIDEO_MODE_NATIVE_4K
            {
                return false;
            }
            if (s.mode == Mode::Screensaver && s.screensaver_hide.value >= 0.99)
                || (!force_immediate
                    && r.has_backdrop
                    && self.effective_backdrop_defer_secs(&s, now_ns) > 0.0)
            {
                return false;
            }
            (s.home_scroll.value / DOCK_SCROLL_DIST).clamp(0.0, 1.0) > 0.005
                || s.hidden_open.value > 0.005
        };

        let transform = hardware_buffer_crop_matrix(
            crop_left,
            crop_top,
            crop_right,
            crop_bottom,
            buf_w,
            buf_h,
        );
        let hb_tex = unsafe { r.ensure_hb_video_texture() };
        let bound = match unsafe { BoundHardwareBufferImage::bind(env_ptr, hb_obj, hb_tex) } {
            Ok(img) => img,
            Err(e) => {
                warn!("AHardwareBuffer EGLImage bind failed: {e}");
                return false;
            }
        };
        if !unsafe { r.set_video_texture(hb_tex, transform) } {
            return false;
        }
        let sample_stats = unsafe {
            r.prepare_video_backdrop_sample(now_ns, force_immediate, true)
                .map(|(sample, w, h)| {
                    (
                        compute_frame_luma_summary(sample, w, h),
                        compute_dock_tint_and_clock_shade(sample, w, h),
                    )
                })
        };
        // `glReadPixels` in prepare_video_backdrop_sample synchronized GPU reads; release EGLImage now.
        drop(bound);

        let Some(((full_luma, dock_luma), (tint, _clock_shade))) = sample_stats else {
            return false;
        };
        let accept = {
            let Ok(mut s) = self.state.lock() else { return false };
            if s.wallpaper_source != WALLPAPER_AERIAL
                || !s.aerial_installed
                || s.video_render_mode != VIDEO_MODE_NATIVE_4K
            {
                return false;
            }
            if force_immediate {
                s.backdrop_filter.reset();
            }
            match s.backdrop_filter.evaluate(full_luma, dock_luma) {
                BackdropFilterDecision::HoldCandidate => false,
                BackdropFilterDecision::AcceptAfterRejectedGlitch => {
                    s.backdrop_glitch_drops = s.backdrop_glitch_drops.saturating_add(1);
                    info!(
                        "Filtered single-frame backdrop brightness glitch (total={})",
                        s.backdrop_glitch_drops
                    );
                    s.dock_tint.target = tint;
                    true
                }
                BackdropFilterDecision::Accept => {
                    s.dock_tint.target = tint;
                    true
                }
            }
        };
        if accept {
            unsafe {
                r.commit_video_backdrop_blur(need_heavy);
            }
            true
        } else {
            false
        }
    }

    pub fn set_clock_text(&self, time_text: String, am_pm_text: String, date_text: String) {
        if let Ok(mut s) = self.state.lock() {
            s.time_text = time_text;
            s.am_pm_text = am_pm_text;
            s.date_text = date_text;
        }
    }

    pub fn take_pending_launch(&self) -> Option<String> {
        self.state.lock().ok().and_then(|mut s| s.pending_launch.take())
    }

    pub fn on_home_pressed(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.idle_secs = 0.0;
            s.backdrop_defer_secs = 0.85;
            s.just_woke_ui = true;
            s.press_down_mode = None;
            s.long_pressed = false;
            if s.mode == Mode::Onboarding {
                s.onboarding.release_dips();
                return;
            }
            let mode = s.mode;
            if mode == Mode::MoveDock {
                let SharedState { dock, move_backup_pkgs, .. } = &mut *s;
                SharedState::restore_order(dock, move_backup_pkgs);
            } else if mode == Mode::MoveGrid {
                let SharedState { grid, move_backup_pkgs, .. } = &mut *s;
                SharedState::restore_order(grid, move_backup_pkgs);
            }
            s.mode = if s.dock.is_empty() { Mode::Grid } else { Mode::Dock };
            s.cc_return_mode = s.mode;
            s.cc_page = ControlCenterPage::Main;
            s.cc_subpage_anim.snap(0.0);
            s.picker_open.snap(0.0);
            s.update_focus_targets();
        }
    }

    pub fn on_resume(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.idle_secs = 0.0;
            s.just_woke_ui = true;
            if s.video_render_mode == VIDEO_MODE_NATIVE_4K
                && s.wallpaper_source == WALLPAPER_AERIAL
                && s.aerial_installed
                && s.ever_rendered_video
                && (!s.video_rendering || s.aerial_veil.value > 0.5)
            {
                s.resume_veil_hold_secs = RESUME_VEIL_HOLD_SECS;
                s.wallpaper_alpha.snap(0.0);
                s.aerial_veil.snap(1.0);
            }
            if s.mode == Mode::Screensaver {
                s.mode = if s.dock.is_empty() { Mode::Grid } else { Mode::Dock };
                s.press_down_mode = None;
                s.long_pressed = false;
                s.update_focus_targets();
            }
        }
    }

    pub fn trim_memory(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.trim_requested = true;
        }
    }

    pub fn on_key_event(&self, key_code: i32, action: i32, repeat_count: i32, is_long_press: bool) -> i32 {
        let is_select = key_code == KEYCODE_DPAD_CENTER
            || key_code == KEYCODE_ENTER
            || key_code == KEYCODE_NUMPAD_ENTER;

        let Ok(mut s) = self.state.lock() else {
            return KEY_UNHANDLED;
        };

        if s.mode == Mode::Screensaver {
            if action == ACTION_DOWN {
                return match key_code {
                    KEYCODE_DPAD_RIGHT | KEYCODE_MEDIA_NEXT => {
                        if repeat_count == 0 {
                            KEY_NEXT_AERIAL
                        } else {
                            KEY_HANDLED
                        }
                    }
                    KEYCODE_DPAD_CENTER
                    | KEYCODE_ENTER
                    | KEYCODE_NUMPAD_ENTER
                    | KEYCODE_DPAD_UP
                    | KEYCODE_DPAD_DOWN
                    | KEYCODE_DPAD_LEFT
                    | KEYCODE_BACK
                    | KEYCODE_MENU => {
                        if repeat_count == 0 {
                            s.mode = if s.dock.is_empty() { Mode::Grid } else { Mode::Dock };
                            s.idle_secs = 0.0;
                            s.backdrop_defer_secs = 0.85;
                            s.just_woke_ui = true;
                            s.press_down_mode = None;
                            s.long_pressed = false;
                            s.update_focus_targets();
                            KEY_TICK_SMALL
                        } else {
                            KEY_HANDLED
                        }
                    }
                    _ => KEY_UNHANDLED,
                };
            } else if action == ACTION_UP && is_select {
                s.press_down_mode = None;
                s.long_pressed = false;
                return KEY_HANDLED;
            } else {
                return KEY_UNHANDLED;
            }
        }

        let is_interactive_key = is_select
            || matches!(
                key_code,
                KEYCODE_DPAD_UP
                    | KEYCODE_DPAD_DOWN
                    | KEYCODE_DPAD_LEFT
                    | KEYCODE_DPAD_RIGHT
                    | KEYCODE_BACK
                    | KEYCODE_MENU
                    | KEYCODE_MEDIA_NEXT
            );
        if is_interactive_key && (action == ACTION_DOWN || action == ACTION_UP) {
            s.idle_secs = 0.0;
            s.backdrop_defer_secs = 0.85;
            s.just_woke_ui = true;
        }

        if action == ACTION_DOWN {
            if is_select {
                if repeat_count == 0 {
                    s.press_down_mode = Some(s.mode);
                    s.long_pressed = false;
                    match s.mode {
                        Mode::Dock => {
                            let idx = s.dock_idx;
                            if let Some(t) = s.dock.get_mut(idx) {
                                t.dip.target = 0.93;
                            }
                        }
                        Mode::Grid => {
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.dip.target = 0.93;
                            }
                        }
                        Mode::Hidden => {
                            let idx = s.hidden_idx;
                            if let Some(t) = s.hidden.get_mut(idx) {
                                t.dip.target = 0.93;
                            }
                        }
                        Mode::ControlCenter => {
                            if s.cc_page == ControlCenterPage::Wallpaper {
                                let idx = s.cc_sub_idx;
                                if idx < CC_SUB_MAX_ITEMS {
                                    s.cc_sub_dip[idx].target = 0.95;
                                }
                            } else {
                                let idx = s.cc_idx;
                                if idx < CC_MAX_ITEMS {
                                    s.cc_dip[idx].target = 0.95;
                                }
                            }
                        }
                        Mode::ControlCenterPicker => {
                            let idx = s.picker_idx;
                            if idx < PICKER_MAX_ITEMS {
                                s.picker_dip[idx].target = 0.95;
                            }
                        }
                        Mode::ContextMenu => {
                            let idx = s.menu_idx;
                            if idx < MENU_MAX_ITEMS {
                                s.menu_dip[idx].target = 0.95;
                            }
                        }
                        Mode::Onboarding => {
                            s.onboarding.on_press_down();
                        }
                        Mode::MoveDock | Mode::MoveGrid | Mode::Screensaver => {}
                    }
                } else if is_long_press
                    && !s.long_pressed
                    && s.press_down_mode == Some(s.mode)
                    && matches!(s.mode, Mode::Dock | Mode::Grid | Mode::Hidden)
                {
                    s.long_pressed = true;
                    let SharedState { dock, grid, hidden, .. } = &mut *s;
                    for t in dock.iter_mut().chain(grid.iter_mut()).chain(hidden.iter_mut()) {
                        t.dip.target = 1.0;
                    }
                    if s.open_context_menu() {
                        return KEY_PUSH;
                    }
                }
                return KEY_HANDLED;
            }

            match key_code {
                KEYCODE_MEDIA_NEXT => {
                    return if s.mode == Mode::Onboarding {
                        KEY_HANDLED
                    } else {
                        KEY_NEXT_AERIAL
                    };
                }
                KEYCODE_MENU => {
                    if repeat_count == 0 {
                        let sound = match s.mode {
                            Mode::ControlCenter | Mode::ControlCenterPicker => {
                                s.mode = s.cc_return_mode;
                                s.cc_page = ControlCenterPage::Main;
                                s.picker_open.snap(0.0);
                                KEY_BACK
                            }
                            Mode::ContextMenu => {
                                s.mode = s.menu_origin;
                                KEY_BACK
                            }
                            Mode::Dock | Mode::Grid | Mode::Hidden => {
                                s.cc_return_mode = s.mode;
                                s.cc_page = ControlCenterPage::Main;
                                s.cc_subpage_anim.snap(0.0);
                                s.picker_open.snap(0.0);
                                s.mode = Mode::ControlCenter;
                                KEY_PUSH
                            }
                            Mode::MoveDock | Mode::MoveGrid | Mode::Onboarding | Mode::Screensaver => return KEY_HANDLED,
                        };
                        s.update_focus_targets();
                        return sound;
                    }
                    return KEY_HANDLED;
                }
                KEYCODE_BACK | KEYCODE_DPAD_LEFT | KEYCODE_DPAD_RIGHT | KEYCODE_DPAD_UP | KEYCODE_DPAD_DOWN
                    if s.mode == Mode::Onboarding =>
                {
                    let is_sys = s.is_system_default;
                    let is_acc = s.accessibility_state == ACCESSIBILITY_ACTIVE;
                    let wp_src = s.wallpaper_source;
                    let aerial_inst = s.aerial_installed;
                    let code = s.onboarding.handle_dpad(key_code, repeat_count, is_sys, is_acc, wp_src, aerial_inst);
                    s.update_focus_targets();
                    return code;
                }
                KEYCODE_BACK => {
                    match s.mode {
                        Mode::ContextMenu => {
                            s.mode = s.menu_origin;
                            s.update_focus_targets();
                            return KEY_BACK;
                        }
                        Mode::MoveDock => {
                            let backup = s.move_backup_pkgs.clone();
                            let active_pkg = s.dock.get(s.dock_idx).map(|t| t.package_name.clone());
                            SharedState::restore_order(&mut s.dock, &backup);
                            if let Some(pkg) = active_pkg {
                                s.dock_idx = s.dock.iter().position(|t| t.package_name == pkg).unwrap_or(0);
                            }
                            s.mode = Mode::Dock;
                            s.update_focus_targets();
                            return KEY_BACK;
                        }
                        Mode::MoveGrid => {
                            let backup = s.move_backup_pkgs.clone();
                            let active_pkg = s.grid.get(s.grid_idx).map(|t| t.package_name.clone());
                            SharedState::restore_order(&mut s.grid, &backup);
                            if let Some(pkg) = active_pkg {
                                s.grid_idx = s.grid.iter().position(|t| t.package_name == pkg).unwrap_or(0);
                            }
                            s.mode = Mode::Grid;
                            s.update_focus_targets();
                            return KEY_BACK;
                        }
                        Mode::ControlCenterPicker => {
                            s.mode = Mode::ControlCenter;
                            s.update_focus_targets();
                            return KEY_BACK;
                        }
                        Mode::ControlCenter => {
                            if s.cc_page == ControlCenterPage::Wallpaper {
                                s.cc_page = ControlCenterPage::Main;
                            } else {
                                s.mode = s.cc_return_mode;
                            }
                            s.update_focus_targets();
                            return KEY_BACK;
                        }
                        Mode::Hidden => {
                            s.mode = if s.dock.is_empty() { Mode::Grid } else { Mode::Dock };
                            s.update_focus_targets();
                            return KEY_BACK;
                        }
                        Mode::Grid if !s.dock.is_empty() => {
                            s.mode = Mode::Dock;
                            s.dock_idx = (s.grid_idx % COLS).min(s.dock.len() - 1);
                            s.update_focus_targets();
                            return KEY_BACK;
                        }
                        Mode::Dock => {
                            if repeat_count == 0 {
                                s.mode = Mode::Screensaver;
                                s.idle_secs = 0.0;
                                s.press_down_mode = None;
                                s.long_pressed = false;
                                s.update_focus_targets();
                                return KEY_BACK;
                            }
                            return KEY_HANDLED;
                        }
                        _ => return KEY_HANDLED,
                    }
                }
                KEYCODE_DPAD_LEFT => match s.mode {
                    Mode::MoveDock => {
                        if s.dock_idx > 0 {
                            let idx = s.dock_idx;
                            s.dock.swap(idx, idx - 1);
                            s.dock_idx -= 1;
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.dock.is_empty() {
                            let idx = s.dock_idx;
                            if let Some(t) = s.dock.get_mut(idx) {
                                t.tilt_x.impulse(-0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::MoveGrid => {
                        if s.grid_idx > 0 {
                            let idx = s.grid_idx;
                            s.grid.swap(idx, idx - 1);
                            s.grid_idx -= 1;
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.grid.is_empty() {
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_x.impulse(-0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ControlCenterPicker => return KEY_HANDLED,
                    Mode::ControlCenter => {
                        if s.cc_page == ControlCenterPage::Wallpaper {
                            s.cc_page = ControlCenterPage::Main;
                        } else {
                            s.mode = s.cc_return_mode;
                        }
                        s.update_focus_targets();
                        return KEY_BACK;
                    }
                    Mode::Dock => {
                        if s.dock_idx > 0 {
                            s.dock_idx -= 1;
                            let idx = s.dock_idx;
                            if let Some(t) = s.dock.get_mut(idx) {
                                t.tilt_x.impulse(-1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.dock.is_empty() {
                            let idx = s.dock_idx;
                            if let Some(t) = s.dock.get_mut(idx) {
                                t.tilt_x.impulse(-0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Grid => {
                        if s.grid_idx % COLS > 0 {
                            s.grid_idx -= 1;
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_x.impulse(-1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.grid.is_empty() {
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_x.impulse(-0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Hidden => {
                        if s.hidden_idx % COLS > 0 {
                            s.hidden_idx -= 1;
                            let idx = s.hidden_idx;
                            if let Some(t) = s.hidden.get_mut(idx) {
                                t.tilt_x.impulse(-1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.hidden.is_empty() {
                            let idx = s.hidden_idx;
                            if let Some(t) = s.hidden.get_mut(idx) {
                                t.tilt_x.impulse(-0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    _ => return KEY_HANDLED,
                },
                KEYCODE_DPAD_RIGHT => match s.mode {
                    Mode::MoveDock => {
                        if s.dock_idx + 1 < s.dock.len() {
                            let idx = s.dock_idx;
                            s.dock.swap(idx, idx + 1);
                            s.dock_idx += 1;
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.dock.is_empty() {
                            let idx = s.dock_idx;
                            if let Some(t) = s.dock.get_mut(idx) {
                                t.tilt_x.impulse(0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::MoveGrid => {
                        if s.grid_idx + 1 < s.grid.len() {
                            let idx = s.grid_idx;
                            s.grid.swap(idx, idx + 1);
                            s.grid_idx += 1;
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.grid.is_empty() {
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_x.impulse(0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ControlCenterPicker => {
                        s.mode = Mode::ControlCenter;
                        s.update_focus_targets();
                        return KEY_BACK;
                    }
                    Mode::ControlCenter => {
                        if repeat_count == 0 {
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Dock => {
                        if s.dock_idx + 1 < s.dock.len() {
                            s.dock_idx += 1;
                            let idx = s.dock_idx;
                            if let Some(t) = s.dock.get_mut(idx) {
                                t.tilt_x.impulse(1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.dock.is_empty() {
                            let idx = s.dock_idx;
                            if let Some(t) = s.dock.get_mut(idx) {
                                t.tilt_x.impulse(0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Grid => {
                        if s.grid_idx % COLS + 1 < COLS && s.grid_idx + 1 < s.grid.len() {
                            s.grid_idx += 1;
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_x.impulse(1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.grid.is_empty() {
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_x.impulse(0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Hidden => {
                        if s.hidden_idx % COLS + 1 < COLS && s.hidden_idx + 1 < s.hidden.len() {
                            s.hidden_idx += 1;
                            let idx = s.hidden_idx;
                            if let Some(t) = s.hidden.get_mut(idx) {
                                t.tilt_x.impulse(1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.hidden.is_empty() {
                            let idx = s.hidden_idx;
                            if let Some(t) = s.hidden.get_mut(idx) {
                                t.tilt_x.impulse(0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    _ => return KEY_HANDLED,
                },
                KEYCODE_DPAD_UP => match s.mode {
                    Mode::MoveGrid => {
                        if s.grid_idx >= COLS {
                            let from = s.grid_idx;
                            let to = from - COLS;
                            let tile = s.grid.remove(from);
                            s.grid.insert(to, tile);
                            s.grid_idx = to;
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.grid.is_empty() {
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_y.impulse(-0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ContextMenu => {
                        if s.menu_idx > 0 {
                            s.menu_idx -= 1;
                            s.update_focus_targets();
                            return KEY_TICK_SMALL;
                        } else if repeat_count == 0 {
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Dock => {
                        if repeat_count == 0 {
                            s.cc_return_mode = Mode::Dock;
                            s.cc_page = ControlCenterPage::Main;
                            s.cc_subpage_anim.snap(0.0);
                            s.picker_open.snap(0.0);
                            s.mode = Mode::ControlCenter;
                            s.update_focus_targets();
                            return KEY_PUSH;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ControlCenterPicker => {
                        if s.picker_idx > 0 {
                            s.picker_idx -= 1;
                            s.update_focus_targets();
                            return KEY_TICK_SMALL;
                        } else if repeat_count == 0 {
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ControlCenter if s.cc_page == ControlCenterPage::Wallpaper => {
                        if s.cc_sub_idx > 0 {
                            s.cc_sub_idx -= 1;
                            s.update_focus_targets();
                            return KEY_TICK_SMALL;
                        } else if repeat_count == 0 {
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ControlCenter if s.cc_page == ControlCenterPage::Main => {
                        if s.cc_idx > 0 {
                            s.cc_idx -= 1;
                            s.update_focus_targets();
                            return KEY_TICK_SMALL;
                        } else if repeat_count == 0 {
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Grid => {
                        if s.grid_idx >= COLS {
                            s.grid_idx -= COLS;
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_y.impulse(-1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if !s.dock.is_empty() {
                            s.mode = Mode::Dock;
                            s.dock_idx = s.grid_idx.min(s.dock.len() - 1);
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.grid.is_empty() {
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_y.impulse(-0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Hidden => {
                        if s.hidden_idx >= COLS {
                            s.hidden_idx -= COLS;
                            let idx = s.hidden_idx;
                            if let Some(t) = s.hidden.get_mut(idx) {
                                t.tilt_y.impulse(-1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.hidden.is_empty() {
                            let idx = s.hidden_idx;
                            if let Some(t) = s.hidden.get_mut(idx) {
                                t.tilt_y.impulse(-0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    _ => return KEY_HANDLED,
                },
                KEYCODE_DPAD_DOWN => match s.mode {
                    Mode::MoveGrid => {
                        if s.grid_idx + 1 < s.grid.len() {
                            let from = s.grid_idx;
                            let to = (from + COLS).min(s.grid.len() - 1);
                            let tile = s.grid.remove(from);
                            s.grid.insert(to, tile);
                            s.grid_idx = to;
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.grid.is_empty() {
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_y.impulse(0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ContextMenu => {
                        if s.menu_idx + 1 < s.menu_items.len() {
                            s.menu_idx += 1;
                            s.update_focus_targets();
                            return KEY_TICK_SMALL;
                        } else if repeat_count == 0 {
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ControlCenterPicker => {
                        if s.picker_idx + 1 < s.picker_count() {
                            s.picker_idx += 1;
                            s.update_focus_targets();
                            return KEY_TICK_SMALL;
                        } else if repeat_count == 0 {
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ControlCenter if s.cc_page == ControlCenterPage::Wallpaper => {
                        if s.cc_sub_idx + 1 < s.cc_sub_items().len() {
                            s.cc_sub_idx += 1;
                            s.update_focus_targets();
                            return KEY_TICK_SMALL;
                        } else if repeat_count == 0 {
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ControlCenter if s.cc_page == ControlCenterPage::Main => {
                        if s.cc_idx + 1 < s.cc_items().len() {
                            s.cc_idx += 1;
                            s.update_focus_targets();
                            return KEY_TICK_SMALL;
                        } else if repeat_count == 0 {
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Dock => {
                        if !s.grid.is_empty() {
                            s.mode = Mode::Grid;
                            s.grid_idx = s.dock_idx.min(COLS - 1).min(s.grid.len() - 1);
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.dock.is_empty() {
                            let idx = s.dock_idx;
                            if let Some(t) = s.dock.get_mut(idx) {
                                t.tilt_y.impulse(0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Grid => {
                        let next = s.grid_idx + COLS;
                        let rows = (s.grid.len() + COLS - 1) / COLS;
                        let cur_row = s.grid_idx / COLS;
                        if next < s.grid.len() {
                            s.grid_idx = next;
                            if let Some(t) = s.grid.get_mut(next) {
                                t.tilt_y.impulse(1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if cur_row + 1 < rows {
                            let last = s.grid.len() - 1;
                            s.grid_idx = last;
                            if let Some(t) = s.grid.get_mut(last) {
                                t.tilt_y.impulse(1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.grid.is_empty() {
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_y.impulse(0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::Hidden => {
                        let next = s.hidden_idx + COLS;
                        let rows = (s.hidden.len() + COLS - 1) / COLS;
                        let cur_row = s.hidden_idx / COLS;
                        if next < s.hidden.len() {
                            s.hidden_idx = next;
                            if let Some(t) = s.hidden.get_mut(next) {
                                t.tilt_y.impulse(1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if cur_row + 1 < rows {
                            let last = s.hidden.len() - 1;
                            s.hidden_idx = last;
                            if let Some(t) = s.hidden.get_mut(last) {
                                t.tilt_y.impulse(1.6);
                            }
                            s.update_focus_targets();
                            return KEY_TICK;
                        } else if repeat_count == 0 && !s.hidden.is_empty() {
                            let idx = s.hidden_idx;
                            if let Some(t) = s.hidden.get_mut(idx) {
                                t.tilt_y.impulse(0.85);
                            }
                            return KEY_BUMP;
                        }
                        return KEY_HANDLED;
                    }
                    _ => return KEY_HANDLED,
                },
                _ => return KEY_UNHANDLED,
            }
        } else if action == ACTION_UP && is_select {
            let down_mode = s.press_down_mode.take();
            let was_long = s.long_pressed;
            s.long_pressed = false;
            let SharedState { dock, grid, hidden, cc_dip, cc_sub_dip, picker_dip, menu_dip, .. } = &mut *s;
            for t in dock.iter_mut().chain(grid.iter_mut()).chain(hidden.iter_mut()) {
                t.dip.target = 1.0;
            }
            for d in cc_dip.iter_mut().chain(cc_sub_dip.iter_mut()).chain(picker_dip.iter_mut()).chain(menu_dip.iter_mut()) {
                d.target = 1.0;
            }
            s.onboarding.release_dips();
            if was_long || down_mode != Some(s.mode) {
                return KEY_HANDLED;
            }
            return match s.mode {
                Mode::Onboarding => {
                    let is_sys = s.is_system_default;
                    let is_acc = s.accessibility_state == ACCESSIBILITY_ACTIVE;
                    let wp_src = s.wallpaper_source;
                    match s.onboarding.handle_select(is_sys, is_acc, wp_src) {
                        OnboardingSelectResult::Action(code) => {
                            s.update_focus_targets();
                            code
                        }
                        OnboardingSelectResult::Complete => {
                            s.mode = if s.dock.is_empty() && !s.grid.is_empty() {
                                Mode::Grid
                            } else {
                                Mode::Dock
                            };
                            s.cc_return_mode = s.mode;
                            s.update_focus_targets();
                            KEY_ONBOARDING_COMPLETE
                        }
                    }
                }
                Mode::Dock => {
                    if let Some(t) = s.dock.get(s.dock_idx) {
                        s.pending_launch = Some(t.package_name.clone());
                        KEY_OPEN_APP
                    } else {
                        KEY_CLICK
                    }
                }
                Mode::Grid => {
                    if let Some(t) = s.grid.get(s.grid_idx) {
                        s.pending_launch = Some(t.package_name.clone());
                        KEY_OPEN_APP
                    } else {
                        KEY_CLICK
                    }
                }
                Mode::Hidden => KEY_BUMP,
                Mode::Screensaver => KEY_HANDLED,
                Mode::MoveDock => {
                    s.mode = Mode::Dock;
                    s.update_focus_targets();
                    KEY_STATE_CHANGED
                }
                Mode::MoveGrid => {
                    s.mode = Mode::Grid;
                    s.update_focus_targets();
                    KEY_STATE_CHANGED
                }
                Mode::ContextMenu => {
                    if let Some(&action) = s.menu_items.get(s.menu_idx) {
                        s.execute_menu_action(action)
                    } else {
                        s.mode = s.menu_origin;
                        s.update_focus_targets();
                        KEY_CLICK
                    }
                }
                Mode::ControlCenterPicker => match s.picker_kind {
                    PickerKind::WallpaperSource => {
                        let chosen = if s.picker_idx == 1 { WALLPAPER_STATIC } else { WALLPAPER_AERIAL };
                        s.mode = Mode::ControlCenter;
                        s.cc_sub_idx = if chosen == WALLPAPER_AERIAL && !s.aerial_installed {
                            1
                        } else {
                            0
                        };
                        s.update_focus_targets();
                        if chosen == s.wallpaper_source {
                            KEY_CLICK
                        } else if chosen == WALLPAPER_STATIC {
                            KEY_SELECT_WALLPAPER_STATIC
                        } else {
                            KEY_SELECT_WALLPAPER_AERIAL
                        }
                    }
                    PickerKind::VideoMode => {
                        let chosen = if s.picker_idx == 1 {
                            VIDEO_MODE_NATIVE_4K
                        } else {
                            VIDEO_MODE_STANDARD
                        };
                        s.mode = Mode::ControlCenter;
                        s.update_focus_targets();
                        if chosen == s.video_render_mode {
                            KEY_CLICK
                        } else if chosen == VIDEO_MODE_NATIVE_4K {
                            KEY_SELECT_VIDEO_MODE_NATIVE_4K
                        } else {
                            KEY_SELECT_VIDEO_MODE_STANDARD
                        }
                    }
                    PickerKind::Rotation => {
                        let chosen_min = match s.picker_idx {
                            0 => 5,
                            1 => 15,
                            2 => 30,
                            _ => 0,
                        };
                        s.mode = Mode::ControlCenter;
                        s.update_focus_targets();
                        if chosen_min == s.aerial_interval_min {
                            KEY_CLICK
                        } else {
                            s.aerial_interval_min = chosen_min;
                            KEY_TOGGLE_ROTATION
                        }
                    }
                    PickerKind::Screensaver => {
                        let chosen_sec = match s.picker_idx {
                            0 => 15,
                            1 => 30,
                            2 => 60,
                            3 => 120,
                            _ => 0,
                        };
                        s.mode = Mode::ControlCenter;
                        s.idle_secs = 0.0;
                        s.update_focus_targets();
                        if chosen_sec == s.screensaver_delay_sec {
                            KEY_CLICK
                        } else {
                            s.screensaver_delay_sec = chosen_sec;
                            KEY_TOGGLE_SCREENSAVER
                        }
                    }
                },
                Mode::ControlCenter if s.cc_page == ControlCenterPage::Wallpaper => {
                    let drawer_y = if s.cc_items().len() > 7 { 12.0 } else { CC_Y };
                    match s.cc_sub_items().get(s.cc_sub_idx).copied() {
                        Some(WallpaperSubItem::Source) => {
                            let initial_idx = if s.wallpaper_source == WALLPAPER_STATIC { 1 } else { 0 };
                            s.picker_kind = PickerKind::WallpaperSource;
                            s.picker_idx = initial_idx;
                            s.picker_anchor_y = drawer_y + 98.0 + s.cc_sub_idx as f32 * (52.0 + 8.0);
                            for i in 0..PICKER_MAX_ITEMS {
                                s.picker_lit[i].snap(if i == initial_idx { 1.0 } else { 0.0 });
                                s.picker_dip[i].snap(1.0);
                            }
                            if s.picker_open.value < 0.01 {
                                s.picker_open.snap(0.0);
                                s.picker_open.velocity = 1.4;
                            }
                            s.mode = Mode::ControlCenterPicker;
                            s.update_focus_targets();
                            KEY_PUSH
                        }
                        Some(WallpaperSubItem::VideoMode) => {
                            let initial_idx = if s.video_render_mode == VIDEO_MODE_NATIVE_4K { 1 } else { 0 };
                            s.picker_kind = PickerKind::VideoMode;
                            s.picker_idx = initial_idx;
                            s.picker_anchor_y = drawer_y + 98.0 + s.cc_sub_idx as f32 * (52.0 + 8.0);
                            for i in 0..PICKER_MAX_ITEMS {
                                s.picker_lit[i].snap(if i == initial_idx { 1.0 } else { 0.0 });
                                s.picker_dip[i].snap(1.0);
                            }
                            if s.picker_open.value < 0.01 {
                                s.picker_open.snap(0.0);
                                s.picker_open.velocity = 1.4;
                            }
                            s.mode = Mode::ControlCenterPicker;
                            s.update_focus_targets();
                            KEY_PUSH
                        }
                        Some(WallpaperSubItem::InstallAerialViews) => KEY_INSTALL_AERIAL_VIEWS,
                        Some(WallpaperSubItem::OpenAerialViews) => KEY_OPEN_AERIAL_VIEWS,
                        Some(WallpaperSubItem::NextWallpaper) => KEY_NEXT_AERIAL,
                        Some(WallpaperSubItem::Rotation) => {
                            let initial_idx = match s.aerial_interval_min {
                                5 => 0,
                                15 => 1,
                                30 => 2,
                                _ => 3,
                            };
                            s.picker_kind = PickerKind::Rotation;
                            s.picker_idx = initial_idx;
                            s.picker_anchor_y = drawer_y + 98.0 + s.cc_sub_idx as f32 * (52.0 + 8.0);
                            for i in 0..PICKER_MAX_ITEMS {
                                s.picker_lit[i].snap(if i == initial_idx { 1.0 } else { 0.0 });
                                s.picker_dip[i].snap(1.0);
                            }
                            if s.picker_open.value < 0.01 {
                                s.picker_open.snap(0.0);
                                s.picker_open.velocity = 1.4;
                            }
                            s.mode = Mode::ControlCenterPicker;
                            s.update_focus_targets();
                            KEY_PUSH
                        }
                        Some(WallpaperSubItem::Screensaver) => {
                            let initial_idx = match s.screensaver_delay_sec {
                                15 => 0,
                                30 => 1,
                                60 => 2,
                                120 => 3,
                                _ => 4,
                            };
                            s.picker_kind = PickerKind::Screensaver;
                            s.picker_idx = initial_idx;
                            s.picker_anchor_y = drawer_y + 98.0 + s.cc_sub_idx as f32 * (52.0 + 8.0);
                            for i in 0..PICKER_MAX_ITEMS {
                                s.picker_lit[i].snap(if i == initial_idx { 1.0 } else { 0.0 });
                                s.picker_dip[i].snap(1.0);
                            }
                            if s.picker_open.value < 0.01 {
                                s.picker_open.snap(0.0);
                                s.picker_open.velocity = 1.4;
                            }
                            s.mode = Mode::ControlCenterPicker;
                            s.update_focus_targets();
                            KEY_PUSH
                        }
                        None => KEY_CLICK,
                    }
                }
                Mode::ControlCenter => match s.cc_items().get(s.cc_idx).copied() {
                    Some(ControlCenterItem::Update) => KEY_INSTALL_UPDATE,
                    Some(ControlCenterItem::WallpaperMenu) => {
                        s.cc_page = ControlCenterPage::Wallpaper;
                        s.cc_sub_idx = 0;
                        for i in 0..CC_SUB_MAX_ITEMS {
                            s.cc_sub_lit[i].snap(if i == 0 { 1.0 } else { 0.0 });
                            s.cc_sub_dip[i].snap(1.0);
                        }
                        s.update_focus_targets();
                        KEY_PUSH
                    }
                    Some(ControlCenterItem::FocusStyle) => {
                        s.glow_mode = (s.glow_mode + 1) % 3;
                        KEY_TOGGLE_GLOW
                    }
                    Some(ControlCenterItem::Sounds) => {
                        s.sounds_enabled = !s.sounds_enabled;
                        KEY_TOGGLE_SOUNDS
                    }
                    Some(ControlCenterItem::HiddenApps) => {
                        if s.hidden.is_empty() {
                            KEY_BUMP
                        } else {
                            s.hidden_idx = 0;
                            s.hidden_scroll.snap(0.0);
                            s.mode = Mode::Hidden;
                            s.update_focus_targets();
                            KEY_PUSH
                        }
                    }
                    Some(ControlCenterItem::DefaultLauncher) => KEY_DEFAULT_LAUNCHER,
                    Some(ControlCenterItem::AccessibilityHome) => KEY_OPEN_ACCESSIBILITY,
                    Some(ControlCenterItem::TvSettings) => KEY_OPEN_SETTINGS,
                    None => KEY_CLICK,
                },
            };
        }

        KEY_UNHANDLED
    }

    pub fn render_frame(&self, now_ns: u64) -> bool {
        let cpu_start = Instant::now();
        let (raw_dt, idle_dt) = {
            let mut last = self.last_frame_ns.lock().unwrap();
            let raw_dt = if *last == 0 || now_ns <= *last {
                1.0 / 60.0
            } else {
                ((now_ns - *last) as f64 / 1_000_000_000.0).max(0.0) as f32
            };
            *last = now_ns;
            let idle_dt = raw_dt.clamp(0.0, 300.0);
            (raw_dt, idle_dt)
        };

        let mut r_guard = self.renderer.lock().unwrap();
        let Some(r) = r_guard.as_mut() else {
            return false;
        };

        let (
            pending_tiles,
            pending_wallpaper,
            is_static_mode,
            keep_video_backdrop,
            backdrop_dims,
            need_heavy,
            trim_requested,
            ambient_dt,
            ui_animating,
            dock_tint_animating,
            bg_home_scroll,
            bg_hidden_open,
            bg_cc_open,
            bg_menu_raw,
            bg_onb_raw,
            bg_wallpaper_alpha,
            bg_aerial_veil,
            bg_video_rendering,
            bg_video_render_mode,
            bg_aerial_installed,
        ) = {
            let mut s = self.state.lock().unwrap();
            let just_woke = std::mem::take(&mut s.just_woke_ui);
            let (ambient_dt, ui_dt) = compute_frame_dts(raw_dt, s.display_hz, just_woke);

            let mut tiles = Vec::with_capacity(MAX_UPLOADS_PER_FRAME);
            for _ in 0..MAX_UPLOADS_PER_FRAME {
                if let Some(item) = s.pending_tiles.pop_front() {
                    tiles.push(item);
                } else {
                    break;
                }
            }
            let wp = s.pending_wallpaper.take();
            let is_static_mode = s.wallpaper_source == WALLPAPER_STATIC;
            let keep_video_backdrop = s.video_rendering || s.backdrop_w > 0;
            let trim = std::mem::take(&mut s.trim_requested);

            if s.mode == Mode::MoveDock || s.mode == Mode::MoveGrid {
                s.move_time += ui_dt;
            }

            s.advance_idle(idle_dt);
            s.backdrop_defer_secs = (s.backdrop_defer_secs - idle_dt).max(0.0);
            let mut veil_hold_active = false;
            if s.resume_veil_hold_secs > 0.0 {
                s.resume_veil_hold_secs = (s.resume_veil_hold_secs - ambient_dt).max(0.0);
                if s.resume_veil_hold_secs <= 0.0 {
                    if s.video_rendering {
                        s.aerial_veil.target = 0.0;
                    }
                } else {
                    veil_hold_active = true;
                }
            }

            let mut ui_animating = s.dock_scroll.step(ui_dt) || veil_hold_active;
            ui_animating |= s.home_scroll.step(ui_dt);
            ui_animating |= s.hidden_scroll.step(ui_dt);
            ui_animating |= s.hidden_open.step(ui_dt);
            ui_animating |= s.cc_open.step(ui_dt);
            ui_animating |= s.cc_subpage_anim.step(ui_dt);
            ui_animating |= s.picker_open.step(ui_dt);
            ui_animating |= s.menu_open.step(ui_dt);
            ui_animating |= s.screensaver_hide.step(ui_dt);
            ui_animating |= s.onboarding.step_springs(ui_dt);
            let dock_tint_animating = s.dock_tint.step(ambient_dt);
            ui_animating |= s.wallpaper_alpha.step(ui_dt);
            ui_animating |= s.aerial_veil.step(ui_dt);
            let SharedState { dock, grid, hidden, cc_lit, cc_dip, cc_sub_lit, cc_sub_dip, picker_lit, picker_dip, menu_lit, menu_dip, .. } = &mut *s;
            for t in dock.iter_mut().chain(grid.iter_mut()).chain(hidden.iter_mut()) {
                ui_animating |= t.lit.step(ui_dt);
                ui_animating |= t.dip.step(ui_dt);
                ui_animating |= t.tilt_x.step(ui_dt);
                ui_animating |= t.tilt_y.step(ui_dt);
            }
            for i in 0..CC_MAX_ITEMS {
                ui_animating |= cc_lit[i].step(ui_dt);
                ui_animating |= cc_dip[i].step(ui_dt);
            }
            for i in 0..CC_SUB_MAX_ITEMS {
                ui_animating |= cc_sub_lit[i].step(ui_dt);
                ui_animating |= cc_sub_dip[i].step(ui_dt);
            }
            for i in 0..PICKER_MAX_ITEMS {
                ui_animating |= picker_lit[i].step(ui_dt);
                ui_animating |= picker_dip[i].step(ui_dt);
            }
            for i in 0..MENU_MAX_ITEMS {
                ui_animating |= menu_lit[i].step(ui_dt);
                ui_animating |= menu_dip[i].step(ui_dt);
            }

            let grid_blur_now = (s.home_scroll.value / DOCK_SCROLL_DIST).clamp(0.0, 1.0);
            let need_heavy = grid_blur_now > 0.005 || s.hidden_open.value > 0.005;
            let bg_dims = if s.backdrop_dirty && s.backdrop_w > 0 && s.backdrop_h > 0 {
                std::mem::swap(&mut s.backdrop_staging, &mut r.backdrop_upload_buf);
                s.backdrop_dirty = false;
                Some((s.backdrop_w, s.backdrop_h))
            } else {
                None
            };

            (
                tiles,
                wp,
                is_static_mode,
                keep_video_backdrop,
                bg_dims,
                need_heavy,
                trim,
                ambient_dt,
                ui_animating,
                dock_tint_animating,
                s.home_scroll.value,
                s.hidden_open.value.clamp(0.0, 1.0),
                s.cc_open.value.clamp(0.0, 1.0),
                s.menu_open.value,
                s.onboarding.open.value,
                s.wallpaper_alpha.value.clamp(0.0, 1.0),
                s.aerial_veil.value.clamp(0.0, 1.0),
                s.video_rendering,
                s.video_render_mode,
                s.aerial_installed,
            )
        };

        unsafe {
            if trim_requested {
                r.atlas.clear();
                r.glyphs_prewarmed = false;
                info!("Trim memory: cleared glyph atlas cache");
            }
            if let Some(wp) = pending_wallpaper {
                r.upload_static_wallpaper(wp.width, wp.height, &wp.rgba, wp.crossfade, is_static_mode || !keep_video_backdrop, need_heavy);
            }
            if let Some((bw, bh)) = backdrop_dims {
                let buf = std::mem::take(&mut r.backdrop_upload_buf);
                r.upload_backdrop_frame(bw, bh, &buf, need_heavy);
                if let Ok(mut s) = self.state.lock() {
                    r.backdrop_upload_buf = buf;
                    if !s.backdrop_dirty {
                        std::mem::swap(&mut s.backdrop_staging, &mut r.backdrop_upload_buf);
                    }
                } else {
                    r.backdrop_upload_buf = buf;
                }
            }
            for item in pending_tiles {
                r.upload_tile_texture(&item.package_name, item.width, item.height, &item.rgba);
            }

            r.step_wallpaper_blend(ambient_dt);

            if r.blur_blend < 1.0 {
                r.blur_blend = (r.blur_blend + ambient_dt / 0.45).min(1.0);
                r.blur_mix_dirty = true;
            }

            if need_heavy {
                r.ensure_heavy_blur();
            }

            let bg_grid_blur = (bg_home_scroll / DOCK_SCROLL_DIST).clamp(0.0, 1.0);
            let bg_overlay_open = bg_grid_blur.max(bg_hidden_open);
            let wallpaper_opaque = bg_wallpaper_alpha >= 0.999
                && bg_overlay_open < 0.995
                && r.wallpaper_curr.is_some();
            let external_4k_active = bg_video_render_mode == VIDEO_MODE_NATIVE_4K
                && !is_static_mode
                && bg_aerial_installed;
            let internal_video_draw = !external_4k_active && bg_video_rendering;
            let opaque_overlay = bg_grid_blur >= 0.999 || bg_hidden_open >= 0.999;
            let opaque_veil = external_4k_active && bg_aerial_veil >= 0.999;
            let transparent_clear =
                external_4k_active && !opaque_overlay && !wallpaper_opaque && !opaque_veil;
            r.ensure_mixed_blur();

            r.begin_frame(transparent_clear);

            // 1. Draw the wallpaper, dip-to-dark veil, or last decoder image without holding self.state lock.
            let has_opaque_bg = (wallpaper_opaque && bg_wallpaper_alpha > 0.004)
                || (opaque_veil && bg_wallpaper_alpha <= 0.004)
                || (internal_video_draw && bg_wallpaper_alpha <= 0.004);
            let fold_cc_scrim = has_opaque_bg
                && bg_overlay_open < 0.995
                && bg_cc_open > 0.56
                && bg_home_scroll < 0.5
                && bg_hidden_open < 0.005
                && bg_menu_raw <= 0.005
                && bg_onb_raw <= 0.005;
            let scrim_split_y = 370.0; // Strictly above Dock glass + shadow (390 - 18 = 372)
            let (wp_top_dim, wp_dim_cutoff) = if fold_cc_scrim {
                (1.0 - 0.30 * bg_cc_open, scrim_split_y / CANVAS_H)
            } else {
                (1.0, 0.0)
            };
            if bg_wallpaper_alpha > 0.004 && (external_4k_active || bg_overlay_open < 0.995) {
                let t = r.wallpaper_blend.clamp(0.0, 1.0);
                let ease = t * t * (3.0 - 2.0 * t);
                if let Some(wp_tex) = r.wallpaper_curr.as_ref() {
                    r.draw_wallpaper(
                        r.wallpaper_prev.as_ref(),
                        wp_tex,
                        ease,
                        bg_wallpaper_alpha,
                        wallpaper_opaque,
                        wp_top_dim,
                        wp_dim_cutoff,
                    );
                }
            } else if external_4k_active && bg_aerial_veil > 0.004 {
                if !r.draw_last_video_frame(bg_aerial_veil, opaque_veil, wp_top_dim, wp_dim_cutoff) {
                    r.draw_solid_rect(
                        [0.0, 0.0, CANVAS_W, CANVAS_H],
                        [0.04, 0.045, 0.06, bg_aerial_veil],
                    );
                }
            } else if internal_video_draw && bg_overlay_open < 0.995 {
                r.draw_video(false, wp_top_dim, wp_dim_cutoff);
            }

            // 2. Frosted/smoked backdrop fading in smoothly as the unified sheet scrolls up.
            if bg_grid_blur > 0.005 && bg_hidden_open < 0.995 {
                r.draw_fast_backdrop(0.46, bg_grid_blur, bg_grid_blur >= 0.999);
            }

            let s = self.state.lock().unwrap();
            if !r.glyphs_prewarmed {
                if let Some(fonts) = s.fonts.as_ref() {
                    r.prewarm_ui_glyphs(fonts);
                }
            }

            let home_scroll = s.home_scroll.value;
            let grid_blur = (home_scroll / DOCK_SCROLL_DIST).clamp(0.0, 1.0);
            let hidden_open = s.hidden_open.value.clamp(0.0, 1.0);
            let overlay_open = grid_blur.max(hidden_open);
            let cc_open = s.cc_open.value.clamp(0.0, 1.0);
            let menu_raw = s.menu_open.value;
            let onb_raw = s.onboarding.open.value;
            let onb_alpha = onb_raw.clamp(0.0, 1.0);
            let home_vis = (1.0 - onb_alpha * 1.35).clamp(0.0, 1.0);
            let ss_hide = s.screensaver_hide.value.clamp(0.0, 1.0);
            let ss_sheet_alpha = (1.0 - ss_hide * 1.08).clamp(0.0, 1.0);
            let ss_pill_alpha = (1.0 - ss_hide * 1.35).clamp(0.0, 1.0);
            let ss_offset_y = ss_hide * 52.0;
            let ss_pill_offset_y = -ss_hide * 10.0;

            let dock_tint = s.dock_tint.value;
            let dock_scroll = s.dock_scroll.value;
            let hidden_scroll = s.hidden_scroll.value;
            let dock_idx = s.dock_idx;
            let grid_idx = s.grid_idx;
            let hidden_idx = s.hidden_idx;
            let glow_mode = s.glow_mode;
            let sounds_enabled = s.sounds_enabled;
            let aerial_interval_min = s.aerial_interval_min;
            let screensaver_delay_sec = s.screensaver_delay_sec;
            let aerial_installed = s.aerial_installed;
            let video_render_mode = s.video_render_mode;
            let wallpaper_source = s.wallpaper_source;
            let wallpaper_status = s.wallpaper_status.as_str();
            let static_pack_count = s.static_pack_count;
            let is_static = wallpaper_source == WALLPAPER_STATIC;
            let is_system_default = s.is_system_default;
            let accessibility_state = s.accessibility_state;
            let display_hz = s.display_hz;
            let app_version = s.app_version.as_str();
            let update_state = s.update_state;
            let update_version = s.update_version.as_str();
            let update_subtitle = s.update_subtitle.as_str();
            let update_progress = s.update_progress;
            let cc_items = s.cc_items();
            let cc_sub_items = s.cc_sub_items();
            let hidden_count = s.hidden.len();
            let time_text = s.time_text.as_str();
            let am_pm_text = s.am_pm_text.as_str();
            let date_text = s.date_text.as_str();
            let mode = s.mode;
            let move_time = s.move_time;
            let cc_lits: [f32; CC_MAX_ITEMS] = std::array::from_fn(|i| s.cc_lit[i].value);
            let cc_dips: [f32; CC_MAX_ITEMS] = std::array::from_fn(|i| s.cc_dip[i].value);
            let cc_subpage_t = s.cc_subpage_anim.value.clamp(0.0, 1.0);
            let cc_sub_lits: [f32; CC_SUB_MAX_ITEMS] = std::array::from_fn(|i| s.cc_sub_lit[i].value);
            let cc_sub_dips: [f32; CC_SUB_MAX_ITEMS] = std::array::from_fn(|i| s.cc_sub_dip[i].value);
            let picker_kind = s.picker_kind;
            let picker_anchor_y = s.picker_anchor_y;
            let picker_raw = s.picker_open.value;
            let picker_lits: [f32; PICKER_MAX_ITEMS] = std::array::from_fn(|i| s.picker_lit[i].value);
            let picker_dips: [f32; PICKER_MAX_ITEMS] = std::array::from_fn(|i| s.picker_dip[i].value);
            let menu_label = s.menu_label.as_str();
            let menu_items = s.menu_items.as_slice();
            let menu_lits: [f32; MENU_MAX_ITEMS] = std::array::from_fn(|i| s.menu_lit[i].value);
            let menu_dips: [f32; MENU_MAX_ITEMS] = std::array::from_fn(|i| s.menu_dip[i].value);

            let dock_tiles = s.dock.as_slice();
            let grid_tiles = s.grid.as_slice();
            let hidden_tiles = s.hidden.as_slice();

            // 3. Unified tvOS 27 Home Sheet: Liquid Glass Dock + 6-column App Grid on one canvas.
            let moving_dock = mode == Mode::MoveDock;
            let moving_grid = mode == Mode::MoveGrid;
            let sheet_alpha = ((1.0 - hidden_open * 1.4) * home_vis * ss_sheet_alpha).clamp(0.0, 1.0);
            if sheet_alpha > 0.005 && hidden_open < 0.995 {
                let dock_y = DOCK_REST_Y - home_scroll + ss_offset_y;
                let content_w = if dock_tiles.is_empty() {
                    0.0
                } else {
                    dock_tiles.len() as f32 * TILE_W
                        + (dock_tiles.len() - 1) as f32 * TILE_GAP_X
                };
                let dock_w = (content_w + DOCK_PAD_X * 2.0).min(DOCK_MAX_W);
                let dock_x = (CANVAS_W - dock_w) * 0.5;
                let dock_visible = !dock_tiles.is_empty() && dock_y + DOCK_H > -24.0 && dock_y < CANVAS_H + 24.0;

                // 3a. Dock Liquid Glass capsule (glides smoothly from bottom y=390 to top y=28).
                if dock_visible {
                    let capsule_tint = dock_tint * (1.0 - grid_blur) + 0.18 * grid_blur;
                    r.draw_glass(&GlassParams {
                        rect: [dock_x, dock_y, dock_w, DOCK_H],
                        radius: DOCK_CORNER,
                        margin: 18.0,
                        tint: capsule_tint,
                        alpha: sheet_alpha * if moving_grid { 0.55 } else { 1.0 },
                        rim_strength: 1.0,
                        shadow_alpha: 0.14 * (1.0 - grid_blur * 0.70),
                        shadow_blur: 18.0,
                        shadow_drop_y: 6.0,
                        sheen_alpha: 0.10,
                        heavy: false,
                    });
                }

                // 3b. Grid rows (Row 1 peeks 16dp beneath Dock at rest, 3 full rows sit under Dock when scrolled).
                if !grid_tiles.is_empty() {
                    let grid_row_alpha = sheet_alpha * if moving_dock { 0.18 } else { 1.0 };
                    draw_tile_grid(
                        r,
                        s.fonts.as_ref(),
                        &grid_tiles,
                        grid_idx,
                        ROW1_BASE_Y + ss_offset_y,
                        GRID_ROW_PITCH,
                        home_scroll,
                        grid_row_alpha,
                        mode == Mode::Grid,
                        moving_grid,
                        move_time,
                        glow_mode,
                        1.0,
                    );
                }

                // 3c. Dock tiles on top of Dock capsule (zero text label underneath in tvOS 27).
                if dock_visible {
                    let start_x = dock_x + DOCK_PAD_X - dock_scroll;
                    let base_y = dock_y + DOCK_PAD_Y;
                    let dock_tiles_alpha = sheet_alpha * if moving_grid { 0.42 } else { 1.0 };
                    let cc_occlude_x = if cc_open >= 0.995 { CC_X + 16.0 } else { CANVAS_W + 100.0 };
                    for pass in 0..2 {
                        for (i, t) in dock_tiles.iter().enumerate() {
                            let is_top = i == dock_idx && t.lit.value > 0.02;
                            if (pass == 0 && is_top) || (pass == 1 && !is_top) {
                                continue;
                            }
                            let tx = start_x + i as f32 * (TILE_W + TILE_GAP_X);
                            if tx + TILE_W < dock_x - 2.0 || tx > dock_x + dock_w + 2.0 || tx >= cc_occlude_x {
                                continue;
                            }
                            let edge_alpha = if dock_scroll > 0.5 || content_w + DOCK_PAD_X * 2.0 > DOCK_MAX_W {
                                let left_f = ((tx - dock_x) / 16.0 + 0.35).clamp(0.0, 1.0);
                                let right_f = (((dock_x + dock_w) - (tx + TILE_W)) / 16.0 + 0.35).clamp(0.0, 1.0);
                                left_f.min(right_f)
                            } else {
                                1.0
                            };
                            let move_dim = if moving_dock && i != dock_idx { 0.42 } else { 1.0 };
                            let (tile_tilt, extra_scale) = if moving_dock && i == dock_idx {
                                (
                                    [(move_time * 10.0).sin() * 0.14, (move_time * 7.5).cos() * 0.08],
                                    1.04,
                                )
                            } else {
                                ([t.tilt_x.value, t.tilt_y.value], 1.0)
                            };
                            draw_app_tile(
                                r,
                                s.fonts.as_ref(),
                                &t.package_name,
                                &t.label,
                                tx,
                                base_y,
                                TILE_W,
                                TILE_H,
                                t.lit.value,
                                t.dip.value * extra_scale,
                                tile_tilt,
                                t.accent,
                                t.fill,
                                if moving_dock && i == dock_idx { 2 } else { glow_mode },
                                dock_tiles_alpha * edge_alpha * move_dim,
                            );
                        }
                    }
                }
            }

            // 4. Top-right compact tvOS 27 Liquid Glass Time Pill (Home Row 0 only).
            let pill_alpha = ((1.0 - grid_blur * 1.45)
                * (1.0 - cc_open * 1.8)
                * (1.0 - hidden_open * 1.8)
                * home_vis
                * ss_pill_alpha
                * if moving_dock { 0.0 } else { 1.0 })
            .clamp(0.0, 1.0);
            if pill_alpha > 0.005 {
                if let Some(fonts) = s.fonts.as_ref() {
                    let pill_buf;
                    let pill_str = if am_pm_text.is_empty() {
                        time_text
                    } else {
                        pill_buf = format!("{time_text} {am_pm_text}");
                        pill_buf.as_str()
                    };
                    let tw = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 13.5, r.scale, &pill_str, 0.0);
                    let has_update = update_state != UPDATE_NONE;
                    let dot_extra = if has_update { 11.0 } else { 0.0 };
                    let pw = tw + 26.0 + dot_extra;
                    let ph = 26.0;
                    let px = CANVAS_W - 28.0 - pw;
                    let py = 20.0 + ss_pill_offset_y;
                    r.draw_glass(&GlassParams {
                        rect: [px, py, pw, ph],
                        radius: 13.0,
                        margin: 4.0,
                        tint: 0.22,
                        alpha: pill_alpha,
                        rim_strength: 0.95,
                        shadow_alpha: 0.0,
                        shadow_blur: 0.0,
                        shadow_drop_y: 0.0,
                        sheen_alpha: 0.11,
                        heavy: false,
                    });
                    if has_update {
                        let dot_d = 6.0;
                        r.draw_sdf_card(&SdfCardParams {
                            rect: [px + 11.0, py + (ph - dot_d) * 0.5, dot_d, dot_d],
                            radius: 3.0,
                            margin: 4.0,
                            tilt: [0.0, 0.0],
                            top_color: [0.18, 0.62, 1.0, pill_alpha],
                            bot_color: [0.04, 0.48, 1.0, pill_alpha],
                            fill_alpha: 1.0,
                            sheen_alpha: 0.0,
                            rim_bright: 0.0,
                            rim_dim: 0.0,
                            rim_width: 0.0,
                            rim_alpha: 0.0,
                            shadow_alpha: 0.0,
                            shadow_blur: 0.0,
                            shadow_drop_y: 0.0,
                            glow_color: [0.20, 0.62, 1.0],
                            glow_alpha: 0.65 * pill_alpha,
                        });
                    }
                    let ty = py + ph * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 13.5) * 0.36;
                    r.draw_text(
                        fonts,
                        FontWeight::SemiBold,
                        13.5,
                        1.0,
                        &pill_str,
                        px + 13.0 + dot_extra,
                        ty,
                        0.0,
                        [1.0, 1.0, 1.0, 0.96 * pill_alpha],
                        0.0,
                        0.0,
                    );
                }
            }

            // 5. Hidden Apps overlay grid.
            if hidden_open > 0.005 {
                r.draw_fast_backdrop(0.62, hidden_open, hidden_open >= 0.999);
                if let Some(fonts) = s.fonts.as_ref() {
                    let hint = "Apps ocultas · Mantén OK para mostrar";
                    let hw = r.atlas.measure_width_dp(fonts, FontWeight::Medium, 13.5, r.scale, hint, 0.0);
                    r.draw_glass(&GlassParams {
                        rect: [START_X, 24.0, hw + 28.0, 32.0],
                        radius: 16.0,
                        margin: 6.0,
                        tint: 0.36,
                        alpha: hidden_open,
                        rim_strength: 0.95,
                        shadow_alpha: 0.0,
                        shadow_blur: 0.0,
                        shadow_drop_y: 0.0,
                        sheen_alpha: 0.08,
                        heavy: false,
                    });
                    r.draw_text(
                        fonts,
                        FontWeight::Medium,
                        13.5,
                        1.0,
                        hint,
                        START_X + 14.0,
                        24.0 + 9.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 13.5) * 0.9,
                        0.0,
                        [1.0, 1.0, 1.0, 0.90 * hidden_open],
                        0.0,
                        0.0,
                    );
                }
                draw_tile_grid(
                    r,
                    s.fonts.as_ref(),
                    &hidden_tiles,
                    hidden_idx,
                    HIDDEN_TOP,
                    HIDDEN_ROW_PITCH,
                    hidden_scroll,
                    hidden_open * (1.0 - cc_open * 0.25),
                    mode == Mode::Hidden,
                    false,
                    0.0,
                    glow_mode,
                    hidden_open,
                );
            }

            // 4. Floating bottom pill hint during Live Move Mode.
            if moving_dock || moving_grid {
                if let Some(fonts) = s.fonts.as_ref() {
                    let hint = "Flechas para mover · OK guardar · Atrás cancelar";
                    let hw = r.atlas.measure_width_dp(fonts, FontWeight::Medium, 12.5, r.scale, hint, 0.0);
                    let pw = hw + 32.0;
                    let ph = 32.0;
                    let px = (CANVAS_W - pw) * 0.5;
                    let py = CANVAS_H - 36.0;
                    r.draw_glass(&GlassParams {
                        rect: [px, py, pw, ph],
                        radius: 16.0,
                        margin: 10.0,
                        tint: 0.52,
                        alpha: 1.0,
                        rim_strength: 1.1,
                        shadow_alpha: 0.22,
                        shadow_blur: 12.0,
                        shadow_drop_y: 3.0,
                        sheen_alpha: 0.08,
                        heavy: false,
                    });
                    r.draw_text(
                        fonts,
                        FontWeight::Medium,
                        12.5,
                        1.0,
                        hint,
                        px + 16.0,
                        py + 10.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 12.5) * 0.9,
                        0.0,
                        [1.0, 1.0, 1.0, 0.94],
                        0.0,
                        0.0,
                    );
                }
            }

            // 7. Right-side tvOS 26/27 Liquid Glass Control Center drawer (Main page + Wallpaper subpage).
            let picker_dim = picker_raw.clamp(0.0, 1.0);
            if cc_open > 0.005 {
                let has_update_item = cc_items.len() > 7;
                let (cc_y, cc_h, card_h, card_gap, base_offset) = if has_update_item {
                    (12.0, 516.0, 42.0, 5.0, 90.0)
                } else {
                    (CC_Y, CC_H, 46.0, 6.0, 92.0)
                };
                let px = CC_X + (1.0 - cc_open) * 290.0;
                let cc_alpha = cc_open;
                if fold_cc_scrim {
                    r.draw_solid_rect(
                        [0.0, scrim_split_y, CANVAS_W, CANVAS_H - scrim_split_y],
                        [0.0, 0.0, 0.0, 0.30 * cc_open],
                    );
                } else {
                    r.draw_solid_rect(
                        [0.0, 0.0, CANVAS_W, CANVAS_H],
                        [0.0, 0.0, 0.0, 0.30 * cc_open],
                    );
                }
                r.draw_glass(&GlassParams {
                    rect: [px, cc_y, CC_W, cc_h],
                    radius: CC_RADIUS,
                    margin: 18.0,
                    tint: 0.40 + 0.14 * picker_dim,
                    alpha: cc_alpha,
                    rim_strength: 0.95,
                    shadow_alpha: 0.36,
                    shadow_blur: 18.0,
                    shadow_drop_y: 6.0,
                    sheen_alpha: 0.08,
                    heavy: false,
                });

                if let Some(fonts) = s.fonts.as_ref() {
                    let rot_sub = match aerial_interval_min {
                        15 => "Cada 15 min",
                        30 => "Cada 30 min",
                        0 => "Manual",
                        _ => "Cada 5 min",
                    };
                    let ss_sub = match screensaver_delay_sec {
                        15 => "Tras 15 s",
                        30 => "Tras 30 s",
                        60 => "Tras 1 min",
                        120 => "Tras 2 min",
                        _ => "Solo manual",
                    };
                    let video_mode_sub = if video_render_mode == VIDEO_MODE_NATIVE_4K {
                        "4K nativo (2160p)"
                    } else {
                        "Estándar (1080p)"
                    };
                    let source_sub = if is_static {
                        if wallpaper_status.is_empty() { "Static Pack" } else { wallpaper_status }
                    } else if aerial_installed {
                        "Aerial Views"
                    } else {
                        "Aerial Views · No instalada"
                    };
                    let card_w = 240.0;

                    // 7a. Main Page layer (fades out cleanly before subpage fades in).
                    let main_fade = ((0.46 - cc_subpage_t) / 0.46).clamp(0.0, 1.0);
                    if main_fade > 0.005 {
                        let main_dx = -22.0 * (1.0 - main_fade);
                        let main_a = cc_alpha * main_fade;
                        let right_x = px + CC_W - 22.0 + main_dx;
                        let time_y = cc_y + 18.0 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 38.0);
                        let ampm_w = if am_pm_text.is_empty() {
                            0.0
                        } else {
                            5.0 + r.atlas.measure_width_dp(fonts, FontWeight::Medium, 14.0, r.scale, &am_pm_text, 0.0)
                        };
                        let time_w = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 38.0, r.scale, &time_text, -0.6);
                        let time_x = right_x - ampm_w - time_w;
                        r.draw_text(
                            fonts,
                            FontWeight::SemiBold,
                            38.0,
                            1.0,
                            time_text,
                            time_x,
                            time_y,
                            -0.6,
                            [1.0, 1.0, 1.0, main_a],
                            0.30,
                            1.0,
                        );
                        if !am_pm_text.is_empty() {
                            r.draw_text(
                                fonts,
                                FontWeight::Medium,
                                14.0,
                                1.0,
                                am_pm_text,
                                time_x + time_w + 5.0,
                                time_y,
                                0.0,
                                [1.0, 1.0, 1.0, 0.85 * main_a],
                                0.25,
                                1.0,
                            );
                        }
                        if !date_text.is_empty() {
                            let date_str = r.atlas.ellipsize(fonts, FontWeight::Medium, 13.5, r.scale, date_text, CC_W - 40.0);
                            let date_w = r.atlas.measure_width_dp(fonts, FontWeight::Medium, 13.5, r.scale, &date_str, 0.0);
                            r.draw_text(
                                fonts,
                                FontWeight::Medium,
                                13.5,
                                1.0,
                                &date_str,
                                right_x - date_w,
                                time_y + 18.0,
                                0.0,
                                [1.0, 1.0, 1.0, 0.78 * main_a],
                                0.20,
                                1.0,
                            );
                        }

                        r.draw_solid_rect(
                            [px + 20.0 + main_dx, cc_y + 84.0, CC_W - 40.0, 1.0],
                            [1.0, 1.0, 1.0, 0.14 * main_a],
                        );

                        let glow_sub = match glow_mode {
                            1 => "Brillo de color",
                            2 => "Sin brillo",
                            _ => "tvOS 27 Glass",
                        };
                        let sound_sub = if sounds_enabled { "Activados" } else { "Desactivados" };
                        let hidden_sub = match hidden_count {
                            0 => "Ninguna oculta".to_string(),
                            1 => "1 app oculta".to_string(),
                            n => format!("{n} apps ocultas"),
                        };
                        let default_sub = if is_system_default {
                            "Activo en el sistema"
                        } else {
                            "Selector del sistema"
                        };
                        let accessibility_sub = match accessibility_state {
                            ACCESSIBILITY_ACTIVE => "Botón Home activo",
                            ACCESSIBILITY_BLOCKED => "Bloqueado al reiniciar",
                            ACCESSIBILITY_RESTRICTED if is_system_default => "Opcional · Restringido",
                            ACCESSIBILITY_RESTRICTED => "Restringido por Android",
                            _ if is_system_default => "Opcional (Home activo)",
                            _ => "Activar botón Home",
                        };
                        let update_title = match update_state {
                            UPDATE_DOWNLOADING => format!("Descargando v{update_version}"),
                            UPDATE_INSTALLING => "Instalando…".to_string(),
                            UPDATE_NEED_PERMISSION => "Autorizar instalación".to_string(),
                            UPDATE_AVAILABLE | UPDATE_ERROR => format!("Actualizar a v{update_version}"),
                            _ => format!("Actualizar a v{update_version}"),
                        };

                        let base_y = cc_y + base_offset;
                        for (i, &item) in cc_items.iter().enumerate() {
                            let (raw_title, raw_subtitle) = match item {
                                ControlCenterItem::Update => (
                                    update_title.as_str(),
                                    if update_subtitle.is_empty() {
                                        "Pulsa OK para instalar"
                                    } else {
                                        update_subtitle
                                    },
                                ),
                                ControlCenterItem::WallpaperMenu => ("Fondo de pantalla", source_sub),
                                ControlCenterItem::FocusStyle => ("Estilo de foco", glow_sub),
                                ControlCenterItem::Sounds => ("Sonidos", sound_sub),
                                ControlCenterItem::HiddenApps => ("Apps ocultas", hidden_sub.as_str()),
                                ControlCenterItem::DefaultLauncher => ("Launcher por defecto", default_sub),
                                ControlCenterItem::AccessibilityHome => ("Accesibilidad (Home)", accessibility_sub),
                                ControlCenterItem::TvSettings => ("Ajustes del TV", "Configuración de Android"),
                            };

                            let lit = cc_lits[i].clamp(0.0, 1.0);
                            let dip = cc_dips[i];
                            let scale = (1.0 + 0.035 * lit) * dip;
                            let cw = card_w * scale;
                            let ch = card_h * scale;
                            let cx = px + main_dx + (CC_W - cw) * 0.5;
                            let cy = base_y + i as f32 * (card_h + card_gap) + (card_h - ch) * 0.5;
                            let focused = lit >= 0.01;
                            let is_update = item == ControlCenterItem::Update;
                            let is_update_err = is_update && update_state == UPDATE_ERROR;
                            let is_nav = item == ControlCenterItem::WallpaperMenu;
                            let show_progress = is_update && update_state == UPDATE_DOWNLOADING && update_progress > 0.01;

                            let (top_color, bot_color, rim_bright, rim_dim, rim_alpha) = if is_update_err {
                                (
                                    [0.90 + 0.07 * lit, 0.28 + 0.70 * lit, 0.28 + 0.72 * lit, (0.28 + 0.64 * lit) * main_a],
                                    [0.76 + 0.15 * lit, 0.18 + 0.74 * lit, 0.20 + 0.75 * lit, (0.26 + 0.66 * lit) * main_a],
                                    0.45,
                                    0.20,
                                    (1.0 - lit) * 0.75 * main_a,
                                )
                            } else if is_update {
                                (
                                    [0.14 + 0.83 * lit, 0.52 + 0.46 * lit, 1.0, (0.34 + 0.58 * lit) * main_a],
                                    [0.06 + 0.85 * lit, 0.40 + 0.52 * lit, 0.96 - 0.01 * lit, (0.30 + 0.62 * lit) * main_a],
                                    0.48,
                                    0.20,
                                    (1.0 - lit) * 0.80 * main_a,
                                )
                            } else {
                                (
                                    [0.97, 0.98, 1.0, (0.10 + 0.82 * lit) * main_a],
                                    [
                                        0.97 - 0.06 * lit,
                                        0.98 - 0.06 * lit,
                                        1.0 - 0.05 * lit,
                                        (0.08 + 0.84 * lit) * main_a,
                                    ],
                                    0.30,
                                    0.14,
                                    (1.0 - lit) * 0.65 * main_a,
                                )
                            };

                            r.draw_sdf_card(&SdfCardParams {
                                rect: [cx, cy, cw, ch],
                                radius: 14.0 * scale,
                                margin: if focused { 12.0 } else { 1.0 },
                                tilt: [0.0, 0.0],
                                top_color,
                                bot_color,
                                fill_alpha: 1.0,
                                sheen_alpha: 0.0,
                                rim_bright,
                                rim_dim,
                                rim_width: 0.8,
                                rim_alpha,
                                shadow_alpha: if focused { 0.42 * lit * main_a } else { 0.0 },
                                shadow_blur: 11.0,
                                shadow_drop_y: 4.0,
                                glow_color: [1.0, 1.0, 1.0],
                                glow_alpha: 0.0,
                            });

                            let title_c = [1.0 - 0.93 * lit, 1.0 - 0.93 * lit, 1.0 - 0.91 * lit, main_a];
                            let sub_c = if is_update_err {
                                [
                                    1.0 - 0.18 * lit,
                                    0.84 - 0.64 * lit,
                                    0.84 - 0.64 * lit,
                                    (0.86 + 0.10 * lit) * main_a,
                                ]
                            } else if is_update {
                                [
                                    0.86 - 0.82 * lit,
                                    0.94 - 0.52 * lit,
                                    1.0 - 0.08 * lit,
                                    (0.88 + 0.10 * lit) * main_a,
                                ]
                            } else {
                                [
                                    1.0 - 0.74 * lit,
                                    1.0 - 0.73 * lit,
                                    1.0 - 0.70 * lit,
                                    (0.66 + 0.16 * lit) * main_a,
                                ]
                            };
                            let max_text_w = if is_nav { card_w - 44.0 } else { card_w - 30.0 };
                            let title = r.atlas.ellipsize(fonts, FontWeight::SemiBold, 14.5, r.scale, raw_title, max_text_w);
                            let subtitle = r.atlas.ellipsize(fonts, FontWeight::Medium, 11.5, r.scale, raw_subtitle, max_text_w);
                            let tx = cx + 15.0 * scale;
                            let pad_top = if show_progress {
                                if has_update_item { 4.5 } else { 5.5 }
                            } else if has_update_item {
                                6.5
                            } else {
                                8.5
                            };
                            let title_y = cy + pad_top * scale + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * scale;
                            let sub_y_off = if has_update_item { 14.0 } else { 14.5 };
                            r.draw_text(fonts, FontWeight::SemiBold, 14.5, scale, &title, tx, title_y, -0.1, title_c, 0.0, 0.0);
                            r.draw_text(fonts, FontWeight::Medium, 11.5, scale, &subtitle, tx, title_y + sub_y_off * scale, 0.0, sub_c, 0.0, 0.0);

                            if is_nav {
                                let chev = "›";
                                let chev_w = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 14.5, r.scale, chev, 0.0) * scale;
                                let chev_x = cx + cw - 14.0 * scale - chev_w;
                                let chev_y = cy + ch * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * 0.36 * scale;
                                r.draw_text(
                                    fonts,
                                    FontWeight::SemiBold,
                                    14.5,
                                    scale,
                                    chev,
                                    chev_x,
                                    chev_y,
                                    0.0,
                                    [title_c[0], title_c[1], title_c[2], 0.68 * main_a + 0.30 * lit * main_a],
                                    0.0,
                                    0.0,
                                );
                            }

                            if show_progress {
                                let bar_pad_x = 15.0 * scale;
                                let bar_w = cw - bar_pad_x * 2.0;
                                let bar_h = 2.5 * scale;
                                let bar_x = cx + bar_pad_x;
                                let bar_y = cy + ch - 6.0 * scale;
                                let track_c = [
                                    1.0 - 0.92 * lit,
                                    1.0 - 0.92 * lit,
                                    1.0 - 0.88 * lit,
                                    0.22 * main_a,
                                ];
                                let fill_c = [
                                    1.0 - 0.94 * lit,
                                    1.0 - 0.50 * lit,
                                    1.0,
                                    0.95 * main_a,
                                ];
                                r.draw_solid_rect([bar_x, bar_y, bar_w, bar_h], track_c);
                                r.draw_solid_rect([bar_x, bar_y, bar_w * update_progress.clamp(0.0, 1.0), bar_h], fill_c);
                            }
                        }
                    }

                    // 7b. Wallpaper Subpage layer (fades in after Main exits; dims when Popover is open).
                    let sub_fade = ((cc_subpage_t - 0.44) / 0.56).clamp(0.0, 1.0);
                    if sub_fade > 0.005 {
                        let sub_dx = 22.0 * (1.0 - sub_fade);
                        let sub_a = cc_alpha * sub_fade;
                        let sub_focus_dim = 1.0 - 0.22 * picker_dim;
                        r.draw_text(
                            fonts,
                            FontWeight::Medium,
                            11.5,
                            1.0,
                            "‹ Atrás",
                            px + 22.0 + sub_dx,
                            cc_y + 26.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 11.5) * 0.8,
                            0.0,
                            [1.0, 1.0, 1.0, 0.62 * sub_a * sub_focus_dim],
                            0.0,
                            0.0,
                        );
                        r.draw_text(
                            fonts,
                            FontWeight::SemiBold,
                            17.0,
                            1.0,
                            "Fondo de pantalla",
                            px + 22.0 + sub_dx,
                            cc_y + 52.0 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 17.0) * 0.85,
                            -0.2,
                            [1.0, 1.0, 1.0, sub_a * sub_focus_dim],
                            0.18,
                            1.0,
                        );
                        r.draw_solid_rect(
                            [px + 20.0 + sub_dx, cc_y + 84.0, CC_W - 40.0, 1.0],
                            [1.0, 1.0, 1.0, 0.14 * sub_a * sub_focus_dim],
                        );

                        let sub_card_h = 52.0;
                        let sub_card_gap = 8.0;
                        let sub_base_y = cc_y + 98.0;
                        for (i, &item) in cc_sub_items.iter().enumerate() {
                            let (raw_title, raw_sub, trailing, is_cta) = match item {
                                WallpaperSubItem::Source => ("Fuente de fondo", source_sub, Some("⌄"), false),
                                WallpaperSubItem::VideoMode => ("Modo de vídeo", video_mode_sub, Some("⌄"), false),
                                WallpaperSubItem::InstallAerialViews => {
                                    ("Instalar Aerial Views", "Abrir en Google Play", Some("›"), true)
                                }
                                WallpaperSubItem::NextWallpaper => (
                                    if is_static { "Siguiente fondo" } else { "Siguiente Aerial" },
                                    if is_static { "Cambiar foto ahora" } else { "Cambiar vídeo ahora" },
                                    None,
                                    false,
                                ),
                                WallpaperSubItem::Rotation => ("Rotación automática", rot_sub, Some("⌄"), false),
                                WallpaperSubItem::Screensaver => ("Salvapantallas", ss_sub, Some("⌄"), false),
                                WallpaperSubItem::OpenAerialViews => {
                                    ("Abrir Aerial Views", "Vídeos, escenas y calidad", Some("›"), false)
                                }
                            };
                            let lit = cc_sub_lits[i].clamp(0.0, 1.0);
                            let bg_focus = lit * (1.0 - 0.78 * picker_dim);
                            let text_focus = lit * (1.0 - picker_dim);
                            let dip = cc_sub_dips[i];
                            let scale = (1.0 + 0.035 * bg_focus) * dip;
                            let cw = card_w * scale;
                            let ch = sub_card_h * scale;
                            let cx = px + sub_dx + (CC_W - cw) * 0.5;
                            let cy = sub_base_y + i as f32 * (sub_card_h + sub_card_gap) + (sub_card_h - ch) * 0.5;
                            let show_shadow = text_focus > 0.01;

                            let (top_color, bot_color, rim_bright, rim_dim, rim_alpha) = if is_cta {
                                (
                                    [
                                        0.14 + 0.83 * bg_focus,
                                        0.52 + 0.46 * bg_focus,
                                        1.0,
                                        (0.34 + 0.58 * bg_focus) * sub_a * sub_focus_dim,
                                    ],
                                    [
                                        0.06 + 0.85 * bg_focus,
                                        0.40 + 0.52 * bg_focus,
                                        0.96 - 0.01 * bg_focus,
                                        (0.30 + 0.62 * bg_focus) * sub_a * sub_focus_dim,
                                    ],
                                    0.48,
                                    0.20,
                                    (1.0 - bg_focus) * 0.80 * sub_a * sub_focus_dim,
                                )
                            } else {
                                (
                                    [0.97, 0.98, 1.0, (0.10 + 0.82 * bg_focus) * sub_a * sub_focus_dim],
                                    [
                                        0.97 - 0.06 * bg_focus,
                                        0.98 - 0.06 * bg_focus,
                                        1.0 - 0.05 * bg_focus,
                                        (0.08 + 0.84 * bg_focus) * sub_a * sub_focus_dim,
                                    ],
                                    0.30,
                                    0.14,
                                    (1.0 - bg_focus) * 0.65 * sub_a * sub_focus_dim,
                                )
                            };

                            r.draw_sdf_card(&SdfCardParams {
                                rect: [cx, cy, cw, ch],
                                radius: 14.0 * scale,
                                margin: if show_shadow { 12.0 } else { 1.0 },
                                tilt: [0.0, 0.0],
                                top_color,
                                bot_color,
                                fill_alpha: 1.0,
                                sheen_alpha: 0.0,
                                rim_bright,
                                rim_dim,
                                rim_width: 0.8,
                                rim_alpha,
                                shadow_alpha: if show_shadow { 0.42 * text_focus * sub_a } else { 0.0 },
                                shadow_blur: 11.0,
                                shadow_drop_y: 4.0,
                                glow_color: [1.0, 1.0, 1.0],
                                glow_alpha: 0.0,
                            });

                            let title_c = [1.0 - 0.93 * text_focus, 1.0 - 0.93 * text_focus, 1.0 - 0.91 * text_focus, sub_a * sub_focus_dim];
                            let sub_c = if is_cta {
                                [
                                    0.86 - 0.82 * text_focus,
                                    0.94 - 0.52 * text_focus,
                                    1.0 - 0.08 * text_focus,
                                    (0.88 + 0.10 * text_focus) * sub_a * sub_focus_dim,
                                ]
                            } else {
                                [
                                    1.0 - 0.74 * text_focus,
                                    1.0 - 0.73 * text_focus,
                                    1.0 - 0.70 * text_focus,
                                    (0.66 + 0.16 * text_focus) * sub_a * sub_focus_dim,
                                ]
                            };
                            let max_text_w = if trailing.is_some() { card_w - 46.0 } else { card_w - 30.0 };
                            let title = r.atlas.ellipsize(fonts, FontWeight::SemiBold, 14.5, r.scale, raw_title, max_text_w);
                            let subtitle = r.atlas.ellipsize(fonts, FontWeight::Medium, 11.5, r.scale, raw_sub, max_text_w);
                            let tx = cx + 15.0 * scale;
                            let title_y = cy + 10.5 * scale + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * scale;
                            r.draw_text(fonts, FontWeight::SemiBold, 14.5, scale, &title, tx, title_y, -0.1, title_c, 0.0, 0.0);
                            r.draw_text(fonts, FontWeight::Medium, 11.5, scale, &subtitle, tx, title_y + 15.0 * scale, 0.0, sub_c, 0.0, 0.0);

                            if let Some(chev) = trailing {
                                let chev_w = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 14.5, r.scale, chev, 0.0) * scale;
                                let chev_x = cx + cw - 14.0 * scale - chev_w;
                                let ascent_mult = if chev == "⌄" { 0.22 } else { 0.36 };
                                let chev_y = cy + ch * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * ascent_mult * scale;
                                r.draw_text(
                                    fonts,
                                    FontWeight::SemiBold,
                                    14.5,
                                    scale,
                                    chev,
                                    chev_x,
                                    chev_y,
                                    0.0,
                                    [title_c[0], title_c[1], title_c[2], (0.68 + 0.30 * text_focus) * sub_a * sub_focus_dim],
                                    0.0,
                                    0.0,
                                );
                            }
                        }

                        if !is_static && !aerial_installed {
                            let note_y = sub_base_y
                                + cc_sub_items.len() as f32 * (sub_card_h + sub_card_gap)
                                + 10.0
                                + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 11.5);
                            let note_c = [1.0, 1.0, 1.0, 0.56 * sub_a * sub_focus_dim];
                            let line1 = r.atlas.ellipsize(
                                fonts,
                                FontWeight::Medium,
                                11.5,
                                r.scale,
                                "Requiere la app Aerial Views para",
                                CC_W - 48.0,
                            );
                            let line2 = r.atlas.ellipsize(
                                fonts,
                                FontWeight::Medium,
                                11.5,
                                r.scale,
                                "mostrar vídeos 4K en el fondo.",
                                CC_W - 48.0,
                            );
                            r.draw_text(fonts, FontWeight::Medium, 11.5, 1.0, &line1, px + 24.0 + sub_dx, note_y, 0.0, note_c, 0.0, 0.0);
                            r.draw_text(fonts, FontWeight::Medium, 11.5, 1.0, &line2, px + 24.0 + sub_dx, note_y + 15.0, 0.0, note_c, 0.0, 0.0);
                        }
                    }

                    let mode_label = if is_static {
                        "Static Pack"
                    } else if aerial_installed && video_render_mode == VIDEO_MODE_NATIVE_4K {
                        "4K nativo"
                    } else if aerial_installed {
                        "Aerial 1080p"
                    } else {
                        "Aerial Views"
                    };
                    let footer_raw = if app_version.is_empty() {
                        format!("Z-Launcher · {mode_label} · {display_hz} Hz")
                    } else {
                        format!("v{app_version} · {mode_label} · {display_hz} Hz")
                    };
                    let footer = r.atlas.ellipsize(fonts, FontWeight::Medium, 11.5, r.scale, &footer_raw, CC_W - 32.0);
                    let fw = r.atlas.measure_width_dp(fonts, FontWeight::Medium, 11.5, r.scale, &footer, 0.2);
                    r.draw_text(
                        fonts,
                        FontWeight::Medium,
                        11.5,
                        1.0,
                        &footer,
                        px + (CC_W - fw) * 0.5,
                        cc_y + cc_h - 15.0,
                        0.2,
                        [1.0, 1.0, 1.0, 0.45 * cc_alpha],
                        0.0,
                        0.0,
                    );
                }
            }

            // 7c. tvOS 26 Floating Liquid Glass Dropdown Popover (attached to left of Control Center).
            if picker_raw > 0.005 {
                let p_alpha = picker_raw.clamp(0.0, 1.0);
                let p_scale = (0.88 + 0.12 * picker_raw).max(0.5);

                let (count, row_h, row_gap): (usize, f32, f32) = match picker_kind {
                    PickerKind::WallpaperSource => (2, 52.0, 6.0),
                    PickerKind::VideoMode => (2, 52.0, 6.0),
                    PickerKind::Rotation => (4, 38.0, 4.0),
                    PickerKind::Screensaver => (5, 38.0, 4.0),
                };
                let header_h = 36.0;
                let pad_bot = 12.0;
                let pop_h = header_h + count as f32 * row_h + (count - 1) as f32 * row_gap + pad_bot;
                let pw = POP_W * p_scale;
                let ph = pop_h * p_scale;
                let pop_x = (CC_X - 14.0) - pw + (1.0 - picker_raw) * 24.0;
                let max_pop_y = if home_scroll < 1.0 {
                    (DOCK_REST_Y - pop_h - 14.0).max(24.0)
                } else {
                    CANVAS_H - pop_h - 24.0
                };
                let base_pop_y = (picker_anchor_y - 10.0).clamp(24.0, max_pop_y);
                let pop_y = base_pop_y + (pop_h - ph) * 0.5;

                r.draw_glass(&GlassParams {
                    rect: [pop_x, pop_y, pw, ph],
                    radius: 22.0 * p_scale,
                    margin: 16.0 * p_scale,
                    tint: 0.46,
                    alpha: p_alpha,
                    rim_strength: 1.05,
                    shadow_alpha: 0.42,
                    shadow_blur: 18.0 * p_scale,
                    shadow_drop_y: 7.0 * p_scale,
                    sheen_alpha: 0.10,
                    heavy: false,
                });

                if let Some(fonts) = s.fonts.as_ref() {
                    let hdr = match picker_kind {
                        PickerKind::WallpaperSource => "Fuente de fondo",
                        PickerKind::VideoMode => "Modo de vídeo",
                        PickerKind::Rotation => "Rotación automática",
                        PickerKind::Screensaver => "Salvapantallas",
                    };
                    r.draw_text(
                        fonts,
                        FontWeight::Medium,
                        11.5,
                        p_scale,
                        hdr,
                        pop_x + 16.0 * p_scale,
                        pop_y + (14.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 11.5) * 0.85) * p_scale,
                        0.0,
                        [1.0, 1.0, 1.0, 0.62 * p_alpha],
                        0.0,
                        0.0,
                    );
                    r.draw_solid_rect(
                        [pop_x + 16.0 * p_scale, pop_y + 32.0 * p_scale, (POP_W - 32.0) * p_scale, 1.0],
                        [1.0, 1.0, 1.0, 0.14 * p_alpha],
                    );

                    let static_desc = if static_pack_count > 1 {
                        format!("{static_pack_count} fotos 4K listas offline")
                    } else {
                        "Descargar 8 fotos 4K (13 MB)".to_string()
                    };
                    let item_w = POP_W - 24.0;
                    for i in 0..count {
                        let (raw_title, raw_sub, is_selected): (&str, Option<&str>, bool) = match picker_kind {
                            PickerKind::WallpaperSource => {
                                if i == 0 {
                                    (
                                        "Aerial Views",
                                        Some(if aerial_installed {
                                            "Vídeos 4K en movimiento"
                                        } else {
                                            "No instalada · Requiere app"
                                        }),
                                        !is_static,
                                    )
                                } else {
                                    ("Static Pack", Some(static_desc.as_str()), is_static)
                                }
                            }
                            PickerKind::VideoMode => {
                                if i == 0 {
                                    (
                                        "Estándar (1080p)",
                                        Some("Vídeo 1080p · Máxima compatibilidad"),
                                        video_render_mode == VIDEO_MODE_STANDARD,
                                    )
                                } else {
                                    (
                                        "4K nativo (2160p)",
                                        Some("4K real HDMI · Liquid Glass completo"),
                                        video_render_mode == VIDEO_MODE_NATIVE_4K,
                                    )
                                }
                            }
                            PickerKind::Rotation => match i {
                                0 => ("Cada 5 min", None, aerial_interval_min == 5),
                                1 => ("Cada 15 min", None, aerial_interval_min == 15),
                                2 => ("Cada 30 min", None, aerial_interval_min == 30),
                                _ => ("Manual", None, aerial_interval_min == 0),
                            },
                            PickerKind::Screensaver => match i {
                                0 => ("Tras 15 s", None, screensaver_delay_sec == 15),
                                1 => ("Tras 30 s", None, screensaver_delay_sec == 30),
                                2 => ("Tras 1 min", None, screensaver_delay_sec == 60),
                                3 => ("Tras 2 min", None, screensaver_delay_sec == 120),
                                _ => ("Solo manual", None, screensaver_delay_sec == 0),
                            },
                        };

                        let lit = picker_lits[i].clamp(0.0, 1.0);
                        let dip = picker_dips[i];
                        let total_scale = (1.0 + 0.03 * lit) * dip * p_scale;
                        let cw = item_w * total_scale;
                        let ch = row_h * total_scale;
                        let cx = pop_x + (pw - cw) * 0.5;
                        let row_y = pop_y + (header_h + i as f32 * (row_h + row_gap)) * p_scale;
                        let cy = row_y + (row_h * p_scale - ch) * 0.5;
                        let focused = lit >= 0.01;

                        if focused {
                            r.draw_sdf_card(&SdfCardParams {
                                rect: [cx, cy, cw, ch],
                                radius: 13.0 * total_scale,
                                margin: 12.0 * p_scale,
                                tilt: [0.0, 0.0],
                                top_color: [0.97, 0.98, 1.0, 0.92 * lit * p_alpha],
                                bot_color: [0.91, 0.92, 0.95, 0.92 * lit * p_alpha],
                                fill_alpha: 1.0,
                                sheen_alpha: 0.0,
                                rim_bright: 0.0,
                                rim_dim: 0.0,
                                rim_width: 0.0,
                                rim_alpha: 0.0,
                                shadow_alpha: 0.38 * lit * p_alpha,
                                shadow_blur: 11.0 * p_scale,
                                shadow_drop_y: 4.0 * p_scale,
                                glow_color: [1.0, 1.0, 1.0],
                                glow_alpha: 0.0,
                            });
                        }

                        let title_c = [1.0 - 0.93 * lit, 1.0 - 0.93 * lit, 1.0 - 0.91 * lit, p_alpha];
                        let tx = cx + 14.0 * total_scale;
                        let text_max_w = item_w - if is_selected { 44.0 } else { 28.0 };
                        let title = r.atlas.ellipsize(fonts, FontWeight::SemiBold, 14.5, r.scale, raw_title, text_max_w);
                        if let Some(sub) = raw_sub {
                            let sub_c = [
                                1.0 - 0.74 * lit,
                                1.0 - 0.73 * lit,
                                1.0 - 0.70 * lit,
                                (0.68 + 0.14 * lit) * p_alpha,
                            ];
                            let sub_str = r.atlas.ellipsize(fonts, FontWeight::Medium, 11.5, r.scale, sub, text_max_w);
                            let ty = cy + 10.5 * total_scale + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * total_scale;
                            r.draw_text(fonts, FontWeight::SemiBold, 14.5, total_scale, &title, tx, ty, -0.1, title_c, 0.0, 0.0);
                            r.draw_text(fonts, FontWeight::Medium, 11.5, total_scale, &sub_str, tx, ty + 14.5 * total_scale, 0.0, sub_c, 0.0, 0.0);
                        } else {
                            let ty = cy + ch * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * 0.36 * total_scale;
                            r.draw_text(fonts, FontWeight::SemiBold, 14.5, total_scale, &title, tx, ty, -0.1, title_c, 0.0, 0.0);
                        }

                        if is_selected {
                            let check = "✓";
                            let check_w = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 14.5, r.scale, check, 0.0) * total_scale;
                            let check_x = cx + cw - 14.0 * total_scale - check_w;
                            let check_y = cy + ch * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * 0.36 * total_scale;
                            r.draw_text(fonts, FontWeight::SemiBold, 14.5, total_scale, check, check_x, check_y, 0.0, title_c, 0.0, 0.0);
                        }

                        if i + 1 < count {
                            let div_vis = 1.0 - picker_lits[i].max(picker_lits[i + 1]).clamp(0.0, 1.0);
                            if div_vis > 0.02 {
                                let div_y = row_y + (row_h + row_gap * 0.5) * p_scale;
                                r.draw_solid_rect(
                                    [pop_x + 22.0 * p_scale, div_y, (POP_W - 44.0) * p_scale, 1.0],
                                    [1.0, 1.0, 1.0, 0.09 * p_alpha * div_vis],
                                );
                            }
                        }
                    }
                }
            }

            // 6. Centered Apple TV Long-Press Context Menu dialog.
            if menu_raw > 0.005 && !menu_items.is_empty() {
                let scrim_alpha = menu_raw.clamp(0.0, 1.0);
                let m_alpha = scrim_alpha;
                let m_scale = (0.86 + 0.14 * menu_raw).max(0.5);

                // Ultra-cheap flat scrim (zero full-screen SDF overdraw on Mali-G52).
                r.draw_solid_rect(
                    [0.0, 0.0, CANVAS_W, CANVAS_H],
                    [0.0, 0.0, 0.0, 0.44 * scrim_alpha],
                );

                let count = menu_items.len();
                let header_h = 56.0;
                let mh = header_h + count as f32 * MENU_ITEM_H + (count.saturating_sub(1)) as f32 * MENU_ITEM_GAP + 24.0;
                let mw = MENU_W * m_scale;
                let smh = mh * m_scale;
                let mx = (CANVAS_W - mw) * 0.5;
                let my = (CANVAS_H - smh) * 0.5 + (1.0 - menu_raw) * 10.0;

                r.draw_glass(&GlassParams {
                    rect: [mx, my, mw, smh],
                    radius: 26.0 * m_scale,
                    margin: 28.0 * m_scale,
                    tint: 0.50,
                    alpha: m_alpha,
                    rim_strength: 1.0,
                    shadow_alpha: 0.36,
                    shadow_blur: 24.0 * m_scale,
                    shadow_drop_y: 8.0 * m_scale,
                    sheen_alpha: 0.08,
                    heavy: false,
                });

                if let Some(fonts) = s.fonts.as_ref() {
                    let title = r.atlas.ellipsize(fonts, FontWeight::SemiBold, 17.0, r.scale, &menu_label, MENU_W - 44.0);
                    let tw = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 17.0, r.scale, &title, -0.2) * m_scale;
                    let ty = my + (18.0 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 17.0)) * m_scale;
                    r.draw_text(
                        fonts,
                        FontWeight::SemiBold,
                        17.0,
                        m_scale,
                        &title,
                        mx + (mw - tw) * 0.5,
                        ty,
                        -0.2,
                        [1.0, 1.0, 1.0, m_alpha],
                        0.0,
                        0.0,
                    );

                    // Divider under header (flat solid shader).
                    r.draw_solid_rect(
                        [mx + 20.0 * m_scale, my + 48.0 * m_scale, (MENU_W - 40.0) * m_scale, 1.0],
                        [1.0, 1.0, 1.0, 0.14 * m_alpha],
                    );

                    let item_w = MENU_W - 40.0;
                    for (i, &action) in menu_items.iter().enumerate() {
                        let lit = menu_lits[i].clamp(0.0, 1.0);
                        let dip = menu_dips[i];
                        let item_scale = (1.0 + 0.035 * lit) * dip;
                        let total_scale = item_scale * m_scale;
                        let cw = item_w * total_scale;
                        let ch = MENU_ITEM_H * total_scale;
                        let cx = mx + (mw - cw) * 0.5;
                        let row_y = my + (header_h + 6.0 + i as f32 * (MENU_ITEM_H + MENU_ITEM_GAP)) * m_scale;
                        let cy = row_y + (MENU_ITEM_H * m_scale - ch) * 0.5;
                        let focused = lit >= 0.01;

                        let is_destructive = action == MenuAction::Uninstall;
                        let top_c = [0.97, 0.98, 1.0, (0.09 + 0.83 * lit) * m_alpha];
                        let bot_c = [
                            0.97 - 0.06 * lit,
                            0.98 - 0.06 * lit,
                            1.0 - 0.05 * lit,
                            (0.07 + 0.85 * lit) * m_alpha,
                        ];
                        r.draw_sdf_card(&SdfCardParams {
                            rect: [cx, cy, cw, ch],
                            radius: 13.0 * total_scale,
                            margin: if focused { 20.0 * m_scale } else { 1.0 },
                            tilt: [0.0, 0.0],
                            top_color: top_c,
                            bot_color: bot_c,
                            fill_alpha: 1.0,
                            sheen_alpha: 0.0,
                            rim_bright: 0.28,
                            rim_dim: 0.12,
                            rim_width: 0.8,
                            rim_alpha: (1.0 - lit) * 0.60 * m_alpha,
                            shadow_alpha: if focused { 0.48 * lit * m_alpha } else { 0.0 },
                            shadow_blur: 16.0 * m_scale,
                            shadow_drop_y: 5.0 * m_scale,
                            glow_color: [1.0, 1.0, 1.0],
                            glow_alpha: 0.0,
                        });

                        let text_c = if is_destructive {
                            [1.0 - 0.14 * lit, 0.42 - 0.26 * lit, 0.42 - 0.26 * lit, m_alpha]
                        } else {
                            [1.0 - 0.93 * lit, 1.0 - 0.93 * lit, 1.0 - 0.91 * lit, m_alpha]
                        };
                        let label = action.label();
                        let lw = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 14.5, r.scale, label, -0.1) * total_scale;
                        let lx = cx + (cw - lw) * 0.5;
                        let ly = cy + ch * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * 0.36 * total_scale;
                        r.draw_text(fonts, FontWeight::SemiBold, 14.5, total_scale, label, lx, ly, -0.1, text_c, 0.0, 0.0);
                    }
                }
            }

            // 8. First-launch Onboarding Liquid Glass modal.
            if onb_raw > 0.005 {
                let onb_draw = s.onboarding.draw_data(
                    is_system_default,
                    accessibility_state,
                    wallpaper_source,
                    aerial_installed,
                    static_pack_count,
                    s.wallpaper_status.clone(),
                );
                draw_onboarding(r, s.fonts.as_ref(), &onb_draw);
            }

            let tex_count = r.tile_textures.len();
            let has_bg = r.has_backdrop;
            let glitch_drops = s.backdrop_glitch_drops;
            let video_driving = !external_4k_active
                && s.video_rendering
                && wallpaper_source == WALLPAPER_AERIAL
                && overlay_open < 0.995;
            let ambient_blur_anim = !video_driving && (dock_tint_animating || r.blur_blend < 0.999);
            let needs_more = ui_animating
                || ambient_blur_anim
                || mode == Mode::MoveDock
                || mode == Mode::MoveGrid
                || !s.pending_tiles.is_empty()
                || s.pending_wallpaper.is_some()
                || s.backdrop_dirty
                || r.wallpaper_blend < 0.999
                || r.blur_mix_dirty
                || update_state == UPDATE_DOWNLOADING;
            drop(s);

            let cpu_ms = cpu_start.elapsed().as_secs_f32() * 1000.0;
            self.record_telemetry(now_ns, raw_dt * 1000.0, cpu_ms, tex_count, has_bg, glitch_drops);
            needs_more
        }
    }

    fn record_telemetry(
        &self,
        now_ns: u64,
        frame_ms: f32,
        cpu_ms: f32,
        tex_count: usize,
        has_bg: bool,
        glitch_drops: u32,
    ) {
        let mut tel = self.telemetry.lock().unwrap();
        if tel.window_start_ns == 0 {
            tel.window_start_ns = now_ns;
        }
        if frame_ms <= 100.0 {
            tel.frame_times_ms.push(frame_ms);
        }
        tel.cpu_times_ms.push(cpu_ms);
        if now_ns.saturating_sub(tel.window_start_ns) >= 5_000_000_000 {
            let n = tel.frame_times_ms.len();
            if n > 0 {
                let sum: f32 = tel.frame_times_ms.iter().sum();
                let avg = sum / n as f32;
                let cpu_sum: f32 = tel.cpu_times_ms.iter().sum();
                let avg_cpu = cpu_sum / n as f32;
                let mut sorted = tel.frame_times_ms.clone();
                sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let p95 = sorted[(n * 95 / 100).min(n - 1)];
                let fps = 1000.0 / avg.max(0.01);
                info!(
                    "PERF frames={n} fps={fps:.1} avg={avg:.2}ms p95={p95:.2}ms cpu={avg_cpu:.2}ms tile_tex={tex_count} blur_ready={has_bg} glitches_filtered={glitch_drops}"
                );
            }
            tel.frame_times_ms.clear();
            tel.cpu_times_ms.clear();
            tel.window_start_ns = now_ns;
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_tile_grid(
    r: &mut Renderer,
    fonts: Option<&FontPack>,
    tiles: &[TileState],
    active_idx: usize,
    top_y: f32,
    row_pitch: f32,
    scroll: f32,
    alpha: f32,
    show_label: bool,
    moving: bool,
    move_time: f32,
    glow_mode: i32,
    open_factor: f32,
) {
    let slide_y = (1.0 - open_factor) * 26.0;
    for pass in 0..2 {
        for (i, t) in tiles.iter().enumerate() {
            let lit = t.lit.value;
            let is_top = i == active_idx && lit > 0.02;
            if (pass == 0 && is_top) || (pass == 1 && !is_top) {
                continue;
            }
            let col = i % COLS;
            let row = i / COLS;
            let tx = START_X + col as f32 * (TILE_W + TILE_GAP_X);
            let ty = top_y + row as f32 * row_pitch - scroll + slide_y;
            if ty + TILE_H < -24.0 || ty > CANVAS_H + 24.0 {
                continue;
            }
            let move_dim = if moving && i != active_idx { 0.42 } else { 1.0 };
            let (tile_tilt, extra_scale) = if moving && i == active_idx {
                (
                    [(move_time * 10.0).sin() * 0.14, (move_time * 7.5).cos() * 0.08],
                    1.04,
                )
            } else {
                ([t.tilt_x.value, t.tilt_y.value], 1.0)
            };
            draw_app_tile(
                r,
                fonts,
                &t.package_name,
                &t.label,
                tx,
                ty,
                TILE_W,
                TILE_H,
                lit,
                t.dip.value * extra_scale,
                tile_tilt,
                t.accent,
                t.fill,
                if moving && i == active_idx { 2 } else { glow_mode },
                alpha * move_dim,
            );
            // Smooth per-tile label crossfade driven by each tile's own `lit` spring.
            if show_label && lit > 0.02 {
                if let Some(fonts) = fonts {
                    let label = r.atlas.ellipsize(
                        fonts,
                        FontWeight::Medium,
                        13.0,
                        r.scale,
                        &t.label,
                        TILE_W + 18.0,
                    );
                    let w = r.atlas.measure_width_dp(fonts, FontWeight::Medium, 13.0, r.scale, &label, 0.0);
                    let la = lit.clamp(0.0, 1.0) * alpha * open_factor;
                    let lx = tx + (TILE_W - w) * 0.5;
                    let ly = ty + TILE_H + 14.0 + (1.0 - lit.clamp(0.0, 1.0)) * -3.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 13.0);
                    r.draw_text(
                        fonts,
                        FontWeight::Medium,
                        13.0,
                        1.0,
                        &label,
                        lx,
                        ly,
                        0.0,
                        [1.0, 1.0, 1.0, la],
                        0.50,
                        1.4,
                    );
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_app_tile(
    r: &mut Renderer,
    fonts: Option<&FontPack>,
    pkg: &str,
    label: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    lit: f32,
    dip: f32,
    tilt: [f32; 2],
    accent: [f32; 3],
    fill: bool,
    glow_mode: i32,
    alpha: f32,
) {
    let focused = lit >= 0.01;
    if !focused && fill {
        if let Some(tex) = r.tile_textures.get(pkg) {
            r.draw_fast_tile(tex, [x, y, w, h], TILE_CORNER, alpha);
            return;
        }
    }
    let scale = (1.0 + FOCUS_GROWTH * lit) * dip;
    let sw = w * scale;
    let sh = h * scale;
    let sx = x + (w - sw) * 0.5;
    let sy = y + (h - sh) * 0.5;
    let radius = TILE_CORNER * scale;

    let (glow_color, glow_alpha, shadow_alpha, shadow_blur, shadow_drop_y, margin) = if !focused {
        ([1.0, 1.0, 1.0], 0.0, 0.38 * alpha, 10.0, 3.0, 12.0)
    } else {
        match glow_mode {
            1 => (accent, 0.85 * lit * alpha, (0.38 + 0.12 * lit) * alpha, 10.0 + 20.0 * lit, 3.0 + 7.0 * lit, 12.0 + 26.0 * lit),
            2 => ([1.0, 1.0, 1.0], 0.0, (0.38 + 0.08 * lit) * alpha, 10.0 + 8.0 * lit, 3.0 + 2.0 * lit, 12.0 + 12.0 * lit),
            _ => ([1.0, 1.0, 1.0], 0.0, (0.38 + 0.14 * lit) * alpha, 10.0 + 22.0 * lit, 3.0 + 7.0 * lit, 12.0 + 26.0 * lit),
        }
    };
    let glass_specular = if focused && glow_mode != 2 { lit } else { 0.0 };

    let has_full_bleed_tex = fill && r.tile_textures.contains_key(pkg);
    r.draw_sdf_card(&SdfCardParams {
        rect: [sx, sy, sw, sh],
        radius,
        margin,
        tilt,
        top_color: [0.34, 0.34, 0.38, 0.44 * alpha],
        bot_color: [0.22, 0.22, 0.26, 0.44 * alpha],
        fill_alpha: if has_full_bleed_tex { 0.0 } else { 1.0 },
        sheen_alpha: 0.10 * glass_specular * alpha,
        rim_bright: 0.52,
        rim_dim: 0.16,
        rim_width: 1.0,
        rim_alpha: glass_specular * alpha,
        shadow_alpha,
        shadow_blur,
        shadow_drop_y,
        glow_color,
        glow_alpha,
    });

    if let Some(tex) = r.tile_textures.get(pkg) {
        if fill {
            r.draw_texture_rect(tex, [sx, sy, sw, sh], radius, alpha, glass_specular, tilt, true);
        } else {
            let max_w = sw * (1.0 - 2.0 * ART_PAD_X);
            let max_h = sh * (1.0 - 2.0 * ART_PAD_Y);
            let aspect = tex.width as f32 / tex.height.max(1) as f32;
            let (iw, ih) = if aspect > max_w / max_h.max(1.0) {
                (max_w, max_w / aspect)
            } else {
                (max_h * aspect, max_h)
            };
            r.draw_texture_rect(
                tex,
                [sx + (sw - iw) * 0.5, sy + (sh - ih) * 0.5, iw, ih],
                0.0,
                alpha,
                glass_specular,
                tilt,
                false,
            );
        }
    } else if let Some(fonts) = fonts {
        let short = r.atlas.ellipsize(fonts, FontWeight::Medium, 13.0, r.scale, label, sw - 16.0);
        let tw = r.atlas.measure_width_dp(fonts, FontWeight::Medium, 13.0, r.scale, &short, 0.0);
        let tx = sx + (sw - tw) * 0.5;
        let ty = sy + sh * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 13.0) * 0.35;
        r.draw_text(
            fonts,
            FontWeight::Medium,
            13.0,
            1.0,
            &short,
            tx,
            ty,
            0.0,
            [1.0, 1.0, 1.0, 0.92 * alpha],
            0.4,
            1.0,
        );
    }
}

#[cfg(test)]
mod wallpaper_tests {
    use super::*;

    #[test]
    fn changing_source_discards_the_video_and_its_dock_sample() {
        let engine = Engine::new();
        engine.set_aerial_installed(true);
        {
            let mut s = engine.state.lock().unwrap();
            s.video_rendering = true;
            s.wallpaper_alpha.snap(0.0);
        }
        engine.submit_backdrop_slice(&[128; 16 * 9 * 4], 16, 9);
        engine.set_wallpaper_mode(WALLPAPER_STATIC, String::new(), 1);
        engine.set_wallpaper_mode(WALLPAPER_AERIAL, String::new(), 1);
        let s = engine.state.lock().unwrap();
        assert_eq!(s.wallpaper_alpha.value, 1.0);
        assert!(!s.video_rendering);
        assert!(!s.backdrop_dirty);
    }

    #[test]
    fn no_renderer_keeps_the_startup_wallpaper() {
        let engine = Engine::new();
        engine.set_aerial_installed(true);
        engine.video_frame(1, [0.0; 16], 1);
        let s = engine.state.lock().unwrap();
        assert!(!s.video_rendering);
        assert_eq!(s.wallpaper_alpha.value, 1.0);
    }
}

#[cfg(test)]
mod screensaver_tests {
    use super::*;

    fn engine_with_apps() -> Engine {
        let engine = Engine::new();
        engine.set_apps(
            vec!["com.example.one".to_string(), "com.example.two".to_string()],
            vec!["One".to_string(), "Two".to_string()],
            vec!["com.example.grid".to_string()],
            vec!["Grid".to_string()],
            vec![],
            vec![],
        );
        engine
    }

    #[test]
    fn back_on_dock_enters_screensaver_only_on_initial_press() {
        let engine = engine_with_apps();
        let repeated = engine.on_key_event(KEYCODE_BACK, ACTION_DOWN, 1, false);
        assert_eq!(repeated, KEY_HANDLED);
        assert_eq!(engine.state.lock().unwrap().mode, Mode::Dock);

        let initial = engine.on_key_event(KEYCODE_BACK, ACTION_DOWN, 0, false);
        assert_eq!(initial, KEY_BACK);
        let s = engine.state.lock().unwrap();
        assert_eq!(s.mode, Mode::Screensaver);
        assert_eq!(s.screensaver_hide.target, 1.0);
    }

    #[test]
    fn auto_idle_respects_mode_delay_press_and_interactive_resets() {
        let engine = engine_with_apps();
        engine.set_prefs(0, true, 5, 15);

        // Disabled when delay is 0.
        {
            let mut s = engine.state.lock().unwrap();
            s.screensaver_delay_sec = 0;
            s.advance_idle(100.0);
            assert_eq!(s.mode, Mode::Dock);
            s.screensaver_delay_sec = 15;
        }

        // Does not trigger in Grid, ControlCenter, or Onboarding.
        for blocked_mode in [Mode::Grid, Mode::ControlCenter, Mode::Onboarding] {
            let mut s = engine.state.lock().unwrap();
            s.mode = blocked_mode;
            s.advance_idle(30.0);
            assert_eq!(s.mode, blocked_mode);
            assert_eq!(s.idle_secs, 0.0);
        }

        // Does not trigger while a select press is held.
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::Dock;
            s.press_down_mode = Some(Mode::Dock);
            s.advance_idle(30.0);
            assert_eq!(s.mode, Mode::Dock);
            assert_eq!(s.idle_secs, 0.0);
            s.press_down_mode = None;
        }

        // Interactive key press resets idle timer; unhandled hardware key does not.
        {
            let mut s = engine.state.lock().unwrap();
            s.advance_idle(10.0);
            assert!((s.idle_secs - 10.0).abs() < 1e-4);
        }
        assert_eq!(engine.on_key_event(24, ACTION_DOWN, 0, false), KEY_UNHANDLED);
        assert!((engine.state.lock().unwrap().idle_secs - 10.0).abs() < 1e-4);

        assert_eq!(engine.on_key_event(KEYCODE_DPAD_RIGHT, ACTION_DOWN, 0, false), KEY_TICK);
        assert_eq!(engine.state.lock().unwrap().idle_secs, 0.0);

        // Triggers once idle reaches screensaver_delay_sec.
        {
            let mut s = engine.state.lock().unwrap();
            s.advance_idle(14.9);
            assert_eq!(s.mode, Mode::Dock);
            s.advance_idle(0.2);
            assert_eq!(s.mode, Mode::Screensaver);
            assert_eq!(s.idle_secs, 0.0);
        }
    }

    #[test]
    fn keys_in_screensaver_skip_wake_or_pass_through() {
        let engine = engine_with_apps();
        assert_eq!(engine.on_key_event(KEYCODE_BACK, ACTION_DOWN, 0, false), KEY_BACK);

        // Right & Media Next skip wallpaper without waking.
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_RIGHT, ACTION_DOWN, 0, false), KEY_NEXT_AERIAL);
        assert_eq!(engine.state.lock().unwrap().mode, Mode::Screensaver);
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_RIGHT, ACTION_DOWN, 1, false), KEY_HANDLED);
        assert_eq!(engine.state.lock().unwrap().mode, Mode::Screensaver);
        assert_eq!(engine.on_key_event(KEYCODE_MEDIA_NEXT, ACTION_DOWN, 0, false), KEY_NEXT_AERIAL);
        assert_eq!(engine.state.lock().unwrap().mode, Mode::Screensaver);

        // Unhandled hardware key (e.g. VOLUME_UP=24) passes through without waking.
        assert_eq!(engine.on_key_event(24, ACTION_DOWN, 0, false), KEY_UNHANDLED);
        assert_eq!(engine.state.lock().unwrap().mode, Mode::Screensaver);

        // OK wakes without launching an app on subsequent ACTION_UP.
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_TICK_SMALL);
        assert_eq!(engine.state.lock().unwrap().mode, Mode::Dock);
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false), KEY_HANDLED);
        assert_eq!(engine.take_pending_launch(), None);

        // Up/Down/Left/Back/Menu wake directly to Dock without triggering secondary navigation.
        for key in [
            KEYCODE_DPAD_UP,
            KEYCODE_DPAD_DOWN,
            KEYCODE_DPAD_LEFT,
            KEYCODE_BACK,
            KEYCODE_MENU,
        ] {
            assert_eq!(engine.on_key_event(KEYCODE_BACK, ACTION_DOWN, 0, false), KEY_BACK);
            assert_eq!(engine.state.lock().unwrap().mode, Mode::Screensaver);
            assert_eq!(engine.on_key_event(key, ACTION_DOWN, 0, false), KEY_TICK_SMALL);
            assert_eq!(engine.state.lock().unwrap().mode, Mode::Dock);
        }
    }

    #[test]
    fn video_active_and_lifecycle_methods_handle_screensaver() {
        let engine = engine_with_apps();
        engine.set_aerial_installed(true);
        engine.on_key_event(KEYCODE_BACK, ACTION_DOWN, 0, false);
        assert!(engine.is_video_active());

        engine.set_wallpaper_mode(WALLPAPER_STATIC, "Static Pack".to_string(), 8);
        assert!(!engine.is_video_active());

        engine.on_resume();
        {
            let s = engine.state.lock().unwrap();
            assert_eq!(s.mode, Mode::Dock);
            assert_eq!(s.idle_secs, 0.0);
        }

        engine.on_key_event(KEYCODE_BACK, ACTION_DOWN, 0, false);
        assert_eq!(engine.state.lock().unwrap().mode, Mode::Screensaver);
        engine.on_home_pressed();
        let s = engine.state.lock().unwrap();
        assert_eq!(s.mode, Mode::Dock);
        assert_eq!(s.idle_secs, 0.0);
    }

    #[test]
    fn screensaver_spring_enters_slowly_without_overshoot_and_wakes_snappily() {
        let engine = engine_with_apps();
        engine.on_key_event(KEYCODE_BACK, ACTION_DOWN, 0, false);
        let mut max_val = 0.0f32;
        {
            let mut s = engine.state.lock().unwrap();
            assert_eq!(s.screensaver_hide.stiffness, 22.0);
            assert_eq!(s.screensaver_hide.damping, 9.8);
            assert_eq!(s.screensaver_hide.target, 1.0);
            for _ in 0..240 {
                s.screensaver_hide.step(1.0 / 60.0);
                max_val = max_val.max(s.screensaver_hide.value);
            }
            assert!(max_val <= 1.001, "overshoot detected: max_val={max_val}");
            assert!((s.screensaver_hide.value - 1.0).abs() < 0.01);
        }

        engine.on_key_event(KEYCODE_DPAD_UP, ACTION_DOWN, 0, false);
        {
            let mut s = engine.state.lock().unwrap();
            assert_eq!(s.screensaver_hide.stiffness, 210.0);
            assert_eq!(s.screensaver_hide.damping, 29.5);
            assert_eq!(s.screensaver_hide.target, 0.0);
            for _ in 0..60 {
                s.screensaver_hide.step(1.0 / 60.0);
            }
            assert!(s.screensaver_hide.value.abs() < 0.01);
        }
    }

    #[test]
    fn control_center_screensaver_picker_updates_delay_and_return_codes() {
        let engine = engine_with_apps();
        engine.set_aerial_installed(true);
        assert_eq!(engine.get_screensaver_delay_sec(), 30);

        {
            let s = engine.state.lock().unwrap();
            assert!(s.cc_sub_items().contains(&WallpaperSubItem::Screensaver));
        }

        // Verify picker opens and each index maps to expected delay.
        let expected = [(0, 15), (1, 30), (2, 60), (3, 120), (4, 0)];
        for (idx, sec) in expected {
            {
                let mut s = engine.state.lock().unwrap();
                s.mode = Mode::ControlCenter;
                s.cc_page = ControlCenterPage::Wallpaper;
                s.cc_sub_idx = s
                    .cc_sub_items()
                    .iter()
                    .position(|&it| it == WallpaperSubItem::Screensaver)
                    .unwrap();
            }
            assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_HANDLED);
            assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false), KEY_PUSH);
            {
                let mut s = engine.state.lock().unwrap();
                assert_eq!(s.mode, Mode::ControlCenterPicker);
                assert_eq!(s.picker_kind, PickerKind::Screensaver);
                s.picker_idx = idx;
            }
            let prev = engine.get_screensaver_delay_sec();
            assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_HANDLED);
            let code = engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false);
            let expected_code = if sec == prev { KEY_CLICK } else { KEY_TOGGLE_SCREENSAVER };
            assert_eq!(code, expected_code);
            assert_eq!(engine.get_screensaver_delay_sec(), sec);
            assert_eq!(engine.state.lock().unwrap().mode, Mode::ControlCenter);
        }

        // Selecting the same delay (0) again returns KEY_CLICK.
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::ControlCenterPicker;
            s.picker_kind = PickerKind::Screensaver;
            s.picker_idx = 4;
        }
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_HANDLED);
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false), KEY_CLICK);
    }
}

#[cfg(test)]
mod onboarding_tests {
    use super::*;
    use crate::onboarding::OnboardingFocus;

    #[test]
    fn system_default_focuses_continue_even_when_accessibility_restricted_or_off() {
        for acc_state in [ACCESSIBILITY_OFF, ACCESSIBILITY_RESTRICTED] {
            let engine = Engine::new();
            engine.set_device_status(true, acc_state, 60);
            engine.set_onboarding_active(true);
            assert_eq!(
                engine.state.lock().unwrap().onboarding.focus,
                OnboardingFocus::ContinueFromDefault,
            );
        }

        let engine = Engine::new();
        engine.set_device_status(false, ACCESSIBILITY_RESTRICTED, 60);
        engine.set_onboarding_active(true);
        assert_eq!(
            engine.state.lock().unwrap().onboarding.focus,
            OnboardingFocus::DefaultLauncherCard,
        );
        engine.set_device_status(true, ACCESSIBILITY_RESTRICTED, 60);
        assert_eq!(
            engine.state.lock().unwrap().onboarding.focus,
            OnboardingFocus::ContinueFromDefault,
        );
    }

    #[test]
    fn restricted_non_default_can_navigate_to_accessibility_card_and_trigger_action() {
        let engine = Engine::new();
        engine.set_device_status(false, ACCESSIBILITY_RESTRICTED, 60);
        engine.set_onboarding_active(true);
        assert_eq!(
            engine.state.lock().unwrap().onboarding.focus,
            OnboardingFocus::DefaultLauncherCard,
        );

        assert_eq!(engine.on_key_event(KEYCODE_DPAD_RIGHT, ACTION_DOWN, 0, false), KEY_TICK_SMALL);
        assert_eq!(
            engine.state.lock().unwrap().onboarding.focus,
            OnboardingFocus::AccessibilityCard,
        );
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_HANDLED);
        assert_eq!(
            engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false),
            KEY_OPEN_ACCESSIBILITY,
        );
    }
}

#[cfg(test)]
mod pacing_tests {
    use super::*;

    fn step_state_springs(engine: &Engine, dt: f32) -> bool {
        let mut s = engine.state.lock().unwrap();
        let mut animating = s.dock_scroll.step(dt);
        animating |= s.home_scroll.step(dt);
        animating |= s.hidden_scroll.step(dt);
        animating |= s.hidden_open.step(dt);
        animating |= s.cc_open.step(dt);
        animating |= s.cc_subpage_anim.step(dt);
        animating |= s.picker_open.step(dt);
        animating |= s.menu_open.step(dt);
        animating |= s.screensaver_hide.step(dt);
        animating |= s.onboarding.step_springs(dt);
        animating |= s.dock_tint.step(dt);
        animating |= s.wallpaper_alpha.step(dt);
        let SharedState { dock, grid, hidden, cc_lit, cc_dip, cc_sub_lit, cc_sub_dip, picker_lit, picker_dip, menu_lit, menu_dip, .. } = &mut *s;
        for t in dock.iter_mut().chain(grid.iter_mut()).chain(hidden.iter_mut()) {
            animating |= t.lit.step(dt);
            animating |= t.dip.step(dt);
            animating |= t.tilt_x.step(dt);
            animating |= t.tilt_y.step(dt);
        }
        for i in 0..CC_MAX_ITEMS {
            animating |= cc_lit[i].step(dt);
            animating |= cc_dip[i].step(dt);
        }
        for i in 0..CC_SUB_MAX_ITEMS {
            animating |= cc_sub_lit[i].step(dt);
            animating |= cc_sub_dip[i].step(dt);
        }
        for i in 0..PICKER_MAX_ITEMS {
            animating |= picker_lit[i].step(dt);
            animating |= picker_dip[i].step(dt);
        }
        for i in 0..MENU_MAX_ITEMS {
            animating |= menu_lit[i].step(dt);
            animating |= menu_dip[i].step(dt);
        }
        animating
    }

    #[test]
    fn spring_activity_settles_and_reactivates_on_key_event() {
        let engine = Engine::new();
        engine.set_apps(
            vec!["com.example.a".to_string(), "com.example.b".to_string()],
            vec!["A".to_string(), "B".to_string()],
            vec![],
            vec![],
            vec![],
            vec![],
        );
        for _ in 0..180 {
            let _ = step_state_springs(&engine, 1.0 / 60.0);
        }
        assert!(!step_state_springs(&engine, 1.0 / 60.0));

        assert_eq!(engine.on_key_event(KEYCODE_DPAD_RIGHT, ACTION_DOWN, 0, false), KEY_TICK);
        assert!(step_state_springs(&engine, 1.0 / 60.0));
        for _ in 0..180 {
            let _ = step_state_springs(&engine, 1.0 / 60.0);
        }
        assert!(!step_state_springs(&engine, 1.0 / 60.0));
    }

    #[test]
    fn idle_gap_triggers_screensaver_without_teleporting_animation() {
        let engine = Engine::new();
        engine.set_prefs(0, true, 5, 15);
        engine.set_apps(
            vec!["com.example.a".to_string()],
            vec!["A".to_string()],
            vec![],
            vec![],
            vec![],
            vec![],
        );
        // Simulate a 16-second idle gap (raw_dt > 0.1 -> anim_dt=1/60, idle_dt=16.0).
        let raw_dt = 16.0f32;
        let anim_dt = if raw_dt > 0.1 { 1.0 / 60.0 } else { raw_dt.clamp(0.001, 0.05) };
        let idle_dt = raw_dt.clamp(0.0, 300.0);
        {
            let mut s = engine.state.lock().unwrap();
            s.advance_idle(idle_dt);
            s.backdrop_defer_secs = (s.backdrop_defer_secs - anim_dt).max(0.0);
            assert_eq!(s.mode, Mode::Screensaver);
        }
        let still_animating = step_state_springs(&engine, anim_dt);
        assert!(still_animating);
        let hide_val = engine.state.lock().unwrap().screensaver_hide.value;
        assert!(hide_val > 0.0 && hide_val < 0.2, "unexpected jump: {hide_val}");
    }

    #[test]
    fn backdrop_defer_arms_on_key_input_and_decays() {
        let engine = Engine::new();
        engine.set_apps(
            vec!["com.example.a".to_string(), "com.example.b".to_string()],
            vec!["A".to_string(), "B".to_string()],
            vec![],
            vec![],
            vec![],
            vec![],
        );
        assert_eq!(engine.state.lock().unwrap().backdrop_defer_secs, 0.0);

        assert_eq!(engine.on_key_event(KEYCODE_DPAD_RIGHT, ACTION_DOWN, 0, false), KEY_TICK);
        assert!((engine.state.lock().unwrap().backdrop_defer_secs - 0.85).abs() < 1e-5);

        // Partially decay for 25 frames (~0.42s) — still deferred.
        {
            let mut s = engine.state.lock().unwrap();
            for _ in 0..25 {
                s.backdrop_defer_secs = (s.backdrop_defer_secs - (1.0 / 60.0)).max(0.0);
            }
            assert!(s.backdrop_defer_secs > 0.0);
        }

        // Decay remaining 30 frames (~0.50s) — fully cleared to 0.0.
        {
            let mut s = engine.state.lock().unwrap();
            for _ in 0..30 {
                s.backdrop_defer_secs = (s.backdrop_defer_secs - (1.0 / 60.0)).max(0.0);
            }
            assert_eq!(s.backdrop_defer_secs, 0.0);
        }

        // Waking from Screensaver also arms backdrop_defer_secs.
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::Screensaver;
        }
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_LEFT, ACTION_DOWN, 0, false), KEY_TICK_SMALL);
        assert!((engine.state.lock().unwrap().backdrop_defer_secs - 0.85).abs() < 1e-5);
    }

    #[test]
    fn backdrop_defer_uses_wall_clock_elapsed_and_idle_dt() {
        let engine = Engine::new();
        *engine.last_frame_ns.lock().unwrap() = 1_000_000_000;
        {
            let mut s = engine.state.lock().unwrap();
            s.backdrop_defer_secs = 0.45;
            assert!((engine.effective_backdrop_defer_secs(&s, 1_200_000_000) - 0.25).abs() < 1e-5);
            assert_eq!(engine.effective_backdrop_defer_secs(&s, 1_650_000_000), 0.0);

            // A 650 ms idle gap clears remaining defer in one wakeup (unlike clamped ambient_dt).
            let raw_dt = 0.65f32;
            let (ambient_dt, _) = compute_frame_dts(raw_dt, 60, false);
            assert!((ambient_dt - 1.0 / 60.0).abs() < 1e-5);
            let idle_dt = raw_dt.clamp(0.0, 300.0);
            s.backdrop_defer_secs = (s.backdrop_defer_secs - idle_dt).max(0.0);
            assert_eq!(s.backdrop_defer_secs, 0.0);
        }
    }

    #[test]
    fn wake_from_24fps_clamps_ui_dt_to_nominal_frame() {
        let (ambient_dt, ui_dt) = compute_frame_dts(0.050, 60, true);
        assert!((ambient_dt - 0.050).abs() < 1e-6);
        assert!((ui_dt - (1.0 / 60.0)).abs() < 1e-6);

        let (idle_amb, idle_ui) = compute_frame_dts(0.050, 60, false);
        assert!((idle_amb - 0.050).abs() < 1e-6);
        assert!((idle_ui - 0.050).abs() < 1e-6);
    }

    #[test]
    fn grid_scroll_settles_completely_within_two_seconds() {
        let engine = Engine::new();
        let dock_pkgs = vec!["com.example.d0".to_string(), "com.example.d1".to_string()];
        let dock_labels = vec!["D0".to_string(), "D1".to_string()];
        let grid_pkgs: Vec<String> = (0..12).map(|i| format!("com.example.g{i}")).collect();
        let grid_labels: Vec<String> = (0..12).map(|i| format!("G{i}")).collect();
        engine.set_apps(dock_pkgs, dock_labels, grid_pkgs, grid_labels, vec![], vec![]);

        assert_eq!(engine.on_key_event(KEYCODE_DPAD_DOWN, ACTION_DOWN, 0, false), KEY_TICK);
        assert_eq!(engine.state.lock().unwrap().mode, Mode::Grid);
        for _ in 0..120 {
            let _ = step_state_springs(&engine, 1.0 / 60.0);
        }
        assert!(!step_state_springs(&engine, 1.0 / 60.0));
        let scroll = engine.state.lock().unwrap().home_scroll.value;
        assert_eq!((scroll - DOCK_SCROLL_DIST).abs(), 0.0, "home_scroll={scroll}");
    }
}

#[cfg(test)]
mod native_4k_video_tests {
    use super::*;

    fn engine_with_dock() -> Engine {
        let engine = Engine::new();
        engine.set_aerial_installed(true);
        engine.set_apps(
            vec!["com.example.one".to_string(), "com.example.two".to_string()],
            vec!["One".to_string(), "Two".to_string()],
            vec!["com.example.grid".to_string()],
            vec!["Grid".to_string()],
            vec![],
            vec![],
        );
        engine
    }

    #[test]
    fn cc_sub_items_shows_video_mode_only_when_aerial_and_supported() {
        let engine = engine_with_dock();
        engine.set_video_render_mode(VIDEO_MODE_STANDARD, false);
        assert!(!engine.state.lock().unwrap().cc_sub_items().contains(&WallpaperSubItem::VideoMode));

        engine.set_video_render_mode(VIDEO_MODE_STANDARD, true);
        let items = engine.state.lock().unwrap().cc_sub_items();
        assert_eq!(items.get(1), Some(&WallpaperSubItem::VideoMode));

        engine.set_wallpaper_mode(WALLPAPER_STATIC, "Static Pack".to_string(), 8);
        assert!(!engine.state.lock().unwrap().cc_sub_items().contains(&WallpaperSubItem::VideoMode));

        engine.set_wallpaper_mode(WALLPAPER_AERIAL, "Aerial Views".to_string(), 8);
        engine.set_aerial_installed(false);
        assert!(!engine.state.lock().unwrap().cc_sub_items().contains(&WallpaperSubItem::VideoMode));
    }

    #[test]
    fn open_aerial_views_item_visibility_and_action_code() {
        let engine = engine_with_dock();
        engine.set_video_render_mode(VIDEO_MODE_NATIVE_4K, true);
        {
            let s = engine.state.lock().unwrap();
            let items = s.cc_sub_items();
            assert_eq!(items.len(), 6);
            assert_eq!(items.last(), Some(&WallpaperSubItem::OpenAerialViews));
        }

        // Standard-only (no native 4K) keeps OpenAerialViews as the 5th item.
        engine.set_video_render_mode(VIDEO_MODE_STANDARD, false);
        {
            let s = engine.state.lock().unwrap();
            let items = s.cc_sub_items();
            assert_eq!(items.len(), 5);
            assert_eq!(items.last(), Some(&WallpaperSubItem::OpenAerialViews));
        }

        // Selecting OpenAerialViews returns KEY_OPEN_AERIAL_VIEWS.
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::ControlCenter;
            s.cc_page = ControlCenterPage::Wallpaper;
            s.cc_sub_idx = s
                .cc_sub_items()
                .iter()
                .position(|&it| it == WallpaperSubItem::OpenAerialViews)
                .unwrap();
        }
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_HANDLED);
        assert_eq!(
            engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false),
            KEY_OPEN_AERIAL_VIEWS
        );

        // Hidden when Static Pack is selected.
        engine.set_wallpaper_mode(WALLPAPER_STATIC, "Static Pack".to_string(), 8);
        assert!(!engine.state.lock().unwrap().cc_sub_items().contains(&WallpaperSubItem::OpenAerialViews));

        // Hidden when Aerial Views is not installed (InstallAerialViews shown instead).
        engine.set_wallpaper_mode(WALLPAPER_AERIAL, "Aerial Views".to_string(), 8);
        engine.set_aerial_installed(false);
        let items = engine.state.lock().unwrap().cc_sub_items();
        assert!(!items.contains(&WallpaperSubItem::OpenAerialViews));
        assert!(items.contains(&WallpaperSubItem::InstallAerialViews));
    }

    #[test]
    fn video_mode_picker_returns_expected_action_codes() {
        let engine = engine_with_dock();
        engine.set_video_render_mode(VIDEO_MODE_STANDARD, true);
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::ControlCenter;
            s.cc_page = ControlCenterPage::Wallpaper;
            s.cc_sub_idx = s
                .cc_sub_items()
                .iter()
                .position(|&it| it == WallpaperSubItem::VideoMode)
                .unwrap();
        }
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_HANDLED);
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false), KEY_PUSH);
        {
            let s = engine.state.lock().unwrap();
            assert_eq!(s.mode, Mode::ControlCenterPicker);
            assert_eq!(s.picker_kind, PickerKind::VideoMode);
            assert_eq!(s.picker_idx, 0);
        }
        // Selecting current mode (Standard) returns KEY_CLICK.
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_HANDLED);
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false), KEY_CLICK);

        // Selecting Native 4K returns KEY_SELECT_VIDEO_MODE_NATIVE_4K.
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::ControlCenterPicker;
            s.picker_kind = PickerKind::VideoMode;
            s.picker_idx = 1;
        }
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_HANDLED);
        assert_eq!(
            engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false),
            KEY_SELECT_VIDEO_MODE_NATIVE_4K
        );

        // Once in Native 4K mode, selecting Standard returns KEY_SELECT_VIDEO_MODE_STANDARD.
        engine.set_video_render_mode(VIDEO_MODE_NATIVE_4K, true);
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::ControlCenterPicker;
            s.picker_kind = PickerKind::VideoMode;
            s.picker_idx = 0;
        }
        assert_eq!(engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_DOWN, 0, false), KEY_HANDLED);
        assert_eq!(
            engine.on_key_event(KEYCODE_DPAD_CENTER, ACTION_UP, 0, false),
            KEY_SELECT_VIDEO_MODE_STANDARD
        );
    }

    #[test]
    fn external_video_rendering_uses_dark_veil_after_first_frame_and_poster_before() {
        let engine = engine_with_dock();
        engine.set_video_render_mode(VIDEO_MODE_NATIVE_4K, true);

        // Before first rendered frame, dropping rendering keeps fallback wallpaper opaque.
        engine.set_external_video_rendering(false);
        {
            let s = engine.state.lock().unwrap();
            assert!(!s.video_rendering);
            assert_eq!(s.wallpaper_alpha.value, 1.0);
            assert_eq!(s.aerial_veil.value, 0.0);
        }

        // First rendered frame fades out poster and veil.
        engine.set_external_video_rendering(true);
        {
            let s = engine.state.lock().unwrap();
            assert!(s.video_rendering);
            assert!(s.ever_rendered_video);
            assert_eq!(s.wallpaper_alpha.target, 0.0);
            assert_eq!(s.aerial_veil.target, 0.0);
        }

        // Subsequent stop uses dip-to-dark veil instead of flashing static poster.
        engine.set_external_video_rendering(false);
        let s = engine.state.lock().unwrap();
        assert!(!s.video_rendering);
        assert_eq!(s.wallpaper_alpha.value, 0.0);
        assert_eq!(s.aerial_veil.value, 1.0);
    }

    #[test]
    fn on_resume_holds_aerial_veil_across_activity_transition() {
        let engine = engine_with_dock();
        engine.set_video_render_mode(VIDEO_MODE_NATIVE_4K, true);

        // Cold start without on_resume clears veil immediately.
        engine.set_external_video_rendering(true);
        {
            let s = engine.state.lock().unwrap();
            assert_eq!(s.resume_veil_hold_secs, 0.0);
            assert_eq!(s.aerial_veil.target, 0.0);
        }

        // Stop + on_resume arms the hold timer and snaps aerial_veil opaque.
        engine.set_external_video_rendering(false);
        engine.on_resume();
        {
            let s = engine.state.lock().unwrap();
            assert_eq!(s.resume_veil_hold_secs, RESUME_VEIL_HOLD_SECS);
            assert_eq!(s.aerial_veil.value, 1.0);
            assert_eq!(s.aerial_veil.target, 1.0);
            assert_eq!(s.wallpaper_alpha.value, 0.0);
        }

        // Restoring the 4K snapshot while hold is active keeps aerial_veil opaque.
        engine.set_external_video_rendering(true);
        {
            let s = engine.state.lock().unwrap();
            assert!(s.video_rendering);
            assert!(s.resume_veil_hold_secs > 0.0);
            assert_eq!(s.aerial_veil.target, 1.0);
        }

        // Once the hold expires, the next tick starts fading aerial_veil out.
        {
            let mut s = engine.state.lock().unwrap();
            let dt = RESUME_VEIL_HOLD_SECS + 0.01;
            s.resume_veil_hold_secs = (s.resume_veil_hold_secs - dt).max(0.0);
            if s.resume_veil_hold_secs <= 0.0 && s.video_rendering {
                s.aerial_veil.target = 0.0;
            }
            assert_eq!(s.resume_veil_hold_secs, 0.0);
            assert_eq!(s.aerial_veil.target, 0.0);
        }
    }

    #[test]
    fn unsupported_flag_reverts_to_standard_and_closes_video_mode_picker() {
        let engine = engine_with_dock();
        engine.set_video_render_mode(VIDEO_MODE_NATIVE_4K, true);
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::ControlCenterPicker;
            s.picker_kind = PickerKind::VideoMode;
        }
        engine.set_video_render_mode(VIDEO_MODE_NATIVE_4K, false);
        let s = engine.state.lock().unwrap();
        assert_eq!(s.video_render_mode, VIDEO_MODE_STANDARD);
        assert!(!s.native_4k_supported);
        assert_eq!(s.mode, Mode::ControlCenter);
    }

    #[test]
    fn needs_backdrop_sample_gates_by_mode_source_and_surface_coverage() {
        let engine = engine_with_dock();
        // Standard 1080p uses SurfaceTexture video_frame directly, never HardwareBuffer polling.
        engine.set_video_render_mode(VIDEO_MODE_STANDARD, true);
        assert!(!engine.needs_backdrop_sample());

        // Native 4K on Dock requires backdrop samples.
        engine.set_video_render_mode(VIDEO_MODE_NATIVE_4K, true);
        assert!(engine.needs_backdrop_sample());

        // Hidden Screensaver skips sampling.
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::Screensaver;
            s.screensaver_hide.snap(0.5);
        }
        assert!(engine.needs_backdrop_sample());
        {
            let mut s = engine.state.lock().unwrap();
            s.screensaver_hide.snap(1.0);
        }
        assert!(!engine.needs_backdrop_sample());

        // Fully covered App Grid skips sampling.
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::Grid;
            s.screensaver_hide.snap(0.0);
            s.home_scroll.snap(DOCK_SCROLL_DIST);
        }
        assert!(!engine.needs_backdrop_sample());

        // Fully covered Hidden Apps overlay skips sampling.
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::Hidden;
            s.home_scroll.snap(0.0);
            s.hidden_open.snap(1.0);
        }
        assert!(!engine.needs_backdrop_sample());

        // Static wallpaper mode skips sampling.
        {
            let mut s = engine.state.lock().unwrap();
            s.mode = Mode::Dock;
            s.hidden_open.snap(0.0);
        }
        engine.set_wallpaper_mode(WALLPAPER_STATIC, "Static Pack".to_string(), 8);
        assert!(!engine.needs_backdrop_sample());

        // Uninstalled Aerial Views skips sampling.
        engine.set_wallpaper_mode(WALLPAPER_AERIAL, "Aerial Views".to_string(), 8);
        engine.set_aerial_installed(false);
        assert!(!engine.needs_backdrop_sample());
    }
}
