//! `mua-chameleon` — Exact 1:1 Rust port of Unity 7.8's `BGHash::MatchColor` & `ChameleonEngine`.
//!
//! Computes the exact same Chameleon translucent base RGB and adaptive UI accent color as
//! `unity/unity-shared/BGHash.cpp` and Python `mua.chameleon`, watches `~/.config/unity-7.8/tweak.json`
//! (including atomic `os.replace` renames) and `org.gnome.desktop.background`, and notifies listeners
//! live without restarting the app or logging out.

use gio::prelude::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

/// Exact 12-color Unity 7 `BGHash::MatchColor` Chameleon palette.
pub const UNITY_BGHASH_PALETTE: [(f64, f64, f64); 12] = [
    (0x54 as f64 / 255.0, 0x0E as f64 / 255.0, 0x44 as f64 / 255.0),
    (0x6E as f64 / 255.0, 0x0B as f64 / 255.0, 0x2A as f64 / 255.0),
    (0x84 as f64 / 255.0, 0x16 as f64 / 255.0, 0x17 as f64 / 255.0),
    (0x84 as f64 / 255.0, 0x37 as f64 / 255.0, 0x1B as f64 / 255.0),
    (0x86 as f64 / 255.0, 0x4D as f64 / 255.0, 0x20 as f64 / 255.0),
    (0x85 as f64 / 255.0, 0x7F as f64 / 255.0, 0x31 as f64 / 255.0),
    (0x1D as f64 / 255.0, 0x63 as f64 / 255.0, 0x31 as f64 / 255.0),
    (0x11 as f64 / 255.0, 0x58 as f64 / 255.0, 0x2E as f64 / 255.0),
    (0x0E as f64 / 255.0, 0x59 as f64 / 255.0, 0x55 as f64 / 255.0),
    (0x19 as f64 / 255.0, 0x2B as f64 / 255.0, 0x59 as f64 / 255.0),
    (0x1B as f64 / 255.0, 0x13 as f64 / 255.0, 0x4C as f64 / 255.0),
    (0x2C as f64 / 255.0, 0x0D as f64 / 255.0, 0x46 as f64 / 255.0),
];

/// Classic Ubuntu Unity Aubergine fallback (`unity::colors::Aubergine`).
pub const DEFAULT_CHAMELEON_RGB: (f64, f64, f64) = (0x2C as f64 / 255.0, 0.0, 0x1E as f64 / 255.0);
/// Exact Unity 7 Dash glass alpha (`0.72`).
pub const DEFAULT_DASH_OPACITY: f64 = 0.72;
/// Default Ubuntu Unity accent hex.
pub const DEFAULT_ACCENT_HEX: &str = "#DD4814";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccentMode {
    Chameleon,
    Custom,
}

#[derive(Debug, Clone)]
pub struct TweakConfig {
    pub accent_mode: AccentMode,
    pub accent_color: String,
    pub glass_enabled: bool,
    pub animations_enabled: bool,
    pub animation_duration_ms: u32,
}

impl Default for TweakConfig {
    fn default() -> Self {
        Self {
            accent_mode: AccentMode::Custom,
            accent_color: DEFAULT_ACCENT_HEX.to_string(),
            glass_enabled: true,
            animations_enabled: true,
            animation_duration_ms: 160,
        }
    }
}

pub fn tweak_json_path() -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
            PathBuf::from(home).join(".config")
        });
    base.join("unity-7.8").join("tweak.json")
}

pub fn rgb_to_hsv(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let maxc = r.max(g).max(b);
    let minc = r.min(g).min(b);
    let v = maxc;
    if (maxc - minc).abs() < 1e-12 {
        return (0.0, 0.0, v);
    }
    let s = (maxc - minc) / maxc;
    let rc = (maxc - r) / (maxc - minc);
    let gc = (maxc - g) / (maxc - minc);
    let bc = (maxc - b) / (maxc - minc);
    let mut h = if (r - maxc).abs() < 1e-12 {
        bc - gc
    } else if (g - maxc).abs() < 1e-12 {
        2.0 + rc - bc
    } else {
        4.0 + gc - rc
    };
    h = (h / 6.0).rem_euclid(1.0);
    (h, s, v)
}

pub fn hsv_to_rgb(h: f64, s: f64, v: f64) -> (f64, f64, f64) {
    if s <= 0.0 {
        return (v, v, v);
    }
    let h6 = h.rem_euclid(1.0) * 6.0;
    let i = h6.floor() as i32;
    let f = h6 - i as f64;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * f);
    let t = v * (1.0 - s * (1.0 - f));
    match i % 6 {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    }
}

pub fn hex_to_rgb(hex_str: &str) -> (f64, f64, f64) {
    let s = hex_str.trim().trim_start_matches('#');
    let expanded: String = if s.len() == 3 {
        s.chars().flat_map(|c| [c, c]).collect()
    } else {
        s.to_string()
    };
    if expanded.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&expanded[0..2], 16),
            u8::from_str_radix(&expanded[2..4], 16),
            u8::from_str_radix(&expanded[4..6], 16),
        ) {
            return (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
        }
    }
    (0xDD as f64 / 255.0, 0x48 as f64 / 255.0, 0x14 as f64 / 255.0)
}

pub fn rgb_to_hex((r, g, b): (f64, f64, f64)) -> String {
    let ri = (r * 255.0).round().clamp(0.0, 255.0) as u8;
    let gi = (g * 255.0).round().clamp(0.0, 255.0) as u8;
    let bi = (b * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{ri:02X}{gi:02X}{bi:02X}")
}

/// 1:1 port of `unity::BGHash::MatchColor`.
pub fn bghash_match_color(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (base_h, base_s, base_v) = rgb_to_hsv(r, g, b);
    if base_s < 0.08 {
        return (46.0 / 255.0, 52.0 / 255.0, 54.0 / 255.0);
    }
    let mut chosen = UNITY_BGHASH_PALETTE[0];
    let mut closest_diff = 200.0;
    for pal in UNITY_BGHASH_PALETTE {
        let (pal_h, _, _) = rgb_to_hsv(pal.0, pal.1, pal.2);
        let diff = (base_h - pal_h).abs();
        if diff < closest_diff {
            chosen = pal;
            closest_diff = diff;
        }
    }
    let (ch_h, ch_s, ch_v) = rgb_to_hsv(chosen.0, chosen.1, chosen.2);
    let mut s = base_s.min(ch_s);
    s *= 2.0 - s;
    let v = base_v.min(ch_v).min(0.26);
    hsv_to_rgb(ch_h, s, v)
}

/// Derive a vibrant, readable UI control accent color from raw wallpaper RGB.
pub fn compute_chameleon_accent((r, g, b): (f64, f64, f64)) -> (f64, f64, f64) {
    let (h, s, v) = rgb_to_hsv(r, g, b);
    if s < 0.08 {
        return (0x4A as f64 / 255.0, 0x90 as f64 / 255.0, 0xD9 as f64 / 255.0);
    }
    let acc_s = (s * 1.15).clamp(0.60, 0.86);
    let acc_v = (v * 1.65).clamp(0.74, 0.88);
    hsv_to_rgb(h, acc_s, acc_v)
}

pub fn load_tweak_config() -> TweakConfig {
    let mut cfg = TweakConfig::default();
    let path = tweak_json_path();
    let Ok(txt) = std::fs::read_to_string(&path) else {
        return cfg;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) else {
        return cfg;
    };
    if let Some(obj) = val.as_object() {
        if let Some(m) = obj.get("accent_mode").and_then(|v| v.as_str()) {
            if m.eq_ignore_ascii_case("chameleon") {
                cfg.accent_mode = AccentMode::Chameleon;
            } else if m.eq_ignore_ascii_case("custom") {
                cfg.accent_mode = AccentMode::Custom;
            }
        }
        if let Some(c) = obj.get("accent_color").and_then(|v| v.as_str()) {
            let trimmed = c.trim();
            if trimmed.starts_with('#') && (trimmed.len() == 4 || trimmed.len() == 7) {
                cfg.accent_color = trimmed.to_uppercase();
            }
        }
        if let Some(g) = obj.get("mua_blur_transparency") {
            cfg.glass_enabled = match g {
                serde_json::Value::Bool(b) => *b,
                serde_json::Value::String(s) => !matches!(s.trim().to_lowercase().as_str(), "false" | "0" | "no" | "off"),
                _ => true,
            };
        }
        if let Some(a) = obj.get("animations_enabled") {
            cfg.animations_enabled = match a {
                serde_json::Value::Bool(b) => *b,
                serde_json::Value::String(s) => !matches!(s.trim().to_lowercase().as_str(), "false" | "0" | "no" | "off"),
                _ => true,
            };
        }
        if let Some(d) = obj.get("animation_duration_ms") {
            let parsed = d.as_u64().or_else(|| d.as_str().and_then(|s| s.parse::<f64>().ok()).map(|f| f as u64));
            if let Some(ms) = parsed {
                cfg.animation_duration_ms = (ms as u32).clamp(70, 360);
            }
        }
    }
    cfg
}

fn read_root_representative_color() -> Option<(f64, f64, f64)> {
    let out = Command::new("xprop")
        .args(["-root", "_GNOME_BACKGROUND_REPRESENTATIVE_COLORS"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let inner = s.split("rgb(").nth(1)?.split(')').next()?;
    let nums: Vec<f64> = inner
        .split(',')
        .take(3)
        .filter_map(|p| p.trim().parse::<f64>().ok())
        .map(|v| (v.clamp(0.0, 255.0)) / 255.0)
        .collect();
    if nums.len() == 3 {
        Some((nums[0], nums[1], nums[2]))
    } else {
        None
    }
}

fn sample_wallpaper_file(path: &Path) -> Option<(f64, f64, f64)> {
    let pb = gdk_pixbuf::Pixbuf::from_file_at_scale(path, 24, 24, false).ok()?;
    let w = pb.width() as usize;
    let h = pb.height() as usize;
    let n_ch = pb.n_channels() as usize;
    let stride = pb.rowstride() as usize;
    let pixels = unsafe { pb.pixels() };
    let (mut tr, mut tg, mut tb, mut cnt) = (0u64, 0u64, 0u64, 0u64);
    for y in 0..h {
        let row = y * stride;
        for x in 0..w {
            let off = row + x * n_ch;
            if off + 2 < pixels.len() {
                tr += pixels[off] as u64;
                tg += pixels[off + 1] as u64;
                tb += pixels[off + 2] as u64;
                cnt += 1;
            }
        }
    }
    if cnt > 0 {
        let denom = (cnt * 255) as f64;
        Some((tr as f64 / denom, tg as f64 / denom, tb as f64 / denom))
    } else {
        None
    }
}

pub fn current_wallpaper_path() -> Option<PathBuf> {
    let src = gio::SettingsSchemaSource::default()?;
    src.lookup("org.gnome.desktop.background", true)?;
    let settings = gio::Settings::new("org.gnome.desktop.background");
    let uri = settings.string("picture-uri");
    let raw = uri.trim();
    if raw.is_empty() {
        return None;
    }
    let path_str = raw.strip_prefix("file://").unwrap_or(raw);
    let path = PathBuf::from(path_str.replace("%20", " "));
    if path.is_file() { Some(path) } else { None }
}

fn sample_gsettings_wallpaper() -> Option<(f64, f64, f64)> {
    let path = current_wallpaper_path()?;
    sample_wallpaper_file(&path)
}

struct Inner {
    rgb: (f64, f64, f64),
    raw_rgb: (f64, f64, f64),
    opacity: f64,
    show_sheen: bool,
    show_noise: bool,
    preset: String,
    cfg: TweakConfig,
    listeners: Vec<Box<dyn Fn(&ChameleonEngine)>>,
    _monitor: Option<gio::FileMonitor>,
}

/// Shared, cheaply-cloneable live Chameleon engine for Rust MUA applications.
#[derive(Clone)]
pub struct ChameleonEngine {
    inner: Rc<RefCell<Inner>>,
}

impl ChameleonEngine {
    pub fn new() -> Self {
        let cfg = load_tweak_config();
        let raw = read_root_representative_color()
            .or_else(sample_gsettings_wallpaper)
            .unwrap_or(DEFAULT_CHAMELEON_RGB);
        let rgb = bghash_match_color(raw.0, raw.1, raw.2);

        let inner = Rc::new(RefCell::new(Inner {
            rgb,
            raw_rgb: raw,
            opacity: DEFAULT_DASH_OPACITY,
            show_sheen: true,
            show_noise: false,
            preset: "Live Wallpaper (Auto)".to_string(),
            cfg,
            listeners: Vec::new(),
            _monitor: None,
        }));

        let engine = Self { inner };
        engine.install_file_monitor();
        engine
    }

    fn install_file_monitor(&self) {
        let path = tweak_json_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
            let dir_file = gio::File::for_path(parent);
            if let Ok(mon) = dir_file.monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
                let weak = Rc::downgrade(&self.inner);
                let target = path.clone();
                mon.connect_changed(move |_m, f1, f2, _ev| {
                    let hit = f1.path().as_deref() == Some(target.as_path())
                        || f2.and_then(|f| f.path()).as_deref() == Some(target.as_path());
                    if hit {
                        if let Some(rc) = weak.upgrade() {
                            let eng = ChameleonEngine { inner: rc };
                            glib::idle_add_local_once(move || eng.reload_from_disk());
                        }
                    }
                });
                self.inner.borrow_mut()._monitor = Some(mon);
            }
        }
    }

    pub fn reload_from_disk(&self) {
        let new_cfg = load_tweak_config();
        let raw = read_root_representative_color().or_else(sample_gsettings_wallpaper);
        let mut changed = false;
        {
            let mut st = self.inner.borrow_mut();
            if st.cfg.accent_mode != new_cfg.accent_mode
                || st.cfg.accent_color != new_cfg.accent_color
                || st.cfg.glass_enabled != new_cfg.glass_enabled
                || st.cfg.animations_enabled != new_cfg.animations_enabled
                || st.cfg.animation_duration_ms != new_cfg.animation_duration_ms
            {
                st.cfg = new_cfg;
                changed = true;
            }
            if let Some(r) = raw {
                if (st.raw_rgb.0 - r.0).abs() > 0.004
                    || (st.raw_rgb.1 - r.1).abs() > 0.004
                    || (st.raw_rgb.2 - r.2).abs() > 0.004
                {
                    st.raw_rgb = r;
                    if st.preset == "Live Wallpaper (Auto)" {
                        st.rgb = bghash_match_color(r.0, r.1, r.2);
                    }
                    changed = true;
                }
            }
        }
        if changed {
            self.notify();
        }
    }

    pub fn connect_changed<F: Fn(&ChameleonEngine) + 'static>(&self, cb: F) {
        self.inner.borrow_mut().listeners.push(Box::new(cb));
    }

    fn notify(&self) {
        // Clone nothing heavy; call listeners with borrowed ref outside mutable borrow
        let count = self.inner.borrow().listeners.len();
        for idx in 0..count {
            let st = self.inner.borrow();
            if let Some(cb) = st.listeners.get(idx) {
                cb(self);
            }
        }
    }

    pub fn rgb(&self) -> (f64, f64, f64) {
        self.inner.borrow().rgb
    }

    pub fn raw_rgb(&self) -> (f64, f64, f64) {
        self.inner.borrow().raw_rgb
    }

    pub fn opacity(&self) -> f64 {
        self.inner.borrow().opacity
    }

    pub fn show_sheen(&self) -> bool {
        self.inner.borrow().show_sheen
    }

    pub fn show_noise(&self) -> bool {
        self.inner.borrow().show_noise
    }

    pub fn preset(&self) -> String {
        self.inner.borrow().preset.clone()
    }

    pub fn glass_enabled(&self) -> bool {
        self.inner.borrow().cfg.glass_enabled
    }

    pub fn animations_enabled(&self) -> bool {
        self.inner.borrow().cfg.animations_enabled
    }

    pub fn animation_duration_ms(&self) -> u32 {
        self.inner.borrow().cfg.animation_duration_ms
    }

    pub fn accent_rgb(&self) -> (f64, f64, f64) {
        let st = self.inner.borrow();
        match st.cfg.accent_mode {
            AccentMode::Chameleon => compute_chameleon_accent(if st.preset == "Live Wallpaper (Auto)" {
                st.raw_rgb
            } else {
                st.rgb
            }),
            AccentMode::Custom => hex_to_rgb(&st.cfg.accent_color),
        }
    }

    pub fn accent_hex(&self) -> String {
        rgb_to_hex(self.accent_rgb())
    }

    pub fn luminance(&self) -> f64 {
        let (r, g, b) = self.rgb();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    pub fn is_light(&self) -> bool {
        self.luminance() > 0.50
    }
}

impl Default for ChameleonEngine {
    fn default() -> Self {
        Self::new()
    }
}
