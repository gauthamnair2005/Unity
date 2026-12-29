//! System discovery for Union DM: `/etc/passwd` users, desktop sessions (Wayland + X11),
//! `/etc/os-release`, hostname, and `union.conf` parser.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct UnionConfig {
    pub vt: u32,
    pub greeter_compositor: String,
    pub greeter_bin: String,
    pub default_session: String,
    pub autologin_user: String,
    pub autologin_session: String,
    pub socket_path: String,
    pub background: String,
}

impl Default for UnionConfig {
    fn default() -> Self {
        Self {
            vt: 7,
            greeter_compositor: "/opt/unity-7.8/bin/unite".to_string(),
            greeter_bin: "/opt/unity-7.8/libexec/union-greeter".to_string(),
            default_session: "unity-7.8-unite".to_string(),
            autologin_user: String::new(),
            autologin_session: String::new(),
            socket_path: "/run/union/union.sock".to_string(),
            background: String::new(),
        }
    }
}

impl UnionConfig {
    pub fn load() -> Self {
        let mut cfg = Self::default();
        for p in ["/opt/unity-7.8/etc/union.conf", "/etc/union/union.conf", "/etc/union.conf"] {
            if let Ok(raw) = fs::read_to_string(p) {
                for line in raw.lines() {
                    let l = line.trim();
                    if l.is_empty() || l.starts_with('#') || l.starts_with('[') {
                        continue;
                    }
                    if let Some((k, v)) = l.split_once('=') {
                        let val = v.trim().to_string();
                        match k.trim() {
                            "vt" => {
                                if let Ok(n) = val.parse::<u32>() {
                                    cfg.vt = n;
                                }
                            }
                            "greeter-compositor" if !val.is_empty() => cfg.greeter_compositor = val,
                            "greeter-bin" if !val.is_empty() => cfg.greeter_bin = val,
                            "default-session" if !val.is_empty() => cfg.default_session = val,
                            "autologin-user" => cfg.autologin_user = val,
                            "autologin-session" => cfg.autologin_session = val,
                            "socket-path" if !val.is_empty() => cfg.socket_path = val,
                            "background" => cfg.background = val,
                            _ => {}
                        }
                    }
                }
            }
        }
        cfg
    }
}

#[derive(Clone, Debug)]
pub struct UserInfo {
    pub username: String,
    pub real_name: String,
    pub uid: u32,
    pub gid: u32,
    pub home: String,
    pub shell: String,
    pub avatar: String,
}

impl UserInfo {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "username": self.username,
            "real_name": self.real_name,
            "uid": self.uid,
            "gid": self.gid,
            "home": self.home,
            "shell": self.shell,
            "avatar": self.avatar,
        })
    }
}

#[derive(Clone, Debug)]
pub struct SessionEntry {
    pub id: String,
    pub name: String,
    pub comment: String,
    pub exec_cmd: String,
    pub session_type: String, // "wayland" or "x11"
    pub desktop_names: String,
}

impl SessionEntry {
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "name": self.name,
            "comment": self.comment,
            "exec": self.exec_cmd,
            "type": self.session_type,
            "desktop_names": self.desktop_names,
        })
    }
}

pub fn discover_users() -> Vec<UserInfo> {
    let mut users = Vec::new();
    let Ok(raw) = fs::read_to_string("/etc/passwd") else {
        return users;
    };
    for line in raw.lines() {
        let parts: Vec<&str> = line.split(':').collect();
        if parts.len() < 7 {
            continue;
        }
        let username = parts[0].to_string();
        let Ok(uid) = parts[2].parse::<u32>() else { continue };
        let Ok(gid) = parts[3].parse::<u32>() else { continue };
        if uid < 1000 || uid >= 65534 {
            continue;
        }
        let shell = parts[6].to_string();
        if shell.ends_with("nologin") || shell.ends_with("/false") || shell.ends_with("/sync") {
            continue;
        }
        let gecos = parts[4].split(',').next().unwrap_or("").trim();
        let real_name = if gecos.is_empty() {
            username.clone()
        } else {
            gecos.to_string()
        };
        let home = parts[5].to_string();
        let mut avatar = String::new();
        for cand in [
            format!("{home}/.face"),
            format!("{home}/.face.icon"),
            format!("/var/lib/AccountsService/icons/{username}"),
        ] {
            if Path::new(&cand).is_file() {
                avatar = cand;
                break;
            }
        }
        users.push(UserInfo {
            username,
            real_name,
            uid,
            gid,
            home,
            shell,
            avatar,
        });
    }
    users.sort_by(|a, b| a.uid.cmp(&b.uid));
    users
}

fn parse_session_desktop(path: &Path, session_type: &str) -> Option<SessionEntry> {
    let raw = fs::read_to_string(path).ok()?;
    let mut in_main = false;
    let (mut name, mut comment, mut exec_cmd, mut desktop_names) =
        (String::new(), String::new(), String::new(), String::new());
    let mut hidden = false;
    for line in raw.lines() {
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
                "Exec" if exec_cmd.is_empty() => exec_cmd = v.trim().to_string(),
                "DesktopNames" if desktop_names.is_empty() => desktop_names = v.trim().to_string(),
                "Hidden" | "NoDisplay" if v.trim().eq_ignore_ascii_case("true") => hidden = true,
                _ => {}
            }
        }
    }
    if hidden || name.is_empty() || exec_cmd.is_empty() {
        return None;
    }
    let id = path.file_stem()?.to_string_lossy().to_string();
    Some(SessionEntry {
        id,
        name,
        comment,
        exec_cmd,
        session_type: session_type.to_string(),
        desktop_names,
    })
}

pub fn discover_sessions() -> Vec<SessionEntry> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let sources = [
        ("/opt/unity-7.8/share/wayland-sessions", "wayland"),
        ("/usr/share/wayland-sessions", "wayland"),
        ("/opt/unity-7.8/share/xsessions", "x11"),
        ("/usr/share/xsessions", "x11"),
    ];
    for (dir, stype) in sources {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            if let Some(entry) = parse_session_desktop(&p, stype) {
                let key = format!("{}:{}", entry.session_type, entry.id);
                if seen.insert(key) {
                    out.push(entry);
                }
            }
        }
    }
    // Sort: Unite Pure Wayland first -> Unity 7.8 Wayland -> Unity 7.8 X11 -> other Wayland -> other X11
    out.sort_by_key(|s| {
        let rank = if s.id == "unity-7.8-unite" {
            0
        } else if s.id.contains("unity-7.8") && s.session_type == "wayland" {
            1
        } else if s.id.contains("unity-7.8") {
            2
        } else if s.session_type == "wayland" {
            3
        } else {
            4
        };
        (rank, s.name.to_lowercase())
    });
    out
}

pub fn read_hostname() -> String {
    fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".to_string())
}

pub fn read_os_name() -> String {
    if let Ok(raw) = fs::read_to_string("/etc/os-release") {
        for line in raw.lines() {
            if let Some(v) = line.strip_prefix("PRETTY_NAME=") {
                let clean = v.trim().trim_matches('"').trim_matches('\'');
                if !clean.is_empty() {
                    return clean.to_string();
                }
            }
        }
    }
    "Ubuntu Unity 7.8".to_string()
}
