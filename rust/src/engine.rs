use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Instant;

use log::info;

use crate::math::{argb_to_rgb, compute_dock_tint_and_clock_shade, Spring};
use crate::renderer::{GlassParams, Renderer, SdfCardParams};
use crate::text::{FontPack, FontWeight, TextAtlas};

const CANVAS_W: f32 = 960.0;
const CANVAS_H: f32 = 540.0;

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
const CC_Y: f32 = 24.0;
const CC_W: f32 = 280.0;
const CC_H: f32 = 492.0;
const CC_RADIUS: f32 = 28.0;
const CC_ITEMS: usize = 7;

const MENU_W: f32 = 310.0;
const MENU_ITEM_H: f32 = 46.0;
const MENU_ITEM_GAP: f32 = 8.0;
const MENU_MAX_ITEMS: usize = 6;

const FOCUS_GROWTH: f32 = 0.13;
const ART_PAD_X: f32 = 0.15;
const ART_PAD_Y: f32 = 0.20;

const MAX_UPLOADS_PER_FRAME: usize = 4;

// Android KeyEvent constants.
const ACTION_DOWN: i32 = 0;
const ACTION_UP: i32 = 1;
const KEYCODE_BACK: i32 = 4;
const KEYCODE_DPAD_UP: i32 = 19;
const KEYCODE_DPAD_DOWN: i32 = 20;
const KEYCODE_DPAD_LEFT: i32 = 21;
const KEYCODE_DPAD_RIGHT: i32 = 22;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Dock,
    Grid,
    Hidden,
    ControlCenter,
    ContextMenu,
    MoveDock,
    MoveGrid,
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

struct RawImage {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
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
    cc_lit: [Spring; CC_ITEMS],
    cc_dip: [Spring; CC_ITEMS],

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
    ever_rendered_video: bool,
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
    is_default_launcher: bool,
    display_hz: i32,

    pending_tiles: VecDeque<PendingImage>,
    pending_wallpaper: Option<RawImage>,
    backdrop_staging: Vec<u8>,
    backdrop_w: u32,
    backdrop_h: u32,
    backdrop_dirty: bool,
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
            ever_rendered_video: false,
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
            is_default_launcher: false,
            display_hz: 60,
            pending_tiles: VecDeque::new(),
            pending_wallpaper: None,
            backdrop_staging: Vec::new(),
            backdrop_w: 0,
            backdrop_h: 0,
            backdrop_dirty: false,
            trim_requested: false,
        }
    }

    fn underlying_surface(&self) -> Mode {
        match self.mode {
            Mode::ControlCenter => self.cc_return_mode,
            Mode::ContextMenu => self.menu_origin,
            Mode::MoveDock => Mode::Dock,
            Mode::MoveGrid => Mode::Grid,
            other => other,
        }
    }

    fn update_focus_targets(&mut self) {
        let base = self.underlying_surface();
        self.hidden_open.target = if base == Mode::Hidden { 1.0 } else { 0.0 };
        self.cc_open.target = if self.mode == Mode::ControlCenter { 1.0 } else { 0.0 };
        if self.mode == Mode::ContextMenu {
            self.menu_open.stiffness = 280.0;
            self.menu_open.damping = 26.5;
            self.menu_open.target = 1.0;
        } else {
            self.menu_open.stiffness = 380.0;
            self.menu_open.damping = 38.0;
            self.menu_open.target = 0.0;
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
        for i in 0..CC_ITEMS {
            self.cc_lit[i].target = if self.mode == Mode::ControlCenter && i == self.cc_idx { 1.0 } else { 0.0 };
        }
        for i in 0..MENU_MAX_ITEMS {
            self.menu_lit[i].target = if self.mode == Mode::ContextMenu && i == self.menu_idx { 1.0 } else { 0.0 };
        }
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

    pub fn set_prefs(&self, glow_mode: i32, sounds_enabled: bool, aerial_interval_min: i32) {
        if let Ok(mut s) = self.state.lock() {
            s.glow_mode = glow_mode.clamp(0, 2);
            s.sounds_enabled = sounds_enabled;
            s.aerial_interval_min = aerial_interval_min;
        }
    }

    pub fn set_device_status(&self, is_default_launcher: bool, display_hz: i32) {
        if let Ok(mut s) = self.state.lock() {
            s.is_default_launcher = is_default_launcher;
            s.display_hz = display_hz.max(30);
        }
    }

    pub fn get_aerial_interval_min(&self) -> i32 {
        self.state.lock().map(|s| s.aerial_interval_min).unwrap_or(5)
    }

    pub fn is_video_active(&self) -> bool {
        self.state
            .lock()
            .map(|s| {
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

    pub fn surface_created(&self) {
        if let Ok(mut old) = self.renderer.lock() {
            *old = None;
            match unsafe { Renderer::new(CANVAS_W, CANVAS_H) } {
                Ok(r) => *old = Some(r),
                Err(e) => log::error!("Renderer init failed: {e}"),
            }
        }
        if let Ok(mut last) = self.last_frame_ns.lock() {
            *last = 0;
        }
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

            if dock_len == 0 && !s.grid.is_empty() && s.mode == Mode::Dock {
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

    pub fn submit_default_wallpaper(&self, rgba: Vec<u8>, width: u32, height: u32) {
        let (tint, _) = compute_dock_tint_and_clock_shade(&rgba, width, height);
        if let Ok(mut s) = self.state.lock() {
            s.pending_wallpaper = Some(RawImage { rgba, width, height });
            if !s.video_rendering {
                s.dock_tint.target = tint;
            }
        }
    }

    pub fn submit_backdrop_slice(&self, rgba: &[u8], width: u32, height: u32) {
        let (tint, _) = compute_dock_tint_and_clock_shade(rgba, width, height);
        if let Ok(mut s) = self.state.lock() {
            if s.backdrop_staging.len() != rgba.len() {
                s.backdrop_staging.resize(rgba.len(), 0);
            }
            s.backdrop_staging.copy_from_slice(rgba);
            s.backdrop_w = width;
            s.backdrop_h = height;
            s.backdrop_dirty = true;
            s.dock_tint.target = tint;
        }
    }

    pub fn set_video_rendering(&self, rendering: bool) {
        if let Ok(mut s) = self.state.lock() {
            s.video_rendering = rendering;
            if rendering {
                s.ever_rendered_video = true;
                s.wallpaper_alpha.target = 0.0;
                s.aerial_veil.target = 0.0;
            } else if s.ever_rendered_video {
                // Keep blurred last frame veil instead of flashing default_wallpaper during Aerial switch.
                s.wallpaper_alpha.snap(0.0);
                s.aerial_veil.target = 1.0;
            } else {
                s.wallpaper_alpha.target = 1.0;
            }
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
            s.press_down_mode = None;
            s.long_pressed = false;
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
            s.update_focus_targets();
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
                            let idx = s.cc_idx;
                            s.cc_dip[idx].target = 0.95;
                        }
                        Mode::ContextMenu => {
                            let idx = s.menu_idx;
                            if idx < MENU_MAX_ITEMS {
                                s.menu_dip[idx].target = 0.95;
                            }
                        }
                        Mode::MoveDock | Mode::MoveGrid => {}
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
                        return KEY_TICK;
                    }
                }
                return KEY_HANDLED;
            }

            match key_code {
                KEYCODE_MEDIA_NEXT => return KEY_NEXT_AERIAL,
                KEYCODE_MENU => {
                    if repeat_count == 0 {
                        match s.mode {
                            Mode::ControlCenter => s.mode = s.cc_return_mode,
                            Mode::ContextMenu => s.mode = s.menu_origin,
                            Mode::Dock | Mode::Grid | Mode::Hidden => {
                                s.cc_return_mode = s.mode;
                                s.mode = Mode::ControlCenter;
                            }
                            Mode::MoveDock | Mode::MoveGrid => return KEY_HANDLED,
                        }
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    return KEY_HANDLED;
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
                        Mode::ControlCenter => {
                            s.mode = s.cc_return_mode;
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
                        _ => return KEY_HANDLED,
                    }
                }
                KEYCODE_DPAD_LEFT => match s.mode {
                    Mode::MoveDock if s.dock_idx > 0 => {
                        let idx = s.dock_idx;
                        s.dock.swap(idx, idx - 1);
                        s.dock_idx -= 1;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::MoveGrid if s.grid_idx > 0 => {
                        let idx = s.grid_idx;
                        s.grid.swap(idx, idx - 1);
                        s.grid_idx -= 1;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::ControlCenter => {
                        s.mode = s.cc_return_mode;
                        s.update_focus_targets();
                        return KEY_BACK;
                    }
                    Mode::Dock if s.dock_idx > 0 => {
                        s.dock_idx -= 1;
                        let idx = s.dock_idx;
                        if let Some(t) = s.dock.get_mut(idx) {
                            t.tilt_x.impulse(-1.6);
                        }
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::Grid if s.grid_idx % COLS > 0 => {
                        s.grid_idx -= 1;
                        let idx = s.grid_idx;
                        if let Some(t) = s.grid.get_mut(idx) {
                            t.tilt_x.impulse(-1.6);
                        }
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::Hidden if s.hidden_idx % COLS > 0 => {
                        s.hidden_idx -= 1;
                        let idx = s.hidden_idx;
                        if let Some(t) = s.hidden.get_mut(idx) {
                            t.tilt_x.impulse(-1.6);
                        }
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    _ => return KEY_HANDLED,
                },
                KEYCODE_DPAD_RIGHT => match s.mode {
                    Mode::MoveDock if s.dock_idx + 1 < s.dock.len() => {
                        let idx = s.dock_idx;
                        s.dock.swap(idx, idx + 1);
                        s.dock_idx += 1;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::MoveGrid if s.grid_idx + 1 < s.grid.len() => {
                        let idx = s.grid_idx;
                        s.grid.swap(idx, idx + 1);
                        s.grid_idx += 1;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::Dock if s.dock_idx + 1 < s.dock.len() => {
                        s.dock_idx += 1;
                        let idx = s.dock_idx;
                        if let Some(t) = s.dock.get_mut(idx) {
                            t.tilt_x.impulse(1.6);
                        }
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::Grid if s.grid_idx % COLS + 1 < COLS && s.grid_idx + 1 < s.grid.len() => {
                        s.grid_idx += 1;
                        let idx = s.grid_idx;
                        if let Some(t) = s.grid.get_mut(idx) {
                            t.tilt_x.impulse(1.6);
                        }
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::Hidden if s.hidden_idx % COLS + 1 < COLS && s.hidden_idx + 1 < s.hidden.len() => {
                        s.hidden_idx += 1;
                        let idx = s.hidden_idx;
                        if let Some(t) = s.hidden.get_mut(idx) {
                            t.tilt_x.impulse(1.6);
                        }
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    _ => return KEY_HANDLED,
                },
                KEYCODE_DPAD_UP => match s.mode {
                    Mode::MoveGrid if s.grid_idx >= COLS => {
                        let from = s.grid_idx;
                        let to = from - COLS;
                        let tile = s.grid.remove(from);
                        s.grid.insert(to, tile);
                        s.grid_idx = to;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::ContextMenu if s.menu_idx > 0 => {
                        s.menu_idx -= 1;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::Dock => {
                        if repeat_count == 0 {
                            s.cc_return_mode = Mode::Dock;
                            s.mode = Mode::ControlCenter;
                            s.update_focus_targets();
                            return KEY_TICK;
                        }
                        return KEY_HANDLED;
                    }
                    Mode::ControlCenter if s.cc_idx > 0 => {
                        s.cc_idx -= 1;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::Grid => {
                        if s.grid_idx >= COLS {
                            s.grid_idx -= COLS;
                            let idx = s.grid_idx;
                            if let Some(t) = s.grid.get_mut(idx) {
                                t.tilt_y.impulse(-1.6);
                            }
                            s.update_focus_targets();
                        } else if !s.dock.is_empty() {
                            s.mode = Mode::Dock;
                            s.dock_idx = s.grid_idx.min(s.dock.len() - 1);
                            s.update_focus_targets();
                        }
                        return KEY_TICK;
                    }
                    Mode::Hidden if s.hidden_idx >= COLS => {
                        s.hidden_idx -= COLS;
                        let idx = s.hidden_idx;
                        if let Some(t) = s.hidden.get_mut(idx) {
                            t.tilt_y.impulse(-1.6);
                        }
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    _ => return KEY_HANDLED,
                },
                KEYCODE_DPAD_DOWN => match s.mode {
                    Mode::MoveGrid if s.grid_idx + 1 < s.grid.len() => {
                        let from = s.grid_idx;
                        let to = (from + COLS).min(s.grid.len() - 1);
                        let tile = s.grid.remove(from);
                        s.grid.insert(to, tile);
                        s.grid_idx = to;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::ContextMenu if s.menu_idx + 1 < s.menu_items.len() => {
                        s.menu_idx += 1;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::ControlCenter if s.cc_idx + 1 < CC_ITEMS => {
                        s.cc_idx += 1;
                        s.update_focus_targets();
                        return KEY_TICK;
                    }
                    Mode::Dock if !s.grid.is_empty() => {
                        s.mode = Mode::Grid;
                        s.grid_idx = s.dock_idx.min(COLS - 1).min(s.grid.len() - 1);
                        s.update_focus_targets();
                        return KEY_TICK;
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
            let SharedState { dock, grid, hidden, cc_dip, menu_dip, .. } = &mut *s;
            for t in dock.iter_mut().chain(grid.iter_mut()).chain(hidden.iter_mut()) {
                t.dip.target = 1.0;
            }
            for d in cc_dip.iter_mut().chain(menu_dip.iter_mut()) {
                d.target = 1.0;
            }
            if was_long || down_mode != Some(s.mode) {
                return KEY_HANDLED;
            }
            return match s.mode {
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
                Mode::Hidden => KEY_HANDLED,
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
                Mode::ControlCenter => match s.cc_idx {
                    0 => KEY_NEXT_AERIAL,
                    1 => {
                        s.aerial_interval_min = match s.aerial_interval_min {
                            5 => 15,
                            15 => 30,
                            30 => 0,
                            _ => 5,
                        };
                        KEY_TOGGLE_ROTATION
                    }
                    2 => {
                        s.glow_mode = (s.glow_mode + 1) % 3;
                        KEY_TOGGLE_GLOW
                    }
                    3 => {
                        s.sounds_enabled = !s.sounds_enabled;
                        KEY_TOGGLE_SOUNDS
                    }
                    4 => {
                        if s.hidden.is_empty() {
                            KEY_CLICK
                        } else {
                            s.hidden_idx = 0;
                            s.hidden_scroll.snap(0.0);
                            s.mode = Mode::Hidden;
                            s.update_focus_targets();
                            KEY_TICK
                        }
                    }
                    5 => KEY_DEFAULT_LAUNCHER,
                    6 => KEY_OPEN_SETTINGS,
                    _ => KEY_CLICK,
                },
            };
        }

        KEY_UNHANDLED
    }

    pub fn render_frame(&self, now_ns: u64) {
        let cpu_start = Instant::now();
        let dt = {
            let mut last = self.last_frame_ns.lock().unwrap();
            let dt = if *last == 0 || now_ns <= *last {
                1.0 / 60.0
            } else {
                ((now_ns - *last) as f64 / 1_000_000_000.0).clamp(0.001, 0.05) as f32
            };
            *last = now_ns;
            dt
        };

        let mut r_guard = self.renderer.lock().unwrap();
        let Some(r) = r_guard.as_mut() else {
            return;
        };

        let (pending_tiles, pending_wallpaper, backdrop_dims, need_heavy, trim_requested) = {
            let mut s = self.state.lock().unwrap();
            let mut tiles = Vec::with_capacity(MAX_UPLOADS_PER_FRAME);
            for _ in 0..MAX_UPLOADS_PER_FRAME {
                if let Some(item) = s.pending_tiles.pop_front() {
                    tiles.push(item);
                } else {
                    break;
                }
            }
            let wp = s.pending_wallpaper.take();
            let trim = std::mem::take(&mut s.trim_requested);

            if s.mode == Mode::MoveDock || s.mode == Mode::MoveGrid {
                s.move_time += dt;
            }

            s.dock_scroll.step(dt);
            s.home_scroll.step(dt);
            s.hidden_scroll.step(dt);
            s.hidden_open.step(dt);
            s.cc_open.step(dt);
            s.menu_open.step(dt);
            s.dock_tint.step(dt);
            s.wallpaper_alpha.step(dt);
            s.aerial_veil.step(dt);
            let SharedState { dock, grid, hidden, cc_lit, cc_dip, menu_lit, menu_dip, .. } = &mut *s;
            for t in dock.iter_mut().chain(grid.iter_mut()).chain(hidden.iter_mut()) {
                t.lit.step(dt);
                t.dip.step(dt);
                t.tilt_x.step(dt);
                t.tilt_y.step(dt);
            }
            for i in 0..CC_ITEMS {
                cc_lit[i].step(dt);
                cc_dip[i].step(dt);
            }
            for i in 0..MENU_MAX_ITEMS {
                menu_lit[i].step(dt);
                menu_dip[i].step(dt);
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

            (tiles, wp, bg_dims, need_heavy, trim)
        };

        unsafe {
            if trim_requested {
                r.atlas.clear();
                r.glyphs_prewarmed = false;
                info!("Trim memory: cleared glyph atlas cache");
            }
            if let Some(wp) = pending_wallpaper {
                r.upload_default_wallpaper(wp.width, wp.height, &wp.rgba);
            }
            if let Some((bw, bh)) = backdrop_dims {
                let buf = std::mem::take(&mut r.backdrop_upload_buf);
                r.upload_backdrop_frame(bw, bh, &buf, need_heavy);
                if let Ok(mut s) = self.state.lock() {
                    if s.backdrop_staging.is_empty() {
                        s.backdrop_staging = buf;
                    } else {
                        r.backdrop_upload_buf = buf;
                    }
                } else {
                    r.backdrop_upload_buf = buf;
                }
            }
            for item in pending_tiles {
                r.upload_tile_texture(&item.package_name, item.width, item.height, &item.rgba);
            }

            if r.blur_blend < 1.0 {
                r.blur_blend = (r.blur_blend + dt / 0.34).min(1.0);
                r.blur_mix_dirty = true;
            }

            if need_heavy {
                r.ensure_heavy_blur();
            }

            let (grid_blur_check, hidden_open_now) = self
                .state
                .lock()
                .map(|st| (
                    (st.home_scroll.value / DOCK_SCROLL_DIST).clamp(0.0, 1.0),
                    st.hidden_open.value.clamp(0.0, 1.0),
                ))
                .unwrap_or((0.0, 0.0));
            let opaque_overlay = grid_blur_check >= 0.999 || hidden_open_now >= 0.999;
            r.ensure_mixed_blur();

            r.begin_frame(!opaque_overlay);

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
            let wallpaper_alpha = s.wallpaper_alpha.value.clamp(0.0, 1.0);
            let aerial_veil = s.aerial_veil.value.clamp(0.0, 1.0);
            let dock_tint = s.dock_tint.value;
            let dock_scroll = s.dock_scroll.value;
            let hidden_scroll = s.hidden_scroll.value;
            let dock_idx = s.dock_idx;
            let grid_idx = s.grid_idx;
            let hidden_idx = s.hidden_idx;
            let glow_mode = s.glow_mode;
            let sounds_enabled = s.sounds_enabled;
            let aerial_interval_min = s.aerial_interval_min;
            let is_default_launcher = s.is_default_launcher;
            let display_hz = s.display_hz;
            let hidden_count = s.hidden.len();
            let time_text = s.time_text.clone();
            let am_pm_text = s.am_pm_text.clone();
            let date_text = s.date_text.clone();
            let mode = s.mode;
            let move_time = s.move_time;
            let cc_lits: [f32; CC_ITEMS] = std::array::from_fn(|i| s.cc_lit[i].value);
            let cc_dips: [f32; CC_ITEMS] = std::array::from_fn(|i| s.cc_dip[i].value);
            let menu_label = s.menu_label.clone();
            let menu_items: Vec<MenuAction> = s.menu_items.clone();
            let menu_lits: [f32; MENU_MAX_ITEMS] = std::array::from_fn(|i| s.menu_lit[i].value);
            let menu_dips: [f32; MENU_MAX_ITEMS] = std::array::from_fn(|i| s.menu_dip[i].value);

            let map_tiles = |list: &[TileState]| -> Vec<DrawTile> {
                list.iter()
                    .map(|t| DrawTile {
                        pkg: t.package_name.clone(),
                        label: t.label.clone(),
                        lit: t.lit.value,
                        dip: t.dip.value,
                        tilt: [t.tilt_x.value, t.tilt_y.value],
                        accent: t.accent,
                        fill: t.fill,
                    })
                    .collect()
            };
            let dock_tiles = map_tiles(&s.dock);
            let grid_tiles = map_tiles(&s.grid);
            let hidden_tiles = map_tiles(&s.hidden);

            // 1. Default wallpaper poster (startup) OR Aerial crossfade veil (seamless A -> B switch).
            if wallpaper_alpha > 0.004 && overlay_open < 0.995 {
                if let Some(wp_tex) = r.default_wallpaper.as_ref() {
                    r.draw_texture_rect(
                        wp_tex,
                        [0.0, 0.0, CANVAS_W, CANVAS_H],
                        0.0,
                        wallpaper_alpha,
                        0.0,
                        [0.0, 0.0],
                        true,
                    );
                }
            } else if aerial_veil > 0.004 && overlay_open < 0.995 {
                r.draw_fast_backdrop(0.28, aerial_veil, false, true);
            }

            // 2. Blurred frosted backdrop fading in smoothly as the unified sheet scrolls up.
            if grid_blur > 0.005 && hidden_open < 0.995 {
                r.draw_fast_backdrop(0.46, grid_blur, grid_blur >= 0.999, false);
            }

            // 3. Unified tvOS 27 Home Sheet: Liquid Glass Dock + 6-column App Grid on one canvas.
            let moving_dock = mode == Mode::MoveDock;
            let moving_grid = mode == Mode::MoveGrid;
            let sheet_alpha = (1.0 - hidden_open * 1.4).clamp(0.0, 1.0);
            if sheet_alpha > 0.005 && hidden_open < 0.995 {
                let dock_y = DOCK_REST_Y - home_scroll;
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
                        ROW1_BASE_Y,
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
                    for pass in 0..2 {
                        for (i, t) in dock_tiles.iter().enumerate() {
                            let is_top = i == dock_idx && t.lit > 0.02;
                            if (pass == 0 && is_top) || (pass == 1 && !is_top) {
                                continue;
                            }
                            let tx = start_x + i as f32 * (TILE_W + TILE_GAP_X);
                            if tx + TILE_W < dock_x - 2.0 || tx > dock_x + dock_w + 2.0 {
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
                                (t.tilt, 1.0)
                            };
                            draw_app_tile(
                                r,
                                s.fonts.as_ref(),
                                &t.pkg,
                                &t.label,
                                tx,
                                base_y,
                                TILE_W,
                                TILE_H,
                                t.lit,
                                t.dip * extra_scale,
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
                * if moving_dock { 0.0 } else { 1.0 })
            .clamp(0.0, 1.0);
            if pill_alpha > 0.005 {
                if let Some(fonts) = s.fonts.as_ref() {
                    let pill_str = if am_pm_text.is_empty() {
                        time_text.clone()
                    } else {
                        format!("{time_text} {am_pm_text}")
                    };
                    let tw = r.atlas.measure_width_dp(fonts, FontWeight::SemiBold, 13.5, r.scale, &pill_str, 0.0);
                    let pw = tw + 26.0;
                    let ph = 26.0;
                    let px = CANVAS_W - 28.0 - pw;
                    let py = 20.0;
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
                    let ty = py + ph * 0.5 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 13.5) * 0.36;
                    r.draw_text(
                        fonts,
                        FontWeight::SemiBold,
                        13.5,
                        1.0,
                        &pill_str,
                        px + 13.0,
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
                r.draw_fast_backdrop(0.62, hidden_open, hidden_open >= 0.999, false);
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

            // 7. Right-side airier tvOS 27 Liquid Glass Control Center drawer (7 compact cards).
            if cc_open > 0.005 {
                let px = CC_X + (1.0 - cc_open) * 290.0;
                let cc_alpha = cc_open;
                r.draw_solid_rect(
                    [0.0, 0.0, CANVAS_W, CANVAS_H],
                    [0.0, 0.0, 0.0, 0.30 * cc_open],
                );
                r.draw_glass(&GlassParams {
                    rect: [px, CC_Y, CC_W, CC_H],
                    radius: CC_RADIUS,
                    margin: 18.0,
                    tint: 0.40,
                    alpha: cc_alpha,
                    rim_strength: 0.95,
                    shadow_alpha: 0.36,
                    shadow_blur: 24.0,
                    shadow_drop_y: 8.0,
                    sheen_alpha: 0.08,
                    heavy: false,
                });

                if let Some(fonts) = s.fonts.as_ref() {
                    let right_x = px + CC_W - 22.0;
                    let time_y = CC_Y + 18.0 + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 38.0);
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
                        &time_text,
                        time_x,
                        time_y,
                        -0.6,
                        [1.0, 1.0, 1.0, cc_alpha],
                        0.30,
                        1.0,
                    );
                    if !am_pm_text.is_empty() {
                        r.draw_text(
                            fonts,
                            FontWeight::Medium,
                            14.0,
                            1.0,
                            &am_pm_text,
                            time_x + time_w + 5.0,
                            time_y,
                            0.0,
                            [1.0, 1.0, 1.0, 0.85 * cc_alpha],
                            0.25,
                            1.0,
                        );
                    }
                    if !date_text.is_empty() {
                        let date_str = r.atlas.ellipsize(fonts, FontWeight::Medium, 13.5, r.scale, &date_text, CC_W - 40.0);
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
                            [1.0, 1.0, 1.0, 0.78 * cc_alpha],
                            0.20,
                            1.0,
                        );
                    }

                    // Subtle divider line (flat solid shader, zero SDF cost).
                    r.draw_solid_rect(
                        [px + 20.0, CC_Y + 84.0, CC_W - 40.0, 1.0],
                        [1.0, 1.0, 1.0, 0.14 * cc_alpha],
                    );

                    let rot_sub = match aerial_interval_min {
                        15 => "Cada 15 min",
                        30 => "Cada 30 min",
                        0 => "Manual",
                        _ => "Cada 5 min",
                    };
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
                    let default_sub = if is_default_launcher {
                        "Activo"
                    } else {
                        "Establecer ahora"
                    };
                    let items: [(&str, &str); CC_ITEMS] = [
                        ("Siguiente Aerial", "Cambiar vídeo ahora"),
                        ("Rotación Aerial", rot_sub),
                        ("Estilo de foco", glow_sub),
                        ("Sonidos", sound_sub),
                        ("Apps ocultas", &hidden_sub),
                        ("Launcher por defecto", default_sub),
                        ("Ajustes del TV", "Configuración de Android"),
                    ];

                    let card_w = 240.0;
                    let card_h = 44.0;
                    let card_gap = 6.0;
                    let base_y = CC_Y + 95.0;
                    for (i, (title, subtitle)) in items.iter().enumerate() {
                        let lit = cc_lits[i].clamp(0.0, 1.0);
                        let dip = cc_dips[i];
                        let scale = (1.0 + 0.035 * lit) * dip;
                        let cw = card_w * scale;
                        let ch = card_h * scale;
                        let cx = px + (CC_W - cw) * 0.5;
                        let cy = base_y + i as f32 * (card_h + card_gap) + (card_h - ch) * 0.5;
                        let focused = lit >= 0.01;

                        r.draw_sdf_card(&SdfCardParams {
                            rect: [cx, cy, cw, ch],
                            radius: 14.0 * scale,
                            margin: if focused { 14.0 } else { 1.0 },
                            tilt: [0.0, 0.0],
                            top_color: [0.97, 0.98, 1.0, (0.10 + 0.82 * lit) * cc_alpha],
                            bot_color: [
                                0.97 - 0.06 * lit,
                                0.98 - 0.06 * lit,
                                1.0 - 0.05 * lit,
                                (0.08 + 0.84 * lit) * cc_alpha,
                            ],
                            fill_alpha: 1.0,
                            sheen_alpha: 0.0,
                            rim_bright: 0.30,
                            rim_dim: 0.14,
                            rim_width: 0.8,
                            rim_alpha: (1.0 - lit) * 0.65 * cc_alpha,
                            shadow_alpha: if focused { 0.34 * lit * cc_alpha } else { 0.0 },
                            shadow_blur: 14.0,
                            shadow_drop_y: 5.0,
                            glow_color: [1.0, 1.0, 1.0],
                            glow_alpha: 0.0,
                        });

                        let title_c = [1.0 - 0.93 * lit, 1.0 - 0.93 * lit, 1.0 - 0.91 * lit, cc_alpha];
                        let sub_c = [
                            1.0 - 0.74 * lit,
                            1.0 - 0.73 * lit,
                            1.0 - 0.70 * lit,
                            (0.66 + 0.16 * lit) * cc_alpha,
                        ];
                        let tx = cx + 15.0 * scale;
                        let title_y = cy + 8.0 * scale + TextAtlas::ascent_dp(fonts, FontWeight::SemiBold, 14.5) * scale;
                        r.draw_text(fonts, FontWeight::SemiBold, 14.5, scale, title, tx, title_y, -0.1, title_c, 0.0, 0.0);
                        r.draw_text(fonts, FontWeight::Medium, 11.5, scale, subtitle, tx, title_y + 14.5 * scale, 0.0, sub_c, 0.0, 0.0);
                    }

                    let footer = format!("Z-Launcher · 4K Aerials · {display_hz} Hz");
                    let fw = r.atlas.measure_width_dp(fonts, FontWeight::Medium, 11.5, r.scale, &footer, 0.2);
                    r.draw_text(
                        fonts,
                        FontWeight::Medium,
                        11.5,
                        1.0,
                        &footer,
                        px + (CC_W - fw) * 0.5,
                        CC_Y + CC_H - 16.0,
                        0.2,
                        [1.0, 1.0, 1.0, 0.45 * cc_alpha],
                        0.0,
                        0.0,
                    );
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
                    margin: 18.0 * m_scale,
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
                            margin: if focused { 14.0 * m_scale } else { 1.0 },
                            tilt: [0.0, 0.0],
                            top_color: top_c,
                            bot_color: bot_c,
                            fill_alpha: 1.0,
                            sheen_alpha: 0.0,
                            rim_bright: 0.28,
                            rim_dim: 0.12,
                            rim_width: 0.8,
                            rim_alpha: (1.0 - lit) * 0.60 * m_alpha,
                            shadow_alpha: if focused { 0.34 * lit * m_alpha } else { 0.0 },
                            shadow_blur: 14.0 * m_scale,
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

            let tex_count = r.tile_textures.len();
            let has_bg = r.has_backdrop;
            drop(s);

            let cpu_ms = cpu_start.elapsed().as_secs_f32() * 1000.0;
            self.record_telemetry(now_ns, dt * 1000.0, cpu_ms, tex_count, has_bg);
        }
    }

    fn record_telemetry(&self, now_ns: u64, frame_ms: f32, cpu_ms: f32, tex_count: usize, has_bg: bool) {
        let mut tel = self.telemetry.lock().unwrap();
        if tel.window_start_ns == 0 {
            tel.window_start_ns = now_ns;
        }
        tel.frame_times_ms.push(frame_ms);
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
                    "PERF frames={n} fps={fps:.1} avg={avg:.2}ms p95={p95:.2}ms cpu={avg_cpu:.2}ms tile_tex={tex_count} blur_ready={has_bg}"
                );
            }
            tel.frame_times_ms.clear();
            tel.cpu_times_ms.clear();
            tel.window_start_ns = now_ns;
        }
    }
}

struct DrawTile {
    pkg: String,
    label: String,
    lit: f32,
    dip: f32,
    tilt: [f32; 2],
    accent: [f32; 3],
    fill: bool,
}

#[allow(clippy::too_many_arguments)]
unsafe fn draw_tile_grid(
    r: &mut Renderer,
    fonts: Option<&FontPack>,
    tiles: &[DrawTile],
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
            let is_top = i == active_idx && t.lit > 0.02;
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
                (t.tilt, 1.0)
            };
            draw_app_tile(
                r,
                fonts,
                &t.pkg,
                &t.label,
                tx,
                ty,
                TILE_W,
                TILE_H,
                t.lit,
                t.dip * extra_scale,
                tile_tilt,
                t.accent,
                t.fill,
                if moving && i == active_idx { 2 } else { glow_mode },
                alpha * move_dim,
            );
            // Smooth per-tile label crossfade driven by each tile's own `lit` spring.
            if show_label && t.lit > 0.02 {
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
                    let la = t.lit.clamp(0.0, 1.0) * alpha * open_factor;
                    let lx = tx + (TILE_W - w) * 0.5;
                    let ly = ty + TILE_H + 14.0 + (1.0 - t.lit.clamp(0.0, 1.0)) * -3.0 + TextAtlas::ascent_dp(fonts, FontWeight::Medium, 13.0);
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

    let (glow_color, glow_alpha, shadow_alpha, shadow_blur, shadow_drop_y) = if !focused {
        ([1.0, 1.0, 1.0], 0.0, 0.26 * alpha, 10.0, 3.0)
    } else {
        match glow_mode {
            1 => (accent, 0.85 * lit * alpha, (0.26 + 0.30 * lit) * alpha, 10.0 + 16.0 * lit, 3.0 + 9.0 * lit),
            2 => ([1.0, 1.0, 1.0], 0.0, (0.20 + 0.16 * lit) * alpha, 10.0 + 8.0 * lit, 3.0 + 4.0 * lit),
            _ => ([1.0, 1.0, 1.0], 0.0, (0.26 + 0.32 * lit) * alpha, 10.0 + 16.0 * lit, 3.0 + 10.0 * lit),
        }
    };

    r.draw_sdf_card(&SdfCardParams {
        rect: [sx, sy, sw, sh],
        radius,
        margin: if focused { 24.0 } else { 8.0 },
        tilt,
        top_color: [0.34, 0.34, 0.38, 0.44 * alpha],
        bot_color: [0.22, 0.22, 0.26, 0.44 * alpha],
        fill_alpha: 1.0,
        sheen_alpha: if focused { 0.10 * lit * alpha } else { 0.0 },
        rim_bright: 0.52,
        rim_dim: 0.16,
        rim_width: 1.0,
        rim_alpha: if focused { lit * alpha } else { 0.0 },
        shadow_alpha,
        shadow_blur,
        shadow_drop_y,
        glow_color,
        glow_alpha,
    });

    if let Some(tex) = r.tile_textures.get(pkg) {
        if fill {
            r.draw_texture_rect(tex, [sx, sy, sw, sh], radius, alpha, lit, tilt, true);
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
                lit,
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
