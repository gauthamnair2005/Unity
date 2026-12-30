//! Music (`unity-music`) — Native Rust Modern Unity App (MUA)
//! Scans `~/Music` (and optional audio file arg) for mp3/flac/ogg/wav/m4a/opus,
//! searchable library, Play/Pause/Stop/Prev/Next/Shuffle/Repeat powered by
//! `mpv --no-video` / `ffplay -nodisp -autoexit` / `gst-play-1.0`, animated visualizer,
//! Now-Playing banner, and Unity Global Menu.

use mua_sdk::gio::prelude::{ApplicationExt as GioAppExt, FileExt as GioFileExt};
use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

const AUDIO_EXTS: &[&str] = &["mp3", "flac", "ogg", "wav", "m4a", "opus", "aac", "wma"];

fn is_audio_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| AUDIO_EXTS.contains(&e.to_ascii_lowercase().as_str()))
            .unwrap_or(false)
}

fn scan_audio(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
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
        } else if is_audio_file(&p) {
            out.push(p);
        }
    }
    for s in subs {
        scan_audio(&s, depth - 1, out);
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

fn spawn_audio_player(path: &Path) -> Option<(Child, &'static str)> {
    if has_command("mpv") {
        if let Ok(c) = Command::new("mpv")
            .args(["--no-video", "--really-quiet"])
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            return Some((c, "mpv"));
        }
    }
    if has_command("ffplay") {
        if let Ok(c) = Command::new("ffplay")
            .args(["-nodisp", "-autoexit", "-loglevel", "quiet"])
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            return Some((c, "ffplay"));
        }
    }
    if has_command("gst-play-1.0") {
        if let Ok(c) = Command::new("gst-play-1.0")
            .arg("--quiet")
            .arg(path)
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

#[derive(Clone, Copy, PartialEq)]
enum RepeatMode {
    Off,
    All,
    One,
}

struct MusicState {
    win: Rc<MuaWindow>,
    list_box: gtk::Box,
    now_title: gtk::Label,
    now_sub: gtk::Label,
    time_lbl: gtk::Label,
    btn_play: gtk::Button,
    btn_shuffle: gtk::Button,
    btn_repeat: gtk::Button,
    viz_area: gtk::DrawingArea,
    status_lbl: gtk::Label,

    tracks: RefCell<Vec<PathBuf>>,
    filtered: RefCell<Vec<PathBuf>>,
    query: RefCell<String>,
    extra_dirs: RefCell<Vec<PathBuf>>,

    current_idx: Cell<Option<usize>>,
    child: RefCell<Option<Child>>,
    paused: Cell<bool>,
    shuffle: Cell<bool>,
    repeat: Cell<RepeatMode>,
    elapsed_acc: Cell<f64>,
    play_started: RefCell<Option<Instant>>,
    phase: Cell<f64>,
    rng_seed: Cell<u64>,
}

impl MusicState {
    fn next_rand(&self) -> usize {
        let mut x = self.rng_seed.get().wrapping_add(0x9E3779B97F4A7C15);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
        x ^= x >> 31;
        self.rng_seed.set(x);
        x as usize
    }

    fn rescan(self: &Rc<Self>) {
        let mut list = Vec::new();
        let music_dir = home_dir().join("Music");
        scan_audio(&music_dir, 4, &mut list);
        for d in self.extra_dirs.borrow().iter() {
            scan_audio(d, 3, &mut list);
        }
        list.sort();
        list.dedup();
        *self.tracks.borrow_mut() = list;
        self.apply_filter();
    }

    fn apply_filter(self: &Rc<Self>) {
        let q = self.query.borrow().to_ascii_lowercase();
        let flt: Vec<PathBuf> = self
            .tracks
            .borrow()
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.to_string_lossy().to_ascii_lowercase().contains(&q)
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
        let tracks = self.filtered.borrow().clone();
        let cur = self.current_idx.get();
        self.status_lbl.set_text(&format!(
            "{} track{} in library",
            tracks.len(),
            if tracks.len() == 1 { "" } else { "s" }
        ));

        if tracks.is_empty() {
            let l = gtk::Label::new(Some(
                "No audio files found in ~/Music. Use Open File or Open Folder to add music.",
            ));
            l.style_context().add_class("mua-dim");
            l.set_margin_top(28);
            self.list_box.pack_start(&l, false, false, 0);
        } else {
            for (idx, path) in tracks.iter().enumerate() {
                let btn = gtk::Button::new();
                btn.style_context().add_class("mua-btn");
                if cur == Some(idx) {
                    btn.style_context().add_class("mua-btn-accent");
                }
                let hb = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let ic = gtk::Image::from_icon_name(
                    Some(if cur == Some(idx) {
                        "media-playback-start-symbolic"
                    } else {
                        "audio-x-generic-symbolic"
                    }),
                    gtk::IconSize::Menu,
                );
                ic.set_pixel_size(16);
                hb.pack_start(&ic, false, false, 0);

                let title = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Track");
                let folder = path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("Music");
                let col = gtk::Box::new(gtk::Orientation::Vertical, 1);
                let lt = gtk::Label::new(None);
                lt.set_xalign(0.0);
                lt.set_ellipsize(pango::EllipsizeMode::End);
                lt.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(title)));
                let ls = gtk::Label::new(Some(folder));
                ls.set_xalign(0.0);
                ls.style_context().add_class("mua-dim");
                col.pack_start(&lt, false, false, 0);
                col.pack_start(&ls, false, false, 0);
                hb.pack_start(&col, true, true, 0);

                let ext = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("")
                    .to_ascii_uppercase();
                let sz = std::fs::metadata(path)
                    .map(|m| format_bytes(m.len()))
                    .unwrap_or_default();
                let meta = gtk::Label::new(Some(&format!("{ext}  •  {sz}")));
                meta.style_context().add_class("mua-dim");
                hb.pack_end(&meta, false, false, 0);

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
        self.elapsed_acc.set(0.0);
        *self.play_started.borrow_mut() = None;
        self.btn_play.set_label("▶ Play");
        self.time_lbl.set_text("00:00");
        self.viz_area.queue_draw();
    }

    fn play_index(self: &Rc<Self>, idx: usize) {
        let Some(path) = self.filtered.borrow().get(idx).cloned() else {
            return;
        };
        self.stop_playback();
        match spawn_audio_player(&path) {
            Some((child, backend)) => {
                *self.child.borrow_mut() = Some(child);
                self.current_idx.set(Some(idx));
                self.paused.set(false);
                self.elapsed_acc.set(0.0);
                *self.play_started.borrow_mut() = Some(Instant::now());
                self.btn_play.set_label("⏸ Pause");

                let title = path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("Track");
                let folder = path
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("Music");
                self.now_title.set_markup(&format!(
                    "<span size='x-large'><b>{}</b></span>",
                    glib::markup_escape_text(title)
                ));
                self.now_sub
                    .set_text(&format!("{folder}  •  Playing via {backend}"));
                self.rebuild_list();
            }
            None => {
                self.win.show_toast(
                    "No audio player backend found (install mpv, ffplay, or gstreamer)",
                    3500,
                );
            }
        }
    }

    fn toggle_play_pause(self: &Rc<Self>) {
        if self.child.borrow().is_some() {
            if let Some(ref ch) = *self.child.borrow() {
                if self.paused.get() {
                    signal_pid(ch.id(), "-CONT");
                    self.paused.set(false);
                    *self.play_started.borrow_mut() = Some(Instant::now());
                    self.btn_play.set_label("⏸ Pause");
                } else {
                    if let Some(st) = self.play_started.borrow_mut().take() {
                        self.elapsed_acc
                            .set(self.elapsed_acc.get() + st.elapsed().as_secs_f64());
                    }
                    signal_pid(ch.id(), "-STOP");
                    self.paused.set(true);
                    self.btn_play.set_label("▶ Resume");
                }
            }
        } else if let Some(idx) = self.current_idx.get() {
            self.play_index(idx);
        } else if !self.filtered.borrow().is_empty() {
            self.play_index(0);
        }
    }

    fn step_track(self: &Rc<Self>, delta: isize) {
        let len = self.filtered.borrow().len();
        if len == 0 {
            return;
        }
        let next = if self.shuffle.get() && len > 1 {
            self.next_rand() % len
        } else {
            let cur = self.current_idx.get().unwrap_or(0) as isize;
            (cur + delta).rem_euclid(len as isize) as usize
        };
        self.play_index(next);
    }

    fn toggle_shuffle(&self) {
        let s = !self.shuffle.get();
        self.shuffle.set(s);
        self.btn_shuffle
            .set_label(if s { "🔀 Shuffle: On" } else { "🔀 Shuffle" });
    }

    fn cycle_repeat(&self) {
        let next = match self.repeat.get() {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        };
        self.repeat.set(next);
        let lbl = match next {
            RepeatMode::Off => "🔁 Repeat: Off",
            RepeatMode::All => "🔁 Repeat: All",
            RepeatMode::One => "🔂 Repeat: One",
        };
        self.btn_repeat.set_label(lbl);
    }

    fn open_audio_file(self: &Rc<Self>, path: PathBuf) {
        if !path.is_file() {
            return;
        }
        {
            let mut tr = self.tracks.borrow_mut();
            if !tr.contains(&path) {
                tr.insert(0, path.clone());
            }
        }
        self.apply_filter();
        if let Some(pos) = self.filtered.borrow().iter().position(|p| p == &path) {
            self.play_index(pos);
        }
    }

    fn open_file_dialog(self: &Rc<Self>) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Open Audio File"),
            Some(&self.win.window),
            gtk::FileChooserAction::Open,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Open", gtk::ResponseType::Accept),
            ],
        );
        let f = gtk::FileFilter::new();
        f.set_name(Some("Audio Files"));
        for ext in AUDIO_EXTS {
            f.add_pattern(&format!("*.{ext}"));
        }
        dlg.add_filter(f);
        let _ = dlg.set_current_folder(home_dir().join("Music"));
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(p) = dlg.filename() {
                self.open_audio_file(p);
            }
        }
        dlg.close();
    }

    fn open_folder_dialog(self: &Rc<Self>) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Add Music Folder"),
            Some(&self.win.window),
            gtk::FileChooserAction::SelectFolder,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Add", gtk::ResponseType::Accept),
            ],
        );
        let _ = dlg.set_current_folder(home_dir().join("Music"));
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(d) = dlg.filename() {
                self.extra_dirs.borrow_mut().push(d);
                self.rescan();
                self.win.show_toast("Folder added to library", 2000);
            }
        }
        dlg.close();
    }

    fn tick(self: &Rc<Self>) {
        let mut finished = false;
        if let Some(ref mut ch) = *self.child.borrow_mut() {
            if let Ok(Some(_)) = ch.try_wait() {
                finished = true;
            }
        }
        if finished {
            *self.child.borrow_mut() = None;
            *self.play_started.borrow_mut() = None;
            let len = self.filtered.borrow().len();
            match self.repeat.get() {
                RepeatMode::One => {
                    if let Some(i) = self.current_idx.get() {
                        self.play_index(i);
                    }
                }
                RepeatMode::All => {
                    if len > 0 {
                        self.step_track(1);
                    }
                }
                RepeatMode::Off => {
                    if let Some(i) = self.current_idx.get() {
                        if self.shuffle.get() || i + 1 < len {
                            self.step_track(1);
                        } else {
                            self.btn_play.set_label("▶ Play");
                            self.now_sub.set_text("Finished playback");
                        }
                    }
                }
            }
            return;
        }

        if self.child.borrow().is_some() && !self.paused.get() {
            let extra = self
                .play_started
                .borrow()
                .map(|t| t.elapsed().as_secs_f64())
                .unwrap_or(0.0);
            let secs = (self.elapsed_acc.get() + extra) as u64;
            self.time_lbl
                .set_text(&format!("{:02}:{:02}", secs / 60, secs % 60));
            self.phase.set(self.phase.get() + 0.18);
            self.viz_area.queue_draw();
        }
    }
}

fn build_app(
    gtk_app: &gtk::Application,
    holder: &Rc<RefCell<Option<Rc<MusicState>>>>,
    initial_file: Option<PathBuf>,
) {
    if let Some(existing) = holder.borrow().as_ref() {
        if let Some(p) = initial_file {
            existing.open_audio_file(p);
        }
        existing.win.window.present();
        return;
    }

    let win = Rc::new(MuaWindow::new(gtk_app, "Music", 960, 660, 10.0));
    win.set_icon_name("unity-music");

    let root = gtk::Box::new(gtk::Orientation::Vertical, 10);
    root.set_border_width(14);
    win.content_area.pack_start(&root, true, true, 0);

    // Now-Playing Hero Card
    let hero = MuaGlassCard::new(10);
    let hero_row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    let viz_area = gtk::DrawingArea::new();
    viz_area.set_size_request(112, 72);
    hero_row.pack_start(&viz_area, false, false, 0);

    let info_col = gtk::Box::new(gtk::Orientation::Vertical, 4);
    info_col.set_valign(gtk::Align::Center);
    let now_title = gtk::Label::new(None);
    now_title.set_xalign(0.0);
    now_title.set_ellipsize(pango::EllipsizeMode::End);
    now_title.set_markup("<span size='x-large' weight='light'>Not Playing</span>");
    let now_sub = gtk::Label::new(Some("Select a track from ~/Music"));
    now_sub.set_xalign(0.0);
    now_sub.style_context().add_class("mua-dim");
    info_col.pack_start(&now_title, false, false, 0);
    info_col.pack_start(&now_sub, false, false, 0);
    hero_row.pack_start(&info_col, true, true, 0);

    let time_lbl = gtk::Label::new(Some("00:00"));
    time_lbl.style_context().add_class("mua-title");
    hero_row.pack_end(&time_lbl, false, false, 8);
    hero.widget.pack_start(&hero_row, false, false, 0);

    let ctrl_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let b_prev = gtk::Button::with_label("⏮ Prev");
    b_prev.style_context().add_class("mua-btn");
    let btn_play = gtk::Button::with_label("▶ Play");
    btn_play.style_context().add_class("mua-btn");
    btn_play.style_context().add_class("mua-btn-accent");
    let b_stop = gtk::Button::with_label("⏹ Stop");
    b_stop.style_context().add_class("mua-btn");
    let b_next = gtk::Button::with_label("⏭ Next");
    b_next.style_context().add_class("mua-btn");
    let btn_shuffle = gtk::Button::with_label("🔀 Shuffle");
    btn_shuffle.style_context().add_class("mua-btn");
    let btn_repeat = gtk::Button::with_label("🔁 Repeat: Off");
    btn_repeat.style_context().add_class("mua-btn");

    for b in [&b_prev, &btn_play, &b_stop, &b_next] {
        ctrl_row.pack_start(b, false, false, 0);
    }
    ctrl_row.pack_end(&btn_repeat, false, false, 0);
    ctrl_row.pack_end(&btn_shuffle, false, false, 0);
    hero.widget.pack_start(&ctrl_row, false, false, 0);
    root.pack_start(&hero.widget, false, false, 0);

    // Library Bar
    let lib_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let b_open_file = gtk::Button::with_label("Open File");
    b_open_file.style_context().add_class("mua-btn");
    let b_open_dir = gtk::Button::with_label("Open Folder");
    b_open_dir.style_context().add_class("mua-btn");
    let b_rescan = gtk::Button::with_label("↻ Rescan");
    b_rescan.style_context().add_class("mua-btn");
    lib_bar.pack_end(&b_rescan, false, false, 0);
    lib_bar.pack_end(&b_open_dir, false, false, 0);
    lib_bar.pack_end(&b_open_file, false, false, 0);
    root.pack_start(&lib_bar, false, false, 0);

    // Track list
    let lib_card = MuaGlassCard::new(6);
    let sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    let list_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    sw.add(&list_box);
    lib_card.widget.pack_start(&sw, true, true, 0);
    root.pack_start(&lib_card.widget, true, true, 0);

    let status_lbl = gtk::Label::new(Some("Scanning ~/Music…"));
    status_lbl.set_xalign(0.0);
    status_lbl.style_context().add_class("mua-dim");
    root.pack_end(&status_lbl, false, false, 0);

    let state = Rc::new(MusicState {
        win: win.clone(),
        list_box,
        now_title,
        now_sub,
        time_lbl,
        btn_play: btn_play.clone(),
        btn_shuffle: btn_shuffle.clone(),
        btn_repeat: btn_repeat.clone(),
        viz_area: viz_area.clone(),
        status_lbl,
        tracks: RefCell::new(Vec::new()),
        filtered: RefCell::new(Vec::new()),
        query: RefCell::new(String::new()),
        extra_dirs: RefCell::new(Vec::new()),
        current_idx: Cell::new(None),
        child: RefCell::new(None),
        paused: Cell::new(false),
        shuffle: Cell::new(false),
        repeat: Cell::new(RepeatMode::Off),
        elapsed_acc: Cell::new(0.0),
        play_started: RefCell::new(None),
        phase: Cell::new(0.0),
        rng_seed: Cell::new(0x1234_5678_9ABC_DEF0),
    });

    // Visualizer draw
    {
        let st = state.clone();
        viz_area.connect_draw(move |w, cr| {
            let a = w.allocation();
            let wd = a.width() as f64;
            let ht = a.height() as f64;
            let (ar, ag, ab) = hex_to_rgb(&st.win.chameleon.accent_hex());
            rounded_rect_path(cr, 0.0, 0.0, wd, ht, 10.0);
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.30);
            let _ = cr.fill();

            let active = st.child.borrow().is_some() && !st.paused.get();
            let ph = st.phase.get();
            let bars = 12;
            let bw = (wd - 20.0) / bars as f64;
            for i in 0..bars {
                let amp = if active {
                    0.22 + 0.72 * ((ph * 1.4 + i as f64 * 0.75).sin().abs())
                } else {
                    0.12
                };
                let bh = (ht - 18.0) * amp;
                let x = 10.0 + i as f64 * bw + 1.5;
                let y = ht - 9.0 - bh;
                cr.set_source_rgba(ar, ag, ab, if active { 0.92 } else { 0.35 });
                cr.rectangle(x, y, (bw - 3.0).max(2.0), bh);
                let _ = cr.fill();
            }
            glib::Propagation::Proceed
        });
    }

    // Search entry
    {
        let st = state.clone();
        let search = mua_search_bar("Search tracks or folders…", move |q| {
            *st.query.borrow_mut() = q;
            st.apply_filter();
        });
        lib_bar.pack_start(&search, true, true, 0);
    }

    // Wire buttons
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
        b_prev.connect_clicked(move |_| st.step_track(-1));
    }
    {
        let st = state.clone();
        b_next.connect_clicked(move |_| st.step_track(1));
    }
    {
        let st = state.clone();
        btn_shuffle.connect_clicked(move |_| st.toggle_shuffle());
    }
    {
        let st = state.clone();
        btn_repeat.connect_clicked(move |_| st.cycle_repeat());
    }
    {
        let st = state.clone();
        b_open_file.connect_clicked(move |_| st.open_file_dialog());
    }
    {
        let st = state.clone();
        b_open_dir.connect_clicked(move |_| st.open_folder_dialog());
    }
    {
        let st = state.clone();
        b_rescan.connect_clicked(move |_| {
            st.rescan();
            st.win.show_toast("Music library rescanned", 1800);
        });
    }

    // Cleanup child process on window close
    {
        let st = state.clone();
        win.window.connect_delete_event(move |_, _| {
            st.stop_playback();
            glib::Propagation::Proceed
        });
    }

    // Playback monitor & visualizer timer
    {
        let st_w = Rc::downgrade(&state);
        glib::timeout_add_local(Duration::from_millis(120), move || {
            if let Some(st) = st_w.upgrade() {
                st.tick();
                glib::ControlFlow::Continue
            } else {
                glib::ControlFlow::Break
            }
        });
    }

    // Global Menu (_Music, _Playback, _Help)
    {
        let s1 = state.clone();
        let s2 = state.clone();
        let s3 = state.clone();
        let wq = win.window.clone();
        win.add_menu(
            gtk_app,
            "_Music",
            vec![
                MuaMenuItem::action("_Open File…", "open-file", Some("<Control>o"), move || {
                    s1.open_file_dialog()
                }),
                MuaMenuItem::action(
                    "Open _Folder…",
                    "open-folder",
                    Some("<Control><Shift>o"),
                    move || s2.open_folder_dialog(),
                ),
                MuaMenuItem::action("_Rescan Library", "rescan", Some("<Control>r"), move || {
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
        let p6 = state.clone();
        win.add_menu(
            gtk_app,
            "_Playback",
            vec![
                MuaMenuItem::action("_Play / Pause", "play-pause", Some("<Control>p"), move || {
                    p1.toggle_play_pause()
                }),
                MuaMenuItem::action("_Stop", "stop", None, move || p2.stop_playback()),
                MuaMenuItem::action("_Previous Track", "prev", None, move || p3.step_track(-1)),
                MuaMenuItem::action("_Next Track", "next", None, move || p4.step_track(1)),
                MuaMenuItem::Separator,
                MuaMenuItem::action("Toggle _Shuffle", "shuffle", None, move || {
                    p5.toggle_shuffle()
                }),
                MuaMenuItem::action("Cycle _Repeat", "repeat", None, move || p6.cycle_repeat()),
            ],
        );

        let w_ab = win.clone();
        win.add_menu(
            gtk_app,
            "_Help",
            vec![MuaMenuItem::action("_About Music", "about", None, move || {
                show_mua_dialog(
                    &w_ab.window,
                    &w_ab.chameleon,
                    "Music 7.8 (Rust MUA)",
                    "Native Rust Modern Unity App Music Player with live Chameleon Glass visualizer, searchable library, and mpv/ffplay/GStreamer playback.",
                );
            })],
        );
    }

    *holder.borrow_mut() = Some(state.clone());
    state.rescan();
    win.show_all();
    if let Some(p) = initial_file {
        state.open_audio_file(p);
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Music");
    app.app.set_flags(gio::ApplicationFlags::HANDLES_OPEN);

    let holder: Rc<RefCell<Option<Rc<MusicState>>>> = Rc::new(RefCell::new(None));
    {
        let h = holder.clone();
        app.app.connect_open(move |gtk_app, files, _| {
            let p = files.first().and_then(|f| f.path());
            build_app(gtk_app, &h, p);
        });
    }
    let h2 = holder.clone();
    app.run_with(move |gtk_app| {
        build_app(gtk_app, &h2, None);
    })
}
