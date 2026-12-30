//! Unity 7.8 Lock Screen (`unity-lockscreen` / `unity-78-lock`) — Native Rust MUA
//! Fullscreen Gaussian-blurred Chameleon Glass lock screen with live clock & date,
//! circular user avatar, PAM / unix_chkpwd / su password authentication, Caps Lock
//! warning, On-Screen Keyboard toggle, and Suspend / Restart / Power Off actions.

use mua_sdk::prelude::*;
use std::cell::Cell;
use std::f64::consts::PI;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

struct UserInfo {
    username: String,
    full_name: String,
    avatar_path: Option<PathBuf>,
}

fn read_user_info() -> UserInfo {
    let username = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| cmd_output("id", &["-un"]).map(|s| s.trim().to_string()))
        .unwrap_or_else(|| "user".to_string());

    let mut full_name = String::new();
    let mut avatar_path: Option<PathBuf> = None;

    // 1. Check ~/.config/unity-7.8/profile.json first
    let profile_path = config_dir("").join("profile.json");
    if let Some(val) = read_json(&profile_path) {
        if let Some(n) = val.get("full_name").and_then(|v| v.as_str()) {
            let trimmed = n.trim();
            if !trimmed.is_empty() {
                full_name = trimmed.to_string();
            }
        }
        if let Some(av) = val.get("avatar_path").and_then(|v| v.as_str()) {
            let p = PathBuf::from(av.trim());
            if p.is_file() {
                avatar_path = Some(p);
            }
        }
    }

    // 2. Fallback to /etc/passwd GECOS
    if full_name.is_empty() {
        if let Ok(passwd) = std::fs::read_to_string("/etc/passwd") {
            for line in passwd.lines() {
                let parts: Vec<&str> = line.split(':').collect();
                if parts.first() == Some(&username.as_str()) && parts.len() >= 5 {
                    let gecos = parts[4].split(',').next().unwrap_or("").trim();
                    if !gecos.is_empty() {
                        full_name = gecos.to_string();
                    }
                    break;
                }
            }
        }
    }
    if full_name.is_empty() {
        full_name = username.clone();
    }

    // 3. Fallback avatar locations
    if avatar_path.is_none() {
        let home = home_dir();
        let candidates = [
            home.join(".face"),
            home.join(".face.icon"),
            PathBuf::from(format!("/var/lib/AccountsService/icons/{username}")),
        ];
        for cand in candidates {
            if cand.is_file() {
                avatar_path = Some(cand);
                break;
            }
        }
    }

    UserInfo {
        username,
        full_name,
        avatar_path,
    }
}

fn read_hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| cmd_output("hostname", &[]).map(|s| s.trim().to_string()))
        .unwrap_or_else(|| "Unity 7.8".to_string())
}

fn read_battery_badge() -> String {
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        return String::new();
    };
    let mut bats: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.starts_with("BAT"))
                .unwrap_or(false)
        })
        .collect();
    bats.sort();
    for bat in bats {
        let cap = std::fs::read_to_string(bat.join("capacity"))
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        if cap.is_empty() {
            continue;
        }
        let status = std::fs::read_to_string(bat.join("status"))
            .ok()
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let bolt = if status == "Charging" || status == "Full" {
            "⚡ "
        } else {
            ""
        };
        return format!("{bolt}{cap}%");
    }
    String::new()
}

fn read_network_badge() -> String {
    if let Some(out) = cmd_output("nmcli", &["-t", "-f", "TYPE,STATE,CONNECTION", "dev"]) {
        for line in out.lines() {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() >= 3 && parts[1] == "connected" {
                let conn = parts[2].trim();
                let icon = if parts[0] == "wifi" { "Wi-Fi" } else { "Wired" };
                if !conn.is_empty() {
                    return format!("{icon}: {conn}");
                }
                return icon.to_string();
            }
        }
    }
    "Offline".to_string()
}

/// Verify the user's password via:
/// 1. `unix_chkpwd` (setuid/setgid Linux PAM helper for the current user)
/// 2. Python `libpam.so.0` ctypes PAM authentication
/// 3. `su` via python3 `pty` fallback
fn verify_password(username: &str, password: &str) -> Result<(), String> {
    // 1. Try unix_chkpwd directly (standard path on Ubuntu/Debian/Fedora/Arch)
    for helper in [
        "/sbin/unix_chkpwd",
        "/usr/sbin/unix_chkpwd",
        "/usr/lib/unix_chkpwd",
        "unix_chkpwd",
    ] {
        if helper.starts_with('/') && !Path::new(helper).exists() {
            continue;
        }
        if let Ok(mut child) = Command::new(helper)
            .args([username, "nullok"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let mut payload = password.as_bytes().to_vec();
                payload.push(0);
                let _ = stdin.write_all(&payload);
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return Ok(());
                } else {
                    // Helper ran and rejected password (code 7 = auth fail, etc.)
                    // Still check PAM if helper failed due to missing permissions (code 28/etc.)
                    if status.code() == Some(7) {
                        return Err("Incorrect password".to_string());
                    }
                }
            }
        }
    }

    // 2. Fallback: PAM via python3 ctypes calling libpam.so.0
    let py_pam = r#"
import ctypes, ctypes.util, os, sys
user = sys.argv[1]
pw = sys.stdin.read().encode('utf-8')
libpam = ctypes.CDLL(ctypes.util.find_library('pam') or 'libpam.so.0')
libc = ctypes.CDLL(ctypes.util.find_library('c') or 'libc.so.6')
libc.calloc.restype = ctypes.c_void_p
libc.calloc.argtypes = [ctypes.c_size_t, ctypes.c_size_t]
libc.strdup.restype = ctypes.c_void_p
libc.strdup.argtypes = [ctypes.c_char_p]
class PamMsg(ctypes.Structure):
    _fields_ = [('msg_style', ctypes.c_int), ('msg', ctypes.c_char_p)]
class PamResp(ctypes.Structure):
    _fields_ = [('resp', ctypes.c_char_p), ('resp_retcode', ctypes.c_int)]
CONV = ctypes.CFUNCTYPE(ctypes.c_int, ctypes.c_int, ctypes.POINTER(ctypes.POINTER(PamMsg)), ctypes.POINTER(ctypes.POINTER(PamResp)), ctypes.c_void_p)
class PamConv(ctypes.Structure):
    _fields_ = [('conv', CONV), ('appdata_ptr', ctypes.c_void_p)]
def conv(n, msgs, resps_p, _):
    buf = libc.calloc(n, ctypes.sizeof(PamResp))
    if not buf: return 19
    resps = ctypes.cast(buf, ctypes.POINTER(PamResp))
    for i in range(n):
        if msgs[i].contents.msg_style in (1, 2):
            resps[i].resp = ctypes.cast(libc.strdup(pw), ctypes.c_char_p)
            resps[i].resp_retcode = 0
    resps_p[0] = resps
    return 0
c_conv = CONV(conv)
cs = PamConv(c_conv, None)
h = ctypes.c_void_p()
svc = 'login'
for c in ('unity-dm', 'login', 'common-auth', 'system-auth'):
    if os.path.isfile('/etc/pam.d/' + c):
        svc = c
        break
libpam.pam_start.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.POINTER(PamConv), ctypes.POINTER(ctypes.c_void_p)]
libpam.pam_authenticate.argtypes = [ctypes.c_void_p, ctypes.c_int]
libpam.pam_end.argtypes = [ctypes.c_void_p, ctypes.c_int]
rc = libpam.pam_start(svc.encode(), user.encode(), ctypes.byref(cs), ctypes.byref(h))
if rc != 0:
    sys.exit(2)
rc = libpam.pam_authenticate(h, 0)
libpam.pam_end(h, rc)
sys.exit(0 if rc == 0 else 1)
"#;

    if let Ok(mut child) = Command::new("python3")
        .args(["-c", py_pam, username])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(password.as_bytes());
        }
        if let Ok(status) = child.wait() {
            if status.success() {
                return Ok(());
            } else if status.code() == Some(1) {
                return Err("Incorrect password".to_string());
            }
        }
    }

    // 3. Fallback: `su` via python3 pty
    let py_su = r#"
import os, pty, select, sys, time
user = sys.argv[1]
pw = sys.stdin.read()
pid, fd = pty.fork()
if pid == 0:
    os.execvp('su', ['su', '-c', 'true', user])
sent = False
deadline = time.time() + 4.0
while time.time() < deadline:
    r, _, _ = select.select([fd], [], [], 0.2)
    if r:
        try:
            chunk = os.read(fd, 1024).decode('utf-8', 'ignore').lower()
        except OSError:
            break
        if not sent and ('password' in chunk or ':' in chunk):
            os.write(fd, (pw + '\n').encode('utf-8'))
            sent = True
    wpid, st = os.waitpid(pid, os.WNOHANG)
    if wpid == pid:
        sys.exit(0 if os.WIFEXITED(st) and os.WEXITSTATUS(st) == 0 else 1)
_, st = os.waitpid(pid, 0)
sys.exit(0 if os.WIFEXITED(st) and os.WEXITSTATUS(st) == 0 else 1)
"#;
    if let Ok(mut child) = Command::new("python3")
        .args(["-c", py_su, username])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(password.as_bytes());
        }
        if let Ok(status) = child.wait() {
            if status.success() {
                return Ok(());
            }
            return Err("Incorrect password".to_string());
        }
    }

    Err("Authentication backend unavailable".to_string())
}

fn build_circular_avatar(path: Option<&PathBuf>, size: i32) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_size_request(size, size);
    area.set_halign(gtk::Align::Center);
    let pixbuf = path.and_then(|p| gdk_pixbuf::Pixbuf::from_file_at_scale(p, size, size, false).ok());

    area.connect_draw(move |_, cr| {
        let s = size as f64;
        let cx = s / 2.0;
        let cy = s / 2.0;
        let rad = s / 2.0 - 2.0;

        let _ = cr.save();
        cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
        cr.clip();
        if let Some(ref pb) = pixbuf {
            cr.set_source_pixbuf(pb, 0.0, 0.0);
            let _ = cr.paint();
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            let _ = cr.paint();
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.88);
            cr.arc(cx, cy - s * 0.13, s * 0.16, 0.0, 2.0 * PI);
            let _ = cr.fill();
            cr.arc(cx, cy + s * 0.34, s * 0.31, PI, 2.0 * PI);
            let _ = cr.fill();
        }
        let _ = cr.restore();

        cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.50);
        cr.set_line_width(2.0);
        let _ = cr.stroke();
        glib::Propagation::Proceed
    });

    area
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.LockScreen");
    app.app.set_flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE);
    app.app.connect_command_line(|a, _cmd| {
        a.activate();
        0
    });

    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let user = read_user_info();
        let hostname = read_hostname();

        let (mon_w, mon_h) = gdk::Display::default()
            .and_then(|d| d.primary_monitor().or_else(|| d.monitor(0)))
            .map(|m| {
                let g = m.geometry();
                (g.width().max(1024), g.height().max(640))
            })
            .unwrap_or((1280, 800));

        let win = Rc::new(MuaWindow::new(gtk_app, "Unity Lock Screen", mon_w, mon_h, 0.0));
        win.set_icon_name("system-lock-screen-symbolic");
        win.window.style_context().add_class("mua-lock-window");
        win.window.set_keep_above(true);
        win.window.stick();
        win.window.set_skip_taskbar_hint(true);
        win.window.set_skip_pager_hint(true);
        win.window.fullscreen();

        // Prevent F11 from exiting fullscreen lock; Escape clears password field
        let pw_entry = gtk::Entry::new();
        pw_entry.set_visibility(false);
        pw_entry.set_invisible_char(Some('●'));
        pw_entry.set_placeholder_text(Some("Enter password to unlock"));
        pw_entry.set_width_chars(26);
        pw_entry.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some("dialog-password-symbolic"));
        pw_entry.set_icon_from_icon_name(gtk::EntryIconPosition::Secondary, Some("view-reveal-symbolic"));
        pw_entry.set_icon_tooltip_text(gtk::EntryIconPosition::Secondary, Some("Show / Hide Password"));

        {
            let e = pw_entry.clone();
            pw_entry.connect_icon_press(move |entry, pos, _| {
                if pos == gtk::EntryIconPosition::Secondary {
                    let vis = !gtk::prelude::EntryExt::is_visible(entry);
                    entry.set_visibility(vis);
                    entry.set_icon_from_icon_name(
                        gtk::EntryIconPosition::Secondary,
                        Some(if vis { "view-conceal-symbolic" } else { "view-reveal-symbolic" }),
                    );
                }
                let _ = &e;
            });
        }

        // Top translucent status strip
        let topbar = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        topbar.style_context().add_class("mua-lock-topbar");

        let badge = gtk::Label::new(Some("UNITY 7.8"));
        badge.style_context().add_class("mua-lock-badge");
        topbar.pack_start(&badge, false, false, 0);

        let host_lbl = gtk::Label::new(Some(&hostname));
        host_lbl.style_context().add_class("mua-lock-top-label");
        topbar.pack_start(&host_lbl, false, false, 4);

        let net_lbl = gtk::Label::new(Some(&read_network_badge()));
        net_lbl.style_context().add_class("mua-lock-top-label");

        let bat_lbl = gtk::Label::new(Some(&read_battery_badge()));
        bat_lbl.style_context().add_class("mua-lock-top-label");

        let btn_osk = gtk::Button::with_label("Keyboard");
        btn_osk.style_context().add_class("mua-lock-top-btn");
        btn_osk.connect_clicked(|_| {
            spawn_detached("/opt/unity-7.8/bin/unity-osk || unity-osk");
        });

        let btn_suspend = gtk::Button::with_label("Suspend");
        btn_suspend.style_context().add_class("mua-lock-top-btn");
        {
            let w_c = win.clone();
            btn_suspend.connect_clicked(move |_| {
                w_c.show_toast("Suspending system…", 2000);
                spawn_detached("systemctl suspend");
            });
        }

        let btn_reboot = gtk::Button::with_label("Restart");
        btn_reboot.style_context().add_class("mua-lock-top-btn");
        {
            let w_c = win.clone();
            btn_reboot.connect_clicked(move |_| {
                w_c.show_toast("Restarting system…", 2500);
                spawn_detached("systemctl reboot");
            });
        }

        let btn_power = gtk::Button::with_label("Power Off");
        btn_power.style_context().add_class("mua-lock-top-btn");
        {
            let w_c = win.clone();
            btn_power.connect_clicked(move |_| {
                w_c.show_toast("Powering off…", 2500);
                spawn_detached("systemctl poweroff");
            });
        }

        topbar.pack_end(&btn_power, false, false, 0);
        topbar.pack_end(&btn_reboot, false, false, 0);
        topbar.pack_end(&btn_suspend, false, false, 0);
        topbar.pack_end(&btn_osk, false, false, 0);
        topbar.pack_end(&bat_lbl, false, false, 6);
        topbar.pack_end(&net_lbl, false, false, 6);

        win.content_area.pack_start(&topbar, false, false, 0);

        // Center column: Live Clock + Date + User Unlock Glass Card
        let center_box = gtk::Box::new(gtk::Orientation::Vertical, 18);
        center_box.set_halign(gtk::Align::Center);
        center_box.set_valign(gtk::Align::Center);
        center_box.set_margin_top(24);
        center_box.set_margin_bottom(24);

        let clock_lbl = gtk::Label::new(Some("00:00"));
        clock_lbl.style_context().add_class("mua-lock-clock");
        center_box.pack_start(&clock_lbl, false, false, 0);

        let date_lbl = gtk::Label::new(Some(""));
        date_lbl.style_context().add_class("mua-lock-date");
        center_box.pack_start(&date_lbl, false, false, 0);

        // Unlock Card
        let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
        card.style_context().add_class("mua-lock-card");
        card.set_size_request(360, -1);

        let avatar = build_circular_avatar(user.avatar_path.as_ref(), 92);
        card.pack_start(&avatar, false, false, 4);

        let name_lbl = gtk::Label::new(Some(&user.full_name));
        name_lbl.style_context().add_class("mua-lock-user");
        card.pack_start(&name_lbl, false, false, 0);

        let handle_lbl = gtk::Label::new(Some(&format!("@{}", user.username)));
        handle_lbl.style_context().add_class("mua-dim");
        card.pack_start(&handle_lbl, false, false, 0);

        let caps_lbl = gtk::Label::new(Some(""));
        caps_lbl.style_context().add_class("mua-dim");
        card.pack_start(&caps_lbl, false, false, 0);

        card.pack_start(&pw_entry, false, false, 4);

        let status_lbl = gtk::Label::new(Some(""));
        status_lbl.set_line_wrap(true);
        card.pack_start(&status_lbl, false, false, 0);

        let action_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        action_row.set_halign(gtk::Align::Center);

        let btn_unlock = gtk::Button::with_label("Unlock");
        btn_unlock.style_context().add_class("mua-btn");
        btn_unlock.style_context().add_class("mua-btn-accent");
        btn_unlock.set_size_request(140, 36);
        action_row.pack_start(&btn_unlock, false, false, 0);

        card.pack_start(&action_row, false, false, 4);
        center_box.pack_start(&card, false, false, 12);

        win.content_area.pack_start(&center_box, true, true, 0);

        // Unlock action logic (non-blocking worker thread)
        let verifying = Rc::new(Cell::new(false));
        let do_unlock: Rc<dyn Fn()> = {
            let username = user.username.clone();
            let entry = pw_entry.clone();
            let btn = btn_unlock.clone();
            let st_lbl = status_lbl.clone();
            let ver = verifying.clone();
            let w = win.window.clone();
            Rc::new(move || {
                if ver.get() {
                    return;
                }
                let pw = entry.text().to_string();
                if pw.is_empty() {
                    st_lbl.set_markup("<span foreground='#F39C12'>Please enter your password</span>");
                    entry.grab_focus();
                    return;
                }
                ver.set(true);
                btn.set_sensitive(false);
                entry.set_sensitive(false);
                st_lbl.set_text("Verifying…");

                let (tx, rx) = mpsc::channel::<Result<(), String>>();
                let u = username.clone();
                std::thread::spawn(move || {
                    let res = verify_password(&u, &pw);
                    let _ = tx.send(res);
                });

                let entry_c = entry.clone();
                let btn_c = btn.clone();
                let st_c = st_lbl.clone();
                let ver_c = ver.clone();
                let w_c = w.clone();
                glib::timeout_add_local(Duration::from_millis(40), move || match rx.try_recv() {
                    Ok(Ok(())) => {
                        st_c.set_markup("<span foreground='#2ECC71'>Unlocked</span>");
                        w_c.close();
                        glib::ControlFlow::Break
                    }
                    Ok(Err(msg)) => {
                        ver_c.set(false);
                        btn_c.set_sensitive(true);
                        entry_c.set_sensitive(true);
                        entry_c.set_text("");
                        entry_c.grab_focus();
                        st_c.set_markup(&format!(
                            "<span foreground='#E74C3C'>{}</span>",
                            glib::markup_escape_text(&msg)
                        ));
                        glib::ControlFlow::Break
                    }
                    Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        ver_c.set(false);
                        btn_c.set_sensitive(true);
                        entry_c.set_sensitive(true);
                        st_c.set_text("Authentication interrupted");
                        glib::ControlFlow::Break
                    }
                });
            })
        };

        {
            let du = do_unlock.clone();
            pw_entry.connect_activate(move |_| du());
        }
        {
            let du = do_unlock.clone();
            btn_unlock.connect_clicked(move |_| du());
        }

        // Key handling: Escape clears entry, Caps Lock indicator refresh, block F11 toggle
        {
            let entry = pw_entry.clone();
            let caps_c = caps_lbl.clone();
            win.window.connect_key_press_event(move |_, ev| {
                let kv = ev.keyval();
                if kv == gdk::keys::constants::F11 {
                    return glib::Propagation::Stop;
                }
                if kv == gdk::keys::constants::Escape {
                    entry.set_text("");
                    entry.grab_focus();
                    return glib::Propagation::Stop;
                }
                let caps_on = ev.state().contains(gdk::ModifierType::LOCK_MASK)
                    ^ (kv == gdk::keys::constants::Caps_Lock);
                if caps_on {
                    caps_c.set_markup("<span foreground='#F39C12'><b>Caps Lock is ON</b></span>");
                } else {
                    caps_c.set_text("");
                }
                glib::Propagation::Proceed
            });
        }

        // Global Menu for Unity Top Panel / HUD
        {
            let du = do_unlock.clone();
            win.add_menu(
                gtk_app,
                "_Session",
                vec![
                    MuaMenuItem::action("_Unlock", "unlock", Some("Return"), move || du()),
                    MuaMenuItem::action("On-Screen _Keyboard", "osk", None, || {
                        spawn_detached("/opt/unity-7.8/bin/unity-osk || unity-osk");
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Suspend", "suspend", None, || {
                        spawn_detached("systemctl suspend");
                    }),
                    MuaMenuItem::action("_Restart", "reboot", None, || {
                        spawn_detached("systemctl reboot");
                    }),
                    MuaMenuItem::action("_Power Off", "poweroff", None, || {
                        spawn_detached("systemctl poweroff");
                    }),
                ],
            );
        }

        // Live Clock + Date + Battery / Network ticker
        let update_clock = {
            let cl = clock_lbl.clone();
            let dl = date_lbl.clone();
            move || {
                if let Ok(now) = glib::DateTime::now_local() {
                    if let Ok(t) = now.format("%H:%M") {
                        cl.set_text(&t);
                    }
                    if let Ok(d) = now.format("%A, %B %-d, %Y") {
                        dl.set_text(&d);
                    }
                }
            }
        };
        update_clock();

        {
            let cl = clock_lbl.clone();
            let dl = date_lbl.clone();
            let bl = bat_lbl.clone();
            let nl = net_lbl.clone();
            let tick_cnt = Cell::new(0u32);
            glib::timeout_add_seconds_local(1, move || {
                if let Ok(now) = glib::DateTime::now_local() {
                    if let Ok(t) = now.format("%H:%M") {
                        cl.set_text(&t);
                    }
                    if let Ok(d) = now.format("%A, %B %-d, %Y") {
                        dl.set_text(&d);
                    }
                }
                let c = tick_cnt.get().wrapping_add(1);
                tick_cnt.set(c);
                if c % 15 == 0 {
                    bl.set_text(&read_battery_badge());
                    nl.set_text(&read_network_badge());
                }
                glib::ControlFlow::Continue
            });
        }

        win.show_all();
        pw_entry.grab_focus();
    })
}
