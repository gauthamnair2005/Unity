//! Users & Profile, Default Apps, Online Accounts, Accessibility, and Details (About) pages.

use crate::sys;
use mua_sdk::prelude::*;
use std::cell::RefCell;
use std::f64::consts::PI;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;

fn show_change_password_dialog(win: &Rc<MuaWindow>) {
    let dlg = gtk::Window::new(gtk::WindowType::Toplevel);
    dlg.set_title("Change Password");
    dlg.set_transient_for(Some(&win.window));
    dlg.set_modal(true);
    dlg.set_decorated(false);
    dlg.set_resizable(false);
    dlg.set_position(gtk::WindowPosition::CenterOnParent);
    dlg.set_app_paintable(true);
    dlg.style_context().add_class("mua-window");
    if let Some(screen) = gtk::prelude::WidgetExt::screen(&dlg) {
        if let Some(vis) = screen.rgba_visual() {
            dlg.set_visual(Some(&vis));
        }
    }
    {
        let ch = win.chameleon.clone();
        dlg.connect_realize(move |w| apply_mua_glass_hint_window(w, ch.glass_enabled(), 10));
    }
    {
        let ch = win.chameleon.clone();
        dlg.connect_draw(move |w, cr| {
            let a = w.allocation();
            paint_mua_glass(cr, a.width() as f64, a.height() as f64, &ch, 10.0, true);
            glib::Propagation::Proceed
        });
    }

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 10);
    vb.set_border_width(22);
    vb.set_size_request(360, -1);

    let title = gtk::Label::new(None);
    title.set_markup("<span size='large'><b>Change Account Password</b></span>");
    title.set_xalign(0.0);
    vb.pack_start(&title, false, false, 0);

    let cur_e = gtk::Entry::new();
    cur_e.set_visibility(false);
    cur_e.set_placeholder_text(Some("Current password"));

    let new_e = gtk::Entry::new();
    new_e.set_visibility(false);
    new_e.set_placeholder_text(Some("New password"));

    let conf_e = gtk::Entry::new();
    conf_e.set_visibility(false);
    conf_e.set_placeholder_text(Some("Confirm new password"));

    let err_lbl = gtk::Label::new(Some(""));
    err_lbl.set_xalign(0.0);
    err_lbl.set_line_wrap(true);

    vb.pack_start(&cur_e, false, false, 0);
    vb.pack_start(&new_e, false, false, 0);
    vb.pack_start(&conf_e, false, false, 0);
    vb.pack_start(&err_lbl, false, false, 0);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_halign(gtk::Align::End);
    let b_cancel = gtk::Button::with_label("Cancel");
    b_cancel.style_context().add_class("mua-btn");
    let b_apply = gtk::Button::with_label("Update Password");
    b_apply.style_context().add_class("mua-btn");
    b_apply.style_context().add_class("mua-btn-accent");
    row.pack_start(&b_cancel, false, false, 0);
    row.pack_start(&b_apply, false, false, 0);
    vb.pack_start(&row, false, false, 4);

    {
        let d = dlg.clone();
        b_cancel.connect_clicked(move |_| d.close());
    }
    {
        let d = dlg.clone();
        let w = win.clone();
        let c1 = cur_e.clone();
        let n1 = new_e.clone();
        let n2 = conf_e.clone();
        let el = err_lbl.clone();
        b_apply.connect_clicked(move |_| {
            let cur = c1.text().to_string();
            let npw = n1.text().to_string();
            let cpw = n2.text().to_string();
            if npw.is_empty() || npw != cpw {
                el.set_markup("<span foreground='#E74C3C'>New passwords do not match or are empty.</span>");
                return;
            }
            if cur.is_empty() {
                el.set_markup("<span foreground='#F39C12'>Please enter your current password.</span>");
                return;
            }
            // Attempt standard `passwd` via stdin pipe; fallback to pkexec chpasswd
            let mut changed = false;
            if let Ok(mut ch) = Command::new("passwd")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
            {
                if let Some(mut stdin) = ch.stdin.take() {
                    let _ = write!(stdin, "{cur}\n{npw}\n{npw}\n");
                }
                if let Ok(out) = ch.wait_with_output() {
                    if out.status.success() {
                        changed = true;
                    }
                }
            }
            if !changed {
                let user = sys::current_username();
                if let Ok(mut ch) = Command::new("pkexec")
                    .arg("chpasswd")
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    if let Some(mut stdin) = ch.stdin.take() {
                        let _ = writeln!(stdin, "{user}:{npw}");
                    }
                    if let Ok(st) = ch.wait() {
                        changed = st.success();
                    }
                }
            }
            if changed {
                w.show_toast("Password updated successfully!", 2500);
                d.close();
            } else {
                el.set_markup("<span foreground='#E74C3C'>Password update failed. Check current password or policy requirements.</span>");
            }
        });
    }

    dlg.add(&vb);
    dlg.show_all();
}

pub fn build_users_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    let username = sys::current_username();
    let prof_json = read_json(&sys::profile_path()).unwrap_or_else(|| serde_json::json!({}));
    let init_name = prof_json
        .get("full_name")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(&username)
        .to_string();
    let init_email = prof_json
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let init_bio = prof_json
        .get("bio")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let init_avatar: Option<PathBuf> = prof_json
        .get("avatar_path")
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .or_else(|| {
            let face = home_dir().join(".face");
            if face.is_file() { Some(face) } else { None }
        });

    let avatar_state: Rc<RefCell<Option<PathBuf>>> = Rc::new(RefCell::new(init_avatar));

    let c_prof = MuaGlassCard::new(12);
    c_prof.widget.pack_start(
        &mua_section_header("User Profile", Some("avatar-default-symbolic")),
        false,
        false,
        0,
    );

    // Avatar row
    let av_row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let av_area = gtk::DrawingArea::new();
    av_area.set_size_request(84, 84);
    {
        let av_st = avatar_state.clone();
        av_area.connect_draw(move |_, cr| {
            let s = 84.0;
            let cx = s / 2.0;
            let cy = s / 2.0;
            let rad = s / 2.0 - 2.0;
            let pb = av_st
                .borrow()
                .as_ref()
                .and_then(|p| gdk_pixbuf::Pixbuf::from_file_at_scale(p, 84, 84, false).ok());

            let _ = cr.save();
            cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
            cr.clip();
            if let Some(ref p) = pb {
                cr.set_source_pixbuf(p, 0.0, 0.0);
                let _ = cr.paint();
            } else {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
                let _ = cr.paint();
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.85);
                cr.arc(cx, cy - 11.0, 13.0, 0.0, 2.0 * PI);
                let _ = cr.fill();
                cr.arc(cx, cy + 28.0, 26.0, PI, 2.0 * PI);
                let _ = cr.fill();
            }
            let _ = cr.restore();
            cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.45);
            cr.set_line_width(2.0);
            let _ = cr.stroke();
            glib::Propagation::Proceed
        });
    }
    av_row.pack_start(&av_area, false, false, 0);

    let av_col = gtk::Box::new(gtk::Orientation::Vertical, 6);
    av_col.set_valign(gtk::Align::Center);
    let user_lbl = gtk::Label::new(None);
    user_lbl.set_xalign(0.0);
    user_lbl.set_markup(&format!(
        "<span size='large'><b>{}</b></span>  <span alpha='70%'>@{}</span>",
        glib::markup_escape_text(&init_name),
        glib::markup_escape_text(&username)
    ));
    av_col.pack_start(&user_lbl, false, false, 0);

    let av_btns = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let b_pick_av = gtk::Button::with_label("Choose Avatar…");
    b_pick_av.style_context().add_class("mua-btn");
    let b_clear_av = gtk::Button::with_label("Remove");
    b_clear_av.style_context().add_class("mua-btn");
    av_btns.pack_start(&b_pick_av, false, false, 0);
    av_btns.pack_start(&b_clear_av, false, false, 0);
    av_col.pack_start(&av_btns, false, false, 0);
    av_row.pack_start(&av_col, true, true, 0);
    c_prof.widget.pack_start(&av_row, false, false, 0);

    {
        let w = win.clone();
        let av_st = avatar_state.clone();
        let da = av_area.clone();
        b_pick_av.connect_clicked(move |_| {
            let dlg = gtk::FileChooserDialog::with_buttons(
                Some("Select Profile Avatar"),
                Some(&w.window),
                gtk::FileChooserAction::Open,
                &[
                    ("Cancel", gtk::ResponseType::Cancel),
                    ("Select", gtk::ResponseType::Accept),
                ],
            );
            let f = gtk::FileFilter::new();
            f.set_name(Some("Images"));
            f.add_mime_type("image/png");
            f.add_mime_type("image/jpeg");
            f.add_mime_type("image/webp");
            dlg.add_filter(f);
            if dlg.run() == gtk::ResponseType::Accept {
                if let Some(p) = dlg.filename() {
                    let face = home_dir().join(".face");
                    let _ = std::fs::copy(&p, &face);
                    *av_st.borrow_mut() = Some(p);
                    da.queue_draw();
                    w.show_toast("Avatar updated (~/.face)", 1800);
                }
            }
            dlg.close();
        });
    }
    {
        let av_st = avatar_state.clone();
        let da = av_area.clone();
        let w = win.clone();
        b_clear_av.connect_clicked(move |_| {
            *av_st.borrow_mut() = None;
            let _ = std::fs::remove_file(home_dir().join(".face"));
            da.queue_draw();
            w.show_toast("Avatar removed", 1500);
        });
    }

    // Editable fields
    let e_name = gtk::Entry::new();
    e_name.set_text(&init_name);
    e_name.set_placeholder_text(Some("Full Name"));

    let e_email = gtk::Entry::new();
    e_email.set_text(&init_email);
    e_email.set_placeholder_text(Some("Email address"));

    let e_bio = gtk::Entry::new();
    e_bio.set_text(&init_bio);
    e_bio.set_placeholder_text(Some("Short bio or role"));

    for (lbl_t, entry) in [
        ("Full Name", &e_name),
        ("Email", &e_email),
        ("Bio", &e_bio),
    ] {
        let r = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let l = gtk::Label::new(Some(lbl_t));
        l.set_xalign(0.0);
        l.set_size_request(110, -1);
        r.pack_start(&l, false, false, 0);
        r.pack_start(entry, true, true, 0);
        c_prof.widget.pack_start(&r, false, false, 0);
    }

    let btn_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let b_save = gtk::Button::with_label("Save Profile");
    b_save.style_context().add_class("mua-btn");
    b_save.style_context().add_class("mua-btn-accent");
    let b_passwd = gtk::Button::with_label("Change Password…");
    b_passwd.style_context().add_class("mua-btn");
    btn_row.pack_start(&b_save, false, false, 0);
    btn_row.pack_end(&b_passwd, false, false, 0);
    c_prof.widget.pack_start(&btn_row, false, false, 6);

    {
        let w = win.clone();
        let en = e_name.clone();
        let ee = e_email.clone();
        let eb = e_bio.clone();
        let av_st = avatar_state.clone();
        let ul = user_lbl.clone();
        let uname = username.clone();
        b_save.connect_clicked(move |_| {
            let fnm = en.text().trim().to_string();
            let em = ee.text().trim().to_string();
            let bio = eb.text().trim().to_string();
            let av_str = av_st
                .borrow()
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            if let Some(ref p) = *av_st.borrow() {
                let face = home_dir().join(".face");
                if *p != face {
                    let _ = std::fs::copy(p, &face);
                }
            }
            let payload = serde_json::json!({
                "username": uname,
                "full_name": fnm,
                "email": em,
                "bio": bio,
                "avatar_path": av_str,
            });
            let _ = write_json(&sys::profile_path(), &payload);
            ul.set_markup(&format!(
                "<span size='large'><b>{}</b></span>  <span alpha='70%'>@{}</span>",
                glib::markup_escape_text(if fnm.is_empty() { &uname } else { &fnm }),
                glib::markup_escape_text(&uname)
            ));
            w.show_toast("User profile saved (~/.config/unity-7.8/profile.json)", 2000);
        });
    }
    {
        let w = win.clone();
        b_passwd.connect_clicked(move |_| show_change_password_dialog(&w));
    }

    vb.pack_start(&c_prof.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}

pub fn build_default_apps_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    let card = MuaGlassCard::new(10);
    card.widget.pack_start(
        &mua_section_header(
            "Default Applications",
            Some("preferences-desktop-default-applications-symbolic"),
        ),
        false,
        false,
        0,
    );

    let specs: &[(&str, &str, &[&str], &str, &[(&str, &str)])] = &[
        (
            "Web Browser",
            "WebBrowser",
            &["x-scheme-handler/http", "x-scheme-handler/https", "text/html"],
            "firefox.desktop",
            &[
                ("firefox.desktop", "Firefox Web Browser"),
                ("chromium.desktop", "Chromium Web Browser"),
                ("google-chrome.desktop", "Google Chrome"),
                ("unity-browser.desktop", "Unity Web Browser"),
            ],
        ),
        (
            "Mail",
            "Email",
            &["x-scheme-handler/mailto"],
            "unity-mail.desktop",
            &[
                ("unity-mail.desktop", "Unity Mail (unity-mail.desktop)"),
                ("thunderbird.desktop", "Thunderbird Mail"),
            ],
        ),
        (
            "Calendar",
            "Calendar",
            &["text/calendar"],
            "unity-calendar.desktop",
            &[
                ("unity-calendar.desktop", "Unity Calendar (unity-calendar.desktop)"),
                ("org.gnome.Calendar.desktop", "GNOME Calendar"),
            ],
        ),
        (
            "Files",
            "FileManager",
            &["inode/directory"],
            "unity-files.desktop",
            &[
                ("unity-files.desktop", "Unity Files (unity-files.desktop)"),
                ("org.gnome.Nautilus.desktop", "Files (Nautilus)"),
            ],
        ),
        (
            "Music",
            "Audio",
            &["audio/mpeg", "audio/flac", "audio/ogg"],
            "unity-music.desktop",
            &[
                ("unity-music.desktop", "Unity Music (unity-music.desktop)"),
                ("rhythmbox.desktop", "Rhythmbox"),
            ],
        ),
        (
            "Video",
            "Video",
            &["video/mp4", "video/x-matroska", "video/webm"],
            "unity-media-player.desktop",
            &[
                ("unity-media-player.desktop", "Unity Media Player (unity-media-player.desktop)"),
                ("vlc.desktop", "VLC Media Player"),
                ("mpv.desktop", "mpv Media Player"),
            ],
        ),
        (
            "Photos",
            "Graphics",
            &["image/jpeg", "image/png", "image/webp"],
            "unity-photos.desktop",
            &[
                ("unity-photos.desktop", "Unity Photos (unity-photos.desktop)"),
                ("eog.desktop", "Image Viewer"),
            ],
        ),
        (
            "Terminal",
            "TerminalEmulator",
            &["x-scheme-handler/terminal"],
            "unity-terminal.desktop",
            &[
                ("unity-terminal.desktop", "Unity Terminal (unity-terminal.desktop)"),
                ("org.gnome.Terminal.desktop", "GNOME Terminal"),
            ],
        ),
    ];

    for &(label, cat_hint, mimes, fallback, preferred) in specs {
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let l = gtk::Label::new(Some(label));
        l.set_xalign(0.0);
        l.set_size_request(140, -1);

        let combo = gtk::ComboBoxText::new();
        let candidates = sys::scan_desktop_candidates(cat_hint, preferred);
        for (id, disp) in &candidates {
            combo.append(Some(id), disp);
        }

        let current = sys::query_default_desktop(mimes[0], fallback);
        if !combo.set_active_id(Some(&current)) {
            combo.append(Some(&current), &current);
            combo.set_active_id(Some(&current));
        }

        let w = win.clone();
        let mimes_owned: Vec<&'static str> = mimes.to_vec();
        let lbl_owned = label.to_string();
        combo.connect_changed(move |cb| {
            if let Some(id) = cb.active_id() {
                let id_s = id.to_string();
                sys::set_default_desktop(&mimes_owned, &id_s);
                if lbl_owned == "Terminal" {
                    let exec_bin = id_s.trim_end_matches(".desktop");
                    sys::gsettings_set_string(
                        "org.gnome.desktop.default-applications.terminal",
                        "exec",
                        exec_bin,
                    );
                }
                w.show_toast(&format!("Default {lbl_owned}: {id_s}"), 1800);
            }
        });

        row.pack_start(&l, false, false, 0);
        row.pack_end(&combo, true, true, 0);
        card.widget.pack_start(&row, false, false, 2);
    }

    vb.pack_start(&card.widget, false, false, 0);
    sc.add(&vb);
    sc.upcast()
}

#[derive(Clone)]
struct AccountEntry {
    provider: String,
    display_name: String,
    email: String,
    server: String,
    port: String,
}

fn load_accounts() -> Vec<AccountEntry> {
    let Some(val) = read_json(&sys::accounts_path()) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| {
            Some(AccountEntry {
                provider: v.get("provider")?.as_str()?.to_string(),
                display_name: v.get("display_name")?.as_str()?.to_string(),
                email: v.get("email").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                server: v.get("server").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                port: v.get("port").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            })
        })
        .collect()
}

fn save_accounts(list: &[AccountEntry]) {
    let arr: Vec<serde_json::Value> = list
        .iter()
        .map(|a| {
            serde_json::json!({
                "provider": a.provider,
                "display_name": a.display_name,
                "email": a.email,
                "server": a.server,
                "port": a.port,
            })
        })
        .collect();
    let _ = write_json(&sys::accounts_path(), &serde_json::Value::Array(arr));
}

pub fn build_accounts_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    let accounts: Rc<RefCell<Vec<AccountEntry>>> = Rc::new(RefCell::new(load_accounts()));

    // ── Configured Accounts Card ──
    let c_list = MuaGlassCard::new(10);
    c_list.widget.pack_start(
        &mua_section_header("Connected Online Accounts", Some("mail-unread-symbolic")),
        false,
        false,
        0,
    );
    let list_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    c_list.widget.pack_start(&list_box, false, false, 0);
    vb.pack_start(&c_list.widget, false, false, 0);

    let rebuild_list: Rc<RefCell<Option<Rc<dyn Fn()>>>> = Rc::new(RefCell::new(None));
    {
        let lb = list_box.clone();
        let accs = accounts.clone();
        let w = win.clone();
        let rl_ref = rebuild_list.clone();
        let f: Rc<dyn Fn()> = Rc::new(move || {
            for ch in lb.children() {
                lb.remove(&ch);
            }
            let cur = accs.borrow().clone();
            if cur.is_empty() {
                let l = gtk::Label::new(Some("No online accounts configured yet."));
                l.set_xalign(0.0);
                l.style_context().add_class("mua-dim");
                lb.pack_start(&l, false, false, 4);
            } else {
                for (idx, a) in cur.iter().enumerate() {
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                    let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
                    let t = gtk::Label::new(None);
                    t.set_xalign(0.0);
                    t.set_markup(&format!(
                        "<b>{}</b>  <span alpha='75%'>[{}]</span>",
                        glib::markup_escape_text(&a.display_name),
                        glib::markup_escape_text(&a.provider)
                    ));
                    let sub_str = if a.server.is_empty() {
                        a.email.clone()
                    } else if a.port.is_empty() {
                        format!("{}  ·  {}", a.email, a.server)
                    } else {
                        format!("{}  ·  {}:{}", a.email, a.server, a.port)
                    };
                    let s = gtk::Label::new(Some(&sub_str));
                    s.set_xalign(0.0);
                    s.style_context().add_class("mua-dim");
                    col.pack_start(&t, false, false, 0);
                    col.pack_start(&s, false, false, 0);
                    row.pack_start(&col, true, true, 0);

                    let b_rm = gtk::Button::with_label("Remove");
                    b_rm.style_context().add_class("mua-btn");
                    let accs_c = accs.clone();
                    let w_c = w.clone();
                    let rl_c = rl_ref.clone();
                    b_rm.connect_clicked(move |_| {
                        {
                            let mut list = accs_c.borrow_mut();
                            if idx < list.len() {
                                list.remove(idx);
                            }
                            save_accounts(&list);
                        }
                        w_c.show_toast("Account removed", 1600);
                        if let Some(cb) = rl_c.borrow().as_ref() {
                            cb();
                        }
                    });
                    row.pack_end(&b_rm, false, false, 0);
                    lb.pack_start(&row, false, false, 4);
                }
            }
            lb.show_all();
        });
        *rebuild_list.borrow_mut() = Some(f.clone());
        f();
    }

    // ── Add Account Card ──
    let c_add = MuaGlassCard::new(10);
    c_add.widget.pack_start(
        &mua_section_header("Add Online Account", Some("list-add-symbolic")),
        false,
        false,
        0,
    );

    let prov_combo = gtk::ComboBoxText::new();
    for p in ["IMAP/SMTP", "CalDAV", "Nextcloud", "Google"] {
        prov_combo.append(Some(p), p);
    }
    prov_combo.set_active(Some(0));

    let e_disp = gtk::Entry::new();
    e_disp.set_placeholder_text(Some("Display Name (e.g. Work Mail)"));
    let e_email = gtk::Entry::new();
    e_email.set_placeholder_text(Some("Email or Username"));
    let e_srv = gtk::Entry::new();
    e_srv.set_placeholder_text(Some("Server URL / Host (e.g. imap.example.com)"));
    let e_port = gtk::Entry::new();
    e_port.set_placeholder_text(Some("Port (optional, e.g. 993)"));

    let r_p = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let lp = gtk::Label::new(Some("Provider"));
    lp.set_xalign(0.0);
    lp.set_size_request(110, -1);
    r_p.pack_start(&lp, false, false, 0);
    r_p.pack_start(&prov_combo, true, true, 0);
    c_add.widget.pack_start(&r_p, false, false, 0);

    for (lbl, ent) in [
        ("Account Name", &e_disp),
        ("Email / User", &e_email),
        ("Server", &e_srv),
        ("Port", &e_port),
    ] {
        let r = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let l = gtk::Label::new(Some(lbl));
        l.set_xalign(0.0);
        l.set_size_request(110, -1);
        r.pack_start(&l, false, false, 0);
        r.pack_start(ent, true, true, 0);
        c_add.widget.pack_start(&r, false, false, 0);
    }

    let b_add = gtk::Button::with_label("+ Add Account");
    b_add.style_context().add_class("mua-btn");
    b_add.style_context().add_class("mua-btn-accent");
    b_add.set_halign(gtk::Align::Start);
    {
        let w = win.clone();
        let accs = accounts.clone();
        let rl = rebuild_list.clone();
        let pc = prov_combo.clone();
        let ed = e_disp.clone();
        let ee = e_email.clone();
        let es = e_srv.clone();
        let ep = e_port.clone();
        b_add.connect_clicked(move |_| {
            let provider = pc
                .active_id()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "IMAP/SMTP".into());
            let email = ee.text().trim().to_string();
            let disp = {
                let d = ed.text().trim().to_string();
                if d.is_empty() { email.clone() } else { d }
            };
            if disp.is_empty() {
                w.show_toast("Please enter an Account Name or Email", 1800);
                return;
            }
            {
                let mut list = accs.borrow_mut();
                list.push(AccountEntry {
                    provider: provider.clone(),
                    display_name: disp.clone(),
                    email,
                    server: es.text().trim().to_string(),
                    port: ep.text().trim().to_string(),
                });
                save_accounts(&list);
            }
            ed.set_text("");
            ee.set_text("");
            es.set_text("");
            ep.set_text("");
            if let Some(cb) = rl.borrow().as_ref() {
                cb();
            }
            w.show_toast(&format!("Added {provider} account: {disp}"), 2000);
        });
    }
    c_add.widget.pack_start(&b_add, false, false, 4);
    vb.pack_start(&c_add.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}

pub fn build_accessibility_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    let card = MuaGlassCard::new(10);
    card.widget.pack_start(
        &mua_section_header(
            "Universal Access & Assistive Technologies",
            Some("preferences-desktop-accessibility-symbolic"),
        ),
        false,
        false,
        0,
    );

    let tweak = sys::load_tweak_map();
    let osk_running = cmd_output("pgrep", &["-f", "unity-osk"])
        .map(|s| !s.trim().is_empty())
        .unwrap_or_else(|| sys::tweak_get_bool(&tweak, "osk_enabled", false));

    {
        let w = win.clone();
        card.widget.pack_start(
            &mua_switch_row(
                "On-Screen Keyboard",
                "Show the resizable Unity Chameleon Glass touch keyboard",
                osk_running,
                move |on| {
                    sys::save_tweak_kv("osk_enabled", serde_json::json!(on));
                    if on {
                        spawn_detached("/opt/unity-7.8/bin/unity-osk || unity-osk");
                        w.show_toast("On-Screen Keyboard launched", 1800);
                    } else {
                        spawn_detached("pkill -f unity-osk || true");
                        w.show_toast("On-Screen Keyboard stopped", 1800);
                    }
                },
            ),
            false,
            false,
            0,
        );
    }

    let cur_scale = sys::gsettings_get_double("org.gnome.desktop.interface", "text-scaling-factor", 1.0);
    {
        let w = win.clone();
        card.widget.pack_start(
            &mua_switch_row(
                "Large Text",
                "Increase interface text scaling to 125% for easier readability",
                cur_scale >= 1.20,
                move |on| {
                    let factor = if on { 1.25 } else { 1.0 };
                    sys::gsettings_set_double("org.gnome.desktop.interface", "text-scaling-factor", factor);
                    w.show_toast(
                        if on { "Large Text enabled (1.25×)" } else { "Standard Text size (1.0×)" },
                        1800,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }

    let cur_hc = sys::gsettings_get_bool("org.gnome.desktop.a11y.interface", "high-contrast", false);
    {
        let w = win.clone();
        card.widget.pack_start(
            &mua_switch_row(
                "High Contrast",
                "Boost foreground/background contrast across GTK applications",
                cur_hc,
                move |on| {
                    sys::gsettings_set_bool("org.gnome.desktop.a11y.interface", "high-contrast", on);
                    sys::gsettings_set_string(
                        "org.gnome.desktop.interface",
                        "gtk-theme",
                        if on { "HighContrast" } else { "Ambiance" },
                    );
                    sys::save_tweak_kv("high_contrast", serde_json::json!(on));
                    w.show_toast(
                        if on { "High Contrast enabled" } else { "High Contrast disabled" },
                        1800,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }

    vb.pack_start(&card.widget, false, false, 0);
    sc.add(&vb);
    sc.upcast()
}

pub fn build_details_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    let info = sys::read_system_details();

    // Hero badge card
    let hero = MuaGlassCard::new(8);
    let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let ic = load_icon_widget("distributor-logo", 56);
    hbox.pack_start(&ic, false, false, 0);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let t = gtk::Label::new(None);
    t.set_xalign(0.0);
    t.set_markup(&format!(
        "<span size='x-large'><b>{}</b></span>",
        glib::markup_escape_text(&info.os_name)
    ));
    let sub = gtk::Label::new(Some(&info.desktop));
    sub.set_xalign(0.0);
    sub.style_context().add_class("mua-dim");
    col.pack_start(&t, false, false, 0);
    col.pack_start(&sub, false, false, 0);
    hbox.pack_start(&col, true, true, 0);
    hero.widget.pack_start(&hbox, false, false, 0);
    vb.pack_start(&hero.widget, false, false, 0);

    // Hardware specs card
    let c_hw = MuaGlassCard::new(10);
    c_hw.widget.pack_start(
        &mua_section_header("Hardware & System Information", Some("computer-symbolic")),
        false,
        false,
        0,
    );

    let rows = [
        ("Device Name", info.hostname.clone()),
        ("Operating System", info.os_name.clone()),
        ("Desktop", info.desktop.clone()),
        ("Kernel", info.kernel.clone()),
        ("Processor (CPU)", info.cpu.clone()),
        ("Graphics (GPU)", info.gpu.clone()),
        ("Memory (RAM)", info.ram.clone()),
        ("Storage (/)", info.disk.clone()),
    ];

    let mut plain_summary = String::new();
    for (k, v) in &rows {
        plain_summary.push_str(&format!("{k}: {v}\n"));
        let r = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        let kl = gtk::Label::new(Some(k));
        kl.set_xalign(0.0);
        kl.set_size_request(155, -1);
        kl.style_context().add_class("mua-dim");

        let vl = gtk::Label::new(Some(v));
        vl.set_xalign(0.0);
        vl.set_line_wrap(true);
        vl.set_selectable(true);

        r.pack_start(&kl, false, false, 0);
        r.pack_start(&vl, true, true, 0);
        c_hw.widget.pack_start(&r, false, false, 2);
    }

    let b_copy = gtk::Button::with_label("Copy System Info");
    b_copy.style_context().add_class("mua-btn");
    b_copy.set_halign(gtk::Align::Start);
    {
        let w = win.clone();
        b_copy.connect_clicked(move |_| {
            let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
            cb.set_text(&plain_summary);
            cb.store();
            w.show_toast("System information copied to clipboard", 1800);
        });
    }
    c_hw.widget.pack_start(&b_copy, false, false, 6);
    vb.pack_start(&c_hw.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}
