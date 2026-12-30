//! 1:1 Unity 7.8 + MUA UI Renderer for Unite (Pure Wayland Rust Compositor).
//! Recreates our actual Unity 7.8 desktop pixel-for-pixel in pure Rust (Cairo + Pango):
//!   - New Unity 7.8 Chameleon Glass Panel (Top or Bottom): Maximized Dash controls + title,
//!     Weather pill, unified Control Center pill, Date & Time + Notification dot, and Peek corner
//!   - 1:1 Frosted Chameleon Glass Control Center (2x3 accent toggles, Brightness & Volume sliders,
//!     live MPRIS2 Now Playing media card with rounded art thumbnail, Battery + Settings + 4 circular Power buttons)
//!   - 1:1 Frosted Chameleon Glass Notification & Calendar Center (DND, Clear All, live clock, full interactive monthly calendar)
//!   - 1:1 Unity 7.8 Chameleon Launcher / Compact Floating Dock (Left/Right/Bottom, Clean or Glass tiles, adaptive accent)
//!   - 1:1 Pure Classic Unity 7.8 / 7.5 Dash (windowed by default, fullscreen ONLY when Dash Maximize
//!     toggle selected, scrollable grid, ALL 13 Scopes & Lenses, bottom Lens bar with active pip, Split Preview)

use crate::appmenu::{AppMenuItem, AppMenuTree, HudMatch, MenuInvokeTarget};
use crate::assets::{
    read_battery, DashSection, LauncherPos, LauncherTile, PanelPos, ScopeItem, ShellPrefs,
    TileKind, UnityAssets,
};
use cairo::{Context, Format, ImageSurface, LinearGradient, Operator};
use chrono::{Datelike, Local, NaiveDate};
use pango::FontDescription;
use std::collections::HashSet;
use std::f64::consts::PI;

pub const PANEL_H: i32 = 26;
pub const LAUNCHER_W: i32 = 65;
pub const TITLEBAR_H: i32 = 28;
pub const BORDER_W: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CcPage {
    Main,
    Wifi,
    Bluetooth,
    Audio,
}

/// Computes the free client work-area `(x, y, w, h)` respecting Top/Bottom Panel
/// and Left/Bottom/Right Launcher (or Floating Dock).
pub fn work_area(prefs: &ShellPrefs, screen_w: i32, screen_h: i32) -> (i32, i32, i32, i32) {
    let mut x = 0;
    let mut y = 0;
    let mut w = screen_w;
    let mut h = screen_h;

    match prefs.panel_pos {
        PanelPos::Top => {
            y += PANEL_H;
            h -= PANEL_H;
        }
        PanelPos::Bottom => {
            h -= PANEL_H;
        }
    }
    let lpad = if prefs.launcher_dock_mode { LAUNCHER_W + 10 } else { LAUNCHER_W };
    match prefs.launcher_pos {
        LauncherPos::Left => {
            x += lpad;
            w -= lpad;
        }
        LauncherPos::Right => {
            w -= lpad;
        }
        LauncherPos::Bottom => {
            h -= lpad;
        }
    }
    (x, y, w.max(320), h.max(240))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorMenu {
    None,
    ControlCenter,
    NotificationCenter,
}

#[derive(Clone, Debug)]
pub enum UiHitAction {
    LauncherTile(usize),
    LauncherTrash,
    Indicator(IndicatorMenu),
    ClosePopups,
    // Control Center actions
    CcOpenPage(CcPage),
    CcRefreshSubpage,
    CcToggleWifi,
    CcConnectWifi(String, bool),
    CcToggleBt,
    CcToggleBtDevice(String, bool),
    CcSelectAudioSink(String),
    CcToggleDnd,
    CcCyclePower,
    CcToggleFnLock,
    CcBrightnessSlider(i32),
    CcVolumeSlider(i32),
    CcVolumeMute,
    CcMediaCmd(String),
    CcPowerAction(String),
    // Notification & Calendar Center actions
    NotifClearAll,
    CalShiftMonth(i32),
    CalJumpToday,
    // Panel Window Controls (when maximized or Dash open)
    PanelWinClose,
    PanelWinMin,
    PanelWinUnmax,
    // Dash actions (pure Classic Unity 7.8 / 7.5 Dash!)
    DashClose,
    DashToggleMaximize,
    DashLens(String),
    DashResult(String, ScopeItem),
    DashPreviewBack,
    DashPreviewOpen(String),
    DashPreviewPlay(String),
    // Panel Global Menu (1:1 Unity 7 AppMenu)
    GlobalMenuTop(usize),
    GlobalMenuItem(MenuInvokeTarget),
    GlobalMenuSub(usize),
    // Right-Click Context Menu
    ContextMenuItem(usize),
    // General
    OpenCommand(String),
    PeekDesktop,
    HudItem(usize),
    ExpoDesktop(usize),
}

#[derive(Clone, Debug)]
pub enum ContextMenuAction {
    None,
    OpenCommand(String),
    WmAction(String),
    OpenMenu(IndicatorMenu),
    OpenDashLens(String),
    NewDesktopFolder,
    EmptyTrash,
    UnpinLauncherApp(String),
}

#[derive(Clone, Debug)]
pub struct ContextMenuItem {
    pub label: String,
    pub shortcut: String,
    pub is_separator: bool,
    pub action: ContextMenuAction,
}

#[derive(Clone, Debug)]
pub struct ContextMenuState {
    pub x: i32,
    pub y: i32,
    pub items: Vec<ContextMenuItem>,
}

#[derive(Clone, Debug)]
pub struct HitRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub action: UiHitAction,
}

impl HitRect {
    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x as f64
            && px <= (self.x + self.w) as f64
            && py >= self.y as f64
            && py <= (self.y + self.h) as f64
    }
}

pub struct UiShellState {
    pub active_title: String,
    pub active_app_id: String,
    pub active_app_icon: String,
    pub active_window_maximized: bool,
    pub show_desktop_active: bool,
    pub hovered_launcher_idx: Option<i32>,
    pub open_menu: IndicatorMenu,
    pub cc_page: CcPage,
    pub cc_brightness_rect: Option<(i32, i32, i32, i32)>,
    pub cc_volume_rect: Option<(i32, i32, i32, i32)>,
    // Unity 7 Global Menu (Top Panel AppMenu)
    pub app_menu: AppMenuTree,
    pub open_appmenu_idx: Option<usize>,
    pub open_appmenu_sub_idx: Option<usize>,
    pub hovered_appmenu_top: Option<usize>,
    pub hovered_appmenu_item: Option<usize>,
    pub hovered_appmenu_sub_item: Option<usize>,
    pub global_menu_rects: Vec<(i32, i32, i32, i32, usize)>,
    pub appmenu_item_rects: Vec<(i32, i32, i32, i32, usize, bool)>,
    pub appmenu_sub_rects: Vec<(i32, i32, i32, i32, usize)>,
    pub cal_year: i32,
    pub cal_month: u32,
    pub dash_open: bool,
    pub dash_maximized: bool,
    pub dash_query: String,
    pub dash_lens: String,
    pub dash_sections: Vec<DashSection>,
    pub dash_searching: bool,
    pub dash_preview: Option<(String, ScopeItem, String)>,
    pub dash_scroll_y: i32,
    pub dash_max_scroll_y: i32,
    // Authentic Canonical Unity 7 HUD (part of Launcher/Shell, searches live AppMenu!)
    pub hud_open: bool,
    pub hud_query: String,
    pub hud_matches: Vec<HudMatch>,
    pub hud_selected_idx: usize,
    pub hud_row_rects: Vec<(i32, i32, i32, i32, usize)>,
    pub expo_open: bool,
    pub current_desktop: usize,
    pub desktops_count: usize,
    pub running_bins: HashSet<String>,
    pub hover_pos: (f64, f64),
    pub hovered_hit_idx: Option<usize>,
    pub context_menu: Option<ContextMenuState>,
    pub hit_rects: Vec<HitRect>,
}

impl Default for UiShellState {
    fn default() -> Self {
        let today = Local::now().date_naive();
        Self {
            active_title: "Unity 7.8 Desktop".to_string(),
            active_app_id: String::new(),
            active_app_icon: String::new(),
            active_window_maximized: false,
            show_desktop_active: false,
            hovered_launcher_idx: None,
            open_menu: IndicatorMenu::None,
            cc_page: CcPage::Main,
            cc_brightness_rect: None,
            cc_volume_rect: None,
            app_menu: AppMenuTree::default(),
            open_appmenu_idx: None,
            open_appmenu_sub_idx: None,
            hovered_appmenu_top: None,
            hovered_appmenu_item: None,
            hovered_appmenu_sub_item: None,
            global_menu_rects: Vec::new(),
            appmenu_item_rects: Vec::new(),
            appmenu_sub_rects: Vec::new(),
            cal_year: today.year(),
            cal_month: today.month(),
            dash_open: false,
            dash_maximized: false,
            dash_query: String::new(),
            dash_lens: "home".to_string(),
            dash_sections: Vec::new(),
            dash_searching: false,
            dash_preview: None,
            dash_scroll_y: 0,
            dash_max_scroll_y: 0,
            hud_open: false,
            hud_query: String::new(),
            hud_matches: Vec::new(),
            hud_selected_idx: 0,
            hud_row_rects: Vec::new(),
            expo_open: false,
            current_desktop: 0,
            desktops_count: 4,
            running_bins: HashSet::new(),
            hover_pos: (-1.0, -1.0),
            hovered_hit_idx: None,
            context_menu: None,
            hit_rects: Vec::new(),
        }
    }
}

fn draw_rounded_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.1 {
        cr.rectangle(x, y, w, h);
        return;
    }
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

fn draw_text(
    cr: &Context,
    text: &str,
    font_desc: &str,
    x: f64,
    y: f64,
    max_w: Option<i32>,
    rgba: (f64, f64, f64, f64),
    center: bool,
) -> (i32, i32) {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(&FontDescription::from_string(font_desc)));
    if let Some(mw) = max_w {
        layout.set_width(mw.max(10) * pango::SCALE);
        layout.set_ellipsize(pango::EllipsizeMode::End);
        if center {
            layout.set_alignment(pango::Alignment::Center);
        }
    }
    layout.set_text(text);
    let (tw, th) = layout.pixel_size();
    cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
    cr.move_to(x, y);
    pangocairo::functions::show_layout(cr, &layout);
    (tw, th)
}

fn draw_wrapped_text(
    cr: &Context,
    text: &str,
    font_desc: &str,
    x: f64,
    y: f64,
    width_px: i32,
    rgba: (f64, f64, f64, f64),
) {
    let layout = pangocairo::functions::create_layout(cr);
    layout.set_font_description(Some(&FontDescription::from_string(font_desc)));
    layout.set_width(width_px.max(20) * pango::SCALE);
    layout.set_wrap(pango::WrapMode::WordChar);
    layout.set_text(text);
    cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
    cr.move_to(x, y);
    pangocairo::functions::show_layout(cr, &layout);
}

/// Helper checking whether the live pointer is hovering inside `(x, y, w, h)`.
#[inline]
fn is_hov(ui: &UiShellState, x: i32, y: i32, w: i32, h: i32) -> bool {
    let (px, py) = ui.hover_pos;
    px >= x as f64 && px <= (x + w) as f64 && py >= y as f64 && py <= (y + h) as f64
}

/// Paints an authentic Unity 7.8 Chameleon Frosted Glass panel with REAL 3-pass Gaussian
/// backdrop blur (`assets.blurred_wallpaper`), Chameleon tint, `dash_sheen.png`, and crisp rims.
fn paint_chameleon_glass_panel(
    cr: &Context,
    assets: &UnityAssets,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    radius: f64,
    alpha: f64,
) -> cairo::Result<()> {
    let (r, g, b) = assets.chameleon;
    let (dr, dg, db) = (r * 0.90, g * 0.90, b * 0.90);

    // Soft drop shadow
    draw_rounded_rect(cr, x + 2.0, y + 5.0, w, h, radius);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.44);
    cr.fill()?;

    // Clipped pixel-aligned Gaussian blurred wallpaper + Chameleon tinted frosted glass + sheen
    cr.save()?;
    draw_rounded_rect(cr, x, y, w, h, radius);
    cr.clip();
    if let Some(ref bwp) = assets.blurred_wallpaper {
        cr.set_source_surface(bwp, 0.0, 0.0)?;
        cr.paint()?;
        // Rich translucent Chameleon tint over real Gaussian blur so blurred wallpaper shines through!
        cr.set_source_rgba(dr, dg, db, (alpha * 0.72).clamp(0.46, 0.80));
    } else {
        cr.set_source_rgba(dr, dg, db, alpha);
    }
    cr.rectangle(x, y, w, h);
    cr.fill()?;
    if let Some(ref sheen) = assets.dash_sheen {
        cr.set_source_surface(sheen, x, y)?;
        cr.paint_with_alpha(0.36)?;
    }
    cr.restore()?;

    // Crisp Unity 7.8 1px white inner hairline + outer dark rim
    draw_rounded_rect(cr, x + 1.0, y + 1.0, w - 2.0, h - 2.0, (radius - 1.0).max(0.0));
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.24);
    cr.set_line_width(1.0);
    cr.stroke()?;

    draw_rounded_rect(cr, x, y, w, h, radius);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.62);
    cr.set_line_width(1.0);
    cr.stroke()?;
    Ok(())
}

/// Renders the desktop wallpaper layer (below all windows).
pub fn render_wallpaper_buffer(assets: &UnityAssets, w: i32, h: i32) -> anyhow::Result<Vec<u8>> {
    let mut surf = ImageSurface::create(Format::ARgb32, w, h)?;
    {
        let cr = Context::new(&surf)?;
        let grad = LinearGradient::new(0.0, 0.0, w as f64, h as f64);
        grad.add_color_stop_rgb(0.0, 0.34, 0.05, 0.24);
        grad.add_color_stop_rgb(1.0, 0.16, 0.03, 0.14);
        cr.set_source(&grad)?;
        cr.paint()?;

        if let Some(ref wp) = assets.wallpaper {
            let pw = wp.width() as f64;
            let ph = wp.height() as f64;
            if pw > 0.0 && ph > 0.0 {
                let scale = (w as f64 / pw).max(h as f64 / ph);
                let dw = pw * scale;
                let dh = ph * scale;
                let ox = (w as f64 - dw) / 2.0;
                let oy = (h as f64 - dh) / 2.0;
                let _ = cr.save();
                cr.translate(ox, oy);
                cr.scale(scale, scale);
                cr.set_source_surface(wp, 0.0, 0.0)?;
                cr.paint()?;
                let _ = cr.restore();
            }
        }
    }
    surf.flush();
    let data = surf.data()?.to_vec();
    Ok(data)
}

/// Renders a sleek Unity 7.8 Chameleon Glass Server-Side Window Frame for non-MUA SSD apps
/// (28px Chameleon titlebar with exact Dash SVG buttons + 1px border).
pub fn render_window_frame(
    assets: &UnityAssets,
    client_w: i32,
    client_h: i32,
    title: &str,
    focused: bool,
    _hovered_btn: Option<u8>,
) -> anyhow::Result<(Vec<u8>, i32, i32)> {
    let fw = client_w + BORDER_W * 2;
    let fh = client_h + TITLEBAR_H + BORDER_W;
    let mut surf = ImageSurface::create(Format::ARgb32, fw, fh)?;
    {
        let cr = Context::new(&surf)?;
        cr.set_operator(Operator::Source);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
        cr.paint()?;
        cr.set_operator(Operator::Over);

        let r = 8.0;
        let w = fw as f64;
        let h = fh as f64;
        let (cr_r, cr_g, cr_b) = assets.chameleon;

        cr.new_sub_path();
        cr.arc(w - r, r, r, -PI / 2.0, 0.0);
        cr.line_to(w, h);
        cr.line_to(0.0, h);
        cr.line_to(0.0, r);
        cr.arc(r, r, r, PI, 1.5 * PI);
        cr.close_path();

        cr.save()?;
        cr.clip();
        cr.new_path();
        if focused {
            let grad = LinearGradient::new(0.0, 0.0, 0.0, TITLEBAR_H as f64);
            grad.add_color_stop_rgba(0.0, cr_r * 0.95 + 0.06, cr_g * 0.95 + 0.06, cr_b * 0.95 + 0.06, 0.94);
            grad.add_color_stop_rgba(1.0, cr_r * 0.72 + 0.02, cr_g * 0.72 + 0.02, cr_b * 0.72 + 0.02, 0.96);
            cr.set_source(&grad)?;
        } else {
            cr.set_source_rgba(cr_r * 0.60 + 0.05, cr_g * 0.60 + 0.05, cr_b * 0.60 + 0.05, 0.90);
        }
        cr.rectangle(0.0, 0.0, w, TITLEBAR_H as f64);
        cr.fill()?;

        cr.set_source_rgba(1.0, 1.0, 1.0, if focused { 0.16 } else { 0.06 });
        cr.rectangle(1.0, 1.0, w - 2.0, 1.0);
        cr.fill()?;

        cr.set_source_rgba(0.0, 0.0, 0.0, 0.65);
        cr.rectangle(0.0, TITLEBAR_H as f64, BORDER_W as f64, (fh - TITLEBAR_H) as f64);
        cr.rectangle(w - BORDER_W as f64, TITLEBAR_H as f64, BORDER_W as f64, (fh - TITLEBAR_H) as f64);
        cr.rectangle(0.0, h - BORDER_W as f64, w, BORDER_W as f64);
        cr.fill()?;
        cr.restore()?;

        // Exact Unity 7 Dash SVG buttons on the left (19x19, 3px spacing!)
        let by = ((TITLEBAR_H - 19) / 2) as f64;
        let alpha = if focused { 0.98 } else { 0.50 };
        if let Some(ref s) = assets.dash_btn_close.as_ref().or(assets.btn_close_active.as_ref()) {
            cr.set_source_surface(s, 8.0, by)?;
            cr.paint_with_alpha(alpha)?;
        }
        if let Some(ref s) = assets.dash_btn_min.as_ref().or(assets.btn_min_active.as_ref()) {
            cr.set_source_surface(s, 30.0, by)?;
            cr.paint_with_alpha(alpha)?;
        }
        if let Some(ref s) = assets.dash_btn_max.as_ref().or(assets.btn_max_active.as_ref()) {
            cr.set_source_surface(s, 52.0, by)?;
            cr.paint_with_alpha(alpha)?;
        }

        let tc = if focused {
            (0.95, 0.95, 0.95, 0.96)
        } else {
            (0.70, 0.70, 0.70, 0.80)
        };
        draw_text(&cr, title, "Ubuntu Medium 10", 80.0, 5.0, Some((fw - 92).max(40)), tc, false);
    }
    surf.flush();
    let data = surf.data()?.to_vec();
    Ok((data, fw, fh))
}

fn draw_squircle_tile(
    cr: &Context,
    assets: &UnityAssets,
    x: f64,
    y: f64,
    tile: &LauncherTile,
    hovered: bool,
    running: bool,
    active: bool,
) -> cairo::Result<()> {
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    let glass = assets.prefs.launcher_glass_tiles;

    if glass || tile.kind == TileKind::Bfb {
        if let Some(ref sh) = assets.sq_shadow {
            cr.set_source_surface(sh, x - 4.0, y - 4.0)?;
            cr.paint_with_alpha(if glass { 0.72 } else { 0.45 })?;
        }
        if hovered || active {
            if let Some(ref gl) = assets.sq_glow {
                cr.set_source_surface(gl, x - 4.0, y - 4.0)?;
                cr.paint_with_alpha(0.92)?;
            }
        }
        // Adaptive accent color for BFB & monochrome icons (never ugly plain white!)
        let (tr, tg, tb) = if tile.kind == TileKind::Bfb || running {
            (ar, ag, ab)
        } else {
            let (r, g, b) = tile.color;
            let sat = r.max(g).max(b) - r.min(g).min(b);
            if sat < 0.12 {
                (ar * 0.72, ag * 0.72, ab * 0.72)
            } else {
                (r, g, b)
            }
        };
        if let Some(ref base) = assets.sq_base {
            cr.save()?;
            cr.set_source_rgba(tr, tg, tb, if hovered || active { 0.90 } else { 0.74 });
            cr.mask_surface(base, x, y)?;
            cr.restore()?;
        }
    } else if hovered || active {
        draw_rounded_rect(cr, x + 2.0, y + 2.0, 50.0, 50.0, 10.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, if active { 0.22 } else { 0.14 });
        cr.fill_preserve()?;
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.28);
        cr.set_line_width(1.0);
        cr.stroke()?;
    } else if running {
        // Subtle adaptive accent backing for open monochrome apps (matches Unity 7.8!)
        draw_rounded_rect(cr, x + 2.0, y + 2.0, 50.0, 50.0, 10.0);
        cr.set_source_rgba(ar, ag, ab, 0.24);
        cr.fill_preserve()?;
        cr.set_source_rgba(ar, ag, ab, 0.50);
        cr.set_line_width(1.0);
        cr.stroke()?;
    }

    if let Some(ref ic) = tile.icon {
        let iw = ic.width() as f64;
        let ih = ic.height() as f64;
        cr.set_source_surface(ic, x + (54.0 - iw) / 2.0, y + (54.0 - ih) / 2.0)?;
        cr.paint()?;
    }

    if glass || tile.kind == TileKind::Bfb {
        if let Some(ref shine) = assets.sq_shine {
            cr.set_source_surface(shine, x, y)?;
            cr.paint_with_alpha(0.60)?;
        }
        if let Some(ref edge) = assets.sq_edge {
            cr.set_source_surface(edge, x, y)?;
            cr.paint_with_alpha(if hovered { 0.94 } else { 0.74 })?;
        }
    }

    if active || running {
        let pip_rgba = if active { (1.0, 1.0, 1.0, 0.98) } else { (ar, ag, ab, 0.96) };
        cr.set_source_rgba(pip_rgba.0, pip_rgba.1, pip_rgba.2, pip_rgba.3);
        match assets.prefs.launcher_pos {
            LauncherPos::Left => {
                let ph = if active { 20.0 } else { 12.0 };
                draw_rounded_rect(cr, x - 5.0, y + (54.0 - ph) / 2.0, 3.5, ph, 1.8);
                cr.fill()?;
            }
            LauncherPos::Right => {
                let ph = if active { 20.0 } else { 12.0 };
                draw_rounded_rect(cr, x + 55.5, y + (54.0 - ph) / 2.0, 3.5, ph, 1.8);
                cr.fill()?;
            }
            LauncherPos::Bottom => {
                let pw = if active { 20.0 } else { 12.0 };
                draw_rounded_rect(cr, x + (54.0 - pw) / 2.0, y + 54.0, pw, 3.5, 1.8);
                cr.fill()?;
            }
        }
    }
    Ok(())
}

/// Renders the entire 1:1 Unity 7.8 + MUA Unite overlay chrome.
pub fn render_shell_overlay(
    assets: &mut UnityAssets,
    ui: &mut UiShellState,
    w: i32,
    h: i32,
) -> anyhow::Result<Vec<u8>> {
    ui.hit_rects.clear();
    ui.global_menu_rects.clear();
    ui.appmenu_item_rects.clear();
    ui.appmenu_sub_rects.clear();
    ui.hud_row_rects.clear();
    // Ensure pixel-aligned 3-pass Gaussian blurred backdrop wallpaper is ready for this screen size
    assets.ensure_blurred_wallpaper(w, h);
    let mut surf = ImageSurface::create(Format::ARgb32, w, h)?;
    {
        let cr = Context::new(&surf)?;
        cr.set_operator(Operator::Source);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
        cr.paint()?;
        cr.set_operator(Operator::Over);

        let (ar, ag, ab) = assets.prefs.accent_rgb;
        let (cr_r, cr_g, cr_b) = assets.chameleon;
        let panel_y = match assets.prefs.panel_pos {
            PanelPos::Top => 0,
            PanelPos::Bottom => h - PANEL_H,
        };

        // ============================================================
        // 1. NEW UNITY 7.8 CHAMELEON GAUSSIAN-BLURRED GLASS PANEL (1:1 Match!)
        // ============================================================
        cr.save()?;
        cr.rectangle(0.0, panel_y as f64, w as f64, PANEL_H as f64);
        cr.clip();
        if let Some(ref bwp) = assets.blurred_wallpaper {
            cr.set_source_surface(bwp, 0.0, 0.0)?;
            cr.paint()?;
        }
        let pgrad = LinearGradient::new(0.0, panel_y as f64, 0.0, (panel_y + PANEL_H) as f64);
        pgrad.add_color_stop_rgba(0.0, cr_r * 0.88 + 0.02, cr_g * 0.88 + 0.02, cr_b * 0.88 + 0.02, 0.68);
        pgrad.add_color_stop_rgba(1.0, cr_r * 0.72 + 0.01, cr_g * 0.72 + 0.01, cr_b * 0.72 + 0.01, 0.76);
        cr.set_source(&pgrad)?;
        cr.rectangle(0.0, panel_y as f64, w as f64, PANEL_H as f64);
        cr.fill()?;
        cr.restore()?;

        let edge_y = match assets.prefs.panel_pos {
            PanelPos::Top => (panel_y + PANEL_H - 1) as f64,
            PanelPos::Bottom => panel_y as f64,
        };
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
        cr.rectangle(0.0, edge_y, w as f64, 1.0);
        cr.fill()?;

        // Left: Maximized / Dash window controls (authentic Unity Dash SVGs, 3px spacing!) + Active Title
        let mut left_x = 10;
        if ui.active_window_maximized || ui.dash_open {
            let by = (panel_y + (PANEL_H - 19) / 2) as f64;
            let bx0 = 8;
            if let Some(ref ic) = assets.dash_btn_close {
                cr.set_source_surface(ic, bx0 as f64, by)?;
                cr.paint()?;
            }
            ui.hit_rects.push(HitRect {
                x: bx0,
                y: panel_y,
                w: 20,
                h: PANEL_H,
                action: if ui.dash_open { UiHitAction::DashClose } else { UiHitAction::PanelWinClose },
            });
            if !ui.dash_open {
                if let Some(ref ic) = assets.dash_btn_min {
                    cr.set_source_surface(ic, (bx0 + 22) as f64, by)?;
                    cr.paint()?;
                }
                ui.hit_rects.push(HitRect {
                    x: bx0 + 22,
                    y: panel_y,
                    w: 20,
                    h: PANEL_H,
                    action: UiHitAction::PanelWinMin,
                });
                if let Some(ref ic) = assets.dash_btn_unmax.as_ref().or(assets.dash_btn_max.as_ref()) {
                    cr.set_source_surface(ic, (bx0 + 44) as f64, by)?;
                    cr.paint()?;
                }
                ui.hit_rects.push(HitRect {
                    x: bx0 + 44,
                    y: panel_y,
                    w: 20,
                    h: PANEL_H,
                    action: UiHitAction::PanelWinUnmax,
                });
                left_x = bx0 + 72;
            } else {
                let max_ic = if ui.dash_maximized {
                    assets.dash_btn_unmax.as_ref().or(assets.dash_btn_max.as_ref())
                } else {
                    assets.dash_btn_max.as_ref()
                };
                if let Some(ic) = max_ic {
                    cr.set_source_surface(ic, (bx0 + 22) as f64, by)?;
                    cr.paint()?;
                }
                ui.hit_rects.push(HitRect {
                    x: bx0 + 22,
                    y: panel_y,
                    w: 20,
                    h: PANEL_H,
                    action: UiHitAction::DashToggleMaximize,
                });
                left_x = bx0 + 50;
            }
        }

        let title_display = if ui.dash_open {
            "Dash"
        } else if ui.hud_open {
            "HUD"
        } else {
            &ui.active_title
        };
        let max_title_w = if !ui.dash_open && !ui.hud_open && !ui.app_menu.top_menus.is_empty() {
            190
        } else {
            320
        };
        let (title_w, _) = draw_text(
            &cr,
            title_display,
            "Ubuntu Bold 10",
            left_x as f64,
            (panel_y + 4) as f64,
            Some(max_title_w),
            (0.96, 0.96, 0.96, 0.96),
            false,
        );

        // Unity 7 Global Menu Bar right inside Top Panel (for active app's exported D-Bus menus!)
        if !ui.dash_open && !ui.hud_open && !ui.app_menu.top_menus.is_empty() {
            let mut mx = left_x + title_w.min(max_title_w) + 12;
            let right_limit = w - 340;
            // Subtle vertical separator between Active App Title and Global Menu
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
            cr.rectangle((mx - 6) as f64, (panel_y + 6) as f64, 1.0, (PANEL_H - 12) as f64);
            cr.fill()?;

            for (idx, top_menu) in ui.app_menu.top_menus.iter().enumerate() {
                let lay = pangocairo::functions::create_layout(&cr);
                lay.set_font_description(Some(&FontDescription::from_string("Ubuntu 9.5")));
                lay.set_text(&top_menu.label);
                let (mw, _) = lay.pixel_size();
                let pill_w = mw + 16;
                if mx + pill_w > right_limit {
                    break;
                }
                let is_open = ui.open_appmenu_idx == Some(idx);
                let is_hov = ui.hovered_appmenu_top == Some(idx);
                if is_open {
                    draw_rounded_rect(&cr, mx as f64, (panel_y + 2) as f64, pill_w as f64, (PANEL_H - 4) as f64, 4.0);
                    cr.set_source_rgba(ar, ag, ab, 0.88);
                    cr.fill()?;
                } else if is_hov {
                    draw_rounded_rect(&cr, mx as f64, (panel_y + 2) as f64, pill_w as f64, (PANEL_H - 4) as f64, 4.0);
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
                    cr.fill()?;
                }
                draw_text(
                    &cr,
                    &top_menu.label,
                    "Ubuntu 9.5",
                    (mx + 8) as f64,
                    (panel_y + 4) as f64,
                    Some(mw + 4),
                    (1.0, 1.0, 1.0, if is_open || is_hov { 1.0 } else { 0.88 }),
                    false,
                );
                ui.global_menu_rects.push((mx, panel_y, pill_w, PANEL_H, idx));
                ui.hit_rects.push(HitRect {
                    x: mx,
                    y: panel_y,
                    w: pill_w,
                    h: PANEL_H,
                    action: UiHitAction::GlobalMenuTop(idx),
                });
                mx += pill_w + 2;
            }
        }

        // Right-to-left: EXACT 1:1 Unity 7.8 Panel Shell (Peek | Date+Time+Notif | Control Center Pill | Weather Pill)
        let mut rx = w;

        // 1) Top-Right / Bottom-Right Peek-to-Desktop Corner Strip (12px right beside Date & Time)
        rx -= 12;
        if ui.show_desktop_active {
            cr.set_source_rgba(ar, ag, ab, 0.55);
            cr.rectangle(rx as f64, panel_y as f64, 12.0, PANEL_H as f64);
            cr.fill()?;
        } else if is_hov(ui, rx, panel_y, 12, PANEL_H) {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
            cr.rectangle(rx as f64, panel_y as f64, 12.0, PANEL_H as f64);
            cr.fill()?;
        }
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.28);
        cr.rectangle(rx as f64, (panel_y + 4) as f64, 1.0, (PANEL_H - 8) as f64);
        cr.fill()?;
        ui.hit_rects.push(HitRect {
            x: rx,
            y: panel_y,
            w: 12,
            h: PANEL_H,
            action: UiHitAction::PeekDesktop,
        });
        rx -= 5;

        // 2) Date & Time + Notification Dot Pill (opens Notification & Calendar Center!)
        let now = Local::now();
        let clock_str = now.format("%a %b %e  %l:%M %p").to_string().replace("  ", " ");
        let nc_w = 148;
        rx -= nc_w;
        let nc_open = ui.open_menu == IndicatorMenu::NotificationCenter;
        draw_rounded_rect(&cr, rx as f64, (panel_y + 3) as f64, nc_w as f64, (PANEL_H - 6) as f64, 5.0);
        if nc_open {
            cr.set_source_rgba(ar, ag, ab, 0.85);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
        }
        cr.fill()?;
        draw_text(
            &cr,
            &clock_str,
            "Ubuntu Medium 9.5",
            (rx + 6) as f64,
            (panel_y + 5) as f64,
            Some(nc_w - 22),
            (1.0, 1.0, 1.0, 0.96),
            true,
        );
        // Subtle notification indicator dot (accent if unread, dim white if DND/empty)
        cr.arc((rx + nc_w - 10) as f64, (panel_y + PANEL_H / 2) as f64, 3.2, 0.0, 2.0 * PI);
        if !assets.cc.notifications.is_empty() && !assets.cc.dnd_on {
            cr.set_source_rgba(ar, ag, ab, 1.0);
        } else if assets.cc.dnd_on {
            cr.set_source_rgba(0.95, 0.65, 0.25, 0.75);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.35);
        }
        cr.fill()?;
        ui.hit_rects.push(HitRect {
            x: rx,
            y: panel_y,
            w: nc_w,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::NotificationCenter),
        });
        rx -= 6;

        // 3) Unified Control Center Pill (Wi-Fi + Bluetooth + Volume + Battery — opens Control Center!)
        let cc_w = 104;
        rx -= cc_w;
        let cc_open = ui.open_menu == IndicatorMenu::ControlCenter;
        draw_rounded_rect(&cr, rx as f64, (panel_y + 3) as f64, cc_w as f64, (PANEL_H - 6) as f64, 5.0);
        if cc_open {
            cr.set_source_rgba(ar, ag, ab, 0.85);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
        }
        cr.fill()?;

        let mut ix = rx + 8;
        let iy = (panel_y + (PANEL_H - 15) / 2) as f64;
        if let Some(ref ic) = assets.ind_wifi {
            cr.set_source_surface(ic, ix as f64, iy)?;
            cr.paint_with_alpha(if assets.cc.wifi_on { 0.96 } else { 0.38 })?;
        }
        ix += 22;
        if let Some(ref ic) = assets.ind_bt {
            cr.set_source_surface(ic, ix as f64, iy)?;
            cr.paint_with_alpha(if assets.cc.bt_on { 0.96 } else { 0.38 })?;
        }
        ix += 22;
        if let Some(ref ic) = assets.ind_vol {
            cr.set_source_surface(ic, ix as f64, iy)?;
            cr.paint_with_alpha(if assets.cc.volume_muted { 0.38 } else { 0.96 })?;
        }
        ix += 22;
        if let Some(ref ic) = assets.ind_bat {
            cr.set_source_surface(ic, ix as f64, iy)?;
            cr.paint_with_alpha(0.96)?;
        }
        ui.hit_rects.push(HitRect {
            x: rx,
            y: panel_y,
            w: cc_w,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::ControlCenter),
        });
        rx -= 6;

        // 4) Live Weather Pill (when enabled and weather data is cached)
        if assets.prefs.show_panel_weather {
            let wx_lbl = match assets.weather {
                Some(ref wx) => format!("{} {}", wx.glyph, wx.temp_text),
                None => "☀ Weather".to_string(),
            };
            let wx_w = 74;
            rx -= wx_w;
            draw_rounded_rect(&cr, rx as f64, (panel_y + 3) as f64, wx_w as f64, (PANEL_H - 6) as f64, 5.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
            cr.fill()?;
            draw_text(
                &cr,
                &wx_lbl,
                "Ubuntu 9",
                rx as f64,
                (panel_y + 5) as f64,
                Some(wx_w),
                (0.95, 0.95, 0.96, 0.94),
                true,
            );
            ui.hit_rects.push(HitRect {
                x: rx,
                y: panel_y,
                w: wx_w,
                h: PANEL_H,
                action: UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-weather".to_string()),
            });
        }

        // ============================================================
        // 2. UNITY 7.8 CHAMELEON LAUNCHER (Left / Right / Bottom + Compact Dock)
        // ============================================================
        let dock_mode = assets.prefs.launcher_dock_mode;
        let lpos = assets.prefs.launcher_pos;
        let top_bound = if assets.prefs.panel_pos == PanelPos::Top { PANEL_H } else { 0 };
        let bot_bound = if assets.prefs.panel_pos == PanelPos::Bottom { h - PANEL_H } else { h };
        let avail_h = (bot_bound - top_bound).max(120);
        let tile_step = 58;
        let total_tiles = assets.launcher_tiles.len() + 1;

        let mut hovered_tip: Option<(i32, i32, String)> = None;

        match lpos {
            LauncherPos::Left | LauncherPos::Right => {
                let max_visible = ((avail_h - 16) / tile_step).max(2) as usize;
                let n_apps = assets.launcher_tiles.len().min(max_visible.saturating_sub(1));
                let shown_total = n_apps + 1;
                let content_h = (shown_total as i32) * tile_step + 12;

                let (lx, ly, lw, lh) = if dock_mode {
                    let dh = content_h.min(avail_h - 16);
                    let dy = top_bound + (avail_h - dh) / 2;
                    let dx = if lpos == LauncherPos::Left { 8 } else { w - LAUNCHER_W - 8 };
                    (dx, dy, LAUNCHER_W, dh)
                } else {
                    let dx = if lpos == LauncherPos::Left { 0 } else { w - LAUNCHER_W };
                    (dx, top_bound, LAUNCHER_W, avail_h)
                };

                if dock_mode {
                    paint_chameleon_glass_panel(&cr, assets, lx as f64, ly as f64, lw as f64, lh as f64, 12.0, 0.80)?;
                } else {
                    cr.save()?;
                    cr.rectangle(lx as f64, ly as f64, lw as f64, lh as f64);
                    cr.clip();
                    if let Some(ref bwp) = assets.blurred_wallpaper {
                        cr.set_source_surface(bwp, 0.0, 0.0)?;
                        cr.paint()?;
                    }
                    cr.set_source_rgba(cr_r * 0.90, cr_g * 0.90, cr_b * 0.90, 0.62);
                    cr.rectangle(lx as f64, ly as f64, lw as f64, lh as f64);
                    cr.fill()?;
                    cr.restore()?;
                    let bevel_x = if lpos == LauncherPos::Left { (lx + lw - 1) as f64 } else { lx as f64 };
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
                    cr.rectangle(bevel_x, ly as f64, 1.0, lh as f64);
                    cr.fill()?;
                }

                cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
                cr.rectangle((lx + 8) as f64, (ly + 63) as f64, (lw - 16) as f64, 1.0);
                cr.fill()?;

                let mut ty = ly + 6;
                for (idx, tile) in assets.launcher_tiles.iter().take(n_apps).enumerate() {
                    let hovered = ui.hovered_launcher_idx == Some(idx as i32);
                    let running = !tile.bin_name.is_empty() && ui.running_bins.contains(&tile.bin_name);
                    let active = tile.kind == TileKind::Bfb && ui.dash_open;
                    draw_squircle_tile(&cr, assets, (lx + 6) as f64, ty as f64, tile, hovered, running, active)?;
                    ui.hit_rects.push(HitRect {
                        x: lx,
                        y: ty,
                        w: lw,
                        h: 54,
                        action: UiHitAction::LauncherTile(idx),
                    });
                    if hovered {
                        hovered_tip = Some((lx, ty, tile.name.clone()));
                    }
                    ty += tile_step;
                }

                let trash_y = if dock_mode { ty } else { ly + lh - 62 };
                let trash_hov = ui.hovered_launcher_idx == Some(-2);
                draw_squircle_tile(&cr, assets, (lx + 6) as f64, trash_y as f64, &assets.trash_tile, trash_hov, false, false)?;
                ui.hit_rects.push(HitRect {
                    x: lx,
                    y: trash_y,
                    w: lw,
                    h: 54,
                    action: UiHitAction::LauncherTrash,
                });
                if trash_hov {
                    hovered_tip = Some((lx, trash_y, assets.trash_tile.name.clone()));
                }
            }
            LauncherPos::Bottom => {
                let max_visible = ((w - 24) / tile_step).max(2) as usize;
                let n_apps = assets.launcher_tiles.len().min(max_visible.saturating_sub(1));
                let shown_total = (n_apps + 1).min(total_tiles);
                let content_w = (shown_total as i32) * tile_step + 16;

                let (lx, ly, lw, lh) = if dock_mode {
                    let dw = content_w.min(w - 24);
                    let dx = (w - dw) / 2;
                    let dy = bot_bound - LAUNCHER_W - 8;
                    (dx, dy, dw, LAUNCHER_W)
                } else {
                    (0, bot_bound - LAUNCHER_W, w, LAUNCHER_W)
                };

                if dock_mode {
                    paint_chameleon_glass_panel(&cr, assets, lx as f64, ly as f64, lw as f64, lh as f64, 12.0, 0.82)?;
                } else {
                    cr.set_source_rgba(cr_r * 0.90, cr_g * 0.90, cr_b * 0.90, 0.78);
                    cr.rectangle(lx as f64, ly as f64, lw as f64, lh as f64);
                    cr.fill()?;
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.20);
                    cr.rectangle(lx as f64, ly as f64, lw as f64, 1.0);
                    cr.fill()?;
                }

                let mut tx = lx + 8;
                for (idx, tile) in assets.launcher_tiles.iter().take(n_apps).enumerate() {
                    let hovered = ui.hovered_launcher_idx == Some(idx as i32);
                    let running = !tile.bin_name.is_empty() && ui.running_bins.contains(&tile.bin_name);
                    let active = tile.kind == TileKind::Bfb && ui.dash_open;
                    draw_squircle_tile(&cr, assets, tx as f64, (ly + 5) as f64, tile, hovered, running, active)?;
                    ui.hit_rects.push(HitRect {
                        x: tx,
                        y: ly,
                        w: 54,
                        h: lh,
                        action: UiHitAction::LauncherTile(idx),
                    });
                    if hovered {
                        hovered_tip = Some((tx, ly, tile.name.clone()));
                    }
                    tx += tile_step;
                }

                let trash_x = if dock_mode { tx } else { lx + lw - 62 };
                let trash_hov = ui.hovered_launcher_idx == Some(-2);
                draw_squircle_tile(&cr, assets, trash_x as f64, (ly + 5) as f64, &assets.trash_tile, trash_hov, false, false)?;
                ui.hit_rects.push(HitRect {
                    x: trash_x,
                    y: ly,
                    w: 54,
                    h: lh,
                    action: UiHitAction::LauncherTrash,
                });
                if trash_hov {
                    hovered_tip = Some((trash_x, ly, assets.trash_tile.name.clone()));
                }
            }
        }

        // Side-aware Unity 7 dark rounded pointer tooltip
        if let Some((tip_x, tip_y, tip_name)) = hovered_tip {
            let layout = pangocairo::functions::create_layout(&cr);
            layout.set_font_description(Some(&FontDescription::from_string("Ubuntu 10")));
            layout.set_text(&tip_name);
            let (tw, th) = layout.pixel_size();
            let bw = (tw + 20) as f64;
            let bh = (th + 10) as f64;
            let (bx, by) = match lpos {
                LauncherPos::Left => ((tip_x + LAUNCHER_W + 9) as f64, (tip_y + 27 - (th + 10) / 2) as f64),
                LauncherPos::Right => ((tip_x - 9) as f64 - bw, (tip_y + 27 - (th + 10) / 2) as f64),
                LauncherPos::Bottom => ((tip_x + 27) as f64 - bw / 2.0, (tip_y - 9) as f64 - bh),
            };
            draw_rounded_rect(&cr, bx, by, bw, bh, 5.0);
            cr.set_source_rgba(0.11, 0.10, 0.10, 0.92);
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
            cr.set_line_width(1.0);
            cr.stroke()?;
            draw_text(&cr, &tip_name, "Ubuntu 10", bx + 10.0, by + 5.0, None, (1.0, 1.0, 1.0, 1.0), false);
        }

        // ============================================================
        // 3. 1:1 FROSTED CHAMELEON CONTROL CENTER, NOTIFICATION CENTER & GLOBAL MENU DROPDOWN
        // ============================================================
        match ui.open_menu {
            IndicatorMenu::ControlCenter => render_control_center(&cr, assets, ui, w, h)?,
            IndicatorMenu::NotificationCenter => render_notification_center(&cr, assets, ui, w, h)?,
            IndicatorMenu::None => {}
        }
        if ui.open_appmenu_idx.is_some() && !ui.dash_open && !ui.hud_open {
            render_global_menu_dropdown(&cr, assets, ui, w, h)?;
        }

        // ============================================================
        // 4. PURE CLASSIC UNITY 7.8 / 7.5 DASH (ALL 13 SCOPES & LENSES!)
        // ============================================================
        if ui.dash_open {
            render_dash(&cr, assets, ui, w, h)?;
        }

        // ============================================================
        // 5. AUTHENTIC CANONICAL UNITY 7 HUD (PART OF LAUNCHER & PANEL!)
        // ============================================================
        if ui.hud_open {
            render_hud(&cr, assets, ui, w, h)?;
        }

        // ============================================================
        // 6. EXPO 4-DESKTOPS OVERVIEW
        // ============================================================
        if ui.expo_open {
            render_expo(&cr, assets, ui, w, h)?;
        }

        // ============================================================
        // 7. RIGHT-CLICK FROSTED GAUSSIAN CONTEXT MENU (Desktop / Launcher / Panel)
        // ============================================================
        if ui.context_menu.is_some() {
            render_context_menu(&cr, assets, ui, w, h)?;
        }
    }
    surf.flush();
    let data = surf.data()?.to_vec();
    Ok(data)
}

/// Draws crisp monochrome white vector icons for Control Center (no colored emojis!).
fn draw_cc_glyph(cr: &Context, kind: &str, cx: f64, cy: f64, r: f64) -> cairo::Result<()> {
    cr.save()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
    cr.set_line_width(1.6);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    match kind {
        "wifi" => {
            for (rad, a) in [(r * 0.95, 0.95), (r * 0.62, 0.90)] {
                cr.set_source_rgba(1.0, 1.0, 1.0, a);
                cr.new_sub_path();
                cr.arc(cx, cy + r * 0.35, rad, -PI * 0.78, -PI * 0.22);
                cr.stroke()?;
            }
            cr.arc(cx, cy + r * 0.35, 1.8, 0.0, 2.0 * PI);
            cr.fill()?;
        }
        "bt" => {
            cr.move_to(cx - r * 0.35, cy - r * 0.35);
            cr.line_to(cx + r * 0.35, cy + r * 0.35);
            cr.line_to(cx, cy + r * 0.75);
            cr.line_to(cx, cy - r * 0.75);
            cr.line_to(cx + r * 0.35, cy - r * 0.35);
            cr.line_to(cx - r * 0.35, cy + r * 0.35);
            cr.stroke()?;
        }
        "dnd" => {
            cr.arc(cx, cy, r * 0.68, 0.4, 2.0 * PI - 0.8);
            cr.stroke()?;
        }
        "power_mode" => {
            cr.move_to(cx + r * 0.15, cy - r * 0.75);
            cr.line_to(cx - r * 0.40, cy + r * 0.08);
            cr.line_to(cx + r * 0.05, cy + r * 0.08);
            cr.line_to(cx - r * 0.15, cy + r * 0.75);
            cr.line_to(cx + r * 0.42, cy - r * 0.08);
            cr.line_to(cx - r * 0.05, cy - r * 0.08);
            cr.close_path();
            cr.fill()?;
        }
        "fnlock" => {
            draw_rounded_rect(cr, cx - r * 0.75, cy - r * 0.50, r * 1.5, r * 1.0, 2.0);
            cr.stroke()?;
            cr.move_to(cx - r * 0.35, cy);
            cr.line_to(cx + r * 0.35, cy);
            cr.stroke()?;
        }
        "clipboard" => {
            draw_rounded_rect(cr, cx - r * 0.52, cy - r * 0.60, r * 1.04, r * 1.25, 2.0);
            cr.stroke()?;
            cr.rectangle(cx - r * 0.25, cy - r * 0.78, r * 0.50, r * 0.28);
            cr.fill()?;
        }
        "sun" => {
            cr.arc(cx, cy, r * 0.36, 0.0, 2.0 * PI);
            cr.stroke()?;
            for i in 0..8 {
                let a = (i as f64) * PI / 4.0;
                cr.move_to(cx + a.cos() * r * 0.56, cy + a.sin() * r * 0.56);
                cr.line_to(cx + a.cos() * r * 0.82, cy + a.sin() * r * 0.82);
            }
            cr.stroke()?;
        }
        "vol" | "vol_mute" => {
            cr.move_to(cx - r * 0.65, cy - r * 0.25);
            cr.line_to(cx - r * 0.30, cy - r * 0.25);
            cr.line_to(cx + r * 0.10, cy - r * 0.60);
            cr.line_to(cx + r * 0.10, cy + r * 0.60);
            cr.line_to(cx - r * 0.30, cy + r * 0.25);
            cr.line_to(cx - r * 0.65, cy + r * 0.25);
            cr.close_path();
            cr.fill()?;
            if kind == "vol" {
                cr.new_sub_path();
                cr.arc(cx + r * 0.12, cy, r * 0.45, -0.75, 0.75);
                cr.stroke()?;
            } else {
                cr.move_to(cx + r * 0.32, cy - r * 0.32);
                cr.line_to(cx + r * 0.75, cy + r * 0.32);
                cr.move_to(cx + r * 0.75, cy - r * 0.32);
                cr.line_to(cx + r * 0.32, cy + r * 0.32);
                cr.stroke()?;
            }
        }
        "settings" => {
            cr.arc(cx, cy, r * 0.34, 0.0, 2.0 * PI);
            cr.stroke()?;
            for i in 0..8 {
                let a = (i as f64) * PI / 4.0;
                cr.move_to(cx + a.cos() * r * 0.48, cy + a.sin() * r * 0.48);
                cr.line_to(cx + a.cos() * r * 0.74, cy + a.sin() * r * 0.74);
            }
            cr.stroke()?;
        }
        "lock" => {
            draw_rounded_rect(cr, cx - r * 0.50, cy - r * 0.05, r * 1.0, r * 0.75, 2.0);
            cr.stroke()?;
            cr.new_sub_path();
            cr.arc(cx, cy - r * 0.08, r * 0.34, PI, 2.0 * PI);
            cr.stroke()?;
        }
        "logout" => {
            cr.move_to(cx - r * 0.10, cy - r * 0.60);
            cr.line_to(cx - r * 0.58, cy - r * 0.60);
            cr.line_to(cx - r * 0.58, cy + r * 0.60);
            cr.line_to(cx - r * 0.10, cy + r * 0.60);
            cr.stroke()?;
            cr.move_to(cx - r * 0.15, cy);
            cr.line_to(cx + r * 0.62, cy);
            cr.move_to(cx + r * 0.30, cy - r * 0.32);
            cr.line_to(cx + r * 0.62, cy);
            cr.line_to(cx + r * 0.30, cy + r * 0.32);
            cr.stroke()?;
        }
        "reboot" => {
            cr.arc(cx, cy, r * 0.58, -PI * 0.35, PI * 1.35);
            cr.stroke()?;
            cr.move_to(cx + r * 0.25, cy - r * 0.72);
            cr.line_to(cx + r * 0.62, cy - r * 0.45);
            cr.line_to(cx + r * 0.20, cy - r * 0.25);
            cr.stroke()?;
        }
        "poweroff" => {
            cr.arc(cx, cy + r * 0.05, r * 0.58, -PI * 0.22, PI * 1.22);
            cr.stroke()?;
            cr.move_to(cx, cy - r * 0.72);
            cr.line_to(cx, cy + r * 0.02);
            cr.stroke()?;
        }
        "battery" => {
            draw_rounded_rect(cr, cx - r * 0.72, cy - r * 0.40, r * 1.28, r * 0.80, 1.8);
            cr.stroke()?;
            cr.rectangle(cx + r * 0.60, cy - r * 0.18, r * 0.18, r * 0.36);
            cr.fill()?;
        }
        _ => {}
    }
    cr.restore()?;
    Ok(())
}

// ============================================================================
// 1:1 UNITY 7.8 CHAMELEON GLASS CONTROL CENTER (WITH WIFI / BT / AUDIO SUB-PAGES!)
// ============================================================================
fn render_control_center(
    cr: &Context,
    assets: &mut UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    ui.cc_brightness_rect = None;
    ui.cc_volume_rect = None;
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    let pw = 368;
    let has_media = assets.cc.media.is_some();
    let ph = match ui.cc_page {
        CcPage::Main => if has_media { 494 } else { 404 },
        CcPage::Wifi | CcPage::Bluetooth | CcPage::Audio => 420,
    };
    let px = (screen_w - pw - 14).max(12);
    let py = match assets.prefs.panel_pos {
        PanelPos::Top => PANEL_H + 8,
        PanelPos::Bottom => screen_h - PANEL_H - ph - 8,
    };

    paint_chameleon_glass_panel(cr, assets, px as f64, py as f64, pw as f64, ph as f64, 12.0, 0.88)?;

    let pad = 14;
    let inner_w = pw - pad * 2;
    let mut cy = py + 14;

    // Sub-pages: Wi-Fi Network Picker, Bluetooth Device Manager, Audio Output Switcher
    if ui.cc_page != CcPage::Main {
        let title = match ui.cc_page {
            CcPage::Wifi => "Wi-Fi Networks",
            CcPage::Bluetooth => "Bluetooth Devices",
            CcPage::Audio => "Audio Output",
            CcPage::Main => unreachable!(),
        };
        // Back arrow button
        draw_rounded_rect(cr, (px + pad) as f64, (cy - 2) as f64, 28.0, 24.0, 6.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
        cr.fill()?;
        draw_text(cr, "‹", "Ubuntu Bold 13", (px + pad) as f64, (cy - 3) as f64, Some(28), (1.0, 1.0, 1.0, 0.96), true);
        ui.hit_rects.push(HitRect { x: px + pad, y: cy - 2, w: 28, h: 24, action: UiHitAction::CcOpenPage(CcPage::Main) });

        draw_text(cr, title, "Ubuntu Bold 11", (px + pad + 36) as f64, cy as f64, Some(inner_w - 102), (1.0, 1.0, 1.0, 0.96), false);

        // Refresh button
        let ref_x = px + pw - pad - 56;
        draw_rounded_rect(cr, ref_x as f64, (cy - 2) as f64, 26.0, 24.0, 6.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
        cr.fill()?;
        draw_cc_glyph(cr, "reboot", (ref_x + 13) as f64, (cy + 10) as f64, 7.0)?;
        ui.hit_rects.push(HitRect { x: ref_x, y: cy - 2, w: 26, h: 24, action: UiHitAction::CcRefreshSubpage });

        // Close button
        let cls_x = px + pw - pad - 24;
        draw_rounded_rect(cr, cls_x as f64, (cy - 2) as f64, 24.0, 24.0, 6.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
        cr.fill()?;
        draw_text(cr, "×", "Ubuntu Bold 11", cls_x as f64, (cy - 2) as f64, Some(24), (1.0, 1.0, 1.0, 0.92), true);
        ui.hit_rects.push(HitRect { x: cls_x, y: cy - 2, w: 24, h: 24, action: UiHitAction::ClosePopups });
        cy += 34;

        let list_bottom = py + ph - 50;
        match ui.cc_page {
            CcPage::Wifi => {
                if !assets.cc.wifi_on {
                    draw_text(cr, "Wi-Fi is turned off", "Ubuntu 10", (px + pad) as f64, (cy + 80) as f64, Some(inner_w), (1.0, 1.0, 1.0, 0.65), true);
                } else if assets.cc.wifi_networks.is_empty() {
                    draw_text(cr, "Scanning Wi-Fi networks…", "Ubuntu 10", (px + pad) as f64, (cy + 80) as f64, Some(inner_w), (1.0, 1.0, 1.0, 0.65), true);
                } else {
                    for net in assets.cc.wifi_networks.iter() {
                        if cy + 38 > list_bottom {
                            break;
                        }
                        let row_hov = is_hov(ui, px + pad, cy, inner_w, 36);
                        draw_rounded_rect(cr, (px + pad) as f64, cy as f64, inner_w as f64, 36.0, 7.0);
                        if net.active {
                            cr.set_source_rgba(ar, ag, ab, if row_hov { 0.94 } else { 0.84 });
                            cr.fill_preserve()?;
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.36);
                        } else {
                            cr.set_source_rgba(1.0, 1.0, 1.0, if row_hov { 0.18 } else { 0.08 });
                            cr.fill_preserve()?;
                            cr.set_source_rgba(1.0, 1.0, 1.0, if row_hov { 0.30 } else { 0.14 });
                        }
                        cr.set_line_width(1.0);
                        cr.stroke()?;

                        draw_cc_glyph(cr, "wifi", (px + pad + 18) as f64, (cy + 18) as f64, 7.5)?;
                        draw_text(cr, &net.ssid, if net.active { "Ubuntu Bold 9.5" } else { "Ubuntu 9.5" }, (px + pad + 34) as f64, (cy + 9) as f64, Some(inner_w - 108), (1.0, 1.0, 1.0, 0.96), false);

                        let meta = if net.active {
                            format!("✓ {}%", net.signal)
                        } else if net.secured {
                            format!("{}%", net.signal)
                        } else {
                            format!("Open {}%", net.signal)
                        };
                        if net.secured && !net.active {
                            draw_cc_glyph(cr, "lock", (px + pw - pad - 56) as f64, (cy + 18) as f64, 5.5)?;
                        }
                        draw_text(cr, &meta, "Ubuntu 8", (px + pw - pad - 48) as f64, (cy + 11) as f64, Some(44), (1.0, 1.0, 1.0, 0.82), true);
                        ui.hit_rects.push(HitRect {
                            x: px + pad,
                            y: cy,
                            w: inner_w,
                            h: 36,
                            action: UiHitAction::CcConnectWifi(net.ssid.clone(), net.secured),
                        });
                        cy += 41;
                    }
                }
                let fy = py + ph - 40;
                draw_rounded_rect(cr, (px + pad) as f64, fy as f64, inner_w as f64, 28.0, 6.0);
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
                cr.fill()?;
                draw_text(cr, "Open Network & Wi-Fi Settings…", "Ubuntu 9", (px + pad) as f64, (fy + 6) as f64, Some(inner_w), (1.0, 1.0, 1.0, 0.94), true);
                ui.hit_rects.push(HitRect { x: px + pad, y: fy, w: inner_w, h: 28, action: UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-connectivity".into()) });
            }
            CcPage::Bluetooth => {
                if !assets.cc.bt_on {
                    draw_text(cr, "Bluetooth is turned off", "Ubuntu 10", (px + pad) as f64, (cy + 80) as f64, Some(inner_w), (1.0, 1.0, 1.0, 0.65), true);
                } else if assets.cc.bt_devices.is_empty() {
                    draw_text(cr, "No paired Bluetooth devices", "Ubuntu 10", (px + pad) as f64, (cy + 80) as f64, Some(inner_w), (1.0, 1.0, 1.0, 0.65), true);
                } else {
                    for dev in assets.cc.bt_devices.iter() {
                        if cy + 38 > list_bottom {
                            break;
                        }
                        draw_rounded_rect(cr, (px + pad) as f64, cy as f64, inner_w as f64, 36.0, 7.0);
                        if dev.connected {
                            cr.set_source_rgba(ar, ag, ab, 0.84);
                            cr.fill_preserve()?;
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.32);
                        } else {
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
                            cr.fill_preserve()?;
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
                        }
                        cr.set_line_width(1.0);
                        cr.stroke()?;

                        draw_cc_glyph(cr, "bt", (px + pad + 18) as f64, (cy + 18) as f64, 7.5)?;
                        draw_text(cr, &dev.name, if dev.connected { "Ubuntu Bold 9.5" } else { "Ubuntu 9.5" }, (px + pad + 34) as f64, (cy + 9) as f64, Some(inner_w - 118), (1.0, 1.0, 1.0, 0.96), false);
                        draw_text(cr, if dev.connected { "Connected" } else { "Connect" }, "Ubuntu 8", (px + pw - pad - 76) as f64, (cy + 11) as f64, Some(70), (1.0, 1.0, 1.0, 0.86), true);
                        ui.hit_rects.push(HitRect {
                            x: px + pad,
                            y: cy,
                            w: inner_w,
                            h: 36,
                            action: UiHitAction::CcToggleBtDevice(dev.mac.clone(), dev.connected),
                        });
                        cy += 41;
                    }
                }
                let fy = py + ph - 40;
                draw_rounded_rect(cr, (px + pad) as f64, fy as f64, inner_w as f64, 28.0, 6.0);
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
                cr.fill()?;
                draw_text(cr, "Pair & Manage Bluetooth Devices…", "Ubuntu 9", (px + pad) as f64, (fy + 6) as f64, Some(inner_w), (1.0, 1.0, 1.0, 0.94), true);
                ui.hit_rects.push(HitRect { x: px + pad, y: fy, w: inner_w, h: 28, action: UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-connectivity --tab bluetooth".into()) });
            }
            CcPage::Audio => {
                if assets.cc.audio_sinks.is_empty() {
                    draw_text(cr, "No audio output devices found", "Ubuntu 10", (px + pad) as f64, (cy + 80) as f64, Some(inner_w), (1.0, 1.0, 1.0, 0.65), true);
                } else {
                    for sink in assets.cc.audio_sinks.iter() {
                        if cy + 38 > list_bottom {
                            break;
                        }
                        draw_rounded_rect(cr, (px + pad) as f64, cy as f64, inner_w as f64, 36.0, 7.0);
                        if sink.active {
                            cr.set_source_rgba(ar, ag, ab, 0.84);
                            cr.fill_preserve()?;
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.32);
                        } else {
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
                            cr.fill_preserve()?;
                            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
                        }
                        cr.set_line_width(1.0);
                        cr.stroke()?;

                        draw_cc_glyph(cr, "vol", (px + pad + 18) as f64, (cy + 18) as f64, 7.5)?;
                        draw_text(cr, &sink.desc, if sink.active { "Ubuntu Bold 9" } else { "Ubuntu 9" }, (px + pad + 34) as f64, (cy + 10) as f64, Some(inner_w - 64), (1.0, 1.0, 1.0, 0.96), false);
                        if sink.active {
                            draw_text(cr, "✓", "Ubuntu Bold 10", (px + pw - pad - 24) as f64, (cy + 8) as f64, Some(20), (1.0, 1.0, 1.0, 0.98), true);
                        }
                        ui.hit_rects.push(HitRect {
                            x: px + pad,
                            y: cy,
                            w: inner_w,
                            h: 36,
                            action: UiHitAction::CcSelectAudioSink(sink.name.clone()),
                        });
                        cy += 41;
                    }
                }
                let fy = py + ph - 40;
                draw_rounded_rect(cr, (px + pad) as f64, fy as f64, inner_w as f64, 28.0, 6.0);
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
                cr.fill()?;
                draw_text(cr, "Open Sound Settings…", "Ubuntu 9", (px + pad) as f64, (fy + 6) as f64, Some(inner_w), (1.0, 1.0, 1.0, 0.94), true);
                ui.hit_rects.push(HitRect { x: px + pad, y: fy, w: inner_w, h: 28, action: UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-control-center sound".into()) });
            }
            CcPage::Main => {}
        }
        return Ok(());
    }

    // Main Control Center Page
    draw_text(cr, "Control Center", "Ubuntu Bold 11", (px + pad) as f64, cy as f64, Some(inner_w - 30), (1.0, 1.0, 1.0, 0.96), false);
    draw_rounded_rect(cr, (px + pw - pad - 24) as f64, (cy - 2) as f64, 24.0, 22.0, 6.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
    cr.fill()?;
    draw_text(cr, "×", "Ubuntu Bold 11", (px + pw - pad - 24) as f64, (cy - 2) as f64, Some(24), (1.0, 1.0, 1.0, 0.90), true);
    ui.hit_rects.push(HitRect { x: px + pw - pad - 24, y: cy - 2, w: 24, h: 22, action: UiHitAction::ClosePopups });
    cy += 30;

    // 2x3 Quick Toggles Grid — Wi-Fi & Bluetooth are SPLIT TILES with right `›` selector arrow!
    let tile_w = (inner_w - 8) / 2;
    let tile_h = 48;
    let arrow_w = 28;
    let tiles: [(&str, &str, String, bool, UiHitAction, Option<CcPage>); 6] = [
        ("wifi", "Wi-Fi", assets.cc.wifi_ssid.clone(), assets.cc.wifi_on, UiHitAction::CcToggleWifi, Some(CcPage::Wifi)),
        ("bt", "Bluetooth", assets.cc.bt_label.clone(), assets.cc.bt_on, UiHitAction::CcToggleBt, Some(CcPage::Bluetooth)),
        ("dnd", "Do Not Disturb", if assets.cc.dnd_on { "On".into() } else { "Off".into() }, assets.cc.dnd_on, UiHitAction::CcToggleDnd, None),
        ("power_mode", "Power Mode", assets.cc.power_profile.clone(), assets.cc.power_profile == "Performance", UiHitAction::CcCyclePower, None),
        ("fnlock", "Fn-Lock", if assets.cc.fn_lock { "F-Keys".into() } else { "Media Keys".into() }, assets.cc.fn_lock, UiHitAction::CcToggleFnLock, None),
        ("clipboard", "Clipboard", "History & Emoji".into(), false, UiHitAction::OpenCommand("/opt/unity-7.8/libexec/unity-78-clipboard-emoji --clipboard".into()), None),
    ];

    for (idx, (glyph, title, sub, active, act, subpage)) in tiles.into_iter().enumerate() {
        let col = (idx % 2) as i32;
        let row = (idx / 2) as i32;
        let tx = px + pad + col * (tile_w + 8);
        let ty = cy + row * (tile_h + 8);
        let left_w = if subpage.is_some() { tile_w - arrow_w } else { tile_w };
        let hov_left = is_hov(ui, tx, ty, left_w, tile_h);
        let hov_arrow = subpage.is_some() && is_hov(ui, tx + tile_w - arrow_w, ty, arrow_w, tile_h);
        let hov_any = hov_left || hov_arrow;

        draw_rounded_rect(cr, tx as f64, ty as f64, tile_w as f64, tile_h as f64, 8.0);
        if active {
            cr.set_source_rgba(ar, ag, ab, if hov_left { 0.96 } else { 0.86 });
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, if hov_any { 0.44 } else { 0.30 });
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, if hov_left { 0.18 } else { 0.10 });
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, if hov_any { 0.34 } else { 0.16 });
        }
        cr.set_line_width(1.0);
        cr.stroke()?;

        let text_max_w = if subpage.is_some() { tile_w - 42 - arrow_w } else { tile_w - 44 };
        draw_cc_glyph(cr, glyph, (tx + 20) as f64, (ty + 24) as f64, 8.5)?;
        draw_text(cr, title, "Ubuntu Bold 9", (tx + 36) as f64, (ty + 8) as f64, Some(text_max_w), (1.0, 1.0, 1.0, 0.98), false);
        draw_text(cr, &sub, "Ubuntu 8", (tx + 36) as f64, (ty + 26) as f64, Some(text_max_w), (1.0, 1.0, 1.0, if active { 0.90 } else { 0.68 }), false);

        if let Some(page) = subpage {
            // Subtle vertical split hairline + crisp › arrow button with independent hover highlight!
            let ax = tx + tile_w - arrow_w;
            if hov_arrow {
                draw_rounded_rect(cr, (ax + 1) as f64, (ty + 2) as f64, (arrow_w - 3) as f64, (tile_h - 4) as f64, 6.0);
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
                cr.fill()?;
            }
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.24);
            cr.rectangle(ax as f64, (ty + 9) as f64, 1.0, (tile_h - 18) as f64);
            cr.fill()?;
            draw_text(cr, "›", "Ubuntu Bold 13", ax as f64, (ty + 11) as f64, Some(arrow_w), (1.0, 1.0, 1.0, if hov_arrow { 1.0 } else { 0.92 }), true);
            ui.hit_rects.push(HitRect { x: tx, y: ty, w: tile_w - arrow_w, h: tile_h, action: act });
            ui.hit_rects.push(HitRect { x: ax, y: ty, w: arrow_w, h: tile_h, action: UiHitAction::CcOpenPage(page) });
        } else {
            ui.hit_rects.push(HitRect { x: tx, y: ty, w: tile_w, h: tile_h, action: act });
        }
    }
    cy += 3 * (tile_h + 8) + 4;

    // Sliders Section Card (Smooth draggable Brightness + Volume + Audio Output › arrow!)
    let sec_h = 84;
    draw_rounded_rect(cr, (px + pad) as f64, cy as f64, inner_w as f64, sec_h as f64, 8.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.24);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
    cr.set_line_width(1.0);
    cr.stroke()?;

    let sx = px + pad + 36;
    let sw_b = inner_w - 86;
    let sw_v = inner_w - 112;

    // Brightness slider (draggable 5%..100% with smooth hover knob glow)
    let by = cy + 16;
    let hov_b = is_hov(ui, sx - 6, by - 6, sw_b + 12, 26);
    draw_cc_glyph(cr, "sun", (px + pad + 20) as f64, (by + 7) as f64, 8.0)?;
    draw_rounded_rect(cr, sx as f64, (by + 4) as f64, sw_b as f64, 6.0, 3.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, if hov_b { 0.26 } else { 0.18 });
    cr.fill()?;
    let bfill = ((sw_b as f64) * (assets.cc.brightness_pct as f64 / 100.0)).clamp(6.0, sw_b as f64);
    draw_rounded_rect(cr, sx as f64, (by + 4) as f64, bfill, 6.0, 3.0);
    cr.set_source_rgb(ar, ag, ab);
    cr.fill()?;
    if hov_b {
        cr.arc(sx as f64 + bfill, (by + 7) as f64, 10.5, 0.0, 2.0 * PI);
        cr.set_source_rgba(ar, ag, ab, 0.35);
        cr.fill()?;
    }
    cr.arc(sx as f64 + bfill, (by + 7) as f64, if hov_b { 7.8 } else { 6.5 }, 0.0, 2.0 * PI);
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.fill()?;
    draw_text(cr, &format!("{}%", assets.cc.brightness_pct), "Ubuntu 8.5", (sx + sw_b + 8) as f64, by as f64, Some(38), (1.0, 1.0, 1.0, 0.84), false);
    ui.cc_brightness_rect = Some((sx, by - 6, sw_b, 26));

    // Volume slider (draggable 0%..100%) + Audio Output › arrow
    let vy = cy + 52;
    let hov_v = is_hov(ui, sx - 6, vy - 6, sw_v + 12, 26);
    draw_cc_glyph(cr, if assets.cc.volume_muted { "vol_mute" } else { "vol" }, (px + pad + 20) as f64, (vy + 7) as f64, 8.0)?;
    ui.hit_rects.push(HitRect { x: px + pad + 6, y: vy - 4, w: 26, h: 22, action: UiHitAction::CcVolumeMute });
    draw_rounded_rect(cr, sx as f64, (vy + 4) as f64, sw_v as f64, 6.0, 3.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, if hov_v { 0.26 } else { 0.18 });
    cr.fill()?;
    let vfill = ((sw_v as f64) * ((assets.cc.volume_pct.min(100)) as f64 / 100.0)).clamp(4.0, sw_v as f64);
    draw_rounded_rect(cr, sx as f64, (vy + 4) as f64, vfill, 6.0, 3.0);
    cr.set_source_rgb(ar, ag, ab);
    cr.fill()?;
    if hov_v {
        cr.arc(sx as f64 + vfill, (vy + 7) as f64, 10.5, 0.0, 2.0 * PI);
        cr.set_source_rgba(ar, ag, ab, 0.35);
        cr.fill()?;
    }
    cr.arc(sx as f64 + vfill, (vy + 7) as f64, if hov_v { 7.8 } else { 6.5 }, 0.0, 2.0 * PI);
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.fill()?;
    draw_text(cr, &format!("{}%", assets.cc.volume_pct), "Ubuntu 8.5", (sx + sw_v + 6) as f64, vy as f64, Some(36), (1.0, 1.0, 1.0, 0.84), false);
    ui.cc_volume_rect = Some((sx, vy - 6, sw_v, 26));

    // Audio Output Switcher › button
    let aox = px + pw - pad - 28;
    let hov_ao = is_hov(ui, aox, vy - 3, 22, 20);
    draw_rounded_rect(cr, aox as f64, (vy - 3) as f64, 22.0, 20.0, 5.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, if hov_ao { 0.24 } else { 0.10 });
    cr.fill()?;
    draw_text(cr, "›", "Ubuntu Bold 12", aox as f64, (vy - 4) as f64, Some(22), (1.0, 1.0, 1.0, 0.96), true);
    ui.hit_rects.push(HitRect { x: aox, y: vy - 3, w: 22, h: 20, action: UiHitAction::CcOpenPage(CcPage::Audio) });
    cy += sec_h + 10;

    // Live Now Playing Media Controls Card with Thumbnail Preview
    if let Some(media) = assets.cc.media.clone() {
        let mh = 78;
        draw_rounded_rect(cr, (px + pad) as f64, cy as f64, inner_w as f64, mh as f64, 8.0);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.28);
        cr.fill_preserve()?;
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
        cr.stroke()?;

        let ax = (px + pad + 10) as f64;
        let ay = (cy + 13) as f64;
        cr.save()?;
        draw_rounded_rect(cr, ax, ay, 52.0, 52.0, 7.0);
        cr.clip();
        if let Some(art) = assets.get_file_image(&media.art_path, 52) {
            cr.set_source_surface(art, ax, ay)?;
            cr.paint()?;
        } else {
            cr.set_source_rgba(ar, ag, ab, 0.55);
            cr.rectangle(ax, ay, 52.0, 52.0);
            cr.fill()?;
            draw_text(cr, "♫", "Ubuntu Bold 18", ax, ay + 11.0, Some(52), (1.0, 1.0, 1.0, 0.95), true);
        }
        cr.restore()?;

        let tx = px + pad + 72;
        let tw = inner_w - 178;
        draw_text(cr, &media.player, "Ubuntu 7.5", tx as f64, (cy + 10) as f64, Some(tw), (1.0, 1.0, 1.0, 0.62), false);
        draw_text(cr, &media.title, "Ubuntu Bold 9.5", tx as f64, (cy + 25) as f64, Some(tw), (1.0, 1.0, 1.0, 0.98), false);
        draw_text(cr, &media.artist, "Ubuntu 8.5", tx as f64, (cy + 44) as f64, Some(tw), (1.0, 1.0, 1.0, 0.72), false);

        let mx = px + pw - pad - 96;
        let my = cy + 24;
        let btns = [("⏮", "previous"), (if media.playing { "⏸" } else { "▶" }, "play-pause"), ("⏭", "next")];
        for (i, (gl, cmd)) in btns.into_iter().enumerate() {
            let bx = mx + (i as i32) * 30;
            draw_rounded_rect(cr, bx as f64, my as f64, 26.0, 26.0, 13.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, if i == 1 { 0.22 } else { 0.10 });
            cr.fill()?;
            draw_text(cr, gl, "Ubuntu 9", bx as f64, (my + 5) as f64, Some(26), (1.0, 1.0, 1.0, 0.96), true);
            ui.hit_rects.push(HitRect { x: bx, y: my, w: 26, h: 26, action: UiHitAction::CcMediaCmd(cmd.into()) });
        }
        cy += mh + 10;
    }

    // Footer: Battery pill + Settings gear + 4 Circular Power Action buttons
    draw_cc_glyph(cr, "battery", (px + pad + 10) as f64, (cy + 18) as f64, 8.0)?;
    let bat_txt = match read_battery() {
        Some((cap, st)) => format!("{cap}% ({st})"),
        None => "AC Power".to_string(),
    };
    draw_text(cr, &bat_txt, "Ubuntu 9", (px + pad + 24) as f64, (cy + 10) as f64, Some(122), (1.0, 1.0, 1.0, 0.88), false);

    let actions: [(&str, UiHitAction); 5] = [
        ("settings", UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-control-center".into())),
        ("lock", UiHitAction::CcPowerAction("lock".into())),
        ("logout", UiHitAction::CcPowerAction("logout".into())),
        ("reboot", UiHitAction::CcPowerAction("reboot".into())),
        ("poweroff", UiHitAction::CcPowerAction("poweroff".into())),
    ];
    let mut bx = px + pw - pad - 34;
    for (glyph, act) in actions.into_iter().rev() {
        let hov_b = is_hov(ui, bx, cy + 2, 32, 32);
        draw_rounded_rect(cr, bx as f64, (cy + 2) as f64, 32.0, 32.0, 16.0);
        if hov_b {
            cr.set_source_rgba(ar, ag, ab, 0.78);
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.45);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.24);
        }
        cr.set_line_width(1.0);
        cr.stroke()?;
        draw_cc_glyph(cr, glyph, (bx + 16) as f64, (cy + 18) as f64, 8.0)?;
        ui.hit_rects.push(HitRect { x: bx, y: cy + 2, w: 32, h: 32, action: act });
        bx -= 38;
    }

    Ok(())
}

// ============================================================================
// 1:1 UNITY 7.8 CHAMELEON GLASS NOTIFICATION & CALENDAR CENTER
// ============================================================================
fn days_in_month(year: i32, month: u32) -> u32 {
    let next_m = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let first_next = NaiveDate::from_ymd_opt(next_m.0, next_m.1, 1).unwrap();
    let first_cur = NaiveDate::from_ymd_opt(year, month, 1).unwrap();
    (first_next - first_cur).num_days() as u32
}

fn month_name(m: u32) -> &'static str {
    match m {
        1 => "January", 2 => "February", 3 => "March", 4 => "April",
        5 => "May", 6 => "June", 7 => "July", 8 => "August",
        9 => "September", 10 => "October", 11 => "November", _ => "December",
    }
}

fn render_notification_center(
    cr: &Context,
    assets: &UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    let pw = 374;
    let ph = 478;
    let px = (screen_w - pw - 14).max(12);
    let py = match assets.prefs.panel_pos {
        PanelPos::Top => PANEL_H + 8,
        PanelPos::Bottom => screen_h - PANEL_H - ph - 8,
    };

    paint_chameleon_glass_panel(cr, assets, px as f64, py as f64, pw as f64, ph as f64, 12.0, 0.88)?;

    let pad = 14;
    let inner_w = pw - pad * 2;
    let mut cy = py + 14;

    // 1. Notifications Header
    draw_text(cr, "Notifications", "Ubuntu Bold 11", (px + pad) as f64, cy as f64, Some(150), (1.0, 1.0, 1.0, 0.96), false);

    // DND chip
    let dnd_x = px + pw - pad - 142;
    draw_rounded_rect(cr, dnd_x as f64, (cy - 2) as f64, 42.0, 22.0, 6.0);
    if assets.cc.dnd_on {
        cr.set_source_rgba(ar, ag, ab, 0.90);
    } else {
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
    }
    cr.fill()?;
    draw_text(cr, "DND", "Ubuntu Bold 8", dnd_x as f64, (cy + 2) as f64, Some(42), (1.0, 1.0, 1.0, 0.95), true);
    ui.hit_rects.push(HitRect { x: dnd_x, y: cy - 2, w: 42, h: 22, action: UiHitAction::CcToggleDnd });

    // Clear all chip
    let clr_x = dnd_x + 48;
    draw_rounded_rect(cr, clr_x as f64, (cy - 2) as f64, 62.0, 22.0, 6.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
    cr.fill()?;
    draw_text(cr, "Clear all", "Ubuntu 8", clr_x as f64, (cy + 2) as f64, Some(62), (1.0, 1.0, 1.0, 0.90), true);
    ui.hit_rects.push(HitRect { x: clr_x, y: cy - 2, w: 62, h: 22, action: UiHitAction::NotifClearAll });

    // Close button
    let cls_x = px + pw - pad - 24;
    draw_rounded_rect(cr, cls_x as f64, (cy - 2) as f64, 24.0, 22.0, 6.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
    cr.fill()?;
    draw_text(cr, "×", "Ubuntu Bold 11", cls_x as f64, (cy - 2) as f64, Some(24), (1.0, 1.0, 1.0, 0.92), true);
    ui.hit_rects.push(HitRect { x: cls_x, y: cy - 2, w: 24, h: 22, action: UiHitAction::ClosePopups });
    cy += 30;

    // Notifications Feed Card
    let feed_h = 112;
    draw_rounded_rect(cr, (px + pad) as f64, cy as f64, inner_w as f64, feed_h as f64, 8.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.22);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
    cr.stroke()?;

    if assets.cc.notifications.is_empty() {
        draw_text(
            cr,
            if assets.cc.dnd_on { "Do Not Disturb is enabled" } else { "No new notifications" },
            "Ubuntu 9.5",
            (px + pad) as f64,
            (cy + 46) as f64,
            Some(inner_w),
            (1.0, 1.0, 1.0, 0.56),
            true,
        );
    } else {
        let mut ny = cy + 8;
        for n in assets.cc.notifications.iter().take(2) {
            draw_rounded_rect(cr, (px + pad + 8) as f64, ny as f64, (inner_w - 16) as f64, 44.0, 6.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
            cr.fill()?;
            draw_text(cr, &format!("{} • {}", n.app, n.time), "Ubuntu 7.5", (px + pad + 16) as f64, (ny + 4) as f64, Some(inner_w - 32), (1.0, 1.0, 1.0, 0.62), false);
            draw_text(cr, &n.summary, "Ubuntu Bold 9", (px + pad + 16) as f64, (ny + 18) as f64, Some(inner_w - 32), (1.0, 1.0, 1.0, 0.96), false);
            ny += 50;
        }
    }
    cy += feed_h + 12;

    // 2. Interactive Calendar Card
    let cal_h = 294;
    draw_rounded_rect(cr, (px + pad) as f64, cy as f64, inner_w as f64, cal_h as f64, 8.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.24);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
    cr.stroke()?;

    let now = Local::now();
    draw_text(cr, &now.format("%l:%M:%S %p").to_string().trim().to_string(), "Ubuntu Light 20", (px + pad + 12) as f64, (cy + 10) as f64, Some(220), (1.0, 1.0, 1.0, 0.98), false);
    draw_text(cr, &now.format("%A, %B %e, %Y").to_string(), "Ubuntu 9", (px + pad + 12) as f64, (cy + 42) as f64, Some(230), (1.0, 1.0, 1.0, 0.72), false);

    // Today pill button
    let tbtn_x = px + pw - pad - 72;
    draw_rounded_rect(cr, tbtn_x as f64, (cy + 16) as f64, 60.0, 26.0, 5.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.26);
    cr.stroke()?;
    draw_text(cr, "Today", "Ubuntu 9", tbtn_x as f64, (cy + 21) as f64, Some(60), (1.0, 1.0, 1.0, 0.95), true);
    ui.hit_rects.push(HitRect { x: tbtn_x, y: cy + 16, w: 60, h: 26, action: UiHitAction::CalJumpToday });

    // Month Nav bar
    let nav_y = cy + 72;
    draw_rounded_rect(cr, (px + pad + 12) as f64, nav_y as f64, 26.0, 22.0, 5.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
    cr.fill()?;
    draw_text(cr, "‹", "Ubuntu Bold 11", (px + pad + 12) as f64, (nav_y - 1) as f64, Some(26), (1.0, 1.0, 1.0, 0.92), true);
    ui.hit_rects.push(HitRect { x: px + pad + 12, y: nav_y, w: 26, h: 22, action: UiHitAction::CalShiftMonth(-1) });

    draw_text(
        cr,
        &format!("{} {}", month_name(ui.cal_month), ui.cal_year),
        "Ubuntu Bold 10",
        (px + pad + 44) as f64,
        (nav_y + 2) as f64,
        Some(inner_w - 88),
        (1.0, 1.0, 1.0, 0.96),
        true,
    );

    let nxt_x = px + pw - pad - 38;
    draw_rounded_rect(cr, nxt_x as f64, nav_y as f64, 26.0, 22.0, 5.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
    cr.fill()?;
    draw_text(cr, "›", "Ubuntu Bold 11", nxt_x as f64, (nav_y - 1) as f64, Some(26), (1.0, 1.0, 1.0, 0.92), true);
    ui.hit_rects.push(HitRect { x: nxt_x, y: nav_y, w: 26, h: 22, action: UiHitAction::CalShiftMonth(1) });

    // 7-column calendar grid
    let gx0 = px + pad + 12;
    let cell_w = (inner_w - 24) / 7;
    let gy0 = nav_y + 32;
    for (c, d) in ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"].iter().enumerate() {
        draw_text(cr, d, "Ubuntu 8.5", (gx0 + (c as i32) * cell_w) as f64, gy0 as f64, Some(cell_w), (1.0, 1.0, 1.0, 0.60), true);
    }

    let today = now.date_naive();
    let first = NaiveDate::from_ymd_opt(ui.cal_year, ui.cal_month, 1).unwrap_or(today);
    let start_wd = first.weekday().num_days_from_sunday() as i32;
    let n_days = days_in_month(ui.cal_year, ui.cal_month) as i32;

    for day in 1..=n_days {
        let slot = start_wd + (day - 1);
        let col = slot % 7;
        let row = slot / 7;
        let cx = gx0 + col * cell_w;
        let dy_cell = gy0 + 22 + row * 27;
        let is_today = ui.cal_year == today.year() && ui.cal_month == today.month() && day as u32 == today.day();
        if is_today {
            draw_rounded_rect(cr, (cx + 6) as f64, (dy_cell - 2) as f64, (cell_w - 12) as f64, 22.0, 11.0);
            cr.set_source_rgba(ar, ag, ab, 0.95);
            cr.fill()?;
        }
        draw_text(
            cr,
            &day.to_string(),
            if is_today { "Ubuntu Bold 9" } else { "Ubuntu 9" },
            cx as f64,
            dy_cell as f64,
            Some(cell_w),
            (1.0, 1.0, 1.0, if is_today { 1.0 } else { 0.88 }),
            true,
        );
    }
    Ok(())
}

// ============================================================================
// 1:1 CLASSIC UNITY 7.8 / 7.5 DASH (FULL SCOPES & LENSES + SPLIT PREVIEW)
// ============================================================================
fn render_dash(
    cr: &Context,
    assets: &mut UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    let (wx, wy, ww, wh) = work_area(&assets.prefs, screen_w, screen_h);

    // Classic Unity 7.8 windowed Dash by default; expands to fullscreen ONLY when Dash Maximize toggle selected!
    let (dw, dh) = if ui.dash_maximized {
        (ww, wh)
    } else {
        let target_w = (ww - 160).clamp(760, 1020).min(ww);
        let target_h = (wh - 70).clamp(500, 620).min(wh);
        (target_w, target_h)
    };
    let dx = match assets.prefs.launcher_pos {
        LauncherPos::Left => wx,
        LauncherPos::Right => wx + ww - dw,
        LauncherPos::Bottom => wx + (ww - dw) / 2,
    };
    let dy = match assets.prefs.panel_pos {
        PanelPos::Top => wy,
        PanelPos::Bottom => wy + wh - dh,
    };

    let (r, g, b) = assets.chameleon;
    let (ar, ag, ab) = assets.prefs.accent_rgb;

    // Chameleon frosted Dash glass + real dash_sheen.png
    cr.save()?;
    cr.rectangle(dx as f64, dy as f64, dw as f64, dh as f64);
    cr.clip_preserve();
    cr.set_source_rgba(r * 0.86, g * 0.86, b * 0.86, 0.91);
    cr.fill()?;
    if let Some(ref sheen) = assets.dash_sheen {
        cr.set_source_surface(sheen, dx as f64, dy as f64)?;
        cr.paint_with_alpha(0.42)?;
    }
    cr.restore()?;

    if !ui.dash_maximized {
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
        cr.rectangle((dx + dw - 2) as f64, dy as f64, 1.0, (dh - 1) as f64);
        cr.rectangle(dx as f64, (dy + dh - 2) as f64, (dw - 1) as f64, 1.0);
        cr.fill()?;
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.55);
        cr.rectangle((dx + dw - 1) as f64, dy as f64, 1.0, dh as f64);
        cr.rectangle(dx as f64, (dy + dh - 1) as f64, dw as f64, 1.0);
        cr.fill()?;
    }

    // Authentic Classic Unity 7.8 Full-Width Search Box
    let sx = dx + 18;
    let sy = dy + 16;
    let sw = dw - 36;
    let sh = 40;

    draw_rounded_rect(cr, sx as f64, sy as f64, sw as f64, sh as f64, 4.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.34);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.46);
    cr.set_line_width(1.0);
    cr.stroke()?;

    if let Some(ref mag) = assets.search_magnify {
        cr.set_source_surface(mag, (sx + 10) as f64, (sy + 10) as f64)?;
        cr.paint()?;
    }
    let lens_label = assets
        .lens_icons
        .iter()
        .find(|(id, _, _)| id == &ui.dash_lens)
        .map(|(_, lbl, _)| lbl.as_str())
        .unwrap_or("your computer");
    if ui.dash_query.is_empty() {
        let placeholder = if ui.dash_lens == "home" {
            "Search your computer".to_string()
        } else {
            format!("Search {lens_label}…")
        };
        draw_text(
            cr,
            &placeholder,
            "Ubuntu Light 14",
            (sx + 38) as f64,
            (sy + 8) as f64,
            Some(sw - 54),
            (1.0, 1.0, 1.0, 0.54),
            false,
        );
    } else {
        draw_text(
            cr,
            &format!("{}|", ui.dash_query),
            "Ubuntu Light 14",
            (sx + 38) as f64,
            (sy + 8) as f64,
            Some(sw - 54),
            (1.0, 1.0, 1.0, 0.98),
            false,
        );
    }

    let content_top = sy + sh + 12;
    let lens_bar_h = 44;
    let content_bottom = dy + dh - lens_bar_h - 6;

    if let Some((ref sc_id, ref item, ref desc)) = ui.dash_preview.clone() {
        // Classic Unity 7 Split Preview View
        draw_rounded_rect(cr, sx as f64, content_top as f64, 96.0, 30.0, 4.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
        cr.fill_preserve()?;
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.35);
        cr.stroke()?;
        draw_text(cr, "← Back", "Ubuntu 10", sx as f64, (content_top + 6) as f64, Some(96), (1.0, 1.0, 1.0, 1.0), true);
        ui.hit_rects.push(HitRect { x: sx, y: content_top, w: 96, h: 30, action: UiHitAction::DashPreviewBack });

        let py = content_top + 46;
        if let Some(ic) = assets.get_icon_or_file(&item.icon, 160) {
            cr.set_source_surface(ic, (sx + 10) as f64, py as f64)?;
            cr.paint()?;
        }
        let tx = sx + 200;
        let tw = sw - 220;
        draw_text(cr, &item.title, "Ubuntu Light 18", tx as f64, py as f64, Some(tw), (1.0, 1.0, 1.0, 1.0), false);
        draw_wrapped_text(cr, desc, "Ubuntu 10", tx as f64, (py + 38) as f64, tw, (0.93, 0.92, 0.92, 0.94));

        let by = content_bottom - 38;
        let mut abx = tx;
        if sc_id == "music" && !item.uri.is_empty() {
            draw_rounded_rect(cr, abx as f64, by as f64, 130.0, 32.0, 4.0);
            cr.set_source_rgba(ar, ag, ab, 0.88);
            cr.fill()?;
            draw_text(cr, "▶ Play Song", "Ubuntu Bold 10", abx as f64, (by + 7) as f64, Some(130), (1.0, 1.0, 1.0, 1.0), true);
            let play_uri = if !item.stream_uri.is_empty() { item.stream_uri.clone() } else { item.uri.clone() };
            ui.hit_rects.push(HitRect { x: abx, y: by, w: 130, h: 32, action: UiHitAction::DashPreviewPlay(play_uri) });
            abx += 144;
        }
        if !item.uri.is_empty() {
            let lbl = if sc_id == "video" { "Watch on YouTube" } else { "Open" };
            draw_rounded_rect(cr, abx as f64, by as f64, 150.0, 32.0, 4.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.16);
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.42);
            cr.stroke()?;
            draw_text(cr, lbl, "Ubuntu 10", abx as f64, (by + 7) as f64, Some(150), (1.0, 1.0, 1.0, 1.0), true);
            ui.hit_rects.push(HitRect { x: abx, y: by, w: 150, h: 32, action: UiHitAction::DashPreviewOpen(item.uri.clone()) });
        }
    } else if ui.dash_sections.is_empty() {
        let msg = if ui.dash_searching {
            format!("Searching {lens_label}…")
        } else if ui.dash_query.is_empty() {
            format!("Type to search {lens_label}")
        } else {
            format!("No results found in {lens_label} for \"{}\"", ui.dash_query)
        };
        draw_text(
            cr,
            &msg,
            "Ubuntu Light 14",
            sx as f64,
            (content_top + 120) as f64,
            Some(sw),
            (1.0, 1.0, 1.0, 0.62),
            true,
        );
    } else {
        // Classic Unity 7.8 Scrollable Borderless 6-Column Icon-Over-Label Grid (ALL Apps, Files & Scopes!)
        let vp_h = (content_bottom - content_top).max(160);
        let cols = if ui.dash_maximized { 8 } else { 6 };
        let cell_w = (sw - 12) / cols;
        let cell_h = 92;

        let mut total_h = 0;
        for sec in &ui.dash_sections {
            let rows_used = ((sec.items.len() as i32) + cols - 1) / cols;
            total_h += 28 + rows_used * cell_h + 12;
        }
        ui.dash_max_scroll_y = (total_h - vp_h).max(0);
        if ui.dash_scroll_y > ui.dash_max_scroll_y {
            ui.dash_scroll_y = ui.dash_max_scroll_y;
        }

        cr.save()?;
        cr.rectangle(sx as f64, content_top as f64, sw as f64, vp_h as f64);
        cr.clip();

        let mut cy = content_top - ui.dash_scroll_y;
        for sec in &ui.dash_sections {
            if cy + 28 >= content_top && cy <= content_bottom {
                draw_text(
                    cr,
                    &sec.title,
                    "Ubuntu 11",
                    sx as f64,
                    cy as f64,
                    Some(sw - 16),
                    (1.0, 1.0, 1.0, 0.95),
                    false,
                );
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.18);
                cr.rectangle(sx as f64, (cy + 22) as f64, (sw - 16) as f64, 1.0);
                cr.fill()?;
            }
            cy += 28;

            for (i, item) in sec.items.iter().enumerate() {
                let col = (i as i32) % cols;
                let row = (i as i32) / cols;
                let ix = sx + col * cell_w;
                let iy = cy + row * cell_h;
                if iy + cell_h < content_top || iy > content_bottom {
                    continue;
                }
                let vis_y = iy.max(content_top);
                let vis_h = (iy + cell_h).min(content_bottom) - vis_y;
                if vis_h > 8 && is_hov(ui, ix + 4, vis_y, cell_w - 8, vis_h) {
                    draw_rounded_rect(cr, (ix + 4) as f64, (iy + 1) as f64, (cell_w - 8) as f64, (cell_h - 4) as f64, 8.0);
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.15);
                    cr.fill_preserve()?;
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.34);
                    cr.set_line_width(1.0);
                    cr.stroke()?;
                }
                if let Some(ic) = assets.get_icon_or_file(&item.icon, 52) {
                    let iw = ic.width();
                    cr.set_source_surface(ic, (ix + (cell_w - iw) / 2) as f64, (iy + 4) as f64)?;
                    cr.paint()?;
                }
                draw_text(
                    cr,
                    &item.title,
                    "Ubuntu 9",
                    (ix + 4) as f64,
                    (iy + 62) as f64,
                    Some(cell_w - 8),
                    (1.0, 1.0, 1.0, 0.95),
                    true,
                );
                if vis_h > 8 {
                    ui.hit_rects.push(HitRect {
                        x: ix,
                        y: vis_y,
                        w: cell_w,
                        h: vis_h,
                        action: UiHitAction::DashResult(sec.kind.clone(), item.clone()),
                    });
                }
            }
            let rows_used = ((sec.items.len() as i32) + cols - 1) / cols;
            cy += rows_used * cell_h + 12;
        }
        cr.restore()?;

        if ui.dash_max_scroll_y > 0 {
            let sb_x = sx + sw - 6;
            draw_rounded_rect(cr, sb_x as f64, content_top as f64, 4.0, vp_h as f64, 2.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            cr.fill()?;
            let thumb_h = ((vp_h as f64 / total_h.max(1) as f64) * vp_h as f64).clamp(32.0, vp_h as f64);
            let frac = ui.dash_scroll_y as f64 / ui.dash_max_scroll_y.max(1) as f64;
            let thumb_y = content_top as f64 + frac * (vp_h as f64 - thumb_h);
            draw_rounded_rect(cr, sb_x as f64, thumb_y, 4.0, thumb_h, 2.0);
            cr.set_source_rgba(ar, ag, ab, 0.90);
            cr.fill()?;
        }
    }

    // Authentic Unity 7.5 / 7.8 Bottom Monochrome Lens Bar with white downward active triangle pip
    let ly = dy + dh - lens_bar_h;
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.32);
    cr.rectangle(dx as f64, ly as f64, dw as f64, lens_bar_h as f64);
    cr.fill()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
    cr.rectangle(dx as f64, ly as f64, dw as f64, 1.0);
    cr.fill()?;

    let n_lens = assets.lens_icons.len() as i32;
    let step = 44;
    let start_x = dx + (dw - n_lens * step) / 2;
    for (idx, (sid, _lbl, ic_opt)) in assets.lens_icons.iter().enumerate() {
        let lx = start_x + (idx as i32) * step;
        let is_act = ui.dash_lens == *sid;
        let is_l_hov = is_hov(ui, lx, ly, step, lens_bar_h);
        if is_l_hov && !is_act {
            draw_rounded_rect(cr, (lx + 6) as f64, (ly + 7) as f64, (step - 12) as f64, 30.0, 6.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            cr.fill()?;
        }
        if is_act {
            // Classic Unity 7 downward white triangle pip at top of active Lens
            let cx = (lx + step / 2) as f64;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
            cr.move_to(cx - 5.0, (ly + 1) as f64);
            cr.line_to(cx + 5.0, (ly + 1) as f64);
            cr.line_to(cx, (ly + 7) as f64);
            cr.close_path();
            cr.fill()?;
        }
        if let Some(ref ic) = ic_opt {
            cr.set_source_surface(ic, (lx + 12) as f64, (ly + 13) as f64)?;
            cr.paint_with_alpha(if is_act { 1.0 } else if is_l_hov { 0.88 } else { 0.50 })?;
        }
        ui.hit_rects.push(HitRect { x: lx, y: ly, w: step, h: lens_bar_h, action: UiHitAction::DashLens(sid.clone()) });
    }
    Ok(())
}

/// Draws a single Global Menu dropdown list (used for top-level dropdown & nested submenus).
fn render_menu_list_panel(
    cr: &Context,
    assets: &UnityAssets,
    items: &[AppMenuItem],
    mx: i32,
    my: i32,
    screen_w: i32,
    screen_h: i32,
    hovered_idx: Option<usize>,
    open_sub_idx: Option<usize>,
    is_submenu: bool,
    ui_hit_rects: &mut Vec<HitRect>,
    out_item_rects: &mut Vec<(i32, i32, i32, i32, usize, bool)>,
    out_sub_rects: &mut Vec<(i32, i32, i32, i32, usize)>,
) -> cairo::Result<Option<(i32, i32, usize)>> {
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    let mut max_lbl = 160i32;
    let mut max_acc = 0i32;
    for it in items {
        if it.is_separator {
            continue;
        }
        let lay = pangocairo::functions::create_layout(cr);
        lay.set_font_description(Some(&FontDescription::from_string("Ubuntu 9.5")));
        lay.set_text(&it.label);
        let (lw, _) = lay.pixel_size();
        if lw > max_lbl {
            max_lbl = lw;
        }
        if !it.accel.is_empty() {
            lay.set_font_description(Some(&FontDescription::from_string("Ubuntu 8.5")));
            lay.set_text(&it.accel);
            let (aw, _) = lay.pixel_size();
            if aw > max_acc {
                max_acc = aw;
            }
        }
    }
    let pw = (max_lbl + max_acc + 54).clamp(210, 360);
    let mut ph = 12i32;
    for it in items {
        ph += if it.is_separator { 9 } else { 28 };
    }
    let ph = ph.min(screen_h - PANEL_H - 24).max(40);
    let px = mx.clamp(4, (screen_w - pw - 4).max(4));
    let py = my.clamp(4, (screen_h - ph - 4).max(4));

    paint_chameleon_glass_panel(cr, assets, px as f64, py as f64, pw as f64, ph as f64, 7.0, 0.94)?;

    let mut cy = py + 6;
    let mut child_anchor: Option<(i32, i32, usize)> = None;
    for (idx, it) in items.iter().enumerate() {
        if it.is_separator {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            cr.rectangle((px + 10) as f64, (cy + 4) as f64, (pw - 20) as f64, 1.0);
            cr.fill()?;
            cy += 9;
            continue;
        }
        if cy + 28 > py + ph - 4 {
            break;
        }
        let has_sub = !it.children.is_empty();
        let is_hov = hovered_idx == Some(idx) || open_sub_idx == Some(idx);
        if is_hov && it.enabled {
            draw_rounded_rect(cr, (px + 5) as f64, cy as f64, (pw - 10) as f64, 26.0, 4.0);
            cr.set_source_rgba(ar, ag, ab, 0.84);
            cr.fill()?;
        }
        let alpha = if !it.enabled { 0.38 } else if is_hov { 1.0 } else { 0.92 };
        draw_text(
            cr,
            &it.label,
            "Ubuntu 9.5",
            (px + 14) as f64,
            (cy + 4) as f64,
            Some(pw - max_acc - 38),
            (1.0, 1.0, 1.0, alpha),
            false,
        );
        if has_sub {
            draw_text(
                cr,
                "›",
                "Ubuntu Bold 10",
                (px + pw - 22) as f64,
                (cy + 3) as f64,
                Some(16),
                (1.0, 1.0, 1.0, alpha),
                true,
            );
            if open_sub_idx == Some(idx) {
                let sub_x = if px + pw + 220 < screen_w { px + pw - 4 } else { (px - 220).max(4) };
                child_anchor = Some((sub_x, cy - 6, idx));
            }
        } else if !it.accel.is_empty() {
            draw_text(
                cr,
                &it.accel,
                "Ubuntu 8.5",
                (px + pw - max_acc - 16) as f64,
                (cy + 6) as f64,
                Some(max_acc + 6),
                (1.0, 1.0, 1.0, if is_hov { 0.92 } else { 0.56 }),
                false,
            );
        }

        if is_submenu {
            out_sub_rects.push((px + 5, cy, pw - 10, 26, idx));
        } else {
            out_item_rects.push((px + 5, cy, pw - 10, 26, idx, has_sub));
        }

        if it.enabled {
            let act = if has_sub && !is_submenu {
                UiHitAction::GlobalMenuSub(idx)
            } else {
                UiHitAction::GlobalMenuItem(it.invoke.clone())
            };
            ui_hit_rects.push(HitRect {
                x: px + 5,
                y: cy,
                w: pw - 10,
                h: 26,
                action: act,
            });
        }
        cy += 28;
    }

    Ok(child_anchor)
}

fn render_global_menu_dropdown(
    cr: &Context,
    assets: &UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    let Some(top_idx) = ui.open_appmenu_idx else { return Ok(()) };
    let Some(top_menu) = ui.app_menu.top_menus.get(top_idx).cloned() else { return Ok(()) };
    if top_menu.children.is_empty() {
        return Ok(());
    }
    let anchor_x = ui
        .global_menu_rects
        .iter()
        .find(|(_, _, _, _, i)| *i == top_idx)
        .map(|(x, _, _, _, _)| *x)
        .unwrap_or(100);
    let anchor_y = match assets.prefs.panel_pos {
        PanelPos::Top => PANEL_H + 2,
        PanelPos::Bottom => (screen_h - PANEL_H - (top_menu.children.len() as i32) * 28 - 20).max(8),
    };

    let mut hit_rects_tmp = Vec::new();
    let mut item_rects_tmp = Vec::new();
    let mut sub_rects_tmp = Vec::new();
    let child_anchor = render_menu_list_panel(
        cr,
        assets,
        &top_menu.children,
        anchor_x,
        anchor_y,
        screen_w,
        screen_h,
        ui.hovered_appmenu_item,
        ui.open_appmenu_sub_idx,
        false,
        &mut hit_rects_tmp,
        &mut item_rects_tmp,
        &mut sub_rects_tmp,
    )?;

    if let Some((sx, sy, sidx)) = child_anchor {
        if let Some(sub_item) = top_menu.children.get(sidx) {
            if !sub_item.children.is_empty() {
                let _ = render_menu_list_panel(
                    cr,
                    assets,
                    &sub_item.children,
                    sx,
                    sy,
                    screen_w,
                    screen_h,
                    ui.hovered_appmenu_sub_item,
                    None,
                    true,
                    &mut hit_rects_tmp,
                    &mut item_rects_tmp,
                    &mut sub_rects_tmp,
                )?;
            }
        }
    }

    ui.hit_rects.extend(hit_rects_tmp);
    ui.appmenu_item_rects = item_rects_tmp;
    ui.appmenu_sub_rects = sub_rects_tmp;
    Ok(())
}

/// Authentic Canonical Unity 7 HUD — 100% part of the Launcher & Top Panel (ZERO separate window!).
/// Morphs the Launcher's top BFB tile into the active app's icon with a luminous bridge right into
/// the docked Chameleon Glass HUD search bar, live-searching the focused app's real Global Menu!
fn render_hud(
    cr: &Context,
    assets: &mut UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    let (wx, wy, ww, wh) = work_area(&assets.prefs, screen_w, screen_h);
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    let (cr_r, cr_g, cr_b) = assets.chameleon;

    let n_rows = ui.hud_matches.len().min(7) as i32;
    let row_h = 34;
    let hw = ((ww as f64) * 0.62).round().clamp(540.0, 820.0) as i32;
    let hh = 68 + n_rows * row_h + if n_rows == 0 { 36 } else { 10 };

    let hx = match assets.prefs.launcher_pos {
        LauncherPos::Right => wx + ww - hw,
        _ => wx,
    };
    let hy = match assets.prefs.panel_pos {
        PanelPos::Top => wy,
        PanelPos::Bottom => wy + wh - hh,
    };

    // 1. Canonical Unity 7 Launcher BFB Integration:
    //    Morph the top BFB slot on the Launcher into the focused application's icon
    //    with a seamless Chameleon Glass bridge connecting straight into the HUD!
    if assets.prefs.launcher_pos == LauncherPos::Left && !assets.prefs.launcher_dock_mode {
        let bx = 6.0;
        let by = (wy + 6) as f64;
        // Seamless Chameleon bridge from Launcher right edge into HUD
        cr.set_source_rgba(cr_r * 0.90, cr_g * 0.90, cr_b * 0.90, 0.94);
        cr.rectangle(0.0, wy as f64, LAUNCHER_W as f64 + 4.0, 66.0);
        cr.fill()?;
        // Glowing Canonical HUD app-icon tile on Launcher's BFB slot
        draw_rounded_rect(cr, bx, by, 54.0, 54.0, 8.0);
        cr.set_source_rgba(ar, ag, ab, 0.42);
        cr.fill_preserve()?;
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.65);
        cr.set_line_width(1.4);
        cr.stroke()?;
        // Draw focused app's real icon (fallback to OS BFB icon)
        let icon_name = ui.active_app_icon.clone();
        if !icon_name.is_empty() {
            if let Some(ic) = assets.get_icon_or_file(&icon_name, 38) {
                let iw = ic.width() as f64;
                let ih = ic.height() as f64;
                cr.set_source_surface(ic, bx + (54.0 - iw) / 2.0, by + (54.0 - ih) / 2.0)?;
                cr.paint()?;
            }
        } else if let Some(tile) = assets.launcher_tiles.first() {
            if let Some(ref ic) = tile.icon {
                let iw = ic.width() as f64;
                let ih = ic.height() as f64;
                cr.set_source_surface(ic, bx + (54.0 - iw) / 2.0, by + (54.0 - ih) / 2.0)?;
                cr.paint()?;
            }
        }
        // Subtle Canonical pointer notch bridging tile into HUD bar
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.85);
        cr.move_to(LAUNCHER_W as f64 - 6.0, by + 27.0);
        cr.line_to(LAUNCHER_W as f64 + 1.0, by + 21.0);
        cr.line_to(LAUNCHER_W as f64 + 1.0, by + 33.0);
        cr.close_path();
        cr.fill()?;
    }

    // 2. Docked Frosted Chameleon Glass HUD Body (flush against Panel & Launcher!)
    cr.save()?;
    // Drop shadow
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.44);
    draw_rounded_rect(cr, (hx + 2) as f64, (hy + 4) as f64, hw as f64, hh as f64, 8.0);
    cr.fill()?;

    // Clipped Chameleon Frosted Glass body (flush top-left, rounded outer bottom corner)
    let r = 8.0;
    cr.new_sub_path();
    cr.move_to(hx as f64, hy as f64);
    cr.line_to((hx + hw) as f64, hy as f64);
    cr.line_to((hx + hw) as f64, (hy + hh) as f64 - r);
    cr.arc((hx + hw) as f64 - r, (hy + hh) as f64 - r, r, 0.0, PI / 2.0);
    cr.line_to(hx as f64, (hy + hh) as f64);
    cr.close_path();
    cr.clip_preserve();
    if let Some(ref bwp) = assets.blurred_wallpaper {
        cr.set_source_surface(bwp, 0.0, 0.0)?;
        cr.paint()?;
        cr.set_source_rgba(cr_r * 0.90, cr_g * 0.90, cr_b * 0.90, 0.68);
    } else {
        cr.set_source_rgba(cr_r * 0.90, cr_g * 0.90, cr_b * 0.90, 0.94);
    }
    cr.fill()?;
    if let Some(ref sheen) = assets.dash_sheen {
        cr.set_source_surface(sheen, hx as f64, hy as f64)?;
        cr.paint_with_alpha(0.34)?;
    }
    cr.restore()?;

    // Crisp outer rim
    cr.new_sub_path();
    cr.move_to(hx as f64, hy as f64);
    cr.line_to((hx + hw) as f64, hy as f64);
    cr.line_to((hx + hw) as f64, (hy + hh) as f64 - r);
    cr.arc((hx + hw) as f64 - r, (hy + hh) as f64 - r, r, 0.0, PI / 2.0);
    cr.line_to(hx as f64, (hy + hh) as f64);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
    cr.set_line_width(1.0);
    cr.stroke()?;

    // 3. Classic Unity HUD Search Box
    let sbx = hx + 14;
    let sby = hy + 12;
    let sbw = hw - 28;
    let sbh = 40;
    draw_rounded_rect(cr, sbx as f64, sby as f64, sbw as f64, sbh as f64, 5.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.34);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.42);
    cr.set_line_width(1.0);
    cr.stroke()?;

    if let Some(ref mag) = assets.search_magnify {
        cr.set_source_surface(mag, (sbx + 10) as f64, (sby + 10) as f64)?;
        cr.paint()?;
    }

    // Active app badge inside search bar right side
    let app_menu_count: usize = ui
        .app_menu
        .top_menus
        .iter()
        .map(|m| m.children.iter().filter(|c| !c.is_separator).count())
        .sum();
    let badge_txt = if app_menu_count > 0 {
        format!("{} • {} menus", ui.active_title, app_menu_count)
    } else {
        ui.active_title.clone()
    };
    let badge_w = 170;
    draw_rounded_rect(cr, (sbx + sbw - badge_w - 8) as f64, (sby + 8) as f64, badge_w as f64, 24.0, 12.0);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.10);
    cr.fill()?;
    draw_text(
        cr,
        &badge_txt,
        "Ubuntu 8.5",
        (sbx + sbw - badge_w - 4) as f64,
        (sby + 13) as f64,
        Some(badge_w - 8),
        (1.0, 1.0, 1.0, 0.78),
        true,
    );

    let prompt = if ui.hud_query.is_empty() {
        "Type your command".to_string()
    } else {
        format!("{}|", ui.hud_query)
    };
    draw_text(
        cr,
        &prompt,
        "Ubuntu Light 13.5",
        (sbx + 38) as f64,
        (sby + 9) as f64,
        Some(sbw - badge_w - 58),
        (1.0, 1.0, 1.0, if ui.hud_query.is_empty() { 0.52 } else { 1.0 }),
        false,
    );

    // 4. Fuzzy-Matched App Menu Results (Canonical Unity 7 Breadcrumb Style!)
    let mut cy = hy + 62;
    if ui.hud_matches.is_empty() {
        draw_text(
            cr,
            "No matching menu commands",
            "Ubuntu 10",
            (hx + 20) as f64,
            (cy + 6) as f64,
            Some(hw - 40),
            (1.0, 1.0, 1.0, 0.55),
            false,
        );
    } else {
        let sel = ui.hud_selected_idx.min(ui.hud_matches.len().saturating_sub(1));
        for (idx, item) in ui.hud_matches.iter().take(7).enumerate() {
            let is_sel = idx == sel;
            if is_sel {
                draw_rounded_rect(cr, (hx + 12) as f64, cy as f64, (hw - 24) as f64, (row_h - 2) as f64, 5.0);
                cr.set_source_rgba(ar, ag, ab, 0.80);
                cr.fill_preserve()?;
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.25);
                cr.set_line_width(1.0);
                cr.stroke()?;
            }

            // Two-tone Canonical Unity breadcrumb: dimmed "File › " + crisp bright "New Window"
            let mut tx = hx + 22;
            let right_reserve = if item.accel.is_empty() { 96 } else { 150 };
            if !item.parent_path.is_empty() {
                let ptxt = format!("{} › ", item.parent_path);
                let (pw_px, _) = draw_text(
                    cr,
                    &ptxt,
                    "Ubuntu 10",
                    tx as f64,
                    (cy + 7) as f64,
                    Some((hw - right_reserve) / 2),
                    (1.0, 1.0, 1.0, if is_sel { 0.86 } else { 0.58 }),
                    false,
                );
                tx += pw_px;
            }
            draw_text(
                cr,
                &item.leaf_label,
                if is_sel { "Ubuntu Bold 10.5" } else { "Ubuntu 10.5" },
                tx as f64,
                (cy + 6) as f64,
                Some((hx + hw - right_reserve - tx).max(80)),
                (1.0, 1.0, 1.0, if is_sel { 1.0 } else { 0.94 }),
                false,
            );

            // Right-aligned keyboard shortcut pill (if present) or subtle source badge
            if !item.accel.is_empty() {
                draw_rounded_rect(cr, (hx + hw - 96) as f64, (cy + 6) as f64, 76.0, 20.0, 4.0);
                cr.set_source_rgba(0.0, 0.0, 0.0, if is_sel { 0.28 } else { 0.20 });
                cr.fill()?;
                draw_text(
                    cr,
                    &item.accel,
                    "Ubuntu 8.5",
                    (hx + hw - 96) as f64,
                    (cy + 9) as f64,
                    Some(76),
                    (1.0, 1.0, 1.0, 0.86),
                    true,
                );
            } else {
                draw_text(
                    cr,
                    &item.app_badge,
                    "Ubuntu 8.5",
                    (hx + hw - 104) as f64,
                    (cy + 9) as f64,
                    Some(84),
                    (1.0, 1.0, 1.0, if is_sel { 0.78 } else { 0.44 }),
                    true,
                );
            }

            ui.hud_row_rects.push((hx + 12, cy, hw - 24, row_h - 2, idx));
            ui.hit_rects.push(HitRect {
                x: hx + 12,
                y: cy,
                w: hw - 24,
                h: row_h - 2,
                action: UiHitAction::HudItem(idx),
            });
            cy += row_h;
        }
    }
    Ok(())
}

fn render_expo(
    cr: &Context,
    assets: &UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    let (ox, oy, ow, oh) = work_area(&assets.prefs, screen_w, screen_h);
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    cr.set_source_rgba(0.08, 0.05, 0.08, 0.88);
    cr.rectangle(ox as f64, oy as f64, ow as f64, oh as f64);
    cr.fill()?;

    let cols = if ui.desktops_count <= 4 { 2 } else { 3 };
    let rows = (ui.desktops_count + cols - 1) / cols;
    let pad = 42;
    let gap = 24;
    let tw = (ow - pad * 2 - gap * (cols as i32 - 1)) / (cols as i32);
    let th = (oh - pad * 2 - gap * (rows as i32 - 1)) / (rows as i32);

    for i in 0..ui.desktops_count {
        let c = (i % cols) as i32;
        let r = (i / cols) as i32;
        let tx = ox + pad + c * (tw + gap);
        let ty = oy + pad + r * (th + gap);

        cr.save()?;
        draw_rounded_rect(cr, tx as f64, ty as f64, tw as f64, th as f64, 6.0);
        cr.clip_preserve();
        if let Some(ref wp) = assets.wallpaper {
            let sx = tw as f64 / wp.width().max(1) as f64;
            let sy = th as f64 / wp.height().max(1) as f64;
            let sc = sx.max(sy);
            cr.translate(tx as f64, ty as f64);
            cr.scale(sc, sc);
            cr.set_source_surface(wp, 0.0, 0.0)?;
            cr.paint()?;
        } else {
            cr.set_source_rgb(0.28, 0.08, 0.24);
            cr.fill()?;
        }
        cr.restore()?;

        draw_rounded_rect(cr, tx as f64, ty as f64, tw as f64, th as f64, 6.0);
        if i == ui.current_desktop {
            cr.set_source_rgb(ar, ag, ab);
            cr.set_line_width(3.0);
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.30);
            cr.set_line_width(1.5);
        }
        cr.stroke()?;

        draw_text(
            cr,
            &format!("Workspace {}", i + 1),
            "Ubuntu Bold 12",
            (tx + 12) as f64,
            (ty + th - 28) as f64,
            None,
            (1.0, 1.0, 1.0, 0.96),
            false,
        );
        ui.hit_rects.push(HitRect { x: tx, y: ty, w: tw, h: th, action: UiHitAction::ExpoDesktop(i) });
    }
    Ok(())
}

/// Renders a Gaussian-blurred Frosted Chameleon Glass Right-Click Context Menu
/// (Desktop, Launcher Quicklists, or Top Panel) directly inside Unite's overlay.
fn render_context_menu(
    cr: &Context,
    assets: &UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    let Some(menu) = ui.context_menu.clone() else { return Ok(()) };
    if menu.items.is_empty() {
        return Ok(());
    }
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    let pw = 248;
    let mut ph = 12;
    for it in &menu.items {
        ph += if it.is_separator { 9 } else { 30 };
    }
    let px = menu.x.clamp(6, (screen_w - pw - 6).max(6));
    let py = menu.y.clamp(PANEL_H + 4, (screen_h - ph - 6).max(6));

    paint_chameleon_glass_panel(cr, assets, px as f64, py as f64, pw as f64, ph as f64, 8.0, 0.92)?;

    let mut cy = py + 6;
    for (idx, it) in menu.items.iter().enumerate() {
        if it.is_separator {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            cr.rectangle((px + 10) as f64, (cy + 4) as f64, (pw - 20) as f64, 1.0);
            cr.fill()?;
            cy += 9;
            continue;
        }
        let hov = is_hov(ui, px + 5, cy, pw - 10, 28);
        if hov {
            draw_rounded_rect(cr, (px + 5) as f64, cy as f64, (pw - 10) as f64, 28.0, 5.0);
            cr.set_source_rgba(ar, ag, ab, 0.86);
            cr.fill()?;
        }
        draw_text(
            cr,
            &it.label,
            "Ubuntu 9.5",
            (px + 14) as f64,
            (cy + 5) as f64,
            Some(pw - 76),
            (1.0, 1.0, 1.0, if hov { 1.0 } else { 0.92 }),
            false,
        );
        if !it.shortcut.is_empty() {
            draw_text(
                cr,
                &it.shortcut,
                "Ubuntu 8",
                (px + pw - 68) as f64,
                (cy + 7) as f64,
                Some(56),
                (1.0, 1.0, 1.0, if hov { 0.92 } else { 0.56 }),
                true,
            );
        }
        ui.hit_rects.push(HitRect {
            x: px + 5,
            y: cy,
            w: pw - 10,
            h: 28,
            action: UiHitAction::ContextMenuItem(idx),
        });
        cy += 30;
    }
    Ok(())
}
