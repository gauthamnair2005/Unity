//! `mua-theme` — 100% pixel-identical Rust port of Unity 7.8's MUA Chameleon Glass theme.
//!
//! Includes:
//! - GPU-first `paint_mua_glass()` (zero-CPU transparent clear over Compiz / Wayland GPU blur,
//!   plus software Cairo fallback with `dash_sheen.png` specular beam, rounded corners, and
//!   crisp 1px white inner hairline + outer dark rim)
//! - Runtime loading of the single canonical stylesheet `/opt/unity-7.8/share/mua/mua.css`
//!   (overridable via `$MUA_STYLESHEET` + `~/.config/unity-7.8/mua-override.css`) with live
//!   `gio::FileMonitor` hot-reload so updating `mua.css` immediately updates compiled Rust
//!   MUA apps alongside Python MUA apps.
//! - Live `@mua_accent` semantic design token override layer (`PRIORITY_USER + 10`).

use cairo::{Context, ImageSurface, Operator, RadialGradient};
use gio::prelude::*;
use gtk::prelude::*;
use mua_chameleon::ChameleonEngine;
use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const UNITY_ICON_DIR: &str = "/opt/unity-7.8/share/unity/icons";
pub const MUA_STYLESHEET_DEFAULT: &str = "/opt/unity-7.8/share/mua/mua.css";

/// Minimal emergency fallback used ONLY if `mua.css` cannot be found on disk.
pub const MUA_CSS_FALLBACK: &str = r#"
@define-color mua_accent #DD4814;
@define-color mua_accent_hover #E95420;
@define-color mua_accent_border #F19A7C;
window.mua-window, dialog.mua-dialog { background-color: transparent; color: #FFFFFF; }
"#;

thread_local! {
    static CSS_INSTALLED: RefCell<bool> = const { RefCell::new(false) };
    static BASE_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static OVERRIDE_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static ACCENT_PROVIDER: RefCell<Option<gtk::CssProvider>> = const { RefCell::new(None) };
    static LAST_ACCENT_HEX: RefCell<String> = const { RefCell::new(String::new()) };
    static FILE_MONITORS: RefCell<Vec<gio::FileMonitor>> = const { RefCell::new(Vec::new()) };
    static RELOAD_SCHEDULED: RefCell<bool> = const { RefCell::new(false) };
    static SHEEN_SURFACE: RefCell<Option<Option<ImageSurface>>> = const { RefCell::new(None) };
    static BLURRED_WP_CACHE: RefCell<Option<(PathBuf, ImageSurface)>> = const { RefCell::new(None) };
}

/// Fast O(1)/pixel 3-pass separable Gaussian blur for MUA frosted glass windows.
pub fn gaussian_blur_bgra_3pass(buf: &mut [u8], w: usize, h: usize, stride: usize, radius: usize) {
    if w < 2 || h < 2 || radius == 0 {
        return;
    }
    let mut tmp = vec![0u8; buf.len()];
    let div = (radius * 2 + 1) as u32;
    for _pass in 0..3 {
        for y in 0..h {
            let row = y * stride;
            let (mut sb, mut sg, mut sr, mut sa) = (0u32, 0u32, 0u32, 0u32);
            for k in 0..=radius {
                let p = row + k.min(w - 1) * 4;
                sb += buf[p] as u32;
                sg += buf[p + 1] as u32;
                sr += buf[p + 2] as u32;
                sa += buf[p + 3] as u32;
            }
            sb += buf[row] as u32 * radius as u32;
            sg += buf[row + 1] as u32 * radius as u32;
            sr += buf[row + 2] as u32 * radius as u32;
            sa += buf[row + 3] as u32 * radius as u32;
            for x in 0..w {
                let dst = row + x * 4;
                tmp[dst] = (sb / div) as u8;
                tmp[dst + 1] = (sg / div) as u8;
                tmp[dst + 2] = (sr / div) as u8;
                tmp[dst + 3] = (sa / div) as u8;
                let pr = row + x.saturating_sub(radius) * 4;
                let pa = row + (x + radius + 1).min(w - 1) * 4;
                sb = sb + buf[pa] as u32 - buf[pr] as u32;
                sg = sg + buf[pa + 1] as u32 - buf[pr + 1] as u32;
                sr = sr + buf[pa + 2] as u32 - buf[pr + 2] as u32;
                sa = sa + buf[pa + 3] as u32 - buf[pr + 3] as u32;
            }
        }
        for x in 0..w {
            let col = x * 4;
            let (mut sb, mut sg, mut sr, mut sa) = (0u32, 0u32, 0u32, 0u32);
            for k in 0..=radius {
                let p = k.min(h - 1) * stride + col;
                sb += tmp[p] as u32;
                sg += tmp[p + 1] as u32;
                sr += tmp[p + 2] as u32;
                sa += tmp[p + 3] as u32;
            }
            sb += tmp[col] as u32 * radius as u32;
            sg += tmp[col + 1] as u32 * radius as u32;
            sr += tmp[col + 2] as u32 * radius as u32;
            sa += tmp[col + 3] as u32 * radius as u32;
            for y in 0..h {
                let dst = y * stride + col;
                buf[dst] = (sb / div) as u8;
                buf[dst + 1] = (sg / div) as u8;
                buf[dst + 2] = (sr / div) as u8;
                buf[dst + 3] = (sa / div) as u8;
                let pr = y.saturating_sub(radius) * stride + col;
                let pa = (y + radius + 1).min(h - 1) * stride + col;
                sb = sb + tmp[pa] as u32 - tmp[pr] as u32;
                sg = sg + tmp[pa + 1] as u32 - tmp[pr + 1] as u32;
                sr = sr + tmp[pa + 2] as u32 - tmp[pr + 2] as u32;
                sa = sa + tmp[pa + 3] as u32 - tmp[pr + 3] as u32;
            }
        }
    }
}

fn load_blurred_wallpaper_surface() -> Option<ImageSurface> {
    let wp_path = mua_chameleon::current_wallpaper_path()?;
    BLURRED_WP_CACHE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some((cached_path, surf)) = slot.as_ref() {
            if cached_path == &wp_path {
                return Some(surf.clone());
            }
        }
        // Load downscaled wallpaper (384x216) and apply 3-pass separable Gaussian blur (r=10 -> silky σ ≈ 18px!)
        let pb = gdk_pixbuf::Pixbuf::from_file_at_scale(&wp_path, 384, 216, false).ok()?;
        let w = pb.width() as usize;
        let h = pb.height() as usize;
        let n_ch = pb.n_channels() as usize;
        let src_stride = pb.rowstride() as usize;
        let pixels = unsafe { pb.pixels() };
        let stride = w * 4;
        let mut buf = vec![255u8; h * stride];
        for y in 0..h {
            for x in 0..w {
                let s = y * src_stride + x * n_ch;
                let d = y * stride + x * 4;
                if s + 2 < pixels.len() {
                    buf[d] = pixels[s + 2];     // B
                    buf[d + 1] = pixels[s + 1]; // G
                    buf[d + 2] = pixels[s];     // R
                    buf[d + 3] = 255;           // A
                }
            }
        }
        gaussian_blur_bgra_3pass(&mut buf, w, h, stride, 10);
        let surf = ImageSurface::create_for_data(buf, cairo::Format::ARgb32, w as i32, h as i32, stride as i32).ok()?;
        *slot = Some((wp_path, surf.clone()));
        Some(surf)
    })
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
    let is_wayland = std::env::var("UNITY_78_UNITE").as_deref() == Ok("1")
        || (std::env::var("XDG_SESSION_TYPE").as_deref() == Ok("wayland")
            && std::env::var("UNITY_78_WAYLAND_HOSTED").is_err())
        || gdk::Display::default()
            .map(|d| d.type_().name().contains("Wayland"))
            .unwrap_or(false);
    let glass_enabled = chameleon.glass_enabled() && composited;
    let use_gpu_only = glass_enabled
        && !is_wayland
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

    if glass_enabled {
        if let Some(bwp) = load_blurred_wallpaper_surface() {
            let bw = bwp.width().max(1) as f64;
            let bh = bwp.height().max(1) as f64;
            let scale = (width / bw).max(height / bh);
            let _ = cr.save();
            cr.set_operator(Operator::Source);
            cr.translate((width - bw * scale) / 2.0, (height - bh * scale) / 2.0);
            cr.scale(scale, scale);
            let _ = cr.set_source_surface(&bwp, 0.0, 0.0);
            cr.source().set_filter(cairo::Filter::Bilinear);
            let _ = cr.paint();
            let _ = cr.restore();

            cr.set_operator(Operator::Over);
            cr.set_source_rgba(dr, dg, db, (alpha * 0.78).clamp(0.50, 0.84));
            let _ = cr.paint();
        } else {
            cr.set_operator(Operator::Source);
            cr.set_source_rgba(dr, dg, db, alpha);
            let _ = cr.paint();
        }
    } else {
        cr.set_operator(Operator::Source);
        cr.set_source_rgba(dr, dg, db, alpha);
        let _ = cr.paint();
    }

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
            pat.add_color_stop_rgba(
                0.0,
                (dr * 1.9 + 0.06).min(1.0),
                (dg * 1.9 + 0.06).min(1.0),
                (db * 1.9 + 0.06).min(1.0),
                0.35,
            );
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

/// Resolve the single canonical MUA runtime stylesheet:
///   1. `$MUA_STYLESHEET` environment override
///   2. Installed system runtime `/opt/unity-7.8/share/mua/mua.css`
///   3. Distro fallback `/usr/share/mua/mua.css`
///   4. Relative source-tree fallback `themes/mua/mua.css`
pub fn resolve_mua_stylesheet_path() -> PathBuf {
    if let Ok(env_p) = std::env::var("MUA_STYLESHEET") {
        let trimmed = env_p.trim();
        if !trimmed.is_empty() {
            let pb = PathBuf::from(trimmed);
            if pb.is_file() {
                return pb;
            }
        }
    }
    for cand in [MUA_STYLESHEET_DEFAULT, "/usr/share/mua/mua.css"] {
        let pb = PathBuf::from(cand);
        if pb.is_file() {
            return pb;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for anc in exe.ancestors() {
            let cand = anc.join("themes/mua/mua.css");
            if cand.is_file() {
                return cand;
            }
        }
    }
    PathBuf::from(MUA_STYLESHEET_DEFAULT)
}

pub fn resolve_mua_user_override_path() -> PathBuf {
    let cfg = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
            PathBuf::from(home).join(".config")
        });
    cfg.join("unity-7.8").join("mua-override.css")
}

fn lighten_hex(hex: &str, factor: f64) -> String {
    let (r, g, b) = mua_chameleon::hex_to_rgb(hex);
    mua_chameleon::rgb_to_hex((
        r + (1.0 - r) * factor,
        g + (1.0 - g) * factor,
        b + (1.0 - b) * factor,
    ))
}

fn build_accent_css(accent_hex: &str) -> String {
    let hover = lighten_hex(accent_hex, 0.14);
    let border = lighten_hex(accent_hex, 0.42);
    format!(
        "/* Dynamic Unity 7.8 Accent Tokens ({accent_hex}) */\n\
         @define-color mua_accent {accent_hex};\n\
         @define-color mua_accent_hover {hover};\n\
         @define-color mua_accent_border {border};\n\
         @define-color theme_selected_bg_color {accent_hex};\n\
         @define-color accent_bg_color {accent_hex};\n"
    )
}

/// Reload the canonical `mua.css` stylesheet (and optional user override) live.
pub fn reload_mua_css() {
    RELOAD_SCHEDULED.with(|s| *s.borrow_mut() = false);

    BASE_PROVIDER.with(|cell| {
        if let Some(prov) = cell.borrow().as_ref() {
            let path = resolve_mua_stylesheet_path();
            let loaded = path
                .is_file()
                .then(|| prov.load_from_path(&path.to_string_lossy()).is_ok())
                .unwrap_or(false);
            if !loaded {
                let _ = prov.load_from_data(MUA_CSS_FALLBACK.as_bytes());
            }
        }
    });

    OVERRIDE_PROVIDER.with(|cell| {
        if let Some(prov) = cell.borrow().as_ref() {
            let ovr = resolve_mua_user_override_path();
            if ovr.is_file() {
                let _ = prov.load_from_path(&ovr.to_string_lossy());
            } else {
                let _ = prov.load_from_data(b"");
            }
        }
    });
}

fn schedule_reload() {
    let should_schedule = RELOAD_SCHEDULED.with(|flag| {
        let mut f = flag.borrow_mut();
        if *f {
            false
        } else {
            *f = true;
            true
        }
    });
    if should_schedule {
        glib::timeout_add_local_once(Duration::from_millis(60), || {
            reload_mua_css();
        });
    }
}

fn setup_stylesheet_monitors() {
    FILE_MONITORS.with(|cell| {
        let mut mons = cell.borrow_mut();
        if !mons.is_empty() {
            return;
        }
        let targets = [resolve_mua_stylesheet_path(), resolve_mua_user_override_path()];
        let mut by_dir: HashMap<PathBuf, Vec<String>> = HashMap::new();
        for t in targets {
            if let (Some(parent), Some(name)) = (t.parent(), t.file_name()) {
                by_dir
                    .entry(parent.to_path_buf())
                    .or_default()
                    .push(name.to_string_lossy().into_owned());
            }
        }
        for (dir, names) in by_dir {
            if !dir.is_dir() {
                continue;
            }
            let gdir = gio::File::for_path(&dir);
            if let Ok(mon) = gdir.monitor_directory(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) {
                mon.connect_changed(move |_m, file, other_file, _ev| {
                    let hit = [Some(file), other_file].iter().flatten().any(|f| {
                        f.basename()
                            .and_then(|b| b.to_str().map(|s| names.iter().any(|n| n == s)))
                            .unwrap_or(false)
                    });
                    if hit {
                        schedule_reload();
                    }
                });
                mons.push(mon);
            }
        }
    });
}

pub fn install_mua_css(accent_hex: Option<&str>) {
    CSS_INSTALLED.with(|installed| {
        if !*installed.borrow() {
            if let Some(screen) = gdk::Screen::default() {
                let base_prov = gtk::CssProvider::new();
                gtk::StyleContext::add_provider_for_screen(
                    &screen,
                    &base_prov,
                    gtk::STYLE_PROVIDER_PRIORITY_USER,
                );
                BASE_PROVIDER.with(|c| *c.borrow_mut() = Some(base_prov));

                let ovr_prov = gtk::CssProvider::new();
                gtk::StyleContext::add_provider_for_screen(
                    &screen,
                    &ovr_prov,
                    gtk::STYLE_PROVIDER_PRIORITY_USER + 5,
                );
                OVERRIDE_PROVIDER.with(|c| *c.borrow_mut() = Some(ovr_prov));

                reload_mua_css();
                setup_stylesheet_monitors();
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
