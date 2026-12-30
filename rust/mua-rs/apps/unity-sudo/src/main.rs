//! Graphical Sudo & Askpass (`unity-sudo` / `unity-askpass`) — Native Rust Modern Unity App (MUA)
//! Sleek Chameleon frosted-glass authentication modal supporting:
//!   - `unity-sudo [-u USER] [-m MESSAGE] [-t TITLE] [-c SHELL_CMD] [--] COMMAND [ARGS...]`
//!   - `unity-sudo --askpass [PROMPT]` or invocation as `unity-askpass [PROMPT]`

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

const MAX_ATTEMPTS: u32 = 3;

const PRESERVE_ENV_KEYS: &[&str] = &[
    "DISPLAY",
    "WAYLAND_DISPLAY",
    "XAUTHORITY",
    "XDG_RUNTIME_DIR",
    "XDG_DATA_DIRS",
    "DBUS_SESSION_BUS_ADDRESS",
    "GTK_THEME",
    "QT_QPA_PLATFORMTHEME",
    "UNITY_78_PREFIX",
];

struct CliOpts {
    askpass: bool,
    target_user: String,
    title: String,
    message: String,
    cmd: Vec<String>,
}

fn parse_cli() -> Result<CliOpts, i32> {
    let args: Vec<String> = std::env::args().collect();
    let prog = args
        .first()
        .and_then(|s| Path::new(s).file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("unity-sudo");
    let mut askpass = prog.contains("askpass");
    let mut target_user = "root".to_string();
    let mut title = if askpass {
        "Authentication Required".to_string()
    } else {
        "Administrator Privileges Required".to_string()
    };
    let mut message = String::new();
    let mut shell_cmd = String::new();
    let mut cmd: Vec<String> = Vec::new();

    let mut i = 1usize;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            cmd.extend_from_slice(&args[i + 1..]);
            break;
        }
        match a.as_str() {
            "-h" | "--help" => {
                eprintln!(
                    "Usage:\n  unity-sudo [-u USER] [-m MESSAGE] [-t TITLE] [--] COMMAND [ARGS...]\n  unity-sudo --askpass [PROMPT]"
                );
                return Err(0);
            }
            "--askpass" => {
                askpass = true;
                title = "Authentication Required".to_string();
            }
            "-u" | "--user" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    target_user = v.clone();
                }
            }
            "-m" | "--message" | "-D" | "--description" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    message = v.clone();
                }
            }
            "-t" | "--title" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    title = v.clone();
                }
            }
            "-c" => {
                i += 1;
                if let Some(v) = args.get(i) {
                    shell_cmd = v.clone();
                }
            }
            _ => {
                cmd.extend_from_slice(&args[i..]);
                break;
            }
        }
        i += 1;
    }

    if askpass {
        if message.is_empty() {
            message = if !cmd.is_empty() {
                cmd.join(" ")
            } else {
                "Enter your password to authenticate.".to_string()
            };
        }
        return Ok(CliOpts {
            askpass: true,
            target_user,
            title,
            message,
            cmd,
        });
    }

    if cmd.is_empty() && !shell_cmd.is_empty() {
        cmd = vec!["/bin/sh".into(), "-c".into(), shell_cmd];
    }
    if cmd.is_empty() {
        eprintln!("unity-sudo: missing command (use --help for usage)");
        return Err(2);
    }
    if message.is_empty() {
        let prog_name = Path::new(&cmd[0])
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&cmd[0]);
        message = format!(
            "Enter your password to run “{prog_name}” with administrative privileges."
        );
    }

    Ok(CliOpts {
        askpass: false,
        target_user,
        title,
        message,
        cmd,
    })
}

fn is_root() -> bool {
    cmd_output("id", &["-u"])
        .map(|s| s.trim() == "0")
        .unwrap_or(false)
}

fn has_cached_sudo() -> bool {
    Command::new("sudo")
        .args(["-n", "-v"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn verify_sudo_password(secret: &str) -> Result<(), String> {
    let mut child = Command::new("sudo")
        .args(["-S", "-v", "-p", ""])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to invoke sudo: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{secret}");
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("Failed waiting for sudo: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        if err.to_lowercase().contains("not in the sudoers") {
            Err("Current user is not authorized in sudoers.".to_string())
        } else {
            Err("Incorrect password. Please try again.".to_string())
        }
    }
}

fn grant_x11_access(target_user: &str) {
    if std::env::var("DISPLAY").map(|v| !v.is_empty()).unwrap_or(false) {
        let _ = Command::new("xhost")
            .arg(format!("+SI:localuser:{target_user}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

fn run_elevated(target_user: &str, cmd: &[String]) -> i32 {
    grant_x11_access(target_user);
    let keep: Vec<&str> = PRESERVE_ENV_KEYS
        .iter()
        .copied()
        .filter(|k| std::env::var(k).map(|v| !v.is_empty()).unwrap_or(false))
        .collect();

    let mut c = Command::new("sudo");
    c.arg("-n");
    if !keep.is_empty() {
        c.arg(format!("--preserve-env={}", keep.join(",")));
    }
    if !target_user.is_empty() && target_user != "root" {
        c.args(["-u", target_user]);
    }
    c.arg("--").args(cmd);

    match c.status() {
        Ok(st) => st.code().unwrap_or(1),
        Err(e) => {
            eprintln!("unity-sudo: failed to execute sudo: {e}");
            127
        }
    }
}

enum AuthOutcome {
    AskpassSecret(String),
    SudoVerified,
    Cancelled,
}

fn run_auth_dialog(opts: &CliOpts) -> AuthOutcome {
    let outcome: Rc<RefCell<AuthOutcome>> = Rc::new(RefCell::new(AuthOutcome::Cancelled));
    let out_c = outcome.clone();

    let askpass = opts.askpass;
    let title = opts.title.clone();
    let message = opts.message.clone();
    let target_user = opts.target_user.clone();
    let cmd_preview = opts.cmd.join(" ");
    let cur_user = std::env::var("USER").unwrap_or_else(|_| "user".to_string());
    let cwd = std::env::current_dir()
        .map(|p| p.display().to_string())
        .unwrap_or_default();

    let mua_app = MuaApplication::new("org.unity78.Sudo");
    mua_app.app.set_flags(gio::ApplicationFlags::NON_UNIQUE);
    mua_app.app.connect_activate(move |gtk_app| {
        let win = Rc::new(MuaWindow::new(gtk_app, &title, 460, 260, 12.0));
        win.set_icon_name("system-lock-screen");
        win.window.set_resizable(false);
        win.window.set_keep_above(true);
        win.window.set_type_hint(gdk::WindowTypeHint::Dialog);
        win.window.set_position(gtk::WindowPosition::CenterAlways);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        root.set_border_width(18);
        win.content_area.pack_start(&root, true, true, 0);

        // Header with lock icon
        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        let lock_ic = load_icon_widget("system-lock-screen", 44);
        hdr.pack_start(&lock_ic, false, false, 0);

        let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let t_lbl = gtk::Label::new(None);
        t_lbl.set_xalign(0.0);
        t_lbl.set_markup(&format!(
            "<span size='large'><b>{}</b></span>",
            glib::markup_escape_text(&title)
        ));
        let m_lbl = gtk::Label::new(Some(&message));
        m_lbl.set_xalign(0.0);
        m_lbl.set_line_wrap(true);
        m_lbl.set_max_width_chars(44);
        m_lbl.style_context().add_class("mua-dim");
        col.pack_start(&t_lbl, false, false, 0);
        col.pack_start(&m_lbl, false, false, 0);
        hdr.pack_start(&col, true, true, 0);
        root.pack_start(&hdr, false, false, 0);

        // Password card
        let card = MuaGlassCard::new(8);
        let user_lbl = gtk::Label::new(Some(&format!("User: {cur_user}")));
        user_lbl.set_xalign(0.0);
        user_lbl.style_context().add_class("mua-dim");
        card.widget.pack_start(&user_lbl, false, false, 0);

        let pw_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let pw_entry = gtk::Entry::new();
        pw_entry.set_visibility(false);
        pw_entry.set_placeholder_text(Some("Password"));
        let b_eye = gtk::Button::with_label("Show");
        b_eye.style_context().add_class("mua-btn");
        pw_row.pack_start(&pw_entry, true, true, 0);
        pw_row.pack_end(&b_eye, false, false, 0);
        card.widget.pack_start(&pw_row, false, false, 0);

        let err_lbl = gtk::Label::new(None);
        err_lbl.set_xalign(0.0);
        err_lbl.set_line_wrap(true);
        err_lbl.set_no_show_all(true);
        card.widget.pack_start(&err_lbl, false, false, 0);
        root.pack_start(&card.widget, false, false, 0);

        // Expandable Details for sudo mode
        if !askpass && !cmd_preview.is_empty() {
            let exp = gtk::Expander::new(Some("Details"));
            let det = gtk::Box::new(gtk::Orientation::Vertical, 3);
            det.set_margin_top(4);
            for (k, v) in [
                ("Command", cmd_preview.as_str()),
                ("Run As", target_user.as_str()),
                ("Directory", cwd.as_str()),
            ] {
                let l = gtk::Label::new(Some(&format!("{k}: {v}")));
                l.set_xalign(0.0);
                l.set_ellipsize(pango::EllipsizeMode::Middle);
                l.style_context().add_class("mua-dim");
                det.pack_start(&l, false, false, 0);
            }
            exp.add(&det);
            root.pack_start(&exp, false, false, 0);
        }

        // Footer buttons + spinner
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let spinner = gtk::Spinner::new();
        spinner.set_no_show_all(true);
        foot.pack_start(&spinner, false, false, 0);

        let b_auth = gtk::Button::with_label("Authenticate");
        b_auth.style_context().add_class("mua-btn");
        b_auth.style_context().add_class("mua-btn-accent");
        let b_cancel = gtk::Button::with_label("Cancel");
        b_cancel.style_context().add_class("mua-btn");
        foot.pack_end(&b_auth, false, false, 0);
        foot.pack_end(&b_cancel, false, false, 0);
        root.pack_end(&foot, false, false, 0);

        // Show/hide toggle
        {
            let pe = pw_entry.clone();
            b_eye.connect_clicked(move |b| {
                let vis = !gtk::prelude::EntryExt::is_visible(&pe);
                pe.set_visibility(vis);
                b.set_label(if vis { "Hide" } else { "Show" });
            });
        }

        let attempts = Rc::new(Cell::new(0u32));
        let busy = Rc::new(Cell::new(false));

        let submit_fn: Rc<dyn Fn()> = {
            let w_sub = win.window.clone();
            let pe = pw_entry.clone();
            let el = err_lbl.clone();
            let sp = spinner.clone();
            let ba = b_auth.clone();
            let oc = out_c.clone();
            let att = attempts.clone();
            let bsy = busy.clone();
            Rc::new(move || {
                if bsy.get() {
                    return;
                }
                let secret = pe.text().to_string();
                if askpass {
                    *oc.borrow_mut() = AuthOutcome::AskpassSecret(secret);
                    w_sub.close();
                    return;
                }
                if secret.is_empty() {
                    el.set_markup("<span foreground='#ff8888'>Please enter your password.</span>");
                    el.show();
                    pe.grab_focus();
                    return;
                }

                bsy.set(true);
                ba.set_sensitive(false);
                pe.set_sensitive(false);
                el.hide();
                sp.show();
                sp.start();

                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let _ = tx.send(verify_sudo_password(&secret));
                });

                let w_c = w_sub.clone();
                let pe_c = pe.clone();
                let el_c = el.clone();
                let sp_c = sp.clone();
                let ba_c = ba.clone();
                let oc_c = oc.clone();
                let att_c = att.clone();
                let bsy_c = bsy.clone();
                glib::timeout_add_local(Duration::from_millis(50), move || match rx.try_recv() {
                    Ok(Ok(())) => {
                        sp_c.stop();
                        *oc_c.borrow_mut() = AuthOutcome::SudoVerified;
                        w_c.close();
                        glib::ControlFlow::Break
                    }
                    Ok(Err(msg)) => {
                        sp_c.stop();
                        sp_c.hide();
                        bsy_c.set(false);
                        ba_c.set_sensitive(true);
                        pe_c.set_sensitive(true);
                        let n = att_c.get() + 1;
                        att_c.set(n);
                        if n >= MAX_ATTEMPTS {
                            *oc_c.borrow_mut() = AuthOutcome::Cancelled;
                            w_c.close();
                        } else {
                            el_c.set_markup(&format!(
                                "<span foreground='#ff8888'>{} ({}/{})</span>",
                                glib::markup_escape_text(&msg),
                                n,
                                MAX_ATTEMPTS
                            ));
                            el_c.show();
                            pe_c.set_text("");
                            pe_c.grab_focus();
                        }
                        glib::ControlFlow::Break
                    }
                    Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                    Err(mpsc::TryRecvError::Disconnected) => {
                        sp_c.stop();
                        bsy_c.set(false);
                        glib::ControlFlow::Break
                    }
                });
            })
        };

        {
            let sf = submit_fn.clone();
            b_auth.connect_clicked(move |_| sf());
        }
        {
            let sf = submit_fn.clone();
            pw_entry.connect_activate(move |_| sf());
        }
        {
            let w_c = win.window.clone();
            b_cancel.connect_clicked(move |_| w_c.close());
        }
        {
            let w_c = win.window.clone();
            win.window.connect_key_press_event(move |_, ev| {
                if ev.keyval() == gdk::keys::constants::Escape {
                    w_c.close();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }

        // Global Menu
        {
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Authentication",
                vec![MuaMenuItem::action("_Cancel", "cancel", Some("Escape"), move || w_q.close())],
            );
        }

        win.show_all();
        pw_entry.grab_focus();
    });

    let _ = mua_app.app.run_with_args(&["unity-sudo"]);
    let res = std::mem::replace(&mut *outcome.borrow_mut(), AuthOutcome::Cancelled);
    res
}

fn main() {
    let opts = match parse_cli() {
        Ok(o) => o,
        Err(code) => std::process::exit(code),
    };

    if opts.askpass {
        match run_auth_dialog(&opts) {
            AuthOutcome::AskpassSecret(pw) => {
                println!("{pw}");
                std::process::exit(0);
            }
            _ => std::process::exit(1),
        }
    }

    if is_root() && opts.target_user == "root" {
        let err = Command::new(&opts.cmd[0]).args(&opts.cmd[1..]).exec();
        eprintln!("unity-sudo: failed to exec {}: {err}", opts.cmd[0]);
        std::process::exit(127);
    }

    if !has_cached_sudo() {
        match run_auth_dialog(&opts) {
            AuthOutcome::SudoVerified => {}
            _ => std::process::exit(126),
        }
    }

    let code = run_elevated(&opts.target_user, &opts.cmd);
    std::process::exit(code);
}
