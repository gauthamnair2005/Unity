//! Pure-Rust Wayland Global Menu & Canonical Unity 7 HUD Engine (via native GIO D-Bus).
//!
//! Supports ALL Linux/Wayland application menu protocols with ZERO shell forks and ZERO blocking:
//!   1. `org.gtk.Menus` + `org.gtk.Actions`:
//!      - Native Rust MUA apps (`gtk::Application::set_menubar`)
//!      - Python MUA apps (`/org/unity78/menu/window/N` direct Wayland exporter)
//!      - GTK3/GTK4 `GtkApplication` apps (`/<app_id_path>/menus/menubar`)
//!      - GTK3 apps with `GTK_MODULES=appmenu-gtk-module` (`/org/appmenu/gtk/window/N`)
//!   2. `com.canonical.dbusmenu`:
//!      - Qt5/Qt6, KDE, Electron, Chromium, VS Code, LibreOffice, Firefox
//!
//! Matches any focused Wayland `xdg_toplevel` surface to its live Session D-Bus menu tree by
//! Wayland client PID (`GetConnectionUnixProcessID`) + `app_id` with non-blocking background fetch.

use gio::prelude::*;
use glib::{Variant, VariantTy};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub enum MenuInvokeTarget {
    None,
    GtkAction {
        bus_name: String,
        action_path: String,
        action_name: String,
        target_param: Option<String>,
    },
    DbusMenu {
        bus_name: String,
        object_path: String,
        item_id: i32,
    },
    WmAction(String),
    ShellCommand(String),
}

#[derive(Clone, Debug)]
pub struct AppMenuItem {
    pub label: String,
    pub accel: String,
    pub enabled: bool,
    pub is_separator: bool,
    pub children: Vec<AppMenuItem>,
    pub invoke: MenuInvokeTarget,
}

#[derive(Clone, Debug, Default)]
pub struct AppMenuTree {
    pub pid: u32,
    pub app_id: String,
    pub app_title: String,
    pub top_menus: Vec<AppMenuItem>,
}

#[derive(Clone, Debug)]
pub struct HudMatch {
    pub breadcrumb: String,
    pub leaf_label: String,
    pub parent_path: String,
    pub accel: String,
    pub app_badge: String,
    pub score: i32,
    pub invoke: MenuInvokeTarget,
}

/// Strips GTK/Qt `_` and `&` mnemonics cleanly (`_File` -> `File`, `__` -> `_`).
pub fn strip_mnemonic(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' || c == '&' {
            if chars.peek() == Some(&c) {
                out.push(c);
                chars.next();
            }
            // else skip single mnemonic marker
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

/// Formats a GTK accelerator (`<Primary>n`, `<Control><Shift>t`) into clean `Ctrl+N` display text.
pub fn format_accel(raw: &str) -> String {
    if raw.trim().is_empty() {
        return String::new();
    }
    let mut s = raw.trim().to_string();
    for (pat, rep) in [
        ("<Primary>", "Ctrl+"),
        ("<Control>", "Ctrl+"),
        ("<Ctrl>", "Ctrl+"),
        ("<Shift>", "Shift+"),
        ("<Alt>", "Alt+"),
        ("<Super>", "Super+"),
        ("<Meta>", "Super+"),
    ] {
        s = s.replace(pat, rep);
    }
    // Uppercase single trailing letter (e.g. "Ctrl+n" -> "Ctrl+N")
    if let Some(pos) = s.rfind('+') {
        let (prefix, key) = s.split_at(pos + 1);
        if key.len() == 1 {
            return format!("{prefix}{}", key.to_uppercase());
        }
    }
    s
}

/// Unboxes a `v` (variant) wrapper if present.
fn unbox_variant(v: Variant) -> Variant {
    if v.is_type(VariantTy::VARIANT) && v.n_children() > 0 {
        v.child_value(0)
    } else {
        v
    }
}

/// Extracts a `HashMap<String, Variant>` from an `a{sv}` GLib Variant cleanly.
fn parse_sv_dict(dict: &Variant) -> HashMap<String, Variant> {
    let mut out = HashMap::new();
    let n = dict.n_children();
    for i in 0..n {
        let entry = dict.child_value(i);
        if entry.n_children() >= 2 {
            if let Some(k) = entry.child_value(0).str() {
                out.insert(k.to_string(), unbox_variant(entry.child_value(1)));
            }
        }
    }
    out
}

/// Discovers candidate Session D-Bus names for a focused Wayland client's `pid` and `app_id`.
fn find_bus_names_for_client(conn: &gio::DBusConnection, pid: u32, app_id: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut seen = HashSet::new();

    // 1. If app_id looks like a D-Bus well-known name (e.g. org.unity78.Clock), check if owned
    if app_id.contains('.') && !app_id.contains('/') && !app_id.contains(' ') {
        if let Ok(reply) = conn.call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            Some(&(app_id,).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            150,
            gio::Cancellable::NONE,
        ) {
            if reply.child_value(0).get::<bool>().unwrap_or(false) {
                if let Ok(owner) = conn.call_sync(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                    "GetNameOwner",
                    Some(&(app_id,).to_variant()),
                    None,
                    gio::DBusCallFlags::NONE,
                    150,
                    gio::Cancellable::NONE,
                ) {
                    if let Some(own) = owner.child_value(0).str() {
                        if seen.insert(own.to_string()) {
                            names.push(own.to_string());
                        }
                    }
                }
            }
        }
    }

    // 2. Match exact client PID across all active unique Session D-Bus connections
    if pid > 0 {
        if let Ok(reply) = conn.call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "ListNames",
            None,
            None,
            gio::DBusCallFlags::NONE,
            250,
            gio::Cancellable::NONE,
        ) {
            let list = reply.child_value(0);
            for i in 0..list.n_children() {
                if let Some(name) = list.child_value(i).str() {
                    if !name.starts_with(':') {
                        continue;
                    }
                    if let Ok(pid_rep) = conn.call_sync(
                        Some("org.freedesktop.DBus"),
                        "/org/freedesktop/DBus",
                        "org.freedesktop.DBus",
                        "GetConnectionUnixProcessID",
                        Some(&(name,).to_variant()),
                        None,
                        gio::DBusCallFlags::NONE,
                        100,
                        gio::Cancellable::NONE,
                    ) {
                        if pid_rep.child_value(0).get::<u32>() == Some(pid) {
                            if seen.insert(name.to_string()) {
                                names.push(name.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    names
}

/// Parses XML from `Introspect` to extract `<node name="..."/>` children and check interfaces.
fn introspect_path(
    conn: &gio::DBusConnection,
    bus_name: &str,
    path: &str,
) -> Option<(bool, bool, Vec<String>)> {
    let reply = conn
        .call_sync(
            Some(bus_name),
            path,
            "org.freedesktop.DBus.Introspectable",
            "Introspect",
            None,
            None,
            gio::DBusCallFlags::NONE,
            150,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let xml = reply.child_value(0).str()?.to_string();
    let has_gtk_menus = xml.contains("interface name=\"org.gtk.Menus\"")
        || xml.contains("interface name='org.gtk.Menus'");
    let has_dbusmenu = xml.contains("interface name=\"com.canonical.dbusmenu\"")
        || xml.contains("interface name='com.canonical.dbusmenu'");

    let mut children = Vec::new();
    let mut rest = xml.as_str();
    while let Some(idx) = rest.find("<node") {
        rest = &rest[idx + 5..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        if let Some(nidx) = tag.find("name=") {
            let after = &tag[nidx + 5..];
            let quote = after.chars().next().unwrap_or('"');
            if quote == '"' || quote == '\'' {
                let inner = &after[1..];
                if let Some(qend) = inner.find(quote) {
                    let cname = &inner[..qend];
                    if !cname.is_empty() && !cname.starts_with('/') {
                        children.push(cname.to_string());
                    }
                }
            }
        }
        rest = &rest[end + 1..];
    }
    Some((has_gtk_menus, has_dbusmenu, children))
}

/// Recursively builds an `AppMenuItem` list from `org.gtk.Menus.Start` group data.
fn build_gtk_menu_items(
    groups: &HashMap<(u32, u32), Vec<HashMap<String, Variant>>>,
    group_id: u32,
    menu_id: u32,
    bus_name: &str,
    default_action_path: &str,
    app_action_path: &str,
    win_action_path: &str,
    depth: usize,
) -> Vec<AppMenuItem> {
    if depth > 6 {
        return Vec::new();
    }
    let Some(entries) = groups.get(&(group_id, menu_id)) else {
        return Vec::new();
    };
    let mut out: Vec<AppMenuItem> = Vec::new();
    for props in entries {
        // Inline `:section` (adds separator between non-empty sections)
        if let Some(sec_v) = props.get(":section") {
            if sec_v.n_children() >= 2 {
                let sg = sec_v.child_value(0).get::<u32>().unwrap_or(0);
                let sm = sec_v.child_value(1).get::<u32>().unwrap_or(0);
                let sec_items = build_gtk_menu_items(
                    groups,
                    sg,
                    sm,
                    bus_name,
                    default_action_path,
                    app_action_path,
                    win_action_path,
                    depth + 1,
                );
                if !sec_items.is_empty() {
                    if !out.is_empty() && !out.last().map(|i| i.is_separator).unwrap_or(false) {
                        out.push(AppMenuItem {
                            label: String::new(),
                            accel: String::new(),
                            enabled: false,
                            is_separator: true,
                            children: Vec::new(),
                            invoke: MenuInvokeTarget::None,
                        });
                    }
                    out.extend(sec_items);
                }
            }
            continue;
        }

        let raw_label = props
            .get("label")
            .and_then(|v| v.str())
            .unwrap_or("")
            .to_string();
        let label = strip_mnemonic(&raw_label);

        let raw_accel = props
            .get("accel")
            .and_then(|v| v.str())
            .unwrap_or("");
        let accel = format_accel(raw_accel);

        // Nested `:submenu`
        let mut children = Vec::new();
        if let Some(sub_v) = props.get(":submenu") {
            if sub_v.n_children() >= 2 {
                let sg = sub_v.child_value(0).get::<u32>().unwrap_or(0);
                let sm = sub_v.child_value(1).get::<u32>().unwrap_or(0);
                children = build_gtk_menu_items(
                    groups,
                    sg,
                    sm,
                    bus_name,
                    default_action_path,
                    app_action_path,
                    win_action_path,
                    depth + 1,
                );
            }
        }

        let invoke = if let Some(act_full) = props.get("action").and_then(|v| v.str()) {
            let (apath, aname) = if let Some(stripped) = act_full.strip_prefix("app.") {
                (app_action_path.to_string(), stripped.to_string())
            } else if let Some(stripped) = act_full.strip_prefix("win.") {
                (win_action_path.to_string(), stripped.to_string())
            } else if let Some(stripped) = act_full.strip_prefix("unity.") {
                (default_action_path.to_string(), stripped.to_string())
            } else if let Some((_, stripped)) = act_full.split_once('.') {
                (default_action_path.to_string(), stripped.to_string())
            } else {
                (default_action_path.to_string(), act_full.to_string())
            };
            let target_param = props.get("target").and_then(|v| v.str()).map(|s| s.to_string());
            MenuInvokeTarget::GtkAction {
                bus_name: bus_name.to_string(),
                action_path: apath,
                action_name: aname,
                target_param,
            }
        } else {
            MenuInvokeTarget::None
        };

        if !label.is_empty() || !children.is_empty() {
            out.push(AppMenuItem {
                label,
                accel,
                enabled: true,
                is_separator: false,
                children,
                invoke,
            });
        }
    }
    out
}

/// Fetches a live `org.gtk.Menus` tree from `(bus_name, menu_path)`.
fn fetch_gtk_menus(
    conn: &gio::DBusConnection,
    bus_name: &str,
    menu_path: &str,
    app_root: &str,
) -> Option<Vec<AppMenuItem>> {
    let sub_ids: Vec<u32> = (0..32).collect();
    let reply = conn
        .call_sync(
            Some(bus_name),
            menu_path,
            "org.gtk.Menus",
            "Start",
            Some(&(sub_ids.clone(),).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            300,
            gio::Cancellable::NONE,
        )
        .ok()?;

    // Unsubscribe cleanly right away so the client doesn't keep stale subscriptions
    let _ = conn.call_sync(
        Some(bus_name),
        menu_path,
        "org.gtk.Menus",
        "End",
        Some(&(sub_ids,).to_variant()),
        None,
        gio::DBusCallFlags::NONE,
        120,
        gio::Cancellable::NONE,
    );

    let arr = reply.child_value(0);
    let mut groups: HashMap<(u32, u32), Vec<HashMap<String, Variant>>> = HashMap::new();
    for i in 0..arr.n_children() {
        let tup = arr.child_value(i);
        if tup.n_children() < 3 {
            continue;
        }
        let gid = tup.child_value(0).get::<u32>().unwrap_or(0);
        let mid = tup.child_value(1).get::<u32>().unwrap_or(0);
        let items_arr = tup.child_value(2);
        let mut parsed = Vec::new();
        for j in 0..items_arr.n_children() {
            parsed.push(parse_sv_dict(&items_arr.child_value(j)));
        }
        groups.insert((gid, mid), parsed);
    }
    if groups.is_empty() {
        return None;
    }

    let app_action_path = if menu_path.starts_with("/org/unity78/menu/")
        || menu_path.starts_with("/org/appmenu/gtk/")
    {
        menu_path.to_string()
    } else if let Some(prefix) = menu_path.strip_suffix("/menus/menubar") {
        prefix.to_string()
    } else if let Some(prefix) = menu_path.strip_suffix("/menus/appmenu") {
        prefix.to_string()
    } else {
        app_root.to_string()
    };
    let win_action_path = if menu_path.starts_with("/org/unity78/menu/")
        || menu_path.starts_with("/org/appmenu/gtk/")
    {
        menu_path.to_string()
    } else {
        format!("{}/window/1", app_action_path.trim_end_matches('/'))
    };

    let mut top = build_gtk_menu_items(
        &groups,
        0,
        0,
        bus_name,
        menu_path,
        &app_action_path,
        &win_action_path,
        0,
    );
    // Filter out pure separators at top level
    top.retain(|m| !m.is_separator && !m.label.is_empty());
    if top.is_empty() {
        None
    } else {
        Some(top)
    }
}

/// Recursively parses a `com.canonical.dbusmenu` `(ia{sv}av)` node into `AppMenuItem`.
fn parse_dbusmenu_node(
    node: &Variant,
    bus_name: &str,
    object_path: &str,
    depth: usize,
) -> Option<AppMenuItem> {
    if depth > 6 || node.n_children() < 3 {
        return None;
    }
    let id = node.child_value(0).get::<i32>().unwrap_or(0);
    let props = parse_sv_dict(&node.child_value(1));
    let visible = props.get("visible").and_then(|v| v.get::<bool>()).unwrap_or(true);
    if !visible {
        return None;
    }
    let item_type = props.get("type").and_then(|v| v.str()).unwrap_or("standard");
    if item_type == "separator" {
        return Some(AppMenuItem {
            label: String::new(),
            accel: String::new(),
            enabled: false,
            is_separator: true,
            children: Vec::new(),
            invoke: MenuInvokeTarget::None,
        });
    }
    let raw_label = props.get("label").and_then(|v| v.str()).unwrap_or("");
    let label = strip_mnemonic(raw_label);
    let enabled = props.get("enabled").and_then(|v| v.get::<bool>()).unwrap_or(true);

    let mut accel = String::new();
    if let Some(sc_v) = props.get("shortcut") {
        if sc_v.n_children() > 0 {
            let first = sc_v.child_value(0);
            let mut parts = Vec::new();
            for k in 0..first.n_children() {
                if let Some(tok) = first.child_value(k).str() {
                    let clean = match tok {
                        "Control" => "Ctrl",
                        other => other,
                    };
                    parts.push(clean.to_string());
                }
            }
            accel = parts.join("+");
        }
    }

    let children_arr = node.child_value(2);
    let mut children = Vec::new();
    for i in 0..children_arr.n_children() {
        let ch = unbox_variant(children_arr.child_value(i));
        if let Some(parsed) = parse_dbusmenu_node(&ch, bus_name, object_path, depth + 1) {
            children.push(parsed);
        }
    }

    if label.is_empty() && children.is_empty() {
        return None;
    }
    Some(AppMenuItem {
        label,
        accel,
        enabled,
        is_separator: false,
        children,
        invoke: MenuInvokeTarget::DbusMenu {
            bus_name: bus_name.to_string(),
            object_path: object_path.to_string(),
            item_id: id,
        },
    })
}

/// Fetches a live `com.canonical.dbusmenu` tree from `(bus_name, object_path)`.
fn fetch_dbusmenu(
    conn: &gio::DBusConnection,
    bus_name: &str,
    object_path: &str,
) -> Option<Vec<AppMenuItem>> {
    let props: Vec<&str> = vec![
        "label",
        "enabled",
        "visible",
        "type",
        "children-display",
        "shortcut",
    ];
    let reply = conn
        .call_sync(
            Some(bus_name),
            object_path,
            "com.canonical.dbusmenu",
            "GetLayout",
            Some(&(0i32, -1i32, props).to_variant()),
            None,
            gio::DBusCallFlags::NONE,
            300,
            gio::Cancellable::NONE,
        )
        .ok()?;
    if reply.n_children() < 2 {
        return None;
    }
    let root = reply.child_value(1);
    if root.n_children() < 3 {
        return None;
    }
    let children_arr = root.child_value(2);
    let mut top = Vec::new();
    for i in 0..children_arr.n_children() {
        let ch = unbox_variant(children_arr.child_value(i));
        if let Some(item) = parse_dbusmenu_node(&ch, bus_name, object_path, 0) {
            if !item.is_separator && !item.label.is_empty() {
                top.push(item);
            }
        }
    }
    if top.is_empty() {
        None
    } else {
        Some(top)
    }
}

/// Discovers and fetches the live Global Menu tree for any focused Wayland window `(pid, app_id, title)`.
/// Safe to run on a background thread (never blocks compositor rendering).
pub fn fetch_app_menu_for_window(pid: u32, app_id: &str, app_title: &str) -> AppMenuTree {
    let mut tree = AppMenuTree {
        pid,
        app_id: app_id.to_string(),
        app_title: app_title.to_string(),
        top_menus: Vec::new(),
    };
    let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return tree;
    };

    let bus_names = find_bus_names_for_client(&conn, pid, app_id);
    if bus_names.is_empty() {
        return tree;
    }

    let app_root = if !app_id.is_empty() && app_id.contains('.') {
        format!("/{}", app_id.replace('.', "/").replace('-', "_"))
    } else {
        String::new()
    };

    for bus in &bus_names {
        // 1. Fast direct probes for org.gtk.Menus (Python MUA, appmenu-gtk-module, Rust MUA / GTK3 / GTK4)
        let mut gtk_candidates: Vec<String> = vec![
            "/org/unity78/menu/window/0".into(),
            "/org/unity78/menu/window/1".into(),
            "/org/appmenu/gtk/window/0".into(),
            "/org/appmenu/gtk/window/1".into(),
        ];
        if !app_root.is_empty() {
            gtk_candidates.push(format!("{app_root}/menus/menubar"));
            gtk_candidates.push(format!("{app_root}/menus/appmenu"));
        }
        for path in &gtk_candidates {
            if let Some(items) = fetch_gtk_menus(&conn, bus, path, &app_root) {
                tree.top_menus = items;
                return tree;
            }
        }

        // 2. Fast direct probes for com.canonical.dbusmenu (Qt5/Qt6, Electron, LibreOffice, Firefox)
        for path in ["/MenuBar", "/MenuBar/1", "/com/canonical/menu/0", "/com/canonical/menu/1"] {
            if let Some(items) = fetch_dbusmenu(&conn, bus, path) {
                tree.top_menus = items;
                return tree;
            }
        }

        // 3. Lightweight bounded D-Bus Introspection fallback (depth <= 6, max 48 nodes)
        let mut queue: Vec<(String, usize)> = vec![("/".into(), 0)];
        let mut visited = 0usize;
        while let Some((path, depth)) = queue.pop() {
            if visited >= 48 {
                break;
            }
            visited += 1;
            let Some((has_gtk, has_dm, kids)) = introspect_path(&conn, bus, &path) else {
                continue;
            };
            if has_gtk {
                if let Some(items) = fetch_gtk_menus(&conn, bus, &path, &app_root) {
                    tree.top_menus = items;
                    return tree;
                }
            }
            if has_dm {
                if let Some(items) = fetch_dbusmenu(&conn, bus, &path) {
                    tree.top_menus = items;
                    return tree;
                }
            }
            if depth < 6 {
                for k in kids {
                    // Skip irrelevant GNOME/ATK/a11y subtrees
                    if k == "a11y" || (k == "org" && path != "/") {
                        continue;
                    }
                    let next = if path == "/" {
                        format!("/{k}")
                    } else {
                        format!("{path}/{k}")
                    };
                    queue.push((next, depth + 1));
                }
            }
        }
    }

    tree
}

/// Executes a D-Bus menu action asynchronously on a background thread (never stalls compositor).
pub fn invoke_dbus_menu_target(target: MenuInvokeTarget) {
    match target {
        MenuInvokeTarget::GtkAction {
            bus_name,
            action_path,
            action_name,
            target_param,
        } => {
            std::thread::spawn(move || {
                let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
                    return;
                };
                let param_vec: Vec<Variant> = match target_param {
                    Some(s) => vec![s.to_variant()],
                    None => Vec::new(),
                };
                let empty_dict: HashMap<String, Variant> = HashMap::new();
                let args = (action_name, param_vec, empty_dict).to_variant();
                let _ = conn.call_sync(
                    Some(&bus_name),
                    &action_path,
                    "org.gtk.Actions",
                    "Activate",
                    Some(&args),
                    None,
                    gio::DBusCallFlags::NONE,
                    800,
                    gio::Cancellable::NONE,
                );
            });
        }
        MenuInvokeTarget::DbusMenu {
            bus_name,
            object_path,
            item_id,
        } => {
            std::thread::spawn(move || {
                let Ok(conn) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
                    return;
                };
                let args = (item_id, "clicked", "".to_variant(), 0u32).to_variant();
                let _ = conn.call_sync(
                    Some(&bus_name),
                    &object_path,
                    "com.canonical.dbusmenu",
                    "Event",
                    Some(&args),
                    None,
                    gio::DBusCallFlags::NONE,
                    800,
                    gio::Cancellable::NONE,
                );
            });
        }
        _ => {}
    }
}

/// Flattens an `AppMenuTree` into searchable breadcrumb leaves for Canonical Unity 7 HUD.
fn collect_hud_leaves(
    items: &[AppMenuItem],
    prefix: &[String],
    app_badge: &str,
    out: &mut Vec<HudMatch>,
) {
    for item in items {
        if item.is_separator || !item.enabled || item.label.is_empty() {
            continue;
        }
        if !item.children.is_empty() {
            let mut next = prefix.to_vec();
            next.push(item.label.clone());
            collect_hud_leaves(&item.children, &next, app_badge, out);
        } else if !matches!(item.invoke, MenuInvokeTarget::None) {
            let parent_path = prefix.join(" › ");
            let breadcrumb = if parent_path.is_empty() {
                item.label.clone()
            } else {
                format!("{parent_path} › {}", item.label)
            };
            out.push(HudMatch {
                breadcrumb,
                leaf_label: item.label.clone(),
                parent_path,
                accel: item.accel.clone(),
                app_badge: app_badge.to_string(),
                score: 0,
                invoke: item.invoke.clone(),
            });
        }
    }
}

/// Computes fuzzy relevance score for a HUD entry against `query` (higher is better; `None` = no match).
fn fuzzy_hud_score(query_lower: &str, leaf: &str, full_breadcrumb: &str, is_app_menu: bool) -> Option<i32> {
    let base_bonus = if is_app_menu { 500 } else { 0 };
    if query_lower.is_empty() {
        return Some(base_bonus + 10);
    }
    let leaf_l = leaf.to_lowercase();
    let full_l = full_breadcrumb.to_lowercase();

    // Exact leaf match
    if leaf_l == query_lower {
        return Some(base_bonus + 400);
    }
    // Leaf starts with query
    if leaf_l.starts_with(query_lower) {
        return Some(base_bonus + 320 - (leaf_l.len() as i32).min(60));
    }
    // Word prefix match inside leaf
    if leaf_l.split_whitespace().any(|w| w.starts_with(query_lower)) {
        return Some(base_bonus + 260);
    }
    // Substring in leaf
    if leaf_l.contains(query_lower) {
        return Some(base_bonus + 200);
    }
    // All query tokens appear in full breadcrumb (e.g. "file new" -> "File › New Window")
    let tokens: Vec<&str> = query_lower.split_whitespace().collect();
    if tokens.len() > 1 && tokens.iter().all(|t| full_l.contains(t)) {
        return Some(base_bonus + 180);
    }
    // Substring in full breadcrumb
    if full_l.contains(query_lower) {
        return Some(base_bonus + 140);
    }
    // Ordered subsequence fuzzy match (e.g. "nw" -> "New Window")
    let mut qi = query_lower.chars().peekable();
    let mut gaps = 0i32;
    for ch in full_l.chars() {
        if qi.peek() == Some(&ch) {
            qi.next();
        } else {
            gaps += 1;
        }
    }
    if qi.peek().is_none() {
        return Some((base_bonus + 90 - gaps.min(80)).max(1));
    }
    None
}

/// Builds ranked HUD search results prioritizing the focused app's REAL exported Global Menu first,
/// followed by Window & Unity Shell commands when relevant.
pub fn search_hud_items(
    menu_tree: &AppMenuTree,
    has_focused_window: bool,
    query: &str,
) -> Vec<HudMatch> {
    let ql = query.trim().to_lowercase();
    let app_badge = if !menu_tree.app_title.is_empty() {
        menu_tree.app_title.clone()
    } else {
        "Application".to_string()
    };

    let mut raw_app_items = Vec::new();
    collect_hud_leaves(&menu_tree.top_menus, &[], &app_badge, &mut raw_app_items);

    let mut scored: Vec<HudMatch> = Vec::new();
    for mut item in raw_app_items {
        if let Some(sc) = fuzzy_hud_score(&ql, &item.leaf_label, &item.breadcrumb, true) {
            item.score = sc;
            scored.push(item);
        }
    }

    // Window & Unity Shell fallback commands (ranked below the focused app's real menus!)
    let mut sys_items: Vec<(String, String, String, MenuInvokeTarget)> = Vec::new();
    if has_focused_window {
        sys_items.push(("Window".into(), "Maximize / Restore".into(), "Super+Up".into(), MenuInvokeTarget::WmAction("toggle-max".into())));
        sys_items.push(("Window".into(), "Snap Left Half".into(), "Super+Left".into(), MenuInvokeTarget::WmAction("snap-left".into())));
        sys_items.push(("Window".into(), "Snap Right Half".into(), "Super+Right".into(), MenuInvokeTarget::WmAction("snap-right".into())));
        sys_items.push(("Window".into(), "Close Window".into(), "Alt+F4".into(), MenuInvokeTarget::WmAction("close-focused".into())));
    }
    sys_items.extend([
        ("System Settings".into(), "Appearance & Wallpaper".into(), String::new(), MenuInvokeTarget::ShellCommand("/opt/unity-7.8/bin/unity-control-center appearance".into())),
        ("System Settings".into(), "Displays".into(), String::new(), MenuInvokeTarget::ShellCommand("/opt/unity-7.8/bin/unity-control-center display".into())),
        ("System Settings".into(), "Network & Wi-Fi".into(), String::new(), MenuInvokeTarget::ShellCommand("/opt/unity-7.8/bin/unity-control-center network".into())),
        ("System Settings".into(), "Sound".into(), String::new(), MenuInvokeTarget::ShellCommand("/opt/unity-7.8/bin/unity-control-center sound".into())),
        ("System Settings".into(), "Power".into(), String::new(), MenuInvokeTarget::ShellCommand("/opt/unity-7.8/bin/unity-control-center power".into())),
        ("Unity".into(), "Show Desktop".into(), "Super+D".into(), MenuInvokeTarget::WmAction("show-desktop".into())),
        ("Unity".into(), "Workspace Switcher (Expo)".into(), "Super+S".into(), MenuInvokeTarget::WmAction("toggle-expo".into())),
        ("Unity".into(), "Lock Screen".into(), "Super+L".into(), MenuInvokeTarget::WmAction("lock-screen".into())),
        ("Unity".into(), "Log Out".into(), String::new(), MenuInvokeTarget::WmAction("logout".into())),
    ]);

    for (parent, leaf, accel, inv) in sys_items {
        let crumb = format!("{parent} › {leaf}");
        if let Some(sc) = fuzzy_hud_score(&ql, &leaf, &crumb, false) {
            scored.push(HudMatch {
                breadcrumb: crumb,
                leaf_label: leaf,
                parent_path: parent,
                accel,
                app_badge: "Unity".to_string(),
                score: sc,
                invoke: inv,
            });
        }
    }

    scored.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.breadcrumb.cmp(&b.breadcrumb)));
    scored.truncate(7);
    scored
}
