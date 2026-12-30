//! Photos (`unity-photos`) — Native Rust Modern Unity App (MUA)
//! Full Gallery & Image Viewer with Chameleon Glass UI, Slideshow, Rotate, Zoom,
//! Wallpaper setter, Trash support, Context Menu, and Global Menu / HUD export.

use mua_sdk::gio::prelude::{ApplicationExt as GioAppExt, FileExt as GioFileExt};
use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "svg", "bmp"];

fn is_image_file(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| IMAGE_EXTS.contains(&e.to_ascii_lowercase().as_str()))
            .unwrap_or(false)
}

fn scan_images_in(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            if name.starts_with('.') {
                continue;
            }
        }
        if p.is_dir() {
            dirs.push(p);
        } else if is_image_file(&p) {
            out.push(p);
        }
    }
    for sub in dirs {
        scan_images_in(&sub, depth - 1, out);
    }
}

fn collect_photos(extra_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut list = Vec::new();
    let pics = home_dir().join("Pictures");
    if let Some(ed) = extra_dir {
        if ed.is_dir() {
            scan_images_in(ed, 2, &mut list);
        }
    }
    if pics.is_dir() && extra_dir.map(|d| d != pics).unwrap_or(true) {
        scan_images_in(&pics, 3, &mut list);
    }
    list.sort();
    list.dedup();
    list
}

fn set_wallpaper(path: &Path) -> bool {
    let uri = format!("file://{}", path.to_string_lossy());
    let ok1 = Command::new("gsettings")
        .args(["set", "org.gnome.desktop.background", "picture-uri", &uri])
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    let _ = Command::new("gsettings")
        .args(["set", "org.gnome.desktop.background", "picture-uri-dark", &uri])
        .status();
    ok1
}

struct PhotosState {
    win: Rc<MuaWindow>,
    stack: gtk::Stack,
    lens_bar: MuaLensBar,
    flowbox: gtk::FlowBox,
    gallery_count_lbl: gtk::Label,
    viewer_img: gtk::Image,
    viewer_scroll: gtk::ScrolledWindow,
    info_lbl: gtk::Label,
    slideshow_btn: gtk::Button,

    all_photos: RefCell<Vec<PathBuf>>,
    filtered_photos: RefCell<Vec<PathBuf>>,
    search_query: RefCell<String>,
    current_dir: RefCell<Option<PathBuf>>,
    current_idx: Cell<Option<usize>>,
    current_pixbuf: RefCell<Option<gdk_pixbuf::Pixbuf>>,
    rotation: Cell<i32>, // 0, 90, 180, 270
    zoom: Cell<f64>,     // 0.0 means Fit
    slideshow_active: Cell<bool>,
}

impl PhotosState {
    fn rescan(self: &Rc<Self>, extra_dir: Option<PathBuf>) {
        if let Some(d) = extra_dir {
            *self.current_dir.borrow_mut() = Some(d);
        }
        let dir_opt = self.current_dir.borrow().clone();
        let photos = collect_photos(dir_opt.as_deref());
        *self.all_photos.borrow_mut() = photos;
        self.apply_filter();
    }

    fn apply_filter(self: &Rc<Self>) {
        let q = self.search_query.borrow().to_ascii_lowercase();
        let filtered: Vec<PathBuf> = self
            .all_photos
            .borrow()
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.file_name()
                        .and_then(|n| n.to_str())
                        .map(|n| n.to_ascii_lowercase().contains(&q))
                        .unwrap_or(false)
            })
            .cloned()
            .collect();
        *self.filtered_photos.borrow_mut() = filtered;
        self.rebuild_gallery();
    }

    fn rebuild_gallery(self: &Rc<Self>) {
        for ch in self.flowbox.children() {
            self.flowbox.remove(&ch);
        }
        let photos = self.filtered_photos.borrow().clone();
        self.gallery_count_lbl.set_text(&format!(
            "{} photo{}",
            photos.len(),
            if photos.len() == 1 { "" } else { "s" }
        ));

        if photos.is_empty() {
            let empty_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
            empty_box.set_margin_top(48);
            let lbl = gtk::Label::new(Some(
                "No photos found in ~/Pictures. Use Open Photo or Open Folder to browse images.",
            ));
            lbl.style_context().add_class("mua-dim");
            empty_box.pack_start(&lbl, false, false, 0);
            self.flowbox.add(&empty_box);
            self.flowbox.show_all();
            return;
        }

        for (idx, path) in photos.iter().enumerate() {
            let btn = gtk::Button::new();
            btn.style_context().add_class("mua-tile");
            btn.set_size_request(176, 152);
            let vb = gtk::Box::new(gtk::Orientation::Vertical, 6);
            vb.set_halign(gtk::Align::Center);
            vb.set_valign(gtk::Align::Center);

            let thumb = if let Ok(pb) =
                gdk_pixbuf::Pixbuf::from_file_at_scale(path, 156, 108, true)
            {
                gtk::Image::from_pixbuf(Some(&pb))
            } else {
                let ic = gtk::Image::from_icon_name(Some("image-x-generic"), gtk::IconSize::Dialog);
                ic.set_pixel_size(48);
                ic
            };
            vb.pack_start(&thumb, true, true, 0);

            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Image");
            let lbl = gtk::Label::new(Some(name));
            lbl.set_ellipsize(pango::EllipsizeMode::End);
            lbl.set_max_width_chars(18);
            vb.pack_start(&lbl, false, false, 0);
            btn.add(&vb);
            btn.set_tooltip_text(Some(&path.to_string_lossy()));

            {
                let st = self.clone();
                btn.connect_clicked(move |_| {
                    st.open_index(idx);
                });
            }
            {
                let st = self.clone();
                let p_c = path.clone();
                btn.connect_button_press_event(move |_, ev| {
                    if ev.button() == 3 {
                        st.show_photo_context_menu(&p_c, idx);
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
            }
            self.flowbox.add(&btn);
        }
        self.flowbox.show_all();
    }

    fn open_file(self: &Rc<Self>, path: PathBuf) {
        if !path.is_file() {
            self.win.show_toast("Image file not found", 2500);
            return;
        }
        if let Some(parent) = path.parent() {
            *self.current_dir.borrow_mut() = Some(parent.to_path_buf());
        }
        self.rescan(None);
        let idx = self
            .filtered_photos
            .borrow()
            .iter()
            .position(|p| p == &path);
        if let Some(i) = idx {
            self.open_index(i);
        } else {
            self.all_photos.borrow_mut().insert(0, path.clone());
            self.apply_filter();
            self.open_index(0);
        }
    }

    fn open_index(self: &Rc<Self>, idx: usize) {
        let photos = self.filtered_photos.borrow();
        let Some(path) = photos.get(idx).cloned() else {
            return;
        };
        drop(photos);

        match gdk_pixbuf::Pixbuf::from_file(&path) {
            Ok(pb) => {
                self.current_idx.set(Some(idx));
                self.rotation.set(0);
                self.zoom.set(0.0); // Fit
                *self.current_pixbuf.borrow_mut() = Some(pb);
                self.lens_bar.select("viewer");
                self.render_current_image();
            }
            Err(e) => {
                self.win
                    .show_toast(&format!("Failed to load image: {e}"), 3000);
            }
        }
    }

    fn current_path(&self) -> Option<PathBuf> {
        let idx = self.current_idx.get()?;
        self.filtered_photos.borrow().get(idx).cloned()
    }

    fn render_current_image(&self) {
        let Some(orig) = self.current_pixbuf.borrow().clone() else {
            return;
        };
        let rot = match ((self.rotation.get() % 360) + 360) % 360 {
            90 => gdk_pixbuf::PixbufRotation::Clockwise,
            180 => gdk_pixbuf::PixbufRotation::Upsidedown,
            270 => gdk_pixbuf::PixbufRotation::Counterclockwise,
            _ => gdk_pixbuf::PixbufRotation::None,
        };
        let rotated = orig.rotate_simple(rot).unwrap_or(orig);
        let ow = rotated.width().max(1);
        let oh = rotated.height().max(1);

        let z = self.zoom.get();
        let (tw, th, zoom_pct) = if z <= 0.001 {
            let alloc = self.viewer_scroll.allocation();
            let aw = (alloc.width() - 28).max(320) as f64;
            let ah = (alloc.height() - 28).max(240) as f64;
            let scale = (aw / ow as f64).min(ah / oh as f64).min(1.0);
            (
                ((ow as f64 * scale).round() as i32).max(1),
                ((oh as f64 * scale).round() as i32).max(1),
                (scale * 100.0).round() as i32,
            )
        } else {
            (
                ((ow as f64 * z).round() as i32).max(1),
                ((oh as f64 * z).round() as i32).max(1),
                (z * 100.0).round() as i32,
            )
        };

        if let Some(scaled) = rotated.scale_simple(tw, th, gdk_pixbuf::InterpType::Bilinear) {
            self.viewer_img.set_from_pixbuf(Some(&scaled));
        } else {
            self.viewer_img.set_from_pixbuf(Some(&rotated));
        }

        if let Some(path) = self.current_path() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("Image");
            let size_str = std::fs::metadata(&path)
                .map(|m| format_bytes(m.len()))
                .unwrap_or_else(|_| "?".into());
            let total = self.filtered_photos.borrow().len();
            let idx = self.current_idx.get().unwrap_or(0) + 1;
            let zoom_lbl = if z <= 0.001 {
                format!("Fit ({zoom_pct}%)")
            } else {
                format!("{zoom_pct}%")
            };
            self.info_lbl.set_text(&format!(
                "{name}  •  {ow}×{oh}  •  {size_str}  •  {zoom_lbl}  •  {idx}/{total}"
            ));
        }
    }

    fn step(self: &Rc<Self>, delta: isize) {
        let len = self.filtered_photos.borrow().len();
        if len == 0 {
            return;
        }
        let cur = self.current_idx.get().unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        self.open_index(next);
    }

    fn zoom_by(&self, factor: f64) {
        let cur = self.zoom.get();
        let base = if cur <= 0.001 { 1.0 } else { cur };
        self.zoom.set((base * factor).clamp(0.1, 8.0));
        self.render_current_image();
    }

    fn zoom_fit(&self) {
        self.zoom.set(0.0);
        self.render_current_image();
    }

    fn rotate(&self, deg: i32) {
        self.rotation.set((self.rotation.get() + deg).rem_euclid(360));
        self.render_current_image();
    }

    fn toggle_slideshow(&self) {
        let next = !self.slideshow_active.get();
        self.slideshow_active.set(next);
        self.slideshow_btn
            .set_label(if next { "⏸ Pause" } else { "▶ Slideshow" });
        self.win.show_toast(
            if next {
                "Slideshow started (3s interval)"
            } else {
                "Slideshow paused"
            },
            2000,
        );
    }

    fn set_current_as_wallpaper(&self, path_override: Option<&Path>) {
        let target = path_override
            .map(PathBuf::from)
            .or_else(|| self.current_path());
        if let Some(p) = target {
            if set_wallpaper(&p) {
                self.win.show_toast("Desktop wallpaper updated", 2500);
            } else {
                self.win
                    .show_toast("Could not set wallpaper (gsettings unavailable)", 3000);
            }
        }
    }

    fn trash_photo(self: &Rc<Self>, path_override: Option<PathBuf>) {
        let Some(p) = path_override.or_else(|| self.current_path()) else {
            return;
        };
        let gfile = gio::File::for_path(&p);
        match gfile.trash(gio::Cancellable::NONE) {
            Ok(()) => {
                self.win.show_toast(
                    &format!(
                        "Moved {} to Trash",
                        p.file_name().and_then(|n| n.to_str()).unwrap_or("photo")
                    ),
                    2500,
                );
                let prev_idx = self.current_idx.get().unwrap_or(0);
                self.all_photos.borrow_mut().retain(|x| x != &p);
                self.apply_filter();
                let new_len = self.filtered_photos.borrow().len();
                if new_len == 0 {
                    self.current_idx.set(None);
                    *self.current_pixbuf.borrow_mut() = None;
                    self.viewer_img.clear();
                    self.info_lbl.set_text("No image loaded");
                    self.lens_bar.select("gallery");
                } else if self.stack.visible_child_name().as_deref() == Some("viewer") {
                    self.open_index(prev_idx.min(new_len - 1));
                }
            }
            Err(e) => {
                self.win
                    .show_toast(&format!("Failed to move to Trash: {e}"), 3000);
            }
        }
    }

    fn open_photo_dialog(self: &Rc<Self>) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Open Photo"),
            Some(&self.win.window),
            gtk::FileChooserAction::Open,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Open", gtk::ResponseType::Accept),
            ],
        );
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("Images"));
        for ext in IMAGE_EXTS {
            filter.add_pattern(&format!("*.{ext}"));
            filter.add_pattern(&format!("*.{}", ext.to_ascii_uppercase()));
        }
        dlg.add_filter(filter);
        let _ = dlg.set_current_folder(home_dir().join("Pictures"));
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(p) = dlg.filename() {
                self.open_file(p);
            }
        }
        dlg.close();
    }

    fn open_folder_dialog(self: &Rc<Self>) {
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Open Photo Folder"),
            Some(&self.win.window),
            gtk::FileChooserAction::SelectFolder,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Open", gtk::ResponseType::Accept),
            ],
        );
        let _ = dlg.set_current_folder(home_dir().join("Pictures"));
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(dir) = dlg.filename() {
                self.rescan(Some(dir));
                self.lens_bar.select("gallery");
                self.win.show_toast("Folder scanned", 2000);
            }
        }
        dlg.close();
    }

    fn show_photo_context_menu(self: &Rc<Self>, path: &Path, idx: usize) {
        let st1 = self.clone();
        let st2 = self.clone();
        let st3 = self.clone();
        let st4 = self.clone();
        let st5 = self.clone();
        let p_open = path.to_path_buf();
        let p_wall = path.to_path_buf();
        let p_trash = path.to_path_buf();

        let menu = build_context_menu(vec![
            Some((
                "View Photo".into(),
                Box::new(move || st1.open_index(idx)),
            )),
            Some((
                "Open in External App".into(),
                Box::new(move || open_uri(&p_open.to_string_lossy())),
            )),
            None,
            Some((
                "Rotate 90° CW".into(),
                Box::new(move || {
                    st2.open_index(idx);
                    st2.rotate(90);
                }),
            )),
            Some((
                "Rotate 90° CCW".into(),
                Box::new(move || {
                    st3.open_index(idx);
                    st3.rotate(-90);
                }),
            )),
            None,
            Some((
                "Set as Wallpaper".into(),
                Box::new(move || st4.set_current_as_wallpaper(Some(&p_wall))),
            )),
            Some((
                "Delete to Trash".into(),
                Box::new(move || st5.trash_photo(Some(p_trash.clone()))),
            )),
        ]);
        menu.popup_at_pointer(None);
    }
}

fn build_app(
    gtk_app: &gtk::Application,
    holder: &Rc<RefCell<Option<Rc<PhotosState>>>>,
    initial_file: Option<PathBuf>,
) {
    if let Some(existing) = holder.borrow().as_ref() {
        if let Some(p) = initial_file {
            existing.open_file(p);
        }
        existing.win.window.present();
        return;
    }

    let win = Rc::new(MuaWindow::new(gtk_app, "Photos", 1040, 680, 10.0));
    win.set_icon_name("unity-photos");

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);
    stack.set_transition_duration(140);
    win.content_area.pack_start(&stack, true, true, 0);

    // --- Gallery Page ---
    let gallery_vb = gtk::Box::new(gtk::Orientation::Vertical, 10);
    gallery_vb.set_border_width(14);

    let g_top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let gallery_count_lbl = gtk::Label::new(Some("Scanning ~/Pictures…"));
    gallery_count_lbl.style_context().add_class("mua-dim");
    let b_open_file = gtk::Button::with_label("Open Photo");
    b_open_file.style_context().add_class("mua-btn");
    let b_open_dir = gtk::Button::with_label("Open Folder");
    b_open_dir.style_context().add_class("mua-btn");
    let b_rescan = gtk::Button::with_label("↻ Rescan");
    b_rescan.style_context().add_class("mua-btn");
    g_top.pack_start(&gallery_count_lbl, false, false, 4);
    g_top.pack_end(&b_rescan, false, false, 0);
    g_top.pack_end(&b_open_dir, false, false, 0);
    g_top.pack_end(&b_open_file, false, false, 0);
    gallery_vb.pack_start(&g_top, false, false, 0);

    let g_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    g_scroll.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
    let flowbox = gtk::FlowBox::new();
    flowbox.set_valign(gtk::Align::Start);
    flowbox.set_max_children_per_line(12);
    flowbox.set_column_spacing(10);
    flowbox.set_row_spacing(10);
    flowbox.set_selection_mode(gtk::SelectionMode::None);
    g_scroll.add(&flowbox);
    gallery_vb.pack_start(&g_scroll, true, true, 0);
    stack.add_named(&gallery_vb, "gallery");

    // --- Viewer Page ---
    let viewer_vb = gtk::Box::new(gtk::Orientation::Vertical, 8);
    viewer_vb.set_border_width(10);

    let v_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let b_back = gtk::Button::with_label("← Gallery");
    b_back.style_context().add_class("mua-btn");
    let b_prev = gtk::Button::with_label("◀");
    b_prev.style_context().add_class("mua-btn");
    let b_next = gtk::Button::with_label("▶");
    b_next.style_context().add_class("mua-btn");
    let b_zout = gtk::Button::with_label("−");
    b_zout.style_context().add_class("mua-btn");
    let b_zfit = gtk::Button::with_label("Fit");
    b_zfit.style_context().add_class("mua-btn");
    let b_zin = gtk::Button::with_label("+");
    b_zin.style_context().add_class("mua-btn");
    let b_ccw = gtk::Button::with_label("↺");
    b_ccw.style_context().add_class("mua-btn");
    b_ccw.set_tooltip_text(Some("Rotate 90° CCW"));
    let b_cw = gtk::Button::with_label("↻");
    b_cw.style_context().add_class("mua-btn");
    b_cw.set_tooltip_text(Some("Rotate 90° CW"));
    let slideshow_btn = gtk::Button::with_label("▶ Slideshow");
    slideshow_btn.style_context().add_class("mua-btn");
    let b_wall = gtk::Button::with_label("Set Wallpaper");
    b_wall.style_context().add_class("mua-btn");
    b_wall.style_context().add_class("mua-btn-accent");
    let b_trash = gtk::Button::with_label("🗑 Trash");
    b_trash.style_context().add_class("mua-btn");

    for b in [&b_back, &b_prev, &b_next, &b_zout, &b_zfit, &b_zin, &b_ccw, &b_cw, &slideshow_btn] {
        v_bar.pack_start(b, false, false, 0);
    }
    v_bar.pack_end(&b_trash, false, false, 0);
    v_bar.pack_end(&b_wall, false, false, 0);
    viewer_vb.pack_start(&v_bar, false, false, 0);

    let viewer_scroll = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    let viewer_ev = gtk::EventBox::new();
    viewer_ev.set_visible_window(false);
    let viewer_img = gtk::Image::new();
    viewer_ev.add(&viewer_img);
    viewer_scroll.add(&viewer_ev);
    viewer_vb.pack_start(&viewer_scroll, true, true, 0);

    let info_lbl = gtk::Label::new(Some("Select a photo from Gallery"));
    info_lbl.style_context().add_class("mua-dim");
    info_lbl.set_xalign(0.0);
    viewer_vb.pack_end(&info_lbl, false, false, 2);
    stack.add_named(&viewer_vb, "viewer");

    let st_stack = stack.clone();
    let lens_bar = MuaLensBar::new(
        &[
            ("gallery", "Gallery", "view-grid-symbolic"),
            ("viewer", "Viewer", "image-x-generic-symbolic"),
        ],
        move |lid| st_stack.set_visible_child_name(lid),
    );
    win.set_lens_bar(&lens_bar);
    lens_bar.select("gallery");

    let state = Rc::new(PhotosState {
        win: win.clone(),
        stack: stack.clone(),
        lens_bar: lens_bar.clone(),
        flowbox,
        gallery_count_lbl,
        viewer_img,
        viewer_scroll: viewer_scroll.clone(),
        info_lbl,
        slideshow_btn: slideshow_btn.clone(),
        all_photos: RefCell::new(Vec::new()),
        filtered_photos: RefCell::new(Vec::new()),
        search_query: RefCell::new(String::new()),
        current_dir: RefCell::new(None),
        current_idx: Cell::new(None),
        current_pixbuf: RefCell::new(None),
        rotation: Cell::new(0),
        zoom: Cell::new(0.0),
        slideshow_active: Cell::new(false),
    });

    // Header search bar
    {
        let st = state.clone();
        let search = mua_search_bar("Filter photos…", move |q| {
            *st.search_query.borrow_mut() = q;
            st.apply_filter();
        });
        search.set_width_chars(22);
        win.header_right.pack_start(&search, false, false, 0);
    }

    // Connect buttons
    {
        let st = state.clone();
        b_open_file.connect_clicked(move |_| st.open_photo_dialog());
    }
    {
        let st = state.clone();
        b_open_dir.connect_clicked(move |_| st.open_folder_dialog());
    }
    {
        let st = state.clone();
        b_rescan.connect_clicked(move |_| {
            st.rescan(None);
            st.win.show_toast("Photo library rescanned", 1800);
        });
    }
    {
        let st = state.clone();
        b_back.connect_clicked(move |_| {
            st.slideshow_active.set(false);
            st.slideshow_btn.set_label("▶ Slideshow");
            st.lens_bar.select("gallery");
        });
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
        b_zout.connect_clicked(move |_| st.zoom_by(0.8));
    }
    {
        let st = state.clone();
        b_zfit.connect_clicked(move |_| st.zoom_fit());
    }
    {
        let st = state.clone();
        b_zin.connect_clicked(move |_| st.zoom_by(1.25));
    }
    {
        let st = state.clone();
        b_ccw.connect_clicked(move |_| st.rotate(-90));
    }
    {
        let st = state.clone();
        b_cw.connect_clicked(move |_| st.rotate(90));
    }
    {
        let st = state.clone();
        slideshow_btn.connect_clicked(move |_| st.toggle_slideshow());
    }
    {
        let st = state.clone();
        b_wall.connect_clicked(move |_| st.set_current_as_wallpaper(None));
    }
    {
        let st = state.clone();
        b_trash.connect_clicked(move |_| st.trash_photo(None));
    }

    // Viewer right-click context menu
    {
        let st = state.clone();
        viewer_ev.connect_button_press_event(move |_, ev| {
            if ev.button() == 3 {
                if let (Some(p), Some(i)) = (st.current_path(), st.current_idx.get()) {
                    st.show_photo_context_menu(&p, i);
                    return glib::Propagation::Stop;
                }
            }
            glib::Propagation::Proceed
        });
    }

    // Keyboard shortcuts in viewer
    {
        let st = state.clone();
        win.window.connect_key_press_event(move |_, ev| {
            if st.stack.visible_child_name().as_deref() != Some("viewer") {
                return glib::Propagation::Proceed;
            }
            match ev.keyval() {
                gdk::keys::constants::Left => {
                    st.step(-1);
                    glib::Propagation::Stop
                }
                gdk::keys::constants::Right => {
                    st.step(1);
                    glib::Propagation::Stop
                }
                gdk::keys::constants::Escape => {
                    st.slideshow_active.set(false);
                    st.lens_bar.select("gallery");
                    glib::Propagation::Stop
                }
                gdk::keys::constants::plus | gdk::keys::constants::equal => {
                    st.zoom_by(1.25);
                    glib::Propagation::Stop
                }
                gdk::keys::constants::minus => {
                    st.zoom_by(0.8);
                    glib::Propagation::Stop
                }
                gdk::keys::constants::_0 => {
                    st.zoom_fit();
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        });
    }

    // Slideshow timer
    {
        let st_w = Rc::downgrade(&state);
        glib::timeout_add_local(Duration::from_secs(3), move || {
            let Some(st) = st_w.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if st.slideshow_active.get()
                && st.stack.visible_child_name().as_deref() == Some("viewer")
            {
                st.step(1);
            }
            glib::ControlFlow::Continue
        });
    }

    // Global Menu (_Photo, _View, _Help)
    {
        let s1 = state.clone();
        let s2 = state.clone();
        let s3 = state.clone();
        let s4 = state.clone();
        let wq = win.window.clone();
        win.add_menu(
            gtk_app,
            "_Photo",
            vec![
                MuaMenuItem::action("_Open Photo…", "open-photo", Some("<Control>o"), move || {
                    s1.open_photo_dialog()
                }),
                MuaMenuItem::action(
                    "Open _Folder…",
                    "open-folder",
                    Some("<Control><Shift>o"),
                    move || s2.open_folder_dialog(),
                ),
                MuaMenuItem::Separator,
                MuaMenuItem::action("Set as _Wallpaper", "set-wallpaper", None, move || {
                    s3.set_current_as_wallpaper(None)
                }),
                MuaMenuItem::action("Delete to _Trash", "delete-trash", None, move || {
                    s4.trash_photo(None)
                }),
                MuaMenuItem::Separator,
                MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || wq.close()),
            ],
        );

        let lb1 = lens_bar.clone();
        let lb2 = lens_bar.clone();
        let sv1 = state.clone();
        let sv2 = state.clone();
        let sv3 = state.clone();
        let sv4 = state.clone();
        let sv5 = state.clone();
        let sv6 = state.clone();
        win.add_menu(
            gtk_app,
            "_View",
            vec![
                MuaMenuItem::action("_Gallery", "view-gallery", Some("<Control>1"), move || {
                    lb1.select("gallery")
                }),
                MuaMenuItem::action("_Viewer", "view-single", Some("<Control>2"), move || {
                    lb2.select("viewer")
                }),
                MuaMenuItem::Separator,
                MuaMenuItem::action("Zoom _In", "zoom-in", Some("<Control>plus"), move || {
                    sv1.zoom_by(1.25)
                }),
                MuaMenuItem::action("Zoom _Out", "zoom-out", Some("<Control>minus"), move || {
                    sv2.zoom_by(0.8)
                }),
                MuaMenuItem::action("Zoom _Fit", "zoom-fit", Some("<Control>0"), move || {
                    sv3.zoom_fit()
                }),
                MuaMenuItem::Separator,
                MuaMenuItem::action(
                    "Rotate 90° _CW",
                    "rot-cw",
                    Some("<Control>r"),
                    move || sv4.rotate(90),
                ),
                MuaMenuItem::action("Rotate 90° _CCW", "rot-ccw", None, move || {
                    sv5.rotate(-90)
                }),
                MuaMenuItem::action("_Slideshow", "slideshow", Some("F5"), move || {
                    sv6.toggle_slideshow()
                }),
            ],
        );

        let w_ab = win.clone();
        win.add_menu(
            gtk_app,
            "_Help",
            vec![MuaMenuItem::action("_About Photos", "about", None, move || {
                show_mua_dialog(
                    &w_ab.window,
                    &w_ab.chameleon,
                    "Photos 7.8 (Rust MUA)",
                    "Native Rust Modern Unity App Photos Gallery & Image Viewer with live Chameleon Glass, zoom/rotate, slideshow, wallpaper setter, and Trash support.",
                );
            })],
        );
    }

    *holder.borrow_mut() = Some(state.clone());
    win.show_all();

    if let Some(p) = initial_file {
        state.open_file(p);
    } else {
        state.rescan(None);
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Photos");
    app.app.set_flags(gio::ApplicationFlags::HANDLES_OPEN);

    let holder: Rc<RefCell<Option<Rc<PhotosState>>>> = Rc::new(RefCell::new(None));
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
