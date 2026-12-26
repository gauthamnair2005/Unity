//! Real Unity 7.8 artwork loader, Host OS Logo resolver, GSettings favorites reader,
//! wallpaper chameleon tint engine, and Unity 7.8 multi-threaded scopes daemon client.

use cairo::{Format, ImageSurface};
use gdk_pixbuf::Pixbuf;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const PREFIX: &str = "/opt/unity-7.8";
pub const UNITY_ICONS: &str = "/opt/unity-7.8/share/unity/icons";
pub const AMBIANCE_BUTTONS: &str = "/usr/share/themes/Ambiance/metacity-1";
pub const PLACES_ICONS: &str = "/usr/share/icons/unity-icon-theme/places/svg";

#[allow(dead_code)]
#[derive(Clone)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub comment: String,
    pub icon_name: String,
    pub exec_cmd: String,
    pub bin_name: String,
    pub keywords: String,
}

#[derive(Clone)]
pub struct LauncherTile {
    pub kind: TileKind,
    pub name: String,
    pub exec_cmd: String,
    pub bin_name: String,
    pub icon: Option<ImageSurface>,
    pub color: (f64, f64, f64),
}

#[derive(Clone, PartialEq, Eq)]
pub enum TileKind {
    Bfb,
    App,
    Expo,
    Trash,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScopeItem {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub icon: String,
}

#[derive(Clone, Debug)]
pub struct DashSection {
    pub title: String,
    pub kind: String,
    pub items: Vec<ScopeItem>,
}

pub struct UnityAssets {
    // Real Unity 7.8 Launcher squircle layers
    pub sq_shadow: Option<ImageSurface>,
    pub sq_base: Option<ImageSurface>,
    pub sq_shine: Option<ImageSurface>,
    pub sq_edge: Option<ImageSurface>,
    pub sq_glow: Option<ImageSurface>,
    pub pip_running: Option<ImageSurface>,
    pub arrow_active: Option<ImageSurface>,

    // Real Unity 7.8 Dash layers
    pub dash_sheen: Option<ImageSurface>,
    pub search_magnify: Option<ImageSurface>,
    pub lens_icons: Vec<(String, String, Option<ImageSurface>)>,

    // Real Ambiance Metacity PNG window buttons
    pub btn_close_active: Option<ImageSurface>,
    pub btn_close_hover: Option<ImageSurface>,
    pub btn_close_inactive: Option<ImageSurface>,
    pub btn_min_active: Option<ImageSurface>,
    pub btn_min_hover: Option<ImageSurface>,
    pub btn_min_inactive: Option<ImageSurface>,
    pub btn_max_active: Option<ImageSurface>,
    pub btn_max_hover: Option<ImageSurface>,
    pub btn_max_inactive: Option<ImageSurface>,

    // Real Ambiance monochrome top-panel indicator icons
    pub ind_a11y: Option<ImageSurface>,
    pub ind_wifi: Option<ImageSurface>,
    pub ind_bt: Option<ImageSurface>,
    pub ind_bat: Option<ImageSurface>,
    pub ind_vol: Option<ImageSurface>,
    pub ind_session: Option<ImageSurface>,

    // Dynamic wallpaper & chameleon color
    pub wallpaper_path: String,
    pub wallpaper: Option<ImageSurface>,
    pub chameleon: (f64, f64, f64),

    // Launcher favorites & app index
    pub launcher_tiles: Vec<LauncherTile>,
    pub trash_tile: LauncherTile,
    pub apps_index: Vec<AppEntry>,
    pub icon_cache: HashMap<(String, i32), ImageSurface>,
}

/// Converts a GdkPixbuf (RGBA non-premultiplied) into a Cairo ARGB32 premultiplied ImageSurface.
pub fn pixbuf_to_surface(pb: &Pixbuf) -> Option<ImageSurface> {
    let w = pb.width();
    let h = pb.height();
    let n_ch = pb.n_channels() as usize;
    let src_stride = pb.rowstride() as usize;
    if w <= 0 || h <= 0 || (n_ch != 3 && n_ch != 4) {
        return None;
    }

    let mut surf = ImageSurface::create(Format::ARgb32, w, h).ok()?;
    let dst_stride = surf.stride() as usize;
    let src = unsafe { pb.pixels() };

    {
        let mut dst = surf.data().ok()?;
        for y in 0..(h as usize) {
            let srow = y * src_stride;
            let drow = y * dst_stride;
            for x in 0..(w as usize) {
                let si = srow + x * n_ch;
                let di = drow + x * 4;
                let r = src[si] as u32;
                let g = src[si + 1] as u32;
                let b = src[si + 2] as u32;
                let a = if n_ch == 4 { src[si + 3] as u32 } else { 255 };
                // Little-endian Cairo ARGB32 = [B, G, R, A] premultiplied
                let pr = ((r * a + 127) / 255) as u8;
                let pg = ((g * a + 127) / 255) as u8;
                let pb_v = ((b * a + 127) / 255) as u8;
                dst[di] = pb_v;
                dst[di + 1] = pg;
                dst[di + 2] = pr;
                dst[di + 3] = a as u8;
            }
        }
    }
    Some(surf)
}

pub fn load_file_surface(path: &str, w: i32, h: i32) -> Option<ImageSurface> {
    if path.is_empty() || !Path::new(path).is_file() {
        return None;
    }
    let pb = if w > 0 && h > 0 {
        Pixbuf::from_file_at_scale(path, w, h, true).ok()?
    } else {
        Pixbuf::from_file(path).ok()?
    };
    pixbuf_to_surface(&pb)
}

pub fn compute_pixbuf_avg_color(pb: &Pixbuf, fallback: (f64, f64, f64)) -> (f64, f64, f64) {
    let tiny = match pb.scale_simple(16, 16, gdk_pixbuf::InterpType::Bilinear) {
        Some(t) => t,
        None => return fallback,
    };
    let n_ch = tiny.n_channels() as usize;
    let stride = tiny.rowstride() as usize;
    let pixels = unsafe { tiny.pixels() };
    let (mut rs, mut gs, mut bs, mut cnt) = (0.0, 0.0, 0.0, 0.0);
    for y in 0..16 {
        let row = y * stride;
        for x in 0..16 {
            let i = row + x * n_ch;
            let a = if n_ch == 4 { pixels[i + 3] } else { 255 };
            if a < 80 {
                continue;
            }
            let (r, g, b) = (pixels[i] as u32, pixels[i + 1] as u32, pixels[i + 2] as u32);
            let sum = r + g + b;
            if sum < 40 || sum > 720 {
                continue;
            }
            rs += r as f64;
            gs += g as f64;
            bs += b as f64;
            cnt += 1.0;
        }
    }
    if cnt > 0.0 {
        (rs / (cnt * 255.0), gs / (cnt * 255.0), bs / (cnt * 255.0))
    } else {
        fallback
    }
}

/// Resolves a freedesktop icon name across Humanity / ubuntu-mono-dark / Yaru / hicolor / pixmaps.
pub fn resolve_icon_path(name: &str, prefer_panel: bool) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    if name.starts_with('/') && Path::new(name).is_file() {
        return Some(name.to_string());
    }

    let themes: &[&str] = if prefer_panel {
        &["ubuntu-mono-dark", "Humanity-Dark", "Yaru", "Adwaita", "hicolor"]
    } else {
        &["Humanity", "Yaru", "ubuntu-mono-dark", "Adwaita", "hicolor"]
    };
    let sizes: &[&str] = if prefer_panel {
        &["22", "24", "16", "scalable", "22x22", "24x24", "16x16"]
    } else {
        &["48", "64", "scalable", "48x48", "64x64", "128x128", "256x256", "32x32"]
    };
    let cats: &[&str] = &[
        "apps", "status", "places", "actions", "categories", "devices", "mimetypes", "panel",
    ];
    let exts: &[&str] = &["svg", "png"];

    let roots = [
        format!("{PREFIX}/share/icons"),
        "/usr/share/icons".to_string(),
    ];

    for root in &roots {
        for theme in themes {
            let tbase = Path::new(root).join(theme);
            if !tbase.is_dir() {
                continue;
            }
            for sz in sizes {
                for cat in cats {
                    // Both Humanity layout (<theme>/<cat>/<size>) and standard layout (<theme>/<size>/<cat>)
                    let dirs = [tbase.join(cat).join(sz), tbase.join(sz).join(cat)];
                    for dir in &dirs {
                        if !dir.is_dir() {
                            continue;
                        }
                        for ext in exts {
                            let cand = dir.join(format!("{name}.{ext}"));
                            if cand.is_file() {
                                return Some(cand.to_string_lossy().to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    for pix in ["/usr/share/pixmaps", "/opt/unity-7.8/share/unity/icons"] {
        for ext in exts {
            let cand = Path::new(pix).join(format!("{name}.{ext}"));
            if cand.is_file() {
                return Some(cand.to_string_lossy().to_string());
            }
        }
        let exact = Path::new(pix).join(name);
        if exact.is_file() {
            return Some(exact.to_string_lossy().to_string());
        }
    }
    None
}

pub fn load_themed_pixbuf(name: &str, size: i32, prefer_panel: bool) -> Option<Pixbuf> {
    if let Some(p) = resolve_icon_path(name, prefer_panel) {
        if let Ok(pb) = Pixbuf::from_file_at_scale(&p, size, size, true) {
            return Some(pb);
        }
    }
    if let Some(p) = resolve_icon_path("application-x-executable", prefer_panel) {
        return Pixbuf::from_file_at_scale(&p, size, size, true).ok();
    }
    None
}

pub fn resolve_host_os_logo_pixbuf(size: i32) -> Option<Pixbuf> {
    let mut cands: Vec<String> = Vec::new();
    if let Ok(content) = fs::read_to_string("/etc/os-release") {
        for line in content.lines() {
            if let Some(v) = line.strip_prefix("LOGO=") {
                let clean = v.trim().trim_matches('"').trim_matches('\'');
                if !clean.is_empty() {
                    cands.push(clean.to_string());
                }
            } else if let Some(v) = line.strip_prefix("ID=") {
                let clean = v.trim().trim_matches('"').trim_matches('\'').to_lowercase();
                if !clean.is_empty() {
                    cands.push(format!("distributor-logo-{clean}"));
                    cands.push(format!("{clean}-logo"));
                    cands.push(clean);
                }
            }
        }
    }
    cands.extend([
        "distributor-logo".to_string(),
        "start-here".to_string(),
        format!("{UNITY_ICONS}/launcher_bfb.png"),
    ]);

    for c in cands {
        if let Some(p) = resolve_icon_path(&c, false) {
            if let Ok(pb) = Pixbuf::from_file_at_scale(&p, size, size, true) {
                return Some(pb);
            }
        }
    }
    Pixbuf::from_file_at_scale(&format!("{UNITY_ICONS}/launcher_bfb.png"), size, size, true).ok()
}

pub fn read_gsettings_string(schema: &str, key: &str) -> String {
    Command::new("gsettings")
        .args(["get", schema, key])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().trim_matches('\'').to_string())
        .unwrap_or_default()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = u8::from_str_radix(&input[i + 1..i + 3], 16) {
                out.push(hex);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

pub fn read_wallpaper_path() -> String {
    let uri = read_gsettings_string("org.gnome.desktop.background", "picture-uri");
    let raw = uri.strip_prefix("file://").unwrap_or(&uri);
    percent_decode(raw)
}

pub fn parse_desktop_file(path: &Path) -> Option<AppEntry> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_main = false;
    let (mut name, mut comment, mut icon, mut exec_raw, mut keywords, mut dtype) = (
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
    );
    let mut hidden = false;
    for line in content.lines() {
        let l = line.trim();
        if l.starts_with('[') {
            in_main = l == "[Desktop Entry]";
            continue;
        }
        if !in_main || l.is_empty() || l.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = l.split_once('=') {
            match k.trim() {
                "Name" if name.is_empty() => name = v.trim().to_string(),
                "Comment" if comment.is_empty() => comment = v.trim().to_string(),
                "Icon" if icon.is_empty() => icon = v.trim().to_string(),
                "Exec" if exec_raw.is_empty() => exec_raw = v.trim().to_string(),
                "Keywords" if keywords.is_empty() => keywords = v.trim().to_string(),
                "Type" => dtype = v.trim().to_string(),
                "NoDisplay" | "Hidden" if v.trim().eq_ignore_ascii_case("true") => hidden = true,
                _ => {}
            }
        }
    }
    if hidden || dtype != "Application" || name.is_empty() || exec_raw.is_empty() {
        return None;
    }
    // Strip freedesktop field codes (%u, %U, %f, %F, etc.)
    let clean_exec: String = exec_raw
        .split_whitespace()
        .filter(|tok| !(tok.starts_with('%') && tok.len() == 2))
        .collect::<Vec<_>>()
        .join(" ");
    let bin_name = clean_exec
        .split_whitespace()
        .next()
        .and_then(|p| Path::new(p).file_name())
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let id = path.file_name()?.to_string_lossy().to_string();
    let kw = format!("{} {} {}", name, comment, keywords).to_lowercase();
    Some(AppEntry {
        id,
        name,
        comment,
        icon_name: if icon.is_empty() { "application-x-executable".to_string() } else { icon },
        exec_cmd: clean_exec,
        bin_name,
        keywords: kw,
    })
}

fn find_desktop_file(id: &str) -> Option<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        PathBuf::from(format!("{PREFIX}/share/applications")),
        PathBuf::from(format!("{home}/.local/share/applications")),
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/var/lib/snapd/desktop/applications"),
    ];
    for d in dirs {
        let p = d.join(id);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn load_all_apps() -> Vec<AppEntry> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let home = std::env::var("HOME").unwrap_or_default();
    let dirs = [
        format!("{PREFIX}/share/applications"),
        format!("{home}/.local/share/applications"),
        "/usr/share/applications".to_string(),
    ];
    for dir in dirs {
        if let Ok(rd) = fs::read_dir(&dir) {
            let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                    continue;
                }
                let base = match p.file_name() {
                    Some(b) => b.to_string_lossy().to_string(),
                    None => continue,
                };
                if seen.contains(&base) {
                    continue;
                }
                if let Some(app) = parse_desktop_file(&p) {
                    seen.insert(base);
                    out.push(app);
                }
            }
        }
    }
    out
}

pub fn load_launcher_tiles() -> (Vec<LauncherTile>, LauncherTile) {
    let mut tiles = Vec::new();

    // 1. Dynamic Host OS Logo BFB tile at top (classic Unity 7 orange/chameleon squircle)
    let bfb_pb = resolve_host_os_logo_pixbuf(38);
    let bfb_surf = bfb_pb.as_ref().and_then(pixbuf_to_surface);
    tiles.push(LauncherTile {
        kind: TileKind::Bfb,
        name: "Search your computer".to_string(),
        exec_cmd: String::new(),
        bin_name: String::new(),
        icon: bfb_surf,
        color: (0.86, 0.30, 0.11),
    });

    // 2. Read user's ACTUAL GSettings Unity Launcher favorites!
    let raw_favs = read_gsettings_string("com.canonical.Unity.Launcher", "favorites");
    let mut fav_ids: Vec<String> = Vec::new();
    for part in raw_favs.trim_matches(&['[', ']'][..]).split(',') {
        let s = part.trim().trim_matches('\'').trim_matches('"');
        if !s.is_empty() {
            fav_ids.push(s.to_string());
        }
    }

    let mut seen = HashSet::new();
    for entry in fav_ids {
        if let Some(raw_id) = entry.strip_prefix("application://") {
            let did = match raw_id {
                "nemo.desktop" | "org.gnome.Nemo.desktop" | "org.gnome.Nautilus.desktop" => "unity-files.desktop",
                other => other,
            };
            if !seen.insert(did.to_string()) {
                continue;
            }
            if let Some(fp) = find_desktop_file(did) {
                if let Some(app) = parse_desktop_file(&fp) {
                    let pb = load_themed_pixbuf(&app.icon_name, 40, false);
                    let color = pb
                        .as_ref()
                        .map(|p| compute_pixbuf_avg_color(p, (0.45, 0.25, 0.35)))
                        .unwrap_or((0.45, 0.25, 0.35));
                    let surf = pb.as_ref().and_then(pixbuf_to_surface);
                    tiles.push(LauncherTile {
                        kind: TileKind::App,
                        name: app.name,
                        exec_cmd: app.exec_cmd,
                        bin_name: app.bin_name,
                        icon: surf,
                        color,
                    });
                }
            }
        } else if entry == "unity://expo-icon" {
            let pb = load_themed_pixbuf("workspace-switcher-top-left", 40, false);
            let surf = pb.as_ref().and_then(pixbuf_to_surface);
            tiles.push(LauncherTile {
                kind: TileKind::Expo,
                name: "Workspace Switcher".to_string(),
                exec_cmd: String::new(),
                bin_name: String::new(),
                icon: surf,
                color: (0.40, 0.28, 0.42),
            });
        }
    }

    if tiles.len() <= 1 {
        for did in [
            "unity-files.desktop",
            "firefox.desktop",
            "org.gnome.Terminal.desktop",
            "unity-clock.desktop",
            "unity-calculator.desktop",
            "unity-control-center.desktop",
            "unity-tweak-tool.desktop",
        ] {
            if let Some(fp) = find_desktop_file(did) {
                if let Some(app) = parse_desktop_file(&fp) {
                    let pb = load_themed_pixbuf(&app.icon_name, 40, false);
                    let color = pb
                        .as_ref()
                        .map(|p| compute_pixbuf_avg_color(p, (0.45, 0.25, 0.35)))
                        .unwrap_or((0.45, 0.25, 0.35));
                    let surf = pb.as_ref().and_then(pixbuf_to_surface);
                    tiles.push(LauncherTile {
                        kind: TileKind::App,
                        name: app.name,
                        exec_cmd: app.exec_cmd,
                        bin_name: app.bin_name,
                        icon: surf,
                        color,
                    });
                }
            }
        }
    }

    // 3. Trash tile pinned at bottom
    let trash_pb = load_themed_pixbuf("user-trash", 40, false);
    let trash_tile = LauncherTile {
        kind: TileKind::Trash,
        name: "Trash".to_string(),
        exec_cmd: format!("{PREFIX}/bin/unity-files --trash"),
        bin_name: String::new(),
        icon: trash_pb.as_ref().and_then(pixbuf_to_surface),
        color: (0.36, 0.36, 0.38),
    };

    (tiles, trash_tile)
}

impl UnityAssets {
    pub fn load() -> Self {
        let lens_specs = [
            ("home", "Home", format!("{UNITY_ICONS}/lens-nav-home.svg")),
            ("applications", "Applications", format!("{UNITY_ICONS}/lens-nav-app.svg")),
            ("files", "Files", format!("{UNITY_ICONS}/lens-nav-file.svg")),
            ("knowledge", "Wikipedia", format!("{PLACES_ICONS}/service-wikipedia.svg")),
            ("photos", "Photos", format!("{UNITY_ICONS}/lens-nav-photo.svg")),
            ("news", "News", format!("{PLACES_ICONS}/group-news.svg")),
            ("chat", "AI Chat", format!("{UNITY_ICONS}/lens-nav-people.svg")),
            ("weather", "Weather", format!("{PLACES_ICONS}/service-openweathermap.svg")),
            ("video", "Videos", format!("{UNITY_ICONS}/lens-nav-video.svg")),
            ("music", "Music", format!("{UNITY_ICONS}/lens-nav-music.svg")),
            ("amazon", "Shopping", format!("{PLACES_ICONS}/service-amazon.svg")),
            ("books", "Books", format!("{PLACES_ICONS}/group-books.svg")),
            ("recipes", "Recipes", format!("{PLACES_ICONS}/group-recipes.svg")),
        ];
        let lens_icons = lens_specs
            .into_iter()
            .map(|(id, lbl, p)| (id.to_string(), lbl.to_string(), load_file_surface(&p, 22, 22)))
            .collect();

        let wp_path = read_wallpaper_path();
        let (wallpaper, chameleon) = Self::load_wallpaper_and_chameleon(&wp_path);
        let (launcher_tiles, trash_tile) = load_launcher_tiles();
        let apps_index = load_all_apps();

        Self {
            sq_shadow: load_file_surface(&format!("{UNITY_ICONS}/squircle_shadow_62.png"), 62, 62),
            sq_base: load_file_surface(&format!("{UNITY_ICONS}/squircle_base_54.png"), 54, 54),
            sq_shine: load_file_surface(&format!("{UNITY_ICONS}/squircle_shine_54.png"), 54, 54),
            sq_edge: load_file_surface(&format!("{UNITY_ICONS}/squircle_edge_54.png"), 54, 54),
            sq_glow: load_file_surface(&format!("{UNITY_ICONS}/squircle_glow_62.png"), 62, 62),
            pip_running: load_file_surface(&format!("{UNITY_ICONS}/launcher_pip_ltr_19.svg"), 7, 16),
            arrow_active: load_file_surface(&format!("{UNITY_ICONS}/launcher_arrow_ltr_19.svg"), 7, 16),

            dash_sheen: load_file_surface(&format!("{UNITY_ICONS}/dash_sheen.png"), 0, 0),
            search_magnify: load_file_surface(&format!("{UNITY_ICONS}/search_magnify.svg"), 22, 22),
            lens_icons,

            btn_close_active: load_file_surface(&format!("{AMBIANCE_BUTTONS}/close_focused_normal.png"), 19, 19),
            btn_close_hover: load_file_surface(&format!("{AMBIANCE_BUTTONS}/close_focused_prelight.png"), 19, 19),
            btn_close_inactive: load_file_surface(&format!("{AMBIANCE_BUTTONS}/close_unfocused.png"), 19, 19),
            btn_min_active: load_file_surface(&format!("{AMBIANCE_BUTTONS}/minimize_focused_normal.png"), 19, 19),
            btn_min_hover: load_file_surface(&format!("{AMBIANCE_BUTTONS}/minimize_focused_prelight.png"), 19, 19),
            btn_min_inactive: load_file_surface(&format!("{AMBIANCE_BUTTONS}/minimize_unfocused.png"), 19, 19),
            btn_max_active: load_file_surface(&format!("{AMBIANCE_BUTTONS}/maximize_focused_normal.png"), 19, 19),
            btn_max_hover: load_file_surface(&format!("{AMBIANCE_BUTTONS}/maximize_focused_prelight.png"), 19, 19),
            btn_max_inactive: load_file_surface(&format!("{AMBIANCE_BUTTONS}/maximize_unfocused.png"), 19, 19),

            ind_a11y: load_themed_pixbuf("preferences-desktop-accessibility-symbolic", 16, true).as_ref().and_then(pixbuf_to_surface),
            ind_wifi: load_themed_pixbuf("network-wireless-signal-excellent-symbolic", 16, true).as_ref().and_then(pixbuf_to_surface),
            ind_bt: load_themed_pixbuf("bluetooth-active-symbolic", 16, true).as_ref().and_then(pixbuf_to_surface),
            ind_bat: load_themed_pixbuf("unity-battery-full-symbolic", 16, true)
                .or_else(|| load_themed_pixbuf("unity-battery-good-symbolic", 16, true))
                .or_else(|| load_themed_pixbuf("battery-good-symbolic", 16, true))
                .as_ref()
                .and_then(pixbuf_to_surface),
            ind_vol: load_themed_pixbuf("audio-volume-high-panel", 16, true)
                .or_else(|| load_themed_pixbuf("audio-volume-high-symbolic", 16, true))
                .as_ref()
                .and_then(pixbuf_to_surface),
            ind_session: load_themed_pixbuf("system-devices-panel", 16, true)
                .or_else(|| load_themed_pixbuf("system-shutdown-symbolic", 16, true))
                .as_ref()
                .and_then(pixbuf_to_surface),

            wallpaper_path: wp_path,
            wallpaper,
            chameleon,
            launcher_tiles,
            trash_tile,
            apps_index,
            icon_cache: HashMap::new(),
        }
    }

    fn load_wallpaper_and_chameleon(path: &str) -> (Option<ImageSurface>, (f64, f64, f64)) {
        if !path.is_empty() && Path::new(path).is_file() {
            if let Ok(pb) = Pixbuf::from_file(path) {
                let (r, g, b) = compute_pixbuf_avg_color(&pb, (0.38, 0.08, 0.34));
                let cham = (r * 0.50 + 0.04, g * 0.44 + 0.02, b * 0.52 + 0.05);
                return (pixbuf_to_surface(&pb), cham);
            }
        }
        (None, (0.38, 0.06, 0.33))
    }

    pub fn reload_wallpaper_if_changed(&mut self) -> bool {
        let next = read_wallpaper_path();
        if next != self.wallpaper_path {
            self.wallpaper_path = next.clone();
            let (wp, cham) = Self::load_wallpaper_and_chameleon(&next);
            self.wallpaper = wp;
            self.chameleon = cham;
            return true;
        }
        false
    }

    pub fn get_icon(&mut self, name: &str, size: i32) -> Option<&ImageSurface> {
        let key = (name.to_string(), size);
        if !self.icon_cache.contains_key(&key) {
            if let Some(pb) = load_themed_pixbuf(name, size, false) {
                if let Some(s) = pixbuf_to_surface(&pb) {
                    self.icon_cache.insert(key.clone(), s);
                }
            }
        }
        self.icon_cache.get(&key)
    }
}

/// Queries the persistent Unity 7.8 multi-threaded scopes daemon over Unix socket.
pub fn query_scope_daemon(payload: &serde_json::Value) -> serde_json::Value {
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    let sock_path = format!("{runtime}/unity-78-scopes.sock");
    let Ok(mut stream) = UnixStream::connect(&sock_path) else {
        return serde_json::json!({});
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(2500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(800)));
    if writeln!(stream, "{}", payload).is_err() {
        return serde_json::json!({});
    }
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    if reader.read_line(&mut line).is_ok() {
        serde_json::from_str(&line).unwrap_or_else(|_| serde_json::json!({}))
    } else {
        serde_json::json!({})
    }
}

pub fn search_local_files(query: &str, limit: usize) -> Vec<ScopeItem> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let mut hits = Vec::new();
    for sub in ["Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos"] {
        let root = Path::new(&home).join(sub);
        let Ok(rd) = fs::read_dir(&root) else { continue };
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            if name.to_lowercase().contains(&q) {
                let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                hits.push(ScopeItem {
                    title: name,
                    subtitle: root.to_string_lossy().to_string(),
                    comment: String::new(),
                    uri: format!("file://{}", entry.path().to_string_lossy()),
                    icon: if is_dir { "folder".to_string() } else { "text-x-generic".to_string() },
                });
                if hits.len() >= limit {
                    return hits;
                }
            }
        }
    }
    hits
}

pub fn spawn_detached(cmd: &str) {
    if cmd.trim().is_empty() {
        return;
    }
    let _ = Command::new("sh").arg("-c").arg(cmd).spawn();
}

pub fn running_comm_set() -> HashSet<String> {
    let mut set = HashSet::new();
    if let Ok(rd) = fs::read_dir("/proc") {
        for e in rd.flatten() {
            if !e.file_name().to_string_lossy().chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            if let Ok(comm) = fs::read_to_string(e.path().join("comm")) {
                set.insert(comm.trim().to_lowercase());
            }
        }
    }
    set
}

pub fn read_backlight() -> Option<(PathBuf, i32, i32)> {
    let rd = fs::read_dir("/sys/class/backlight").ok()?;
    for entry in rd.flatten() {
        let p = entry.path();
        let cur = fs::read_to_string(p.join("brightness")).ok()?.trim().parse::<i32>().ok()?;
        let mx = fs::read_to_string(p.join("max_brightness")).ok()?.trim().parse::<i32>().ok()?;
        if mx > 0 {
            return Some((p, ((cur as f64 / mx as f64) * 100.0).round() as i32, mx));
        }
    }
    None
}

pub fn set_backlight_pct(pct: i32) {
    let pct = pct.clamp(5, 100);
    if let Some((dir, _, mx)) = read_backlight() {
        let val = ((mx as f64 * pct as f64) / 100.0).round().max(1.0) as i32;
        if fs::write(dir.join("brightness"), val.to_string()).is_ok() {
            return;
        }
    }
    let _ = Command::new("brightnessctl").args(["set", &format!("{pct}%")]).spawn();
}

pub fn read_battery() -> Option<(i32, String)> {
    let rd = fs::read_dir("/sys/class/power_supply").ok()?;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.starts_with("BAT") {
            continue;
        }
        let cap = fs::read_to_string(e.path().join("capacity")).ok()?.trim().parse::<i32>().ok()?;
        let st = fs::read_to_string(e.path().join("status")).unwrap_or_else(|_| "Unknown".to_string());
        return Some((cap, st.trim().to_string()));
    }
    None
}

pub fn read_volume_pct() -> i32 {
    Command::new("pactl")
        .args(["get-sink-volume", "@DEFAULT_SINK@"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            s.split('%').next().and_then(|pre| {
                pre.split_whitespace().last()?.parse::<i32>().ok()
            })
        })
        .unwrap_or(70)
        .clamp(0, 120)
}

pub fn set_volume_pct(pct: i32) {
    let _ = Command::new("pactl")
        .args(["set-sink-volume", "@DEFAULT_SINK@", &format!("{}%", pct.clamp(0, 120))])
        .spawn();
}
