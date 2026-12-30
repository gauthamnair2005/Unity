//! Screenshot (`unity-screenshot`) — Native Rust Modern Unity App (MUA)
//! Full Screen, Active Window, and Select Area screenshot capture with delay, live preview
//! thumbnail, Save to `~/Pictures/Screenshots/`, and Copy to Clipboard (`wl-copy`/`xclip`).

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptureMode {
    FullScreen,
    ActiveWindow,
    SelectArea,
}

fn screenshots_dir() -> PathBuf {
    let dir = home_dir().join("Pictures").join("Screenshots");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn default_filename() -> String {
    let stamp = glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format("%Y%m%d-%H%M%S").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "capture".to_string());
    format!("Screenshot-{stamp}.png")
}

fn which_exists(prog: &str) -> bool {
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            if dir.join(prog).is_file() {
                return true;
            }
        }
    }
    false
}

fn run_capture(mode: CaptureMode, out_path: &Path) -> Result<(), String> {
    let out_s = out_path.to_string_lossy().to_string();
    let is_wayland = std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false);

    if is_wayland && which_exists("grim") {
        match mode {
            CaptureMode::FullScreen => {
                let st = Command::new("grim").arg(&out_s).status();
                if st.map(|s| s.success()).unwrap_or(false) {
                    return Ok(());
                }
            }
            CaptureMode::SelectArea => {
                if which_exists("slurp") {
                    if let Some(geom) = cmd_output("slurp", &[]) {
                        let g = geom.trim();
                        if g.is_empty() {
                            return Err("Area selection cancelled".into());
                        }
                        let st = Command::new("grim").args(["-g", g, &out_s]).status();
                        if st.map(|s| s.success()).unwrap_or(false) {
                            return Ok(());
                        }
                    } else {
                        return Err("Area selection cancelled".into());
                    }
                }
            }
            CaptureMode::ActiveWindow => {
                // Try Hyprland or Sway focused window geometry, else fall back to full output
                let geom = cmd_output("hyprctl", &["activewindow", "-j"]).and_then(|j| {
                    let v: serde_json::Value = serde_json::from_str(&j).ok()?;
                    let at = v.get("at")?.as_array()?;
                    let sz = v.get("size")?.as_array()?;
                    Some(format!(
                        "{},{} {}x{}",
                        at.first()?.as_i64()?,
                        at.get(1)?.as_i64()?,
                        sz.first()?.as_i64()?,
                        sz.get(1)?.as_i64()?
                    ))
                });
                let st = if let Some(g) = geom {
                    Command::new("grim").args(["-g", &g, &out_s]).status()
                } else {
                    Command::new("grim").arg(&out_s).status()
                };
                if st.map(|s| s.success()).unwrap_or(false) {
                    return Ok(());
                }
            }
        }
    }

    // X11 / universal fallbacks: ImageMagick `import`, `scrot`, `gnome-screenshot`
    if which_exists("import") {
        let status = match mode {
            CaptureMode::FullScreen => Command::new("import").args(["-window", "root", &out_s]).status(),
            CaptureMode::ActiveWindow => {
                let wid = cmd_output("xdotool", &["getactivewindow"])
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "root".to_string());
                Command::new("import").args(["-window", &wid, &out_s]).status()
            }
            CaptureMode::SelectArea => Command::new("import").arg(&out_s).status(),
        };
        if status.map(|s| s.success()).unwrap_or(false) && out_path.is_file() {
            return Ok(());
        }
    }

    if which_exists("scrot") {
        let status = match mode {
            CaptureMode::FullScreen => Command::new("scrot").args(["-o", &out_s]).status(),
            CaptureMode::ActiveWindow => Command::new("scrot").args(["-o", "-u", &out_s]).status(),
            CaptureMode::SelectArea => Command::new("scrot").args(["-o", "-s", &out_s]).status(),
        };
        if status.map(|s| s.success()).unwrap_or(false) && out_path.is_file() {
            return Ok(());
        }
    }

    if which_exists("gnome-screenshot") {
        let mut cmd = Command::new("gnome-screenshot");
        match mode {
            CaptureMode::FullScreen => {}
            CaptureMode::ActiveWindow => {
                cmd.arg("-w");
            }
            CaptureMode::SelectArea => {
                cmd.arg("-a");
            }
        }
        cmd.args(["-f", &out_s]);
        if cmd.status().map(|s| s.success()).unwrap_or(false) && out_path.is_file() {
            return Ok(());
        }
    }

    Err("No screenshot backend succeeded (install grim+slurp, imagemagick, or scrot)".into())
}

fn copy_image_to_clipboard(path: &Path) -> bool {
    let is_wayland = std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.is_empty())
        .unwrap_or(false);

    if is_wayland && which_exists("wl-copy") {
        if let Ok(file) = std::fs::File::open(path) {
            if Command::new("wl-copy")
                .args(["--type", "image/png"])
                .stdin(Stdio::from(file))
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .is_ok()
            {
                return true;
            }
        }
    }

    if which_exists("xclip") {
        if let Ok(st) = Command::new("xclip")
            .args([
                "-selection",
                "clipboard",
                "-t",
                "image/png",
                "-i",
                &path.to_string_lossy(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
        {
            if st.success() {
                return true;
            }
        }
    }

    if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file(path) {
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        cb.set_image(&pb);
        return true;
    }
    false
}

struct ShotState {
    win: Rc<MuaWindow>,
    mode: Cell<CaptureMode>,
    hide_win: Cell<bool>,
    delay_spin: gtk::SpinButton,
    preview_img: gtk::Image,
    meta_lbl: gtk::Label,
    status_lbl: gtk::Label,
    last_capture: RefCell<Option<PathBuf>>,
    b_capture: gtk::Button,
    b_save: gtk::Button,
    b_copy: gtk::Button,
    rb_full: gtk::RadioButton,
    rb_win: gtk::RadioButton,
    rb_area: gtk::RadioButton,
}

impl ShotState {
    fn set_mode(&self, m: CaptureMode) {
        self.mode.set(m);
        match m {
            CaptureMode::FullScreen => self.rb_full.set_active(true),
            CaptureMode::ActiveWindow => self.rb_win.set_active(true),
            CaptureMode::SelectArea => self.rb_area.set_active(true),
        }
    }

    fn take_screenshot(self: &Rc<Self>) {
        let mode = self.mode.get();
        let delay = self.delay_spin.value() as u64;
        let hide = self.hide_win.get();
        let out_path = std::env::temp_dir().join(format!(
            "unity-screenshot-{}.png",
            std::process::id()
        ));

        self.b_capture.set_sensitive(false);
        self.status_lbl.set_text(if delay > 0 {
            "Waiting for delay…"
        } else {
            "Capturing screenshot…"
        });

        if hide {
            self.win.window.hide();
        }

        let (tx, rx) = mpsc::channel();
        let p_clone = out_path.clone();
        std::thread::spawn(move || {
            let wait_ms = delay * 1000 + if hide { 260 } else { 80 };
            std::thread::sleep(Duration::from_millis(wait_ms));
            let res = run_capture(mode, &p_clone).map(|_| p_clone);
            let _ = tx.send(res);
        });

        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(60), move || {
            let Some(st) = st_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match rx.try_recv() {
                Ok(res) => {
                    if hide {
                        st.win.window.show();
                        st.win.window.present();
                    }
                    st.b_capture.set_sensitive(true);
                    match res {
                        Ok(path) => {
                            st.load_preview(&path);
                            *st.last_capture.borrow_mut() = Some(path);
                            st.b_save.set_sensitive(true);
                            st.b_copy.set_sensitive(true);
                            st.status_lbl.set_text("Captured! Save or copy to clipboard.");
                            st.win.show_toast("Screenshot captured", 2000);
                        }
                        Err(e) => {
                            st.status_lbl.set_text(&e);
                            st.win.show_toast(&e, 3200);
                        }
                    }
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => {
                    if hide {
                        st.win.window.show();
                    }
                    st.b_capture.set_sensitive(true);
                    glib::ControlFlow::Break
                }
            }
        });
    }

    fn load_preview(&self, path: &Path) {
        let size_str = std::fs::metadata(path)
            .map(|m| format_bytes(m.len()))
            .unwrap_or_default();
        if let Ok(full) = gdk_pixbuf::Pixbuf::from_file(path) {
            let w = full.width();
            let h = full.height();
            self.meta_lbl
                .set_text(&format!("Resolution: {w} × {h} px  •  Size: {size_str}"));
        }
        if let Ok(thumb) = gdk_pixbuf::Pixbuf::from_file_at_scale(path, 540, 270, true) {
            self.preview_img.set_from_pixbuf(Some(&thumb));
        }
    }

    fn quick_save(&self) {
        let Some(src) = self.last_capture.borrow().clone() else {
            self.win.show_toast("Take a screenshot first", 1800);
            return;
        };
        let dest = screenshots_dir().join(default_filename());
        match std::fs::copy(&src, &dest) {
            Ok(_) => {
                let msg = format!("Saved to {}", dest.display());
                self.status_lbl.set_text(&msg);
                self.win.show_toast(&msg, 2800);
            }
            Err(e) => self.win.show_toast(&format!("Save failed: {e}"), 2800),
        }
    }

    fn save_as(&self) {
        let Some(src) = self.last_capture.borrow().clone() else {
            self.win.show_toast("Take a screenshot first", 1800);
            return;
        };
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Save Screenshot As"),
            Some(&self.win.window),
            gtk::FileChooserAction::Save,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Save", gtk::ResponseType::Accept),
            ],
        );
        dlg.set_do_overwrite_confirmation(true);
        let _ = dlg.set_current_folder(screenshots_dir());
        dlg.set_current_name(&default_filename());
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(dest) = dlg.filename() {
                match std::fs::copy(&src, &dest) {
                    Ok(_) => self
                        .win
                        .show_toast(&format!("Saved to {}", dest.display()), 2600),
                    Err(e) => self.win.show_toast(&format!("Save failed: {e}"), 2800),
                }
            }
        }
        dlg.close();
    }

    fn copy_clipboard(&self) {
        let Some(src) = self.last_capture.borrow().clone() else {
            self.win.show_toast("Take a screenshot first", 1800);
            return;
        };
        if copy_image_to_clipboard(&src) {
            self.status_lbl.set_text("Image copied to clipboard");
            self.win.show_toast("Screenshot copied to clipboard", 2000);
        } else {
            self.win.show_toast("Clipboard copy failed", 2400);
        }
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Screenshot");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Screenshot", 680, 580, 10.0));
        win.set_icon_name("unity-screenshot");

        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        root.set_border_width(16);
        win.content_area.pack_start(&root, true, true, 0);

        // Capture Controls Card
        let ctrl_card = MuaGlassCard::new(10);
        ctrl_card.widget.pack_start(
            &mua_section_header("Capture Mode", Some("camera-photo-symbolic")),
            false,
            false,
            0,
        );

        let mode_row = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        let rb_full = gtk::RadioButton::with_label("Full Screen");
        let rb_win = gtk::RadioButton::with_label_from_widget(&rb_full, "Active Window");
        let rb_area = gtk::RadioButton::with_label_from_widget(&rb_full, "Select Area");
        mode_row.pack_start(&rb_full, false, false, 0);
        mode_row.pack_start(&rb_win, false, false, 0);
        mode_row.pack_start(&rb_area, false, false, 0);
        ctrl_card.widget.pack_start(&mode_row, false, false, 0);

        let delay_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let d_lbl = gtk::Label::new(Some("Delay (seconds):"));
        d_lbl.set_xalign(0.0);
        let delay_spin = gtk::SpinButton::with_range(0.0, 10.0, 1.0);
        delay_spin.set_value(0.0);
        let chk_hide = gtk::CheckButton::with_label("Hide this window during capture");
        chk_hide.set_active(true);
        delay_row.pack_start(&d_lbl, false, false, 0);
        delay_row.pack_start(&delay_spin, false, false, 0);
        delay_row.pack_end(&chk_hide, false, false, 0);
        ctrl_card.widget.pack_start(&delay_row, false, false, 0);

        let b_capture = gtk::Button::with_label("Take Screenshot");
        b_capture.style_context().add_class("mua-btn");
        b_capture.style_context().add_class("mua-btn-accent");
        ctrl_card.widget.pack_start(&b_capture, false, false, 2);
        root.pack_start(&ctrl_card.widget, false, false, 0);

        // Live Preview Card
        let prev_card = MuaGlassCard::new(8);
        prev_card.widget.pack_start(
            &mua_section_header("Preview", Some("image-x-generic-symbolic")),
            false,
            false,
            0,
        );

        let preview_img = gtk::Image::from_icon_name(Some("camera-photo-symbolic"), gtk::IconSize::Dialog);
        preview_img.set_pixel_size(72);
        preview_img.set_size_request(540, 250);
        prev_card.widget.pack_start(&preview_img, true, true, 0);

        let meta_lbl = gtk::Label::new(Some("No screenshot taken yet"));
        meta_lbl.set_xalign(0.0);
        meta_lbl.style_context().add_class("mua-dim");
        prev_card.widget.pack_start(&meta_lbl, false, false, 0);

        let act_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_save = gtk::Button::with_label("Save to Pictures/Screenshots");
        b_save.style_context().add_class("mua-btn");
        b_save.style_context().add_class("mua-btn-accent");
        b_save.set_sensitive(false);

        let b_copy = gtk::Button::with_label("Copy to Clipboard");
        b_copy.style_context().add_class("mua-btn");
        b_copy.set_sensitive(false);

        let b_open_dir = gtk::Button::with_label("Open Folder");
        b_open_dir.style_context().add_class("mua-btn");

        act_row.pack_start(&b_save, false, false, 0);
        act_row.pack_start(&b_copy, false, false, 0);
        act_row.pack_end(&b_open_dir, false, false, 0);
        prev_card.widget.pack_start(&act_row, false, false, 0);
        root.pack_start(&prev_card.widget, true, true, 0);

        let status_lbl = gtk::Label::new(Some("Ready — choose a capture mode and click Take Screenshot"));
        status_lbl.set_xalign(0.0);
        status_lbl.style_context().add_class("mua-dim");
        root.pack_start(&status_lbl, false, false, 0);

        let state = Rc::new(ShotState {
            win: win.clone(),
            mode: Cell::new(CaptureMode::FullScreen),
            hide_win: Cell::new(true),
            delay_spin,
            preview_img,
            meta_lbl,
            status_lbl,
            last_capture: RefCell::new(None),
            b_capture: b_capture.clone(),
            b_save: b_save.clone(),
            b_copy: b_copy.clone(),
            rb_full: rb_full.clone(),
            rb_win: rb_win.clone(),
            rb_area: rb_area.clone(),
        });

        {
            let st = state.clone();
            rb_full.connect_toggled(move |b| {
                if b.is_active() {
                    st.mode.set(CaptureMode::FullScreen);
                }
            });
        }
        {
            let st = state.clone();
            rb_win.connect_toggled(move |b| {
                if b.is_active() {
                    st.mode.set(CaptureMode::ActiveWindow);
                }
            });
        }
        {
            let st = state.clone();
            rb_area.connect_toggled(move |b| {
                if b.is_active() {
                    st.mode.set(CaptureMode::SelectArea);
                }
            });
        }
        {
            let st = state.clone();
            chk_hide.connect_toggled(move |c| st.hide_win.set(c.is_active()));
        }
        {
            let st = state.clone();
            b_capture.connect_clicked(move |_| st.take_screenshot());
        }
        {
            let st = state.clone();
            b_save.connect_clicked(move |_| st.quick_save());
        }
        {
            let st = state.clone();
            b_copy.connect_clicked(move |_| st.copy_clipboard());
        }
        b_open_dir.connect_clicked(|_| {
            open_uri(&screenshots_dir().to_string_lossy());
        });

        // Global Menu
        {
            let st_cap = state.clone();
            let st_sv = state.clone();
            let st_sa = state.clone();
            let st_cp = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Capture",
                vec![
                    MuaMenuItem::action("_Take Screenshot", "capture", Some("<Control>Return"), move || st_cap.take_screenshot()),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Save", "save", Some("<Control>s"), move || st_sv.quick_save()),
                    MuaMenuItem::action("Save _As…", "save-as", Some("<Control><Shift>s"), move || st_sa.save_as()),
                    MuaMenuItem::action("_Copy to Clipboard", "copy", Some("<Control>c"), move || st_cp.copy_clipboard()),
                    MuaMenuItem::action("Open Screenshots _Folder", "open-folder", None, || {
                        open_uri(&screenshots_dir().to_string_lossy());
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );

            let st_m1 = state.clone();
            let st_m2 = state.clone();
            let st_m3 = state.clone();
            win.add_menu(
                gtk_app,
                "_Mode",
                vec![
                    MuaMenuItem::action("_Full Screen", "mode-full", Some("<Control>1"), move || st_m1.set_mode(CaptureMode::FullScreen)),
                    MuaMenuItem::action("Active _Window", "mode-win", Some("<Control>2"), move || st_m2.set_mode(CaptureMode::ActiveWindow)),
                    MuaMenuItem::action("Select _Area", "mode-area", Some("<Control>3"), move || st_m3.set_mode(CaptureMode::SelectArea)),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Screenshot", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Screenshot 7.8.1 (Rust MUA)",
                        "Wayland & X11 screenshot utility with live preview, delay timer, clipboard integration, and Chameleon glass.",
                    );
                })],
            );
        }

        win.show_all();
    })
}
