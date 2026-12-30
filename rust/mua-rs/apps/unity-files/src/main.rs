//! Files (`unity-files`) — Native Rust Modern Unity App (MUA)
//! Full Unity 7.8 Chameleon Blurred Glass File Manager supporting `--trash`, `--file-dialog`,
//! and directory path arguments.

use mua_sdk::gio::prelude::*;
use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::UNIX_EPOCH;

#[derive(Clone, Copy, PartialEq, Eq)]
enum ClipMode {
    Copy,
    Cut,
}

#[derive(Clone)]
struct FileEntry {
    name: String,
    path: PathBuf,
    is_dir: bool,
    size: u64,
    modified_secs: i64,
    icon_name: String,
    kind: String,
}

struct CliOpts {
    initial_dir: PathBuf,
    file_dialog: bool,
    is_trash: bool,
}

fn trash_files_dir() -> PathBuf {
    let base = std::env::var("XDG_DATA_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".local/share"));
    let dir = base.join("Trash/files");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn parse_cli() -> CliOpts {
    let mut initial_dir = home_dir();
    let mut file_dialog = false;
    let mut is_trash = false;

    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--trash" => {
                is_trash = true;
                initial_dir = trash_files_dir();
            }
            "--file-dialog" => {
                file_dialog = true;
            }
            s if s.starts_with('-') => {}
            other => {
                let expanded = expand_tilde(other);
                if expanded.is_dir() {
                    initial_dir = expanded;
                } else if let Some(p) = expanded.parent() {
                    if p.is_dir() {
                        initial_dir = p.to_path_buf();
                    }
                }
            }
        }
    }
    CliOpts {
        initial_dir,
        file_dialog,
        is_trash,
    }
}

fn expand_tilde(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    if trimmed == "~" {
        home_dir()
    } else if let Some(rest) = trimmed.strip_prefix("~/") {
        home_dir().join(rest)
    } else {
        PathBuf::from(trimmed)
    }
}

fn format_mtime(secs: i64) -> String {
    if secs <= 0 {
        return "—".to_string();
    }
    glib::DateTime::from_unix_local(secs)
        .and_then(|dt| dt.format("%Y-%m-%d %H:%M"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "—".to_string())
}

fn mime_icon_and_kind(path: &Path, is_dir: bool) -> (String, String) {
    if is_dir {
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("");
        let icon = match name {
            "Desktop" => "user-desktop",
            "Documents" => "folder-documents",
            "Downloads" => "folder-download",
            "Music" => "folder-music",
            "Pictures" => "folder-pictures",
            "Videos" => "folder-videos",
            _ => "folder",
        };
        return (icon.to_string(), "Folder".to_string());
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let (icon, kind) = match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" | "ico" => {
            ("image-x-generic", "Image")
        }
        "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" | "aac" => ("audio-x-generic", "Audio"),
        "mp4" | "mkv" | "webm" | "avi" | "mov" | "flv" => ("video-x-generic", "Video"),
        "pdf" => ("application-pdf", "PDF Document"),
        "zip" | "tar" | "gz" | "xz" | "bz2" | "7z" | "rar" | "zst" => {
            ("package-x-generic", "Archive")
        }
        "deb" | "rpm" | "appimage" => ("application-x-executable", "Package"),
        "iso" | "img" => ("media-optical", "Disk Image"),
        "rs" | "py" | "c" | "h" | "cpp" | "js" | "ts" | "sh" | "vala" | "go" | "java" | "json"
        | "toml" | "yaml" | "yml" | "xml" | "html" | "css" => ("text-x-script", "Source Code"),
        "md" | "txt" | "log" | "conf" | "cfg" | "ini" => ("text-x-generic", "Text Document"),
        "doc" | "docx" | "odt" | "rtf" => ("x-office-document", "Document"),
        "xls" | "xlsx" | "ods" | "csv" => ("x-office-spreadsheet", "Spreadsheet"),
        "ppt" | "pptx" | "odp" => ("x-office-presentation", "Presentation"),
        "desktop" => ("application-x-desktop", "Desktop Entry"),
        _ => {
            let is_exec = fs::metadata(path)
                .map(|m| m.permissions().mode() & 0o111 != 0)
                .unwrap_or(false);
            if is_exec {
                ("application-x-executable", "Executable")
            } else {
                ("text-x-generic", "File")
            }
        }
    };
    (icon.to_string(), kind.to_string())
}

fn detect_mounted_drives() -> Vec<(String, PathBuf)> {
    let mut mounts = Vec::new();
    let user = std::env::var("USER").unwrap_or_default();
    let roots = [
        PathBuf::from("/media").join(&user),
        PathBuf::from("/run/media").join(&user),
        PathBuf::from("/media"),
        PathBuf::from("/run/media"),
        PathBuf::from("/mnt"),
    ];
    let mut seen = std::collections::HashSet::new();
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        if let Ok(rd) = fs::read_dir(&root) {
            for ent in rd.flatten() {
                let p = ent.path();
                if !p.is_dir() {
                    continue;
                }
                let name = ent.file_name().to_string_lossy().to_string();
                if name == user && (root == Path::new("/media") || root == Path::new("/run/media"))
                {
                    continue;
                }
                if let Ok(canon) = fs::canonicalize(&p) {
                    if seen.insert(canon) {
                        mounts.push((name, p));
                    }
                }
            }
        }
    }
    mounts.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    mounts
}

fn format_mode(mode: u32) -> String {
    let bits = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    let mut s = String::with_capacity(9);
    for (mask, ch) in bits {
        s.push(if mode & mask != 0 { ch } else { '-' });
    }
    format!("{s} ({:04o})", mode & 0o7777)
}

fn unique_dest_path(dir: &Path, name: &str) -> PathBuf {
    let cand = dir.join(name);
    if !cand.exists() {
        return cand;
    }
    let p = Path::new(name);
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    let ext = p.extension().and_then(|s| s.to_str());
    for i in 1..1000 {
        let next_name = match ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None => format!("{stem} ({i})"),
        };
        let next = dir.join(next_name);
        if !next.exists() {
            return next;
        }
    }
    dir.join(format!("{name}.copy"))
}

fn spawn_terminal_in(dir: &Path) {
    let dir_str = dir.to_string_lossy().to_string();
    for (prog, args) in [
        ("unity-terminal", vec!["--working-directory", &dir_str]),
        ("x-terminal-emulator", vec!["--working-directory", &dir_str]),
        ("gnome-terminal", vec!["--working-directory", &dir_str]),
    ] {
        if Command::new(prog)
            .args(&args)
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return;
        }
    }
}

fn show_prompt_dialog<F: Fn(String) + 'static>(
    parent: &gtk::ApplicationWindow,
    chameleon: &ChameleonEngine,
    title: &str,
    prompt: &str,
    initial: &str,
    confirm_label: &str,
    on_confirm: F,
) {
    let dlg = gtk::Window::new(gtk::WindowType::Toplevel);
    dlg.set_title(title);
    dlg.set_transient_for(Some(parent));
    dlg.set_modal(true);
    dlg.set_decorated(false);
    dlg.set_resizable(false);
    dlg.set_position(gtk::WindowPosition::CenterOnParent);
    dlg.set_app_paintable(true);
    dlg.style_context().add_class("mua-window");
    if let Some(screen) = gtk::prelude::WidgetExt::screen(&dlg) {
        if let Some(visual) = screen.rgba_visual() {
            dlg.set_visual(Some(&visual));
        }
    }
    let ch_r = chameleon.clone();
    dlg.connect_realize(move |w| {
        apply_mua_glass_hint_window(w, ch_r.glass_enabled(), 10);
    });
    let ch_d = chameleon.clone();
    dlg.connect_draw(move |w, cr| {
        let a = w.allocation();
        paint_mua_glass(cr, a.width() as f64, a.height() as f64, &ch_d, 10.0, true);
        glib::Propagation::Proceed
    });

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 10);
    vb.set_border_width(20);
    vb.set_size_request(360, -1);

    let t = gtk::Label::new(None);
    t.set_xalign(0.0);
    t.set_markup(&format!(
        "<span size='large'><b>{}</b></span>",
        glib::markup_escape_text(title)
    ));
    vb.pack_start(&t, false, false, 0);

    let p = gtk::Label::new(Some(prompt));
    p.set_xalign(0.0);
    p.style_context().add_class("mua-dim");
    vb.pack_start(&p, false, false, 0);

    let entry = gtk::Entry::new();
    entry.set_text(initial);
    entry.style_context().add_class("mua-search");
    vb.pack_start(&entry, false, false, 4);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_halign(gtk::Align::End);
    let btn_cancel = gtk::Button::with_label("Cancel");
    btn_cancel.style_context().add_class("mua-btn");
    let btn_ok = gtk::Button::with_label(confirm_label);
    btn_ok.style_context().add_class("mua-btn");
    btn_ok.style_context().add_class("mua-btn-accent");
    row.pack_start(&btn_cancel, false, false, 0);
    row.pack_start(&btn_ok, false, false, 0);
    vb.pack_start(&row, false, false, 4);

    let on_confirm = Rc::new(on_confirm);
    {
        let d = dlg.clone();
        btn_cancel.connect_clicked(move |_| d.close());
    }
    {
        let d = dlg.clone();
        let e = entry.clone();
        let cb = on_confirm.clone();
        btn_ok.connect_clicked(move |_| {
            let val = e.text().trim().to_string();
            d.close();
            if !val.is_empty() {
                cb(val);
            }
        });
    }
    {
        let d = dlg.clone();
        let cb = on_confirm.clone();
        entry.connect_activate(move |e| {
            let val = e.text().trim().to_string();
            d.close();
            if !val.is_empty() {
                cb(val);
            }
        });
    }

    dlg.add(&vb);
    dlg.show_all();
    entry.grab_focus();
}

struct FilesState {
    win: Rc<MuaWindow>,
    file_dialog: bool,
    cwd: RefCell<PathBuf>,
    back_stack: RefCell<Vec<PathBuf>>,
    fwd_stack: RefCell<Vec<PathBuf>>,
    show_hidden: Cell<bool>,
    grid_mode: Cell<bool>,
    filter_query: RefCell<String>,
    entries: RefCell<Vec<FileEntry>>,
    clipboard: RefCell<Option<(PathBuf, ClipMode)>>,
    active_menu: RefCell<Option<gtk::Menu>>,

    path_entry: gtk::Entry,
    view_stack: gtk::Stack,
    list_store: gtk::ListStore,
    tree_view: gtk::TreeView,
    grid_box: gtk::FlowBox,
    drives_box: gtk::Box,
    status_lbl: gtk::Label,
    btn_back: gtk::Button,
    btn_fwd: gtk::Button,
    btn_view_mode: gtk::Button,
    btn_hidden: gtk::ToggleButton,
    selected_path: RefCell<Option<PathBuf>>,
}

impl FilesState {
    fn navigate(self: &Rc<Self>, target: PathBuf, record_history: bool) {
        let dir = if target.is_dir() {
            target
        } else {
            self.win.show_toast("Directory does not exist", 2400);
            return;
        };
        if record_history {
            let cur = self.cwd.borrow().clone();
            if cur != dir {
                self.back_stack.borrow_mut().push(cur);
                self.fwd_stack.borrow_mut().clear();
            }
        }
        *self.cwd.borrow_mut() = dir.clone();
        *self.selected_path.borrow_mut() = None;
        self.path_entry.set_text(&dir.to_string_lossy());
        self.btn_back
            .set_sensitive(!self.back_stack.borrow().is_empty());
        self.btn_fwd
            .set_sensitive(!self.fwd_stack.borrow().is_empty());
        self.reload();
    }

    fn go_back(self: &Rc<Self>) {
        if let Some(prev) = self.back_stack.borrow_mut().pop() {
            let cur = self.cwd.borrow().clone();
            self.fwd_stack.borrow_mut().push(cur);
            self.navigate(prev, false);
        }
    }

    fn go_forward(self: &Rc<Self>) {
        if let Some(next) = self.fwd_stack.borrow_mut().pop() {
            let cur = self.cwd.borrow().clone();
            self.back_stack.borrow_mut().push(cur);
            self.navigate(next, false);
        }
    }

    fn go_up(self: &Rc<Self>) {
        let cur = self.cwd.borrow().clone();
        if let Some(parent) = cur.parent() {
            self.navigate(parent.to_path_buf(), true);
        }
    }

    fn reload(self: &Rc<Self>) {
        let dir = self.cwd.borrow().clone();
        let show_hidden = self.show_hidden.get();
        let mut items = Vec::new();
        match fs::read_dir(&dir) {
            Ok(rd) => {
                for ent in rd.flatten() {
                    let name = ent.file_name().to_string_lossy().to_string();
                    if !show_hidden && name.starts_with('.') {
                        continue;
                    }
                    let path = ent.path();
                    let meta = fs::metadata(&path).or_else(|_| fs::symlink_metadata(&path));
                    let (is_dir, size, modified_secs) = match meta {
                        Ok(m) => {
                            let mtime = m
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                                .map(|d| d.as_secs() as i64)
                                .unwrap_or(0);
                            (m.is_dir(), if m.is_dir() { 0 } else { m.len() }, mtime)
                        }
                        Err(_) => (false, 0, 0),
                    };
                    let (icon_name, kind) = mime_icon_and_kind(&path, is_dir);
                    items.push(FileEntry {
                        name,
                        path,
                        is_dir,
                        size,
                        modified_secs,
                        icon_name,
                        kind,
                    });
                }
            }
            Err(e) => {
                self.win.show_toast(&format!("Cannot read folder: {e}"), 3000);
            }
        }
        items.sort_by(|a, b| {
            b.is_dir
                .cmp(&a.is_dir)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        *self.entries.borrow_mut() = items;
        self.render_entries();
        self.refresh_drives();
    }

    fn render_entries(self: &Rc<Self>) {
        let q = self.filter_query.borrow().to_lowercase();
        let all = self.entries.borrow();
        let filtered: Vec<FileEntry> = all
            .iter()
            .filter(|e| q.is_empty() || e.name.to_lowercase().contains(&q))
            .cloned()
            .collect();

        // Populate ListStore: 0=icon, 1=name, 2=size_str, 3=mtime_str, 4=kind, 5=full_path
        self.list_store.clear();
        let mut total_bytes: u64 = 0;
        let mut dir_count = 0usize;
        let mut file_count = 0usize;
        for e in &filtered {
            if e.is_dir {
                dir_count += 1;
            } else {
                file_count += 1;
                total_bytes += e.size;
            }
            let size_str = if e.is_dir {
                "—".to_string()
            } else {
                format_bytes(e.size)
            };
            let mtime_str = format_mtime(e.modified_secs);
            let pstr = e.path.to_string_lossy().to_string();
            self.list_store.insert_with_values(
                None,
                &[
                    (0, &e.icon_name),
                    (1, &e.name),
                    (2, &size_str),
                    (3, &mtime_str),
                    (4, &e.kind),
                    (5, &pstr),
                ],
            );
        }

        // Populate Grid FlowBox
        for ch in self.grid_box.children() {
            self.grid_box.remove(&ch);
        }
        for e in &filtered {
            let ev = gtk::EventBox::new();
            let card = gtk::Box::new(gtk::Orientation::Vertical, 4);
            card.set_border_width(8);
            card.set_size_request(112, 92);
            card.style_context().add_class("mua-tile");
            let img = load_icon_widget(&e.icon_name, 40);
            card.pack_start(&img, false, false, 2);
            let lbl = gtk::Label::new(Some(&e.name));
            lbl.set_max_width_chars(14);
            lbl.set_ellipsize(pango::EllipsizeMode::Middle);
            lbl.set_justify(gtk::Justification::Center);
            card.pack_start(&lbl, false, false, 0);
            let sub = gtk::Label::new(Some(&if e.is_dir {
                "Folder".to_string()
            } else {
                format_bytes(e.size)
            }));
            sub.style_context().add_class("mua-dim");
            card.pack_start(&sub, false, false, 0);
            ev.add(&card);

            let path_for_ev = e.path.clone();
            let st_c = self.clone();
            ev.add_events(gdk::EventMask::BUTTON_PRESS_MASK);
            ev.connect_button_press_event(move |_, btn| {
                *st_c.selected_path.borrow_mut() = Some(path_for_ev.clone());
                if btn.button() == 1 && btn.event_type() == gdk::EventType::DoubleButtonPress {
                    st_c.open_path(&path_for_ev);
                    return glib::Propagation::Stop;
                }
                if btn.button() == 3 {
                    st_c.popup_context_menu(Some(path_for_ev.clone()), Some(btn));
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            self.grid_box.add(&ev);
        }
        self.grid_box.show_all();

        let clip_note = match self.clipboard.borrow().as_ref() {
            Some((p, ClipMode::Copy)) => format!(
                "  •  Clipboard (Copy): {}",
                p.file_name().and_then(|s| s.to_str()).unwrap_or("")
            ),
            Some((p, ClipMode::Cut)) => format!(
                "  •  Clipboard (Cut): {}",
                p.file_name().and_then(|s| s.to_str()).unwrap_or("")
            ),
            None => String::new(),
        };
        self.status_lbl.set_text(&format!(
            "{} items ({} folders, {} files, {}){}",
            filtered.len(),
            dir_count,
            file_count,
            format_bytes(total_bytes),
            clip_note
        ));
    }

    fn refresh_drives(self: &Rc<Self>) {
        for ch in self.drives_box.children() {
            self.drives_box.remove(&ch);
        }
        let drives = detect_mounted_drives();
        if drives.is_empty() {
            let l = gtk::Label::new(Some("No external drives"));
            l.set_xalign(0.0);
            l.style_context().add_class("mua-dim");
            l.set_margin_start(8);
            self.drives_box.pack_start(&l, false, false, 2);
        } else {
            for (name, path) in drives {
                let btn = gtk::Button::new();
                btn.set_relief(gtk::ReliefStyle::None);
                btn.style_context().add_class("mua-icon-btn");
                let hb = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                let img = load_icon_widget("drive-removable-media", 16);
                let lbl = gtk::Label::new(Some(&name));
                lbl.set_xalign(0.0);
                lbl.set_ellipsize(pango::EllipsizeMode::End);
                hb.pack_start(&img, false, false, 0);
                hb.pack_start(&lbl, true, true, 0);
                btn.add(&hb);
                let st = self.clone();
                btn.connect_clicked(move |_| st.navigate(path.clone(), true));
                self.drives_box.pack_start(&btn, false, false, 0);
            }
        }
        self.drives_box.show_all();
    }

    fn current_selection(&self) -> Option<PathBuf> {
        if !self.grid_mode.get() {
            if let Some((model, iter)) = self.tree_view.selection().selected() {
                if let Ok(p) = model.value(&iter, 5).get::<String>() {
                    return Some(PathBuf::from(p));
                }
            }
        }
        self.selected_path.borrow().clone()
    }

    fn open_path(self: &Rc<Self>, path: &Path) {
        if path.is_dir() {
            self.navigate(path.to_path_buf(), true);
        } else if self.file_dialog {
            println!("{}", path.to_string_lossy());
            self.win.window.close();
        } else {
            open_uri(&path.to_string_lossy());
            self.win.show_toast(
                &format!(
                    "Opening {}",
                    path.file_name().and_then(|s| s.to_str()).unwrap_or("file")
                ),
                2000,
            );
        }
    }

    fn copy_item(&self, path: PathBuf, mode: ClipMode) {
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        cb.set_text(&path.to_string_lossy());
        *self.clipboard.borrow_mut() = Some((path.clone(), mode));
        let verb = if mode == ClipMode::Copy {
            "Copied"
        } else {
            "Cut"
        };
        self.win.show_toast(
            &format!(
                "{verb}: {}",
                path.file_name().and_then(|s| s.to_str()).unwrap_or("")
            ),
            2000,
        );
    }

    fn paste_into_cwd(self: &Rc<Self>) {
        let Some((src, mode)) = self.clipboard.borrow().clone() else {
            self.win.show_toast("Clipboard is empty", 2000);
            return;
        };
        let Some(fname) = src.file_name().and_then(|s| s.to_str()) else {
            return;
        };
        let dst_dir = self.cwd.borrow().clone();
        let dst = unique_dest_path(&dst_dir, fname);
        let status = match mode {
            ClipMode::Copy => Command::new("cp").arg("-a").arg(&src).arg(&dst).status(),
            ClipMode::Cut => Command::new("mv").arg(&src).arg(&dst).status(),
        };
        match status {
            Ok(s) if s.success() => {
                if mode == ClipMode::Cut {
                    *self.clipboard.borrow_mut() = None;
                }
                self.win.show_toast(
                    &format!(
                        "Pasted {}",
                        dst.file_name().and_then(|s| s.to_str()).unwrap_or("")
                    ),
                    2200,
                );
                self.reload();
            }
            _ => self.win.show_toast("Paste operation failed", 3000),
        }
    }

    fn rename_item(self: &Rc<Self>, path: PathBuf) {
        let cur_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        let st = self.clone();
        let initial_name = cur_name.clone();
        show_prompt_dialog(
            &self.win.window,
            &self.win.chameleon,
            "Rename Item",
            "Enter new file or folder name:",
            &initial_name,
            "Rename",
            move |new_name| {
                if new_name == cur_name || new_name.contains('/') {
                    return;
                }
                if let Some(parent) = path.parent() {
                    let target = parent.join(&new_name);
                    match fs::rename(&path, &target) {
                        Ok(_) => {
                            st.win.show_toast(&format!("Renamed to {new_name}"), 2000);
                            st.reload();
                        }
                        Err(e) => st.win.show_toast(&format!("Rename failed: {e}"), 3000),
                    }
                }
            },
        );
    }

    fn trash_item(self: &Rc<Self>, path: PathBuf) {
        let in_trash = self.cwd.borrow().starts_with(trash_files_dir());
        let res = if in_trash {
            if path.is_dir() {
                fs::remove_dir_all(&path).map(|_| ())
            } else {
                fs::remove_file(&path).map(|_| ())
            }
            .map_err(|e| e.to_string())
        } else {
            match Command::new("gio").arg("trash").arg(&path).status() {
                Ok(s) if s.success() => Ok(()),
                _ => {
                    // Fallback move to XDG Trash
                    let dst = unique_dest_path(
                        &trash_files_dir(),
                        path.file_name().and_then(|s| s.to_str()).unwrap_or("item"),
                    );
                    fs::rename(&path, &dst).map_err(|e| e.to_string())
                }
            }
        };
        match res {
            Ok(_) => {
                self.win.show_toast(
                    if in_trash {
                        "Permanently deleted item"
                    } else {
                        "Moved to Trash"
                    },
                    2200,
                );
                self.reload();
            }
            Err(e) => self.win.show_toast(&format!("Delete failed: {e}"), 3000),
        }
    }

    fn create_new_folder(self: &Rc<Self>) {
        let cwd = self.cwd.borrow().clone();
        let st = self.clone();
        show_prompt_dialog(
            &self.win.window,
            &self.win.chameleon,
            "New Folder",
            "Folder name:",
            "Untitled Folder",
            "Create",
            move |name| {
                if name.contains('/') {
                    st.win.show_toast("Invalid folder name", 2400);
                    return;
                }
                match fs::create_dir(cwd.join(&name)) {
                    Ok(_) => {
                        st.win.show_toast(&format!("Created folder {name}"), 2000);
                        st.reload();
                    }
                    Err(e) => st.win.show_toast(&format!("Create failed: {e}"), 3000),
                }
            },
        );
    }

    fn mount_iso(self: &Rc<Self>, path: PathBuf) {
        let pstr = path.to_string_lossy().to_string();
        match Command::new("udisksctl")
            .args(["loop-setup", "-f", &pstr])
            .output()
        {
            Ok(out) if out.status.success() => {
                let msg = String::from_utf8_lossy(&out.stdout).trim().to_string();
                self.win.show_toast(
                    if msg.is_empty() {
                        "ISO mounted"
                    } else {
                        &msg
                    },
                    3500,
                );
                self.refresh_drives();
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                self.win
                    .show_toast(&format!("Mount ISO failed: {err}"), 3500);
            }
            Err(e) => self.win.show_toast(&format!("udisksctl error: {e}"), 3500),
        }
    }

    fn show_properties(&self, path: &Path) {
        let meta = fs::symlink_metadata(path);
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("/");
        let (kind, size_s, perms_s, mtime_s, extra) = match meta {
            Ok(m) => {
                let (_, k) = mime_icon_and_kind(path, m.is_dir());
                let mtime = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| format_mtime(d.as_secs() as i64))
                    .unwrap_or_else(|| "—".into());
                let link_info = if m.file_type().is_symlink() {
                    fs::read_link(path)
                        .map(|t| format!("\nSymlink target: {}", t.to_string_lossy()))
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                (
                    k,
                    format_bytes(m.len()),
                    format_mode(m.permissions().mode()),
                    mtime,
                    link_info,
                )
            }
            Err(e) => (
                "Unknown".into(),
                "—".into(),
                "—".into(),
                "—".into(),
                format!("\nError: {e}"),
            ),
        };
        let body = format!(
            "Location: {}\nType: {}\nSize: {}\nPermissions: {}\nModified: {}{}",
            path.to_string_lossy(),
            kind,
            size_s,
            perms_s,
            mtime_s,
            extra
        );
        show_mua_dialog(
            &self.win.window,
            &self.win.chameleon,
            &format!("Properties — {name}"),
            &body,
        );
    }

    fn popup_context_menu(
        self: &Rc<Self>,
        target: Option<PathBuf>,
        ev: Option<&gdk::EventButton>,
    ) {
        let mut items: Vec<Option<(String, Box<dyn Fn()>)>> = Vec::new();
        let cwd = self.cwd.borrow().clone();

        if let Some(p) = target {
            {
                let st = self.clone();
                let p2 = p.clone();
                items.push(Some(("Open".into(), Box::new(move || st.open_path(&p2)))));
            }
            items.push(None);
            {
                let st = self.clone();
                let p2 = p.clone();
                items.push(Some((
                    "Copy".into(),
                    Box::new(move || st.copy_item(p2.clone(), ClipMode::Copy)),
                )));
            }
            {
                let st = self.clone();
                let p2 = p.clone();
                items.push(Some((
                    "Cut".into(),
                    Box::new(move || st.copy_item(p2.clone(), ClipMode::Cut)),
                )));
            }
            if self.clipboard.borrow().is_some() {
                let st = self.clone();
                items.push(Some((
                    "Paste Here".into(),
                    Box::new(move || st.paste_into_cwd()),
                )));
            }
            items.push(None);
            {
                let st = self.clone();
                let p2 = p.clone();
                items.push(Some((
                    "Rename…".into(),
                    Box::new(move || st.rename_item(p2.clone())),
                )));
            }
            {
                let st = self.clone();
                let p2 = p.clone();
                let lbl = if cwd.starts_with(trash_files_dir()) {
                    "Delete Permanently"
                } else {
                    "Move to Trash"
                };
                items.push(Some((
                    lbl.into(),
                    Box::new(move || st.trash_item(p2.clone())),
                )));
            }
            items.push(None);
            let term_dir = if p.is_dir() { p.clone() } else { cwd.clone() };
            items.push(Some((
                "Open Terminal Here".into(),
                Box::new(move || spawn_terminal_in(&term_dir)),
            )));
            let is_iso = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.eq_ignore_ascii_case("iso"))
                .unwrap_or(false);
            if is_iso {
                let st = self.clone();
                let p2 = p.clone();
                items.push(Some((
                    "Mount ISO Image".into(),
                    Box::new(move || st.mount_iso(p2.clone())),
                )));
            }
            items.push(None);
            {
                let st = self.clone();
                let p2 = p.clone();
                items.push(Some((
                    "Properties".into(),
                    Box::new(move || st.show_properties(&p2)),
                )));
            }
        } else {
            if self.clipboard.borrow().is_some() {
                let st = self.clone();
                items.push(Some(("Paste".into(), Box::new(move || st.paste_into_cwd()))));
            }
            {
                let st = self.clone();
                items.push(Some((
                    "New Folder…".into(),
                    Box::new(move || st.create_new_folder()),
                )));
            }
            items.push(None);
            {
                let dir = cwd.clone();
                items.push(Some((
                    "Open Terminal Here".into(),
                    Box::new(move || spawn_terminal_in(&dir)),
                )));
            }
            {
                let st = self.clone();
                let dir = cwd.clone();
                items.push(Some((
                    "Folder Properties".into(),
                    Box::new(move || st.show_properties(&dir)),
                )));
            }
        }

        let menu = build_context_menu(items);
        menu.popup_at_pointer(ev.map(|e| -> &gdk::Event { e }));
        *self.active_menu.borrow_mut() = Some(menu);
    }

    fn toggle_view_mode(&self) {
        let next = !self.grid_mode.get();
        self.grid_mode.set(next);
        if next {
            self.view_stack.set_visible_child_name("grid");
            self.btn_view_mode.set_label("☰ List");
        } else {
            self.view_stack.set_visible_child_name("list");
            self.btn_view_mode.set_label("⊞ Grid");
        }
    }
}

fn main() -> glib::ExitCode {
    let cli = parse_cli();
    let app = MuaApplication::new("org.unity78.Files");
    app.app.set_flags(gio::ApplicationFlags::NON_UNIQUE);

    let initial_dir = cli.initial_dir;
    let file_dialog = cli.file_dialog;
    let is_trash = cli.is_trash;

    app.app.connect_activate(move |gtk_app| {
        let title = if file_dialog {
            "Select File"
        } else if is_trash {
            "Trash"
        } else {
            "Files"
        };
        let win = Rc::new(MuaWindow::new(gtk_app, title, 1080, 680, 10.0));
        win.set_icon_name("system-file-manager");

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);

        // Navigation Toolbar
        let toolbar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        toolbar.style_context().add_class("mua-toolbar");
        toolbar.set_border_width(8);

        let btn_back = gtk::Button::with_label("←");
        btn_back.style_context().add_class("mua-icon-btn");
        btn_back.set_tooltip_text(Some("Back"));
        btn_back.set_sensitive(false);

        let btn_fwd = gtk::Button::with_label("→");
        btn_fwd.style_context().add_class("mua-icon-btn");
        btn_fwd.set_tooltip_text(Some("Forward"));
        btn_fwd.set_sensitive(false);

        let btn_up = gtk::Button::with_label("↑");
        btn_up.style_context().add_class("mua-icon-btn");
        btn_up.set_tooltip_text(Some("Parent Folder"));

        let btn_refresh = gtk::Button::with_label("↻");
        btn_refresh.style_context().add_class("mua-icon-btn");
        btn_refresh.set_tooltip_text(Some("Refresh"));

        let path_entry = gtk::Entry::new();
        path_entry.style_context().add_class("mua-search");
        path_entry.set_placeholder_text(Some("Path…"));

        let btn_new_folder = gtk::Button::with_label("+ Folder");
        btn_new_folder.style_context().add_class("mua-btn");

        let btn_hidden = gtk::ToggleButton::with_label(".*");
        btn_hidden.style_context().add_class("mua-icon-btn");
        btn_hidden.set_tooltip_text(Some("Show Hidden Files (Ctrl+H)"));

        let btn_view_mode = gtk::Button::with_label("⊞ Grid");
        btn_view_mode.style_context().add_class("mua-icon-btn");

        toolbar.pack_start(&btn_back, false, false, 0);
        toolbar.pack_start(&btn_fwd, false, false, 0);
        toolbar.pack_start(&btn_up, false, false, 0);
        toolbar.pack_start(&btn_refresh, false, false, 0);
        toolbar.pack_start(&path_entry, true, true, 4);
        toolbar.pack_start(&btn_new_folder, false, false, 0);
        toolbar.pack_start(&btn_hidden, false, false, 0);
        toolbar.pack_start(&btn_view_mode, false, false, 0);

        root.pack_start(&toolbar, false, false, 0);

        // Main Split: Sidebar Places + File View
        let body = gtk::Box::new(gtk::Orientation::Horizontal, 0);

        let side_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        side_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        side_sc.set_size_request(210, -1);
        let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 4);
        sidebar.style_context().add_class("mua-sidebar");
        sidebar.set_border_width(8);
        sidebar.pack_start(
            &mua_section_header("Places", Some("folder-symbolic")),
            false,
            false,
            4,
        );
        let places_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        sidebar.pack_start(&places_box, false, false, 0);
        sidebar.pack_start(
            &mua_section_header("Devices", Some("drive-harddisk-symbolic")),
            false,
            false,
            6,
        );
        let drives_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        sidebar.pack_start(&drives_box, false, false, 0);
        side_sc.add(&sidebar);
        body.pack_start(&side_sc, false, false, 0);

        // Right Pane (List + Grid)
        let view_stack = gtk::Stack::new();
        view_stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        view_stack.set_transition_duration(120);

        // List View
        let list_store = gtk::ListStore::new(&[
            String::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
            String::static_type(),
        ]);
        let tree_view = gtk::TreeView::with_model(&list_store);
        tree_view.set_headers_visible(true);
        tree_view.set_activate_on_single_click(false);

        let col_name = gtk::TreeViewColumn::new();
        col_name.set_title("Name");
        col_name.set_expand(true);
        col_name.set_resizable(true);
        let cell_icon = gtk::CellRendererPixbuf::new();
        let cell_name = gtk::CellRendererText::new();
        cell_name.set_ellipsize(pango::EllipsizeMode::End);
        TreeViewColumnExt::pack_start(&col_name, &cell_icon, false);
        TreeViewColumnExt::pack_start(&col_name, &cell_name, true);
        TreeViewColumnExt::add_attribute(&col_name, &cell_icon, "icon-name", 0);
        TreeViewColumnExt::add_attribute(&col_name, &cell_name, "text", 1);
        tree_view.append_column(&col_name);

        for (title, col_id, width) in [("Size", 2, 95), ("Modified", 3, 145), ("Type", 4, 125)] {
            let col = gtk::TreeViewColumn::new();
            col.set_title(title);
            col.set_min_width(width);
            col.set_resizable(true);
            let cell = gtk::CellRendererText::new();
            TreeViewColumnExt::pack_start(&col, &cell, true);
            TreeViewColumnExt::add_attribute(&col, &cell, "text", col_id);
            tree_view.append_column(&col);
        }

        let list_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        list_sc.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        list_sc.add(&tree_view);
        view_stack.add_named(&list_sc, "list");

        // Grid View
        let grid_box = gtk::FlowBox::new();
        grid_box.set_valign(gtk::Align::Start);
        grid_box.set_max_children_per_line(8);
        grid_box.set_selection_mode(gtk::SelectionMode::Single);
        grid_box.set_column_spacing(8);
        grid_box.set_row_spacing(8);
        grid_box.set_border_width(12);
        let grid_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        grid_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        grid_sc.add(&grid_box);
        view_stack.add_named(&grid_sc, "grid");

        body.pack_start(&view_stack, true, true, 0);
        root.pack_start(&body, true, true, 0);

        // Status bar (and optional File Dialog confirm bar)
        let status_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        status_bar.style_context().add_class("mua-statusbar");
        status_bar.set_border_width(6);
        let status_lbl = gtk::Label::new(Some("Ready"));
        status_lbl.set_xalign(0.0);
        status_lbl.style_context().add_class("mua-dim");
        status_bar.pack_start(&status_lbl, true, true, 6);

        let state = Rc::new(FilesState {
            win: win.clone(),
            file_dialog,
            cwd: RefCell::new(initial_dir.clone()),
            back_stack: RefCell::new(Vec::new()),
            fwd_stack: RefCell::new(Vec::new()),
            show_hidden: Cell::new(false),
            grid_mode: Cell::new(false),
            filter_query: RefCell::new(String::new()),
            entries: RefCell::new(Vec::new()),
            clipboard: RefCell::new(None),
            active_menu: RefCell::new(None),
            path_entry: path_entry.clone(),
            view_stack: view_stack.clone(),
            list_store: list_store.clone(),
            tree_view: tree_view.clone(),
            grid_box: grid_box.clone(),
            drives_box: drives_box.clone(),
            status_lbl: status_lbl.clone(),
            btn_back: btn_back.clone(),
            btn_fwd: btn_fwd.clone(),
            btn_view_mode: btn_view_mode.clone(),
            btn_hidden: btn_hidden.clone(),
            selected_path: RefCell::new(None),
        });

        if file_dialog {
            let btn_cancel = gtk::Button::with_label("Cancel");
            btn_cancel.style_context().add_class("mua-btn");
            let w_c = win.window.clone();
            btn_cancel.connect_clicked(move |_| w_c.close());

            let btn_sel = gtk::Button::with_label("Select");
            btn_sel.style_context().add_class("mua-btn");
            btn_sel.style_context().add_class("mua-btn-accent");
            let st_sel = state.clone();
            btn_sel.connect_clicked(move |_| {
                let chosen = st_sel
                    .current_selection()
                    .unwrap_or_else(|| st_sel.cwd.borrow().clone());
                println!("{}", chosen.to_string_lossy());
                st_sel.win.window.close();
            });
            status_bar.pack_end(&btn_sel, false, false, 4);
            status_bar.pack_end(&btn_cancel, false, false, 4);
        }

        root.pack_end(&status_bar, false, false, 0);
        win.content_area.pack_start(&root, true, true, 0);

        // Live Search Filter in Header Right
        let search = {
            let st = state.clone();
            mua_search_bar("Filter current folder…", move |q| {
                *st.filter_query.borrow_mut() = q.trim().to_string();
                st.render_entries();
            })
        };
        search.set_width_chars(22);
        win.header_right.pack_end(&search, false, false, 4);

        // Populate standard Places in sidebar
        let h = home_dir();
        let places: Vec<(&str, &str, PathBuf)> = vec![
            ("Home", "user-home", h.clone()),
            ("Desktop", "user-desktop", h.join("Desktop")),
            ("Documents", "folder-documents", h.join("Documents")),
            ("Downloads", "folder-download", h.join("Downloads")),
            ("Pictures", "folder-pictures", h.join("Pictures")),
            ("Music", "folder-music", h.join("Music")),
            ("Videos", "folder-videos", h.join("Videos")),
            ("Trash", "user-trash", trash_files_dir()),
            ("File System", "drive-harddisk", PathBuf::from("/")),
        ];
        for (label, icon, path) in places {
            let btn = gtk::Button::new();
            btn.set_relief(gtk::ReliefStyle::None);
            btn.style_context().add_class("mua-icon-btn");
            let hb = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            hb.pack_start(&load_icon_widget(icon, 16), false, false, 0);
            let l = gtk::Label::new(Some(label));
            l.set_xalign(0.0);
            hb.pack_start(&l, true, true, 0);
            btn.add(&hb);
            let st = state.clone();
            btn.connect_clicked(move |_| {
                if !path.exists() {
                    let _ = fs::create_dir_all(&path);
                }
                st.navigate(path.clone(), true);
            });
            places_box.pack_start(&btn, false, false, 0);
        }

        // Wire toolbar signals
        {
            let st = state.clone();
            btn_back.connect_clicked(move |_| st.go_back());
        }
        {
            let st = state.clone();
            btn_fwd.connect_clicked(move |_| st.go_forward());
        }
        {
            let st = state.clone();
            btn_up.connect_clicked(move |_| st.go_up());
        }
        {
            let st = state.clone();
            btn_refresh.connect_clicked(move |_| st.reload());
        }
        {
            let st = state.clone();
            path_entry.connect_activate(move |e| {
                let target = expand_tilde(&e.text());
                st.navigate(target, true);
            });
        }
        {
            let st = state.clone();
            btn_new_folder.connect_clicked(move |_| st.create_new_folder());
        }
        {
            let st = state.clone();
            btn_hidden.connect_toggled(move |b| {
                st.show_hidden.set(b.is_active());
                st.reload();
            });
        }
        {
            let st = state.clone();
            btn_view_mode.connect_clicked(move |_| st.toggle_view_mode());
        }

        // TreeView double-click & right-click
        {
            let st = state.clone();
            tree_view.connect_row_activated(move |tv, path, _| {
                if let Some(model) = tv.model() {
                    if let Some(iter) = model.iter(path) {
                        if let Ok(p) = model.value(&iter, 5).get::<String>() {
                            st.open_path(Path::new(&p));
                        }
                    }
                }
            });
        }
        {
            let st = state.clone();
            tree_view.connect_button_press_event(move |tv, ev| {
                if ev.button() == 3 {
                    let (x, y) = ev.position();
                    let target = tv
                        .path_at_pos(x as i32, y as i32)
                        .and_then(|(tp, _, _, _)| tp)
                        .and_then(|tp| {
                            tv.selection().select_path(&tp);
                            tv.model()
                                .and_then(|m| m.iter(&tp).map(|it| (m, it)))
                                .and_then(|(m, it)| m.value(&it, 5).get::<String>().ok())
                                .map(PathBuf::from)
                        });
                    st.popup_context_menu(target, Some(ev));
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }

        // Global Menu & Alt HUD: _File, _Edit, _View, _Go, _Help
        {
            let st1 = state.clone();
            let st2 = state.clone();
            let st3 = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_File",
                vec![
                    MuaMenuItem::action("_New Folder…", "new-folder", Some("<Ctrl><Shift>n"), move || {
                        st1.create_new_folder();
                    }),
                    MuaMenuItem::action("Open _Terminal Here", "open-terminal", Some("<Ctrl><Alt>t"), move || {
                        let d = st2.cwd.borrow().clone();
                        spawn_terminal_in(&d);
                    }),
                    MuaMenuItem::action("_Properties", "properties", Some("<Alt>Return"), move || {
                        let p = st3
                            .current_selection()
                            .unwrap_or_else(|| st3.cwd.borrow().clone());
                        st3.show_properties(&p);
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Ctrl>q"), move || w_q.close()),
                ],
            );

            let st_cp = state.clone();
            let st_ct = state.clone();
            let st_ps = state.clone();
            let st_rn = state.clone();
            let st_tr = state.clone();
            win.add_menu(
                gtk_app,
                "_Edit",
                vec![
                    MuaMenuItem::action("_Copy", "copy", Some("<Ctrl>c"), move || {
                        if let Some(p) = st_cp.current_selection() {
                            st_cp.copy_item(p, ClipMode::Copy);
                        }
                    }),
                    MuaMenuItem::action("Cu_t", "cut", Some("<Ctrl>x"), move || {
                        if let Some(p) = st_ct.current_selection() {
                            st_ct.copy_item(p, ClipMode::Cut);
                        }
                    }),
                    MuaMenuItem::action("_Paste", "paste", Some("<Ctrl>v"), move || {
                        st_ps.paste_into_cwd();
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Rename…", "rename", Some("F2"), move || {
                        if let Some(p) = st_rn.current_selection() {
                            st_rn.rename_item(p);
                        }
                    }),
                    MuaMenuItem::action("Move to _Trash", "trash", Some("Delete"), move || {
                        if let Some(p) = st_tr.current_selection() {
                            st_tr.trash_item(p);
                        }
                    }),
                ],
            );

            let st_hd = state.clone();
            let st_vm = state.clone();
            let st_rf = state.clone();
            win.add_menu(
                gtk_app,
                "_View",
                vec![
                    MuaMenuItem::action("Show _Hidden Files", "toggle-hidden", Some("<Ctrl>h"), move || {
                        let next = !st_hd.btn_hidden.is_active();
                        st_hd.btn_hidden.set_active(next);
                    }),
                    MuaMenuItem::action("Toggle _List / Grid View", "toggle-view", Some("<Ctrl>2"), move || {
                        st_vm.toggle_view_mode();
                    }),
                    MuaMenuItem::action("_Refresh", "refresh", Some("F5"), move || {
                        st_rf.reload();
                    }),
                ],
            );

            let st_b = state.clone();
            let st_f = state.clone();
            let st_u = state.clone();
            let st_h = state.clone();
            let st_t = state.clone();
            let st_r = state.clone();
            win.add_menu(
                gtk_app,
                "_Go",
                vec![
                    MuaMenuItem::action("_Back", "go-back", Some("<Alt>Left"), move || st_b.go_back()),
                    MuaMenuItem::action("_Forward", "go-forward", Some("<Alt>Right"), move || st_f.go_forward()),
                    MuaMenuItem::action("_Up", "go-up", Some("<Alt>Up"), move || st_u.go_up()),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Home", "go-home", Some("<Alt>Home"), move || st_h.navigate(home_dir(), true)),
                    MuaMenuItem::action("_Trash", "go-trash", None, move || st_t.navigate(trash_files_dir(), true)),
                    MuaMenuItem::action("File _System (/)", "go-root", None, move || st_r.navigate(PathBuf::from("/"), true)),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Files", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Files (Unity 7.8 Rust MUA)",
                        "Native Rust Modern Unity File Manager with live Chameleon glass, Places & mounted drives, List/Grid views, ISO mounting, and full context actions.",
                    );
                })],
            );
        }

        win.show_all();
        state.navigate(initial_dir.clone(), false);
    });

    app.app.run_with_args::<&str>(&[])
}
