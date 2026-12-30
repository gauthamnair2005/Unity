//! Unite (Unity 7.8 Pure Wayland) Assets, Full XDG/Snap/Flatpak App Index,
//! Live Chameleon Accent & Shell Preferences, Control Center / MPRIS2 / Telemetry State,
//! and Pure-Wayland Environment App Spawner.

use cairo::{Format, ImageSurface};
use gdk_pixbuf::Pixbuf;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

pub const PREFIX: &str = "/opt/unity-7.8";
pub const UNITY_ICONS: &str = "/opt/unity-7.8/share/unity/icons";
pub const AMBIANCE_BUTTONS: &str = "/usr/share/themes/Ambiance/metacity-1";
pub const PLACES_ICONS: &str = "/usr/share/icons/unity-icon-theme/places/svg";

#[allow(dead_code)]
#[derive(Clone, Debug)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub generic_name: String,
    pub comment: String,
    pub icon_name: String,
    pub exec_cmd: String,
    pub bin_name: String,
    pub keywords: String,
    pub categories: String,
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
    #[serde(default, alias = "summary")]
    pub comment: String,
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub stream_uri: String,
    #[serde(default)]
    pub icon: String,
}

#[derive(Clone, Debug)]
pub struct DashSection {
    pub title: String,
    pub kind: String,
    pub items: Vec<ScopeItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LauncherPos {
    Left,
    Bottom,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelPos {
    Top,
    Bottom,
}

#[derive(Clone, Debug)]
pub struct ShellPrefs {
    pub launcher_pos: LauncherPos,
    pub launcher_dock_mode: bool,
    pub launcher_glass_tiles: bool,
    pub panel_pos: PanelPos,
    pub show_panel_weather: bool,
    pub accent_rgb: (f64, f64, f64),
    pub accent_mode_chameleon: bool,
}

impl Default for ShellPrefs {
    fn default() -> Self {
        Self {
            launcher_pos: LauncherPos::Left,
            launcher_dock_mode: false,
            launcher_glass_tiles: false,
            panel_pos: PanelPos::Top,
            show_panel_weather: true,
            accent_rgb: (0xDD as f64 / 255.0, 0x48 as f64 / 255.0, 0x14 as f64 / 255.0),
            accent_mode_chameleon: false,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct WeatherInfo {
    pub temp_text: String,
    pub condition: String,
    pub location: String,
    pub glyph: String,
}

#[derive(Clone, Debug, Default)]
pub struct SystemTelemetry {
    pub cpu_pct: f64,
    pub ram_pct: f64,
    pub ram_used_gb: f64,
    pub ram_total_gb: f64,
    pub bat_pct: Option<i32>,
    pub bat_status: String,
    pub prev_cpu_total: u64,
    pub prev_cpu_idle: u64,
}

#[derive(Clone, Debug)]
pub struct MediaNowPlaying {
    pub player: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub art_path: String,
}

#[derive(Clone, Debug)]
pub struct WifiNetwork {
    pub ssid: String,
    pub signal: i32,
    pub secured: bool,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct BtDevice {
    pub mac: String,
    pub name: String,
    pub connected: bool,
}

#[derive(Clone, Debug)]
pub struct AudioSink {
    pub name: String,
    pub desc: String,
    pub active: bool,
}

#[derive(Clone, Debug)]
pub struct NotifEntry {
    pub app: String,
    pub summary: String,
    #[allow(dead_code)]
    pub body: String,
    pub time: String,
}

#[derive(Clone, Debug)]
pub struct ControlCenterState {
    pub wifi_on: bool,
    pub wifi_ssid: String,
    pub wifi_networks: Vec<WifiNetwork>,
    pub bt_on: bool,
    pub bt_label: String,
    pub bt_devices: Vec<BtDevice>,
    pub audio_sinks: Vec<AudioSink>,
    pub dnd_on: bool,
    pub power_profile: String,
    pub fn_lock: bool,
    pub volume_pct: i32,
    pub volume_muted: bool,
    pub brightness_pct: i32,
    pub media: Option<MediaNowPlaying>,
    pub notifications: Vec<NotifEntry>,
}

impl Default for ControlCenterState {
    fn default() -> Self {
        Self {
            wifi_on: true,
            wifi_ssid: "Connected".to_string(),
            wifi_networks: Vec::new(),
            bt_on: false,
            bt_label: "Off".to_string(),
            bt_devices: Vec::new(),
            audio_sinks: Vec::new(),
            dnd_on: false,
            power_profile: "Balanced".to_string(),
            fn_lock: false,
            volume_pct: 65,
            volume_muted: false,
            brightness_pct: 80,
            media: None,
            notifications: Vec::new(),
        }
    }
}

pub struct UnityAssets {
    // Unity 7.8 Launcher squircle layers
    pub sq_shadow: Option<ImageSurface>,
    pub sq_base: Option<ImageSurface>,
    pub sq_shine: Option<ImageSurface>,
    pub sq_edge: Option<ImageSurface>,
    pub sq_glow: Option<ImageSurface>,

    // Unity 7.8 Dash layers & authentic Dash SVG window controls
    pub dash_sheen: Option<ImageSurface>,
    pub search_magnify: Option<ImageSurface>,
    pub dash_btn_close: Option<ImageSurface>,
    pub dash_btn_min: Option<ImageSurface>,
    pub dash_btn_max: Option<ImageSurface>,
    pub dash_btn_unmax: Option<ImageSurface>,
    pub lens_icons: Vec<(String, String, Option<ImageSurface>)>,

    // Ambiance fallback window buttons (for SSD apps)
    pub btn_close_active: Option<ImageSurface>,
    #[allow(dead_code)]
    pub btn_close_hover: Option<ImageSurface>,
    #[allow(dead_code)]
    pub btn_close_inactive: Option<ImageSurface>,
    pub btn_min_active: Option<ImageSurface>,
    #[allow(dead_code)]
    pub btn_min_hover: Option<ImageSurface>,
    #[allow(dead_code)]
    pub btn_min_inactive: Option<ImageSurface>,
    pub btn_max_active: Option<ImageSurface>,
    #[allow(dead_code)]
    pub btn_max_hover: Option<ImageSurface>,
    #[allow(dead_code)]
    pub btn_max_inactive: Option<ImageSurface>,

    // Panel monochrome indicator icons
    pub ind_wifi: Option<ImageSurface>,
    pub ind_bt: Option<ImageSurface>,
    pub ind_bat: Option<ImageSurface>,
    pub ind_vol: Option<ImageSurface>,

    // Dynamic wallpaper, real 3-pass Gaussian blurred backdrop, chameleon color, live shell preferences
    pub wallpaper_path: String,
    pub wallpaper: Option<ImageSurface>,
    pub blurred_wallpaper: Option<ImageSurface>,
    pub blurred_wp_size: (i32, i32),
    pub raw_wallpaper_rgb: (f64, f64, f64),
    pub chameleon: (f64, f64, f64),
    pub prefs: ShellPrefs,
    pub weather: Option<WeatherInfo>,
    pub telemetry: SystemTelemetry,
    pub cc: ControlCenterState,
    pub host_os_title: String,

    // Launcher favorites & full app index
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

/// Resolves a freedesktop icon name prioritizing Unity-Mono-Flat / ubuntu-mono-dark / Humanity / Yaru / hicolor.
pub fn resolve_icon_path(name: &str, prefer_panel: bool) -> Option<String> {
    if name.is_empty() {
        return None;
    }
    if name.starts_with('/') && Path::new(name).is_file() {
        return Some(name.to_string());
    }

    let themes: &[&str] = if prefer_panel {
        &["ubuntu-mono-dark", "Unity-Mono-Flat", "Humanity-Dark", "Yaru", "Adwaita", "hicolor"]
    } else {
        &["Unity-Mono-Flat", "Humanity", "Yaru", "ubuntu-mono-dark", "Adwaita", "hicolor"]
    };
    let sizes: &[&str] = if prefer_panel {
        &["22", "24", "16", "scalable", "22x22", "24x24", "16x16"]
    } else {
        &["scalable", "48", "64", "48x48", "64x64", "128x128", "256x256", "32x32"]
    };
    let cats: &[&str] = &[
        "apps", "status", "places", "actions", "categories", "devices", "mimetypes", "panel",
    ];
    let exts: &[&str] = &["svg", "png"];

    let home = std::env::var("HOME").unwrap_or_default();
    let roots = [
        format!("{PREFIX}/share/icons"),
        format!("{home}/.local/share/icons"),
        "/usr/share/icons".to_string(),
        "/var/lib/flatpak/exports/share/icons".to_string(),
    ];

    for root in &roots {
        for theme in themes {
            let tbase = Path::new(root).join(theme);
            if !tbase.is_dir() {
                continue;
            }
            for sz in sizes {
                for cat in cats {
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

fn clean_desktop_exec(exec_raw: &str, terminal: bool) -> (String, String) {
    // Remove freedesktop field codes (%u, %U, %f, %F, %i, %c, %k, %d, %D, %n, %N, %v, %m)
    let mut out_tokens: Vec<String> = Vec::new();
    for tok in exec_raw.split_whitespace() {
        let stripped = tok.trim_matches('"').trim_matches('\'');
        if stripped.starts_with('%') && stripped.len() == 2 {
            continue;
        }
        out_tokens.push(tok.to_string());
    }
    let joined = out_tokens.join(" ");
    let bin_name = out_tokens
        .iter()
        .find(|t| !t.contains('=') && *t != "env")
        .and_then(|p| Path::new(p.trim_matches('"').trim_matches('\'')).file_name())
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let final_cmd = if terminal && !joined.is_empty() {
        format!("{PREFIX}/bin/unity-terminal -e {joined}")
    } else {
        joined
    };
    (final_cmd, bin_name)
}

pub fn parse_desktop_file(path: &Path) -> Option<AppEntry> {
    let content = fs::read_to_string(path).ok()?;
    let mut in_main = false;
    let (
        mut name,
        mut generic_name,
        mut comment,
        mut icon,
        mut exec_raw,
        mut keywords,
        mut categories,
        mut dtype,
    ) = (
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
        String::new(),
    );
    let mut hidden = false;
    let mut terminal = false;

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
                "GenericName" if generic_name.is_empty() => generic_name = v.trim().to_string(),
                "Comment" if comment.is_empty() => comment = v.trim().to_string(),
                "Icon" if icon.is_empty() => icon = v.trim().to_string(),
                "Exec" if exec_raw.is_empty() => exec_raw = v.trim().to_string(),
                "Keywords" if keywords.is_empty() => keywords = v.trim().to_string(),
                "Categories" if categories.is_empty() => categories = v.trim().to_string(),
                "Type" => dtype = v.trim().to_string(),
                "Terminal" if v.trim().eq_ignore_ascii_case("true") => terminal = true,
                "NoDisplay" | "Hidden" if v.trim().eq_ignore_ascii_case("true") => hidden = true,
                _ => {}
            }
        }
    }
    if hidden || dtype != "Application" || name.is_empty() || exec_raw.is_empty() {
        return None;
    }
    let (clean_exec, bin_name) = clean_desktop_exec(&exec_raw, terminal);
    let id = path.file_name()?.to_string_lossy().to_string();
    let kw = format!("{} {} {} {} {} {}", name, generic_name, comment, keywords, categories, bin_name)
        .to_lowercase();
    Some(AppEntry {
        id,
        name,
        generic_name,
        comment,
        icon_name: if icon.is_empty() {
            "application-x-executable".to_string()
        } else {
            icon
        },
        exec_cmd: clean_exec,
        bin_name,
        keywords: kw,
        categories,
    })
}

fn app_search_dirs() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    vec![
        PathBuf::from(format!("{PREFIX}/share/applications")),
        PathBuf::from(format!("{home}/.local/share/applications")),
        PathBuf::from("/usr/local/share/applications"),
        PathBuf::from("/usr/share/applications"),
        PathBuf::from("/var/lib/snapd/desktop/applications"),
        PathBuf::from("/var/lib/flatpak/exports/share/applications"),
        PathBuf::from(format!("{home}/.local/share/flatpak/exports/share/applications")),
    ]
}

fn find_desktop_file(id: &str) -> Option<PathBuf> {
    for d in app_search_dirs() {
        let p = d.join(id);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

pub fn load_all_apps() -> Vec<AppEntry> {
    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    let mut seen_names = HashSet::new();
    for dir in app_search_dirs() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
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
            if seen_ids.contains(&base) {
                continue;
            }
            if let Some(app) = parse_desktop_file(&p) {
                let norm_name = app.name.to_lowercase();
                if seen_names.contains(&norm_name) {
                    continue;
                }
                seen_ids.insert(base);
                seen_names.insert(norm_name);
                out.push(app);
            }
        }
    }
    // Sort alphabetically so browsing ALL apps is intuitive and predictable
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

pub fn load_launcher_tiles() -> (Vec<LauncherTile>, LauncherTile) {
    let mut tiles = Vec::new();

    // 1. Dynamic Host OS Logo BFB tile at top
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

    // 2. Read user's ACTUAL GSettings Unity Launcher favorites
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
                "org.gnome.Terminal.desktop" | "gnome-terminal.desktop" => "unity-terminal.desktop",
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
            "unity-terminal.desktop",
            "unity-software.desktop",
            "unity-clock.desktop",
            "unity-calculator.desktop",
            "unity-control-center.desktop",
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
            .map(|(id, lbl, p)| (id.to_string(), lbl.to_string(), load_file_surface(&p, 20, 20)))
            .collect();

        let wp_path = read_wallpaper_path();
        let (wallpaper, raw_rgb, chameleon) = Self::load_wallpaper_and_chameleon(&wp_path);
        let prefs = read_shell_prefs(raw_rgb);
        let weather = read_weather_cache();
        let mut telemetry = SystemTelemetry::default();
        telemetry.refresh();
        let mut cc = ControlCenterState::default();
        cc.refresh_fast();
        let host_os_title = read_host_os_desktop_title();
        let (launcher_tiles, trash_tile) = load_launcher_tiles();
        let apps_index = load_all_apps();

        Self {
            sq_shadow: load_file_surface(&format!("{UNITY_ICONS}/squircle_shadow_62.png"), 62, 62),
            sq_base: load_file_surface(&format!("{UNITY_ICONS}/squircle_base_54.png"), 54, 54),
            sq_shine: load_file_surface(&format!("{UNITY_ICONS}/squircle_shine_54.png"), 54, 54),
            sq_edge: load_file_surface(&format!("{UNITY_ICONS}/squircle_edge_54.png"), 54, 54),
            sq_glow: load_file_surface(&format!("{UNITY_ICONS}/squircle_glow_62.png"), 62, 62),

            dash_sheen: load_file_surface(&format!("{UNITY_ICONS}/dash_sheen.png"), 0, 0),
            search_magnify: load_file_surface(&format!("{UNITY_ICONS}/search_magnify.svg"), 20, 20),
            dash_btn_close: load_file_surface(&format!("{UNITY_ICONS}/close_dash.svg"), 19, 19),
            dash_btn_min: load_file_surface(&format!("{UNITY_ICONS}/minimize_dash.svg"), 19, 19),
            dash_btn_max: load_file_surface(&format!("{UNITY_ICONS}/maximize_dash.svg"), 19, 19),
            dash_btn_unmax: load_file_surface(&format!("{UNITY_ICONS}/unmaximize_dash.svg"), 19, 19),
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

            ind_wifi: load_themed_pixbuf("network-wireless-signal-excellent-symbolic", 15, true).as_ref().and_then(pixbuf_to_surface),
            ind_bt: load_themed_pixbuf("bluetooth-active-symbolic", 15, true).as_ref().and_then(pixbuf_to_surface),
            ind_bat: load_themed_pixbuf("unity-battery-full-symbolic", 15, true)
                .or_else(|| load_themed_pixbuf("battery-good-symbolic", 15, true))
                .as_ref()
                .and_then(pixbuf_to_surface),
            ind_vol: load_themed_pixbuf("audio-volume-high-symbolic", 15, true)
                .or_else(|| load_themed_pixbuf("audio-volume-high-panel", 15, true))
                .as_ref()
                .and_then(pixbuf_to_surface),

            wallpaper_path: wp_path,
            wallpaper,
            blurred_wallpaper: None,
            blurred_wp_size: (0, 0),
            raw_wallpaper_rgb: raw_rgb,
            chameleon,
            prefs,
            weather,
            telemetry,
            cc,
            host_os_title,
            launcher_tiles,
            trash_tile,
            apps_index,
            icon_cache: HashMap::new(),
        }
    }

    fn load_wallpaper_and_chameleon(path: &str) -> (Option<ImageSurface>, (f64, f64, f64), (f64, f64, f64)) {
        if !path.is_empty() && Path::new(path).is_file() {
            if let Ok(pb) = Pixbuf::from_file(path) {
                let raw = compute_pixbuf_avg_color(&pb, (0.38, 0.08, 0.34));
                let cham = bghash_match_color(raw.0, raw.1, raw.2);
                return (pixbuf_to_surface(&pb), raw, cham);
            }
        }
        let raw = (0.38, 0.08, 0.34);
        (None, raw, (0x2C as f64 / 255.0, 0.0, 0x1E as f64 / 255.0))
    }

    pub fn reload_wallpaper_if_changed(&mut self) -> bool {
        let next = read_wallpaper_path();
        if next != self.wallpaper_path {
            self.wallpaper_path = next.clone();
            let (wp, raw, cham) = Self::load_wallpaper_and_chameleon(&next);
            self.wallpaper = wp;
            self.blurred_wallpaper = None;
            self.blurred_wp_size = (0, 0);
            self.raw_wallpaper_rgb = raw;
            self.chameleon = cham;
            self.prefs = read_shell_prefs(self.raw_wallpaper_rgb);
            return true;
        }
        false
    }

    /// Ensures a cached real 3-pass separable Gaussian blur (σ ≈ 20px) of the scaled desktop
    /// wallpaper exists for `(w, h)` so Dash, Control Center, Notification Center, HUD, Panel,
    /// Launcher, Global Menus, and Context Menus get authentic frosted Gaussian backdrop blur!
    pub fn ensure_blurred_wallpaper(&mut self, w: i32, h: i32) {
        if self.blurred_wallpaper.is_some() && self.blurred_wp_size == (w, h) {
            return;
        }
        let bw = (w / 2).max(64);
        let bh = (h / 2).max(64);
        let Ok(mut small) = ImageSurface::create(Format::ARgb32, bw, bh) else {
            return;
        };
        {
            let Ok(cr) = cairo::Context::new(&small) else { return };
            let grad = cairo::LinearGradient::new(0.0, 0.0, bw as f64, bh as f64);
            grad.add_color_stop_rgb(0.0, 0.34, 0.05, 0.24);
            grad.add_color_stop_rgb(1.0, 0.16, 0.03, 0.14);
            let _ = cr.set_source(&grad);
            let _ = cr.paint();

            if let Some(ref wp) = self.wallpaper {
                let pw = wp.width() as f64;
                let ph = wp.height() as f64;
                if pw > 0.0 && ph > 0.0 {
                    let scale = (bw as f64 / pw).max(bh as f64 / ph);
                    let dw = pw * scale;
                    let dh = ph * scale;
                    let ox = (bw as f64 - dw) / 2.0;
                    let oy = (bh as f64 - dh) / 2.0;
                    let _ = cr.save();
                    cr.translate(ox, oy);
                    cr.scale(scale, scale);
                    let _ = cr.set_source_surface(wp, 0.0, 0.0);
                    let _ = cr.paint();
                    let _ = cr.restore();
                }
            }
        }
        small.flush();
        let stride = small.stride() as usize;
        let Ok(data) = small.data() else { return };
        let mut buf = data.to_vec();
        drop(data);

        // True 3-pass separable box blur (equivalent to smooth σ ≈ 20px Gaussian blur at full res)
        gaussian_blur_bgra_3pass(&mut buf, bw as usize, bh as usize, stride, 12);

        let Ok(blurred_small) = ImageSurface::create_for_data(buf, Format::ARgb32, bw, bh, stride as i32) else {
            return;
        };
        let Ok(full) = ImageSurface::create(Format::ARgb32, w, h) else {
            return;
        };
        if let Ok(cr) = cairo::Context::new(&full) {
            cr.scale(w as f64 / bw as f64, h as f64 / bh as f64);
            let _ = cr.set_source_surface(&blurred_small, 0.0, 0.0);
            cr.source().set_filter(cairo::Filter::Bilinear);
            let _ = cr.paint();
        }
        self.blurred_wallpaper = Some(full);
        self.blurred_wp_size = (w, h);
    }

    pub fn reload_launcher_tiles(&mut self) {
        let (tiles, trash) = load_launcher_tiles();
        self.launcher_tiles = tiles;
        self.trash_tile = trash;
    }

    pub fn reload_live_state(&mut self) {
        self.prefs = read_shell_prefs(self.raw_wallpaper_rgb);
        self.weather = read_weather_cache();
        self.telemetry.refresh();
        self.cc.refresh_fast();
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

    pub fn get_file_image(&mut self, path: &str, size: i32) -> Option<&ImageSurface> {
        if path.is_empty() || !Path::new(path).is_file() {
            return None;
        }
        let key = (format!("file:{path}"), size);
        if !self.icon_cache.contains_key(&key) {
            if let Some(s) = load_file_surface(path, size, size) {
                self.icon_cache.insert(key.clone(), s);
            }
        }
        self.icon_cache.get(&key)
    }

    pub fn get_icon_or_file(&mut self, name_or_path: &str, size: i32) -> Option<&ImageSurface> {
        if name_or_path.starts_with('/') && Path::new(name_or_path).is_file() {
            self.get_file_image(name_or_path, size)
        } else {
            self.get_icon(name_or_path, size)
        }
    }
}

/// High-speed O(1)/pixel 3-pass separable Gaussian blur on ARGB32/BGRA pixel buffers.
pub fn gaussian_blur_bgra_3pass(buf: &mut [u8], w: usize, h: usize, stride: usize, radius: usize) {
    if w < 2 || h < 2 || radius == 0 {
        return;
    }
    let mut tmp = vec![0u8; buf.len()];
    let div = (radius * 2 + 1) as u32;
    for _pass in 0..3 {
        // Horizontal pass: buf -> tmp
        for y in 0..h {
            let row = y * stride;
            let mut sb = 0u32;
            let mut sg = 0u32;
            let mut sr = 0u32;
            let mut sa = 0u32;
            for k in 0..=radius {
                let x = k.min(w - 1);
                let p = row + x * 4;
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

                let x_rem = x.saturating_sub(radius);
                let x_add = (x + radius + 1).min(w - 1);
                let pr = row + x_rem * 4;
                let pa = row + x_add * 4;
                sb = sb + buf[pa] as u32 - buf[pr] as u32;
                sg = sg + buf[pa + 1] as u32 - buf[pr + 1] as u32;
                sr = sr + buf[pa + 2] as u32 - buf[pr + 2] as u32;
                sa = sa + buf[pa + 3] as u32 - buf[pr + 3] as u32;
            }
        }
        // Vertical pass: tmp -> buf
        for x in 0..w {
            let col = x * 4;
            let mut sb = 0u32;
            let mut sg = 0u32;
            let mut sr = 0u32;
            let mut sa = 0u32;
            for k in 0..=radius {
                let y = k.min(h - 1);
                let p = y * stride + col;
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

                let y_rem = y.saturating_sub(radius);
                let y_add = (y + radius + 1).min(h - 1);
                let pr = y_rem * stride + col;
                let pa = y_add * stride + col;
                sb = sb + tmp[pa] as u32 - tmp[pr] as u32;
                sg = sg + tmp[pa + 1] as u32 - tmp[pr + 1] as u32;
                sr = sr + tmp[pa + 2] as u32 - tmp[pr + 2] as u32;
                sa = sa + tmp[pa + 3] as u32 - tmp[pr + 3] as u32;
            }
        }
    }
}

/// Queries the persistent Unity 7.8 multi-threaded scopes daemon over Unix socket.
pub fn query_scope_daemon(payload: &serde_json::Value) -> serde_json::Value {
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    let sock_path = format!("{runtime}/unity-78-scopes.sock");
    let Ok(mut stream) = UnixStream::connect(&sock_path) else {
        return serde_json::json!([]);
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(5500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1000)));
    if writeln!(stream, "{}", payload).is_err() {
        return serde_json::json!([]);
    }
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    if reader.read_line(&mut line).is_ok() {
        serde_json::from_str(&line).unwrap_or_else(|_| serde_json::json!([]))
    } else {
        serde_json::json!([])
    }
}

/// Resolves a remote scope icon URL (http/https) into a local cached thumbnail or provider SVG.
pub fn resolve_scope_icon(kind: &str, raw_icon: &str) -> String {
    let ic = raw_icon.trim();
    if ic.starts_with("http://") || ic.starts_with("https://") {
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
        let cache_dir = format!("{runtime}/unity-78-thumbs");
        let _ = fs::create_dir_all(&cache_dir);
        // Deterministic FNV-1a 64-bit hash for URL filename
        let mut h: u64 = 0xcbf29ce484222325;
        for b in ic.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        let dst = format!("{cache_dir}/{h:016x}.img");
        if Path::new(&dst).is_file() {
            return dst;
        }
        let ok = Command::new("curl")
            .args([
                "-fsSL",
                "--max-time",
                "2",
                "--max-filesize",
                "2097152",
                "-A",
                "Mozilla/5.0 Unity-7.8",
                "-o",
                &dst,
                ic,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok && Path::new(&dst).metadata().map(|m| m.len() > 64).unwrap_or(false) {
            return dst;
        }
        let _ = fs::remove_file(&dst);
    } else if !ic.is_empty() {
        return ic.to_string();
    }
    let fallback = match kind {
        "knowledge" => format!("{UNITY_ICONS}/provider-wikipedia.svg"),
        "news" => format!("{UNITY_ICONS}/provider-news.svg"),
        "chat" => format!("{UNITY_ICONS}/provider-chat.svg"),
        "amazon" => format!("{UNITY_ICONS}/provider-amazon.svg"),
        "books" => format!("{UNITY_ICONS}/provider-books.svg"),
        "recipes" => format!("{UNITY_ICONS}/provider-recipes.svg"),
        "video" => format!("{UNITY_ICONS}/provider-video.svg"),
        "music" => format!("{UNITY_ICONS}/provider-music.svg"),
        "photos" => format!("{UNITY_ICONS}/provider-photos.svg"),
        "weather" => format!("{UNITY_ICONS}/provider-weather.svg"),
        _ => "applications-internet".to_string(),
    };
    if Path::new(&fallback).is_file() {
        fallback
    } else {
        "applications-internet".to_string()
    }
}

pub fn search_local_files(query: &str, limit: usize) -> Vec<ScopeItem> {
    let q = query.trim().to_lowercase();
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
            if q.is_empty() || name.to_lowercase().contains(&q) {
                let is_dir = entry.file_type().map(|t| t.is_dir()).unwrap_or(false);
                hits.push(ScopeItem {
                    title: name,
                    subtitle: sub.to_string(),
                    comment: root.to_string_lossy().to_string(),
                    uri: format!("file://{}", entry.path().to_string_lossy()),
                    stream_uri: String::new(),
                    icon: if is_dir {
                        "folder".to_string()
                    } else {
                        "text-x-generic".to_string()
                    },
                });
                if hits.len() >= limit {
                    return hits;
                }
            }
        }
    }
    hits
}

/// Spawns a desktop application detached inside Unite's pure-Wayland environment.
pub fn spawn_detached(cmd: &str) {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return;
    }
    let mut c = Command::new("/bin/sh");
    c.arg("-c")
        .arg(trimmed)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    // Guarantee pure-Wayland + MUA glass environment for every launched app
    if let Ok(wd) = std::env::var("WAYLAND_DISPLAY") {
        c.env("WAYLAND_DISPLAY", wd);
    }
    c.env("XDG_SESSION_TYPE", "wayland")
        .env("GDK_BACKEND", "wayland,x11")
        .env("QT_QPA_PLATFORM", "wayland;xcb")
        .env("MOZ_ENABLE_WAYLAND", "1")
        .env("ELECTRON_OZONE_PLATFORM_HINT", "wayland")
        .env("GTK_MODULES", "appmenu-gtk-module")
        .env("UBUNTU_MENUPROXY", "1")
        .env("MUA_SOFTWARE_GLASS", "1")
        .env("UNITY_78_WAYLAND", "1")
        .env("UNITY_78_UNITE", "1");

    let cur_path = std::env::var("PATH").unwrap_or_else(|_| "/usr/bin:/bin".to_string());
    if !cur_path.contains("/opt/unity-7.8/bin") {
        c.env("PATH", format!("{PREFIX}/bin:{cur_path}"));
    }
    if std::env::var("UNITY_78_WAYLAND_HOSTED").is_err() {
        c.env_remove("DISPLAY").env_remove("XAUTHORITY");
    }
    let _ = c.spawn();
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

pub fn read_volume_state() -> (i32, bool) {
    if let Ok(out) = Command::new("wpctl")
        .args(["get-volume", "@DEFAULT_AUDIO_SINK@"])
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            let muted = s.contains("[MUTED]");
            if let Some(rest) = s.split("Volume:").nth(1) {
                if let Some(tok) = rest.split_whitespace().next() {
                    if let Ok(v) = tok.parse::<f64>() {
                        return ((v * 100.0).round().clamp(0.0, 120.0) as i32, muted);
                    }
                }
            }
        }
    }
    let pct = Command::new("pactl")
        .args(["get-sink-volume", "@DEFAULT_SINK@"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.split('%').next()?.split_whitespace().last()?.parse::<i32>().ok())
        .unwrap_or(65)
        .clamp(0, 120);
    (pct, false)
}

pub fn set_volume_pct(pct: i32) {
    let p = pct.clamp(0, 100);
    if Command::new("wpctl")
        .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{p}%")])
        .spawn()
        .is_err()
    {
        let _ = Command::new("pactl")
            .args(["set-sink-volume", "@DEFAULT_SINK@", &format!("{p}%")])
            .spawn();
    }
}

pub fn toggle_volume_mute() {
    if Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
        .spawn()
        .is_err()
    {
        let _ = Command::new("pactl")
            .args(["set-sink-mute", "@DEFAULT_SINK@", "toggle"])
            .spawn();
    }
}

impl ControlCenterState {
    pub fn refresh_fast(&mut self) {
        let home = std::env::var("HOME").unwrap_or_default();
        self.dnd_on = fs::read_to_string(format!("{home}/.config/unity-7.8/dnd"))
            .map(|s| s.trim() == "1" || s.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        self.fn_lock = fs::read_to_string(format!("{home}/.config/unity-7.8/fn-lock"))
            .map(|s| s.trim() == "1" || s.trim().eq_ignore_ascii_case("true"))
            .unwrap_or(false);

        let (vp, vm) = read_volume_state();
        self.volume_pct = vp;
        self.volume_muted = vm;
        if let Some((_, bp, _)) = read_backlight() {
            self.brightness_pct = bp;
        }

        // Fast Wi-Fi check via nmcli
        if let Ok(out) = Command::new("nmcli")
            .args(["-t", "-f", "ACTIVE,SSID", "dev", "wifi"])
            .output()
        {
            if out.status.success() {
                let txt = String::from_utf8_lossy(&out.stdout);
                let active_ssid = txt
                    .lines()
                    .find_map(|l| l.strip_prefix("yes:"))
                    .map(|s| s.trim().to_string());
                if let Some(ssid) = active_ssid {
                    self.wifi_on = true;
                    self.wifi_ssid = if ssid.is_empty() { "Connected".to_string() } else { ssid };
                } else if let Ok(r) = Command::new("nmcli").args(["radio", "wifi"]).output() {
                    let s = String::from_utf8_lossy(&r.stdout);
                    self.wifi_on = s.trim().eq_ignore_ascii_case("enabled");
                    self.wifi_ssid = if self.wifi_on { "Not connected".into() } else { "Off".into() };
                }
            }
        }

        // Fast Bluetooth rfkill check
        if let Ok(rd) = fs::read_dir("/sys/class/rfkill") {
            for e in rd.flatten() {
                if fs::read_to_string(e.path().join("type")).map(|s| s.trim() == "bluetooth").unwrap_or(false) {
                    let soft = fs::read_to_string(e.path().join("soft")).unwrap_or_default();
                    self.bt_on = soft.trim() == "0";
                    self.bt_label = if self.bt_on { "On".into() } else { "Off".into() };
                    break;
                }
            }
        }

        // Power profile
        if let Ok(out) = Command::new("powerprofilesctl").arg("get").output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                self.power_profile = match s.as_str() {
                    "performance" => "Performance".into(),
                    "power-saver" => "Power Saver".into(),
                    _ => "Balanced".into(),
                };
            }
        }

        // Live MPRIS2 Now Playing via playerctl (if active)
        self.media = read_mpris_now_playing();
    }
}

pub fn scan_wifi_networks() -> Vec<WifiNetwork> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let Ok(res) = Command::new("nmcli")
        .args(["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "dev", "wifi", "list"])
        .output()
    else {
        return out;
    };
    if !res.status.success() {
        return out;
    }
    let txt = String::from_utf8_lossy(&res.stdout);
    for line in txt.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() < 4 {
            continue;
        }
        let active = parts[0].trim() == "*";
        let ssid = parts[1].trim().to_string();
        if ssid.is_empty() || !seen.insert(ssid.clone()) {
            continue;
        }
        let signal = parts[2].trim().parse::<i32>().unwrap_or(50);
        let sec = parts[3].trim();
        let secured = !sec.is_empty() && sec != "--";
        out.push(WifiNetwork {
            ssid,
            signal,
            secured,
            active,
        });
    }
    out.sort_by(|a, b| b.active.cmp(&a.active).then_with(|| b.signal.cmp(&a.signal)));
    out.truncate(12);
    out
}

pub fn scan_bt_devices() -> Vec<BtDevice> {
    let mut out = Vec::new();
    let Ok(res) = Command::new("bluetoothctl").args(["devices"]).output() else {
        return out;
    };
    if !res.status.success() {
        return out;
    }
    let txt = String::from_utf8_lossy(&res.stdout);
    for line in txt.lines() {
        let Some(rest) = line.strip_prefix("Device ") else { continue };
        let mut parts = rest.splitn(2, ' ');
        let Some(mac) = parts.next() else { continue };
        let name = parts.next().unwrap_or(mac).trim().to_string();
        let connected = Command::new("bluetoothctl")
            .args(["info", mac])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).contains("Connected: yes"))
            .unwrap_or(false);
        out.push(BtDevice {
            mac: mac.to_string(),
            name,
            connected,
        });
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.cmp(&b.name)));
    out.truncate(10);
    out
}

pub fn scan_audio_sinks() -> Vec<AudioSink> {
    let mut out = Vec::new();
    let def_sink = Command::new("pactl")
        .arg("get-default-sink")
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let Ok(res) = Command::new("pactl").args(["list", "sinks"]).output() else {
        return out;
    };
    if !res.status.success() {
        return out;
    }
    let txt = String::from_utf8_lossy(&res.stdout);
    let mut cur_name = String::new();
    let mut cur_desc = String::new();
    for line in txt.lines() {
        let l = line.trim();
        if l.starts_with("Sink #") {
            if !cur_name.is_empty() {
                let active = cur_name == def_sink;
                out.push(AudioSink {
                    name: cur_name.clone(),
                    desc: if cur_desc.is_empty() { cur_name.clone() } else { cur_desc.clone() },
                    active,
                });
            }
            cur_name.clear();
            cur_desc.clear();
        } else if let Some(v) = l.strip_prefix("Name:") {
            cur_name = v.trim().to_string();
        } else if let Some(v) = l.strip_prefix("Description:") {
            cur_desc = v.trim().to_string();
        }
    }
    if !cur_name.is_empty() {
        let active = cur_name == def_sink;
        out.push(AudioSink {
            name: cur_name.clone(),
            desc: if cur_desc.is_empty() { cur_name } else { cur_desc },
            active,
        });
    }
    out.truncate(8);
    out
}

fn read_mpris_now_playing() -> Option<MediaNowPlaying> {
    let out = Command::new("playerctl")
        .args(["metadata", "--format", "{{playerName}}\t{{status}}\t{{title}}\t{{artist}}\t{{mpris:artUrl}}"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let line = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if line.is_empty() {
        return None;
    }
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() < 4 {
        return None;
    }
    let title = parts[2].trim();
    if title.is_empty() {
        return None;
    }
    let art_raw = parts.get(4).copied().unwrap_or("").trim();
    let art_path = art_raw
        .strip_prefix("file://")
        .map(percent_decode)
        .unwrap_or_default();
    Some(MediaNowPlaying {
        player: parts[0].trim().to_string(),
        playing: parts[1].trim().eq_ignore_ascii_case("playing"),
        title: title.to_string(),
        artist: parts[3].trim().to_string(),
        art_path,
    })
}

const UNITY_BGHASH_PALETTE: [(f64, f64, f64); 12] = [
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

fn rgb_to_hsv(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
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

fn hsv_to_rgb(h: f64, s: f64, v: f64) -> (f64, f64, f64) {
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

/// Exact 1:1 port of Unity 7 `BGHash::MatchColor` so Unite matches C++ Unity 7.8 Chameleon colors!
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

fn parse_hex_rgb(hex: &str) -> Option<(f64, f64, f64)> {
    let s = hex.trim().trim_start_matches('#');
    let exp: String = if s.len() == 3 {
        s.chars().flat_map(|c| [c, c]).collect()
    } else {
        s.to_string()
    };
    if exp.len() == 6 {
        let r = u8::from_str_radix(&exp[0..2], 16).ok()?;
        let g = u8::from_str_radix(&exp[2..4], 16).ok()?;
        let b = u8::from_str_radix(&exp[4..6], 16).ok()?;
        return Some((r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0));
    }
    None
}

pub fn compute_chameleon_accent((r, g, b): (f64, f64, f64)) -> (f64, f64, f64) {
    let (h, s, v) = rgb_to_hsv(r, g, b);
    if s < 0.08 {
        return (0x4A as f64 / 255.0, 0x90 as f64 / 255.0, 0xD9 as f64 / 255.0);
    }
    let acc_s = (s * 1.15).clamp(0.60, 0.86);
    let acc_v = (v * 1.65).clamp(0.74, 0.88);
    hsv_to_rgb(h, acc_s, acc_v)
}

pub fn read_host_os_desktop_title() -> String {
    if let Ok(txt) = fs::read_to_string("/etc/os-release") {
        for line in txt.lines() {
            if let Some(v) = line.strip_prefix("NAME=") {
                let clean = v.trim().trim_matches('"').trim_matches('\'');
                if !clean.is_empty() {
                    return format!("{clean} Desktop");
                }
            }
        }
    }
    "Unity 7.8 Desktop".to_string()
}

pub fn read_shell_prefs(raw_wp_rgb: (f64, f64, f64)) -> ShellPrefs {
    let mut p = ShellPrefs::default();

    let home = std::env::var("HOME").unwrap_or_default();
    let cfg_path = format!("{home}/.config/unity-7.8/tweak.json");
    if let Ok(raw) = fs::read_to_string(&cfg_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(obj) = val.as_object() {
                if let Some(m) = obj.get("accent_mode").and_then(|v| v.as_str()) {
                    if m.eq_ignore_ascii_case("chameleon") {
                        p.accent_mode_chameleon = true;
                        p.accent_rgb = compute_chameleon_accent(raw_wp_rgb);
                    }
                }
                if !p.accent_mode_chameleon {
                    if let Some(c) = obj.get("accent_color").and_then(|v| v.as_str()) {
                        if let Some(rgb) = parse_hex_rgb(c) {
                            p.accent_rgb = rgb;
                        }
                    }
                }
                if let Some(v) = obj.get("launcher_glass_tiles").and_then(|v| v.as_bool()) {
                    p.launcher_glass_tiles = v;
                }
                if let Some(v) = obj.get("launcher_dock_mode").and_then(|v| v.as_bool()) {
                    p.launcher_dock_mode = v;
                }
                if let Some(v) = obj.get("panel_weather_enabled").and_then(|v| v.as_bool()) {
                    p.show_panel_weather = v;
                }
                if let Some(v) = obj.get("launcher_position").and_then(|v| v.as_str()) {
                    match v.to_lowercase().as_str() {
                        "bottom" => p.launcher_pos = LauncherPos::Bottom,
                        "right" => p.launcher_pos = LauncherPos::Right,
                        _ => p.launcher_pos = LauncherPos::Left,
                    }
                }
                if let Some(v) = obj.get("panel_position").and_then(|v| v.as_str()) {
                    if v.eq_ignore_ascii_case("bottom") {
                        p.panel_pos = PanelPos::Bottom;
                    }
                }
            }
        }
    }

    let lpos = read_gsettings_string("com.canonical.Unity.Launcher", "launcher-position");
    match lpos.to_lowercase().as_str() {
        "bottom" => p.launcher_pos = LauncherPos::Bottom,
        "right" => p.launcher_pos = LauncherPos::Right,
        "left" => p.launcher_pos = LauncherPos::Left,
        _ => {}
    }
    let dock = read_gsettings_string("com.canonical.Unity.Launcher", "launcher-dock-mode");
    if dock == "true" {
        p.launcher_dock_mode = true;
    } else if dock == "false" {
        p.launcher_dock_mode = false;
    }
    let ppos = read_gsettings_string("com.canonical.Unity.Panel", "panel-position");
    if ppos.eq_ignore_ascii_case("bottom") {
        p.panel_pos = PanelPos::Bottom;
    } else if ppos.eq_ignore_ascii_case("top") {
        p.panel_pos = PanelPos::Top;
    }

    p
}

pub fn read_weather_cache() -> Option<WeatherInfo> {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = format!("{home}/.cache/unity-7.8/weather-cache.json");
    let raw = fs::read_to_string(&path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let temp = val
        .get("temp_c")
        .or_else(|| val.get("temperature"))
        .and_then(|v| v.as_f64())
        .map(|t| format!("{}°C", t.round() as i32))
        .or_else(|| val.get("temp_str").and_then(|v| v.as_str()).map(|s| s.to_string()))?;
    let cond = val
        .get("condition")
        .or_else(|| val.get("description"))
        .and_then(|v| v.as_str())
        .unwrap_or("Clear")
        .to_string();
    let loc = val
        .get("location")
        .or_else(|| val.get("city"))
        .and_then(|v| v.as_str())
        .unwrap_or("Local")
        .to_string();
    let lc = cond.to_lowercase();
    let glyph = if lc.contains("rain") || lc.contains("drizzle") {
        "🌧"
    } else if lc.contains("storm") || lc.contains("thunder") {
        "⛈"
    } else if lc.contains("snow") {
        "❄"
    } else if lc.contains("cloud") || lc.contains("overcast") {
        "☁"
    } else if lc.contains("fog") || lc.contains("mist") {
        "🌫"
    } else {
        "☀"
    }
    .to_string();
    Some(WeatherInfo {
        temp_text: temp,
        condition: cond,
        location: loc,
        glyph,
    })
}

impl SystemTelemetry {
    pub fn refresh(&mut self) {
        if let Ok(stat) = fs::read_to_string("/proc/stat") {
            if let Some(first) = stat.lines().next() {
                let nums: Vec<u64> = first
                    .split_whitespace()
                    .skip(1)
                    .filter_map(|s| s.parse::<u64>().ok())
                    .collect();
                if nums.len() >= 4 {
                    let idle = nums[3] + nums.get(4).copied().unwrap_or(0);
                    let total: u64 = nums.iter().sum();
                    if self.prev_cpu_total > 0 && total > self.prev_cpu_total {
                        let dt = (total - self.prev_cpu_total) as f64;
                        let di = idle.saturating_sub(self.prev_cpu_idle) as f64;
                        self.cpu_pct = ((1.0 - di / dt) * 100.0).clamp(0.0, 100.0);
                    }
                    self.prev_cpu_total = total;
                    self.prev_cpu_idle = idle;
                }
            }
        }
        if let Ok(mem) = fs::read_to_string("/proc/meminfo") {
            let (mut total_kb, mut avail_kb) = (0u64, 0u64);
            for line in mem.lines() {
                if let Some(rest) = line.strip_prefix("MemTotal:") {
                    total_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                    avail_kb = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0);
                }
            }
            if total_kb > 0 {
                let used_kb = total_kb.saturating_sub(avail_kb);
                self.ram_pct = (used_kb as f64 / total_kb as f64 * 100.0).clamp(0.0, 100.0);
                self.ram_used_gb = used_kb as f64 / (1024.0 * 1024.0);
                self.ram_total_gb = total_kb as f64 / (1024.0 * 1024.0);
            }
        }
        if let Some((cap, st)) = read_battery() {
            self.bat_pct = Some(cap);
            self.bat_status = st;
        } else {
            self.bat_pct = None;
            self.bat_status = "AC Power".to_string();
        }
    }
}
