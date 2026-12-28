//! `mua-theme` — 100% pixel-identical Rust port of Unity 7.8's MUA Chameleon Glass theme.
//!
//! Includes:
//! - GPU-first `paint_mua_glass()` (zero-CPU transparent clear over Compiz / Wayland GPU blur,
//!   plus software Cairo fallback with `dash_sheen.png` specular beam, rounded corners, and
//!   crisp 1px white inner hairline + outer dark rim)
//! - Complete `MUA_CSS` and live `@mua_accent` dynamic CSS updater

use cairo::{Context, ImageSurface, Operator, RadialGradient};
use gtk::prelude::*;
use mua_chameleon::ChameleonEngine;
use std::cell::RefCell;
use std::f64::consts::FRAC_PI_2;
use std::fs::File;
use std::path::Path;

pub const UNITY_ICON_DIR: &str = "/opt/unity-7.8/share/unity/icons";

thread_local! {
    static CSS_INSTALLED: RefCell<bool> = const { RefCell::new(false) };
    static ACCENT_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static LAST_ACCENT_HEX: RefCell<String> = const { RefCell::new(String::new()) };
    static SHEEN_SURFACE: RefCell<Option<Option<ImageSurface>>> = const { RefCell::new(None) };
}

fn load_sheen_surface() -> Option<ImageSurface> {
    SHEEN_SURFACE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some(cached) = slot.as_ref() {
            return cached.clone();
        }
        let path = Path::new(UNITY_ICON_DIR).join("dash_sheen.png");
        let loaded = File::open(&path)
            .ok()
            .and_then(|mut f| ImageSurface::create_from_png(&mut f).ok());
        *slot = Some(loaded.clone());
        loaded
    })
}

pub fn rounded_rect_path(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    if r <= 0.0 {
        cr.rectangle(x, y, w, h);
        return;
    }
    let r = r.min(w / 2.0).min(h / 2.0);
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, std::f64::consts::PI);
    cr.arc(x + r, y + r, r, std::f64::consts::PI, 3.0 * FRAC_PI_2);
    cr.close_path();
}

/// GPU-first Unity 7.8 Chameleon Dash glass surface painter.
pub fn paint_mua_glass(
    cr: &Context,
    width: f64,
    height: f64,
    chameleon: &ChameleonEngine,
    radius: f64,
    draw_border: bool,
) {
    let composited = gdk::Screen::default().map(|s| s.is_composited()).unwrap_or(false);
    let glass_enabled = chameleon.glass_enabled() && composited;
    let use_gpu_only = glass_enabled
        && std::env::var("MUA_SOFTWARE_GLASS").as_deref() != Ok("1")
        && chameleon.preset() == "Live Wallpaper (Auto)"
        && (chameleon.opacity() - 0.72).abs() < 0.015
        && chameleon.show_sheen()
        && !chameleon.show_noise();

    if use_gpu_only {
        let _ = cr.save();
        cr.set_operator(Operator::Clear);
        let _ = cr.paint();
        let _ = cr.restore();
        return;
    }

    let (r, g, b) = chameleon.rgb();
    let alpha = if glass_enabled { chameleon.opacity() } else { 1.0 };
    let (dr, dg, db) = (r * 0.90, g * 0.90, b * 0.90);

    let _ = cr.save();
    cr.set_operator(Operator::Source);
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
    let _ = cr.paint();

    let inset = if draw_border { 0.5 } else { 0.0 };
    rounded_rect_path(cr, inset, inset, width - 2.0 * inset, height - 2.0 * inset, radius);
    cr.clip();

    cr.set_operator(Operator::Source);
    cr.set_source_rgba(dr, dg, db, alpha);
    let _ = cr.paint();

    if chameleon.show_sheen() {
        if let Some(sheen_surf) = load_sheen_surface() {
            let _ = cr.save();
            cr.set_operator(Operator::Atop);
            cr.set_source_rgba((dr * 2.0).min(1.0), (dg * 2.0).min(1.0), (db * 2.0).min(1.0), 1.0);
            let _ = cr.mask_surface(&sheen_surf, 0.0, 0.0);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            let _ = cr.mask_surface(&sheen_surf, 0.0, 0.0);
            let _ = cr.restore();
        } else {
            let _ = cr.save();
            cr.set_operator(Operator::Atop);
            let pat = RadialGradient::new(
                width * 0.16,
                0.0,
                8.0,
                width * 0.16,
                0.0,
                width.max(height) * 0.72,
            );
            pat.add_color_stop_rgba(0.0, (dr * 1.9 + 0.06).min(1.0), (dg * 1.9 + 0.06).min(1.0), (db * 1.9 + 0.06).min(1.0), 0.35);
            pat.add_color_stop_rgba(1.0, dr, dg, db, 0.0);
            let _ = cr.set_source(&pat);
            let _ = cr.paint();
            let _ = cr.restore();
        }
    }
    let _ = cr.restore();

    if draw_border {
        let _ = cr.save();
        cr.set_operator(Operator::Over);
        rounded_rect_path(cr, 1.5, 1.5, width - 3.0, height - 3.0, (radius - 1.0).max(0.0));
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
        cr.set_line_width(1.0);
        let _ = cr.stroke();

        rounded_rect_path(cr, 0.5, 0.5, width - 1.0, height - 1.0, radius);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.68);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        let _ = cr.restore();
    }
}

fn lighten_hex(hex: &str, factor: f64) -> String {
    let (r, g, b) = mua_chameleon::hex_to_rgb(hex);
    mua_chameleon::rgb_to_hex((
        r + (1.0 - r) * factor,
        g + (1.0 - g) * factor,
        b + (1.0 - b) * factor,
    ))
}

fn hex_rgba(hex: &str, alpha: f64) -> String {
    let (r, g, b) = mua_chameleon::hex_to_rgb(hex);
    format!(
        "rgba({}, {}, {}, {:.2})",
        (r * 255.0).round() as u8,
        (g * 255.0).round() as u8,
        (b * 255.0).round() as u8,
        alpha
    )
}

fn build_accent_css(accent_hex: &str) -> String {
    let hover = lighten_hex(accent_hex, 0.14);
    let border = lighten_hex(accent_hex, 0.42);
    format!(
        r#"
@define-color mua_accent {accent_hex};
@define-color mua_accent_hover {hover};
@define-color mua_accent_border {border};

button.mua-btn-accent,
button.suggested-action {{
    background-color: {bg90};
    border-color: {bd65};
    color: #FFFFFF;
}}
button.mua-btn-accent:hover,
button.suggested-action:hover {{
    background-color: {hover};
    border-color: {bd88};
    color: #FFFFFF;
}}
switch.mua-switch:checked {{
    background-color: {hover};
    border-color: {bd68};
}}
scale.mua-slider highlight {{
    background-color: {hover};
}}
entry.mua-search:focus,
window.mua-window entry:not(.mua-search):focus {{
    border-color: {hv90};
}}
.mua-tile:hover {{
    border-color: {bd55};
}}
button.mua-icon-btn:active,
button.mua-icon-btn:checked,
window.mua-window list row:selected {{
    background-color: {ac78};
    color: #FFFFFF;
}}
"#,
        bg90 = hex_rgba(&hover, 0.90),
        bd65 = hex_rgba(&border, 0.65),
        bd88 = hex_rgba(&border, 0.88),
        bd68 = hex_rgba(&border, 0.68),
        hv90 = hex_rgba(&hover, 0.90),
        bd55 = hex_rgba(&border, 0.55),
        ac78 = hex_rgba(accent_hex, 0.78),
    )
}

/// Core Unity 7.8 MUA GTK3 CSS — matches `apps/mua/mua/theme.py` 1:1.
pub const MUA_CSS: &str = r#"
window.mua-window,
dialog.mua-dialog {
    background-color: transparent;
    color: #FFFFFF;
    font-family: Ubuntu, "Ubuntu Sans", Sans;
}
.mua-header {
    background-color: rgba(0, 0, 0, 0.14);
    border-bottom: 1px solid rgba(255, 255, 255, 0.10);
    padding: 5px 10px;
}
.mua-title {
    color: #FFFFFF;
    font-weight: 600;
    font-size: 13px;
    text-shadow: 0 1px 2px rgba(0, 0, 0, 0.55);
}
.mua-dim {
    color: rgba(255, 255, 255, 0.68);
}
button.mua-win-btn {
    background-image: none;
    background-color: transparent;
    border: none;
    border-radius: 50%;
    padding: 2px;
    min-width: 22px;
    min-height: 22px;
    box-shadow: none;
}
button.mua-win-btn:hover {
    background-color: rgba(255, 255, 255, 0.14);
}
.mua-card {
    background-color: rgba(255, 255, 255, 0.065);
    border: 1px solid rgba(255, 255, 255, 0.13);
    border-radius: 8px;
    padding: 12px 14px;
}
.mua-section-header {
    color: #FFFFFF;
    font-weight: 600;
    font-size: 13px;
    padding: 2px 0;
}
entry.mua-search {
    background-image: none;
    background-color: rgba(0, 0, 0, 0.36);
    color: #FFFFFF;
    caret-color: #FFFFFF;
    border: 1px solid rgba(255, 255, 255, 0.45);
    border-radius: 5px;
    padding: 7px 12px;
    font-size: 13px;
    box-shadow: inset 0 1px 3px rgba(0, 0, 0, 0.45);
}
button.mua-btn {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.10);
    color: #FFFFFF;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 5px;
    padding: 6px 14px;
    font-weight: 500;
    box-shadow: none;
}
button.mua-btn:hover {
    background-color: rgba(255, 255, 255, 0.20);
    border-color: rgba(255, 255, 255, 0.44);
}
button.mua-icon-btn {
    background-image: none;
    background-color: transparent;
    color: #FFFFFF;
    border: 1px solid transparent;
    border-radius: 5px;
    padding: 5px 9px;
    box-shadow: none;
}
button.mua-icon-btn:hover {
    background-color: rgba(255, 255, 255, 0.14);
    border-color: rgba(255, 255, 255, 0.28);
}
.mua-tile {
    background-image: none;
    background-color: rgba(255, 255, 255, 0.055);
    color: #FFFFFF;
    border: 1px solid rgba(255, 255, 255, 0.12);
    border-radius: 8px;
    padding: 10px 8px;
    box-shadow: none;
}
.mua-tile:hover {
    background-color: rgba(255, 255, 255, 0.14);
}
.mua-lens-bar {
    background-color: rgba(0, 0, 0, 0.28);
    border-top: 1px solid rgba(255, 255, 255, 0.12);
    padding: 4px 12px 6px 12px;
}
button.mua-lens-btn {
    background-image: none;
    background-color: transparent;
    color: rgba(255, 255, 255, 0.65);
    border: none;
    border-radius: 6px;
    padding: 2px 10px 4px 10px;
    box-shadow: none;
}
button.mua-lens-btn:hover {
    color: #FFFFFF;
    background-color: rgba(255, 255, 255, 0.08);
}
button.mua-lens-btn.mua-lens-active {
    color: #FFFFFF;
    font-weight: 600;
}
switch.mua-switch {
    background-color: rgba(255, 255, 255, 0.16);
    border: 1px solid rgba(255, 255, 255, 0.28);
    border-radius: 14px;
    min-width: 44px;
    min-height: 22px;
}
switch.mua-switch slider {
    background-color: #FFFFFF;
    border-radius: 50%;
    min-width: 18px;
    min-height: 18px;
    margin: 1px;
}
scale.mua-slider trough {
    background-color: rgba(255, 255, 255, 0.18);
    border-radius: 4px;
    min-height: 6px;
}
scale.mua-slider slider {
    background-color: #FFFFFF;
    border: 1px solid rgba(0, 0, 0, 0.35);
    border-radius: 50%;
    min-width: 16px;
    min-height: 16px;
}
.mua-toast {
    background-color: rgba(12, 12, 16, 0.88);
    color: #FFFFFF;
    border: 1px solid rgba(255, 255, 255, 0.24);
    border-radius: 18px;
    padding: 6px 16px;
    font-size: 12px;
}
"#;

pub fn install_mua_css(accent_hex: Option<&str>) {
    CSS_INSTALLED.with(|installed| {
        if !*installed.borrow() {
            if let Some(screen) = gdk::Screen::default() {
                let prov = gtk::CssProvider::new();
                let _ = prov.load_from_data(MUA_CSS.as_bytes());
                gtk::StyleContext::add_provider_for_screen(
                    &screen,
                    &prov,
                    gtk::STYLE_PROVIDER_PRIORITY_USER,
                );
                *installed.borrow_mut() = true;
            }
        }
    });
    if let Some(hx) = accent_hex {
        update_mua_accent_css(hx);
    }
}

pub fn update_mua_accent_css(accent_hex: &str) {
    let hx = accent_hex.trim().to_uppercase();
    if hx.is_empty() {
        return;
    }
    let already = LAST_ACCENT_HEX.with(|last| *last.borrow() == hx);
    if already {
        return;
    }
    let Some(screen) = gdk::Screen::default() else {
        return;
    };
    ACCENT_PROVIDER.with(|cell| {
        let mut opt = cell.borrow_mut();
        let prov = opt.get_or_insert_with(|| {
            let p = gtk::CssProvider::new();
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                &p,
                gtk::STYLE_PROVIDER_PRIORITY_USER + 10,
            );
            p
        });
        let css = build_accent_css(&hx);
        let _ = prov.load_from_data(css.as_bytes());
    });
    LAST_ACCENT_HEX.with(|last| *last.borrow_mut() = hx);
}
