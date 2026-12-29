//! Pixel-exact Unity 7.5 / 7.8 UI renderer in pure Rust (Cairo + Pango).
//! Measured directly against the live Unity 7.8 (X11) desktop:
//!   - Top Panel:  24px tall (#625F56 top edge, #5C5950 -> #403F3A gradient)
//!   - Launcher:   65px wide (x=0..64, chameleon translucent tint + right bevel + shadow, 54x54 real squircles)
//!   - Titlebar:   28px tall (#5B5851 -> #3B3A36 gradient, real Ambiance PNG buttons on left)
//!   - Dash/HUD:   chameleon frosted glass + dash_sheen.png + borderless 6-col grid + monochrome SVG lens bar

use crate::assets::{
    read_backlight, read_battery, read_volume_pct, DashLayoutMode, DashSection, LauncherPos,
    LauncherTile, PanelPos, ScopeItem, ShellPrefs, TileKind, UnityAssets,
};
use cairo::{Context, Format, ImageSurface, LinearGradient, Operator};
use chrono::Local;
use pango::FontDescription;
use std::collections::HashSet;
use std::f64::consts::PI;

pub const PANEL_H: i32 = 24;
pub const LAUNCHER_W: i32 = 65;
pub const TITLEBAR_H: i32 = 28;
pub const BORDER_W: i32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndicatorMenu {
    None,
    Network,
    Power,
    Sound,
    Clock,
    Session,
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

#[derive(Clone, Debug)]
pub enum UiHitAction {
    LauncherTile(usize),
    LauncherTrash,
    Indicator(IndicatorMenu),
    DropdownItem(String),
    BrightnessSlider(i32),
    VolumeSlider(i32),
    DashLens(String),
    DashResult(String, ScopeItem),
    DashPreviewBack,
    DashPreviewOpen(String),
    DashPreviewPlay(String),
    DashScrollBy(i32),
    ToggleDashLayout,
    OpenCommand(String),
    PeekDesktop,
    HudItem(usize),
    ExpoDesktop(usize),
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
    pub hovered_launcher_idx: Option<i32>, // -2 = trash, >= 0 = tile index
    pub open_menu: IndicatorMenu,
    pub dash_open: bool,
    pub dash_query: String,
    pub dash_lens: String,
    pub dash_sections: Vec<DashSection>,
    pub dash_preview: Option<(String, ScopeItem, String)>, // (scope_id, item, hydrated_desc)
    pub dash_scroll_x: i32,
    pub dash_max_scroll_x: i32,
    pub hud_open: bool,
    pub hud_query: String,
    pub hud_items: Vec<(String, String)>, // (label, cmd)
    pub expo_open: bool,
    pub current_desktop: usize,
    pub desktops_count: usize,
    pub running_bins: HashSet<String>,
    pub hit_rects: Vec<HitRect>,
}

impl Default for UiShellState {
    fn default() -> Self {
        Self {
            active_title: "Ubuntu Desktop".to_string(),
            hovered_launcher_idx: None,
            open_menu: IndicatorMenu::None,
            dash_open: false,
            dash_query: String::new(),
            dash_lens: "home".to_string(),
            dash_sections: Vec::new(),
            dash_preview: None,
            dash_scroll_x: 0,
            dash_max_scroll_x: 0,
            hud_open: false,
            hud_query: String::new(),
            hud_items: Vec::new(),
            expo_open: false,
            current_desktop: 0,
            desktops_count: 4,
            running_bins: HashSet::new(),
            hit_rects: Vec::new(),
        }
    }
}

fn draw_rounded_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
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
        layout.set_width(mw * pango::SCALE);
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
    layout.set_width(width_px * pango::SCALE);
    layout.set_wrap(pango::WrapMode::WordChar);
    layout.set_text(text);
    cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
    cr.move_to(x, y);
    pangocairo::functions::show_layout(cr, &layout);
}

/// Renders the desktop wallpaper layer (below all windows).
pub fn render_wallpaper_buffer(assets: &UnityAssets, w: i32, h: i32) -> anyhow::Result<Vec<u8>> {
    let mut surf = ImageSurface::create(Format::ARgb32, w, h)?;
    {
        let cr = Context::new(&surf)?;
        // Fallback Ubuntu aubergine gradient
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

/// Renders a single pixel-exact Ambiance Server-Side Window Frame (28px titlebar + 1px border + drop shadow).
/// Client window content is composited by Smithay at `(BORDER_W, TITLEBAR_H)`.
pub fn render_window_frame(
    assets: &UnityAssets,
    client_w: i32,
    client_h: i32,
    title: &str,
    focused: bool,
    hovered_btn: Option<u8>, // 0=close, 1=min, 2=max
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

        // Rounded top corners (6px) + flat bottom corners
        let r = 6.0;
        let w = fw as f64;
        let h = fh as f64;
        cr.new_sub_path();
        cr.arc(w - r, r, r, -PI / 2.0, 0.0);
        cr.line_to(w, h);
        cr.line_to(0.0, h);
        cr.line_to(0.0, r);
        cr.arc(r, r, r, PI, 1.5 * PI);
        cr.close_path();

        // Titlebar background matching exact measured X11 Ambiance pixels (#5B5851 -> #3B3A36)
        // Clear path after clipping so ONLY y=0..TITLEBAR_H is filled (client interior stays 100% transparent!)
        cr.save()?;
        cr.clip();
        cr.new_path();
        if focused {
            let grad = LinearGradient::new(0.0, 0.0, 0.0, TITLEBAR_H as f64);
            grad.add_color_stop_rgb(0.0, 0.380, 0.376, 0.357); // #61605B top edge
            grad.add_color_stop_rgb(0.08, 0.357, 0.345, 0.318); // #5B5851
            grad.add_color_stop_rgb(1.0, 0.231, 0.227, 0.212); // #3B3A36
            cr.set_source(&grad)?;
        } else {
            cr.set_source_rgb(0.243, 0.239, 0.224); // #3E3D39
        }
        cr.rectangle(0.0, 0.0, w, TITLEBAR_H as f64);
        cr.fill()?;

        // Subtle 1px top inner sheen
        cr.set_source_rgba(1.0, 1.0, 1.0, if focused { 0.14 } else { 0.05 });
        cr.rectangle(1.0, 1.0, w - 2.0, 1.0);
        cr.fill()?;

        // 1px dark outer window frame border (left, right, bottom — interior transparent!)
        cr.set_source_rgb(0.169, 0.165, 0.157); // #2B2A28
        cr.rectangle(0.0, TITLEBAR_H as f64, BORDER_W as f64, (fh - TITLEBAR_H) as f64);
        cr.rectangle(w - BORDER_W as f64, TITLEBAR_H as f64, BORDER_W as f64, (fh - TITLEBAR_H) as f64);
        cr.rectangle(0.0, h - BORDER_W as f64, w, BORDER_W as f64);
        cr.fill()?;
        cr.restore()?;

        // Crisp border stroke around top rounded corners
        cr.new_sub_path();
        cr.arc(w - r, r, r, -PI / 2.0, 0.0);
        cr.line_to(w, TITLEBAR_H as f64);
        cr.move_to(0.0, TITLEBAR_H as f64);
        cr.line_to(0.0, r);
        cr.arc(r, r, r, PI, 1.5 * PI);
        cr.line_to(w - r, 0.0);
        cr.set_source_rgb(0.169, 0.165, 0.157);
        cr.set_line_width(1.0);
        cr.stroke()?;

        // REAL Ambiance Metacity PNG buttons on the left (Close, Minimize, Maximize)
        let by = ((TITLEBAR_H - 19) / 2) as f64;
        let close_img = if !focused {
            assets.btn_close_inactive.as_ref()
        } else if hovered_btn == Some(0) {
            assets.btn_close_hover.as_ref()
        } else {
            assets.btn_close_active.as_ref()
        };
        let min_img = if !focused {
            assets.btn_min_inactive.as_ref()
        } else if hovered_btn == Some(1) {
            assets.btn_min_hover.as_ref()
        } else {
            assets.btn_min_active.as_ref()
        };
        let max_img = if !focused {
            assets.btn_max_inactive.as_ref()
        } else if hovered_btn == Some(2) {
            assets.btn_max_hover.as_ref()
        } else {
            assets.btn_max_active.as_ref()
        };

        if let Some(s) = close_img {
            cr.set_source_surface(s, 8.0, by)?;
            cr.paint()?;
        }
        if let Some(s) = min_img {
            cr.set_source_surface(s, 30.0, by)?;
            cr.paint()?;
        }
        if let Some(s) = max_img {
            cr.set_source_surface(s, 52.0, by)?;
            cr.paint()?;
        }

        // Exact Ambiance Ubuntu Bold 10pt title text (#D7D6D1 active / #88857F inactive)
        let tc = if focused {
            (0.843, 0.839, 0.820, 1.0)
        } else {
            (0.533, 0.522, 0.498, 1.0)
        };
        draw_text(
            &cr,
            title,
            "Ubuntu Bold 10",
            82.0,
            5.0,
            Some((fw - 96).max(40)),
            tc,
            false,
        );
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
    let (r, g, b) = tile.color;
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    let glass = assets.prefs.launcher_glass_tiles;

    if glass || tile.kind == TileKind::Bfb {
        // Glass squircle tile mode (or Host OS BFB badge)
        if let Some(ref sh) = assets.sq_shadow {
            cr.set_source_surface(sh, x - 4.0, y - 4.0)?;
            cr.paint_with_alpha(if glass { 0.78 } else { 0.45 })?;
        }
        if hovered || active {
            if let Some(ref gl) = assets.sq_glow {
                cr.set_source_surface(gl, x - 4.0, y - 4.0)?;
                cr.paint_with_alpha(0.95)?;
            }
        }
        let (tr, tg, tb) = if tile.kind == TileKind::Bfb {
            (ar, ag, ab)
        } else {
            (r, g, b)
        };
        if let Some(ref base) = assets.sq_base {
            cr.save()?;
            cr.set_source_rgba(tr, tg, tb, if hovered || active { 0.92 } else { 0.78 });
            cr.mask_surface(base, x, y)?;
            cr.restore()?;
        }
    } else {
        // Clean Unity 7.8 icon-only launcher tile with subtle Chameleon hover plate
        if hovered || active {
            draw_rounded_rect(cr, x + 2.0, y + 2.0, 50.0, 50.0, 10.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, if active { 0.24 } else { 0.14 });
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.26);
            cr.set_line_width(1.0);
            cr.stroke()?;
        } else if running {
            draw_rounded_rect(cr, x + 2.0, y + 2.0, 50.0, 50.0, 10.0);
            cr.set_source_rgba(ar, ag, ab, 0.16);
            cr.fill()?;
        }
    }

    // Crisp centered 40x40 app icon or Host OS Logo
    if let Some(ref ic) = tile.icon {
        let iw = ic.width() as f64;
        let ih = ic.height() as f64;
        cr.set_source_surface(ic, x + (54.0 - iw) / 2.0, y + (54.0 - ih) / 2.0)?;
        cr.paint()?;
    }

    if glass || tile.kind == TileKind::Bfb {
        if let Some(ref shine) = assets.sq_shine {
            cr.set_source_surface(shine, x, y)?;
            cr.paint_with_alpha(0.65)?;
        }
        if let Some(ref edge) = assets.sq_edge {
            cr.set_source_surface(edge, x, y)?;
            cr.paint_with_alpha(if hovered { 0.96 } else { 0.78 })?;
        }
    }

    // Running / active indicator pip positioned cleanly per Launcher edge
    if active || running {
        let pip_rgba = if active { (1.0, 1.0, 1.0, 0.98) } else { (ar, ag, ab, 0.95) };
        cr.set_source_rgba(pip_rgba.0, pip_rgba.1, pip_rgba.2, pip_rgba.3);
        match assets.prefs.launcher_pos {
            LauncherPos::Left => {
                draw_rounded_rect(cr, x - 5.0, y + 17.0, 3.5, if active { 20.0 } else { 12.0 }, 1.8);
                cr.fill()?;
            }
            LauncherPos::Right => {
                draw_rounded_rect(cr, x + 55.5, y + 17.0, 3.5, if active { 20.0 } else { 12.0 }, 1.8);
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

/// Renders the entire Unite / Unity 7.8 overlay chrome (Top/Bottom Panel + Weather + Peek,
/// Left/Bottom/Right Launcher or Compact Floating Dock, Dash Classic & Metro, HUD, Expo, Dropdowns)
/// into a single ARGB8888 buffer (transparent everywhere windows should show through!).
pub fn render_shell_overlay(
    assets: &mut UnityAssets,
    ui: &mut UiShellState,
    w: i32,
    h: i32,
) -> anyhow::Result<Vec<u8>> {
    ui.hit_rects.clear();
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
        // 1. EXACT 24PX UNITY 7.8 PANEL (Top OR Bottom, Chameleon-tinted)
        // ============================================================
        let pgrad = LinearGradient::new(0.0, panel_y as f64, 0.0, (panel_y + PANEL_H) as f64);
        pgrad.add_color_stop_rgba(0.0, 0.36 * 0.72 + cr_r * 0.28, 0.35 * 0.72 + cr_g * 0.28, 0.32 * 0.72 + cr_b * 0.28, 0.94);
        pgrad.add_color_stop_rgba(1.0, 0.22 * 0.72 + cr_r * 0.28, 0.21 * 0.72 + cr_g * 0.28, 0.20 * 0.72 + cr_b * 0.28, 0.95);
        cr.set_source(&pgrad)?;
        cr.rectangle(0.0, panel_y as f64, w as f64, PANEL_H as f64);
        cr.fill()?;

        // Subtle 1px divider/drop shadow on inner panel edge
        let edge_y = match assets.prefs.panel_pos {
            PanelPos::Top => (panel_y + PANEL_H) as f64,
            PanelPos::Bottom => (panel_y - 1) as f64,
        };
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.38);
        cr.rectangle(0.0, edge_y, w as f64, 1.0);
        cr.fill()?;

        // Left: Active application title in crisp Ubuntu Bold 10pt (#DFDBD2)
        draw_text(
            &cr,
            &ui.active_title,
            "Ubuntu Bold 10",
            10.0,
            (panel_y + 4) as f64,
            Some(320),
            (0.875, 0.859, 0.824, 1.0),
            false,
        );

        // Right-to-left Unity 7.8 indicator strip
        let mut rx = w;

        // Top-Right / Bottom-Right Peek-to-Desktop corner strip (10px)
        rx -= 10;
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.24);
        cr.rectangle(rx as f64, (panel_y + 4) as f64, 1.0, (PANEL_H - 8) as f64);
        cr.fill()?;
        ui.hit_rects.push(HitRect {
            x: rx,
            y: panel_y,
            w: 10,
            h: PANEL_H,
            action: UiHitAction::PeekDesktop,
        });
        rx -= 6;

        // Session / Control Center gear
        rx -= 22;
        if ui.open_menu == IndicatorMenu::Session {
            cr.set_source_rgba(ar, ag, ab, 0.85);
            cr.rectangle((rx - 3) as f64, panel_y as f64, 24.0, PANEL_H as f64);
            cr.fill()?;
        }
        if let Some(ref ic) = assets.ind_session {
            cr.set_source_surface(ic, rx as f64, (panel_y + 4) as f64)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 3,
            y: panel_y,
            w: 24,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Session),
        });

        // Clock ("%l:%M %p")
        let time_str = Local::now().format("%l:%M %p").to_string().trim().to_string();
        let clk_w = 64;
        rx -= clk_w + 6;
        if ui.open_menu == IndicatorMenu::Clock {
            cr.set_source_rgba(ar, ag, ab, 0.85);
            cr.rectangle((rx - 4) as f64, panel_y as f64, (clk_w + 8) as f64, PANEL_H as f64);
            cr.fill()?;
        }
        draw_text(
            &cr,
            &time_str,
            "Ubuntu 10",
            rx as f64,
            (panel_y + 4) as f64,
            Some(clk_w + 4),
            (0.90, 0.89, 0.86, 1.0),
            true,
        );
        ui.hit_rects.push(HitRect {
            x: rx - 4,
            y: panel_y,
            w: clk_w + 8,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Clock),
        });

        // Live Weather Pill (when enabled and cached weather exists)
        if assets.prefs.show_panel_weather {
            if let Some(ref wx) = assets.weather {
                let wx_lbl = format!("{} {}", wx.glyph, wx.temp_text);
                let wx_w = 64;
                rx -= wx_w + 6;
                draw_rounded_rect(&cr, (rx - 2) as f64, (panel_y + 3) as f64, (wx_w + 4) as f64, (PANEL_H - 6) as f64, 4.0);
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
                cr.fill()?;
                draw_text(
                    &cr,
                    &wx_lbl,
                    "Ubuntu 9",
                    rx as f64,
                    (panel_y + 4) as f64,
                    Some(wx_w),
                    (0.92, 0.92, 0.92, 0.96),
                    true,
                );
                ui.hit_rects.push(HitRect {
                    x: rx - 2,
                    y: panel_y,
                    w: wx_w + 4,
                    h: PANEL_H,
                    action: UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-weather".to_string()),
                });
            }
        }

        // Sound
        rx -= 24;
        if ui.open_menu == IndicatorMenu::Sound {
            cr.set_source_rgba(ar, ag, ab, 0.85);
            cr.rectangle((rx - 3) as f64, panel_y as f64, 22.0, PANEL_H as f64);
            cr.fill()?;
        }
        if let Some(ref ic) = assets.ind_vol {
            cr.set_source_surface(ic, rx as f64, (panel_y + 4) as f64)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 3,
            y: panel_y,
            w: 22,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Sound),
        });

        // Battery / Power + Brightness
        rx -= 24;
        if ui.open_menu == IndicatorMenu::Power {
            cr.set_source_rgba(ar, ag, ab, 0.85);
            cr.rectangle((rx - 3) as f64, panel_y as f64, 22.0, PANEL_H as f64);
            cr.fill()?;
        }
        if let Some(ref ic) = assets.ind_bat {
            cr.set_source_surface(ic, rx as f64, (panel_y + 4) as f64)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 3,
            y: panel_y,
            w: 22,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Power),
        });

        // Bluetooth
        rx -= 22;
        if let Some(ref ic) = assets.ind_bt {
            cr.set_source_surface(ic, rx as f64, (panel_y + 4) as f64)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 2,
            y: panel_y,
            w: 20,
            h: PANEL_H,
            action: UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-connectivity".to_string()),
        });

        // Classic Unity "En" Keyboard Layout Pill
        rx -= 26;
        draw_rounded_rect(&cr, rx as f64, (panel_y as f64) + 4.5, 20.0, 15.0, 2.0);
        cr.set_source_rgba(0.875, 0.859, 0.824, 0.82);
        cr.set_line_width(1.0);
        cr.stroke()?;
        draw_text(
            &cr,
            "En",
            "Ubuntu Bold 8",
            rx as f64,
            (panel_y + 5) as f64,
            Some(20),
            (0.875, 0.859, 0.824, 1.0),
            true,
        );

        // Network / Wi-Fi
        rx -= 24;
        if ui.open_menu == IndicatorMenu::Network {
            cr.set_source_rgba(ar, ag, ab, 0.85);
            cr.rectangle((rx - 3) as f64, panel_y as f64, 22.0, PANEL_H as f64);
            cr.fill()?;
        }
        if let Some(ref ic) = assets.ind_wifi {
            cr.set_source_surface(ic, rx as f64, (panel_y + 4) as f64)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 3,
            y: panel_y,
            w: 22,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Network),
        });

        // Accessibility / On-Screen Keyboard
        rx -= 24;
        if let Some(ref ic) = assets.ind_a11y {
            cr.set_source_surface(ic, rx as f64, (panel_y + 4) as f64)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 2,
            y: panel_y,
            w: 20,
            h: PANEL_H,
            action: UiHitAction::OpenCommand("/opt/unity-7.8/libexec/unity-78-osk".to_string()),
        });

        // ============================================================
        // 2. UNITY 7.8 CHAMELEON LAUNCHER (Left / Right / Bottom + Compact Dock)
        // ============================================================
        let dock_mode = assets.prefs.launcher_dock_mode;
        let lpos = assets.prefs.launcher_pos;
        let top_bound = if assets.prefs.panel_pos == PanelPos::Top { PANEL_H } else { 0 };
        let bot_bound = if assets.prefs.panel_pos == PanelPos::Bottom { h - PANEL_H } else { h };
        let avail_h = (bot_bound - top_bound).max(120);
        let tile_step = 58;
        let total_tiles = assets.launcher_tiles.len() + 1; // +1 for Trash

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

                // Launcher background (Chameleon frosted glass)
                if dock_mode {
                    draw_rounded_rect(&cr, (lx + 2) as f64, (ly + 3) as f64, lw as f64, lh as f64, 12.0);
                    cr.set_source_rgba(0.0, 0.0, 0.0, 0.36);
                    cr.fill()?;
                    draw_rounded_rect(&cr, lx as f64, ly as f64, lw as f64, lh as f64, 12.0);
                    cr.set_source_rgba(cr_r, cr_g, cr_b, 0.80);
                    cr.fill_preserve()?;
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.24);
                    cr.set_line_width(1.0);
                    cr.stroke()?;
                } else {
                    cr.set_source_rgba(cr_r, cr_g, cr_b, 0.78);
                    cr.rectangle(lx as f64, ly as f64, lw as f64, lh as f64);
                    cr.fill()?;
                    // Inner bevel + shadow
                    let bevel_x = if lpos == LauncherPos::Left { (lx + lw - 1) as f64 } else { lx as f64 };
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
                    cr.rectangle(bevel_x, ly as f64, 1.0, lh as f64);
                    cr.fill()?;
                    let (sh_x0, sh_x1, rect_x) = if lpos == LauncherPos::Left {
                        ((lx + lw) as f64, (lx + lw + 4) as f64, (lx + lw) as f64)
                    } else {
                        (lx as f64, (lx - 4) as f64, (lx - 4) as f64)
                    };
                    let shgrad = LinearGradient::new(sh_x0, 0.0, sh_x1, 0.0);
                    shgrad.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 0.45);
                    shgrad.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
                    cr.set_source(&shgrad)?;
                    cr.rectangle(rect_x, ly as f64, 4.0, lh as f64);
                    cr.fill()?;
                }

                // Subtle divider under BFB tile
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

                // Trash at bottom of launcher (or end of compact dock)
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
                    draw_rounded_rect(&cr, (lx + 2) as f64, (ly + 3) as f64, lw as f64, lh as f64, 12.0);
                    cr.set_source_rgba(0.0, 0.0, 0.0, 0.36);
                    cr.fill()?;
                    draw_rounded_rect(&cr, lx as f64, ly as f64, lw as f64, lh as f64, 12.0);
                    cr.set_source_rgba(cr_r, cr_g, cr_b, 0.80);
                    cr.fill_preserve()?;
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.24);
                    cr.set_line_width(1.0);
                    cr.stroke()?;
                } else {
                    cr.set_source_rgba(cr_r, cr_g, cr_b, 0.78);
                    cr.rectangle(lx as f64, ly as f64, lw as f64, lh as f64);
                    cr.fill()?;
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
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
        // 3. COMPOSITOR-NATIVE PANEL DROPDOWNS
        // ============================================================
        if ui.open_menu != IndicatorMenu::None {
            render_indicator_dropdown(&cr, assets, ui, w, h)?;
        }

        // ============================================================
        // 4. FROSTED UNITY 7.8 DASH (Classic AND Horizontal Metro Tiles!)
        // ============================================================
        if ui.dash_open {
            render_dash(&cr, assets, ui, w, h)?;
        }

        // ============================================================
        // 5. CLASSIC UNITY 7 HUD (Alt / Alt+Space)
        // ============================================================
        if ui.hud_open {
            render_hud(&cr, assets, ui, w, h)?;
        }

        // ============================================================
        // 6. EXPO 4-DESKTOPS OVERVIEW (Super+S / 4-Finger Swipe Up)
        // ============================================================
        if ui.expo_open {
            render_expo(&cr, assets, ui, w, h)?;
        }
    }
    surf.flush();
    let data = surf.data()?.to_vec();
    Ok(data)
}

fn render_indicator_dropdown(
    cr: &Context,
    assets: &UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    let mw = 240;
    let mh = match ui.open_menu {
        IndicatorMenu::Session => 210,
        IndicatorMenu::Power => 138,
        IndicatorMenu::Sound => 168,
        IndicatorMenu::Clock => 150,
        IndicatorMenu::Network => 92,
        IndicatorMenu::None => return Ok(()),
    };
    let mx = match ui.open_menu {
        IndicatorMenu::Session => screen_w - mw - 12,
        IndicatorMenu::Clock => screen_w - mw - 36,
        IndicatorMenu::Sound => screen_w - mw - 92,
        IndicatorMenu::Power => screen_w - mw - 116,
        IndicatorMenu::Network => screen_w - mw - 174,
        IndicatorMenu::None => 0,
    }
    .clamp(12, screen_w - mw - 12);
    let my = match assets.prefs.panel_pos {
        PanelPos::Top => PANEL_H,
        PanelPos::Bottom => screen_h - PANEL_H - mh,
    };

    // Chameleon dark frosted menu panel with subtle drop shadow
    let (cr_r, cr_g, cr_b) = assets.chameleon;
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.38);
    draw_rounded_rect(cr, (mx + 2) as f64, (my + 2) as f64, mw as f64, mh as f64, 6.0);
    cr.fill()?;

    draw_rounded_rect(cr, mx as f64, my as f64, mw as f64, mh as f64, 6.0);
    cr.set_source_rgba(cr_r * 0.72 + 0.05, cr_g * 0.72 + 0.05, cr_b * 0.72 + 0.05, 0.94);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
    cr.set_line_width(1.0);
    cr.stroke()?;

    let mut cy = my + 10;
    match ui.open_menu {
        IndicatorMenu::Session => {
            let entries = [
                ("About This Computer", "/opt/unity-7.8/bin/unity-control-center info"),
                ("System Settings…", "/opt/unity-7.8/bin/unity-control-center"),
                ("Unity Tweak Tool…", "/opt/unity-7.8/bin/unity-tweak-tool"),
                ("---", ""),
                ("Log Out…", "__LOGOUT__"),
                ("Restart…", "systemctl reboot"),
                ("Shut Down…", "systemctl poweroff"),
            ];
            for (lbl, cmd) in entries {
                if lbl == "---" {
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.12);
                    cr.rectangle((mx + 8) as f64, (cy + 4) as f64, (mw - 16) as f64, 1.0);
                    cr.fill()?;
                    cy += 10;
                    continue;
                }
                draw_text(cr, lbl, "Ubuntu 10", (mx + 14) as f64, (cy + 3) as f64, Some(mw - 24), (0.94, 0.94, 0.92, 1.0), false);
                ui.hit_rects.push(HitRect {
                    x: mx,
                    y: cy,
                    w: mw,
                    h: 26,
                    action: UiHitAction::DropdownItem(cmd.to_string()),
                });
                cy += 27;
            }
        }
        IndicatorMenu::Power => {
            let bat_txt = match read_battery() {
                Some((cap, st)) => format!("Battery: {cap}% ({st})"),
                None => "AC Power".to_string(),
            };
            draw_text(cr, &bat_txt, "Ubuntu Bold 10", (mx + 14) as f64, cy as f64, Some(mw - 24), (0.94, 0.94, 0.92, 1.0), false);
            cy += 26;
            let bpct = read_backlight().map(|(_, p, _)| p).unwrap_or(80);
            draw_text(cr, &format!("Screen Brightness ({bpct}%)"), "Ubuntu 9", (mx + 14) as f64, cy as f64, None, (0.85, 0.85, 0.84, 1.0), false);
            cy += 22;
            let sx = mx + 14;
            let sw = mw - 28;
            draw_rounded_rect(cr, sx as f64, (cy + 4) as f64, sw as f64, 6.0, 3.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.20);
            cr.fill()?;
            let fill_w = ((sw as f64) * (bpct as f64 / 100.0)).clamp(6.0, sw as f64);
            draw_rounded_rect(cr, sx as f64, (cy + 4) as f64, fill_w, 6.0, 3.0);
            cr.set_source_rgb(ar, ag, ab);
            cr.fill()?;
            for step in (10..=100).step_by(10) {
                let bx = sx + ((sw * (step - 10)) / 100);
                ui.hit_rects.push(HitRect {
                    x: bx,
                    y: cy - 4,
                    w: sw / 10 + 4,
                    h: 22,
                    action: UiHitAction::BrightnessSlider(step),
                });
            }
            cy += 34;
            draw_text(cr, "Power Settings…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.94, 0.94, 0.92, 1.0), false);
            ui.hit_rects.push(HitRect {
                x: mx,
                y: cy - 4,
                w: mw,
                h: 26,
                action: UiHitAction::DropdownItem("/opt/unity-7.8/bin/unity-control-center power".to_string()),
            });
        }
        IndicatorMenu::Sound => {
            let vpct = read_volume_pct();
            draw_text(cr, &format!("Volume ({vpct}%)"), "Ubuntu Bold 10", (mx + 14) as f64, cy as f64, None, (0.94, 0.94, 0.92, 1.0), false);
            cy += 24;
            let sx = mx + 14;
            let sw = mw - 28;
            draw_rounded_rect(cr, sx as f64, (cy + 4) as f64, sw as f64, 6.0, 3.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.20);
            cr.fill()?;
            let fill_w = ((sw as f64) * ((vpct.min(100)) as f64 / 100.0)).clamp(4.0, sw as f64);
            draw_rounded_rect(cr, sx as f64, (cy + 4) as f64, fill_w, 6.0, 3.0);
            cr.set_source_rgb(ar, ag, ab);
            cr.fill()?;
            for step in (0..=100).step_by(10) {
                let bx = sx + ((sw * step) / 110);
                ui.hit_rects.push(HitRect {
                    x: bx,
                    y: cy - 4,
                    w: sw / 10 + 4,
                    h: 22,
                    action: UiHitAction::VolumeSlider(step),
                });
            }
            cy += 32;
            draw_text(cr, "Dash Music: Play / Pause", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.94, 0.94, 0.92, 1.0), false);
            ui.hit_rects.push(HitRect {
                x: mx,
                y: cy - 3,
                w: mw,
                h: 26,
                action: UiHitAction::DropdownItem(
                    "gdbus call --session --dest org.mpris.MediaPlayer2.UnityDashMusic --object-path /org/mpris/MediaPlayer2 --method org.mpris.MediaPlayer2.Player.PlayPause".to_string(),
                ),
            });
            cy += 28;
            draw_text(cr, "Dash Music: Stop", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.94, 0.94, 0.92, 1.0), false);
            ui.hit_rects.push(HitRect {
                x: mx,
                y: cy - 3,
                w: mw,
                h: 26,
                action: UiHitAction::DropdownItem(
                    "gdbus call --session --dest org.mpris.MediaPlayer2.UnityDashMusic --object-path /org/mpris/MediaPlayer2 --method org.mpris.MediaPlayer2.Player.Stop".to_string(),
                ),
            });
            cy += 30;
            draw_text(cr, "Sound Settings…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.94, 0.94, 0.92, 1.0), false);
            ui.hit_rects.push(HitRect {
                x: mx,
                y: cy - 3,
                w: mw,
                h: 26,
                action: UiHitAction::DropdownItem("/opt/unity-7.8/bin/unity-control-center sound".to_string()),
            });
        }
        IndicatorMenu::Clock => {
            let now = Local::now();
            draw_text(cr, &now.format("%A, %B %e, %Y").to_string(), "Ubuntu Bold 10", (mx + 14) as f64, cy as f64, Some(mw - 24), (0.94, 0.93, 0.91, 1.0), false);
            cy += 28;
            draw_text(cr, &now.format("%I:%M:%S %p").to_string(), "Ubuntu 16", (mx + 14) as f64, cy as f64, None, (1.0, 1.0, 1.0, 1.0), false);
            cy += 40;
            draw_text(cr, "Open Unity Clock…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.94, 0.94, 0.92, 1.0), false);
            ui.hit_rects.push(HitRect {
                x: mx,
                y: cy - 3,
                w: mw,
                h: 26,
                action: UiHitAction::DropdownItem("/opt/unity-7.8/bin/unity-clock".to_string()),
            });
            cy += 28;
            draw_text(cr, "Time & Date Settings…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.94, 0.94, 0.92, 1.0), false);
            ui.hit_rects.push(HitRect {
                x: mx,
                y: cy - 3,
                w: mw,
                h: 26,
                action: UiHitAction::DropdownItem("/opt/unity-7.8/bin/unity-control-center datetime".to_string()),
            });
        }
        IndicatorMenu::Network => {
            draw_text(cr, "NetworkManager Active", "Ubuntu Bold 10", (mx + 14) as f64, cy as f64, None, (0.94, 0.94, 0.92, 1.0), false);
            cy += 34;
            draw_text(cr, "Network Settings…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.94, 0.94, 0.92, 1.0), false);
            ui.hit_rects.push(HitRect {
                x: mx,
                y: cy - 3,
                w: mw,
                h: 26,
                action: UiHitAction::DropdownItem("/opt/unity-7.8/bin/unity-control-center network".to_string()),
            });
        }
        IndicatorMenu::None => {}
    }
    Ok(())
}

fn render_dash(
    cr: &Context,
    assets: &mut UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    let (wx, wy, ww, wh) = work_area(&assets.prefs, screen_w, screen_h);
    let is_metro = assets.prefs.dash_layout_mode == DashLayoutMode::Metro;
    let dw = (ww - 80).clamp(720, if is_metro { 1120 } else { 1020 }).min(ww);
    let dh = (wh - 40).clamp(480, 660).min(wh);
    let dx = match assets.prefs.launcher_pos {
        LauncherPos::Left => wx,
        LauncherPos::Right => wx + ww - dw,
        LauncherPos::Bottom => wx + (ww - dw) / 2,
    };
    let dy = match assets.prefs.panel_pos {
        PanelPos::Top => wy,
        PanelPos::Bottom => wy + wh - dh,
    };

    // Chameleon frosted Dash glass + real dash_sheen.png
    let (r, g, b) = assets.chameleon;
    let (ar, ag, ab) = assets.prefs.accent_rgb;
    cr.save()?;
    cr.rectangle(dx as f64, dy as f64, dw as f64, dh as f64);
    cr.clip_preserve();
    cr.set_source_rgba(r * 0.82, g * 0.82, b * 0.82, 0.90);
    cr.fill()?;
    if let Some(ref sheen) = assets.dash_sheen {
        cr.set_source_surface(sheen, dx as f64, dy as f64)?;
        cr.paint_with_alpha(0.42)?;
    }
    cr.restore()?;

    // Crisp Unity 7.8 outer glass bevel
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
    cr.rectangle((dx + dw - 2) as f64, dy as f64, 1.0, (dh - 1) as f64);
    cr.rectangle(dx as f64, (dy + dh - 2) as f64, (dw - 1) as f64, 1.0);
    cr.fill()?;
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.55);
    cr.rectangle((dx + dw - 1) as f64, dy as f64, 1.0, dh as f64);
    cr.rectangle(dx as f64, (dy + dh - 1) as f64, dw as f64, 1.0);
    cr.fill()?;

    // Refined Unity 7.8 Search Box + subtle Classic/Metro toggle badge
    let sx = dx + 18;
    let sy = dy + 16;
    let sw = dw - 36;
    let sh = 40;
    let badge_w = 104;
    let search_w = sw - badge_w - 10;
    draw_rounded_rect(cr, sx as f64, sy as f64, search_w as f64, sh as f64, 6.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.32);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.42);
    cr.set_line_width(1.0);
    cr.stroke()?;

    if let Some(ref mag) = assets.search_magnify {
        cr.set_source_surface(mag, (sx + 10) as f64, (sy + 9) as f64)?;
        cr.paint()?;
    }
    if ui.dash_query.is_empty() {
        draw_text(
            cr,
            "Search your computer",
            "Ubuntu Light 14",
            (sx + 40) as f64,
            (sy + 8) as f64,
            Some(search_w - 60),
            (1.0, 1.0, 1.0, 0.55),
            false,
        );
    } else {
        draw_text(
            cr,
            &format!("{}|", ui.dash_query),
            "Ubuntu Light 14",
            (sx + 40) as f64,
            (sy + 8) as f64,
            Some(search_w - 60),
            (1.0, 1.0, 1.0, 0.98),
            false,
        );
    }

    // Mode pill (Classic / Metro) on the right of search bar
    let bx = sx + search_w + 10;
    draw_rounded_rect(cr, bx as f64, (sy + 3) as f64, badge_w as f64, (sh - 6) as f64, 6.0);
    if is_metro {
        cr.set_source_rgba(ar, ag, ab, 0.82);
    } else {
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
    }
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.30);
    cr.set_line_width(1.0);
    cr.stroke()?;
    draw_text(
        cr,
        if is_metro { "Metro Tiles" } else { "Classic" },
        "Ubuntu Bold 9",
        bx as f64,
        (sy + 11) as f64,
        Some(badge_w),
        (1.0, 1.0, 1.0, 0.96),
        true,
    );
    ui.hit_rects.push(HitRect {
        x: bx,
        y: sy + 3,
        w: badge_w,
        h: sh - 6,
        action: UiHitAction::ToggleDashLayout,
    });

    let content_top = sy + sh + 12;
    let lens_bar_h = 40;
    let content_bottom = dy + dh - lens_bar_h - 6;

    if let Some((ref sc_id, ref item, ref desc)) = ui.dash_preview.clone() {
        // Classic Unity 7 Split Preview View
        draw_rounded_rect(cr, sx as f64, content_top as f64, 96.0, 30.0, 4.0);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
        cr.fill_preserve()?;
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.35);
        cr.stroke()?;
        draw_text(cr, "← Back", "Ubuntu 10", sx as f64, (content_top + 6) as f64, Some(96), (1.0, 1.0, 1.0, 1.0), true);
        ui.hit_rects.push(HitRect {
            x: sx,
            y: content_top,
            w: 96,
            h: 30,
            action: UiHitAction::DashPreviewBack,
        });

        let py = content_top + 46;
        if let Some(ic) = assets.get_icon(&item.icon, 160) {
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
            ui.hit_rects.push(HitRect {
                x: abx,
                y: by,
                w: 130,
                h: 32,
                action: UiHitAction::DashPreviewPlay(item.uri.clone()),
            });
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
            ui.hit_rects.push(HitRect {
                x: abx,
                y: by,
                w: 150,
                h: 32,
                action: UiHitAction::DashPreviewOpen(item.uri.clone()),
            });
        }
    } else if is_metro {
        // ============================================================
        // UNITY 7.8 HORIZONTAL-SCROLLING METRO APP & INFO TILES
        // ============================================================
        let vp_x = sx;
        let vp_y = content_top;
        let vp_w = sw;
        let vp_h = (content_bottom - content_top - 16).max(200);

        cr.save()?;
        cr.rectangle(vp_x as f64, vp_y as f64, vp_w as f64, vp_h as f64);
        cr.clip();

        let mut cursor_x = vp_x - ui.dash_scroll_x;
        let mut total_content_w = 0;

        // 1. Live Metro Info Hub column (Clock/Date, Weather, CPU/RAM/Battery)
        if assets.prefs.dash_metro_info_tiles && ui.dash_query.is_empty() {
            let hub_w = 264;
            let gx = cursor_x;
            draw_text(cr, "Live Info Hub", "Ubuntu Bold 11", gx as f64, vp_y as f64, Some(hub_w), (1.0, 1.0, 1.0, 0.94), false);

            let mut iy = vp_y + 26;
            let now = Local::now();

            // Tile 1: Date & Clock Live Tile
            let th1 = 104;
            draw_rounded_rect(cr, gx as f64, iy as f64, hub_w as f64, th1 as f64, 8.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.11);
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.24);
            cr.set_line_width(1.0);
            cr.stroke()?;
            draw_rounded_rect(cr, gx as f64, iy as f64, 4.0, th1 as f64, 2.0);
            cr.set_source_rgba(ar, ag, ab, 0.95);
            cr.fill()?;
            draw_text(cr, &now.format("%l:%M %p").to_string().trim().to_string(), "Ubuntu Light 26", (gx + 16) as f64, (iy + 12) as f64, Some(hub_w - 28), (1.0, 1.0, 1.0, 1.0), false);
            draw_text(cr, &now.format("%A, %B %e").to_string(), "Ubuntu 10", (gx + 16) as f64, (iy + 58) as f64, Some(hub_w - 28), (0.90, 0.90, 0.92, 0.88), false);
            draw_text(cr, &now.format("%Y • Unity 7.8 Unite").to_string(), "Ubuntu 8", (gx + 16) as f64, (iy + 78) as f64, Some(hub_w - 28), (0.85, 0.85, 0.88, 0.65), false);
            if gx + hub_w > vp_x && gx < vp_x + vp_w {
                ui.hit_rects.push(HitRect {
                    x: gx.max(vp_x),
                    y: iy,
                    w: (gx + hub_w).min(vp_x + vp_w) - gx.max(vp_x),
                    h: th1,
                    action: UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-clock".to_string()),
                });
            }
            iy += th1 + 10;

            // Tile 2: Live Weather Tile
            let th2 = 90;
            draw_rounded_rect(cr, gx as f64, iy as f64, hub_w as f64, th2 as f64, 8.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.11);
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.24);
            cr.set_line_width(1.0);
            cr.stroke()?;
            if let Some(ref wx) = assets.weather {
                draw_text(cr, &format!("{} {}", wx.glyph, wx.temp_text), "Ubuntu Light 20", (gx + 14) as f64, (iy + 10) as f64, Some(hub_w - 24), (1.0, 1.0, 1.0, 1.0), false);
                draw_text(cr, &wx.condition, "Ubuntu Bold 10", (gx + 16) as f64, (iy + 46) as f64, Some(hub_w - 24), (0.95, 0.95, 0.96, 0.92), false);
                draw_text(cr, &wx.location, "Ubuntu 9", (gx + 16) as f64, (iy + 64) as f64, Some(hub_w - 24), (0.86, 0.86, 0.90, 0.72), false);
            } else {
                draw_text(cr, "☀ Weather", "Ubuntu Bold 12", (gx + 16) as f64, (iy + 18) as f64, Some(hub_w - 24), (1.0, 1.0, 1.0, 0.96), false);
                draw_text(cr, "Open Unity Weather to sync live conditions", "Ubuntu 9", (gx + 16) as f64, (iy + 44) as f64, Some(hub_w - 24), (0.88, 0.88, 0.90, 0.75), false);
            }
            if gx + hub_w > vp_x && gx < vp_x + vp_w {
                ui.hit_rects.push(HitRect {
                    x: gx.max(vp_x),
                    y: iy,
                    w: (gx + hub_w).min(vp_x + vp_w) - gx.max(vp_x),
                    h: th2,
                    action: UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-weather".to_string()),
                });
            }
            iy += th2 + 10;

            // Tile 3: System Telemetry Tile (CPU / RAM / Battery bars)
            let th3 = 114;
            if iy + th3 <= vp_y + vp_h + 12 {
                draw_rounded_rect(cr, gx as f64, iy as f64, hub_w as f64, th3 as f64, 8.0);
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.11);
                cr.fill_preserve()?;
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.24);
                cr.set_line_width(1.0);
                cr.stroke()?;
                draw_text(cr, "System Monitor", "Ubuntu Bold 10", (gx + 14) as f64, (iy + 10) as f64, Some(hub_w - 24), (1.0, 1.0, 1.0, 0.95), false);

                let tel = &assets.telemetry;
                let bars = [
                    (format!("CPU  {:.0}%", tel.cpu_pct), tel.cpu_pct / 100.0),
                    (format!("RAM  {:.1}/{:.1} GB", tel.ram_used_gb, tel.ram_total_gb), tel.ram_pct / 100.0),
                    (
                        match tel.bat_pct {
                            Some(b) => format!("BAT  {b}% ({})", tel.bat_status),
                            None => "PWR  AC Power".to_string(),
                        },
                        tel.bat_pct.unwrap_or(100) as f64 / 100.0,
                    ),
                ];
                let mut by_bar = iy + 34;
                for (lbl, frac) in bars {
                    draw_text(cr, &lbl, "Ubuntu 8", (gx + 14) as f64, by_bar as f64, Some(hub_w - 28), (0.92, 0.92, 0.94, 0.88), false);
                    let bar_w = (hub_w - 28) as f64;
                    draw_rounded_rect(cr, (gx + 14) as f64, (by_bar + 15) as f64, bar_w, 5.0, 2.5);
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.16);
                    cr.fill()?;
                    draw_rounded_rect(cr, (gx + 14) as f64, (by_bar + 15) as f64, bar_w * frac.clamp(0.04, 1.0), 5.0, 2.5);
                    cr.set_source_rgba(ar, ag, ab, 0.92);
                    cr.fill()?;
                    by_bar += 25;
                }
                if gx + hub_w > vp_x && gx < vp_x + vp_w {
                    ui.hit_rects.push(HitRect {
                        x: gx.max(vp_x),
                        y: iy,
                        w: (gx + hub_w).min(vp_x + vp_w) - gx.max(vp_x),
                        h: th3,
                        action: UiHitAction::OpenCommand("/opt/unity-7.8/bin/unity-task-manager".to_string()),
                    });
                }
            }

            cursor_x += hub_w + 22;
            total_content_w += hub_w + 22;
        }

        // 2. Horizontal-scrolling Metro App & Scope Tile Columns (3 rows per column)
        let tile_w = 172;
        let tile_h = 100;
        let gap_x = 12;
        let gap_y = 12;
        let rows_per_col = ((vp_h - 28) / (tile_h + gap_y)).clamp(2, 4);

        for sec in &ui.dash_sections {
            if sec.items.is_empty() {
                continue;
            }
            let sec_start_x = cursor_x;
            let n_items = sec.items.len().min(24) as i32;
            let cols = (n_items + rows_per_col - 1) / rows_per_col;
            let sec_w = cols * (tile_w + gap_x);

            draw_text(cr, &sec.title, "Ubuntu Bold 11", sec_start_x as f64, vp_y as f64, Some(sec_w.max(180)), (1.0, 1.0, 1.0, 0.94), false);

            for (idx, item) in sec.items.iter().take(24).enumerate() {
                let col = (idx as i32) / rows_per_col;
                let row = (idx as i32) % rows_per_col;
                let tx = sec_start_x + col * (tile_w + gap_x);
                let ty = vp_y + 26 + row * (tile_h + gap_y);

                // Skip drawing tiles completely outside the viewport clip
                if tx + tile_w >= vp_x && tx <= vp_x + vp_w {
                    draw_rounded_rect(cr, tx as f64, ty as f64, tile_w as f64, tile_h as f64, 8.0);
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.11);
                    cr.fill_preserve()?;
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
                    cr.set_line_width(1.0);
                    cr.stroke()?;

                    // Subtle top accent sheen
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.08);
                    cr.rectangle((tx + 6) as f64, (ty + 1) as f64, (tile_w - 12) as f64, 1.0);
                    cr.fill()?;

                    if let Some(ic) = assets.get_icon(&item.icon, 44) {
                        let iw = ic.width();
                        cr.set_source_surface(ic, (tx + (tile_w - iw) / 2) as f64, (ty + 12) as f64)?;
                        cr.paint()?;
                    }
                    draw_text(
                        cr,
                        &item.title,
                        "Ubuntu Bold 9",
                        (tx + 8) as f64,
                        (ty + 62) as f64,
                        Some(tile_w - 16),
                        (1.0, 1.0, 1.0, 0.96),
                        true,
                    );
                    if !item.subtitle.is_empty() {
                        draw_text(
                            cr,
                            &item.subtitle,
                            "Ubuntu 8",
                            (tx + 8) as f64,
                            (ty + 79) as f64,
                            Some(tile_w - 16),
                            (0.88, 0.88, 0.90, 0.72),
                            true,
                        );
                    }

                    let vis_x = tx.max(vp_x);
                    let vis_w = (tx + tile_w).min(vp_x + vp_w) - vis_x;
                    if vis_w > 6 {
                        ui.hit_rects.push(HitRect {
                            x: vis_x,
                            y: ty,
                            w: vis_w,
                            h: tile_h,
                            action: UiHitAction::DashResult(sec.kind.clone(), item.clone()),
                        });
                    }
                }
            }

            cursor_x += sec_w + 18;
            total_content_w += sec_w + 18;
        }
        cr.restore()?;

        // Horizontal scroll track + arrow buttons when content overflows horizontally
        ui.dash_max_scroll_x = (total_content_w - vp_w).max(0);
        if ui.dash_scroll_x > ui.dash_max_scroll_x {
            ui.dash_scroll_x = ui.dash_max_scroll_x;
        }
        if ui.dash_max_scroll_x > 0 {
            let track_y = content_bottom - 12;
            let track_x = vp_x + 30;
            let track_w = (vp_w - 60).max(80);
            draw_rounded_rect(cr, track_x as f64, track_y as f64, track_w as f64, 5.0, 2.5);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.16);
            cr.fill()?;
            let thumb_w = ((vp_w as f64 / total_content_w.max(1) as f64) * track_w as f64).clamp(36.0, track_w as f64);
            let frac = ui.dash_scroll_x as f64 / ui.dash_max_scroll_x.max(1) as f64;
            let thumb_x = track_x as f64 + frac * (track_w as f64 - thumb_w);
            draw_rounded_rect(cr, thumb_x, track_y as f64, thumb_w, 5.0, 2.5);
            cr.set_source_rgba(ar, ag, ab, 0.90);
            cr.fill()?;

            // Left / Right scroll buttons
            draw_text(cr, "◀", "Ubuntu Bold 9", (vp_x + 4) as f64, (track_y - 5) as f64, Some(22), (1.0, 1.0, 1.0, 0.85), true);
            ui.hit_rects.push(HitRect { x: vp_x, y: track_y - 6, w: 26, h: 18, action: UiHitAction::DashScrollBy(-220) });
            draw_text(cr, "▶", "Ubuntu Bold 9", (vp_x + vp_w - 26) as f64, (track_y - 5) as f64, Some(22), (1.0, 1.0, 1.0, 0.85), true);
            ui.hit_rects.push(HitRect { x: vp_x + vp_w - 26, y: track_y - 6, w: 26, h: 18, action: UiHitAction::DashScrollBy(220) });
        }
    } else {
        // Classic Unity 7 Borderless Vertical 6-Column Icon-Over-Label Grid
        let mut cy = content_top;
        let cols = 6;
        let cell_w = sw / cols;
        let cell_h = 92;

        for sec in &ui.dash_sections {
            if cy + 32 > content_bottom {
                break;
            }
            draw_text(cr, &sec.title, "Ubuntu 11", sx as f64, cy as f64, Some(sw), (1.0, 1.0, 1.0, 0.95), false);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.18);
            cr.rectangle(sx as f64, (cy + 22) as f64, sw as f64, 1.0);
            cr.fill()?;
            cy += 28;

            for (i, item) in sec.items.iter().take(12).enumerate() {
                let col = (i as i32) % cols;
                let row = (i as i32) / cols;
                let ix = sx + col * cell_w;
                let iy = cy + row * cell_h;
                if iy + cell_h > content_bottom {
                    break;
                }
                if let Some(ic) = assets.get_icon(&item.icon, 52) {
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
                ui.hit_rects.push(HitRect {
                    x: ix,
                    y: iy,
                    w: cell_w,
                    h: cell_h,
                    action: UiHitAction::DashResult(sec.kind.clone(), item.clone()),
                });
            }
            let rows_used = ((sec.items.len().min(12) as i32) + cols - 1) / cols;
            cy += rows_used * cell_h + 10;
        }
    }

    // Classic Unity 7 Bottom Monochrome Icon-Only Lens Bar
    let ly = dy + dh - lens_bar_h;
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.28);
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
        if let Some(ref ic) = ic_opt {
            cr.set_source_surface(ic, (lx + 11) as f64, (ly + 9) as f64)?;
            cr.paint_with_alpha(if is_act { 1.0 } else { 0.55 })?;
        }
        if is_act {
            cr.set_source_rgba(ar, ag, ab, 0.98);
            cr.rectangle((lx + 8) as f64, (ly + lens_bar_h - 3) as f64, 28.0, 2.5);
            cr.fill()?;
        }
        ui.hit_rects.push(HitRect {
            x: lx,
            y: ly,
            w: step,
            h: lens_bar_h,
            action: UiHitAction::DashLens(sid.clone()),
        });
    }
    Ok(())
}

fn render_hud(
    cr: &Context,
    assets: &UnityAssets,
    ui: &mut UiShellState,
    screen_w: i32,
    screen_h: i32,
) -> cairo::Result<()> {
    let (wx, wy, ww, wh) = work_area(&assets.prefs, screen_w, screen_h);
    let hw = 540;
    let hh = 64 + (ui.hud_items.len().min(6) as i32) * 32;
    let hx = match assets.prefs.launcher_pos {
        LauncherPos::Right => wx + ww - hw,
        _ => wx,
    };
    let hy = match assets.prefs.panel_pos {
        PanelPos::Top => wy,
        PanelPos::Bottom => wy + wh - hh,
    };
    let (r, g, b) = assets.chameleon;
    let (ar, ag, ab) = assets.prefs.accent_rgb;

    cr.set_source_rgba(r * 0.82, g * 0.82, b * 0.82, 0.93);
    cr.rectangle(hx as f64, hy as f64, hw as f64, hh as f64);
    cr.fill()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
    cr.rectangle(hx as f64, hy as f64, hw as f64, hh as f64);
    cr.set_line_width(1.0);
    cr.stroke()?;

    draw_rounded_rect(cr, (hx + 12) as f64, (hy + 12) as f64, (hw - 24) as f64, 36.0, 4.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.35);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.45);
    cr.stroke()?;
    if let Some(ref mag) = assets.search_magnify {
        cr.set_source_surface(mag, (hx + 20) as f64, (hy + 19) as f64)?;
        cr.paint()?;
    }
    let prompt = if ui.hud_query.is_empty() {
        "Type your command".to_string()
    } else {
        format!("{}|", ui.hud_query)
    };
    draw_text(
        cr,
        &prompt,
        "Ubuntu Light 13",
        (hx + 48) as f64,
        (hy + 19) as f64,
        Some(hw - 70),
        (1.0, 1.0, 1.0, if ui.hud_query.is_empty() { 0.55 } else { 1.0 }),
        false,
    );

    let mut cy = hy + 56;
    for (idx, (lbl, _)) in ui.hud_items.iter().take(6).enumerate() {
        if idx == 0 {
            cr.set_source_rgba(ar, ag, ab, 0.65);
            cr.rectangle((hx + 10) as f64, cy as f64, (hw - 20) as f64, 30.0);
            cr.fill()?;
        }
        draw_text(cr, lbl, "Ubuntu 10", (hx + 18) as f64, (cy + 6) as f64, Some(hw - 36), (1.0, 1.0, 1.0, 0.96), false);
        ui.hit_rects.push(HitRect {
            x: hx + 10,
            y: cy,
            w: hw - 20,
            h: 30,
            action: UiHitAction::HudItem(idx),
        });
        cy += 32;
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
        ui.hit_rects.push(HitRect {
            x: tx,
            y: ty,
            w: tw,
            h: th,
            action: UiHitAction::ExpoDesktop(i),
        });
    }
    Ok(())
}
