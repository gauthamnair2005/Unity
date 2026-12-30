//! Media Player (`unity-media-player`) — Native Rust Modern Unity App (MUA)
//! Dedicated Video Player (separate from Music): scans `~/Videos`, accepts optional
//! video file or stream URL arg, Open Video / Open URL dialogs, hardware-accelerated
//! playback via `mpv --hwdec=auto` / `ffplay` / `gst-play-1.0`, Play/Pause/Stop/Fullscreen,
//! and Unity Global Menu.

use mua_sdk::gio::prelude::{ApplicationExt as GioAppExt, FileExt as GioFileExt};
use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::Duration;

const VIDEO_EXTS: &[&str] = &["mp4", "mkv", "webm", "avi", "mov", "m4v", "flv", "wmv", "ts"];

fn is_video_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| VIDEO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
            .unwrap_or(false)
}

fn scan_videos(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut subs = Vec::new();
    for e in entries.flatten() {
        let p = e.path();
        if let Some(n) = p.file_name().and_then(|x| x.to_str()) {
            if n.starts_with('.') {
                continue;
            }
        }
        if p.is_dir() {
            subs.push(p);
        } else if is_video_file(&p) {
            out.push(p);
        }
    }
    for s in subs {
        scan_videos(&s, depth - 1, out);
    }
}

fn has_command(prog: &str) -> bool {
    Command::new("which")
        .arg(prog)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn spawn_video_player(target: &str, title: &str, fullscreen: bool) -> Option<(Child, &'static str)> {
    if has_command("mpv") {
        let mut cmd = Command::new("mpv");
        cmd.arg("--hwdec=auto")
            .arg(format!("--title={title} — Unity Media Player"));
        if fullscreen {
            cmd.arg("--fs");
        }
        cmd.arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(c) = cmd.spawn() {
            return Some((c, "mpv (hwdec=auto)"));
        }
    }
    if has_command("ffplay") {
        let mut cmd = Command::new("ffplay");
        cmd.args(["-autoexit", "-loglevel", "quiet", "-window_title", title]);
        if fullscreen {
            cmd.arg("-fs");
        }
        cmd.arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Ok(c) = cmd.spawn() {
            return Some((c, "ffplay"));
        }
    }
    if has_command("gst-play-1.0") {
        if let Ok(c) = Command::new("gst-play-1.0")
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            return Some((c, "gst-play-1.0"));
        }
    }
    None
}

fn signal_pid(pid: u32, sig: &str) {
    let _ = Command::new("kill")
        .args([sig, &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[derive(Clone)]
struct MediaEntry {
    title: String,
    target: String,
    meta: String,
    is_url: bool,
}

fn recent_urls_path() -> PathBuf {
    config_dir("media-player").join("recent_urls.json")
}

fn load_recent_urls() -> Vec<String> {
    read_json(&recent_urls_path())
        .and_then(|v| v.as_array().cloned())
        .map(|arr| {
            arr.into_iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

fn save_recent_url(url: &str) {
    let mut list: Vec<String> = load_recent_urls()
        .into_iter()
        .filter(|u| u != url)
        .collect();
    list.insert(0, url.to_string());
    list.truncate(15);
    let vals: Vec<serde_json::Value> = list.into_iter().map(serde_json::Value::String).collect();
    let _ = write_json(&recent_urls_path(), &serde_json::Value::Array(vals));
}

struct MediaState {
    win: Rc<MuaWindow>,
    list_box: gtk::Box,
    now_title: gtk::Label,
    now_sub: gtk::Label,
    btn_play: gtk::Button,
    btn_fs: gtk::Button,
    status_lbl: gtk::Label,

    entries: RefCell<Vec<MediaEntry>>,
    filtered: RefCell<Vec<MediaEntry>>,
    query: RefCell<String>,
    current_idx: Cell<Option<usize>>,
    fullscreen: Cell<bool>,
    paused: Cell<bool>,
    child: RefCell<Option<Child>>,
}

impl MediaState {
    fn rescan(self: &Rc<Self>) {
        let mut items = Vec::new();
        let mut files = Vec::new();
        scan_videos(&home_dir().join("Videos"), 4, &mut files);
        files.sort();
        for p in files {
            let title = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Video")
                .to_string();
            let ext = p
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_uppercase();
            let sz = std::fs::metadata(&p)
                .map(|m| format_bytes(m.len()))
                .unwrap_or_default();
            items.push(MediaEntry {
                title,
                target: p.to_string_lossy().into_owned(),
                meta: format!("{ext}  •  {sz}"),
                is_url: false,
            });
        }
        for url in load_recent_urls() {
            items.push(MediaEntry {
                title: url.clone(),
                target: url,
                meta: "Network Stream".into(),
                is_url: true,
            });
        }
        *self.entries.borrow_mut() = items;
        self.apply_filter();
    }

    fn apply_filter(self: &Rc<Self>) {
        let q = self.query.borrow().to_ascii_lowercase();
        let flt: Vec<MediaEntry> = self
            .entries
            .borrow()
            .iter()
            .filter(|e| {
                q.is_empty()
                    || e.title.to_ascii_lowercase().contains(&q)
                    || e.target.to_ascii_lowercase().contains(&q)
            })
            .cloned()
            .collect();
        *self.filtered.borrow_mut() = flt;
        self.rebuild_list();
    }

    fn rebuild_list(self: &Rc<Self>) {
        for ch in self.list_box.children() {
            self.list_box.remove(&ch);
        }
        let items = self.filtered.borrow().clone();
        let cur = self.current_idx.get();
        self.status_lbl.set_text(&format!(
            "{} video{} in library",
            items.len(),
            if items.len() == 1 { "" } else { "s" }
        ));

        if items.is_empty() {
            let l = gtk::Label::new(Some(
                "No videos found in ~/Videos. Use Open Video or Open URL to play media.",
            ));
            l.style_context().add_class("mua-dim");
            l.set_margin_top(28);
            self.list_box.pack_start(&l, false, false, 0);
        } else {
            for (idx, item) in items.iter().enumerate() {
                let btn = gtk::Button::new();
                btn.style_context().add_class("mua-btn");
                if cur == Some(idx) {
                    btn.style_context().add_class("mua-btn-accent");
                }
                let hb = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let ic = gtk::Image::from_icon_name(
                    Some(if item.is_url {
                        "network-transmit-receive-symbolic"
                    } else {
                        "video-x-generic-symbolic"
                    }),
                    gtk::IconSize::Menu,
                );
                ic.set_pixel_size(18);
                hb.pack_start(&ic, false, false, 0);

                let lt = gtk::Label::new(None);
                lt.set_xalign(0.0);
                lt.set_ellipsize(pango::EllipsizeMode::End);
                lt.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(&item.title)));
                hb.pack_start(&lt, true, true, 0);

                let lm = gtk::Label::new(Some(&item.meta));
                lm.style_context().add_class("mua-dim");
                hb.pack_end(&lm, false, false, 0);

                btn.add(&hb);
                let st = self.clone();
                btn.connect_clicked(move |_| st.play_index(idx));
                self.list_box.pack_start(&btn, false, false, 2);
            }
        }
        self.list_box.show_all();
    }

    fn stop_playback(&self) {
        if let Some(mut ch) = self.child.borrow_mut().take() {
            if self.paused.get() {
                signal_pid(ch.id(), "-CONT");
            }
            let _ = ch.kill();
            let _ = ch.wait();
        }
        self.paused.set(false);
        self.btn_play.set_label("▶ Play");
        self.now_sub.set_text("Playback stopped");
    }

    fn play_index(self: &Rc<Self>, idx: usize) {
        let Some(item) = self.filtered.borrow().get(idx).cloned() else {
            return;
        };
        self.stop_playback();
        let fs = self.fullscreen.get();
        match spawn_video_player(&item.target, &item.title, fs) {
            Some((child, backend)) => {
                *self.child.borrow_mut() = Some(child);
                self.current_idx.set(Some(idx));
                self.paused.set(false);
                self.btn_play.set_label("⏸ Pause");
                self.now_title.set_markup(&format!(
                    "<span size='x-large'><b>{}</b></span>",
                    glib::markup_escape_text(&item.title)
                ));
                self.now_sub.set_text(&format!(
                    "Playing via {backend}{}",
                    if fs { "  •  Fullscreen" } else { "" }
                ));
                self.rebuild_list();
            }
            None => {
                self.win.show_toast(
                    "No video backend found (install mpv, ffplay, or gstreamer)",
                    3500,
                );
            }
        }
    }

    fn open_target(self: &Rc<Self>, target: String) {
        let is_url = target.starts_with("http://")
            || target.starts_with("https://")
            || target.starts_with("rtsp://")
            || target.starts_with("rtmp://");
        if is_url {
            save_recent_url(&target);
        }
        let title = if is_url {
            target.clone()
        } else {
            Path::new(&target)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Video")
                .to_string()
        };
        {
            let mut list = self.entries.borrow_mut();
            if !list.iter().any(|e| e.target == target) {
                list.insert(
                    0,
                    MediaEntry {
                        title,
                        target: target.clone(),
                        meta: if is_url {
                            "Network Stream".into()
                        } else {
                            "Local Video".into()
                        },
                        is_url,
                    },
                );
            }
        }
        self.apply_filter();
        if let Some(pos) = self.filtered.borrow().iter().position(|e| e.target == target) {
            self.play_index(pos);
        }
    }

    fn toggle_play_pause(self: &Rc<Self>) {
        if let Some(ref ch) = *self.child.borrow() {
            if self.paused.get() {
                signal_pid(ch.id(), "-CONT");
                self.paused.set(false);
                self.btn_play.set_label("⏸ Pause");
            } else {
                signal_pid(ch.id(), "-STOP");
                self.paused.set(true);
                self.btn_play.set_label("▶ Resume");
            }
        } else if let Some(idx) = self.current_idx.get() {
            self.play_index(idx);
        } else if !self.filtered.borrow().is_empty() {
            self.play_index(0);
        }
    }

    fn toggle_fullscreen(self: &Rc<Self>) {
        let next = !self.fullscreen.get();
        self.fullscreen.set(next);
        self.btn_fs.set_label(if next {
            "⛶ Fullscreen: On"
        } else {
            "⛶ Fullscreen"
        });
        if self.child.borrow().is_some() {
            if let Some(idx) = self.current_idx.get() {
                self.play_index(idx);
            }
        }
    }

    fn step(self: &Rc<Self>, delta: isize) {
        let len = self.filtered.borrow().len();
        if len == 0 {
            return;
        }
        let cur = self.current_idx.get().unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.play_index(next);
    }

    fn open_video_dialog(self: &Rc<Self>) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Open Video File"),
            Some(&self.win.window),
            gtk::FileChooserAction::Open,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Open", gtk::ResponseType::Accept),
            ],
        );
        let f = gtk::FileFilter::new();
        f.set_name(Some("Video Files"));
        for ext in VIDEO_EXTS {
            f.add_pattern(&format!("*.{ext}"));
        }
        dlg.add_filter(f);
        let _ = dlg.set_current_folder(home_dir().join("Videos"));
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(p) = dlg.filename() {
                self.open_target(p.to_string_lossy().into_owned());
            }
        }
        dlg.close();
    }

    fn open_url_dialog(self: &Rc<Self>) {
        let dlg = gtk::Dialog::with_buttons(
            Some("Open Network Stream URL"),
            Some(&self.win.window),
            gtk::DialogFlags::MODAL,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Play URL", gtk::ResponseType::Accept),
            ],
        );
        dlg.set_default_size(460, 130);
        let ca = dlg.content_area();
        ca.set_spacing(8);
        ca.set_border_width(14);
        let lbl = gtk::Label::new(Some("Enter HTTP / HLS / RTSP / Video Stream URL:"));
        lbl.set_xalign(0.0);
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some("https://example.com/stream.m3u8"));
        ca.pack_start(&lbl, false, false, 0);
        ca.pack_start(&entry, false, false, 0);
        ca.show_all();
        if dlg.run() == gtk::ResponseType::Accept {
            let url = entry.text().trim().to_string();
            if !url.is_empty() {
                self.open_target(url);
            }
        }
        dlg.close();
    }

    fn poll_child(&self) {
        let mut exited = false;
        if let Some(ref mut ch) = *self.child.borrow_mut() {
            if let Ok(Some(_)) = ch.try_wait() {
                exited = true;
            }
        }
        if exited {
            *self.child.borrow_mut() = None;
            self.paused.set(false);
            self.btn_play.set_label("▶ Play");
            self.now_sub.set_text("Video player closed");
        }
    }
}

fn build_app(
    gtk_app: &gtk::Application,
    holder: &Rc<RefCell<Option<Rc<MediaState>>>>,
    initial_target: Option<String>,
) {
    if let Some(existing) = holder.borrow().as_ref() {
        if let Some(t) = initial_target {
            existing.open_target(t);
        }
        existing.win.window.present();
        return;
    }

    let win = Rc::new(MuaWindow::new(gtk_app, "Media Player", 960, 650, 10.0));
    win.set_icon_name("unity-media-player");

    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_border_width(14);
    win.content_area.pack_start(&root, true, true, 0);

    // Hero Now-Playing Card
    let hero = MuaGlassCard::new(10);
    let h_top = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let v_icon = gtk::Image::from_icon_name(Some("video-display-symbolic"), gtk::IconSize::Dialog);
    v_icon.set_pixel_size(44);
    h_top.pack_start(&v_icon, false, false, 4);

    let h_col = gtk::Box::new(gtk::Orientation::Vertical, 3);
    let now_title = gtk::Label::new(None);
    now_title.set_xalign(0.0);
    now_title.set_ellipsize(pango::EllipsizeMode::End);
    now_title.set_markup("<span size='x-large' weight='light'>Ready to Play Video</span>");
    let now_sub = gtk::Label::new(Some("Hardware-accelerated playback (mpv / ffplay / GStreamer)"));
    now_sub.set_xalign(0.0);
    now_sub.style_context().add_class("mua-dim");
    h_col.pack_start(&now_title, false, false, 0);
    h_col.pack_start(&now_sub, false, false, 0);
    h_top.pack_start(&h_col, true, true, 0);
    hero.widget.pack_start(&h_top, false, false, 0);

    let ctrls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let b_prev = gtk::Button::with_label("⏮ Prev");
    b_prev.style_context().add_class("mua-btn");
    let btn_play = gtk::Button::with_label("▶ Play");
    btn_play.style_context().add_class("mua-btn");
    btn_play.style_context().add_class("mua-btn-accent");
    let b_stop = gtk::Button::with_label("⏹ Stop");
    b_stop.style_context().add_class("mua-btn");
    let b_next = gtk::Button::with_label("⏭ Next");
    b_next.style_context().add_class("mua-btn");
    let btn_fs = gtk::Button::with_label("⛶ Fullscreen");
    btn_fs.style_context().add_class("mua-btn");
    for b in [&b_prev, &btn_play, &b_stop, &b_next] {
        ctrls.pack_start(b, false, false, 0);
    }
    ctrls.pack_end(&btn_fs, false, false, 0);
    hero.widget.pack_start(&ctrls, false, false, 0);
    root.pack_start(&hero.widget, false, false, 0);

    // Library controls
    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let b_open_vid = gtk::Button::with_label("Open Video…");
    b_open_vid.style_context().add_class("mua-btn");
    let b_open_url = gtk::Button::with_label("Open URL…");
    b_open_url.style_context().add_class("mua-btn");
    let b_rescan = gtk::Button::with_label("↻ Rescan");
    b_rescan.style_context().add_class("mua-btn");
    bar.pack_end(&b_rescan, false, false, 0);
    bar.pack_end(&b_open_url, false, false, 0);
    bar.pack_end(&b_open_vid, false, false, 0);
    root.pack_start(&bar, false, false, 0);

    let lib_card = MuaGlassCard::new(6);
    let sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    let list_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    sw.add(&list_box);
    lib_card.widget.pack_start(&sw, true, true, 0);
    root.pack_start(&lib_card.widget, true, true, 0);

    let status_lbl = gtk::Label::new(Some("Scanning ~/Videos…"));
    status_lbl.set_xalign(0.0);
    status_lbl.style_context().add_class("mua-dim");
    root.pack_end(&status_lbl, false, false, 0);

    let state = Rc::new(MediaState {
        win: win.clone(),
        list_box,
        now_title,
        now_sub,
        btn_play: btn_play.clone(),
        btn_fs: btn_fs.clone(),
        status_lbl,
        entries: RefCell::new(Vec::new()),
        filtered: RefCell::new(Vec::new()),
        query: RefCell::new(String::new()),
        current_idx: Cell::new(None),
        fullscreen: Cell::new(false),
        paused: Cell::new(false),
        child: RefCell::new(None),
    });

    {
        let st = state.clone();
        let search = mua_search_bar("Search ~/Videos or streams…", move |q| {
            *st.query.borrow_mut() = q;
            st.apply_filter();
        });
        bar.pack_start(&search, true, true, 0);
    }

    {
        let st = state.clone();
        btn_play.connect_clicked(move |_| st.toggle_play_pause());
    }
    {
        let st = state.clone();
        b_stop.connect_clicked(move |_| st.stop_playback());
    }
    {
        let st = state.clone();
        b_prev.connect_clicked(move |_| st.step(-1));
    }
    {
        let st = state.clone();
        b_next.connect_clicked(move |_| st.step(1));
    }
    {
        let st = state.clone();
        btn_fs.connect_clicked(move |_| st.toggle_fullscreen());
    }
    {
        let st = state.clone();
        b_open_vid.connect_clicked(move |_| st.open_video_dialog());
    }
    {
        let st = state.clone();
        b_open_url.connect_clicked(move |_| st.open_url_dialog());
    }
    {
        let st = state.clone();
        b_rescan.connect_clicked(move |_| {
            st.rescan();
            st.win.show_toast("Video library rescanned", 1800);
        });
    }
    {
        let st = state.clone();
        win.window.connect_delete_event(move |_, _| {
            st.stop_playback();
            glib::Propagation::Proceed
        });
    }

    {
        let st_w = Rc::downgrade(&state);
        glib::timeout_add_local(Duration::from_millis(300), move || {
            if let Some(st) = st_w.upgrade() {
                st.poll_child();
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
    }

    // Global Menu (_Media, _Playback, _Help)
    {
        let s1 = state.clone();
        let s2 = state.clone();
        let s3 = state.clone();
        let wq = win.window.clone();
        win.add_menu(
            gtk_app,
            "_Media",
            vec![
                MuaMenuItem::action("_Open Video…", "open-video", Some("<Control>o"), move || {
                    s1.open_video_dialog()
                }),
                MuaMenuItem::action("Open _URL…", "open-url", Some("<Control>u"), move || {
                    s2.open_url_dialog()
                }),
                MuaMenuItem::action("_Rescan Videos", "rescan", Some("<Control>r"), move || {
                    s3.rescan()
                }),
                MuaMenuItem::Separator,
                MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || wq.close()),
            ],
        );

        let p1 = state.clone();
        let p2 = state.clone();
        let p3 = state.clone();
        let p4 = state.clone();
        let p5 = state.clone();
        win.add_menu(
            gtk_app,
            "_Playback",
            vec![
                MuaMenuItem::action("_Play / Pause", "play-pause", Some("<Control>p"), move || {
                    p1.toggle_play_pause()
                }),
                MuaMenuItem::action("_Stop", "stop", None, move || p2.stop_playback()),
                MuaMenuItem::action(
                    "Toggle _Fullscreen",
                    "fullscreen",
                    Some("<Control>f"),
                    move || p3.toggle_fullscreen(),
                ),
                MuaMenuItem::Separator,
                MuaMenuItem::action("_Previous Video", "prev", None, move || p4.step(-1)),
                MuaMenuItem::action("_Next Video", "next", None, move || p5.step(1)),
            ],
        );

        let w_ab = win.clone();
        win.add_menu(
            gtk_app,
            "_Help",
            vec![MuaMenuItem::action(
                "_About Media Player",
                "about",
                None,
                move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Media Player 7.8 (Rust MUA)",
                        "Native Rust Modern Unity App Video Player with hardware-accelerated mpv/ffplay/GStreamer playback and network stream support.",
                    );
                },
            )],
        );
    }

    *holder.borrow_mut() = Some(state.clone());
    state.rescan();
    win.show_all();
    if let Some(t) = initial_target {
        state.open_target(t);
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.MediaPlayer");
    app.app.set_flags(gio::ApplicationFlags::HANDLES_OPEN);

    let holder: Rc<RefCell<Option<Rc<MediaState>>>> = Rc::new(RefCell::new(None));
    {
        let h = holder.clone();
        app.app.connect_open(move |gtk_app, files, _| {
            let target = files.first().map(|f| {
                f.path()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_else(|| f.uri().to_string())
            });
            build_app(gtk_app, &h, target);
        });
    }
    let h2 = holder.clone();
    app.run_with(move |gtk_app| {
        build_app(gtk_app, &h2, None);
    })
}
