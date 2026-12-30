//! System, GSettings, JSON config, and hardware telemetry helpers for `unity-control-center`.

use mua_sdk::prelude::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const ACCENT_SWATCHES: &[(&str, &str)] = &[
    ("Ubuntu Orange", "#DD4814"),
    ("Cobalt Blue", "#2A7BDE"),
    ("Teal Glass", "#16A085"),
    ("Emerald", "#27AE60"),
    ("Unity Aubergine", "#9B3B7A"),
    ("Orchid Purple", "#8E44AD"),
    ("Crimson", "#E74C3C"),
    ("Warm Amber", "#E67E22"),
    ("Rose Pink", "#D63384"),
    ("Slate Indigo", "#5C6BC0"),
];

pub fn tweak_path() -> PathBuf {
    config_dir("").join("tweak.json")
}

pub fn profile_path() -> PathBuf {
    config_dir("").join("profile.json")
}

pub fn accounts_path() -> PathBuf {
    config_dir("").join("accounts.json")
}

pub fn usage_path() -> PathBuf {
    config_dir("").join("settings-usage.json")
}

pub fn load_tweak_map() -> serde_json::Map<String, serde_json::Value> {
    read_json(&tweak_path())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub fn tweak_get_str(map: &serde_json::Map<String, serde_json::Value>, key: &str, default: &str) -> String {
    map.get(key)
        .and_then(|v| match v {
            serde_json::Value::String(s) => Some(s.clone()),
            serde_json::Value::Bool(b) => Some(if *b { "true".into() } else { "false".into() }),
            serde_json::Value::Number(n) => Some(n.to_string()),
            _ => None,
        })
        .unwrap_or_else(|| default.to_string())
}

pub fn tweak_get_bool(map: &serde_json::Map<String, serde_json::Value>, key: &str, default: bool) -> bool {
    match map.get(key) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(s)) => {
            !matches!(s.trim().to_lowercase().as_str(), "false" | "0" | "no" | "off")
        }
        _ => default,
    }
}

/// Atomically updates a single key in `~/.config/unity-7.8/tweak.json` (preserving all other keys).
pub fn save_tweak_kv(key: &str, val: serde_json::Value) {
    let mut map = load_tweak_map();
    map.insert(key.to_string(), val);
    let _ = write_json(&tweak_path(), &serde_json::Value::Object(map));
}

pub fn save_tweak_many(pairs: &[(&str, serde_json::Value)]) {
    let mut map = load_tweak_map();
    for (k, v) in pairs {
        map.insert((*k).to_string(), v.clone());
    }
    let _ = write_json(&tweak_path(), &serde_json::Value::Object(map));
}

// ── Safe GSettings helpers ──────────────────────────────────────────────────

pub fn safe_gsettings(schema_id: &str) -> Option<gio::Settings> {
    let src = gio::SettingsSchemaSource::default()?;
    src.lookup(schema_id, true)?;
    Some(gio::Settings::new(schema_id))
}

pub fn gsettings_has_key(s: &gio::Settings, key: &str) -> bool {
    s.settings_schema()
        .map(|sc| sc.has_key(key))
        .unwrap_or(false)
}

pub fn gsettings_get_bool(schema: &str, key: &str, default: bool) -> bool {
    if let Some(s) = safe_gsettings(schema) {
        if gsettings_has_key(&s, key) {
            return s.boolean(key);
        }
    }
    default
}

pub fn gsettings_set_bool(schema: &str, key: &str, val: bool) {
    if let Some(s) = safe_gsettings(schema) {
        if gsettings_has_key(&s, key) {
            let _ = s.set_boolean(key, val);
            return;
        }
    }
    let _ = Command::new("gsettings")
        .args(["set", schema, key, if val { "true" } else { "false" }])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn gsettings_get_string(schema: &str, key: &str) -> Option<String> {
    let s = safe_gsettings(schema)?;
    if gsettings_has_key(&s, key) {
        Some(s.string(key).to_string())
    } else {
        None
    }
}

pub fn gsettings_set_string(schema: &str, key: &str, val: &str) {
    if let Some(s) = safe_gsettings(schema) {
        if gsettings_has_key(&s, key) {
            let _ = s.set_string(key, val);
            return;
        }
    }
    let _ = Command::new("gsettings")
        .args(["set", schema, key, val])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn gsettings_get_double(schema: &str, key: &str, default: f64) -> f64 {
    if let Some(s) = safe_gsettings(schema) {
        if gsettings_has_key(&s, key) {
            return s.double(key);
        }
    }
    default
}

pub fn gsettings_set_double(schema: &str, key: &str, val: f64) {
    if let Some(s) = safe_gsettings(schema) {
        if gsettings_has_key(&s, key) {
            let _ = s.set_double(key, val);
            return;
        }
    }
    let _ = Command::new("gsettings")
        .args(["set", schema, key, &format!("{val:.2}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

// ── Wallpapers ──────────────────────────────────────────────────────────────

pub fn scan_wallpapers(limit: usize) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut seen = BTreeSet::new();
    let dirs = [
        PathBuf::from("/usr/share/backgrounds"),
        PathBuf::from("/opt/unity-7.8/share/backgrounds"),
        home_dir().join("Pictures").join("Wallpapers"),
        home_dir().join("Pictures"),
    ];

    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, seen: &mut BTreeSet<PathBuf>, limit: usize) {
        if out.len() >= limit || depth > 2 || !dir.is_dir() {
            return;
        }
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in entries {
            if out.len() >= limit {
                break;
            }
            if p.is_dir() {
                walk(&p, depth + 1, out, seen, limit);
            } else if p.is_file() {
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|s| s.to_lowercase())
                    .unwrap_or_default();
                if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") && seen.insert(p.clone()) {
                    out.push(p);
                }
            }
        }
    }

    for d in &dirs {
        walk(d, 0, &mut found, &mut seen, limit);
    }
    found
}

pub fn apply_wallpaper(path: &Path) {
    let uri = format!("file://{}", path.to_string_lossy().replace(' ', "%20"));
    gsettings_set_string("org.gnome.desktop.background", "picture-uri", &uri);
    gsettings_set_string("org.gnome.desktop.background", "picture-uri-dark", &uri);
    let _ = Command::new("gsettings")
        .args(["set", "org.gnome.desktop.background", "picture-uri", &uri])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    save_tweak_kv(
        "wallpaper_path",
        serde_json::Value::String(path.to_string_lossy().into_owned()),
    );
}

// ── Displays & Brightness ───────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct DisplayInfo {
    pub name: String,
    pub status: String,
    pub current_mode: String,
    pub modes: Vec<String>,
    pub backend: String,
}

pub fn detect_displays() -> Vec<DisplayInfo> {
    // 1. Try wlr-randr (Wayland)
    if let Some(out) = cmd_output("wlr-randr", &[]) {
        let mut list = Vec::new();
        let mut cur: Option<DisplayInfo> = None;
        let mut in_modes = false;
        for line in out.lines() {
            if !line.starts_with(' ') && !line.trim().is_empty() {
                if let Some(d) = cur.take() {
                    list.push(d);
                }
                let name = line.split_whitespace().next().unwrap_or("Output").to_string();
                cur = Some(DisplayInfo {
                    name,
                    status: "Connected".into(),
                    current_mode: String::new(),
                    modes: Vec::new(),
                    backend: "wlr-randr".into(),
                });
                in_modes = false;
            } else if let Some(ref mut d) = cur {
                let t = line.trim();
                if t.starts_with("Enabled:") {
                    if t.contains("no") {
                        d.status = "Disabled".into();
                    }
                } else if t == "Modes:" {
                    in_modes = true;
                } else if in_modes && t.contains("px") {
                    let res = t.split_whitespace().next().unwrap_or("").to_string();
                    if !res.is_empty() {
                        if !d.modes.contains(&res) {
                            d.modes.push(res.clone());
                        }
                        if t.contains("current") {
                            d.current_mode = res;
                        }
                    }
                } else if !t.starts_with("Modes:") && !line.starts_with("    ") {
                    in_modes = false;
                }
            }
        }
        if let Some(d) = cur.take() {
            list.push(d);
        }
        if !list.is_empty() {
            return list;
        }
    }

    // 2. Try xrandr --query (X11/XWayland)
    if let Some(out) = cmd_output("xrandr", &["--query"]) {
        let mut list = Vec::new();
        let mut cur: Option<DisplayInfo> = None;
        for line in out.lines() {
            if line.contains(" connected") {
                if let Some(d) = cur.take() {
                    list.push(d);
                }
                let name = line.split_whitespace().next().unwrap_or("Display").to_string();
                cur = Some(DisplayInfo {
                    name,
                    status: if line.contains("primary") {
                        "Primary · Connected".into()
                    } else {
                        "Connected".into()
                    },
                    current_mode: String::new(),
                    modes: Vec::new(),
                    backend: "xrandr".into(),
                });
            } else if line.contains(" disconnected") {
                if let Some(d) = cur.take() {
                    list.push(d);
                }
            } else if line.starts_with("   ") {
                if let Some(ref mut d) = cur {
                    let mode = line.split_whitespace().next().unwrap_or("").to_string();
                    if mode.contains('x') {
                        if !d.modes.contains(&mode) {
                            d.modes.push(mode.clone());
                        }
                        if line.contains('*') {
                            d.current_mode = mode;
                        }
                    }
                }
            }
        }
        if let Some(d) = cur.take() {
            list.push(d);
        }
        if !list.is_empty() {
            return list;
        }
    }

    // 3. Fallback: DRM sysfs (/sys/class/drm/card*-*)
    let mut list = Vec::new();
    if let Ok(rd) = std::fs::read_dir("/sys/class/drm") {
        let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            let status_p = p.join("status");
            if !status_p.is_file() {
                continue;
            }
            let st = std::fs::read_to_string(&status_p)
                .unwrap_or_default()
                .trim()
                .to_string();
            if st != "connected" {
                continue;
            }
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("DRM")
                .to_string();
            let modes_raw = std::fs::read_to_string(p.join("modes")).unwrap_or_default();
            let mut modes = Vec::new();
            for m in modes_raw.lines() {
                let mt = m.trim().to_string();
                if !mt.is_empty() && !modes.contains(&mt) {
                    modes.push(mt);
                }
            }
            let current_mode = modes.first().cloned().unwrap_or_else(|| "Auto".into());
            list.push(DisplayInfo {
                name,
                status: "Connected (DRM)".into(),
                current_mode,
                modes,
                backend: "drm".into(),
            });
        }
    }
    list
}

pub fn apply_display_mode(disp: &DisplayInfo, mode: &str) -> bool {
    let prog = match disp.backend.as_str() {
        "wlr-randr" => "wlr-randr",
        "xrandr" => "xrandr",
        _ => return false,
    };
    Command::new(prog)
        .args(["--output", &disp.name, "--mode", mode])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

pub fn read_brightness_pct() -> (bool, f64) {
    if let Some(out) = cmd_output("brightnessctl", &["-m"]) {
        // format: device,class,cur,pct%,max
        if let Some(first) = out.lines().next() {
            let parts: Vec<&str> = first.split(',').collect();
            if parts.len() >= 4 {
                if let Ok(pct) = parts[3].trim().trim_end_matches('%').parse::<f64>() {
                    return (true, pct.clamp(5.0, 100.0));
                }
            }
        }
    }
    if let Ok(rd) = std::fs::read_dir("/sys/class/backlight") {
        for ent in rd.flatten() {
            let p = ent.path();
            let cur = std::fs::read_to_string(p.join("brightness"))
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok());
            let max = std::fs::read_to_string(p.join("max_brightness"))
                .ok()
                .and_then(|s| s.trim().parse::<f64>().ok());
            if let (Some(c), Some(m)) = (cur, max) {
                if m > 0.0 {
                    return (true, ((c / m) * 100.0).clamp(5.0, 100.0));
                }
            }
        }
    }
    (false, 80.0)
}

pub fn set_brightness_pct(pct: f64) {
    let clamped = pct.round().clamp(5.0, 100.0) as u32;
    let _ = Command::new("brightnessctl")
        .args(["set", &format!("{clamped}%")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

// ── Sound (PipeWire wpctl / PulseAudio pactl) ───────────────────────────────

pub fn read_output_volume() -> (f64, bool) {
    if let Some(out) = cmd_output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]) {
        // "Volume: 0.65 [MUTED]"
        let muted = out.contains("MUTED");
        for tok in out.split_whitespace() {
            if let Ok(v) = tok.parse::<f64>() {
                return ((v * 100.0).round().clamp(0.0, 150.0), muted);
            }
        }
    }
    let mut vol = 70.0;
    if let Some(out) = cmd_output("pactl", &["get-sink-volume", "@DEFAULT_SINK@"]) {
        for tok in out.split_whitespace() {
            if let Some(num) = tok.strip_suffix('%') {
                if let Ok(v) = num.parse::<f64>() {
                    vol = v.clamp(0.0, 150.0);
                    break;
                }
            }
        }
    }
    let muted = cmd_output("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])
        .map(|s| s.to_lowercase().contains("yes"))
        .unwrap_or(false);
    (vol, muted)
}

pub fn set_output_volume(pct: f64) {
    let v = pct.round().clamp(0.0, 150.0) as u32;
    let wp_ok = Command::new("wpctl")
        .args(["set-volume", "@DEFAULT_AUDIO_SINK@", &format!("{v}%")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !wp_ok {
        let _ = Command::new("pactl")
            .args(["set-sink-volume", "@DEFAULT_SINK@", &format!("{v}%")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

pub fn set_output_mute(muted: bool) {
    let wp_ok = Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SINK@", if muted { "1" } else { "0" }])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !wp_ok {
        let _ = Command::new("pactl")
            .args(["set-sink-mute", "@DEFAULT_SINK@", if muted { "1" } else { "0" }])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

pub fn read_mic_mute() -> bool {
    if let Some(out) = cmd_output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"]) {
        return out.contains("MUTED");
    }
    cmd_output("pactl", &["get-source-mute", "@DEFAULT_SOURCE@"])
        .map(|s| s.to_lowercase().contains("yes"))
        .unwrap_or(false)
}

pub fn set_mic_mute(muted: bool) {
    let wp_ok = Command::new("wpctl")
        .args(["set-mute", "@DEFAULT_AUDIO_SOURCE@", if muted { "1" } else { "0" }])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if !wp_ok {
        let _ = Command::new("pactl")
            .args(["set-source-mute", "@DEFAULT_SOURCE@", if muted { "1" } else { "0" }])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }
}

pub fn list_audio_sinks() -> (Vec<(String, String)>, String) {
    let default_sink = cmd_output("pactl", &["get-default-sink"])
        .map(|s| s.trim().to_string())
        .unwrap_or_default();

    // Map sink name -> friendly description from `pactl list sinks`
    let mut desc_map = std::collections::HashMap::new();
    if let Some(full) = cmd_output("pactl", &["list", "sinks"]) {
        let mut cur_name = String::new();
        for line in full.lines() {
            let t = line.trim();
            if let Some(n) = t.strip_prefix("Name:") {
                cur_name = n.trim().to_string();
            } else if let Some(d) = t.strip_prefix("Description:") {
                if !cur_name.is_empty() {
                    desc_map.insert(cur_name.clone(), d.trim().to_string());
                }
            }
        }
    }

    let mut sinks = Vec::new();
    if let Some(short) = cmd_output("pactl", &["list", "short", "sinks"]) {
        for line in short.lines() {
            let cols: Vec<&str> = line.split('\t').collect();
            if cols.len() >= 2 {
                let name = cols[1].trim().to_string();
                let label = desc_map
                    .get(&name)
                    .cloned()
                    .unwrap_or_else(|| name.clone());
                sinks.push((name, label));
            }
        }
    }
    (sinks, default_sink)
}

pub fn set_default_sink(sink_name: &str) {
    let _ = Command::new("pactl")
        .args(["set-default-sink", sink_name])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

// ── Network & Bluetooth ─────────────────────────────────────────────────────

pub fn read_wifi_enabled() -> bool {
    cmd_output("nmcli", &["radio", "wifi"])
        .map(|s| s.trim().eq_ignore_ascii_case("enabled"))
        .unwrap_or(true)
}

pub fn set_wifi_enabled(on: bool) {
    let _ = Command::new("nmcli")
        .args(["radio", "wifi", if on { "on" } else { "off" }])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn read_bt_enabled() -> bool {
    if let Some(out) = cmd_output("bluetoothctl", &["show"]) {
        for line in out.lines() {
            if line.trim().starts_with("Powered:") {
                return line.contains("yes");
            }
        }
    }
    if let Some(out) = cmd_output("rfkill", &["list", "bluetooth"]) {
        return !out.contains("Soft blocked: yes");
    }
    false
}

pub fn set_bt_enabled(on: bool) {
    let _ = Command::new("rfkill")
        .args([if on { "unblock" } else { "block" }, "bluetooth"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    let _ = Command::new("bluetoothctl")
        .args(["power", if on { "on" } else { "off" }])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

pub fn read_network_summary() -> String {
    let mut lines = Vec::new();
    if let Some(out) = cmd_output("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "dev"]) {
        for line in out.lines() {
            let p: Vec<&str> = line.split(':').collect();
            if p.len() >= 4 && p[1] != "loopback" && p[1] != "bridge" {
                let conn = if p[3].trim().is_empty() { "—" } else { p[3].trim() };
                lines.push(format!("• {} ({}) — {} [{}]", p[0], p[1], p[2], conn));
            }
        }
    }
    if let Some(ip_out) = cmd_output("ip", &["-4", "-o", "addr", "show", "scope", "global"]) {
        for line in ip_out.lines() {
            let cols: Vec<&str> = line.split_whitespace().collect();
            if cols.len() >= 4 {
                lines.push(format!("  IPv4 ({}): {}", cols[1], cols[3]));
            }
        }
    }
    if lines.is_empty() {
        "No active network interfaces detected.".to_string()
    } else {
        lines.join("\n")
    }
}

pub fn read_bt_summary() -> String {
    let powered = read_bt_enabled();
    let mut out = vec![format!(
        "Adapter: {}",
        if powered { "Powered On" } else { "Powered Off" }
    )];
    if let Some(devs) = cmd_output("bluetoothctl", &["devices", "Connected"]) {
        let connected: Vec<&str> = devs.lines().filter(|l| !l.trim().is_empty()).collect();
        if connected.is_empty() {
            out.push("Connected devices: None".to_string());
        } else {
            for d in connected {
                out.push(format!("• {d}"));
            }
        }
    }
    out.join("\n")
}

// ── Power & Battery ─────────────────────────────────────────────────────────

pub struct BatteryInfo {
    pub present: bool,
    pub capacity: u32,
    pub status: String,
    pub ac_online: bool,
    pub health_pct: Option<u32>,
    pub watts: Option<f64>,
    pub cycles: Option<u32>,
}

pub fn read_battery_info() -> BatteryInfo {
    let mut info = BatteryInfo {
        present: false,
        capacity: 100,
        status: "AC Power".into(),
        ac_online: true,
        health_pct: None,
        watts: None,
        cycles: None,
    };

    if let Ok(rd) = std::fs::read_dir("/sys/class/power_supply") {
        let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        entries.sort();
        for p in &entries {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with("AC") || name.starts_with("ADP") || name.contains("ACAD") {
                if let Ok(v) = std::fs::read_to_string(p.join("online")) {
                    info.ac_online = v.trim() == "1";
                }
            }
        }
        for p in &entries {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.starts_with("BAT") {
                continue;
            }
            let read_s = |f: &str| {
                std::fs::read_to_string(p.join(f))
                    .ok()
                    .map(|s| s.trim().to_string())
                    .unwrap_or_default()
            };
            let cap_s = read_s("capacity");
            if let Ok(cap) = cap_s.parse::<u32>() {
                info.present = true;
                info.capacity = cap.min(100);
                let st = read_s("status");
                if !st.is_empty() {
                    info.status = st;
                }
                if let Ok(c) = read_s("cycle_count").parse::<u32>() {
                    if c > 0 {
                        info.cycles = Some(c);
                    }
                }
                for (fk, dk) in [
                    ("energy_full", "energy_full_design"),
                    ("charge_full", "charge_full_design"),
                ] {
                    if let (Ok(fv), Ok(dv)) = (read_s(fk).parse::<f64>(), read_s(dk).parse::<f64>()) {
                        if dv > 0.0 {
                            info.health_pct = Some(((fv / dv) * 100.0).round().clamp(1.0, 100.0) as u32);
                            break;
                        }
                    }
                }
                if let Ok(pw) = read_s("power_now").parse::<f64>() {
                    if pw > 0.0 {
                        info.watts = Some(pw / 1_000_000.0);
                    }
                } else if let (Ok(vn), Ok(cn)) = (
                    read_s("voltage_now").parse::<f64>(),
                    read_s("current_now").parse::<f64>(),
                ) {
                    if vn > 0.0 && cn > 0.0 {
                        info.watts = Some((vn * cn) / 1e12);
                    }
                }
                break;
            }
        }
    }
    info
}

pub fn read_power_profile() -> String {
    cmd_output("powerprofilesctl", &["get"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "balanced".to_string())
}

pub fn set_power_profile(profile: &str) -> bool {
    Command::new("powerprofilesctl")
        .args(["set", profile])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

// ── Default Apps ────────────────────────────────────────────────────────────

pub fn query_default_desktop(mime: &str, fallback: &str) -> String {
    if mime == "x-scheme-handler/http" {
        if let Some(wb) = cmd_output("xdg-settings", &["get", "default-web-browser"]) {
            let t = wb.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    if let Some(out) = cmd_output("xdg-mime", &["query", "default", mime]) {
        let t = out.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    fallback.to_string()
}

pub fn set_default_desktop(mimes: &[&str], desktop_id: &str) {
    for &mime in mimes {
        if mime == "x-scheme-handler/http" {
            let _ = Command::new("xdg-settings")
                .args(["set", "default-web-browser", desktop_id])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = Command::new("xdg-mime")
            .args(["default", desktop_id, mime])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

pub fn scan_desktop_candidates(category_hint: &str, preferred: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut result: Vec<(String, String)> = Vec::new();
    let mut seen = BTreeSet::new();

    for &(id, label) in preferred {
        seen.insert(id.to_string());
        result.push((id.to_string(), label.to_string()));
    }

    let dirs = [
        PathBuf::from("/opt/unity-7.8/share/applications"),
        PathBuf::from("/usr/share/applications"),
        home_dir().join(".local/share/applications"),
    ];
    for dir in &dirs {
        let Ok(rd) = std::fs::read_dir(dir) else {
            continue;
        };
        for ent in rd.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Some(fname) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if seen.contains(fname) {
                continue;
            }
            let Ok(txt) = std::fs::read_to_string(&p) else {
                continue;
            };
            if txt.contains("NoDisplay=true") || txt.contains("Hidden=true") {
                continue;
            }
            let mut name = String::new();
            let mut matched = false;
            for line in txt.lines() {
                if name.is_empty() {
                    if let Some(v) = line.strip_prefix("Name=") {
                        name = v.trim().to_string();
                    }
                }
                if (line.starts_with("Categories=") || line.starts_with("MimeType="))
                    && line.to_lowercase().contains(&category_hint.to_lowercase())
                {
                    matched = true;
                }
            }
            if matched && !name.is_empty() {
                seen.insert(fname.to_string());
                result.push((fname.to_string(), format!("{name} ({fname})")));
            }
        }
    }
    result
}

// ── Hardware & OS Details ───────────────────────────────────────────────────

pub struct SystemDetails {
    pub os_name: String,
    pub kernel: String,
    pub cpu: String,
    pub gpu: String,
    pub ram: String,
    pub disk: String,
    pub hostname: String,
    pub desktop: String,
}

pub fn read_system_details() -> SystemDetails {
    let mut os_name = "Linux".to_string();
    if let Ok(txt) = std::fs::read_to_string("/etc/os-release") {
        for line in txt.lines() {
            if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
                os_name = v.trim().trim_matches('"').to_string();
                break;
            }
        }
    }

    let kernel = cmd_output("uname", &["-sr"])
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "Linux".into());

    let mut cpu_model = String::new();
    let mut cores = 0usize;
    if let Ok(txt) = std::fs::read_to_string("/proc/cpuinfo") {
        for line in txt.lines() {
            if line.starts_with("model name") {
                cores += 1;
                if cpu_model.is_empty() {
                    if let Some((_, v)) = line.split_once(':') {
                        cpu_model = v.trim().to_string();
                    }
                }
            }
        }
    }
    let cpu = if cpu_model.is_empty() {
        format!("Unknown CPU ({cores} threads)")
    } else {
        format!("{cpu_model} ({cores} threads)")
    };

    let mut gpu = String::new();
    if let Some(out) = cmd_output("lspci", &[]) {
        let gpus: Vec<String> = out
            .lines()
            .filter(|l| {
                l.contains("VGA compatible controller")
                    || l.contains("3D controller")
                    || l.contains("Display controller")
            })
            .filter_map(|l| l.split_once(": ").map(|(_, rhs)| rhs.trim().to_string()))
            .collect();
        if !gpus.is_empty() {
            gpu = gpus.join(" / ");
        }
    }
    if gpu.is_empty() {
        if let Ok(rd) = std::fs::read_dir("/sys/class/drm") {
            for ent in rd.flatten() {
                let ue = ent.path().join("device/uevent");
                if let Ok(txt) = std::fs::read_to_string(ue) {
                    for line in txt.lines() {
                        if let Some(drv) = line.strip_prefix("DRIVER=") {
                            gpu = format!("DRM Driver: {drv}");
                            break;
                        }
                    }
                }
                if !gpu.is_empty() {
                    break;
                }
            }
        }
    }
    if gpu.is_empty() {
        gpu = "Integrated Graphics".into();
    }

    let mut mem_total_kb = 0u64;
    let mut mem_avail_kb = 0u64;
    if let Ok(txt) = std::fs::read_to_string("/proc/meminfo") {
        for line in txt.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                mem_total_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
            } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
                mem_avail_kb = rest
                    .split_whitespace()
                    .next()
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
            }
        }
    }
    let ram = format!(
        "{} total ({} available)",
        format_bytes(mem_total_kb * 1024),
        format_bytes(mem_avail_kb * 1024)
    );

    let disk = cmd_output("df", &["-h", "/"])
        .and_then(|s| s.lines().nth(1).map(|l| l.to_string()))
        .map(|l| {
            let c: Vec<&str> = l.split_whitespace().collect();
            if c.len() >= 5 {
                format!("{} used of {} ({} full)", c[2], c[1], c[4])
            } else {
                l
            }
        })
        .unwrap_or_else(|| "Unknown".into());

    let hostname = std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unity".into());

    let desktop = format!(
        "Unity 7.8.1 — Unite Pure Wayland + MUA Rust SDK ({})",
        DisplayBackend::detect().label()
    );

    SystemDetails {
        os_name,
        kernel,
        cpu,
        gpu,
        ram,
        disk,
        hostname,
        desktop,
    }
}

pub fn current_username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| cmd_output("id", &["-un"]).map(|s| s.trim().to_string()))
        .unwrap_or_else(|| "user".to_string())
}

pub fn record_page_visit(page_id: &str) {
    if page_id == "home" {
        return;
    }
    let p = usage_path();
    let mut map = read_json(&p)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let cur = map.get(page_id).and_then(|v| v.as_u64()).unwrap_or(0);
    map.insert(page_id.to_string(), serde_json::json!(cur + 1));
    let _ = write_json(&p, &serde_json::Value::Object(map));
}

pub fn top_used_pages() -> Vec<String> {
    let defaults = [
        "appearance",
        "tweaks",
        "sound",
        "network",
        "default-apps",
        "info",
    ];
    let map = read_json(&usage_path())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let mut items: Vec<(String, u64)> = map
        .into_iter()
        .filter_map(|(k, v)| Some((k, v.as_u64()?)))
        .collect();
    items.sort_by(|a, b| b.1.cmp(&a.1));
    let mut out: Vec<String> = items.into_iter().map(|(k, _)| k).take(6).collect();
    for d in defaults {
        if out.len() >= 6 {
            break;
        }
        if !out.iter().any(|x| x == d) {
            out.push(d.to_string());
        }
    }
    out
}
