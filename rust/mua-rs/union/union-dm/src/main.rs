//! Union (`union-dm`) — Native Pure-Wayland Display Manager Daemon for Unity 7.8
//! Full-fledged LightDM alternative in 100% memory-safe Rust:
//!   - Real PAM authentication (`libpam.so.0`)
//!   - Pure-Wayland Greeter hosted directly on **Unite** (`unite --drm --greeter-cmd union-greeter`)
//!   - Unix socket JSON-RPC IPC (`/run/union/union.sock`)
//!   - Full user session spawning (Wayland & X11 sessions, `initgroups`/`setgid`/`setuid`/PAM env)
//!   - AutoLogin & Power actions (`reboot`, `poweroff`, `suspend`)

mod pam;
mod system;

use pam::PamSession;
use std::ffi::CString;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::raw::{c_char, c_int};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use system::{discover_sessions, discover_users, read_hostname, read_os_name, SessionEntry, UnionConfig, UserInfo};

extern "C" {
    fn initgroups(user: *const c_char, group: u32) -> c_int;
    fn setgid(gid: u32) -> c_int;
    fn setuid(uid: u32) -> c_int;
    fn setsid() -> c_int;
    fn chown(path: *const c_char, owner: u32, group: u32) -> c_int;
}

struct PendingLogin {
    user: UserInfo,
    session: SessionEntry,
    pam: PamSession,
}

struct SharedDmState {
    cfg: UnionConfig,
    users: Vec<UserInfo>,
    sessions: Vec<SessionEntry>,
    pending_login: Option<PendingLogin>,
}

fn handle_ipc_client(mut stream: UnixStream, state: Arc<Mutex<SharedDmState>>) {
    let reader_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut reader = BufReader::new(reader_stream);
    let mut line = String::new();

    while reader.read_line(&mut line).unwrap_or(0) > 0 {
        let req: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => {
                let _ = writeln!(stream, r#"{{"ok":false,"error":"Invalid JSON"}}"#);
                line.clear();
                continue;
            }
        };
        line.clear();

        let op = req.get("op").and_then(|v| v.as_str()).unwrap_or("");
        let resp = match op {
            "hello" => {
                let g = state.lock().unwrap();
                let users_j: Vec<_> = g.users.iter().map(|u| u.to_json()).collect();
                let sess_j: Vec<_> = g.sessions.iter().map(|s| s.to_json()).collect();
                serde_json::json!({
                    "ok": true,
                    "dm": "Union 7.8.1",
                    "hostname": read_hostname(),
                    "os_name": read_os_name(),
                    "default_session": g.cfg.default_session,
                    "background": g.cfg.background,
                    "users": users_j,
                    "sessions": sess_j,
                })
            }
            "authenticate" => {
                let username = req.get("username").and_then(|v| v.as_str()).unwrap_or("").trim();
                let password = req.get("password").and_then(|v| v.as_str()).unwrap_or("");
                let session_id = req.get("session_id").and_then(|v| v.as_str()).unwrap_or("");

                let (user_opt, sess_opt) = {
                    let g = state.lock().unwrap();
                    let u = g.users.iter().find(|u| u.username == username).cloned();
                    let s = g
                        .sessions
                        .iter()
                        .find(|s| s.id == session_id)
                        .or_else(|| g.sessions.iter().find(|s| s.id == g.cfg.default_session))
                        .or_else(|| g.sessions.first())
                        .cloned();
                    (u, s)
                };

                match (user_opt, sess_opt) {
                    (None, _) => serde_json::json!({"ok": false, "error": "Unknown user account"}),
                    (_, None) => serde_json::json!({"ok": false, "error": "No desktop session available"}),
                    (Some(user), Some(session)) => {
                        match PamSession::authenticate(&user.username, password, false) {
                            Ok(pam) => {
                                let mut g = state.lock().unwrap();
                                g.pending_login = Some(PendingLogin { user, session, pam });
                                serde_json::json!({"ok": true, "status": "authenticated"})
                            }
                            Err(msg) => serde_json::json!({
                                "ok": false,
                                "error": format!("Incorrect password ({msg})")
                            }),
                        }
                    }
                }
            }
            "power" => {
                let action = req.get("action").and_then(|v| v.as_str()).unwrap_or("");
                match action {
                    "reboot" | "poweroff" | "suspend" => {
                        let _ = Command::new("systemctl").arg(action).spawn();
                        serde_json::json!({"ok": true, "action": action})
                    }
                    _ => serde_json::json!({"ok": false, "error": "Unsupported power action"}),
                }
            }
            _ => serde_json::json!({"ok": false, "error": "Unknown operation"}),
        };
        let _ = writeln!(stream, "{}", resp);
        let _ = stream.flush();
    }
}

fn spawn_user_session(mut login: PendingLogin, vt: u32) {
    eprintln!(
        "[union-dm] Opening PAM/logind session for '{}' -> {} ({})",
        login.user.username, login.session.name, login.session.session_type
    );

    // Populate PAM environment BEFORE pam_open_session so pam_systemd.so registers
    // a real graphical logind session on seat0 / VT with DRM master & XDG_RUNTIME_DIR!
    let xdg_cur = if login.session.desktop_names.is_empty() {
        "Unity:Unity78:ubuntu".to_string()
    } else {
        login.session.desktop_names.replace(';', ":").trim_end_matches(':').to_string()
    };
    login.pam.put_env("XDG_SEAT", "seat0");
    login.pam.put_env("XDG_VTNR", &vt.to_string());
    login.pam.put_env("XDG_SESSION_TYPE", &login.session.session_type);
    login.pam.put_env("XDG_SESSION_CLASS", "user");
    login.pam.put_env("XDG_SESSION_DESKTOP", &login.session.id);
    login.pam.put_env("XDG_CURRENT_DESKTOP", &xdg_cur);

    if let Err(e) = login.pam.open_session() {
        eprintln!("[union-dm] PAM open_session failed: {e}");
        return;
    }

    let pam_env = login.pam.env_vars();
    let runtime_dir = pam_env
        .iter()
        .find(|(k, _)| k == "XDG_RUNTIME_DIR")
        .map(|(_, v)| v.clone())
        .unwrap_or_else(|| format!("/run/user/{}", login.user.uid));

    // Ensure XDG_RUNTIME_DIR exists and is strictly owned by the logging-in user (NEVER root!)
    if !Path::new(&runtime_dir).exists() {
        let _ = fs::create_dir_all(&runtime_dir);
    }
    let _ = fs::set_permissions(&runtime_dir, fs::Permissions::from_mode(0o700));
    if let Ok(c_rt) = CString::new(runtime_dir.as_str()) {
        unsafe {
            let _ = chown(c_rt.as_ptr(), login.user.uid, login.user.gid);
        }
    }

    let c_user = CString::new(login.user.username.as_str()).unwrap_or_else(|_| CString::new("root").unwrap());
    let uid = login.user.uid;
    let gid = login.user.gid;
    let home = login.user.home.clone();
    let shell = if login.user.shell.is_empty() {
        "/bin/bash".to_string()
    } else {
        login.user.shell.clone()
    };

    // Give DRM/KMS a brief moment to release cleanly after Unite greeter exits
    thread::sleep(std::time::Duration::from_millis(180));

    let exec_cmd = if login.session.session_type == "x11" {
        let escaped = login.session.exec_cmd.replace('\'', "'\\''");
        format!("/usr/bin/xinit /bin/sh -c '{escaped}' -- /usr/bin/Xorg :0 vt{vt} -keeptty -novtswitch")
    } else {
        // Ensure a live D-Bus session bus if pam_systemd didn't pre-start one
        let escaped = login.session.exec_cmd.replace('\'', "'\\''");
        format!(
            "if [ -z \"${{DBUS_SESSION_BUS_ADDRESS:-}}\" ] && command -v dbus-run-session >/dev/null 2>&1; then exec dbus-run-session -- /bin/sh -c '{escaped}'; else exec /bin/sh -c '{escaped}'; fi"
        )
    };

    let mut cmd = Command::new(&shell);
    cmd.args(["-l", "-c", &exec_cmd])
        .current_dir(&home)
        .env_clear()
        .env("USER", &login.user.username)
        .env("LOGNAME", &login.user.username)
        .env("HOME", &home)
        .env("SHELL", &shell)
        .env("PATH", "/opt/unity-7.8/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin")
        .env("XDG_SESSION_TYPE", &login.session.session_type)
        .env("XDG_SESSION_CLASS", "user")
        .env("XDG_SEAT", "seat0")
        .env("XDG_VTNR", vt.to_string())
        .env("XDG_RUNTIME_DIR", &runtime_dir)
        .env("DESKTOP_SESSION", &login.session.id)
        .env("GDMSESSION", &login.session.id)
        .env("XDG_SESSION_DESKTOP", &login.session.id)
        .env("XDG_CURRENT_DESKTOP", &xdg_cur);

    // Preserve DBUS_SESSION_BUS_ADDRESS if systemd user bus exists
    let systemd_bus = format!("{runtime_dir}/bus");
    if Path::new(&systemd_bus).exists() {
        cmd.env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={systemd_bus}"));
    }
    for (k, v) in pam_env {
        cmd.env(k, v);
    }

    unsafe {
        cmd.pre_exec(move || {
            setsid();
            if initgroups(c_user.as_ptr(), gid) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if setgid(gid) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            if setuid(uid) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }

    match cmd.status() {
        Ok(st) => eprintln!("[union-dm] User session for '{}' exited ({st})", login.user.username),
        Err(e) => eprintln!("[union-dm] Failed to launch user session: {e}"),
    }
    login.pam.close();
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cfg = UnionConfig::load();

    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("union-dm 7.8.1 (Union Pure-Wayland Display Manager for Unity 7.8)");
        return;
    }
    if args.iter().any(|a| a == "--dump-state") {
        let out = serde_json::json!({
            "dm": "Union 7.8.1",
            "vt": cfg.vt,
            "greeter_compositor": cfg.greeter_compositor,
            "greeter_bin": cfg.greeter_bin,
            "default_session": cfg.default_session,
            "socket_path": cfg.socket_path,
            "users": discover_users().iter().map(|u| u.to_json()).collect::<Vec<_>>(),
            "sessions": discover_sessions().iter().map(|s| s.to_json()).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&out).unwrap());
        return;
    }

    eprintln!(
        "[union-dm] Starting Union 7.8.1 Pure-Wayland Display Manager (VT {}, Unite: {})",
        cfg.vt, cfg.greeter_compositor
    );

    // Switch to configured VT when running as root on console
    let _ = Command::new("chvt").arg(cfg.vt.to_string()).status();

    // Prepare IPC socket
    let sock_path = cfg.socket_path.clone();
    if let Some(parent) = Path::new(&sock_path).parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::remove_file(&sock_path);
    let listener = match UnixListener::bind(&sock_path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("[union-dm] FATAL: failed to bind IPC socket {sock_path}: {e}");
            std::process::exit(1);
        }
    };
    let _ = fs::set_permissions(&sock_path, fs::Permissions::from_mode(0o660));

    let shared = Arc::new(Mutex::new(SharedDmState {
        cfg: cfg.clone(),
        users: discover_users(),
        sessions: discover_sessions(),
        pending_login: None,
    }));

    // Spawn IPC server thread
    let ipc_state = Arc::clone(&shared);
    thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let st = Arc::clone(&ipc_state);
            thread::spawn(move || handle_ipc_client(conn, st));
        }
    });

    // Optional AutoLogin on first boot iteration
    let mut autologin_done = false;

    loop {
        // Refresh users & sessions before each greeter cycle
        {
            let mut g = shared.lock().unwrap();
            g.users = discover_users();
            g.sessions = discover_sessions();
            g.pending_login = None;
        }

        if !autologin_done && !cfg.autologin_user.is_empty() {
            autologin_done = true;
            let maybe_auto = {
                let g = shared.lock().unwrap();
                let u = g.users.iter().find(|u| u.username == cfg.autologin_user).cloned();
                let target_sid = if cfg.autologin_session.is_empty() {
                    cfg.default_session.as_str()
                } else {
                    cfg.autologin_session.as_str()
                };
                let s = g
                    .sessions
                    .iter()
                    .find(|s| s.id == target_sid)
                    .or_else(|| g.sessions.first())
                    .cloned();
                (u, s)
            };
            if let (Some(user), Some(session)) = maybe_auto {
                if let Ok(pam) = PamSession::authenticate(&user.username, "", true) {
                    spawn_user_session(PendingLogin { user, session, pam }, cfg.vt);
                    continue;
                }
            }
        }

        // Launch pure-Wayland Greeter hosted directly on Unite (zero Xorg!)
        let greeter_cmd = format!("{} --socket {}", cfg.greeter_bin, sock_path);
        eprintln!(
            "[union-dm] Launching pure-Wayland Union Greeter via Unite: {} --drm --greeter-cmd '{}'",
            cfg.greeter_compositor, greeter_cmd
        );

        let runtime_dir = "/run/union/runtime";
        let _ = fs::create_dir_all(runtime_dir);
        let _ = fs::set_permissions(runtime_dir, fs::Permissions::from_mode(0o700));

        let status = Command::new(&cfg.greeter_compositor)
            .args(["--drm", "--greeter-cmd", &greeter_cmd])
            .env("XDG_RUNTIME_DIR", runtime_dir)
            .env("XDG_SEAT", "seat0")
            .env("XDG_VTNR", cfg.vt.to_string())
            .env("XDG_SESSION_TYPE", "wayland")
            .status();

        if let Err(e) = status {
            eprintln!("[union-dm] Unite greeter launch failed: {e}");
            thread::sleep(std::time::Duration::from_secs(2));
            continue;
        }

        let pending = shared.lock().unwrap().pending_login.take();
        if let Some(login) = pending {
            spawn_user_session(login, cfg.vt);
        } else {
            thread::sleep(std::time::Duration::from_millis(500));
        }
    }
}
