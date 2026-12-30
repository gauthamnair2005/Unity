//! Archive Manager (`unity-archiver`) — Native Rust Modern Unity App (MUA)
//! Inspect, extract, test, and create `.zip`, `.tar.*`, and `.7z` archives with Chameleon glass.

use mua_sdk::prelude::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone)]
struct ArchiveEntry {
    path: String,
    size: u64,
    is_dir: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ArchiveKind {
    Zip,
    Tar,
    SevenZ,
    Unknown,
}

fn detect_kind(path: &Path) -> ArchiveKind {
    let lower = path.to_string_lossy().to_lowercase();
    if lower.ends_with(".zip") || lower.ends_with(".jar") || lower.ends_with(".apk") {
        ArchiveKind::Zip
    } else if lower.ends_with(".7z") {
        ArchiveKind::SevenZ
    } else if lower.ends_with(".tar")
        || lower.ends_with(".tar.gz")
        || lower.ends_with(".tgz")
        || lower.ends_with(".tar.bz2")
        || lower.ends_with(".tbz2")
        || lower.ends_with(".tar.xz")
        || lower.ends_with(".txz")
        || lower.ends_with(".tar.zst")
    {
        ArchiveKind::Tar
    } else {
        ArchiveKind::Unknown
    }
}

fn seven_z_bin() -> &'static str {
    for bin in ["7z", "7zz", "7za"] {
        if cmd_output("which", &[bin]).is_some() {
            return bin;
        }
    }
    "7z"
}

fn list_archive(path: &Path) -> Result<Vec<ArchiveEntry>, String> {
    let p_str = path.to_string_lossy().to_string();
    match detect_kind(path) {
        ArchiveKind::Zip => {
            let out = cmd_output("unzip", &["-l", &p_str])
                .ok_or_else(|| "Failed to list zip archive (is `unzip` installed?)".to_string())?;
            let mut entries = Vec::new();
            let mut in_body = false;
            for line in out.lines() {
                let trim = line.trim();
                if trim.starts_with("----") {
                    in_body = !in_body;
                    continue;
                }
                if !in_body {
                    continue;
                }
                let parts: Vec<&str> = trim.splitn(4, char::is_whitespace).collect();
                // unzip -l lines: "<len>  <date> <time>   <name>"
                let toks: Vec<&str> = trim.split_whitespace().collect();
                if toks.len() >= 4 {
                    let size = toks[0].parse::<u64>().unwrap_or(0);
                    // Recover name preserving spaces after date & time
                    let name = if let Some(pos) = line.find(toks[2]) {
                        line[pos + toks[2].len()..].trim_start().to_string()
                    } else {
                        toks[3..].join(" ")
                    };
                    if !name.is_empty() {
                        let is_dir = name.ends_with('/');
                        entries.push(ArchiveEntry { path: name, size, is_dir });
                    }
                } else {
                    let _ = parts;
                }
            }
            Ok(entries)
        }
        ArchiveKind::Tar => {
            if let Some(out) = cmd_output("tar", &["-tvf", &p_str]) {
                let mut entries = Vec::new();
                for line in out.lines() {
                    let toks: Vec<&str> = line.split_whitespace().collect();
                    if toks.len() >= 6 {
                        let is_dir = toks[0].starts_with('d');
                        let size = toks[2].parse::<u64>().unwrap_or(0);
                        let name = toks[5..].join(" ");
                        entries.push(ArchiveEntry { path: name, size, is_dir });
                    }
                }
                if !entries.is_empty() {
                    return Ok(entries);
                }
            }
            let out = cmd_output("tar", &["-tf", &p_str])
                .ok_or_else(|| "Failed to list tar archive".to_string())?;
            Ok(out
                .lines()
                .filter(|l| !l.trim().is_empty())
                .map(|l| ArchiveEntry {
                    path: l.to_string(),
                    size: 0,
                    is_dir: l.ends_with('/'),
                })
                .collect())
        }
        ArchiveKind::SevenZ => {
            let bin = seven_z_bin();
            let out = cmd_output(bin, &["l", &p_str])
                .ok_or_else(|| "Failed to list 7z archive (is `p7zip`/`7z` installed?)".to_string())?;
            let mut entries = Vec::new();
            let mut in_body = false;
            for line in out.lines() {
                let trim = line.trim();
                if trim.starts_with("----") {
                    in_body = !in_body;
                    continue;
                }
                if !in_body || trim.is_empty() {
                    continue;
                }
                let toks: Vec<&str> = trim.split_whitespace().collect();
                if toks.len() >= 6 {
                    let is_dir = toks[2].starts_with('D');
                    let size = toks[3].parse::<u64>().unwrap_or(0);
                    let name = toks[5..].join(" ");
                    entries.push(ArchiveEntry { path: name, size, is_dir });
                }
            }
            Ok(entries)
        }
        ArchiveKind::Unknown => Err("Unsupported archive format".into()),
    }
}

fn extract_archive(archive: &Path, dest: &Path) -> Result<String, String> {
    let _ = std::fs::create_dir_all(dest);
    let a = archive.to_string_lossy().to_string();
    let d = dest.to_string_lossy().to_string();
    let out = match detect_kind(archive) {
        ArchiveKind::Zip => Command::new("unzip").args(["-o", &a, "-d", &d]).output(),
        ArchiveKind::Tar => Command::new("tar").args(["-xf", &a, "-C", &d]).output(),
        ArchiveKind::SevenZ => Command::new(seven_z_bin())
            .args(["x", "-y", &format!("-o{d}"), &a])
            .output(),
        ArchiveKind::Unknown => return Err("Unsupported archive format".into()),
    };
    match out {
        Ok(o) if o.status.success() => Ok(format!("Extracted to {}", dest.display())),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(format!("Extraction failed: {e}")),
    }
}

fn test_archive(archive: &Path) -> Result<String, String> {
    let a = archive.to_string_lossy().to_string();
    let out = match detect_kind(archive) {
        ArchiveKind::Zip => Command::new("unzip").args(["-t", &a]).output(),
        ArchiveKind::Tar => Command::new("tar").args(["-tf", &a]).output(),
        ArchiveKind::SevenZ => Command::new(seven_z_bin()).args(["t", &a]).output(),
        ArchiveKind::Unknown => return Err("Unsupported archive format".into()),
    };
    match out {
        Ok(o) if o.status.success() => Ok("Archive integrity check passed (OK)".into()),
        Ok(o) => Err(format!(
            "Integrity check failed: {}",
            String::from_utf8_lossy(&o.stderr).trim()
        )),
        Err(e) => Err(format!("Test failed: {e}")),
    }
}

fn create_archive(dest: &Path, fmt: &str, sources: &[PathBuf]) -> Result<PathBuf, String> {
    if sources.is_empty() {
        return Err("Add at least one file or folder".into());
    }
    let d_str = dest.to_string_lossy().to_string();
    let src_strs: Vec<String> = sources
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    let out = match fmt {
        "zip" => Command::new("zip").arg("-r").arg(&d_str).args(&src_strs).output(),
        "tar.gz" => Command::new("tar").arg("-czf").arg(&d_str).args(&src_strs).output(),
        "tar.xz" => Command::new("tar").arg("-cJf").arg(&d_str).args(&src_strs).output(),
        "7z" => Command::new(seven_z_bin()).arg("a").arg(&d_str).args(&src_strs).output(),
        _ => return Err(format!("Unknown archive format: {fmt}")),
    };
    match out {
        Ok(o) if o.status.success() => Ok(dest.to_path_buf()),
        Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
        Err(e) => Err(format!("Archive creation failed: {e}")),
    }
}

struct ArchiverState {
    win: Rc<MuaWindow>,
    lens_bar: MuaLensBar,
    current_archive: RefCell<Option<PathBuf>>,
    entries: RefCell<Vec<ArchiveEntry>>,
    filter: RefCell<String>,

    archive_lbl: gtk::Label,
    summary_lbl: gtk::Label,
    listbox: gtk::ListBox,
    status_lbl: gtk::Label,

    // Create page
    create_sources: RefCell<Vec<PathBuf>>,
    create_listbox: gtk::ListBox,
    create_name: gtk::Entry,
    create_fmt: gtk::ComboBoxText,
    create_dest_dir: RefCell<PathBuf>,
    create_dir_lbl: gtk::Label,
}

impl ArchiverState {
    fn open_path(self: &Rc<Self>, path: PathBuf) {
        self.archive_lbl.set_markup(&format!(
            "<b>{}</b>",
            glib::markup_escape_text(&path.display().to_string())
        ));
        self.status_lbl.set_text("Reading archive contents…");
        *self.current_archive.borrow_mut() = Some(path.clone());
        self.lens_bar.select("browse");

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(list_archive(&path));
        });

        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(50), move || {
            let Some(st) = st_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match rx.try_recv() {
                Ok(Ok(list)) => {
                    *st.entries.borrow_mut() = list;
                    st.rebuild_entries();
                    st.status_lbl.set_text("Archive loaded");
                    glib::ControlFlow::Break
                }
                Ok(Err(e)) => {
                    st.entries.borrow_mut().clear();
                    st.rebuild_entries();
                    st.status_lbl.set_text(&e);
                    st.win.show_toast(&e, 3000);
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    fn rebuild_entries(&self) {
        for ch in self.listbox.children() {
            self.listbox.remove(&ch);
        }
        let q = self.filter.borrow().trim().to_lowercase();
        let entries = self.entries.borrow();
        let mut shown = 0usize;
        let mut total_bytes = 0u64;

        for e in entries.iter() {
            if !q.is_empty() && !e.path.to_lowercase().contains(&q) {
                continue;
            }
            shown += 1;
            total_bytes = total_bytes.saturating_add(e.size);
            if shown > 500 {
                continue;
            }

            let row = gtk::ListBoxRow::new();
            let hb = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            hb.set_border_width(4);
            let ic = load_icon_widget(
                if e.is_dir { "folder-symbolic" } else { "text-x-generic-symbolic" },
                16,
            );
            hb.pack_start(&ic, false, false, 0);

            let p_lbl = gtk::Label::new(Some(&e.path));
            p_lbl.set_xalign(0.0);
            p_lbl.set_ellipsize(pango::EllipsizeMode::Middle);
            hb.pack_start(&p_lbl, true, true, 0);

            if !e.is_dir && e.size > 0 {
                let s_lbl = gtk::Label::new(Some(&format_bytes(e.size)));
                s_lbl.style_context().add_class("mua-dim");
                hb.pack_end(&s_lbl, false, false, 0);
            }
            row.add(&hb);
            self.listbox.add(&row);
        }

        if shown == 0 {
            let empty = gtk::Label::new(Some(if self.current_archive.borrow().is_some() {
                "No matching items"
            } else {
                "Open an archive (.zip, .tar.gz, .tar.xz, .7z) to inspect or extract"
            }));
            empty.style_context().add_class("mua-dim");
            self.listbox.add(&empty);
        }
        self.summary_lbl
            .set_text(&format!("{shown} items  •  {} uncompressed", format_bytes(total_bytes)));
        self.listbox.show_all();
    }

    fn open_dialog(self: &Rc<Self>) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Open Archive"),
            Some(&self.win.window),
            gtk::FileChooserAction::Open,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Open", gtk::ResponseType::Accept),
            ],
        );
        let flt = gtk::FileFilter::new();
        flt.set_name(Some("Archives (*.zip, *.tar.*, *.7z)"));
        for pat in ["*.zip", "*.tar", "*.tar.gz", "*.tgz", "*.tar.bz2", "*.tar.xz", "*.tar.zst", "*.7z"] {
            flt.add_pattern(pat);
        }
        dlg.add_filter(flt);
        let all = gtk::FileFilter::new();
        all.set_name(Some("All Files"));
        all.add_pattern("*");
        dlg.add_filter(all);

        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(p) = dlg.filename() {
                self.open_path(p);
            }
        }
        dlg.close();
    }

    fn extract_to_dir(self: &Rc<Self>, dest: PathBuf) {
        let Some(arch) = self.current_archive.borrow().clone() else {
            self.win.show_toast("Open an archive first", 1800);
            return;
        };
        self.status_lbl
            .set_text(&format!("Extracting to {}…", dest.display()));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(extract_archive(&arch, &dest));
        });
        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(60), move || {
            let Some(st) = st_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match rx.try_recv() {
                Ok(Ok(msg)) => {
                    st.status_lbl.set_text(&msg);
                    st.win.show_toast(&msg, 2800);
                    glib::ControlFlow::Break
                }
                Ok(Err(e)) => {
                    st.status_lbl.set_text(&e);
                    st.win.show_toast(&e, 3200);
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    fn extract_here(self: &Rc<Self>) {
        let Some(arch) = self.current_archive.borrow().clone() else {
            self.win.show_toast("Open an archive first", 1800);
            return;
        };
        let parent = arch.parent().map(Path::to_path_buf).unwrap_or_else(home_dir);
        self.extract_to_dir(parent);
    }

    fn extract_to_dialog(self: &Rc<Self>) {
        if self.current_archive.borrow().is_none() {
            self.win.show_toast("Open an archive first", 1800);
            return;
        }
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Extract Archive To Folder"),
            Some(&self.win.window),
            gtk::FileChooserAction::SelectFolder,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Extract Here", gtk::ResponseType::Accept),
            ],
        );
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(dir) = dlg.filename() {
                dlg.close();
                self.extract_to_dir(dir);
                return;
            }
        }
        dlg.close();
    }

    fn test_current(self: &Rc<Self>) {
        let Some(arch) = self.current_archive.borrow().clone() else {
            self.win.show_toast("Open an archive first", 1800);
            return;
        };
        self.status_lbl.set_text("Testing archive integrity…");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(test_archive(&arch));
        });
        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(60), move || {
            let Some(st) = st_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match rx.try_recv() {
                Ok(Ok(msg)) => {
                    st.status_lbl.set_text(&msg);
                    st.win.show_toast(&msg, 2600);
                    glib::ControlFlow::Break
                }
                Ok(Err(e)) => {
                    st.status_lbl.set_text(&e);
                    st.win.show_toast(&e, 3200);
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    // --- Create Archive helpers ---

    fn rebuild_create_list(&self) {
        for ch in self.create_listbox.children() {
            self.create_listbox.remove(&ch);
        }
        let srcs = self.create_sources.borrow();
        if srcs.is_empty() {
            let l = gtk::Label::new(Some("No files or folders added yet"));
            l.style_context().add_class("mua-dim");
            self.create_listbox.add(&l);
        } else {
            for p in srcs.iter() {
                let row = gtk::ListBoxRow::new();
                let lbl = gtk::Label::new(Some(&p.display().to_string()));
                lbl.set_xalign(0.0);
                lbl.set_ellipsize(pango::EllipsizeMode::Start);
                row.add(&lbl);
                self.create_listbox.add(&row);
            }
        }
        self.create_listbox.show_all();
    }

    fn add_create_items(&self, folders: bool) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some(if folders { "Add Folders" } else { "Add Files" }),
            Some(&self.win.window),
            if folders {
                gtk::FileChooserAction::SelectFolder
            } else {
                gtk::FileChooserAction::Open
            },
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Add", gtk::ResponseType::Accept),
            ],
        );
        dlg.set_select_multiple(true);
        if dlg.run() == gtk::ResponseType::Accept {
            let mut list = self.create_sources.borrow_mut();
            for p in dlg.filenames() {
                if !list.contains(&p) {
                    list.push(p);
                }
            }
        }
        dlg.close();
        self.rebuild_create_list();
    }

    fn choose_create_dest(&self) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Choose Output Directory"),
            Some(&self.win.window),
            gtk::FileChooserAction::SelectFolder,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Select", gtk::ResponseType::Accept),
            ],
        );
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(d) = dlg.filename() {
                self.create_dir_lbl.set_text(&d.display().to_string());
                *self.create_dest_dir.borrow_mut() = d;
            }
        }
        dlg.close();
    }

    fn run_create(self: &Rc<Self>) {
        let sources = self.create_sources.borrow().clone();
        if sources.is_empty() {
            self.win.show_toast("Add files or folders to archive first", 2000);
            return;
        }
        let fmt = self
            .create_fmt
            .active_id()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "zip".to_string());
        let base_name = self.create_name.text().trim().to_string();
        let clean = if base_name.is_empty() {
            "archive".to_string()
        } else {
            base_name
        };
        let suffix = format!(".{fmt}");
        let fname = if clean.ends_with(&suffix) {
            clean
        } else {
            format!("{clean}{suffix}")
        };
        let dest = self.create_dest_dir.borrow().join(fname);
        self.status_lbl
            .set_text(&format!("Creating {}…", dest.display()));

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(create_archive(&dest, &fmt, &sources));
        });

        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(60), move || {
            let Some(st) = st_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match rx.try_recv() {
                Ok(Ok(path)) => {
                    st.win
                        .show_toast(&format!("Created {}", path.display()), 2600);
                    st.open_path(path);
                    glib::ControlFlow::Break
                }
                Ok(Err(e)) => {
                    st.status_lbl.set_text(&e);
                    st.win.show_toast(&e, 3200);
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }
}

fn main() -> glib::ExitCode {
    let initial_arg = std::env::args().nth(1).map(PathBuf::from);

    let mua_app = MuaApplication::new("org.unity78.Archiver");
    mua_app.app.set_flags(gio::ApplicationFlags::NON_UNIQUE);
    mua_app.app.connect_activate(move |gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Archive Manager", 820, 560, 10.0));
        win.set_icon_name("unity-archiver");

        let b_open_hdr = gtk::Button::with_label("Open Archive");
        b_open_hdr.style_context().add_class("mua-btn");
        win.header_right.pack_end(&b_open_hdr, false, false, 0);

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        win.content_area.pack_start(&stack, true, true, 0);

        // --- Page 1: Browse & Extract ---
        let br_vb = gtk::Box::new(gtk::Orientation::Vertical, 10);
        br_vb.set_border_width(14);

        let top_card = MuaGlassCard::new(8);
        let archive_lbl = gtk::Label::new(Some("No archive open"));
        archive_lbl.set_xalign(0.0);
        archive_lbl.set_ellipsize(pango::EllipsizeMode::Middle);
        top_card.widget.pack_start(&archive_lbl, false, false, 0);

        let act_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_ext_here = gtk::Button::with_label("Extract Here");
        b_ext_here.style_context().add_class("mua-btn");
        b_ext_here.style_context().add_class("mua-btn-accent");
        let b_ext_to = gtk::Button::with_label("Extract To…");
        b_ext_to.style_context().add_class("mua-btn");
        let b_test = gtk::Button::with_label("Test Integrity");
        b_test.style_context().add_class("mua-btn");
        act_row.pack_start(&b_ext_here, false, false, 0);
        act_row.pack_start(&b_ext_to, false, false, 0);
        act_row.pack_start(&b_test, false, false, 0);
        top_card.widget.pack_start(&act_row, false, false, 0);
        br_vb.pack_start(&top_card.widget, false, false, 0);

        let list_card = MuaGlassCard::new(8);
        let search_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
        list_card.widget.pack_start(&search_slot, false, false, 0);

        let sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        sw.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        let listbox = gtk::ListBox::new();
        listbox.set_selection_mode(gtk::SelectionMode::None);
        sw.add(&listbox);
        list_card.widget.pack_start(&sw, true, true, 0);

        let summary_lbl = gtk::Label::new(Some("0 items"));
        summary_lbl.set_xalign(0.0);
        summary_lbl.style_context().add_class("mua-dim");
        list_card.widget.pack_start(&summary_lbl, false, false, 0);
        br_vb.pack_start(&list_card.widget, true, true, 0);

        let status_lbl = gtk::Label::new(Some("Ready"));
        status_lbl.set_xalign(0.0);
        status_lbl.style_context().add_class("mua-dim");
        br_vb.pack_start(&status_lbl, false, false, 0);
        stack.add_named(&br_vb, "browse");

        // --- Page 2: Create Archive ---
        let cr_vb = gtk::Box::new(gtk::Orientation::Vertical, 12);
        cr_vb.set_border_width(14);
        let cr_card = MuaGlassCard::new(10);
        cr_card.widget.pack_start(
            &mua_section_header("Create New Archive", Some("package-x-generic-symbolic")),
            false,
            false,
            0,
        );

        let name_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let create_name = gtk::Entry::new();
        create_name.set_text("backup");
        create_name.set_placeholder_text(Some("Archive name"));
        let create_fmt = gtk::ComboBoxText::new();
        create_fmt.append(Some("zip"), ".zip");
        create_fmt.append(Some("tar.gz"), ".tar.gz");
        create_fmt.append(Some("tar.xz"), ".tar.xz");
        create_fmt.append(Some("7z"), ".7z");
        create_fmt.set_active_id(Some("zip"));
        name_row.pack_start(&create_name, true, true, 0);
        name_row.pack_end(&create_fmt, false, false, 0);
        cr_card.widget.pack_start(&name_row, false, false, 0);

        let dest_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let default_dest = home_dir();
        let create_dir_lbl = gtk::Label::new(Some(&default_dest.display().to_string()));
        create_dir_lbl.set_xalign(0.0);
        create_dir_lbl.style_context().add_class("mua-dim");
        create_dir_lbl.set_ellipsize(pango::EllipsizeMode::Middle);
        let b_dest = gtk::Button::with_label("Output Folder…");
        b_dest.style_context().add_class("mua-btn");
        dest_row.pack_start(&create_dir_lbl, true, true, 0);
        dest_row.pack_end(&b_dest, false, false, 0);
        cr_card.widget.pack_start(&dest_row, false, false, 0);

        let pick_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_add_files = gtk::Button::with_label("+ Add Files");
        b_add_files.style_context().add_class("mua-btn");
        let b_add_dirs = gtk::Button::with_label("+ Add Folders");
        b_add_dirs.style_context().add_class("mua-btn");
        let b_clr_srcs = gtk::Button::with_label("Clear List");
        b_clr_srcs.style_context().add_class("mua-btn");
        pick_row.pack_start(&b_add_files, false, false, 0);
        pick_row.pack_start(&b_add_dirs, false, false, 0);
        pick_row.pack_end(&b_clr_srcs, false, false, 0);
        cr_card.widget.pack_start(&pick_row, false, false, 0);

        let cr_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        let create_listbox = gtk::ListBox::new();
        cr_sw.add(&create_listbox);
        cr_card.widget.pack_start(&cr_sw, true, true, 0);

        let b_build = gtk::Button::with_label("Create Archive");
        b_build.style_context().add_class("mua-btn");
        b_build.style_context().add_class("mua-btn-accent");
        cr_card.widget.pack_end(&b_build, false, false, 0);
        cr_vb.pack_start(&cr_card.widget, true, true, 0);
        stack.add_named(&cr_vb, "create");

        let st_stack = stack.clone();
        let lens_bar = MuaLensBar::new(
            &[
                ("browse", "Browse & Extract", "package-x-generic-symbolic"),
                ("create", "Create Archive", "list-add-symbolic"),
            ],
            move |lid| st_stack.set_visible_child_name(lid),
        );
        win.set_lens_bar(&lens_bar);

        let state = Rc::new(ArchiverState {
            win: win.clone(),
            lens_bar: lens_bar.clone(),
            current_archive: RefCell::new(None),
            entries: RefCell::new(Vec::new()),
            filter: RefCell::new(String::new()),
            archive_lbl,
            summary_lbl,
            listbox,
            status_lbl,
            create_sources: RefCell::new(Vec::new()),
            create_listbox,
            create_name,
            create_fmt,
            create_dest_dir: RefCell::new(default_dest),
            create_dir_lbl,
        });

        {
            let st = state.clone();
            let sb = mua_search_bar("Filter archive entries…", move |q| {
                *st.filter.borrow_mut() = q;
                st.rebuild_entries();
            });
            search_slot.pack_start(&sb, false, false, 0);
        }

        {
            let st = state.clone();
            b_open_hdr.connect_clicked(move |_| st.open_dialog());
        }
        {
            let st = state.clone();
            b_ext_here.connect_clicked(move |_| st.extract_here());
        }
        {
            let st = state.clone();
            b_ext_to.connect_clicked(move |_| st.extract_to_dialog());
        }
        {
            let st = state.clone();
            b_test.connect_clicked(move |_| st.test_current());
        }
        {
            let st = state.clone();
            b_add_files.connect_clicked(move |_| st.add_create_items(false));
        }
        {
            let st = state.clone();
            b_add_dirs.connect_clicked(move |_| st.add_create_items(true));
        }
        {
            let st = state.clone();
            b_clr_srcs.connect_clicked(move |_| {
                st.create_sources.borrow_mut().clear();
                st.rebuild_create_list();
            });
        }
        {
            let st = state.clone();
            b_dest.connect_clicked(move |_| st.choose_create_dest());
        }
        {
            let st = state.clone();
            b_build.connect_clicked(move |_| st.run_create());
        }

        // Global Menu
        {
            let st_op = state.clone();
            let lb_cr = lens_bar.clone();
            let st_eh = state.clone();
            let st_et = state.clone();
            let st_ts = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Archive",
                vec![
                    MuaMenuItem::action("_Open Archive…", "open", Some("<Control>o"), move || st_op.open_dialog()),
                    MuaMenuItem::action("_Create Archive", "create", Some("<Control>n"), move || lb_cr.select("create")),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("Extract _Here", "extract-here", Some("<Control>e"), move || st_eh.extract_here()),
                    MuaMenuItem::action("Extract _To…", "extract-to", Some("<Control><Shift>e"), move || st_et.extract_to_dialog()),
                    MuaMenuItem::action("Test _Integrity", "test", None, move || st_ts.test_current()),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Archive Manager", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Archive Manager 7.8.1 (Rust MUA)",
                        "Inspect, extract, test, and create .zip, .tar.*, and .7z archives with Chameleon glass.",
                    );
                })],
            );
        }

        lens_bar.select("browse");
        state.rebuild_entries();
        state.rebuild_create_list();
        if let Some(ref p) = initial_arg {
            if p.is_file() {
                state.open_path(p.clone());
            }
        }
        win.show_all();
    });

    mua_app.app.run_with_args(&["unity-archiver"])
}
