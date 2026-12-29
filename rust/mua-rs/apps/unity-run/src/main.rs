//! Unity 7.8 MUA Run Dialog (`unity-run`) — Native Rust Implementation
//! 100% pixel-identical to Python `unity-run`, powered by `mua-rs` + `/opt/unity-7.8/share/mua/mua.css`.
//!
//! Triggered via Super+R: instant cold start, memory-safe, single-instance toggle,
//! Chameleon GPU frosted glass, desktop app / $PATH / history search, Terminal & Admin modes.

use gdk::prelude::*;
use gtk::prelude::*;
use mua_chameleon::ChameleonEngine;
use mua_theme::{install_mua_css, paint_mua_glass, update_mua_accent_css};
use mua_wayland::apply_mua_glass_hint;
use mua_widgets::load_icon_widget;
use std::cell::RefCell;
use std::collections::HashSet;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;

const MAX_HISTORY: usize = 30;

fn unity_prefix() -> String {
    std::env::var("UNITY_78_PREFIX").unwrap_or_else(|_| "/opt/unity-7.8".to_string())
}

fn history_path() -> PathBuf {
    glib::user_config_dir().join("unity-7.8").join("run-history.json")
}

fn quick_aliases() -> Vec<(&'static str, &'static str, &'static str, String)> {
    let pfx = unity_prefix();
    vec![
        ("files", "Files", "system-file-manager", format!("{pfx}/bin/unity-files")),
        ("settings", "Settings", "preferences-system", format!("{pfx}/bin/unity-control-center")),
        ("tweaks", "Tweaks", "preferences-desktop", format!("{pfx}/bin/unity-tweak-tool")),
        ("software", "Software", "org.gnome.Software", format!("{pfx}/bin/unity-software")),
        ("notes", "Notes", "unity-notes", format!("{pfx}/bin/unity-notes")),
        ("terminal", "Terminal", "utilities-terminal", format!("{pfx}/bin/unity-terminal")),
        ("clock", "Clock", "unity-clock", format!("{pfx}/bin/unity-clock")),
        ("archiver", "Archive Manager", "unity-archiver", format!("{pfx}/bin/unity-archiver")),
        ("media", "Media Player", "unity-media-player", format!("{pfx}/bin/unity-media-player")),
        ("logs", "System Logs", "unity-logs", format!("{pfx}/bin/unity-logs")),
    ]
}

fn load_history() -> Vec<String> {
    let path = history_path();
    let Ok(txt) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
        .filter(|s| !s.is_empty())
        .take(MAX_HISTORY)
        .collect()
}

fn save_history(entry: &str) {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        return;
    }
    let mut hist: Vec<String> = load_history().into_iter().filter(|x| x != trimmed).collect();
    hist.insert(0, trimmed.to_string());
    hist.truncate(MAX_HISTORY);
    let path = history_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&hist) {
        let _ = std::fs::write(&path, json);
    }
}

fn which_in_path(bin: &str) -> Option<String> {
    if bin.is_empty() {
        return None;
    }
    let p = Path::new(bin);
    if p.is_absolute() {
        return is_executable(p).then(|| bin.to_string());
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(bin);
        if is_executable(&cand) {
            return Some(cand.to_string_lossy().into_owned());
        }
    }
    None
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

fn expand_tilde(raw: &str) -> String {
    if raw == "~" {
        return std::env::var("HOME").unwrap_or_else(|_| raw.to_string());
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return format!("{home}/{rest}");
        }
    }
    raw.to_string()
}

fn shell_quote(s: &str) -> String {
    if s.bytes().all(|b| b.is_ascii_alphanumeric() || b"@%_+=:,./-".contains(&b)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\"'\"'"))
    }
}

fn split_args(input: &str) -> Result<Vec<String>, &'static str> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escape = false;
    let mut token_started = false;

    for ch in input.chars() {
        if escape {
            cur.push(ch);
            escape = false;
            token_started = true;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                cur.push(ch);
            }
            continue;
        }
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => escape = true,
                _ => cur.push(ch),
            }
            continue;
        }
        match ch {
            '\\' => {
                escape = true;
                token_started = true;
            }
            '\'' => {
                in_single = true;
                token_started = true;
            }
            '"' => {
                in_double = true;
                token_started = true;
            }
            c if c.is_whitespace() => {
                if token_started {
                    args.push(std::mem::take(&mut cur));
                    token_started = false;
                }
            }
            _ => {
                cur.push(ch);
                token_started = true;
            }
        }
    }
    if in_single || in_double {
        return Err("Unclosed quote");
    }
    if token_started {
        args.push(cur);
    }
    Ok(args)
}

#[derive(Clone)]
enum ItemKind {
    App,
    Quick,
    History,
    Bin,
}

#[derive(Clone)]
struct RunItem {
    kind: ItemKind,
    name: String,
    cmd: String,
    exec_path: Option<String>,
    desc: String,
    icon: String,
    badge: String,
    app_info: Option<gio::AppInfo>,
    search: String,
}

fn index_desktop_apps() -> Vec<RunItem> {
    let mut apps = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for info in gio::AppInfo::all() {
        if !info.should_show() {
            continue;
        }
        let name = info.display_name().to_string();
        let exe_path = info.executable();
        let exe_base = exe_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() || exe_base.is_empty() {
            continue;
        }
        let key = (name.to_lowercase(), exe_base.to_lowercase());
        if !seen.insert(key) {
            continue;
        }
        let icon = info
            .icon()
            .and_then(|g| gio::prelude::IconExt::to_string(&g))
            .map(|s| s.to_string())
            .unwrap_or_else(|| "application-x-executable".to_string());
        let desc = info
            .description()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| exe_base.clone());
        let search = format!("{name} {exe_base} {desc}").to_lowercase();
        apps.push(RunItem {
            kind: ItemKind::App,
            name,
            cmd: exe_base,
            exec_path: None,
            desc,
            icon,
            badge: "App".to_string(),
            app_info: Some(info),
            search,
        });
    }
    apps
}

fn index_path_bins() -> Vec<String> {
    let mut bins = HashSet::new();
    if let Some(path_var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path_var) {
            if let Ok(entries) = std::fs::read_dir(&dir) {
                for entry in entries.flatten() {
                    let fname = entry.file_name();
                    if let Some(s) = fname.to_str() {
                        if !s.starts_with('.') {
                            bins.insert(s.to_string());
                        }
                    }
                }
            }
        }
    }
    let mut list: Vec<String> = bins.into_iter().collect();
    list.sort();
    list
}

struct RunWindowState {
    window: gtk::ApplicationWindow,
    entry: gtk::Entry,
    err_lbl: gtk::Label,
    listbox: gtk::ListBox,
    chk_term: gtk::CheckButton,
    chk_admin: gtk::CheckButton,
    apps: Vec<RunItem>,
    bins: Vec<String>,
    history: Vec<String>,
    aliases: Vec<(&'static str, &'static str, &'static str, String)>,
    current_items: RefCell<Vec<RunItem>>,
}

impl RunWindowState {
    fn refresh_suggestions(&self, query: &str) {
        for ch in self.listbox.children() {
            self.listbox.remove(&ch);
        }
        let q = query.trim().to_lowercase();
        let mut items: Vec<RunItem> = Vec::new();

        if q.is_empty() {
            for h in self.history.iter().take(3) {
                items.push(RunItem {
                    kind: ItemKind::History,
                    name: h.clone(),
                    cmd: h.clone(),
                    exec_path: None,
                    desc: "Recent command".to_string(),
                    icon: "utilities-terminal".to_string(),
                    badge: "Recent".to_string(),
                    app_info: None,
                    search: h.to_lowercase(),
                });
            }
            for alias_key in ["files", "terminal", "software", "settings", "notes", "clock"] {
                if items.len() >= 6 {
                    break;
                }
                if let Some(&(k, name, icon, ref path)) = self.aliases.iter().find(|a| a.0 == alias_key) {
                    if items.iter().any(|it| it.cmd == k || it.cmd == *path) {
                        continue;
                    }
                    items.push(RunItem {
                        kind: ItemKind::Quick,
                        name: name.to_string(),
                        cmd: k.to_string(),
                        exec_path: Some(path.clone()),
                        desc: format!("Quick launch {name}"),
                        icon: icon.to_string(),
                        badge: "Quick".to_string(),
                        app_info: None,
                        search: k.to_string(),
                    });
                }
            }
        } else {
            for &(k, name, icon, ref path) in &self.aliases {
                if k.starts_with(&q) || name.to_lowercase().starts_with(&q) {
                    items.push(RunItem {
                        kind: ItemKind::Quick,
                        name: name.to_string(),
                        cmd: k.to_string(),
                        exec_path: Some(path.clone()),
                        desc: path.clone(),
                        icon: icon.to_string(),
                        badge: "App".to_string(),
                        app_info: None,
                        search: k.to_string(),
                    });
                }
            }

            let mut app_prefix = Vec::new();
            let mut app_sub = Vec::new();
            for a in &self.apps {
                if a.name.to_lowercase().starts_with(&q) || a.cmd.to_lowercase().starts_with(&q) {
                    app_prefix.push(a);
                } else if a.search.contains(&q) {
                    app_sub.push(a);
                }
            }
            for a in app_prefix.into_iter().chain(app_sub.into_iter()) {
                if items.len() >= 6 {
                    break;
                }
                if items.iter().any(|it| it.name.eq_ignore_ascii_case(&a.name)) {
                    continue;
                }
                items.push(a.clone());
            }

            for h in &self.history {
                if items.len() >= 6 {
                    break;
                }
                if h.to_lowercase().contains(&q) && !items.iter().any(|it| it.cmd == *h) {
                    items.push(RunItem {
                        kind: ItemKind::History,
                        name: h.clone(),
                        cmd: h.clone(),
                        exec_path: None,
                        desc: "Recent command".to_string(),
                        icon: "utilities-terminal".to_string(),
                        badge: "Recent".to_string(),
                        app_info: None,
                        search: h.to_lowercase(),
                    });
                }
            }

            if items.len() < 6 && !q.contains(' ') {
                for b in &self.bins {
                    if items.len() >= 6 {
                        break;
                    }
                    if b.starts_with(&q) && !items.iter().any(|it| it.cmd == *b) {
                        let resolved = which_in_path(b).unwrap_or_else(|| b.clone());
                        items.push(RunItem {
                            kind: ItemKind::Bin,
                            name: b.clone(),
                            cmd: b.clone(),
                            exec_path: None,
                            desc: resolved,
                            icon: "application-x-executable".to_string(),
                            badge: "Command".to_string(),
                            app_info: None,
                            search: b.to_lowercase(),
                        });
                    }
                }
            }
        }

        items.truncate(6);
        for it in &items {
            let row = gtk::ListBoxRow::new();
            let hb = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let ic = load_icon_widget(&it.icon, 24);
            hb.pack_start(&ic, false, false, 0);

            let col = gtk::Box::new(gtk::Orientation::Vertical, 1);
            let nl = gtk::Label::new(Some(&it.name));
            nl.set_xalign(0.0);
            nl.style_context().add_class("mua-run-row-name");
            nl.set_ellipsize(pango::EllipsizeMode::End);

            let dl = gtk::Label::new(Some(&it.desc));
            dl.set_xalign(0.0);
            dl.style_context().add_class("mua-run-row-sub");
            dl.set_ellipsize(pango::EllipsizeMode::Middle);

            col.pack_start(&nl, false, false, 0);
            col.pack_start(&dl, false, false, 0);
            hb.pack_start(&col, true, true, 0);

            if !it.badge.is_empty() {
                let bl = gtk::Label::new(Some(&it.badge));
                bl.style_context().add_class("mua-run-badge");
                bl.set_valign(gtk::Align::Center);
                hb.pack_end(&bl, false, false, 0);
            }
            row.add(&hb);
            self.listbox.add(&row);
        }

        let has_items = !items.is_empty();
        *self.current_items.borrow_mut() = items;
        self.listbox.set_visible(has_items);
        self.listbox.show_all();

        if !q.is_empty() && has_items {
            if let Some(first) = self.listbox.row_at_index(0) {
                self.listbox.select_row(Some(&first));
            }
        }
    }

    fn selected_item(&self) -> Option<RunItem> {
        let row = self.listbox.selected_row()?;
        let idx = row.index();
        if idx < 0 {
            return None;
        }
        self.current_items.borrow().get(idx as usize).cloned()
    }

    fn move_selection(&self, delta: i32) {
        let count = self.current_items.borrow().len() as i32;
        if count <= 0 {
            return;
        }
        let cur = self.listbox.selected_row().map(|r| r.index()).unwrap_or(-1);
        let nxt = (cur + delta).rem_euclid(count);
        if let Some(row) = self.listbox.row_at_index(nxt) {
            self.listbox.select_row(Some(&row));
        }
    }

    fn execute_current(&self) {
        let raw = self.entry.text().trim().to_string();
        let selected = self.selected_item();

        if raw.is_empty() {
            if let Some(it) = selected {
                self.launch_item(&it);
            }
            return;
        }

        if let Some(it) = selected {
            if !raw.contains(' ') {
                let raw_l = raw.to_lowercase();
                let is_app_or_quick = matches!(it.kind, ItemKind::App | ItemKind::Quick);
                if is_app_or_quick
                    && (raw_l == it.cmd.to_lowercase()
                        || it.name.to_lowercase().starts_with(&raw_l)
                        || it.cmd.to_lowercase().starts_with(&raw_l))
                    && which_in_path(&raw).is_none()
                {
                    self.launch_item(&it);
                    return;
                }
                if matches!(it.kind, ItemKind::Quick) && raw_l == it.cmd.to_lowercase() {
                    self.launch_item(&it);
                    return;
                }
            }
        }

        self.launch_command(&raw, None);
    }

    fn launch_item(&self, item: &RunItem) {
        let as_term = self.chk_term.is_active();
        let as_admin = self.chk_admin.is_active();

        if matches!(item.kind, ItemKind::App) && !as_term && !as_admin {
            if let Some(ref info) = item.app_info {
                if info.launch(&[], gio::AppLaunchContext::NONE).is_ok() {
                    save_history(&item.cmd);
                    self.window.close();
                    return;
                }
            }
        }

        if matches!(item.kind, ItemKind::Quick) {
            if let Some(ref exec) = item.exec_path {
                self.launch_command(exec, Some(&item.cmd));
                return;
            }
        }

        self.launch_command(&item.cmd, None);
    }

    fn launch_command(&self, raw: &str, hist_label: Option<&str>) {
        let as_term = self.chk_term.is_active();
        let as_admin = self.chk_admin.is_active();
        let label = hist_label.unwrap_or(raw);

        // 1. URLs -> xdg-open
        if !as_term
            && !as_admin
            && (raw.starts_with("http://")
                || raw.starts_with("https://")
                || raw.starts_with("mailto:")
                || raw.starts_with("file://"))
        {
            let _ = Command::new("xdg-open")
                .arg(raw)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            save_history(label);
            self.window.close();
            return;
        }

        // 2. Local directory or file path
        let expanded = expand_tilde(raw);
        let p = Path::new(&expanded);
        if !as_term && p.exists() {
            let cmd = if p.is_dir() {
                let files_bin = format!("{}/bin/unity-files", unity_prefix());
                let opener = if Path::new(&files_bin).is_file() {
                    files_bin
                } else {
                    "xdg-open".to_string()
                };
                vec![opener, expanded]
            } else if is_executable(p) {
                vec![expanded]
            } else {
                vec!["xdg-open".to_string(), expanded]
            };
            self.spawn_final(cmd, as_admin, label);
            return;
        }

        // 3. Run in Terminal
        if as_term {
            let mut term_bin = format!("{}/bin/unity-terminal", unity_prefix());
            if !Path::new(&term_bin).is_file() {
                term_bin = which_in_path("x-terminal-emulator").unwrap_or_else(|| "xterm".to_string());
            }
            let inner = format!("{raw}; echo; read -n 1 -s -r -p 'Press any key to close…'");
            let cmd = vec![term_bin, "-e".into(), "bash".into(), "-lc".into(), inner];
            self.spawn_final(cmd, as_admin, label);
            return;
        }

        // 4. Shell expression or direct command
        let has_shell_ops = ["|", "&&", "||", ";", ">", "<", "$", "*", "~"]
            .iter()
            .any(|op| raw.contains(op));
        let cmd = if has_shell_ops {
            vec!["bash".into(), "-lc".into(), raw.to_string()]
        } else {
            match split_args(raw) {
                Ok(parts) if !parts.is_empty() => {
                    if !Path::new(&parts[0]).is_absolute() && which_in_path(&parts[0]).is_none() {
                        self.err_lbl.set_text(&format!("Command not found: “{}”", parts[0]));
                        self.err_lbl.set_visible(true);
                        return;
                    }
                    parts
                }
                Ok(_) => return,
                Err(msg) => {
                    self.err_lbl.set_text(&format!("Invalid command syntax: {msg}"));
                    self.err_lbl.set_visible(true);
                    return;
                }
            }
        };

        self.spawn_final(cmd, as_admin, label);
    }

    fn spawn_final(&self, mut cmd: Vec<String>, as_admin: bool, hist_label: &str) {
        if cmd.is_empty() {
            return;
        }
        if as_admin {
            let mut mua_sudo = format!("{}/bin/unity-sudo", unity_prefix());
            if !Path::new(&mua_sudo).is_file() {
                mua_sudo = which_in_path("unity-sudo").unwrap_or_else(|| "pkexec".to_string());
            }
            let mut wrapped = if mua_sudo.contains("unity-sudo") {
                vec![
                    mua_sudo,
                    "-t".into(),
                    "Run as Administrator".into(),
                    "-m".into(),
                    format!("Enter your password to run “{hist_label}” as Administrator."),
                    "--".into(),
                ]
            } else {
                vec![mua_sudo]
            };
            wrapped.append(&mut cmd);
            cmd = wrapped;
        }

        match Command::new(&cmd[0])
            .args(&cmd[1..])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(_) => {
                save_history(hist_label);
                self.window.close();
            }
            Err(exc) => {
                self.err_lbl.set_text(&format!("Failed to launch: {exc}"));
                self.err_lbl.set_visible(true);
            }
        }
    }
}

fn build_run_window(app: &gtk::Application) -> gtk::ApplicationWindow {
    let chameleon = ChameleonEngine::new();
    install_mua_css(Some(&chameleon.accent_hex()));

    let window = gtk::ApplicationWindow::new(app);
    window.set_title("Run");
    window.set_decorated(false);
    window.set_resizable(false);
    window.set_position(gtk::WindowPosition::CenterAlways);
    window.set_type_hint(gdk::WindowTypeHint::Dialog);
    window.set_keep_above(true);
    window.set_skip_taskbar_hint(true);
    window.set_skip_pager_hint(true);
    window.set_default_size(520, -1);
    window.style_context().add_class("mua-dialog");
    window.style_context().add_class("mua-run-dialog");

    if let Some(screen) = gtk::prelude::WidgetExt::screen(&window) {
        if let Some(visual) = screen.rgba_visual() {
            window.set_visual(Some(&visual));
        }
    }
    window.set_app_paintable(true);

    {
        let ch = chameleon.clone();
        window.connect_realize(move |w| {
            apply_mua_glass_hint(w, ch.glass_enabled(), 12);
        });
    }
    {
        let ch = chameleon.clone();
        window.connect_draw(move |w, cr| {
            let alloc = w.allocation();
            paint_mua_glass(cr, alloc.width() as f64, alloc.height() as f64, &ch, 12.0, true);
            glib::Propagation::Proceed
        });
    }
    {
        let w = window.clone();
        chameleon.connect_changed(move |ch| {
            update_mua_accent_css(&ch.accent_hex());
            if w.is_realized() {
                apply_mua_glass_hint(&w, ch.glass_enabled(), 12);
            }
            w.queue_draw();
        });
    }

    window.connect_button_press_event(|w, ev| {
        if ev.button() == 1 && ev.event_type() == gdk::EventType::ButtonPress && ev.position().1 < 76.0 {
            let (rx, ry) = ev.root();
            w.begin_move_drag(1, rx as i32, ry as i32, ev.time());
        }
        glib::Propagation::Proceed
    });

    let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
    root.set_border_width(20);
    window.add(&root);

    // Header
    let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let ic = load_icon_widget("utilities-terminal", 40);
    hdr.pack_start(&ic, false, false, 0);

    let hcol = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let t_lbl = gtk::Label::new(Some("Run Application or Command"));
    t_lbl.set_xalign(0.0);
    t_lbl.style_context().add_class("mua-run-title");
    let s_lbl = gtk::Label::new(Some("Type an app name, command, folder path, or URL (Super+R)"));
    s_lbl.set_xalign(0.0);
    s_lbl.style_context().add_class("mua-run-subtitle");
    hcol.pack_start(&t_lbl, false, false, 0);
    hcol.pack_start(&s_lbl, false, false, 0);
    hdr.pack_start(&hcol, true, true, 0);
    root.pack_start(&hdr, false, false, 0);

    // Command Entry
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some("e.g. firefox, files, ~/Downloads, https://ubuntu.com…"));
    entry.style_context().add_class("mua-run-entry");
    entry.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some("system-search-symbolic"));
    root.pack_start(&entry, false, false, 0);

    // Inline error banner
    let err_lbl = gtk::Label::new(None);
    err_lbl.set_xalign(0.0);
    err_lbl.set_line_wrap(true);
    err_lbl.style_context().add_class("mua-run-error");
    err_lbl.set_no_show_all(true);
    root.pack_start(&err_lbl, false, false, 0);

    // Suggestions list
    let listbox = gtk::ListBox::new();
    listbox.set_selection_mode(gtk::SelectionMode::Single);
    listbox.style_context().add_class("mua-run-list");
    root.pack_start(&listbox, false, false, 0);

    // Options row
    let opts = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let chk_term = gtk::CheckButton::with_label("Run in Terminal");
    chk_term.style_context().add_class("mua-run-check");
    let chk_admin = gtk::CheckButton::with_label("Run as Administrator");
    chk_admin.style_context().add_class("mua-run-check");
    opts.pack_start(&chk_term, false, false, 0);
    opts.pack_start(&chk_admin, false, false, 0);
    root.pack_start(&opts, false, false, 0);

    // Footer buttons
    let footer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    footer.set_margin_top(2);

    let btn_browse = gtk::Button::with_label("Browse…");
    btn_browse.style_context().add_class("mua-run-secondary");
    footer.pack_start(&btn_browse, false, false, 0);

    let btn_run = gtk::Button::with_label("Run");
    btn_run.style_context().add_class("mua-run-primary");
    footer.pack_end(&btn_run, false, false, 0);

    let btn_cancel = gtk::Button::with_label("Cancel");
    btn_cancel.style_context().add_class("mua-run-secondary");
    footer.pack_end(&btn_cancel, false, false, 0);

    root.pack_start(&footer, false, false, 0);

    let state = Rc::new(RunWindowState {
        window: window.clone(),
        entry: entry.clone(),
        err_lbl,
        listbox: listbox.clone(),
        chk_term: chk_term.clone(),
        chk_admin: chk_admin.clone(),
        apps: index_desktop_apps(),
        bins: index_path_bins(),
        history: load_history(),
        aliases: quick_aliases(),
        current_items: RefCell::new(Vec::new()),
    });

    {
        let st = state.clone();
        entry.connect_changed(move |e| {
            st.err_lbl.set_visible(false);
            st.refresh_suggestions(&e.text());
        });
    }
    {
        let st = state.clone();
        entry.connect_activate(move |_| st.execute_current());
    }
    {
        let st = state.clone();
        listbox.connect_row_activated(move |_, row| {
            let idx = row.index();
            if idx >= 0 {
                if let Some(it) = st.current_items.borrow().get(idx as usize).cloned() {
                    st.launch_item(&it);
                }
            }
        });
    }
    {
        let st = state.clone();
        btn_run.connect_clicked(move |_| st.execute_current());
    }
    {
        let w = window.clone();
        btn_cancel.connect_clicked(move |_| w.close());
    }
    {
        let w = window.clone();
        let e = entry.clone();
        btn_browse.connect_clicked(move |_| {
            let dlg = gtk::FileChooserDialog::with_buttons(
                Some("Select Application or File to Run"),
                Some(&w),
                gtk::FileChooserAction::Open,
                &[("_Cancel", gtk::ResponseType::Cancel), ("_Select", gtk::ResponseType::Accept)],
            );
            if dlg.run() == gtk::ResponseType::Accept {
                if let Some(path) = dlg.filename() {
                    e.set_text(&shell_quote(&path.to_string_lossy()));
                    e.set_position(-1);
                }
            }
            dlg.close();
        });
    }
    {
        let st = state.clone();
        window.connect_key_press_event(move |w, ev| {
            let key = ev.keyval();
            let mods = ev.state();
            let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
            let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);

            if key == gdk::keys::constants::Escape {
                w.close();
                return glib::Propagation::Stop;
            }
            if (key == gdk::keys::constants::Return || key == gdk::keys::constants::KP_Enter) && ctrl {
                if shift {
                    st.chk_admin.set_active(true);
                } else {
                    st.chk_term.set_active(true);
                }
                st.execute_current();
                return glib::Propagation::Stop;
            }
            if key == gdk::keys::constants::Down {
                st.move_selection(1);
                return glib::Propagation::Stop;
            }
            if key == gdk::keys::constants::Up {
                st.move_selection(-1);
                return glib::Propagation::Stop;
            }
            if key == gdk::keys::constants::Tab {
                if let Some(it) = st.selected_item() {
                    st.entry.set_text(&it.cmd);
                    st.entry.set_position(-1);
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }

    state.refresh_suggestions("");
    window.show_all();
    {
        let w = window.clone();
        let e = entry.clone();
        glib::idle_add_local_once(move || {
            w.present();
            e.grab_focus();
        });
    }

    window
}

fn main() -> glib::ExitCode {
    let app = gtk::Application::new(Some("org.unity78.Run"), gio::ApplicationFlags::FLAGS_NONE);
    let active_win: Rc<RefCell<Option<gtk::ApplicationWindow>>> = Rc::new(RefCell::new(None));

    app.connect_activate(move |gtk_app| {
        if let Some(existing) = active_win.borrow_mut().take() {
            if existing.is_visible() {
                existing.close();
                return;
            }
        }
        let win = build_run_window(gtk_app);
        let slot = active_win.clone();
        win.connect_destroy(move |_| {
            *slot.borrow_mut() = None;
        });
        *active_win.borrow_mut() = Some(win);
    });

    app.run()
}
