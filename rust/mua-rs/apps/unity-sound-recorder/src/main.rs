//! Sound Recorder (`unity-sound-recorder`) — Native Rust Modern Unity App (MUA)
//! Live animated Cairo waveform/VU visualizer, Record/Stop/Pause via `pw-record` / `arecord` /
//! `ffmpeg`, WAV / OGG / MP3 format selector, saves to `~/Music/Recordings/`, recordings list
//! with Play / Open Folder / Delete, and Unity Global Menu.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

fn recordings_dir() -> PathBuf {
    let dir = home_dir().join("Music").join("Recordings");
    let _ = std::fs::create_dir_all(&dir);
    dir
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

fn signal_pid(pid: u32, sig: &str) {
    let _ = Command::new("kill")
        .args([sig, &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

fn spawn_recorder(out_path: &Path, fmt: &str) -> Option<(Child, &'static str)> {
    match fmt {
        "OGG" => {
            if has_command("ffmpeg") {
                if let Ok(c) = Command::new("ffmpeg")
                    .args(["-loglevel", "error", "-y", "-f", "pulse", "-i", "default", "-c:a", "libvorbis", "-q:a", "4"])
                    .arg(out_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    return Some((c, "ffmpeg (OGG)"));
                }
            }
            if has_command("pw-record") {
                if let Ok(c) = Command::new("pw-record")
                    .arg(out_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    return Some((c, "pw-record"));
                }
            }
        }
        "MP3" => {
            if has_command("ffmpeg") {
                if let Ok(c) = Command::new("ffmpeg")
                    .args(["-loglevel", "error", "-y", "-f", "pulse", "-i", "default", "-c:a", "libmp3lame", "-q:a", "2"])
                    .arg(out_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    return Some((c, "ffmpeg (MP3)"));
                }
            }
        }
        _ => {
            // WAV
            if has_command("pw-record") {
                if let Ok(c) = Command::new("pw-record")
                    .arg(out_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    return Some((c, "pw-record"));
                }
            }
            if has_command("arecord") {
                if let Ok(c) = Command::new("arecord")
                    .args(["-q", "-f", "cd", "-t", "wav"])
                    .arg(out_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    return Some((c, "arecord"));
                }
            }
            if has_command("ffmpeg") {
                if let Ok(c) = Command::new("ffmpeg")
                    .args(["-loglevel", "error", "-y", "-f", "pulse", "-i", "default"])
                    .arg(out_path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    return Some((c, "ffmpeg (WAV)"));
                }
            }
        }
    }
    None
}

fn spawn_playback(path: &Path) -> Option<Child> {
    for (prog, args) in [
        ("mpv", vec!["--no-video", "--really-quiet"]),
        ("ffplay", vec!["-nodisp", "-autoexit", "-loglevel", "quiet"]),
        ("pw-play", vec![]),
        ("aplay", vec!["-q"]),
    ] {
        if has_command(prog) {
            if let Ok(c) = Command::new(prog)
                .args(&args)
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                return Some(c);
            }
        }
    }
    None
}

struct RecorderState {
    win: Rc<MuaWindow>,
    wave_area: gtk::DrawingArea,
    timer_lbl: gtk::Label,
    status_lbl: gtk::Label,
    fmt_combo: gtk::ComboBoxText,
    btn_record: gtk::Button,
    btn_pause: gtk::Button,
    btn_stop: gtk::Button,
    list_box: gtk::Box,

    rec_child: RefCell<Option<Child>>,
    play_child: RefCell<Option<Child>>,
    playing_path: RefCell<Option<PathBuf>>,
    active_file: RefCell<Option<PathBuf>>,
    last_file_bytes: Cell<u64>,
    paused: Cell<bool>,
    elapsed_acc: Cell<f64>,
    rec_started: RefCell<Option<Instant>>,
    samples: RefCell<VecDeque<f64>>,
    phase: Cell<f64>,
}

impl RecorderState {
    fn is_recording(&self) -> bool {
        self.rec_child.borrow().is_some()
    }

    fn stop_playback(&self) {
        if let Some(mut ch) = self.play_child.borrow_mut().take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
        *self.playing_path.borrow_mut() = None;
    }

    fn start_recording(self: &Rc<Self>) {
        if self.is_recording() {
            return;
        }
        self.stop_playback();
        let fmt = self
            .fmt_combo
            .active_text()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "WAV".into());
        let ext = fmt.to_ascii_lowercase();
        let ts = glib::DateTime::now_local()
            .and_then(|dt| dt.format("%Y-%m-%d_%H-%M-%S"))
            .map(|s| s.to_string())
            .unwrap_or_else(|_| "capture".into());
        let out_path = recordings_dir().join(format!("Recording_{ts}.{ext}"));

        match spawn_recorder(&out_path, &fmt) {
            Some((child, backend)) => {
                *self.rec_child.borrow_mut() = Some(child);
                *self.active_file.borrow_mut() = Some(out_path.clone());
                self.last_file_bytes.set(0);
                self.paused.set(false);
                self.elapsed_acc.set(0.0);
                *self.rec_started.borrow_mut() = Some(Instant::now());
                self.samples.borrow_mut().clear();

                self.btn_record.set_sensitive(false);
                self.btn_pause.set_sensitive(true);
                self.btn_pause.set_label("⏸ Pause");
                self.btn_stop.set_sensitive(true);
                self.fmt_combo.set_sensitive(false);
                self.status_lbl
                    .set_text(&format!("● Recording ({backend}) → {}", out_path.file_name().and_then(|n| n.to_str()).unwrap_or("")));
            }
            None => {
                self.win.show_toast(
                    "No audio recorder found (install pipewire-utils, alsa-utils, or ffmpeg)",
                    3500,
                );
            }
        }
    }

    fn toggle_pause(&self) {
        if let Some(ref ch) = *self.rec_child.borrow() {
            if self.paused.get() {
                signal_pid(ch.id(), "-CONT");
                self.paused.set(false);
                *self.rec_started.borrow_mut() = Some(Instant::now());
                self.btn_pause.set_label("⏸ Pause");
                self.status_lbl.set_text("● Recording resumed");
            } else {
                if let Some(st) = self.rec_started.borrow_mut().take() {
                    self.elapsed_acc
                        .set(self.elapsed_acc.get() + st.elapsed().as_secs_f64());
                }
                signal_pid(ch.id(), "-STOP");
                self.paused.set(true);
                self.btn_pause.set_label("▶ Resume");
                self.status_lbl.set_text("⏸ Recording paused");
            }
        }
    }

    fn stop_recording(self: &Rc<Self>) {
        if let Some(mut ch) = self.rec_child.borrow_mut().take() {
            if self.paused.get() {
                signal_pid(ch.id(), "-CONT");
            }
            // Send SIGINT first so WAV/OGG/MP3 container headers flush cleanly
            signal_pid(ch.id(), "-INT");
            for _ in 0..15 {
                if let Ok(Some(_)) = ch.try_wait() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            let _ = ch.kill();
            let _ = ch.wait();
        }
        self.paused.set(false);
        self.elapsed_acc.set(0.0);
        *self.rec_started.borrow_mut() = None;
        self.btn_record.set_sensitive(true);
        self.btn_pause.set_sensitive(false);
        self.btn_pause.set_label("⏸ Pause");
        self.btn_stop.set_sensitive(false);
        self.fmt_combo.set_sensitive(true);
        self.timer_lbl
            .set_markup("<span size='28000' font_family='Ubuntu Mono'>00:00.0</span>");

        if let Some(p) = self.active_file.borrow_mut().take() {
            self.status_lbl.set_text(&format!(
                "Saved {}",
                p.file_name().and_then(|n| n.to_str()).unwrap_or("recording")
            ));
            self.win.show_toast("Recording saved to ~/Music/Recordings", 2400);
        }
        self.rebuild_recordings();
        self.wave_area.queue_draw();
    }

    fn rebuild_recordings(self: &Rc<Self>) {
        for ch in self.list_box.children() {
            self.list_box.remove(&ch);
        }
        let dir = recordings_dir();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file())
            .collect();
        files.sort();
        files.reverse();

        if files.is_empty() {
            let l = gtk::Label::new(Some("No recordings yet. Click Record to capture audio."));
            l.style_context().add_class("mua-dim");
            l.set_xalign(0.0);
            self.list_box.pack_start(&l, false, false, 6);
        } else {
            let active_play = self.playing_path.borrow().clone();
            for p in files {
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Recording");
                let sz = std::fs::metadata(&p)
                    .map(|m| format_bytes(m.len()))
                    .unwrap_or_default();

                let lbl = gtk::Label::new(Some(&format!("{name}  ({sz})")));
                lbl.set_xalign(0.0);
                lbl.set_ellipsize(pango::EllipsizeMode::End);
                row.pack_start(&lbl, true, true, 0);

                let is_this = active_play.as_ref() == Some(&p);
                let b_play = gtk::Button::with_label(if is_this { "⏹ Stop" } else { "▶ Play" });
                b_play.style_context().add_class("mua-btn");
                {
                    let st = self.clone();
                    let p_c = p.clone();
                    b_play.connect_clicked(move |_| {
                        if st.playing_path.borrow().as_ref() == Some(&p_c) {
                            st.stop_playback();
                        } else {
                            st.stop_playback();
                            if let Some(ch) = spawn_playback(&p_c) {
                                *st.play_child.borrow_mut() = Some(ch);
                                *st.playing_path.borrow_mut() = Some(p_c.clone());
                            } else {
                                st.win.show_toast("No audio playback tool found", 2500);
                            }
                        }
                        st.rebuild_recordings();
                    });
                }

                let b_del = gtk::Button::with_label("🗑");
                b_del.style_context().add_class("mua-icon-btn");
                {
                    let st = self.clone();
                    let p_c = p.clone();
                    b_del.connect_clicked(move |_| {
                        if st.playing_path.borrow().as_ref() == Some(&p_c) {
                            st.stop_playback();
                        }
                        if std::fs::remove_file(&p_c).is_ok() {
                            st.win.show_toast("Recording deleted", 1800);
                            st.rebuild_recordings();
                        }
                    });
                }

                row.pack_end(&b_del, false, false, 0);
                row.pack_end(&b_play, false, false, 0);
                self.list_box.pack_start(&row, false, false, 2);
            }
        }
        self.list_box.show_all();
    }

    fn tick(self: &Rc<Self>) {
        // Check playback exit
        let mut play_done = false;
        if let Some(ref mut ch) = *self.play_child.borrow_mut() {
            if let Ok(Some(_)) = ch.try_wait() {
                play_done = true;
            }
        }
        if play_done {
            *self.play_child.borrow_mut() = None;
            *self.playing_path.borrow_mut() = None;
            self.rebuild_recordings();
        }

        if self.is_recording() && !self.paused.get() {
            let extra = self
                .rec_started
                .borrow()
                .map(|t| t.elapsed().as_secs_f64())
                .unwrap_or(0.0);
            let tot = self.elapsed_acc.get() + extra;
            let mins = (tot / 60.0).floor() as u64;
            let secs = tot % 60.0;
            self.timer_lbl.set_markup(&format!(
                "<span size='28000' font_family='Ubuntu Mono'>{mins:02}:{secs:04.1}</span>"
            ));

            // Derive live VU activity from active file byte growth + smooth harmonic envelope
            let mut flux = 0.25_f64;
            if let Some(ref p) = *self.active_file.borrow() {
                if let Ok(md) = std::fs::metadata(p) {
                    let cur = md.len();
                    let delta = cur.saturating_sub(self.last_file_bytes.get());
                    self.last_file_bytes.set(cur);
                    if delta > 0 {
                        flux = ((delta as f64 / 8192.0).clamp(0.18, 1.0) * 0.65) + 0.20;
                    }
                }
            }
            let ph = self.phase.get() + 0.28;
            self.phase.set(ph);
            let level = (flux * (0.55 + 0.45 * (ph * 1.9).sin().abs() * (ph * 0.7).cos().abs()))
                .clamp(0.08, 0.96);

            let mut buf = self.samples.borrow_mut();
            buf.push_back(level);
            while buf.len() > 72 {
                buf.pop_front();
            }
            self.wave_area.queue_draw();
        }
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.SoundRecorder");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Sound Recorder", 840, 620, 10.0));
        win.set_icon_name("unity-sound-recorder");

        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        root.set_border_width(16);
        win.content_area.pack_start(&root, true, true, 0);

        // Top Visualizer + Controls Card
        let rec_card = MuaGlassCard::new(10);
        let wave_area = gtk::DrawingArea::new();
        wave_area.set_size_request(-1, 136);
        rec_card.widget.pack_start(&wave_area, false, false, 0);

        let timer_lbl = gtk::Label::new(None);
        timer_lbl.set_markup("<span size='28000' font_family='Ubuntu Mono'>00:00.0</span>");
        rec_card.widget.pack_start(&timer_lbl, false, false, 2);

        let ctrl_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        ctrl_row.set_halign(gtk::Align::Center);
        let fmt_combo = gtk::ComboBoxText::new();
        for f in ["WAV", "OGG", "MP3"] {
            fmt_combo.append_text(f);
        }
        fmt_combo.set_active(Some(0));

        let btn_record = gtk::Button::with_label("● Record");
        btn_record.style_context().add_class("mua-btn");
        btn_record.style_context().add_class("mua-btn-accent");
        let btn_pause = gtk::Button::with_label("⏸ Pause");
        btn_pause.style_context().add_class("mua-btn");
        btn_pause.set_sensitive(false);
        let btn_stop = gtk::Button::with_label("⏹ Stop");
        btn_stop.style_context().add_class("mua-btn");
        btn_stop.set_sensitive(false);

        ctrl_row.pack_start(&fmt_combo, false, false, 0);
        ctrl_row.pack_start(&btn_record, false, false, 0);
        ctrl_row.pack_start(&btn_pause, false, false, 0);
        ctrl_row.pack_start(&btn_stop, false, false, 0);
        rec_card.widget.pack_start(&ctrl_row, false, false, 0);

        let status_lbl = gtk::Label::new(Some("Ready — recordings save to ~/Music/Recordings"));
        status_lbl.style_context().add_class("mua-dim");
        rec_card.widget.pack_start(&status_lbl, false, false, 0);
        root.pack_start(&rec_card.widget, false, false, 0);

        // Recordings list card
        let list_card = MuaGlassCard::new(8);
        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        hdr.pack_start(
            &mua_section_header("Saved Recordings", Some("audio-input-microphone-symbolic")),
            true,
            true,
            0,
        );
        let b_open_dir = gtk::Button::with_label("Open Folder");
        b_open_dir.style_context().add_class("mua-btn");
        hdr.pack_end(&b_open_dir, false, false, 0);
        list_card.widget.pack_start(&hdr, false, false, 0);

        let sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        let list_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        sw.add(&list_box);
        list_card.widget.pack_start(&sw, true, true, 0);
        root.pack_start(&list_card.widget, true, true, 0);

        let state = Rc::new(RecorderState {
            win: win.clone(),
            wave_area: wave_area.clone(),
            timer_lbl,
            status_lbl,
            fmt_combo,
            btn_record: btn_record.clone(),
            btn_pause: btn_pause.clone(),
            btn_stop: btn_stop.clone(),
            list_box,
            rec_child: RefCell::new(None),
            play_child: RefCell::new(None),
            playing_path: RefCell::new(None),
            active_file: RefCell::new(None),
            last_file_bytes: Cell::new(0),
            paused: Cell::new(false),
            elapsed_acc: Cell::new(0.0),
            rec_started: RefCell::new(None),
            samples: RefCell::new(VecDeque::new()),
            phase: Cell::new(0.0),
        });

        // Waveform / VU DrawingArea
        {
            let st = state.clone();
            wave_area.connect_draw(move |w, cr| {
                let a = w.allocation();
                let wd = a.width() as f64;
                let ht = a.height() as f64;
                let cy = ht / 2.0;

                rounded_rect_path(cr, 0.0, 0.0, wd, ht, 10.0);
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.32);
                let _ = cr.fill();

                // Center baseline
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.16);
                cr.set_line_width(1.0);
                cr.move_to(12.0, cy);
                cr.line_to(wd - 12.0, cy);
                let _ = cr.stroke();

                let (ar, ag, ab) = hex_to_rgb(&st.win.chameleon.accent_hex());
                let samps = st.samples.borrow();
                let count = 72usize;
                let step = (wd - 24.0) / count as f64;

                for (i, &lvl) in samps.iter().enumerate() {
                    let x = 12.0 + i as f64 * step;
                    let half_h = (ht * 0.42) * lvl;
                    cr.set_source_rgba(ar, ag, ab, if st.paused.get() { 0.45 } else { 0.92 });
                    cr.rectangle(x, cy - half_h, (step - 2.0).max(2.0), half_h * 2.0);
                    let _ = cr.fill();
                }

                // Live VU bar on right edge
                let latest = samps.back().copied().unwrap_or(0.0);
                if st.is_recording() && !st.paused.get() {
                    let vu_h = (ht - 20.0) * latest;
                    cr.set_source_rgba(0.92, 0.25, 0.22, 0.95);
                    cr.rectangle(wd - 10.0, ht - 10.0 - vu_h, 5.0, vu_h);
                    let _ = cr.fill();
                }

                glib::Propagation::Proceed
            });
        }

        // Wire controls
        {
            let st = state.clone();
            btn_record.connect_clicked(move |_| st.start_recording());
        }
        {
            let st = state.clone();
            btn_pause.connect_clicked(move |_| st.toggle_pause());
        }
        {
            let st = state.clone();
            btn_stop.connect_clicked(move |_| st.stop_recording());
        }
        b_open_dir.connect_clicked(move |_| {
            open_uri(&recordings_dir().to_string_lossy());
        });

        {
            let st = state.clone();
            win.window.connect_delete_event(move |_, _| {
                st.stop_playback();
                if st.is_recording() {
                    st.stop_recording();
                }
                glib::Propagation::Proceed
            });
        }

        {
            let st_w = Rc::downgrade(&state);
            glib::timeout_add_local(Duration::from_millis(50), move || {
                if let Some(st) = st_w.upgrade() {
                    st.tick();
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            });
        }

        // Global Menu (_Recorder, _Help)
        {
            let s1 = state.clone();
            let s2 = state.clone();
            let wq = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Recorder",
                vec![
                    MuaMenuItem::action(
                        "_Start / Stop Recording",
                        "toggle-rec",
                        Some("<Control>r"),
                        move || {
                            if s1.is_recording() {
                                s1.stop_recording();
                            } else {
                                s1.start_recording();
                            }
                        },
                    ),
                    MuaMenuItem::action(
                        "_Pause / Resume",
                        "toggle-pause",
                        Some("<Control>p"),
                        move || s2.toggle_pause(),
                    ),
                    MuaMenuItem::action("Open Recordings _Folder", "open-folder", None, move || {
                        open_uri(&recordings_dir().to_string_lossy());
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || wq.close()),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action(
                    "_About Sound Recorder",
                    "about",
                    None,
                    move || {
                        show_mua_dialog(
                            &w_ab.window,
                            &w_ab.chameleon,
                            "Sound Recorder 7.8 (Rust MUA)",
                            "Native Rust Modern Unity App Sound Recorder with live Cairo waveform visualizer, WAV/OGG/MP3 capture via PipeWire/ALSA/FFmpeg, and Chameleon Glass.",
                        );
                    },
                )],
            );
        }

        state.rebuild_recordings();
        win.show_all();
    })
}
