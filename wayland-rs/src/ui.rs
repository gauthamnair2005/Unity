//! Pixel-exact Unity 7.5 / 7.8 UI renderer in pure Rust (Cairo + Pango).
//! Measured directly against the live Unity 7.8 (X11) desktop:
//!   - Top Panel:  24px tall (#625F56 top edge, #5C5950 -> #403F3A gradient)
//!   - Launcher:   65px wide (x=0..64, chameleon translucent tint + right bevel + shadow, 54x54 real squircles)
//!   - Titlebar:   28px tall (#5B5851 -> #3B3A36 gradient, real Ambiance PNG buttons on left)
//!   - Dash/HUD:   chameleon frosted glass + dash_sheen.png + borderless 6-col grid + monochrome SVG lens bar

use crate::assets::{
    read_backlight, read_battery, read_volume_pct, DashSection, LauncherTile, ScopeItem, TileKind,
    UnityAssets,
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

    // 1. Real Unity 7.8 drop shadow
    if let Some(ref sh) = assets.sq_shadow {
        cr.set_source_surface(sh, x - 4.0, y - 4.0)?;
        cr.paint_with_alpha(0.78)?;
    }

    // 2. Real Unity 7.8 hover glow
    if hovered {
        if let Some(ref gl) = assets.sq_glow {
            cr.set_source_surface(gl, x - 4.0, y - 4.0)?;
            cr.paint_with_alpha(0.95)?;
        }
    }

    // 3. Per-icon color-tinted squircle base (exact Nux LauncherIcon tint!)
    if let Some(ref base) = assets.sq_base {
        cr.save()?;
        cr.set_source_rgba(r, g, b, if hovered { 0.92 } else { 0.78 });
        cr.mask_surface(base, x, y)?;
        cr.restore()?;
    }

    // 4. Crisp centered 40x40 app icon or Host OS Logo
    if let Some(ref ic) = tile.icon {
        let iw = ic.width() as f64;
        let ih = ic.height() as f64;
        cr.set_source_surface(ic, x + (54.0 - iw) / 2.0, y + (54.0 - ih) / 2.0)?;
        cr.paint()?;
    }

    // 5. Real Unity 7.8 diagonal glass shine & crisp 1px edge
    if let Some(ref shine) = assets.sq_shine {
        cr.set_source_surface(shine, x, y)?;
        cr.paint_with_alpha(0.68)?;
    }
    if let Some(ref edge) = assets.sq_edge {
        cr.set_source_surface(edge, x, y)?;
        cr.paint_with_alpha(if hovered { 0.96 } else { 0.80 })?;
    }

    // 6. Real left-edge running/active white triangle pip
    if active {
        if let Some(ref ar) = assets.arrow_active {
            cr.set_source_surface(ar, 0.0, y + 19.0)?;
            cr.paint()?;
        }
    } else if running {
        if let Some(ref pip) = assets.pip_running {
            cr.set_source_surface(pip, 0.0, y + 19.0)?;
            cr.paint()?;
        }
    }
    Ok(())
}

/// Renders the entire Unity 7.8 overlay chrome (Top Panel, Left Launcher, Dash, HUD, Expo, Indicator Dropdowns)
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

        // ============================================================
        // 1. EXACT 24PX UNITY 7 AMBIANCE TOP PANEL (y = 0..24)
        // ============================================================
        let pgrad = LinearGradient::new(0.0, 0.0, 0.0, PANEL_H as f64);
        pgrad.add_color_stop_rgb(0.0, 0.384, 0.373, 0.337); // #625F56
        pgrad.add_color_stop_rgb(0.06, 0.361, 0.349, 0.314); // #5C5950
        pgrad.add_color_stop_rgb(0.55, 0.306, 0.294, 0.267); // #4E4B44
        pgrad.add_color_stop_rgb(1.0, 0.251, 0.247, 0.227); // #403F3A
        cr.set_source(&pgrad)?;
        cr.rectangle(0.0, 0.0, w as f64, PANEL_H as f64);
        cr.fill()?;

        // Subtle 1px drop shadow directly below the 24px panel
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.38);
        cr.rectangle(0.0, PANEL_H as f64, w as f64, 1.0);
        cr.fill()?;

        // Left: Active application title in crisp Ubuntu Bold 10pt (#DFDBD2)
        draw_text(
            &cr,
            &ui.active_title,
            "Ubuntu Bold 10",
            10.0,
            4.0,
            Some(320),
            (0.875, 0.859, 0.824, 1.0),
            false,
        );

        // Right-to-left exact Unity 7 monochrome Ambiance indicator strip
        let mut rx = w - 8;

        // Session gear
        rx -= 22;
        if ui.open_menu == IndicatorMenu::Session {
            cr.set_source_rgba(0.914, 0.329, 0.125, 0.85);
            cr.rectangle((rx - 3) as f64, 0.0, 24.0, PANEL_H as f64);
            cr.fill()?;
        }
        if let Some(ref ic) = assets.ind_session {
            cr.set_source_surface(ic, rx as f64, 4.0)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 3,
            y: 0,
            w: 24,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Session),
        });

        // Clock (exact classic "%l:%M %p", e.g. "5:42 PM")
        let time_str = Local::now().format("%l:%M %p").to_string().trim().to_string();
        let clk_w = 64;
        rx -= clk_w + 6;
        if ui.open_menu == IndicatorMenu::Clock {
            cr.set_source_rgba(0.914, 0.329, 0.125, 0.85);
            cr.rectangle((rx - 4) as f64, 0.0, (clk_w + 8) as f64, PANEL_H as f64);
            cr.fill()?;
        }
        draw_text(
            &cr,
            &time_str,
            "Ubuntu 10",
            rx as f64,
            4.0,
            Some(clk_w + 4),
            (0.875, 0.859, 0.824, 1.0),
            true,
        );
        ui.hit_rects.push(HitRect {
            x: rx - 4,
            y: 0,
            w: clk_w + 8,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Clock),
        });

        // Sound
        rx -= 24;
        if ui.open_menu == IndicatorMenu::Sound {
            cr.set_source_rgba(0.914, 0.329, 0.125, 0.85);
            cr.rectangle((rx - 3) as f64, 0.0, 22.0, PANEL_H as f64);
            cr.fill()?;
        }
        if let Some(ref ic) = assets.ind_vol {
            cr.set_source_surface(ic, rx as f64, 4.0)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 3,
            y: 0,
            w: 22,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Sound),
        });

        // Battery / Power + Brightness
        rx -= 24;
        if ui.open_menu == IndicatorMenu::Power {
            cr.set_source_rgba(0.914, 0.329, 0.125, 0.85);
            cr.rectangle((rx - 3) as f64, 0.0, 22.0, PANEL_H as f64);
            cr.fill()?;
        }
        if let Some(ref ic) = assets.ind_bat {
            cr.set_source_surface(ic, rx as f64, 4.0)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 3,
            y: 0,
            w: 22,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Power),
        });

        // Bluetooth
        rx -= 22;
        if let Some(ref ic) = assets.ind_bt {
            cr.set_source_surface(ic, rx as f64, 4.0)?;
            cr.paint()?;
        }

        // Classic Unity "En" Keyboard Layout Pill
        rx -= 26;
        draw_rounded_rect(&cr, rx as f64, 4.5, 20.0, 15.0, 2.0);
        cr.set_source_rgba(0.875, 0.859, 0.824, 0.82);
        cr.set_line_width(1.0);
        cr.stroke()?;
        draw_text(
            &cr,
            "En",
            "Ubuntu Bold 8",
            rx as f64,
            5.0,
            Some(20),
            (0.875, 0.859, 0.824, 1.0),
            true,
        );

        // Network / Wi-Fi
        rx -= 24;
        if ui.open_menu == IndicatorMenu::Network {
            cr.set_source_rgba(0.914, 0.329, 0.125, 0.85);
            cr.rectangle((rx - 3) as f64, 0.0, 22.0, PANEL_H as f64);
            cr.fill()?;
        }
        if let Some(ref ic) = assets.ind_wifi {
            cr.set_source_surface(ic, rx as f64, 4.0)?;
            cr.paint()?;
        }
        ui.hit_rects.push(HitRect {
            x: rx - 3,
            y: 0,
            w: 22,
            h: PANEL_H,
            action: UiHitAction::Indicator(IndicatorMenu::Network),
        });

        // Accessibility
        rx -= 24;
        if let Some(ref ic) = assets.ind_a11y {
            cr.set_source_surface(ic, rx as f64, 4.0)?;
            cr.paint()?;
        }

        // ============================================================
        // 2. EXACT 65PX UNITY 7 CHAMELEON LEFT LAUNCHER (x=0..65, y=24..H)
        // ============================================================
        let (cr_r, cr_g, cr_b) = assets.chameleon;
        cr.set_source_rgba(cr_r, cr_g, cr_b, 0.78);
        cr.rectangle(0.0, PANEL_H as f64, LAUNCHER_W as f64, (h - PANEL_H) as f64);
        cr.fill()?;

        // Exact 1px bright right bevel (measured #754C74 at x=64) + 3px soft shadow
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
        cr.rectangle((LAUNCHER_W - 1) as f64, PANEL_H as f64, 1.0, (h - PANEL_H) as f64);
        cr.fill()?;
        let shgrad = LinearGradient::new(LAUNCHER_W as f64, 0.0, (LAUNCHER_W + 4) as f64, 0.0);
        shgrad.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 0.45);
        shgrad.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
        cr.set_source(&shgrad)?;
        cr.rectangle(LAUNCHER_W as f64, PANEL_H as f64, 4.0, (h - PANEL_H) as f64);
        cr.fill()?;

        // Classic subtle divider line under BFB tile
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
        cr.rectangle(8.0, (PANEL_H + 63) as f64, (LAUNCHER_W - 16) as f64, 1.0);
        cr.fill()?;

        let mut ty = PANEL_H + 6;
        let max_y = h - 68;
        let mut hovered_tip: Option<(i32, String)> = None;

        for (idx, tile) in assets.launcher_tiles.iter().enumerate() {
            if ty + 54 > max_y {
                break;
            }
            let hovered = ui.hovered_launcher_idx == Some(idx as i32);
            let running = !tile.bin_name.is_empty() && ui.running_bins.contains(&tile.bin_name);
            let active = tile.kind == TileKind::Bfb && ui.dash_open;
            draw_squircle_tile(&cr, assets, 6.0, ty as f64, tile, hovered, running, active)?;
            ui.hit_rects.push(HitRect {
                x: 0,
                y: ty,
                w: LAUNCHER_W,
                h: 54,
                action: UiHitAction::LauncherTile(idx),
            });
            if hovered {
                hovered_tip = Some((ty, tile.name.clone()));
            }
            ty += 58;
        }

        // Trash pinned at bottom
        let trash_y = h - 62;
        let trash_hov = ui.hovered_launcher_idx == Some(-2);
        draw_squircle_tile(&cr, assets, 6.0, trash_y as f64, &assets.trash_tile, trash_hov, false, false)?;
        ui.hit_rects.push(HitRect {
            x: 0,
            y: trash_y,
            w: LAUNCHER_W,
            h: 54,
            action: UiHitAction::LauncherTrash,
        });
        if trash_hov {
            hovered_tip = Some((trash_y, assets.trash_tile.name.clone()));
        }

        // Classic Unity 7 dark rounded pointer tooltip to the right of hovered tile
        if let Some((tip_y, tip_name)) = hovered_tip {
            let layout = pangocairo::functions::create_layout(&cr);
            layout.set_font_description(Some(&FontDescription::from_string("Ubuntu 10")));
            layout.set_text(&tip_name);
            let (tw, th) = layout.pixel_size();
            let bx = (LAUNCHER_W + 9) as f64;
            let by = (tip_y + 27 - (th + 10) / 2) as f64;
            let bw = (tw + 20) as f64;
            let bh = (th + 10) as f64;
            draw_rounded_rect(&cr, bx, by, bw, bh, 5.0);
            cr.set_source_rgba(0.11, 0.10, 0.10, 0.90);
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
            cr.set_line_width(1.0);
            cr.stroke()?;
            // Small left triangle pointer
            cr.move_to(bx, by + bh / 2.0 - 5.0);
            cr.line_to(bx - 6.0, by + bh / 2.0);
            cr.line_to(bx, by + bh / 2.0 + 5.0);
            cr.close_path();
            cr.set_source_rgba(0.11, 0.10, 0.10, 0.90);
            cr.fill()?;
            draw_text(&cr, &tip_name, "Ubuntu 10", bx + 10.0, by + 5.0, None, (1.0, 1.0, 1.0, 1.0), false);
        }

        // ============================================================
        // 3. COMPOSITOR-NATIVE TOP-PANEL DROPDOWNS (y = 24px, NEVER CLIPPED!)
        // ============================================================
        if ui.open_menu != IndicatorMenu::None {
            render_indicator_dropdown(&cr, ui, w)?;
        }

        // ============================================================
        // 4. FROSTED UNITY 7 DASH (Super / BFB)
        // ============================================================
        if ui.dash_open {
            render_dash(&cr, assets, ui, w, h)?;
        }

        // ============================================================
        // 5. CLASSIC UNITY 7 HUD (Alt / Alt+Space)
        // ============================================================
        if ui.hud_open {
            render_hud(&cr, assets, ui)?;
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

fn render_indicator_dropdown(cr: &Context, ui: &mut UiShellState, screen_w: i32) -> cairo::Result<()> {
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
        IndicatorMenu::Session => screen_w - mw - 4,
        IndicatorMenu::Clock => screen_w - mw - 24,
        IndicatorMenu::Sound => screen_w - mw - 78,
        IndicatorMenu::Power => screen_w - mw - 102,
        IndicatorMenu::Network => screen_w - mw - 160,
        IndicatorMenu::None => 0,
    }
    .max(LAUNCHER_W + 4);
    let my = PANEL_H;

    // Dark Ambiance menu panel with subtle drop shadow
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.35);
    draw_rounded_rect(cr, (mx + 2) as f64, (my + 2) as f64, mw as f64, mh as f64, 4.0);
    cr.fill()?;

    draw_rounded_rect(cr, mx as f64, my as f64, mw as f64, mh as f64, 4.0);
    cr.set_source_rgba(0.235, 0.231, 0.216, 0.97); // #3C3B37 Ambiance menu bg
    cr.fill_preserve()?;
    cr.set_source_rgba(0.13, 0.13, 0.12, 1.0);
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
                draw_text(cr, lbl, "Ubuntu 10", (mx + 14) as f64, (cy + 3) as f64, Some(mw - 24), (0.90, 0.89, 0.86, 1.0), false);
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
            draw_text(cr, &bat_txt, "Ubuntu Bold 10", (mx + 14) as f64, cy as f64, Some(mw - 24), (0.92, 0.91, 0.89, 1.0), false);
            cy += 26;
            let bpct = read_backlight().map(|(_, p, _)| p).unwrap_or(80);
            draw_text(cr, &format!("Screen Brightness ({bpct}%)"), "Ubuntu 9", (mx + 14) as f64, cy as f64, None, (0.82, 0.80, 0.77, 1.0), false);
            cy += 22;
            // Interactive Brightness Slider Bar
            let sx = mx + 14;
            let sw = mw - 28;
            draw_rounded_rect(cr, sx as f64, (cy + 4) as f64, sw as f64, 6.0, 3.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.20);
            cr.fill()?;
            let fill_w = ((sw as f64) * (bpct as f64 / 100.0)).clamp(6.0, sw as f64);
            draw_rounded_rect(cr, sx as f64, (cy + 4) as f64, fill_w, 6.0, 3.0);
            cr.set_source_rgb(0.914, 0.329, 0.125); // Ubuntu Orange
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
            draw_text(cr, "Power Settings…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.90, 0.89, 0.86, 1.0), false);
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
            draw_text(cr, &format!("Volume ({vpct}%)"), "Ubuntu Bold 10", (mx + 14) as f64, cy as f64, None, (0.92, 0.91, 0.89, 1.0), false);
            cy += 24;
            let sx = mx + 14;
            let sw = mw - 28;
            draw_rounded_rect(cr, sx as f64, (cy + 4) as f64, sw as f64, 6.0, 3.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.20);
            cr.fill()?;
            let fill_w = ((sw as f64) * ((vpct.min(100)) as f64 / 100.0)).clamp(4.0, sw as f64);
            draw_rounded_rect(cr, sx as f64, (cy + 4) as f64, fill_w, 6.0, 3.0);
            cr.set_source_rgb(0.914, 0.329, 0.125);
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
            draw_text(cr, "Dash Music: Play / Pause", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.90, 0.89, 0.86, 1.0), false);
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
            draw_text(cr, "Dash Music: Stop", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.90, 0.89, 0.86, 1.0), false);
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
            draw_text(cr, "Sound Settings…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.90, 0.89, 0.86, 1.0), false);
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
            draw_text(cr, "Open Unity Clock…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.90, 0.89, 0.86, 1.0), false);
            ui.hit_rects.push(HitRect {
                x: mx,
                y: cy - 3,
                w: mw,
                h: 26,
                action: UiHitAction::DropdownItem("/opt/unity-7.8/bin/unity-clock".to_string()),
            });
            cy += 28;
            draw_text(cr, "Time & Date Settings…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.90, 0.89, 0.86, 1.0), false);
            ui.hit_rects.push(HitRect {
                x: mx,
                y: cy - 3,
                w: mw,
                h: 26,
                action: UiHitAction::DropdownItem("/opt/unity-7.8/bin/unity-control-center datetime".to_string()),
            });
        }
        IndicatorMenu::Network => {
            draw_text(cr, "NetworkManager Active", "Ubuntu Bold 10", (mx + 14) as f64, cy as f64, None, (0.92, 0.91, 0.89, 1.0), false);
            cy += 34;
            draw_text(cr, "Network Settings…", "Ubuntu 10", (mx + 14) as f64, cy as f64, None, (0.90, 0.89, 0.86, 1.0), false);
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
    let dx = LAUNCHER_W;
    let dy = PANEL_H;
    let dw = (screen_w - LAUNCHER_W - 140).clamp(720, 1020);
    let dh = (screen_h - PANEL_H - 60).clamp(480, 660);

    // Chameleon frosted Dash glass + real dash_sheen.png
    let (r, g, b) = assets.chameleon;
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

    // Crisp Unity 7 outer glass bevel
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
    cr.rectangle((dx + dw - 2) as f64, dy as f64, 1.0, (dh - 1) as f64);
    cr.rectangle(dx as f64, (dy + dh - 2) as f64, (dw - 1) as f64, 1.0);
    cr.fill()?;
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.55);
    cr.rectangle((dx + dw - 1) as f64, dy as f64, 1.0, dh as f64);
    cr.rectangle(dx as f64, (dy + dh - 1) as f64, dw as f64, 1.0);
    cr.fill()?;

    // Classic Unity 7 Search Box
    let sx = dx + 18;
    let sy = dy + 16;
    let sw = dw - 36;
    let sh = 40;
    draw_rounded_rect(cr, sx as f64, sy as f64, sw as f64, sh as f64, 4.0);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.30);
    cr.fill_preserve()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.45);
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
            Some(sw - 60),
            (1.0, 1.0, 1.0, 0.52),
            false,
        );
    } else {
        draw_text(
            cr,
            &format!("{}|", ui.dash_query),
            "Ubuntu Light 14",
            (sx + 40) as f64,
            (sy + 8) as f64,
            Some(sw - 60),
            (1.0, 1.0, 1.0, 0.98),
            false,
        );
    }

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
        let mut bx = tx;
        if sc_id == "music" && !item.uri.is_empty() {
            draw_rounded_rect(cr, bx as f64, by as f64, 130.0, 32.0, 4.0);
            cr.set_source_rgba(0.914, 0.329, 0.125, 0.85);
            cr.fill()?;
            draw_text(cr, "▶ Play Song", "Ubuntu Bold 10", bx as f64, (by + 7) as f64, Some(130), (1.0, 1.0, 1.0, 1.0), true);
            ui.hit_rects.push(HitRect {
                x: bx,
                y: by,
                w: 130,
                h: 32,
                action: UiHitAction::DashPreviewPlay(item.uri.clone()),
            });
            bx += 144;
        }
        if !item.uri.is_empty() {
            let lbl = if sc_id == "video" { "Watch on YouTube" } else { "Open" };
            draw_rounded_rect(cr, bx as f64, by as f64, 150.0, 32.0, 4.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.16);
            cr.fill_preserve()?;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.42);
            cr.stroke()?;
            draw_text(cr, lbl, "Ubuntu 10", bx as f64, (by + 7) as f64, Some(150), (1.0, 1.0, 1.0, 1.0), true);
            ui.hit_rects.push(HitRect {
                x: bx,
                y: by,
                w: 150,
                h: 32,
                action: UiHitAction::DashPreviewOpen(item.uri.clone()),
            });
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
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
            cr.rectangle((lx + 8) as f64, (ly + lens_bar_h - 3) as f64, 28.0, 2.0);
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

fn render_hud(cr: &Context, assets: &UnityAssets, ui: &mut UiShellState) -> cairo::Result<()> {
    let hx = LAUNCHER_W;
    let hy = PANEL_H;
    let hw = 540;
    let hh = 64 + (ui.hud_items.len().min(6) as i32) * 32;
    let (r, g, b) = assets.chameleon;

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
            cr.set_source_rgba(0.914, 0.329, 0.125, 0.55);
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
    let ox = LAUNCHER_W;
    let oy = PANEL_H;
    let ow = screen_w - LAUNCHER_W;
    let oh = screen_h - PANEL_H;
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
            cr.set_source_rgb(0.914, 0.329, 0.125);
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
