//! System Logs (`unity-logs`) — Native Rust Modern Unity App (MUA)
//! 100% identical Unity 7.8 Chameleon Blurred Glass UI powered by `mua-rs` + `/opt/unity-7.8/share/mua/mua.css`.

use gtk::prelude::*;
use mua_widgets::{
    mua_search_bar, show_mua_dialog, MuaApplication, MuaLensBar, MuaMenuItem, MuaWindow,
};
use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;

struct LogsState {
    win: Rc<MuaWindow>,
    scope: RefCell<String>,
    lines: RefCell<Vec<String>>,
    query: RefCell<String>,
    textview: gtk::TextView,
    status_lbl: gtk::Label,
}

impl LogsState {
    fn apply_filter(&self) {
        let q = self.query.borrow().clone();
        let all = self.lines.borrow();
        let mut shown = String::new();
        let mut count = 0usize;
        for ln in all.iter() {
            if q.is_empty() || ln.to_lowercase().contains(&q) {
                if count > 0 {
                    shown.push('\n');
                }
                shown.push_str(ln);
                count += 1;
            }
        }
        if let Some(buf) = self.textview.buffer() {
            buf.set_text(&shown);
        }
        self.status_lbl.set_text(&format!(
            "Showing {} of {} log entries ({})",
            count,
            all.len(),
            self.scope.borrow()
        ));
    }

    fn reload_logs(self: &Rc<Self>) {
        self.status_lbl.set_text("Reading journalctl…");
        let scope = self.scope.borrow().clone();
        let args: Vec<&'static str> = match scope.as_str() {
            "errors" => vec!["-p", "err..emerg", "-n", "300", "--no-pager", "-o", "short-iso"],
            "kernel" => vec!["-k", "-n", "300", "--no-pager", "-o", "short-iso"],
            "boot" => vec!["-b", "-n", "400", "--no-pager", "-o", "short-iso"],
            "all" => vec!["--user", "-n", "400", "--no-pager", "-o", "short-iso"],
            _ => vec!["--user", "-u", "unity-78-*", "-n", "400", "--no-pager", "-o", "short-iso"],
        };

        let (tx, rx) = std::sync::mpsc::channel::<Vec<String>>();
        std::thread::spawn(move || {
            let lines = match Command::new("journalctl").args(&args).output() {
                Ok(out) => {
                    let stdout = String::from_utf8_lossy(&out.stdout);
                    let text = if stdout.trim().is_empty() && !out.stderr.is_empty() {
                        String::from_utf8_lossy(&out.stderr).into_owned()
                    } else {
                        stdout.into_owned()
                    };
                    text.lines().map(|l| l.to_string()).collect()
                }
                Err(e) => vec![format!("Failed to query journalctl: {e}")],
            };
            let _ = tx.send(lines);
        });

        let st = Rc::downgrade(self);
        glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
            match rx.try_recv() {
                Ok(lines) => {
                    if let Some(s) = st.upgrade() {
                        *s.lines.borrow_mut() = lines;
                        s.apply_filter();
                    }
                    glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    fn copy_logs(&self) {
        if let Some(buf) = self.textview.buffer() {
            let txt = buf.text(&buf.start_iter(), &buf.end_iter(), true);
            if let Some(s) = txt {
                let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
                cb.set_text(&s);
                self.win.show_toast("Copied logs to clipboard", 2200);
            }
        }
    }

    fn export_logs(&self) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Export System Logs"),
            Some(&self.win.window),
            gtk::FileChooserAction::Save,
            &[("_Cancel", gtk::ResponseType::Cancel), ("_Export", gtk::ResponseType::Accept)],
        );
        let stamp = glib::DateTime::now_local()
            .and_then(|dt| dt.format("%Y%m%d-%H%M"))
            .map(|s| s.to_string())
            .unwrap_or_else(|_| "now".to_string());
        dlg.set_current_name(&format!("unity78-logs-{}-{}.log", self.scope.borrow(), stamp));
        if dlg.run() == gtk::ResponseType::Accept {
            if let (Some(path), Some(buf)) = (dlg.filename(), self.textview.buffer()) {
                if let Some(txt) = buf.text(&buf.start_iter(), &buf.end_iter(), true) {
                    if std::fs::write(&path, format!("{txt}\n")).is_ok() {
                        self.win.show_toast("Exported log file", 2200);
                    }
                }
            }
        }
        dlg.close();
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Logs");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "System Logs", 1060, 680, 10.0));
        win.set_icon_name("unity-logs");

        let vb = gtk::Box::new(gtk::Orientation::Vertical, 8);
        vb.set_border_width(12);

        let textview = gtk::TextView::new();
        textview.set_editable(false);
        textview.set_monospace(true);
        textview.set_wrap_mode(gtk::WrapMode::WordChar);
        textview.style_context().add_class("mua-code");

        let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        sc.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        sc.add(&textview);

        let status_lbl = gtk::Label::new(Some("Loading journal…"));
        status_lbl.set_xalign(0.0);
        status_lbl.style_context().add_class("mua-dim");

        let state = Rc::new(LogsState {
            win: win.clone(),
            scope: RefCell::new("unity".to_string()),
            lines: RefCell::new(Vec::new()),
            query: RefCell::new(String::new()),
            textview,
            status_lbl: status_lbl.clone(),
        });

        let search_bar = {
            let st = state.clone();
            mua_search_bar("Filter log messages, units, PIDs…", move |q| {
                *st.query.borrow_mut() = q.trim().to_lowercase();
                st.apply_filter();
            })
        };
        vb.pack_start(&search_bar, false, false, 0);
        vb.pack_start(&sc, true, true, 0);
        vb.pack_start(&status_lbl, false, false, 0);
        win.content_area.pack_start(&vb, true, true, 0);

        // Header right buttons
        let btn_exp = gtk::Button::with_label("Export…");
        btn_exp.style_context().add_class("mua-btn");
        {
            let st = state.clone();
            btn_exp.connect_clicked(move |_| st.export_logs());
        }
        win.header_right.pack_end(&btn_exp, false, false, 4);

        let btn_ref = gtk::Button::with_label("↻ Refresh");
        btn_ref.style_context().add_class("mua-icon-btn");
        {
            let st = state.clone();
            btn_ref.connect_clicked(move |_| st.reload_logs());
        }
        win.header_right.pack_end(&btn_ref, false, false, 2);

        // Bottom Lens Bar
        let lens_bar = {
            let st = state.clone();
            MuaLensBar::new(
                &[
                    ("unity", "Unity 7.8", "applications-system-symbolic"),
                    ("errors", "Errors", "dialog-error-symbolic"),
                    ("kernel", "Kernel", "computer-symbolic"),
                    ("boot", "Current Boot", "system-run-symbolic"),
                    ("all", "All User", "text-x-generic-symbolic"),
                ],
                move |scope_id| {
                    *st.scope.borrow_mut() = scope_id.to_string();
                    st.reload_logs();
                },
            )
        };
        win.set_lens_bar(&lens_bar);

        // Unity Global Menu & Alt HUD
        {
            let st_r = state.clone();
            let st_c = state.clone();
            let st_e = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Logs",
                vec![
                    MuaMenuItem::action("_Refresh", "refresh", Some("<Ctrl>r"), move || st_r.reload_logs()),
                    MuaMenuItem::action("_Copy Filtered Logs", "copy", Some("<Ctrl><Shift>c"), move || st_c.copy_logs()),
                    MuaMenuItem::action("_Export Log File…", "export", Some("<Ctrl>s"), move || st_e.export_logs()),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Ctrl>q"), move || w_q.close()),
                ],
            );
            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About System Logs", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "System Logs (Rust MUA)",
                        "Unity 7.8 native Rust systemd Journal & Diagnostics Viewer.",
                    );
                })],
            );
        }

        win.show_all();
        state.reload_logs();
    })
}
