//! Camera (`unity-camera`) — Native Rust Modern Unity App (MUA)
//! Auto-detects `/dev/video*` V4L2 devices, live preview frame polling via `ffmpeg`,
//! rounded Cairo viewfinder, Take Photo (`~/Pictures/Camera/`), Record Video toggle
//! (`~/Videos/Camera/`), countdown timer (0s/3s/5s), recent captures strip, and Global Menu.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};

fn photo_dir() -> PathBuf {
    let d = home_dir().join("Pictures").join("Camera");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn video_dir() -> PathBuf {
    let d = home_dir().join("Videos").join("Camera");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn detect_cameras() -> Vec<(String, String)> {
    let mut found = Vec::new();
    let Ok(entries) = std::fs::read_dir("/dev") else {
        return found;
    };
    let mut nodes: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with("video") && n[5..].chars().all(|c| c.is_ascii_digit()))
        .collect();
    nodes.sort();
    for node in nodes {
        let dev = format!("/dev/{node}");
        let name = std::fs::read_to_string(format!("/sys/class/video4linux/{node}/name"))
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| dev.clone());
        found.push((dev, format!("{name} (/dev/{node})")));
    }
    found
}

fn signal_pid(pid: u32, sig: &str) {
    let _ = Command::new("kill")
        .args([sig, &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn timestamp_now() -> String {
    glib::DateTime::now_local()
        .and_then(|dt| dt.format("%Y%m%d_%H%M%S"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "capture".into())
}

struct CameraState {
    win: Rc<MuaWindow>,
    viewfinder: gtk::DrawingArea,
    dev_combo: gtk::ComboBoxText,
    btn_shutter: gtk::Button,
    btn_mode_photo: gtk::Button,
    btn_mode_video: gtk::Button,
    timer_combo: gtk::ComboBoxText,
    strip_box: gtk::Box,
    status_lbl: gtk::Label,

    devices: RefCell<Vec<(String, String)>>,
    latest_frame: RefCell<Option<gdk_pixbuf::Pixbuf>>,
    video_mode: Cell<bool>,
    recording: Cell<bool>,
    rec_child: RefCell<Option<Child>>,
    rec_started: RefCell<Option<Instant>>,
    rec_out_path: RefCell<Option<PathBuf>>,
    countdown: Cell<i32>,
    flash_alpha: Cell<f64>,
    polling_busy: Arc<AtomicBool>,
    frame_tx: mpsc::Sender<PathBuf>,
}

impl CameraState {
    fn selected_device(&self) -> Option<String> {
        let idx = self.dev_combo.active()? as usize;
        self.devices.borrow().get(idx).map(|(d, _)| d.clone())
    }

    fn refresh_devices(self: &Rc<Self>) {
        self.dev_combo.remove_all();
        let devs = detect_cameras();
        if devs.is_empty() {
            self.dev_combo.append_text("No V4L2 camera detected");
            self.dev_combo.set_active(Some(0));
            self.status_lbl
                .set_text("No /dev/video* devices detected. Connect a webcam and click Refresh.");
        } else {
            for (_, label) in &devs {
                self.dev_combo.append_text(label);
            }
            self.dev_combo.set_active(Some(0));
            self.status_lbl
                .set_text(&format!("Camera ready ({} device(s) detected)", devs.len()));
        }
        *self.devices.borrow_mut() = devs;
        self.viewfinder.queue_draw();
    }

    fn set_mode(&self, video: bool) {
        if self.recording.get() {
            return;
        }
        self.video_mode.set(video);
        if video {
            self.btn_mode_video
                .style_context()
                .add_class("mua-btn-accent");
            self.btn_mode_photo
                .style_context()
                .remove_class("mua-btn-accent");
            self.btn_shutter.set_label("● Record Video");
        } else {
            self.btn_mode_photo
                .style_context()
                .add_class("mua-btn-accent");
            self.btn_mode_video
                .style_context()
                .remove_class("mua-btn-accent");
            self.btn_shutter.set_label("📷 Take Photo");
        }
    }

    fn timer_seconds(&self) -> i32 {
        match self.timer_combo.active().unwrap_or(0) {
            1 => 3,
            2 => 5,
            _ => 0,
        }
    }

    fn trigger_action(self: &Rc<Self>) {
        if self.recording.get() {
            self.stop_video();
            return;
        }
        if self.selected_device().is_none() {
            self.win.show_toast("No camera device available", 2500);
            return;
        }
        let secs = self.timer_seconds();
        if secs > 0 && self.countdown.get() == 0 {
            self.countdown.set(secs);
            self.viewfinder.queue_draw();
            let st_w = Rc::downgrade(self);
            glib::timeout_add_local(Duration::from_secs(1), move || {
                let Some(st) = st_w.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let left = st.countdown.get() - 1;
                st.countdown.set(left.max(0));
                st.viewfinder.queue_draw();
                if left <= 0 {
                    st.execute_capture_now();
                    glib::ControlFlow::Break
                } else {
                    glib::ControlFlow::Continue
                }
            });
        } else {
            self.execute_capture_now();
        }
    }

    fn execute_capture_now(self: &Rc<Self>) {
        if self.video_mode.get() {
            self.start_video();
        } else {
            self.capture_photo();
        }
    }

    fn capture_photo(self: &Rc<Self>) {
        let Some(dev) = self.selected_device() else {
            return;
        };
        let out = photo_dir().join(format!("IMG_{}.jpg", timestamp_now()));
        self.flash_alpha.set(0.85);
        self.viewfinder.queue_draw();

        // Try direct high-quality frame grab; fallback to current preview frame
        let ok = Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-y",
                "-f",
                "v4l2",
                "-i",
                &dev,
                "-frames:v",
                "1",
                "-q:v",
                "2",
            ])
            .arg(&out)
            .status()
            .map(|s| s.success())
            .unwrap_or(false);

        if ok && out.is_file() {
            self.win.show_toast(
                &format!(
                    "Photo saved: {}",
                    out.file_name().and_then(|n| n.to_str()).unwrap_or("")
                ),
                2400,
            );
            self.rebuild_strip();
        } else if let Some(ref pb) = *self.latest_frame.borrow() {
            if pb.savev(&out, "jpeg", &[("quality", "92")]).is_ok() {
                self.win.show_toast("Photo saved from live preview", 2400);
                self.rebuild_strip();
            } else {
                self.win.show_toast("Failed to save photo", 2500);
            }
        } else {
            self.win
                .show_toast("Could not capture frame from V4L2 device", 2800);
        }
    }

    fn start_video(self: &Rc<Self>) {
        let Some(dev) = self.selected_device() else {
            return;
        };
        let out = video_dir().join(format!("VID_{}.mp4", timestamp_now()));
        let child = Command::new("ffmpeg")
            .args([
                "-loglevel",
                "error",
                "-y",
                "-f",
                "v4l2",
                "-i",
                &dev,
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&out)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();

        match child {
            Ok(ch) => {
                *self.rec_child.borrow_mut() = Some(ch);
                *self.rec_out_path.borrow_mut() = Some(out);
                *self.rec_started.borrow_mut() = Some(Instant::now());
                self.recording.set(true);
                self.btn_shutter.set_label("⏹ Stop Recording");
                self.status_lbl
                    .set_text("● Recording video to ~/Videos/Camera/…");
                self.viewfinder.queue_draw();
            }
            Err(e) => {
                self.win
                    .show_toast(&format!("Failed to start ffmpeg video capture: {e}"), 3000);
            }
        }
    }

    fn stop_video(self: &Rc<Self>) {
        if let Some(mut ch) = self.rec_child.borrow_mut().take() {
            signal_pid(ch.id(), "-INT");
            for _ in 0..20 {
                if let Ok(Some(_)) = ch.try_wait() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            let _ = ch.kill();
            let _ = ch.wait();
        }
        self.recording.set(false);
        *self.rec_started.borrow_mut() = None;
        self.btn_shutter.set_label("● Record Video");
        if let Some(out) = self.rec_out_path.borrow_mut().take() {
            self.status_lbl.set_text(&format!(
                "Saved video: {}",
                out.file_name().and_then(|n| n.to_str()).unwrap_or("")
            ));
            self.win.show_toast("Video saved to ~/Videos/Camera", 2400);
        }
        self.rebuild_strip();
        self.viewfinder.queue_draw();
    }

    fn poll_preview_frame(&self) {
        if self.recording.get() || self.polling_busy.load(Ordering::Relaxed) {
            return;
        }
        let Some(dev) = self.selected_device() else {
            return;
        };
        self.polling_busy.store(true, Ordering::Relaxed);
        let busy = self.polling_busy.clone();
        let tx = self.frame_tx.clone();
        std::thread::spawn(move || {
            let tmp = std::env::temp_dir().join(format!("unity-cam-prev-{}.jpg", std::process::id()));
            let ok = Command::new("ffmpeg")
                .args([
                    "-loglevel",
                    "quiet",
                    "-y",
                    "-f",
                    "v4l2",
                    "-i",
                    &dev,
                    "-frames:v",
                    "1",
                    "-q:v",
                    "5",
                ])
                .arg(&tmp)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok && tmp.is_file() {
                let _ = tx.send(tmp);
            }
            busy.store(false, Ordering::Relaxed);
        });
    }

    fn rebuild_strip(&self) {
        for ch in self.strip_box.children() {
            self.strip_box.remove(&ch);
        }
        let mut items: Vec<PathBuf> = Vec::new();
        for dir in [photo_dir(), video_dir()] {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_file() {
                        items.push(p);
                    }
                }
            }
        }
        items.sort();
        items.reverse();
        items.truncate(12);

        if items.is_empty() {
            let l = gtk::Label::new(Some("Recent captures will appear here"));
            l.style_context().add_class("mua-dim");
            self.strip_box.pack_start(&l, false, false, 6);
        } else {
            for p in items {
                let btn = gtk::Button::new();
                btn.style_context().add_class("mua-btn");
                let ext = p
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
                    if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file_at_scale(&p, 76, 52, true) {
                        btn.set_image(Some(&gtk::Image::from_pixbuf(Some(&pb))));
                    } else {
                        btn.set_label("IMG");
                    }
                } else {
                    btn.set_label("🎬 VID");
                }
                btn.set_tooltip_text(Some(
                    p.file_name().and_then(|n| n.to_str()).unwrap_or("Capture"),
                ));
                let p_c = p.clone();
                btn.connect_clicked(move |_| open_uri(&p_c.to_string_lossy()));
                self.strip_box.pack_start(&btn, false, false, 2);
            }
        }
        self.strip_box.show_all();
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Camera");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Camera", 920, 680, 10.0));
        win.set_icon_name("unity-camera");

        let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
        root.set_border_width(14);
        win.content_area.pack_start(&root, true, true, 0);

        // Top device bar
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let dev_combo = gtk::ComboBoxText::new();
        let b_refresh = gtk::Button::with_label("↻ Refresh");
        b_refresh.style_context().add_class("mua-btn");
        let timer_combo = gtk::ComboBoxText::new();
        for t in ["Timer: Off (0s)", "Timer: 3s", "Timer: 5s"] {
            timer_combo.append_text(t);
        }
        timer_combo.set_active(Some(0));

        top.pack_start(&dev_combo, true, true, 0);
        top.pack_start(&b_refresh, false, false, 0);
        top.pack_end(&timer_combo, false, false, 0);
        root.pack_start(&top, false, false, 0);

        // Rounded Viewfinder
        let viewfinder = gtk::DrawingArea::new();
        viewfinder.set_hexpand(true);
        viewfinder.set_vexpand(true);
        root.pack_start(&viewfinder, true, true, 0);

        // Shutter & Mode controls
        let ctrls = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        ctrls.set_halign(gtk::Align::Center);
        let btn_mode_photo = gtk::Button::with_label("Photo");
        btn_mode_photo.style_context().add_class("mua-btn");
        btn_mode_photo.style_context().add_class("mua-btn-accent");
        let btn_shutter = gtk::Button::with_label("📷 Take Photo");
        btn_shutter.style_context().add_class("mua-btn");
        btn_shutter.style_context().add_class("mua-btn-accent");
        let btn_mode_video = gtk::Button::with_label("Video");
        btn_mode_video.style_context().add_class("mua-btn");
        ctrls.pack_start(&btn_mode_photo, false, false, 0);
        ctrls.pack_start(&btn_shutter, false, false, 12);
        ctrls.pack_start(&btn_mode_video, false, false, 0);
        root.pack_start(&ctrls, false, false, 0);

        // Recent captures strip
        let strip_card = MuaGlassCard::new(4);
        let strip_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        strip_sw.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
        strip_sw.set_min_content_height(66);
        let strip_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        strip_sw.add(&strip_box);
        strip_card.widget.pack_start(&strip_sw, false, false, 0);
        root.pack_start(&strip_card.widget, false, false, 0);

        let status_lbl = gtk::Label::new(Some("Detecting V4L2 cameras…"));
        status_lbl.set_xalign(0.0);
        status_lbl.style_context().add_class("mua-dim");
        root.pack_end(&status_lbl, false, false, 0);

        let (frame_tx, frame_rx) = mpsc::channel::<PathBuf>();
        let state = Rc::new(CameraState {
            win: win.clone(),
            viewfinder: viewfinder.clone(),
            dev_combo,
            btn_shutter: btn_shutter.clone(),
            btn_mode_photo: btn_mode_photo.clone(),
            btn_mode_video: btn_mode_video.clone(),
            timer_combo: timer_combo.clone(),
            strip_box,
            status_lbl,
            devices: RefCell::new(Vec::new()),
            latest_frame: RefCell::new(None),
            video_mode: Cell::new(false),
            recording: Cell::new(false),
            rec_child: RefCell::new(None),
            rec_started: RefCell::new(None),
            rec_out_path: RefCell::new(None),
            countdown: Cell::new(0),
            flash_alpha: Cell::new(0.0),
            polling_busy: Arc::new(AtomicBool::new(false)),
            frame_tx,
        });

        // Viewfinder draw
        {
            let st = state.clone();
            viewfinder.connect_draw(move |w, cr| {
                let a = w.allocation();
                let wd = a.width() as f64;
                let ht = a.height() as f64;
                if wd <= 2.0 || ht <= 2.0 {
                    return glib::Propagation::Proceed;
                }

                let _ = cr.save();
                rounded_rect_path(cr, 0.0, 0.0, wd, ht, 14.0);
                cr.clip();

                cr.set_source_rgba(0.04, 0.05, 0.08, 0.85);
                cr.rectangle(0.0, 0.0, wd, ht);
                let _ = cr.fill();

                if let Some(ref pb) = *st.latest_frame.borrow() {
                    let pw = pb.width().max(1) as f64;
                    let ph = pb.height().max(1) as f64;
                    let scale = (wd / pw).min(ht / ph);
                    let dw = (pw * scale).round() as i32;
                    let dh = (ph * scale).round() as i32;
                    if let Some(scaled) =
                        pb.scale_simple(dw.max(1), dh.max(1), gdk_pixbuf::InterpType::Bilinear)
                    {
                        let ox = (wd - dw as f64) / 2.0;
                        let oy = (ht - dh as f64) / 2.0;
                        cr.set_source_pixbuf(&scaled, ox, oy);
                        let _ = cr.paint();
                    }
                } else {
                    cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Normal);
                    cr.set_font_size(18.0);
                    let msg = if st.devices.borrow().is_empty() {
                        "No V4L2 Camera Detected (/dev/video*)"
                    } else if st.recording.get() {
                        "Recording Video…"
                    } else {
                        "Connecting to V4L2 Camera…"
                    };
                    if let Ok(ext) = cr.text_extents(msg) {
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.72);
                        cr.move_to(wd / 2.0 - ext.width() / 2.0, ht / 2.0);
                        let _ = cr.show_text(msg);
                    }
                }

                // Recording badge overlay
                if st.recording.get() {
                    let secs = st
                        .rec_started
                        .borrow()
                        .map(|t| t.elapsed().as_secs())
                        .unwrap_or(0);
                    let badge = format!("● REC {:02}:{:02}", secs / 60, secs % 60);
                    rounded_rect_path(cr, 16.0, 16.0, 134.0, 32.0, 8.0);
                    cr.set_source_rgba(0.85, 0.14, 0.14, 0.88);
                    let _ = cr.fill();
                    cr.set_source_rgba(1.0, 1.0, 1.0, 0.98);
                    cr.select_font_face("Ubuntu Mono", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                    cr.set_font_size(15.0);
                    cr.move_to(26.0, 37.0);
                    let _ = cr.show_text(&badge);
                }

                // Countdown overlay
                let cd = st.countdown.get();
                if cd > 0 {
                    let txt = cd.to_string();
                    cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
                    cr.set_font_size(92.0);
                    if let Ok(ext) = cr.text_extents(&txt) {
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.94);
                        cr.move_to(wd / 2.0 - ext.width() / 2.0, ht / 2.0 + ext.height() / 2.0);
                        let _ = cr.show_text(&txt);
                    }
                }

                // Shutter flash fade
                let fa = st.flash_alpha.get();
                if fa > 0.01 {
                    cr.set_source_rgba(1.0, 1.0, 1.0, fa);
                    cr.rectangle(0.0, 0.0, wd, ht);
                    let _ = cr.fill();
                }

                let _ = cr.restore();

                // Sleek border
                rounded_rect_path(cr, 0.5, 0.5, wd - 1.0, ht - 1.0, 14.0);
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.22);
                cr.set_line_width(1.2);
                let _ = cr.stroke();
                glib::Propagation::Proceed
            });
        }

        // Wire buttons
        {
            let st = state.clone();
            b_refresh.connect_clicked(move |_| st.refresh_devices());
        }
        {
            let st = state.clone();
            btn_mode_photo.connect_clicked(move |_| st.set_mode(false));
        }
        {
            let st = state.clone();
            btn_mode_video.connect_clicked(move |_| st.set_mode(true));
        }
        {
            let st = state.clone();
            btn_shutter.connect_clicked(move |_| st.trigger_action());
        }
        {
            let st = state.clone();
            win.window.connect_delete_event(move |_, _| {
                if st.recording.get() {
                    st.stop_video();
                }
                glib::Propagation::Proceed
            });
        }

        // Live preview frame receiver + flash decay + recording timer refresh
        {
            let st_w = Rc::downgrade(&state);
            glib::timeout_add_local(Duration::from_millis(80), move || {
                let Some(st) = st_w.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let mut redraw = false;
                while let Ok(p) = frame_rx.try_recv() {
                    if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file(&p) {
                        *st.latest_frame.borrow_mut() = Some(pb);
                        redraw = true;
                    }
                }
                let fa = st.flash_alpha.get();
                if fa > 0.01 {
                    st.flash_alpha.set((fa - 0.14).max(0.0));
                    redraw = true;
                }
                if st.recording.get() {
                    redraw = true;
                }
                if redraw {
                    st.viewfinder.queue_draw();
                }
                glib::ControlFlow::Continue
            });
        }

        // V4L2 preview frame poller (~2 fps when idle)
        {
            let st_w = Rc::downgrade(&state);
            glib::timeout_add_local(Duration::from_millis(450), move || {
                let Some(st) = st_w.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                st.poll_preview_frame();
                glib::ControlFlow::Continue
            });
        }

        // Global Menu (_Camera, _Mode, _Help)
        {
            let s1 = state.clone();
            let s2 = state.clone();
            let wq = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Camera",
                vec![
                    MuaMenuItem::action(
                        "_Take Photo / Record",
                        "capture",
                        Some("<Control>Return"),
                        move || s1.trigger_action(),
                    ),
                    MuaMenuItem::action("_Refresh Devices", "refresh", Some("<Control>r"), move || {
                        s2.refresh_devices()
                    }),
                    MuaMenuItem::action("Open _Photos Folder", "open-photos", None, move || {
                        open_uri(&photo_dir().to_string_lossy());
                    }),
                    MuaMenuItem::action("Open _Videos Folder", "open-videos", None, move || {
                        open_uri(&video_dir().to_string_lossy());
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || wq.close()),
                ],
            );

            let m1 = state.clone();
            let m2 = state.clone();
            let t0 = timer_combo.clone();
            let t3 = timer_combo.clone();
            let t5 = timer_combo.clone();
            win.add_menu(
                gtk_app,
                "_Mode",
                vec![
                    MuaMenuItem::action("_Photo Mode", "mode-photo", Some("<Control>1"), move || {
                        m1.set_mode(false)
                    }),
                    MuaMenuItem::action("_Video Mode", "mode-video", Some("<Control>2"), move || {
                        m2.set_mode(true)
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("Timer: _Off (0s)", "timer-0", None, move || {
                        t0.set_active(Some(0))
                    }),
                    MuaMenuItem::action("Timer: _3s", "timer-3", None, move || {
                        t3.set_active(Some(1))
                    }),
                    MuaMenuItem::action("Timer: _5s", "timer-5", None, move || {
                        t5.set_active(Some(2))
                    }),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Camera", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Camera 7.8 (Rust MUA)",
                        "Native Rust Modern Unity App Camera & Video Recorder with V4L2 auto-detection, live preview, countdown timer, and Chameleon Glass UI.",
                    );
                })],
            );
        }

        state.refresh_devices();
        state.rebuild_strip();
        win.show_all();
    })
}
