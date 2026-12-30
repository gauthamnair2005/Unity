//! Document Viewer (`unity-document-viewer`) — Native Rust Modern Unity App (MUA)
//! Full PDF (via `pdftoppm` + `pdfinfo`) and Text/Markdown/Source Code Reader with
//! zoom, page navigation, file chooser, printing (`lp`), and Unity Global Menu.

use mua_sdk::gio::prelude::{ApplicationExt as GioAppExt, FileExt as GioFileExt};
use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

const TEXT_EXTS: &[&str] = &[
    "txt", "md", "markdown", "rs", "py", "json", "log", "toml", "yaml", "yml", "sh", "c", "h",
    "cpp", "js", "ts", "css", "html", "xml", "csv", "ini", "conf",
];

fn is_pdf(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("pdf"))
        .unwrap_or(false)
}

fn is_supported_doc(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    if is_pdf(path) {
        return true;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| TEXT_EXTS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

fn query_pdf_pages(path: &Path) -> usize {
    let p_str = path.to_string_lossy();
    if let Some(out) = cmd_output("pdfinfo", &[&p_str]) {
        for line in out.lines() {
            if let Some(rest) = line.strip_prefix("Pages:") {
                if let Ok(n) = rest.trim().parse::<usize>() {
                    return n.max(1);
                }
            }
        }
    }
    1
}

fn render_pdf_page_to_png(path: &Path, page: usize, dpi: u32) -> Result<PathBuf, String> {
    let tmp_dir = std::env::temp_dir().join(format!("unity-docviewer-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp_dir);
    let prefix = tmp_dir.join(format!("p{page}_r{dpi}"));
    // Clean stale files with same prefix
    if let Ok(entries) = std::fs::read_dir(&tmp_dir) {
        let pfx_name = prefix.file_name().and_then(|n| n.to_str()).unwrap_or("");
        for e in entries.flatten() {
            if let Some(n) = e.file_name().to_str() {
                if n.starts_with(pfx_name) {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
    }
    let out = Command::new("pdftoppm")
        .args([
            "-png",
            "-r",
            &dpi.to_string(),
            "-f",
            &page.to_string(),
            "-l",
            &page.to_string(),
            "-singlefile",
        ])
        .arg(path)
        .arg(&prefix)
        .output()
        .map_err(|e| format!("Failed to run pdftoppm: {e}"))?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "pdftoppm failed to render page".into()
        } else {
            err
        });
    }
    let png = prefix.with_extension("png");
    if png.is_file() {
        Ok(png)
    } else {
        Err("Rendered PNG file was not produced by pdftoppm".into())
    }
}

fn discover_documents() -> Vec<PathBuf> {
    let mut docs = Vec::new();
    for dir in [home_dir().join("Documents"), home_dir().join("Downloads")] {
        if let Ok(entries) = std::fs::read_dir(&dir) {
            for e in entries.flatten() {
                let p = e.path();
                if is_supported_doc(&p) {
                    docs.push(p);
                }
            }
        }
    }
    docs.sort();
    docs.truncate(40);
    docs
}

#[derive(Clone, Copy, PartialEq)]
enum DocMode {
    None,
    Pdf,
    Text,
}

struct DocState {
    win: Rc<MuaWindow>,
    stack: gtk::Stack,
    pdf_img: gtk::Image,
    pdf_scroll: gtk::ScrolledWindow,
    text_view: gtk::TextView,
    text_css: gtk::CssProvider,
    recent_box: gtk::Box,

    page_spin: gtk::SpinButton,
    page_total_lbl: gtk::Label,
    zoom_lbl: gtk::Label,
    status_lbl: gtk::Label,
    title_lbl: gtk::Label,

    current_path: RefCell<Option<PathBuf>>,
    mode: Cell<DocMode>,
    current_page: Cell<usize>,
    total_pages: Cell<usize>,
    zoom: Cell<f64>,
    fit_width: Cell<bool>,
    render_gen: Cell<u64>,
    updating_spin: Cell<bool>,
}

impl DocState {
    fn populate_recent(self: &Rc<Self>) {
        for ch in self.recent_box.children() {
            self.recent_box.remove(&ch);
        }
        let docs = discover_documents();
        if docs.is_empty() {
            let l = gtk::Label::new(Some(
                "No PDF or text documents found in ~/Documents or ~/Downloads. Click Open to browse.",
            ));
            l.style_context().add_class("mua-dim");
            self.recent_box.pack_start(&l, false, false, 8);
        } else {
            for p in docs {
                let row = gtk::Button::new();
                row.style_context().add_class("mua-btn");
                let hb = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let icon = if is_pdf(&p) {
                    "application-pdf"
                } else {
                    "text-x-generic"
                };
                let img = gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Menu);
                img.set_pixel_size(18);
                hb.pack_start(&img, false, false, 0);
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("Document");
                let lbl = gtk::Label::new(Some(name));
                lbl.set_xalign(0.0);
                lbl.set_ellipsize(pango::EllipsizeMode::End);
                hb.pack_start(&lbl, true, true, 0);
                let sz = std::fs::metadata(&p)
                    .map(|m| format_bytes(m.len()))
                    .unwrap_or_default();
                let sl = gtk::Label::new(Some(&sz));
                sl.style_context().add_class("mua-dim");
                hb.pack_end(&sl, false, false, 0);
                row.add(&hb);
                let st = self.clone();
                row.connect_clicked(move |_| st.open_document(p.clone()));
                self.recent_box.pack_start(&row, false, false, 2);
            }
        }
        self.recent_box.show_all();
    }

    fn open_document(self: &Rc<Self>, path: PathBuf) {
        if !path.is_file() {
            self.win.show_toast("File not found", 2500);
            return;
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Document")
            .to_string();
        self.title_lbl.set_text(&name);
        *self.current_path.borrow_mut() = Some(path.clone());

        if is_pdf(&path) {
            self.mode.set(DocMode::Pdf);
            let total = query_pdf_pages(&path);
            self.total_pages.set(total);
            self.current_page.set(1);
            self.zoom.set(1.0);
            self.fit_width.set(false);
            self.updating_spin.set(true);
            self.page_spin.set_range(1.0, total as f64);
            self.page_spin.set_value(1.0);
            self.updating_spin.set(false);
            self.page_total_lbl.set_text(&format!("of {total}"));
            self.stack.set_visible_child_name("pdf");
            self.render_pdf_current();
        } else {
            self.mode.set(DocMode::Text);
            self.total_pages.set(1);
            self.current_page.set(1);
            self.zoom.set(1.0);
            self.updating_spin.set(true);
            self.page_spin.set_range(1.0, 1.0);
            self.page_spin.set_value(1.0);
            self.updating_spin.set(false);
            self.page_total_lbl.set_text("of 1");

            match std::fs::read_to_string(&path) {
                Ok(content) => {
                    let lines = content.lines().count();
                    let sz = format_bytes(content.len() as u64);
                    if let Some(buf) = self.text_view.buffer() {
                        buf.set_text(&content);
                    }
                    self.apply_text_zoom();
                    self.stack.set_visible_child_name("text");
                    self.status_lbl.set_text(&format!(
                        "{}  •  {lines} lines  •  {sz}",
                        path.to_string_lossy()
                    ));
                }
                Err(e) => {
                    self.win
                        .show_toast(&format!("Could not read document: {e}"), 3000);
                }
            }
        }
    }

    fn apply_text_zoom(&self) {
        let z = self.zoom.get();
        let px = (14.0 * z).round().clamp(9.0, 36.0) as i32;
        let css = format!(
            "textview {{ font-family: \"Ubuntu Mono\", monospace; font-size: {px}px; }}"
        );
        let _ = self.text_css.load_from_data(css.as_bytes());
        self.zoom_lbl.set_text(&format!("{}%", (z * 100.0).round() as i32));
    }

    fn render_pdf_current(self: &Rc<Self>) {
        if self.mode.get() != DocMode::Pdf {
            return;
        }
        let Some(path) = self.current_path.borrow().clone() else {
            return;
        };
        let page = self.current_page.get().clamp(1, self.total_pages.get().max(1));
        let z = self.zoom.get();
        let fit = self.fit_width.get();
        let dpi = if fit {
            140
        } else {
            (140.0 * z).round().clamp(72.0, 280.0) as u32
        };

        let gen = self.render_gen.get().wrapping_add(1);
        self.render_gen.set(gen);

        self.zoom_lbl.set_text(&if fit {
            "Fit".to_string()
        } else {
            format!("{}%", (z * 100.0).round() as i32)
        });
        self.status_lbl
            .set_text(&format!("Rendering page {page}/{}…", self.total_pages.get()));

        let (tx, rx) = mpsc::channel::<Result<PathBuf, String>>();
        let p_bg = path.clone();
        std::thread::spawn(move || {
            let res = render_pdf_page_to_png(&p_bg, page, dpi);
            let _ = tx.send(res);
        });

        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(30), move || match rx.try_recv() {
            Ok(res) => {
                if let Some(st) = st_weak.upgrade() {
                    if st.render_gen.get() != gen {
                        return glib::ControlFlow::Break;
                    }
                    match res {
                        Ok(png_path) => {
                            if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file(&png_path) {
                                let final_pb = if st.fit_width.get() {
                                    let aw = (st.pdf_scroll.allocation().width() - 36).max(320);
                                    let ow = pb.width().max(1);
                                    let oh = pb.height().max(1);
                                    let nh = ((oh as f64) * (aw as f64 / ow as f64)).round() as i32;
                                    pb.scale_simple(aw, nh.max(1), gdk_pixbuf::InterpType::Bilinear)
                                        .unwrap_or(pb)
                                } else {
                                    pb
                                };
                                st.pdf_img.set_from_pixbuf(Some(&final_pb));
                                let sz = std::fs::metadata(&path)
                                    .map(|m| format_bytes(m.len()))
                                    .unwrap_or_default();
                                st.status_lbl.set_text(&format!(
                                    "{}  •  Page {page} of {}  •  {sz}",
                                    path.to_string_lossy(),
                                    st.total_pages.get()
                                ));
                            }
                        }
                        Err(e) => {
                            st.status_lbl.set_text(&format!("Render error: {e}"));
                            st.win.show_toast(&e, 3500);
                        }
                    }
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        });
    }

    fn go_page(self: &Rc<Self>, page: usize) {
        if self.mode.get() != DocMode::Pdf {
            return;
        }
        let target = page.clamp(1, self.total_pages.get().max(1));
        self.current_page.set(target);
        self.updating_spin.set(true);
        self.page_spin.set_value(target as f64);
        self.updating_spin.set(false);
        self.render_pdf_current();
    }

    fn zoom_by(self: &Rc<Self>, factor: f64) {
        self.fit_width.set(false);
        let z = (self.zoom.get() * factor).clamp(0.5, 2.5);
        self.zoom.set(z);
        match self.mode.get() {
            DocMode::Pdf => self.render_pdf_current(),
            DocMode::Text => self.apply_text_zoom(),
            DocMode::None => {}
        }
    }

    fn zoom_fit(self: &Rc<Self>) {
        self.zoom.set(1.0);
        self.fit_width.set(true);
        match self.mode.get() {
            DocMode::Pdf => self.render_pdf_current(),
            DocMode::Text => self.apply_text_zoom(),
            DocMode::None => {}
        }
    }

    fn open_dialog(self: &Rc<Self>) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Open Document"),
            Some(&self.win.window),
            gtk::FileChooserAction::Open,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Open", gtk::ResponseType::Accept),
            ],
        );
        let f_all = gtk::FileFilter::new();
        f_all.set_name(Some("Supported Documents (PDF, Text, Code, Markdown)"));
        f_all.add_pattern("*.pdf");
        f_all.add_pattern("*.PDF");
        for ext in TEXT_EXTS {
            f_all.add_pattern(&format!("*.{ext}"));
        }
        dlg.add_filter(f_all);
        let f_any = gtk::FileFilter::new();
        f_any.set_name(Some("All Files"));
        f_any.add_pattern("*");
        dlg.add_filter(f_any);
        let _ = dlg.set_current_folder(home_dir().join("Documents"));
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(p) = dlg.filename() {
                self.open_document(p);
            }
        }
        dlg.close();
    }

    fn print_current(&self) {
        let Some(path) = self.current_path.borrow().clone() else {
            self.win.show_toast("No document open to print", 2200);
            return;
        };
        match Command::new("lp").arg(&path).output() {
            Ok(out) if out.status.success() => {
                self.win.show_toast("Sent document to default printer (lp)", 2800);
            }
            Ok(out) => {
                let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
                self.win.show_toast(
                    &if err.is_empty() {
                        "Print command failed".into()
                    } else {
                        format!("Print error: {err}")
                    },
                    3500,
                );
            }
            Err(e) => {
                self.win
                    .show_toast(&format!("lp unavailable: {e}"), 3000);
            }
        }
    }
}

fn build_app(
    gtk_app: &gtk::Application,
    holder: &Rc<RefCell<Option<Rc<DocState>>>>,
    initial_file: Option<PathBuf>,
) {
    if let Some(existing) = holder.borrow().as_ref() {
        if let Some(p) = initial_file {
            existing.open_document(p);
        }
        existing.win.window.present();
        return;
    }

    let win = Rc::new(MuaWindow::new(gtk_app, "Document Viewer", 980, 720, 10.0));
    win.set_icon_name("unity-document-viewer");

    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.set_border_width(12);
    win.content_area.pack_start(&root, true, true, 0);

    // Toolbar
    let tb = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let b_open = gtk::Button::with_label("Open…");
    b_open.style_context().add_class("mua-btn");
    b_open.style_context().add_class("mua-btn-accent");
    let b_home = gtk::Button::with_label("Library");
    b_home.style_context().add_class("mua-btn");
    let b_prev = gtk::Button::with_label("◀");
    b_prev.style_context().add_class("mua-btn");
    let page_spin = gtk::SpinButton::with_range(1.0, 1.0, 1.0);
    page_spin.set_width_chars(4);
    let page_total_lbl = gtk::Label::new(Some("of 1"));
    page_total_lbl.style_context().add_class("mua-dim");
    let b_next = gtk::Button::with_label("▶");
    b_next.style_context().add_class("mua-btn");

    let title_lbl = gtk::Label::new(Some("No document open"));
    title_lbl.set_ellipsize(pango::EllipsizeMode::End);

    let b_zout = gtk::Button::with_label("−");
    b_zout.style_context().add_class("mua-btn");
    let zoom_lbl = gtk::Label::new(Some("100%"));
    zoom_lbl.set_width_chars(5);
    let b_zin = gtk::Button::with_label("+");
    b_zin.style_context().add_class("mua-btn");
    let b_zfit = gtk::Button::with_label("Fit");
    b_zfit.style_context().add_class("mua-btn");
    let b_print = gtk::Button::with_label("Print");
    b_print.style_context().add_class("mua-btn");

    tb.pack_start(&b_open, false, false, 0);
    tb.pack_start(&b_home, false, false, 0);
    tb.pack_start(&b_prev, false, false, 2);
    tb.pack_start(&page_spin, false, false, 0);
    tb.pack_start(&page_total_lbl, false, false, 2);
    tb.pack_start(&b_next, false, false, 2);
    tb.pack_start(&title_lbl, true, true, 10);
    tb.pack_end(&b_print, false, false, 0);
    tb.pack_end(&b_zfit, false, false, 0);
    tb.pack_end(&b_zin, false, false, 0);
    tb.pack_end(&zoom_lbl, false, false, 2);
    tb.pack_end(&b_zout, false, false, 0);
    root.pack_start(&tb, false, false, 0);

    // Content stack
    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(120);

    // Welcome / Recent page
    let welcome_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    let welcome_vb = gtk::Box::new(gtk::Orientation::Vertical, 12);
    welcome_vb.set_border_width(12);
    let card = MuaGlassCard::new(10);
    card.widget.pack_start(
        &mua_section_header("Documents in ~/Documents & ~/Downloads", Some("x-office-document-symbolic")),
        false,
        false,
        0,
    );
    let recent_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    card.widget.pack_start(&recent_box, true, true, 0);
    welcome_vb.pack_start(&card.widget, true, true, 0);
    welcome_sw.add(&welcome_vb);
    stack.add_named(&welcome_sw, "welcome");

    // PDF viewer page
    let pdf_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    let pdf_img = gtk::Image::new();
    let pdf_box = gtk::Box::new(gtk::Orientation::Vertical, 0);
    pdf_box.set_halign(gtk::Align::Center);
    pdf_box.pack_start(&pdf_img, true, true, 12);
    pdf_scroll.add(&pdf_box);
    stack.add_named(&pdf_scroll, "pdf");

    // Text reader page
    let text_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    let text_view = gtk::TextView::new();
    text_view.set_editable(false);
    text_view.set_wrap_mode(gtk::WrapMode::WordChar);
    text_view.set_left_margin(18);
    text_view.set_right_margin(18);
    text_view.set_top_margin(14);
    text_view.set_bottom_margin(14);
    let text_css = gtk::CssProvider::new();
    text_view
        .style_context()
        .add_provider(&text_css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    text_scroll.add(&text_view);
    stack.add_named(&text_scroll, "text");

    root.pack_start(&stack, true, true, 0);

    let status_lbl = gtk::Label::new(Some("Ready — open a PDF, Markdown, or text file"));
    status_lbl.set_xalign(0.0);
    status_lbl.style_context().add_class("mua-dim");
    root.pack_end(&status_lbl, false, false, 2);

    let state = Rc::new(DocState {
        win: win.clone(),
        stack: stack.clone(),
        pdf_img,
        pdf_scroll,
        text_view,
        text_css,
        recent_box,
        page_spin: page_spin.clone(),
        page_total_lbl,
        zoom_lbl,
        status_lbl,
        title_lbl,
        current_path: RefCell::new(None),
        mode: Cell::new(DocMode::None),
        current_page: Cell::new(1),
        total_pages: Cell::new(1),
        zoom: Cell::new(1.0),
        fit_width: Cell::new(false),
        render_gen: Cell::new(0),
        updating_spin: Cell::new(false),
    });

    // Wire toolbar
    {
        let st = state.clone();
        b_open.connect_clicked(move |_| st.open_dialog());
    }
    {
        let st = state.clone();
        b_home.connect_clicked(move |_| {
            st.populate_recent();
            st.stack.set_visible_child_name("welcome");
        });
    }
    {
        let st = state.clone();
        b_prev.connect_clicked(move |_| {
            let p = st.current_page.get();
            if p > 1 {
                st.go_page(p - 1);
            }
        });
    }
    {
        let st = state.clone();
        b_next.connect_clicked(move |_| {
            let p = st.current_page.get();
            if p < st.total_pages.get() {
                st.go_page(p + 1);
            }
        });
    }
    {
        let st = state.clone();
        page_spin.connect_value_changed(move |sp| {
            if !st.updating_spin.get() {
                st.go_page(sp.value() as usize);
            }
        });
    }
    {
        let st = state.clone();
        b_zout.connect_clicked(move |_| st.zoom_by(0.85));
    }
    {
        let st = state.clone();
        b_zin.connect_clicked(move |_| st.zoom_by(1.18));
    }
    {
        let st = state.clone();
        b_zfit.connect_clicked(move |_| st.zoom_fit());
    }
    {
        let st = state.clone();
        b_print.connect_clicked(move |_| st.print_current());
    }

    // Global Menu (_File, _View, _Go, _Help)
    {
        let s_open = state.clone();
        let s_print = state.clone();
        let wq = win.window.clone();
        win.add_menu(
            gtk_app,
            "_File",
            vec![
                MuaMenuItem::action("_Open…", "open", Some("<Control>o"), move || {
                    s_open.open_dialog()
                }),
                MuaMenuItem::action("_Print…", "print", Some("<Control>p"), move || {
                    s_print.print_current()
                }),
                MuaMenuItem::Separator,
                MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || wq.close()),
            ],
        );

        let sz1 = state.clone();
        let sz2 = state.clone();
        let sz3 = state.clone();
        win.add_menu(
            gtk_app,
            "_View",
            vec![
                MuaMenuItem::action("Zoom _In", "zoom-in", Some("<Control>plus"), move || {
                    sz1.zoom_by(1.18)
                }),
                MuaMenuItem::action("Zoom _Out", "zoom-out", Some("<Control>minus"), move || {
                    sz2.zoom_by(0.85)
                }),
                MuaMenuItem::action("Zoom _Fit", "zoom-fit", Some("<Control>0"), move || {
                    sz3.zoom_fit()
                }),
            ],
        );

        let sg1 = state.clone();
        let sg2 = state.clone();
        let sg3 = state.clone();
        let sg4 = state.clone();
        win.add_menu(
            gtk_app,
            "_Go",
            vec![
                MuaMenuItem::action(
                    "_Previous Page",
                    "prev-page",
                    Some("<Control>Page_Up"),
                    move || {
                        let p = sg1.current_page.get();
                        if p > 1 {
                            sg1.go_page(p - 1);
                        }
                    },
                ),
                MuaMenuItem::action(
                    "_Next Page",
                    "next-page",
                    Some("<Control>Page_Down"),
                    move || {
                        let p = sg2.current_page.get();
                        if p < sg2.total_pages.get() {
                            sg2.go_page(p + 1);
                        }
                    },
                ),
                MuaMenuItem::Separator,
                MuaMenuItem::action("_First Page", "first-page", None, move || sg3.go_page(1)),
                MuaMenuItem::action("_Last Page", "last-page", None, move || {
                    let tot = sg4.total_pages.get();
                    sg4.go_page(tot);
                }),
            ],
        );

        let w_ab = win.clone();
        win.add_menu(
            gtk_app,
            "_Help",
            vec![MuaMenuItem::action(
                "_About Document Viewer",
                "about",
                None,
                move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Document Viewer 7.8 (Rust MUA)",
                        "Native Rust Modern Unity App PDF & Document Reader powered by pdftoppm/pdfinfo and Chameleon Glass.",
                    );
                },
            )],
        );
    }

    state.populate_recent();
    *holder.borrow_mut() = Some(state.clone());
    win.show_all();

    if let Some(p) = initial_file {
        state.open_document(p);
    } else {
        stack.set_visible_child_name("welcome");
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.DocumentViewer");
    app.app.set_flags(gio::ApplicationFlags::HANDLES_OPEN);

    let holder: Rc<RefCell<Option<Rc<DocState>>>> = Rc::new(RefCell::new(None));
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
