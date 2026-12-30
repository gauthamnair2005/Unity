//! Software (`unity-software`) — Native Rust Modern Unity App (MUA)
//! Full Software Center (`Explore`, `Installed`, `Updates`) supporting APT (`apt-cache`,
//! `dpkg-query`, `apt`, `pkexec apt-get`), Snap, and Flatpak with category pills,
//! package details view, and live streaming progress log.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone, PartialEq, Eq)]
enum PkgSource {
    Apt,
    Snap,
    Flatpak,
}

impl PkgSource {
    fn badge(&self) -> &'static str {
        match self {
            PkgSource::Apt => "APT",
            PkgSource::Snap => "Snap",
            PkgSource::Flatpak => "Flatpak",
        }
    }
}

#[derive(Clone)]
struct PkgItem {
    name: String,
    summary: String,
    version: String,
    source: PkgSource,
    installed: bool,
}

const CATEGORIES: &[(&str, &[&str])] = &[
    (
        "All",
        &[
            "firefox",
            "vlc",
            "gimp",
            "inkscape",
            "libreoffice",
            "blender",
            "audacity",
            "git",
            "htop",
            "neofetch",
            "curl",
            "tmux",
            "obs-studio",
            "kdenlive",
            "gparted",
            "synaptic",
        ],
    ),
    (
        "Productivity",
        &[
            "libreoffice",
            "thunderbird",
            "evince",
            "okular",
            "calibre",
            "keepassxc",
            "nextcloud-desktop",
            "obsidian",
        ],
    ),
    (
        "Graphics",
        &[
            "gimp",
            "inkscape",
            "blender",
            "krita",
            "darktable",
            "digikam",
            "shotwell",
            "imagemagick",
        ],
    ),
    (
        "Development",
        &[
            "git",
            "build-essential",
            "cmake",
            "python3",
            "rustc",
            "nodejs",
            "gdb",
            "valgrind",
            "tmux",
            "vim",
            "neovim",
            "meld",
        ],
    ),
    (
        "Internet",
        &[
            "firefox",
            "chromium-browser",
            "transmission-gtk",
            "filezilla",
            "remmina",
            "wireshark",
            "curl",
            "wget",
        ],
    ),
    (
        "Games",
        &[
            "steam-installer",
            "lutris",
            "supertuxkart",
            "0ad",
            "wesnoth",
            "minetest",
            "aisleriot",
            "gnome-chess",
        ],
    ),
    (
        "Utilities",
        &[
            "htop",
            "btop",
            "gparted",
            "baobab",
            "vlc",
            "audacity",
            "timeshift",
            "flameshot",
            "p7zip-full",
            "ripgrep",
        ],
    ),
];

fn run_bg<T: Send + 'static, F: FnOnce() -> T + Send + 'static, C: Fn(T) + 'static>(
    work: F,
    on_done: C,
) {
    let (tx, rx) = mpsc::channel::<T>();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    glib::timeout_add_local(Duration::from_millis(40), move || match rx.try_recv() {
        Ok(res) => {
            on_done(res);
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}

fn query_installed_packages() -> (Vec<PkgItem>, HashSet<String>) {
    let mut items = Vec::new();
    let mut installed_apt = HashSet::new();

    if let Some(raw) = cmd_output(
        "dpkg-query",
        &["-W", "-f=${Package}\t${Version}\t${binary:Summary}\n"],
    ) {
        for line in raw.lines() {
            let parts: Vec<&str> = line.splitn(3, '\t').collect();
            if parts.len() >= 2 {
                let name = parts[0].trim().to_string();
                installed_apt.insert(name.clone());
                items.push(PkgItem {
                    name,
                    version: parts[1].trim().to_string(),
                    summary: parts.get(2).copied().unwrap_or("").trim().to_string(),
                    source: PkgSource::Apt,
                    installed: true,
                });
            }
        }
    }

    if let Some(raw) = cmd_output("snap", &["list"]) {
        for line in raw.lines().skip(1) {
            let p: Vec<&str> = line.split_whitespace().collect();
            if p.len() >= 2 {
                items.push(PkgItem {
                    name: p[0].to_string(),
                    version: p[1].to_string(),
                    summary: format!("Snap package (publisher: {})", p.get(4).copied().unwrap_or("—")),
                    source: PkgSource::Snap,
                    installed: true,
                });
            }
        }
    }

    if let Some(raw) = cmd_output(
        "flatpak",
        &["list", "--app", "--columns=application,name,version"],
    ) {
        for line in raw.lines() {
            let p: Vec<&str> = line.split('\t').collect();
            if !p.is_empty() && !p[0].trim().is_empty() {
                items.push(PkgItem {
                    name: p[0].trim().to_string(),
                    summary: p.get(1).copied().unwrap_or("Flatpak Application").trim().to_string(),
                    version: p.get(2).copied().unwrap_or("").trim().to_string(),
                    source: PkgSource::Flatpak,
                    installed: true,
                });
            }
        }
    }

    items.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    (items, installed_apt)
}

fn search_explore_packages(
    query: &str,
    category: &str,
    installed_set: &HashSet<String>,
) -> Vec<PkgItem> {
    let mut results = Vec::new();
    let trimmed = query.trim();

    if !trimmed.is_empty() {
        if let Some(raw) = cmd_output("apt-cache", &["search", trimmed]) {
            for line in raw.lines().take(80) {
                if let Some((name, desc)) = line.split_once(" - ") {
                    let n = name.trim().to_string();
                    results.push(PkgItem {
                        installed: installed_set.contains(&n),
                        name: n,
                        summary: desc.trim().to_string(),
                        version: String::new(),
                        source: PkgSource::Apt,
                    });
                }
            }
        }
        return results;
    }

    // Curated category lookup via apt-cache search / show
    let seeds = CATEGORIES
        .iter()
        .find(|(c, _)| *c == category)
        .map(|(_, s)| *s)
        .unwrap_or(CATEGORIES[0].1);

    for &pkg in seeds {
        let mut summary = String::new();
        let mut version = String::new();
        if let Some(info) = cmd_output("apt-cache", &["show", pkg]) {
            for line in info.lines() {
                if version.is_empty() {
                    if let Some(v) = line.strip_prefix("Version:") {
                        version = v.trim().to_string();
                    }
                }
                if summary.is_empty() {
                    if let Some(d) = line.strip_prefix("Description-en:") {
                        summary = d.trim().to_string();
                    } else if let Some(d) = line.strip_prefix("Description:") {
                        summary = d.trim().to_string();
                    }
                }
                if !version.is_empty() && !summary.is_empty() {
                    break;
                }
            }
        }
        if !summary.is_empty() || installed_set.contains(pkg) {
            results.push(PkgItem {
                name: pkg.to_string(),
                summary: if summary.is_empty() {
                    format!("{category} package")
                } else {
                    summary
                },
                version,
                source: PkgSource::Apt,
                installed: installed_set.contains(pkg),
            });
        }
    }
    results
}

fn query_upgradable_packages() -> Vec<PkgItem> {
    let mut list = Vec::new();
    if let Some(raw) = cmd_output("apt", &["list", "--upgradable"]) {
        for line in raw.lines() {
            if line.starts_with("Listing") || !line.contains('/') {
                continue;
            }
            let name = line.split('/').next().unwrap_or("").trim().to_string();
            let rest = line.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
            if !name.is_empty() {
                list.push(PkgItem {
                    name,
                    version: rest,
                    summary: "APT package update available".to_string(),
                    source: PkgSource::Apt,
                    installed: true,
                });
            }
        }
    }
    list
}

fn query_package_details(pkg: &PkgItem) -> String {
    match pkg.source {
        PkgSource::Apt => cmd_output("apt-cache", &["show", &pkg.name])
            .map(|s| s.lines().take(42).collect::<Vec<_>>().join("\n"))
            .unwrap_or_else(|| format!("Package: {}\n{}", pkg.name, pkg.summary)),
        PkgSource::Snap => cmd_output("snap", &["info", &pkg.name])
            .unwrap_or_else(|| format!("Snap: {}\n{}", pkg.name, pkg.summary)),
        PkgSource::Flatpak => cmd_output("flatpak", &["info", &pkg.name])
            .unwrap_or_else(|| format!("Flatpak: {}\n{}", pkg.name, pkg.summary)),
    }
}

enum TaskLogEvent {
    Line(String),
    Done(bool),
}

struct SoftwareState {
    win: Rc<MuaWindow>,
    category: RefCell<String>,
    explore_query: RefCell<String>,
    installed_query: RefCell<String>,
    installed_all: RefCell<Vec<PkgItem>>,
    installed_apt_set: RefCell<HashSet<String>>,
    selected_pkg: RefCell<Option<PkgItem>>,
    busy: Cell<bool>,

    explore_list: gtk::Box,
    installed_list: gtk::Box,
    updates_list: gtk::Box,
    updates_hdr_lbl: gtk::Label,
    details_title: gtk::Label,
    details_body: gtk::TextView,
    details_action_btn: gtk::Button,
    log_revealer: gtk::Revealer,
    log_view: gtk::TextView,
    progress_bar: gtk::ProgressBar,
    status_lbl: gtk::Label,
    cat_buttons: RefCell<Vec<(String, gtk::Button)>>,
}

impl SoftwareState {
    fn append_log(&self, line: &str) {
        if let Some(buf) = self.log_view.buffer() {
            let mut end = buf.end_iter();
            buf.insert(&mut end, line);
            if !line.ends_with('\n') {
                buf.insert(&mut end, "\n");
            }
            let end2 = buf.end_iter();
            if let Some(mark) = buf.create_mark(None, &end2, false) {
                self.log_view.scroll_to_mark(&mark, 0.0, false, 0.0, 1.0);
            }
        }
    }

    fn run_pkg_command(self: &Rc<Self>, label: String, prog: String, args: Vec<String>) {
        if self.busy.get() {
            self.win
                .show_toast("Another package operation is already running", 2500);
            return;
        }
        self.busy.set(true);
        self.log_revealer.set_reveal_child(true);
        self.status_lbl.set_text(&label);
        self.append_log(&format!("==> {label} ({prog} {})", args.join(" ")));

        let (tx, rx) = mpsc::channel::<TaskLogEvent>();
        std::thread::spawn(move || {
            let mut cmd = Command::new(&prog);
            cmd.args(&args)
                .env("DEBIAN_FRONTEND", "noninteractive")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            match cmd.spawn() {
                Ok(mut child) => {
                    let stdout = child.stdout.take();
                    let stderr = child.stderr.take();
                    let tx1 = tx.clone();
                    let t1 = std::thread::spawn(move || {
                        if let Some(out) = stdout {
                            for ln in BufReader::new(out).lines().flatten() {
                                let _ = tx1.send(TaskLogEvent::Line(ln));
                            }
                        }
                    });
                    let tx2 = tx.clone();
                    let t2 = std::thread::spawn(move || {
                        if let Some(err) = stderr {
                            for ln in BufReader::new(err).lines().flatten() {
                                let _ = tx2.send(TaskLogEvent::Line(ln));
                            }
                        }
                    });
                    let ok = child.wait().map(|s| s.success()).unwrap_or(false);
                    let _ = t1.join();
                    let _ = t2.join();
                    let _ = tx.send(TaskLogEvent::Done(ok));
                }
                Err(e) => {
                    let _ = tx.send(TaskLogEvent::Line(format!("Failed to start {prog}: {e}")));
                    let _ = tx.send(TaskLogEvent::Done(false));
                }
            }
        });

        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(60), move || {
            let Some(st) = st_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            st.progress_bar.pulse();
            let mut done = None;
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    TaskLogEvent::Line(l) => st.append_log(&l),
                    TaskLogEvent::Done(ok) => done = Some(ok),
                }
            }
            if let Some(ok) = done {
                st.busy.set(false);
                st.progress_bar.set_fraction(if ok { 1.0 } else { 0.0 });
                st.status_lbl.set_text(if ok {
                    "Operation completed successfully"
                } else {
                    "Operation failed — check progress log"
                });
                st.win.show_toast(
                    if ok {
                        "Software operation complete"
                    } else {
                        "Software operation failed"
                    },
                    3000,
                );
                st.reload_installed();
                st.reload_updates();
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }

    fn install_pkg(self: &Rc<Self>, pkg: &PkgItem) {
        let (prog, args) = match pkg.source {
            PkgSource::Apt => (
                "pkexec".into(),
                vec![
                    "apt-get".into(),
                    "install".into(),
                    "-y".into(),
                    pkg.name.clone(),
                ],
            ),
            PkgSource::Snap => (
                "pkexec".into(),
                vec!["snap".into(), "install".into(), pkg.name.clone()],
            ),
            PkgSource::Flatpak => (
                "flatpak".into(),
                vec!["install".into(), "-y".into(), pkg.name.clone()],
            ),
        };
        self.run_pkg_command(format!("Installing {}", pkg.name), prog, args);
    }

    fn remove_pkg(self: &Rc<Self>, pkg: &PkgItem) {
        let (prog, args) = match pkg.source {
            PkgSource::Apt => (
                "pkexec".into(),
                vec![
                    "apt-get".into(),
                    "remove".into(),
                    "-y".into(),
                    pkg.name.clone(),
                ],
            ),
            PkgSource::Snap => (
                "pkexec".into(),
                vec!["snap".into(), "remove".into(), pkg.name.clone()],
            ),
            PkgSource::Flatpak => (
                "flatpak".into(),
                vec!["uninstall".into(), "-y".into(), pkg.name.clone()],
            ),
        };
        self.run_pkg_command(format!("Removing {}", pkg.name), prog, args);
    }

    fn show_details(self: &Rc<Self>, pkg: PkgItem) {
        *self.selected_pkg.borrow_mut() = Some(pkg.clone());
        self.details_title.set_markup(&format!(
            "<span size='large'><b>{}</b></span>  [{}]",
            glib::markup_escape_text(&pkg.name),
            pkg.source.badge()
        ));
        self.details_action_btn.set_label(if pkg.installed {
            "Remove Package"
        } else {
            "Install Package"
        });
        self.details_action_btn.set_sensitive(true);
        if let Some(buf) = self.details_body.buffer() {
            buf.set_text("Loading package metadata…");
        }
        let st = self.clone();
        run_bg(move || query_package_details(&pkg), move |meta| {
            if let Some(buf) = st.details_body.buffer() {
                buf.set_text(&meta);
            }
        });
    }

    fn build_pkg_row(self: &Rc<Self>, pkg: PkgItem) -> gtk::Box {
        let card = MuaGlassCard::new(4);
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        row.pack_start(
            &load_icon_widget("package-x-generic", 24),
            false,
            false,
            2,
        );
        let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
        let title = gtk::Label::new(None);
        title.set_xalign(0.0);
        title.set_ellipsize(pango::EllipsizeMode::End);
        let inst_tag = if pkg.installed { "  •  Installed" } else { "" };
        title.set_markup(&format!(
            "<b>{}</b>  <small>[{}]{}</small>",
            glib::markup_escape_text(&pkg.name),
            pkg.source.badge(),
            inst_tag
        ));
        let sub_txt = if pkg.version.is_empty() {
            pkg.summary.clone()
        } else {
            format!("{}  ({})", pkg.summary, pkg.version)
        };
        let sub = gtk::Label::new(Some(&sub_txt));
        sub.set_xalign(0.0);
        sub.set_ellipsize(pango::EllipsizeMode::End);
        sub.style_context().add_class("mua-dim");
        col.pack_start(&title, false, false, 0);
        col.pack_start(&sub, false, false, 0);
        row.pack_start(&col, true, true, 0);

        let b_det = gtk::Button::with_label("Details");
        b_det.style_context().add_class("mua-btn");
        {
            let st = self.clone();
            let p = pkg.clone();
            b_det.connect_clicked(move |_| st.show_details(p.clone()));
        }

        let b_act = gtk::Button::with_label(if pkg.installed { "Remove" } else { "Install" });
        b_act.style_context().add_class("mua-btn");
        if !pkg.installed {
            b_act.style_context().add_class("mua-btn-accent");
        }
        {
            let st = self.clone();
            let p = pkg.clone();
            b_act.connect_clicked(move |_| {
                if p.installed {
                    st.remove_pkg(&p);
                } else {
                    st.install_pkg(&p);
                }
            });
        }

        row.pack_end(&b_act, false, false, 0);
        row.pack_end(&b_det, false, false, 0);
        card.widget.pack_start(&row, false, false, 2);
        card.widget
    }

    fn reload_explore(self: &Rc<Self>) {
        let q = self.explore_query.borrow().clone();
        let cat = self.category.borrow().clone();
        let inst = self.installed_apt_set.borrow().clone();
        let status_msg = if q.is_empty() {
            format!("Loading {cat} packages…")
        } else {
            format!("Searching apt-cache for \"{q}\"…")
        };
        self.status_lbl.set_text(&status_msg);
        let st = self.clone();
        run_bg(
            move || search_explore_packages(&q, &cat, &inst),
            move |pkgs| {
                for ch in st.explore_list.children() {
                    st.explore_list.remove(&ch);
                }
                if pkgs.is_empty() {
                    let l = gtk::Label::new(Some("No matching packages found."));
                    l.style_context().add_class("mua-dim");
                    st.explore_list.pack_start(&l, false, false, 10);
                } else {
                    for p in pkgs.iter().cloned() {
                        let w = st.build_pkg_row(p);
                        st.explore_list.pack_start(&w, false, false, 3);
                    }
                }
                st.explore_list.show_all();
                st.status_lbl
                    .set_text(&format!("Showing {} packages", pkgs.len()));
            },
        );
    }

    fn reload_installed(self: &Rc<Self>) {
        self.status_lbl.set_text("Scanning installed packages…");
        let st = self.clone();
        run_bg(query_installed_packages, move |(items, apt_set)| {
            *st.installed_all.borrow_mut() = items;
            *st.installed_apt_set.borrow_mut() = apt_set;
            st.render_installed();
            st.reload_explore();
        });
    }

    fn render_installed(self: &Rc<Self>) {
        let q = self.installed_query.borrow().to_lowercase();
        let all = self.installed_all.borrow();
        for ch in self.installed_list.children() {
            self.installed_list.remove(&ch);
        }
        let mut shown = 0usize;
        for p in all.iter() {
            if !q.is_empty()
                && !p.name.to_lowercase().contains(&q)
                && !p.summary.to_lowercase().contains(&q)
            {
                continue;
            }
            if shown >= 120 {
                break;
            }
            let w = self.build_pkg_row(p.clone());
            self.installed_list.pack_start(&w, false, false, 3);
            shown += 1;
        }
        if shown == 0 {
            let l = gtk::Label::new(Some("No installed packages match filter."));
            l.style_context().add_class("mua-dim");
            self.installed_list.pack_start(&l, false, false, 10);
        }
        self.installed_list.show_all();
        self.status_lbl.set_text(&format!(
            "Installed: {} total (showing first {})",
            all.len(),
            shown
        ));
    }

    fn reload_updates(self: &Rc<Self>) {
        self.updates_hdr_lbl
            .set_text("Checking upgradable packages…");
        let st = self.clone();
        run_bg(query_upgradable_packages, move |pkgs| {
            for ch in st.updates_list.children() {
                st.updates_list.remove(&ch);
            }
            if pkgs.is_empty() {
                st.updates_hdr_lbl.set_text("System is up to date!");
                let l = gtk::Label::new(Some("All APT packages are currently up to date."));
                l.style_context().add_class("mua-dim");
                st.updates_list.pack_start(&l, false, false, 10);
            } else {
                st.updates_hdr_lbl
                    .set_text(&format!("{} package update(s) available", pkgs.len()));
                for p in pkgs {
                    let card = MuaGlassCard::new(4);
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                    row.pack_start(
                        &load_icon_widget("software-update-available-symbolic", 20),
                        false,
                        false,
                        2,
                    );
                    let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
                    let t = gtk::Label::new(None);
                    t.set_xalign(0.0);
                    t.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(&p.name)));
                    let sub = gtk::Label::new(Some(&p.version));
                    sub.set_xalign(0.0);
                    sub.style_context().add_class("mua-dim");
                    col.pack_start(&t, false, false, 0);
                    col.pack_start(&sub, false, false, 0);
                    row.pack_start(&col, true, true, 0);

                    let b_up = gtk::Button::with_label("Update");
                    b_up.style_context().add_class("mua-btn");
                    b_up.style_context().add_class("mua-btn-accent");
                    let st2 = st.clone();
                    let p2 = p.clone();
                    b_up.connect_clicked(move |_| st2.install_pkg(&p2));
                    row.pack_end(&b_up, false, false, 0);

                    card.widget.pack_start(&row, false, false, 2);
                    st.updates_list.pack_start(&card.widget, false, false, 3);
                }
            }
            st.updates_list.show_all();
        });
    }

    fn select_category(self: &Rc<Self>, cat: &str) {
        *self.category.borrow_mut() = cat.to_string();
        for (name, btn) in self.cat_buttons.borrow().iter() {
            if name == cat {
                btn.style_context().add_class("mua-btn-accent");
            } else {
                btn.style_context().remove_class("mua-btn-accent");
            }
        }
        self.reload_explore();
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Software");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Software", 1120, 720, 10.0));
        win.set_icon_name("system-software-install");

        let outer = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let split = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        split.set_border_width(10);

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);

        // --- LENS 1: EXPLORE ---
        let exp_page = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let exp_entry = gtk::Entry::new();
        exp_entry.set_placeholder_text(Some("Search APT packages (press Enter or Search)…"));
        exp_entry.style_context().add_class("mua-search");
        exp_entry.set_icon_from_icon_name(
            gtk::EntryIconPosition::Primary,
            Some("system-search-symbolic"),
        );
        let btn_search = gtk::Button::with_label("Search");
        btn_search.style_context().add_class("mua-btn");
        btn_search.style_context().add_class("mua-btn-accent");
        search_row.pack_start(&exp_entry, true, true, 0);
        search_row.pack_end(&btn_search, false, false, 0);
        exp_page.pack_start(&search_row, false, false, 0);

        let cats_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        exp_page.pack_start(&cats_row, false, false, 2);

        let exp_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        exp_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let explore_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        exp_sc.add(&explore_list);
        exp_page.pack_start(&exp_sc, true, true, 0);
        stack.add_named(&exp_page, "explore");

        // --- LENS 2: INSTALLED ---
        let inst_page = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let inst_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        inst_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let installed_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        inst_sc.add(&installed_list);

        // --- LENS 3: UPDATES ---
        let upd_page = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let upd_hdr = MuaGlassCard::new(6);
        let upd_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let updates_hdr_lbl = gtk::Label::new(Some("Checking updates…"));
        updates_hdr_lbl.set_xalign(0.0);
        let btn_check_upd = gtk::Button::with_label("↻ Check Updates");
        btn_check_upd.style_context().add_class("mua-btn");
        let btn_upd_all = gtk::Button::with_label("Update All");
        btn_upd_all.style_context().add_class("mua-btn");
        btn_upd_all.style_context().add_class("mua-btn-accent");
        upd_row.pack_start(&updates_hdr_lbl, true, true, 0);
        upd_row.pack_end(&btn_upd_all, false, false, 0);
        upd_row.pack_end(&btn_check_upd, false, false, 0);
        upd_hdr.widget.pack_start(&upd_row, false, false, 0);
        upd_page.pack_start(&upd_hdr.widget, false, false, 0);

        let upd_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        upd_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let updates_list = gtk::Box::new(gtk::Orientation::Vertical, 4);
        upd_sc.add(&updates_list);
        upd_page.pack_start(&upd_sc, true, true, 0);

        // --- RIGHT SIDE: PACKAGE DETAILS PANEL ---
        let details_card = MuaGlassCard::new(8);
        details_card.widget.set_size_request(330, -1);
        details_card.widget.pack_start(
            &mua_section_header("Package Details", Some("dialog-information-symbolic")),
            false,
            false,
            0,
        );
        let details_title = gtk::Label::new(Some("Select a package"));
        details_title.set_xalign(0.0);
        details_title.set_line_wrap(true);
        details_card.widget.pack_start(&details_title, false, false, 0);

        let details_body = gtk::TextView::new();
        details_body.set_editable(false);
        details_body.set_wrap_mode(gtk::WrapMode::WordChar);
        details_body.style_context().add_class("mua-code");
        let det_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        det_sc.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        det_sc.add(&details_body);
        details_card.widget.pack_start(&det_sc, true, true, 0);

        let details_action_btn = gtk::Button::with_label("Install Package");
        details_action_btn.style_context().add_class("mua-btn");
        details_action_btn.style_context().add_class("mua-btn-accent");
        details_action_btn.set_sensitive(false);
        details_card
            .widget
            .pack_end(&details_action_btn, false, false, 4);

        // --- BOTTOM LIVE PROGRESS LOG DRAWER ---
        let log_revealer = gtk::Revealer::new();
        log_revealer.set_transition_type(gtk::RevealerTransitionType::SlideUp);
        log_revealer.set_reveal_child(false);
        let log_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        log_box.set_border_width(8);
        let progress_bar = gtk::ProgressBar::new();
        let log_view = gtk::TextView::new();
        log_view.set_editable(false);
        log_view.set_monospace(true);
        log_view.style_context().add_class("mua-code");
        let log_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        log_sc.set_size_request(-1, 130);
        log_sc.add(&log_view);
        log_box.pack_start(&progress_bar, false, false, 0);
        log_box.pack_start(&log_sc, true, true, 0);
        log_revealer.add(&log_box);

        let status_bar = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        status_bar.style_context().add_class("mua-statusbar");
        status_bar.set_border_width(6);
        let status_lbl = gtk::Label::new(Some("Ready"));
        status_lbl.set_xalign(0.0);
        status_lbl.style_context().add_class("mua-dim");
        let btn_toggle_log = gtk::Button::with_label("Progress Log");
        btn_toggle_log.style_context().add_class("mua-icon-btn");
        status_bar.pack_start(&status_lbl, true, true, 4);
        status_bar.pack_end(&btn_toggle_log, false, false, 4);

        let state = Rc::new(SoftwareState {
            win: win.clone(),
            category: RefCell::new("All".into()),
            explore_query: RefCell::new(String::new()),
            installed_query: RefCell::new(String::new()),
            installed_all: RefCell::new(Vec::new()),
            installed_apt_set: RefCell::new(HashSet::new()),
            selected_pkg: RefCell::new(None),
            busy: Cell::new(false),
            explore_list,
            installed_list,
            updates_list,
            updates_hdr_lbl,
            details_title,
            details_body,
            details_action_btn: details_action_btn.clone(),
            log_revealer: log_revealer.clone(),
            log_view,
            progress_bar,
            status_lbl,
            cat_buttons: RefCell::new(Vec::new()),
        });

        // Build Installed search bar & finalize Installed/Updates pages
        let inst_search = {
            let st = state.clone();
            mua_search_bar("Filter installed APT, Snap & Flatpak packages…", move |q| {
                *st.installed_query.borrow_mut() = q.trim().to_string();
                st.render_installed();
            })
        };
        inst_page.pack_start(&inst_search, false, false, 0);
        inst_page.pack_start(&inst_sc, true, true, 0);
        stack.add_named(&inst_page, "installed");
        stack.add_named(&upd_page, "updates");

        // Build category pills
        for &(cat_name, _) in CATEGORIES {
            let b = gtk::Button::with_label(cat_name);
            b.style_context().add_class("mua-btn");
            if cat_name == "All" {
                b.style_context().add_class("mua-btn-accent");
            }
            let st = state.clone();
            let c_owned = cat_name.to_string();
            b.connect_clicked(move |_| st.select_category(&c_owned));
            cats_row.pack_start(&b, false, false, 0);
            state
                .cat_buttons
                .borrow_mut()
                .push((cat_name.to_string(), b));
        }

        split.pack_start(&stack, true, true, 0);
        split.pack_end(&details_card.widget, false, false, 0);
        outer.pack_start(&split, true, true, 0);
        outer.pack_end(&status_bar, false, false, 0);
        outer.pack_end(&log_revealer, false, false, 0);
        win.content_area.pack_start(&outer, true, true, 0);

        // Wire search, details action, updates, progress log toggle
        {
            let st = state.clone();
            let e = exp_entry.clone();
            btn_search.connect_clicked(move |_| {
                *st.explore_query.borrow_mut() = e.text().trim().to_string();
                st.reload_explore();
            });
        }
        {
            let st = state.clone();
            exp_entry.connect_activate(move |e| {
                *st.explore_query.borrow_mut() = e.text().trim().to_string();
                st.reload_explore();
            });
        }
        {
            let st = state.clone();
            details_action_btn.connect_clicked(move |_| {
                if let Some(pkg) = st.selected_pkg.borrow().clone() {
                    if pkg.installed {
                        st.remove_pkg(&pkg);
                    } else {
                        st.install_pkg(&pkg);
                    }
                }
            });
        }
        {
            let st = state.clone();
            btn_check_upd.connect_clicked(move |_| {
                st.run_pkg_command(
                    "Refreshing APT package lists".into(),
                    "pkexec".into(),
                    vec!["apt-get".into(), "update".into()],
                );
            });
        }
        {
            let st = state.clone();
            btn_upd_all.connect_clicked(move |_| {
                st.run_pkg_command(
                    "Upgrading all APT packages".into(),
                    "pkexec".into(),
                    vec!["apt-get".into(), "upgrade".into(), "-y".into()],
                );
            });
        }
        {
            let rev = log_revealer.clone();
            btn_toggle_log.connect_clicked(move |_| {
                rev.set_reveal_child(!rev.reveals_child());
            });
        }

        // Bottom MuaLensBar
        let st_stack = stack.clone();
        let st_l = state.clone();
        let lens_bar = MuaLensBar::new(
            &[
                ("explore", "Explore", "system-software-install-symbolic"),
                ("installed", "Installed", "emblem-default-symbolic"),
                ("updates", "Updates", "software-update-available-symbolic"),
            ],
            move |lid| {
                st_stack.set_visible_child_name(lid);
                if lid == "updates" {
                    st_l.reload_updates();
                }
            },
        );
        win.set_lens_bar(&lens_bar);
        lens_bar.select("explore");

        // Global Menu: _Software, _View, _Help
        {
            let st_cu = state.clone();
            let st_ua = state.clone();
            let st_ri = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Software",
                vec![
                    MuaMenuItem::action("Check for _Updates", "check-updates", Some("<Ctrl>r"), move || {
                        st_cu.run_pkg_command(
                            "Refreshing APT package lists".into(),
                            "pkexec".into(),
                            vec!["apt-get".into(), "update".into()],
                        );
                    }),
                    MuaMenuItem::action("Update _All Packages", "update-all", None, move || {
                        st_ua.run_pkg_command(
                            "Upgrading all APT packages".into(),
                            "pkexec".into(),
                            vec!["apt-get".into(), "upgrade".into(), "-y".into()],
                        );
                    }),
                    MuaMenuItem::action("_Refresh Installed List", "refresh-installed", Some("F5"), move || {
                        st_ri.reload_installed();
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Ctrl>q"), move || w_q.close()),
                ],
            );

            let lb1 = lens_bar.clone();
            let lb2 = lens_bar.clone();
            let lb3 = lens_bar.clone();
            let rev = log_revealer.clone();
            win.add_menu(
                gtk_app,
                "_View",
                vec![
                    MuaMenuItem::action("_Explore", "view-explore", Some("<Ctrl>1"), move || lb1.select("explore")),
                    MuaMenuItem::action("_Installed", "view-installed", Some("<Ctrl>2"), move || lb2.select("installed")),
                    MuaMenuItem::action("_Updates", "view-updates", Some("<Ctrl>3"), move || lb3.select("updates")),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("Toggle Progress _Log", "toggle-log", Some("<Ctrl>l"), move || {
                        rev.set_reveal_child(!rev.reveals_child());
                    }),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Software", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Software (Unity 7.8 Rust MUA)",
                        "Native Rust Software Center for APT, Snap, and Flatpak packages with category discovery, live search, package details, and streaming pkexec apt-get progress.",
                    );
                })],
            );
        }

        win.show_all();
        state.reload_installed();
        state.reload_updates();
    })
}
