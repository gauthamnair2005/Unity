//! `mua-sdk` — Unified Modern Unity App (MUA) Rust Core SDK & Runtime.
//!
//! Single crate entry point for every Unity 7.8 native Rust app:
//! - `mua_chameleon`: live wallpaper BGHash + Chameleon accent engine
//! - `mua_theme`: GPU + 3-pass Gaussian-blurred frosted glass painter + canonical `mua.css` hot-reload
//! - `mua_wayland`: pure-Wayland & X11 glass hints + runtime detection
//! - `mua_widgets`: `MuaApplication`, `MuaWindow`, `MuaGlassCard`, `MuaLensBar`, `MuaSearchBar`,
//!   `MuaTile`, `MuaDashButton`, `MuaMenuItem`, right-click context menu helpers
//! - Universal Linux runtime helpers (`spawn_detached`, `cmd_output`, `config_dir`, `format_bytes`, `open_uri`, `curl_get`)

pub use cairo;
pub use gdk;
pub use gdk_pixbuf;
pub use gio;
pub use glib;
pub use gtk;
pub use mua_chameleon;
pub use mua_theme;
pub use mua_wayland;
pub use mua_widgets;
pub use pango;
pub use serde_json;

use gtk::prelude::*;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub mod prelude {
    pub use crate::{
        build_context_menu, cmd_output, config_dir, curl_get, format_bytes, home_dir, open_uri,
        read_json, spawn_detached, write_json,
    };
    pub use cairo;
    pub use gdk;
    pub use gdk::prelude::*;
    pub use gdk_pixbuf;
    pub use gio;
    pub use glib;
    pub use gtk;
    pub use gtk::prelude::*;
    pub use mua_chameleon::{
        bghash_match_color, compute_chameleon_accent, current_wallpaper_path, hex_to_rgb,
        rgb_to_hex, AccentMode, ChameleonEngine, TweakConfig,
    };
    pub use mua_theme::{
        gaussian_blur_bgra_3pass, install_mua_css, paint_mua_glass, reload_mua_css,
        rounded_rect_path, update_mua_accent_css,
    };
    pub use mua_wayland::{apply_mua_glass_hint, apply_mua_glass_hint_window, DisplayBackend};
    pub use mua_widgets::{
        load_icon_widget, mua_search_bar, mua_section_header, mua_slider_row, mua_switch_row,
        mua_tile, show_mua_dialog, MuaApplication, MuaDashButton, MuaGlassCard, MuaLensBar,
        MuaMenuItem, MuaWindow,
    };
    pub use pango;
    pub use serde_json;
}

pub fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("/tmp"))
}

pub fn config_dir(app_sub: &str) -> PathBuf {
    let base = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".config"));
    let dir = base.join("unity-7.8").join(app_sub);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn read_json(path: &Path) -> Option<serde_json::Value> {
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn write_json(path: &Path, val: &serde_json::Value) -> std::io::Result<()> {
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_string_pretty(val).unwrap_or_else(|_| "{}".into());
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

pub fn cmd_output(prog: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(prog).args(args).output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        None
    }
}

pub fn spawn_detached(cmd: &str) {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return;
    }
    let _ = Command::new("/bin/sh")
        .arg("-c")
        .arg(trimmed)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn open_uri(uri: &str) {
    let _ = Command::new("xdg-open")
        .arg(uri)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn curl_get(url: &str, timeout_secs: u32) -> Option<String> {
    let t = timeout_secs.max(2).to_string();
    cmd_output(
        "curl",
        &[
            "-fsSL",
            "--max-time",
            &t,
            "-A",
            "Unity-7.8-MUA/1.0",
            url,
        ],
    )
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut val = bytes as f64;
    let mut idx = 0usize;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

/// Builds a styled MUA right-click `gtk::Menu` from `(label, callback)` entries (`None` = separator).
pub fn build_context_menu(items: Vec<Option<(String, Box<dyn Fn()>)>>) -> gtk::Menu {
    let menu = gtk::Menu::new();
    for entry in items {
        match entry {
            None => {
                let sep = gtk::SeparatorMenuItem::new();
                menu.append(&sep);
            }
            Some((label, cb)) => {
                let mi = gtk::MenuItem::with_label(&label);
                mi.connect_activate(move |_| cb());
                menu.append(&mi);
            }
        }
    }
    menu.show_all();
    menu
}
