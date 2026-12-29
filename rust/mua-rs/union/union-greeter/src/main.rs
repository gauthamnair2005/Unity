//! Union Greeter (`union-greeter`) — Native Pure-Wayland Unity 7.8 MUA Login Screen in Rust.
//! Connects to `union-dm` over `/run/union/union.sock` (or runs safely in `--preview` mode
//! on the active desktop with real users & sessions).

use cairo::{ImageSurface, LinearGradient, Operator, RadialGradient};
use gdk_pixbuf::Pixbuf;
use gtk::prelude::*;
use mua_chameleon::ChameleonEngine;
use std::cell::RefCell;
use std::collections::HashSet;
use std::f64::consts::PI;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Debug)]
struct GreeterUser {
    username: String,
    real_name: String,
    avatar: String,
}

#[derive(Clone, Debug)]
struct GreeterSession {
    id: String,
    name: String,
    session_type: String,
}

struct GreeterData {
    hostname: String,
    os_name: String,
    background: String,
    users: Vec<GreeterUser>,
    sessions: Vec<GreeterSession>,
    selected_user: usize,
    selected_session: usize,
    socket_path: Option<String>,
    preview_mode: bool,
}

fn ipc_request(sock_path: &str, payload: &serde_json::Value) -> Result<serde_json::Value, String> {
    let mut stream = UnixStream::connect(sock_path).map_err(|e| format!("IPC connect failed: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    writeln!(stream, "{payload}").map_err(|e| format!("IPC write failed: {e}"))?;
    stream.flush().map_err(|e| format!("IPC flush failed: {e}"))?;
    let mut line = String::new();
    let mut reader = BufReader::new(stream);
    reader.read_line(&mut line).map_err(|e| format!("IPC read failed: {e}"))?;
    serde_json::from_str(&line).map_err(|e| format!("Invalid IPC JSON: {e}"))
}

fn local_discover_users() -> Vec<GreeterUser> {
    let mut out = Vec::new();
    if let Ok(raw) = fs::read_to_string("/etc/passwd") {
        for line in raw.lines() {
            let p: Vec<&str> = line.split(':').collect();
            if p.len() < 7 {
                continue;
            }
            let Ok(uid) = p[2].parse::<u32>() else { continue };
            if !(1000..65534).contains(&uid) {
                continue;
            }
            if p[6].ends_with("nologin") || p[6].ends_with("/false") {
                continue;
            }
            let username = p[0].to_string();
            let gecos = p[4].split(',').next().unwrap_or("").trim();
            let real_name = if gecos.is_empty() { username.clone() } else { gecos.to_string() };
            let home = p[5];
            let mut avatar = String::new();
            for c in [
                format!("{home}/.face"),
                format!("{home}/.face.icon"),
                format!("/var/lib/AccountsService/icons/{username}"),
            ] {
                if Path::new(&c).is_file() {
                    avatar = c;
                    break;
                }
            }
            out.push(GreeterUser { username, real_name, avatar });
        }
    }
    if out.is_empty() {
        out.push(GreeterUser {
            username: std::env::var("USER").unwrap_or_else(|_| "user".into()),
            real_name: "Unity User".into(),
            avatar: String::new(),
        });
    }
    out
}

fn local_discover_sessions() -> Vec<GreeterSession> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (dir, stype) in [
        ("/opt/unity-7.8/share/wayland-sessions", "wayland"),
        ("/usr/share/wayland-sessions", "wayland"),
        ("/opt/unity-7.8/share/xsessions", "x11"),
        ("/usr/share/xsessions", "x11"),
    ] {
        let Ok(rd) = fs::read_dir(dir) else { continue };
        let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            if p.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&p) else { continue };
            let mut name = String::new();
            let mut hidden = false;
            for l in raw.lines() {
                if let Some((k, v)) = l.trim().split_once('=') {
                    if k.trim() == "Name" && name.is_empty() {
                        name = v.trim().to_string();
                    } else if matches!(k.trim(), "Hidden" | "NoDisplay") && v.trim().eq_ignore_ascii_case("true") {
                        hidden = true;
                    }
                }
            }
            if !hidden && !name.is_empty() {
                let id = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                if seen.insert(format!("{stype}:{id}")) {
                    out.push(GreeterSession {
                        id,
                        name,
                        session_type: stype.to_string(),
                    });
                }
            }
        }
    }
    out.sort_by_key(|s| {
        let r = if s.id == "unity-7.8-unite" {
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
        (r, s.name.to_lowercase())
    });
    if out.is_empty() {
        out.push(GreeterSession {
            id: "unity-7.8-unite".into(),
            name: "Unity 7.8 (Unite Pure Wayland)".into(),
            session_type: "wayland".into(),
        });
    }
    out
}

fn load_greeter_data(socket_path: Option<String>, preview_mode: bool) -> GreeterData {
    let mut hostname = fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|_| "unity".into());
    let mut os_name = "Ubuntu Unity 7.8".to_string();
    if let Ok(raw) = fs::read_to_string("/etc/os-release") {
        for l in raw.lines() {
            if let Some(v) = l.strip_prefix("PRETTY_NAME=") {
                os_name = v.trim().trim_matches('"').to_string();
                break;
            }
        }
    }

    if let Some(ref sp) = socket_path {
        if let Ok(resp) = ipc_request(sp, &serde_json::json!({"op": "hello"})) {
            if resp.get("ok").and_then(|v| v.as_bool()) == Some(true) {
                if let Some(h) = resp.get("hostname").and_then(|v| v.as_str()) {
                    hostname = h.to_string();
                }
                if let Some(o) = resp.get("os_name").and_then(|v| v.as_str()) {
                    os_name = o.to_string();
                }
                let background = resp
                    .get("background")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let users: Vec<GreeterUser> = resp
                    .get("users")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|u| {
                                Some(GreeterUser {
                                    username: u.get("username")?.as_str()?.to_string(),
                                    real_name: u.get("real_name").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                    avatar: u.get("avatar").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let sessions: Vec<GreeterSession> = resp
                    .get("sessions")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|s| {
                                Some(GreeterSession {
                                    id: s.get("id")?.as_str()?.to_string(),
                                    name: s.get("name")?.as_str()?.to_string(),
                                    session_type: s.get("type").and_then(|v| v.as_str()).unwrap_or("wayland").to_string(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let def_id = resp.get("default_session").and_then(|v| v.as_str()).unwrap_or("unity-7.8-unite");
                let sel_sess = sessions.iter().position(|s| s.id == def_id).unwrap_or(0);
                return GreeterData {
                    hostname,
                    os_name,
                    background,
                    users: if users.is_empty() { local_discover_users() } else { users },
                    sessions: if sessions.is_empty() { local_discover_sessions() } else { sessions },
                    selected_user: 0,
                    selected_session: sel_sess,
                    socket_path,
                    preview_mode,
                };
            }
        }
    }

    GreeterData {
        hostname,
        os_name,
        background: String::new(),
        users: local_discover_users(),
        sessions: local_discover_sessions(),
        selected_user: 0,
        selected_session: 0,
        socket_path,
        preview_mode,
    }
}

fn load_wallpaper_pixbuf(override_path: &str) -> Option<Pixbuf> {
    if !override_path.is_empty() && Path::new(override_path).is_file() {
        if let Ok(pb) = Pixbuf::from_file(override_path) {
            return Some(pb);
        }
    }
    if let Ok(out) = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.background", "picture-uri"])
        .output()
    {
        let raw = String::from_utf8_lossy(&out.stdout).trim().trim_matches('\'').to_string();
        let p = raw.strip_prefix("file://").unwrap_or(&raw).replace("%20", " ");
        if !p.is_empty() && Path::new(&p).is_file() {
            if let Ok(pb) = Pixbuf::from_file(&p) {
                return Some(pb);
            }
        }
    }
    for cand in [
        "/usr/share/backgrounds/warty-final-ubuntu.png",
        "/usr/share/backgrounds/ubuntu-default-greyscale-wallpaper.png",
    ] {
        if Path::new(cand).is_file() {
            if let Ok(pb) = Pixbuf::from_file(cand) {
                return Some(pb);
            }
        }
    }
    None
}

fn load_sheen() -> Option<ImageSurface> {
    let p = "/opt/unity-7.8/share/unity/icons/dash_sheen.png";
    File::open(p).ok().and_then(|mut f| ImageSurface::create_from_png(&mut f).ok())
}

fn install_union_greeter_css() {
    let css = r#"
    .union-topbar {
        background-color: rgba(20, 14, 22, 0.62);
        border-bottom: 1px solid rgba(255, 255, 255, 0.14);
        padding: 2px 14px;
    }
    .union-topbar-title {
        color: rgba(255, 255, 255, 0.92);
        font-weight: 700;
        font-size: 12px;
    }
    .union-topbar-clock {
        color: #FFFFFF;
        font-weight: 600;
        font-size: 12.5px;
    }
    .union-topbar-btn {
        background: rgba(255, 255, 255, 0.08);
        border: 1px solid rgba(255, 255, 255, 0.14);
        border-radius: 5px;
        color: #FFFFFF;
        padding: 2px 10px;
        min-height: 22px;
        font-size: 11.5px;
    }
    .union-topbar-btn:hover {
        background: rgba(255, 255, 255, 0.18);
    }
    .union-card {
        background-color: rgba(24, 16, 26, 0.68);
        border: 1px solid rgba(255, 255, 255, 0.22);
        border-radius: 14px;
        padding: 28px 30px;
        box-shadow: 0 18px 48px rgba(0, 0, 0, 0.55);
    }
    .union-user-name {
        color: #FFFFFF;
        font-size: 21px;
        font-weight: 300;
    }
    .union-user-sub {
        color: rgba(255, 255, 255, 0.66);
        font-size: 12px;
    }
    .union-entry {
        background: rgba(0, 0, 0, 0.34);
        border: 1px solid rgba(255, 255, 255, 0.28);
        border-radius: 7px;
        color: #FFFFFF;
        padding: 8px 12px;
        font-size: 13.5px;
        min-height: 22px;
    }
    .union-entry:focus {
        border-color: @mua_accent;
    }
    .union-login-btn {
        background: @mua_accent;
        border: 1px solid rgba(255, 255, 255, 0.26);
        border-radius: 7px;
        color: #FFFFFF;
        font-weight: 700;
        padding: 8px 18px;
        min-height: 22px;
    }
    .union-login-btn:hover {
        background: @mua_accent_hover;
    }
    .union-user-chip {
        background: rgba(255, 255, 255, 0.10);
        border: 1px solid rgba(255, 255, 255, 0.18);
        border-radius: 14px;
        color: rgba(255, 255, 255, 0.88);
        padding: 3px 11px;
        font-size: 11.5px;
    }
    .union-user-chip.selected {
        background: @mua_accent;
        border-color: rgba(255, 255, 255, 0.35);
        color: #FFFFFF;
        font-weight: 700;
    }
    .union-error {
        color: #FF8A7A;
        font-size: 12px;
        font-weight: 600;
    }
    .union-status-ok {
        color: #8CF0A8;
        font-size: 12px;
        font-weight: 600;
    }
    .union-footer-pill {
        background: rgba(16, 12, 18, 0.52);
        border: 1px solid rgba(255, 255, 255, 0.14);
        border-radius: 14px;
        color: rgba(255, 255, 255, 0.78);
        padding: 4px 14px;
        font-size: 11.5px;
    }
    "#;
    let prov = gtk::CssProvider::new();
    let _ = prov.load_from_data(css.as_bytes());
    if let Some(scr) = gdk::Screen::default() {
        gtk::StyleContext::add_provider_for_screen(&scr, &prov, gtk::STYLE_PROVIDER_PRIORITY_USER + 20);
    }
}

fn draw_avatar_widget(
    da: &gtk::DrawingArea,
    cr: &cairo::Context,
    user: &GreeterUser,
    accent: (f64, f64, f64),
) {
    let w = da.allocated_width() as f64;
    let h = da.allocated_height() as f64;
    let r = (w.min(h) / 2.0) - 3.0;
    let cx = w / 2.0;
    let cy = h / 2.0;

    let _ = cr.save();
    cr.arc(cx, cy, r, 0.0, 2.0 * PI);
    cr.clip();

    let mut drew_img = false;
    if !user.avatar.is_empty() {
        if let Ok(pb) = Pixbuf::from_file_at_scale(&user.avatar, (r * 2.0) as i32, (r * 2.0) as i32, true) {
            let ox = cx - pb.width() as f64 / 2.0;
            let oy = cy - pb.height() as f64 / 2.0;
            gdk::prelude::GdkContextExt::set_source_pixbuf(cr, &pb, ox, oy);
            let _ = cr.paint();
            drew_img = true;
        }
    }
    if !drew_img {
        let g = LinearGradient::new(0.0, 0.0, w, h);
        g.add_color_stop_rgba(0.0, accent.0 * 0.85, accent.1 * 0.85, accent.2 * 0.85, 0.92);
        g.add_color_stop_rgba(1.0, accent.0 * 0.45, accent.1 * 0.45, accent.2 * 0.45, 0.96);
        let _ = cr.set_source(&g);
        let _ = cr.paint();

        let initials: String = user
            .real_name
            .split_whitespace()
            .filter_map(|w| w.chars().next())
            .take(2)
            .collect::<String>()
            .to_uppercase();
        let text = if initials.is_empty() { "U".to_string() } else { initials };
        cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(32.0);
        if let Ok(ext) = cr.text_extents(&text) {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
            cr.move_to(cx - ext.width() / 2.0 - ext.x_bearing(), cy - ext.height() / 2.0 - ext.y_bearing());
            let _ = cr.show_text(&text);
        }
    }
    let _ = cr.restore();

    // Crisp outer glass ring
    cr.arc(cx, cy, r + 1.0, 0.0, 2.0 * PI);
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.48);
    cr.set_line_width(2.0);
    let _ = cr.stroke();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("union-greeter 7.8.1 (Union Pure-Wayland Unity 7.8 MUA Greeter)");
        return;
    }

    let preview_mode = args.iter().any(|a| a == "--preview");
    let force_fullscreen = args.iter().any(|a| a == "--fullscreen") || !preview_mode;
    let socket_path = args
        .iter()
        .position(|a| a == "--socket")
        .and_then(|i| args.get(i + 1))
        .cloned();

    gtk::init().expect("Failed to initialize GTK3 for Union Greeter");

    let chameleon = ChameleonEngine::new();
    mua_theme::install_mua_css(Some(&chameleon.accent_hex()));
    install_union_greeter_css();

    let data = Rc::new(RefCell::new(load_greeter_data(socket_path, preview_mode)));
    let wp_pixbuf = Rc::new(load_wallpaper_pixbuf(&data.borrow().background));
    let sheen_surf = Rc::new(load_sheen());

    let win = gtk::Window::new(gtk::WindowType::Toplevel);
    win.set_title("Union — Unity 7.8 Login");
    win.set_decorated(false);
    win.set_app_paintable(true);
    if let Some(screen) = gtk::prelude::WidgetExt::screen(&win) {
        if let Some(visual) = screen.rgba_visual() {
            win.set_visual(Some(&visual));
        }
    }
    if force_fullscreen {
        win.fullscreen();
    } else {
        win.set_default_size(1280, 760);
        win.set_position(gtk::WindowPosition::Center);
    }

    // Background wallpaper + Chameleon glass glaze + dash_sheen.png specular beam
    {
        let cham = chameleon.clone();
        let wp = Rc::clone(&wp_pixbuf);
        let sh = Rc::clone(&sheen_surf);
        win.connect_draw(move |w, cr| {
            let aw = w.allocated_width() as f64;
            let ah = w.allocated_height() as f64;
            let (r, g, b) = cham.rgb();

            cr.set_operator(Operator::Source);
            let bg = LinearGradient::new(0.0, 0.0, aw, ah);
            bg.add_color_stop_rgb(0.0, (r * 1.15).min(1.0), (g * 1.15).min(1.0), (b * 1.15).min(1.0));
            bg.add_color_stop_rgb(1.0, r * 0.45, g * 0.45, b * 0.45);
            let _ = cr.set_source(&bg);
            let _ = cr.paint();

            cr.set_operator(Operator::Over);
            if let Some(ref pb) = *wp {
                let pw = pb.width() as f64;
                let ph = pb.height() as f64;
                if pw > 0.0 && ph > 0.0 {
                    let sc = (aw / pw).max(ah / ph);
                    let dw = pw * sc;
                    let dh = ph * sc;
                    let _ = cr.save();
                    cr.translate((aw - dw) / 2.0, (ah - dh) / 2.0);
                    cr.scale(sc, sc);
                    gdk::prelude::GdkContextExt::set_source_pixbuf(cr, pb, 0.0, 0.0);
                    let _ = cr.paint();
                    let _ = cr.restore();
                }
            }

            // Chameleon atmospheric glaze over wallpaper
            cr.set_source_rgba(r * 0.72, g * 0.72, b * 0.72, 0.46);
            let _ = cr.paint();

            if let Some(ref sheen) = *sh {
                let _ = cr.set_source_surface(sheen, 0.0, 0.0);
                let _ = cr.paint_with_alpha(0.32);
            }

            // Subtle radial vignette focusing the center glass card
            let vig = RadialGradient::new(aw / 2.0, ah / 2.0, ah * 0.18, aw / 2.0, ah / 2.0, aw.max(ah) * 0.72);
            vig.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 0.0);
            vig.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.44);
            let _ = cr.set_source(&vig);
            let _ = cr.paint();
            glib::Propagation::Proceed
        });
    }

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    win.add(&root);

    // ============================================================
    // 1. UNITY 7.8 TOP BAR (OS Brand • Live Clock • Session Picker • OSK • Power)
    // ============================================================
    let topbar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    topbar.style_context().add_class("union-topbar");
    root.pack_start(&topbar, false, false, 0);

    let os_lbl = gtk::Label::new(Some(&format!("{}  •  Union", data.borrow().os_name)));
    os_lbl.style_context().add_class("union-topbar-title");
    topbar.pack_start(&os_lbl, false, false, 0);

    let clock_lbl = gtk::Label::new(None);
    clock_lbl.style_context().add_class("union-topbar-clock");
    let update_clock = {
        let lbl = clock_lbl.clone();
        move || {
            if let Ok(dt) = glib::DateTime::now_local() {
                if let Ok(fmt) = dt.format("%A, %B %e   %l:%M %p") {
                    lbl.set_text(&fmt.replace("  ", " "));
                }
            }
            glib::ControlFlow::Continue
        }
    };
    update_clock();
    glib::timeout_add_seconds_local(1, update_clock);
    topbar.set_center_widget(Some(&clock_lbl));

    let right_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    topbar.pack_end(&right_box, false, false, 0);

    // Session Picker MenuButton
    let sess_btn = gtk::MenuButton::new();
    sess_btn.style_context().add_class("union-topbar-btn");
    let init_sess_name = {
        let d = data.borrow();
        d.sessions
            .get(d.selected_session)
            .map(|s| s.name.clone())
            .unwrap_or_else(|| "Unity 7.8 (Unite Pure Wayland)".into())
    };
    let sess_btn_lbl = gtk::Label::new(Some(&format!("❖  {init_sess_name} ▾")));
    sess_btn.add(&sess_btn_lbl);

    let footer_lbl = gtk::Label::new(None);
    footer_lbl.style_context().add_class("union-footer-pill");

    let refresh_footer = {
        let d = Rc::clone(&data);
        let fl = footer_lbl.clone();
        move || {
            let br = d.borrow();
            let sess = br.sessions.get(br.selected_session);
            let mode = match sess.map(|s| s.session_type.as_str()) {
                Some("wayland") => "Pure Wayland • Unite",
                Some("x11") => "X11 Session",
                _ => "Pure Wayland • Unite",
            };
            let suffix = if br.preview_mode { "  •  Preview Mode (Esc to close)" } else { "" };
            fl.set_text(&format!("{mode}  •  {}{suffix}", br.hostname));
        }
    };
    refresh_footer();

    let sess_menu = gtk::Menu::new();
    {
        let sessions = data.borrow().sessions.clone();
        for (idx, sess) in sessions.iter().enumerate() {
            let tag = if sess.session_type == "wayland" { "Wayland" } else { "X11" };
            let item = gtk::MenuItem::with_label(&format!("{}  [{}]", sess.name, tag));
            let d = Rc::clone(&data);
            let slbl = sess_btn_lbl.clone();
            let rf = refresh_footer.clone();
            let sname = sess.name.clone();
            item.connect_activate(move |_| {
                d.borrow_mut().selected_session = idx;
                slbl.set_text(&format!("❖  {sname} ▾"));
                rf();
            });
            sess_menu.append(&item);
        }
        sess_menu.show_all();
    }
    sess_btn.set_popup(Some(&sess_menu));
    right_box.pack_start(&sess_btn, false, false, 0);

    // On-Screen Keyboard toggle
    let osk_btn = gtk::Button::with_label("⌨");
    osk_btn.set_tooltip_text(Some("On-Screen Keyboard"));
    osk_btn.style_context().add_class("union-topbar-btn");
    osk_btn.connect_clicked(|_| {
        let _ = Command::new("/opt/unity-7.8/libexec/unity-78-osk").spawn();
    });
    right_box.pack_start(&osk_btn, false, false, 0);

    // Power Menu
    let pwr_btn = gtk::MenuButton::new();
    pwr_btn.style_context().add_class("union-topbar-btn");
    pwr_btn.set_label("⏻ ▾");
    let pwr_menu = gtk::Menu::new();
    for (lbl, act) in [("Suspend", "suspend"), ("Restart", "reboot"), ("Shut Down", "poweroff")] {
        let it = gtk::MenuItem::with_label(lbl);
        let d = Rc::clone(&data);
        let act_s = act.to_string();
        it.connect_activate(move |_| {
            let br = d.borrow();
            if br.preview_mode {
                return;
            }
            if let Some(ref sp) = br.socket_path {
                let _ = ipc_request(sp, &serde_json::json!({"op": "power", "action": act_s}));
            } else {
                let _ = Command::new("systemctl").arg(&act_s).spawn();
            }
        });
        pwr_menu.append(&it);
    }
    if preview_mode {
        let close_it = gtk::MenuItem::with_label("Close Preview");
        close_it.connect_activate(|_| gtk::main_quit());
        pwr_menu.append(&close_it);
    }
    pwr_menu.show_all();
    pwr_btn.set_popup(Some(&pwr_menu));
    right_box.pack_start(&pwr_btn, false, false, 0);

    // ============================================================
    // 2. CENTERED FROSTED CHAMELEON GLASS LOGIN CARD
    // ============================================================
    let center_wrap = gtk::Box::new(gtk::Orientation::Vertical, 16);
    center_wrap.set_halign(gtk::Align::Center);
    center_wrap.set_valign(gtk::Align::Center);
    root.pack_start(&center_wrap, true, true, 0);

    let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    card.style_context().add_class("union-card");
    card.set_size_request(390, -1);
    center_wrap.pack_start(&card, false, false, 0);

    // Circular Avatar DrawingArea
    let avatar_da = gtk::DrawingArea::new();
    avatar_da.set_size_request(102, 102);
    avatar_da.set_halign(gtk::Align::Center);
    {
        let d = Rc::clone(&data);
        let cham = chameleon.clone();
        avatar_da.connect_draw(move |da, cr| {
            let br = d.borrow();
            if let Some(u) = br.users.get(br.selected_user) {
                draw_avatar_widget(da, cr, u, cham.accent_rgb());
            }
            glib::Propagation::Proceed
        });
    }
    card.pack_start(&avatar_da, false, false, 4);

    let user_name_lbl = gtk::Label::new(None);
    user_name_lbl.style_context().add_class("union-user-name");
    let user_sub_lbl = gtk::Label::new(None);
    user_sub_lbl.style_context().add_class("union-user-sub");
    card.pack_start(&user_name_lbl, false, false, 0);
    card.pack_start(&user_sub_lbl, false, false, 0);

    let update_user_labels = {
        let d = Rc::clone(&data);
        let nl = user_name_lbl.clone();
        let sl = user_sub_lbl.clone();
        let da = avatar_da.clone();
        move || {
            let br = d.borrow();
            if let Some(u) = br.users.get(br.selected_user) {
                nl.set_text(&u.real_name);
                sl.set_text(&format!("@{}", u.username));
            }
            da.queue_draw();
        }
    };
    update_user_labels();

    // Multi-user switcher chips if >1 user exists
    if data.borrow().users.len() > 1 {
        let chips_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        chips_box.set_halign(gtk::Align::Center);
        let chips: Rc<RefCell<Vec<gtk::Button>>> = Rc::new(RefCell::new(Vec::new()));
        let users_clone = data.borrow().users.clone();
        for (idx, u) in users_clone.iter().enumerate() {
            let btn = gtk::Button::with_label(&u.username);
            btn.style_context().add_class("union-user-chip");
            if idx == 0 {
                btn.style_context().add_class("selected");
            }
            let d = Rc::clone(&data);
            let ul = update_user_labels.clone();
            let all_chips = Rc::clone(&chips);
            btn.connect_clicked(move |_| {
                d.borrow_mut().selected_user = idx;
                for (i, c) in all_chips.borrow().iter().enumerate() {
                    if i == idx {
                        c.style_context().add_class("selected");
                    } else {
                        c.style_context().remove_class("selected");
                    }
                }
                ul();
            });
            chips.borrow_mut().push(btn.clone());
            chips_box.pack_start(&btn, false, false, 0);
        }
        card.pack_start(&chips_box, false, false, 2);
    }

    // Password Entry Row (with reveal toggle)
    let pw_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let pw_entry = gtk::Entry::new();
    pw_entry.style_context().add_class("union-entry");
    pw_entry.set_visibility(false);
    pw_entry.set_invisible_char(Some('•'));
    pw_entry.set_placeholder_text(Some("Password"));
    pw_entry.set_hexpand(true);
    pw_row.pack_start(&pw_entry, true, true, 0);

    let eye_btn = gtk::ToggleButton::with_label("👁");
    eye_btn.style_context().add_class("union-topbar-btn");
    eye_btn.set_tooltip_text(Some("Show / Hide Password"));
    {
        let pe = pw_entry.clone();
        eye_btn.connect_toggled(move |b| {
            pe.set_visibility(b.is_active());
        });
    }
    pw_row.pack_start(&eye_btn, false, false, 0);
    card.pack_start(&pw_row, false, false, 6);

    let caps_lbl = gtk::Label::new(None);
    caps_lbl.style_context().add_class("union-error");
    caps_lbl.set_no_show_all(true);
    card.pack_start(&caps_lbl, false, false, 0);

    let status_lbl = gtk::Label::new(None);
    status_lbl.set_line_wrap(true);
    status_lbl.set_justify(gtk::Justification::Center);
    card.pack_start(&status_lbl, false, false, 0);

    let login_btn = gtk::Button::with_label("Sign In");
    login_btn.style_context().add_class("union-login-btn");
    card.pack_start(&login_btn, false, false, 4);

    // Authentication handler
    let do_login = {
        let d = Rc::clone(&data);
        let pe = pw_entry.clone();
        let sl = status_lbl.clone();
        let lb = login_btn.clone();
        move || {
            let password = pe.text().to_string();
            let br = d.borrow();
            let username = br
                .users
                .get(br.selected_user)
                .map(|u| u.username.clone())
                .unwrap_or_default();
            let session_id = br
                .sessions
                .get(br.selected_session)
                .map(|s| s.id.clone())
                .unwrap_or_else(|| "unity-7.8-unite".into());

            if br.preview_mode {
                sl.style_context().remove_class("union-error");
                sl.style_context().add_class("union-status-ok");
                sl.set_text(&format!("Preview OK — would authenticate '{username}' into '{session_id}' via PAM"));
                pe.set_text("");
                return;
            }

            let Some(ref sp) = br.socket_path else {
                sl.style_context().remove_class("union-status-ok");
                sl.style_context().add_class("union-error");
                sl.set_text("No Union DM socket connected.");
                return;
            };

            lb.set_sensitive(false);
            sl.style_context().remove_class("union-error");
            sl.set_text("Authenticating…");

            let resp = ipc_request(
                sp,
                &serde_json::json!({
                    "op": "authenticate",
                    "username": username,
                    "password": password,
                    "session_id": session_id,
                }),
            );
            pe.set_text("");
            match resp {
                Ok(v) if v.get("ok").and_then(|x| x.as_bool()) == Some(true) => {
                    sl.style_context().add_class("union-status-ok");
                    sl.set_text("Welcome to Unity 7.8 — starting session…");
                    gtk::main_quit();
                }
                Ok(v) => {
                    lb.set_sensitive(true);
                    sl.style_context().add_class("union-error");
                    let err = v
                        .get("error")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Authentication failed");
                    sl.set_text(err);
                    pe.grab_focus();
                }
                Err(e) => {
                    lb.set_sensitive(true);
                    sl.style_context().add_class("union-error");
                    sl.set_text(&e);
                }
            }
        }
    };

    {
        let dl = do_login.clone();
        login_btn.connect_clicked(move |_| dl());
    }
    {
        let dl = do_login.clone();
        pw_entry.connect_activate(move |_| dl());
    }

    // Caps Lock detection & Esc-to-close in preview mode
    {
        let cl = caps_lbl.clone();
        let is_prev = preview_mode;
        win.connect_key_press_event(move |_, ev| {
            if is_prev && ev.keyval() == gdk::keys::constants::Escape {
                gtk::main_quit();
                return glib::Propagation::Stop;
            }
            if let Some(km) = gdk::Display::default().and_then(|d| gdk::Keymap::for_display(&d)) {
                if km.is_caps_locked() {
                    cl.set_text("Caps Lock is ON");
                    cl.show();
                } else {
                    cl.hide();
                }
            }
            glib::Propagation::Proceed
        });
    }

    // Bottom status pill
    let bottom_bar = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    bottom_bar.set_halign(gtk::Align::Center);
    bottom_bar.set_margin_bottom(18);
    bottom_bar.pack_start(&footer_lbl, false, false, 0);
    root.pack_end(&bottom_bar, false, false, 0);

    win.connect_delete_event(|_, _| {
        gtk::main_quit();
        glib::Propagation::Proceed
    });

    win.show_all();
    pw_entry.grab_focus();
    gtk::main();
}
