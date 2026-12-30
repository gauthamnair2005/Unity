//! `mua-widgets` — Declarative Rust Modern Unity App (MUA) UI Component Library.
//!
//! Delivers **100% identical** Unity 7.8 Chameleon Blurred Glass appearance and interaction
//! patterns as the Python `mua` SDK so apps can be gradually migrated to Rust (and from
//! XWayland to Native Wayland via `mua-wayland`) with zero visual or behavioral differences.

pub use mua_chameleon::ChameleonEngine;
pub use mua_theme::{
    install_mua_css, paint_mua_glass, reload_mua_css, resolve_mua_stylesheet_path,
    update_mua_accent_css, MUA_STYLESHEET_DEFAULT,
};
pub use mua_wayland::DisplayBackend;

use gdk::prelude::*;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

fn find_unity_asset(filename: &str) -> Option<String> {
    for dir in [mua_theme::UNITY_ICON_DIR, "/usr/share/unity/icons"] {
        let p = Path::new(dir).join(filename);
        if p.is_file() {
            return Some(p.to_string_lossy().into_owned());
        }
    }
    None
}

fn load_pixbuf_scaled(path: &str, size: i32) -> Option<gdk_pixbuf::Pixbuf> {
    if !path.is_empty() && Path::new(path).is_file() {
        gdk_pixbuf::Pixbuf::from_file_at_scale(path, size, size, true).ok()
    } else {
        None
    }
}

/// Authentic Unity 7 Dash window control button rendered directly from Unity's
/// `{close,minimize,maximize,unmaximize}_dash{,_prelight,_pressed}.svg` assets
/// inside a borderless `EventBox` (zero GTK button padding bloat, exact 19px Dash look).
#[derive(Clone)]
pub struct MuaDashButton {
    pub widget: gtk::EventBox,
    img: gtk::Image,
    size: i32,
    normal: Rc<RefCell<Option<gdk_pixbuf::Pixbuf>>>,
    prelight: Rc<RefCell<Option<gdk_pixbuf::Pixbuf>>>,
    pressed_pb: Rc<RefCell<Option<gdk_pixbuf::Pixbuf>>>,
    fallback_icon: Rc<RefCell<String>>,
    hovered: Rc<Cell<bool>>,
    pressed: Rc<Cell<bool>>,
}

impl MuaDashButton {
    pub fn new<F: Fn() + 'static>(kind: &str, tooltip: &str, size: i32, on_click: F) -> Self {
        let ev = gtk::EventBox::new();
        ev.set_visible_window(false);
        ev.set_above_child(true);
        if !tooltip.is_empty() {
            ev.set_tooltip_text(Some(tooltip));
        }

        let img = gtk::Image::new();
        ev.add(&img);

        let btn = Self {
            widget: ev.clone(),
            img,
            size,
            normal: Rc::new(RefCell::new(None)),
            prelight: Rc::new(RefCell::new(None)),
            pressed_pb: Rc::new(RefCell::new(None)),
            fallback_icon: Rc::new(RefCell::new(String::new())),
            hovered: Rc::new(Cell::new(false)),
            pressed: Rc::new(Cell::new(false)),
        };
        btn.set_kind(kind);

        ev.add_events(
            gdk::EventMask::ENTER_NOTIFY_MASK
                | gdk::EventMask::LEAVE_NOTIFY_MASK
                | gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK,
        );

        {
            let b = btn.clone();
            ev.connect_enter_notify_event(move |_, _| {
                b.hovered.set(true);
                b.refresh();
                glib::Propagation::Proceed
            });
        }
        {
            let b = btn.clone();
            ev.connect_leave_notify_event(move |_, _| {
                b.hovered.set(false);
                b.pressed.set(false);
                b.refresh();
                glib::Propagation::Proceed
            });
        }
        {
            let b = btn.clone();
            ev.connect_button_press_event(move |_, e| {
                if e.button() == 1 {
                    b.pressed.set(true);
                    b.refresh();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let b = btn.clone();
            ev.connect_button_release_event(move |_, e| {
                if e.button() == 1 {
                    let was_pressed = b.pressed.replace(false);
                    b.refresh();
                    if was_pressed && b.hovered.get() {
                        on_click();
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }

        btn
    }

    pub fn set_kind(&self, kind: &str) {
        let fallback = match kind {
            "close" => "window-close-symbolic",
            "minimize" => "window-minimize-symbolic",
            "unmaximize" => "window-restore-symbolic",
            _ => "window-maximize-symbolic",
        };
        *self.fallback_icon.borrow_mut() = fallback.to_string();
        *self.normal.borrow_mut() = find_unity_asset(&format!("{kind}_dash.svg"))
            .and_then(|p| load_pixbuf_scaled(&p, self.size));
        *self.prelight.borrow_mut() = find_unity_asset(&format!("{kind}_dash_prelight.svg"))
            .and_then(|p| load_pixbuf_scaled(&p, self.size));
        *self.pressed_pb.borrow_mut() = find_unity_asset(&format!("{kind}_dash_pressed.svg"))
            .and_then(|p| load_pixbuf_scaled(&p, self.size));
        self.refresh();
    }

    fn refresh(&self) {
        let pb = if self.pressed.get() {
            self.pressed_pb.borrow().clone().or_else(|| self.normal.borrow().clone())
        } else if self.hovered.get() {
            self.prelight.borrow().clone().or_else(|| self.normal.borrow().clone())
        } else {
            self.normal.borrow().clone()
        };
        if let Some(p) = pb {
            self.img.set_from_pixbuf(Some(&p));
        } else {
            let fb = self.fallback_icon.borrow().clone();
            self.img.set_from_icon_name(Some(&fb), gtk::IconSize::Menu);
            self.img.set_pixel_size(self.size);
        }
    }
}

/// Load a crisp icon widget from a file path, GIcon string, or theme icon name.
pub fn load_icon_widget(icon_name: &str, size: i32) -> gtk::Image {
    let trimmed = icon_name.trim();
    if !trimmed.is_empty() {
        if Path::new(trimmed).is_file() {
            if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file_at_scale(trimmed, size, size, true) {
                return gtk::Image::from_pixbuf(Some(&pb));
            }
        }
        if let Ok(gicon) = gio::Icon::for_string(trimmed) {
            let img = gtk::Image::from_gicon(&gicon, gtk::IconSize::Menu);
            img.set_pixel_size(size);
            return img;
        }
    }
    let img = gtk::Image::from_icon_name(
        Some(if trimmed.is_empty() { "application-x-executable" } else { trimmed }),
        gtk::IconSize::Menu,
    );
    img.set_pixel_size(size);
    img
}

/// Menu item descriptor for Unity 7.8 Global Menu & Alt HUD (`MuaWindow::add_menu`).
pub enum MuaMenuItem {
    Action {
        label: String,
        action_id: String,
        accel: Option<String>,
        callback: Box<dyn Fn()>,
    },
    Separator,
}

impl MuaMenuItem {
    pub fn action<F: Fn() + 'static>(label: &str, action_id: &str, accel: Option<&str>, cb: F) -> Self {
        Self::Action {
            label: label.to_string(),
            action_id: action_id.to_string(),
            accel: accel.map(|s| s.to_string()),
            callback: Box::new(cb),
        }
    }
}

/// Top-level MUA application wrapper matching `MuaApplication(app_id)`.
pub struct MuaApplication {
    pub app: gtk::Application,
}

impl MuaApplication {
    pub fn new(app_id: &str) -> Self {
        let app = gtk::Application::new(Some(app_id), gio::ApplicationFlags::FLAGS_NONE);
        Self { app }
    }

    pub fn run_with<F>(&self, on_activate: F) -> glib::ExitCode
    where
        F: Fn(&gtk::Application) + 'static,
    {
        self.app.connect_activate(move |app| {
            on_activate(app);
        });
        self.app.run()
    }
}

/// Main Chameleon Blurred Glass window with authentic Unity Dash SVG controls,
/// drag-move header, Top Panel merge, cubic ease-out fade-in, toast overlay, and bottom lens slot.
pub struct MuaWindow {
    pub window: gtk::ApplicationWindow,
    pub chameleon: ChameleonEngine,
    pub header_right: gtk::Box,
    pub content_area: gtk::Box,
    pub lens_slot: gtk::Box,
    toast_label: gtk::Label,
    toast_id: Rc<Cell<u32>>,
    menubar: gio::Menu,
}

impl MuaWindow {
    pub fn new(app: &gtk::Application, title: &str, width: i32, height: i32, radius: f64) -> Self {
        let chameleon = ChameleonEngine::new();
        install_mua_css(Some(&chameleon.accent_hex()));

        let window = gtk::ApplicationWindow::new(app);
        window.set_title(title);
        window.set_default_size(width, height);
        window.set_position(gtk::WindowPosition::Center);
        window.set_decorated(false);
        window.set_app_paintable(true);
        window.style_context().add_class("mua-window");

        let sync_contrast = |w: &gtk::ApplicationWindow, ch: &ChameleonEngine| {
            let (r, g, b) = ch.rgb();
            let lum = 0.2126 * r + 0.7152 * g + 0.0722 * b;
            let sc = w.style_context();
            if lum > 0.50 {
                sc.add_class("mua-light");
            } else {
                sc.remove_class("mua-light");
            }
        };
        sync_contrast(&window, &chameleon);

        if let Some(screen) = gtk::prelude::WidgetExt::screen(&window) {
            if let Some(visual) = screen.rgba_visual() {
                window.set_visual(Some(&visual));
            }
        }

        let overlay = gtk::Overlay::new();
        let root_vbox = gtk::Box::new(gtk::Orientation::Vertical, 0);
        overlay.add(&root_vbox);
        window.add(&overlay);

        // Authentic Unity 7 Dash frameless glass control bar
        // (windowed only; merges into Unity 7.8 Top Panel when maximized/fullscreen!)
        let header_ev = gtk::EventBox::new();
        header_ev.set_visible_window(false);
        let header = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.style_context().add_class("mua-header");
        header_ev.add(&header);

        // Unity 7 Dash left-side window controls (exact 3px Dash spacing, 19x19 Dash SVGs)
        let btn_row = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        btn_row.set_valign(gtk::Align::Center);

        let btn_close = {
            let w = window.clone();
            MuaDashButton::new("close", "Close", 19, move || w.close())
        };
        let btn_min = {
            let w = window.clone();
            MuaDashButton::new("minimize", "Minimize", 19, move || w.iconify())
        };
        let btn_max = {
            let w = window.clone();
            MuaDashButton::new("maximize", "Maximize (F11)", 19, move || {
                if w.is_maximized() {
                    w.unmaximize();
                } else {
                    w.maximize();
                }
            })
        };

        btn_row.pack_start(&btn_close.widget, false, false, 0);
        btn_row.pack_start(&btn_min.widget, false, false, 0);
        btn_row.pack_start(&btn_max.widget, false, false, 0);
        header.pack_start(&btn_row, false, false, 0);

        let title_lbl = gtk::Label::new(Some(title));
        title_lbl.style_context().add_class("mua-header-title");
        title_lbl.set_margin_start(6);
        title_lbl.set_xalign(0.0);
        title_lbl.set_ellipsize(pango::EllipsizeMode::End);
        header.pack_start(&title_lbl, false, false, 0);

        let header_right = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        header.pack_end(&header_right, false, false, 0);

        // Drag-to-move and double-click maximize on header
        {
            let w = window.clone();
            header_ev.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    if ev.event_type() == gdk::EventType::DoubleButtonPress {
                        if w.is_maximized() { w.unmaximize(); } else { w.maximize(); }
                    } else {
                        let (rx, ry) = ev.root();
                        w.begin_move_drag(1, rx as i32, ry as i32, ev.time());
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }

        // Native Unity 7 panel-merge on maximize / fullscreen:
        // hide in-window titlebar & controls because Unity's Chameleon Glass Top Panel
        // takes over title + Dash buttons + Global Menu!
        let is_max_state = Rc::new(Cell::new(false));
        {
            let hev = header_ev.clone();
            let bmax = btn_max.clone();
            let ch = chameleon.clone();
            let max_flag = is_max_state.clone();
            window.connect_window_state_event(move |w, ev| {
                let is_max = ev
                    .new_window_state()
                    .intersects(gdk::WindowState::MAXIMIZED | gdk::WindowState::FULLSCREEN);
                if is_max != max_flag.get() {
                    max_flag.set(is_max);
                    if is_max {
                        hev.hide();
                    } else {
                        hev.show_all();
                    }
                    bmax.set_kind(if is_max { "unmaximize" } else { "maximize" });
                    if w.is_realized() {
                        mua_wayland::apply_mua_glass_hint(
                            w,
                            ch.glass_enabled(),
                            if is_max { 0 } else { radius as u32 },
                        );
                    }
                    w.queue_draw();
                }
                glib::Propagation::Proceed
            });
        }
        // F11 toggles maximize/unmaximize (matching Python MUA SDK)
        window.connect_key_press_event(|w, ev| {
            if ev.keyval() == gdk::keys::constants::F11 {
                if w.is_maximized() {
                    w.unmaximize();
                } else {
                    w.maximize();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });

        root_vbox.pack_start(&header_ev, false, false, 0);

        let content_area = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root_vbox.pack_start(&content_area, true, true, 0);

        let lens_slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        root_vbox.pack_end(&lens_slot, false, false, 0);

        // Floating toast pill overlay
        let toast_label = gtk::Label::new(None);
        toast_label.style_context().add_class("mua-toast");
        toast_label.set_halign(gtk::Align::Center);
        toast_label.set_valign(gtk::Align::End);
        toast_label.set_margin_bottom(58);
        toast_label.set_no_show_all(true);
        overlay.add_overlay(&toast_label);

        // GPU Chameleon Glass surface draw + X11/Wayland hint registration
        {
            let ch = chameleon.clone();
            let max_flag = is_max_state.clone();
            window.connect_realize(move |w| {
                let r = if max_flag.get() || w.is_maximized() { 0 } else { radius as u32 };
                mua_wayland::apply_mua_glass_hint(w, ch.glass_enabled(), r);
            });
        }
        {
            let ch = chameleon.clone();
            let max_flag = is_max_state.clone();
            window.connect_draw(move |w, cr| {
                let alloc = w.allocation();
                let maxed = max_flag.get() || w.is_maximized();
                let r = if maxed { 0.0 } else { radius };
                paint_mua_glass(cr, alloc.width() as f64, alloc.height() as f64, &ch, r, !maxed);
                glib::Propagation::Proceed
            });
        }
        // Live Chameleon & accent updates without restart
        {
            let w = window.clone();
            let max_flag = is_max_state.clone();
            chameleon.connect_changed(move |ch| {
                update_mua_accent_css(&ch.accent_hex());
                sync_contrast(&w, ch);
                if w.is_realized() {
                    let r = if max_flag.get() || w.is_maximized() { 0 } else { radius as u32 };
                    mua_wayland::apply_mua_glass_hint(&w, ch.glass_enabled(), r);
                }
                w.queue_draw();
            });
        }

        // Smooth cubic ease-out open animation
        {
            let ch = chameleon.clone();
            let animated = Rc::new(Cell::new(false));
            window.connect_map(move |w| {
                if animated.replace(true) || !ch.animations_enabled() {
                    return;
                }
                let dur_ms = ch.animation_duration_ms().max(80) as f64;
                let start = Instant::now();
                let w_weak = w.downgrade();
                w.set_opacity(0.08);
                glib::timeout_add_local(Duration::from_millis(16), move || {
                    let Some(win) = w_weak.upgrade() else {
                        return glib::ControlFlow::Break;
                    };
                    if !win.is_visible() {
                        win.set_opacity(1.0);
                        return glib::ControlFlow::Break;
                    }
                    let t = (start.elapsed().as_secs_f64() * 1000.0 / dur_ms).clamp(0.0, 1.0);
                    let ease = 1.0 - (1.0 - t).powi(3);
                    win.set_opacity(0.08 + 0.92 * ease);
                    if t >= 1.0 {
                        win.set_opacity(1.0);
                        glib::ControlFlow::Break
                    } else {
                        glib::ControlFlow::Continue
                    }
                });
            });
        }

        let menubar = gio::Menu::new();
        app.set_menubar(Some(&menubar));

        Self {
            window,
            chameleon,
            header_right,
            content_area,
            lens_slot,
            toast_label,
            toast_id: Rc::new(Cell::new(0)),
            menubar,
        }
    }

    pub fn set_icon_name(&self, icon: &str) {
        self.window.set_icon_name(Some(icon));
    }

    /// Register a Unity Global Menu / Alt HUD submenu with keyboard accelerators.
    pub fn add_menu(&self, app: &gtk::Application, title: &str, items: Vec<MuaMenuItem>) {
        let submenu = gio::Menu::new();
        let mut section = gio::Menu::new();
        let mut has_items = false;

        for item in items {
            match item {
                MuaMenuItem::Separator => {
                    if has_items {
                        submenu.append_section(None, &section);
                        section = gio::Menu::new();
                        has_items = false;
                    }
                }
                MuaMenuItem::Action { label, action_id, accel, callback } => {
                    let act = gio::SimpleAction::new(&action_id, None);
                    act.connect_activate(move |_, _| callback());
                    app.add_action(&act);
                    let detailed = format!("app.{action_id}");
                    let mi = gio::MenuItem::new(Some(&label), Some(&detailed));
                    if let Some(acc) = accel {
                        app.set_accels_for_action(&detailed, &[acc.as_str()]);
                        mi.set_attribute_value("accel", Some(&acc.to_variant()));
                    }
                    section.append_item(&mi);
                    has_items = true;
                }
            }
        }
        if has_items {
            submenu.append_section(None, &section);
        }
        self.menubar.append_submenu(Some(title), &submenu);
        app.set_menubar(Some(&self.menubar));
    }

    pub fn set_lens_bar(&self, bar: &MuaLensBar) {
        for ch in self.lens_slot.children() {
            self.lens_slot.remove(&ch);
        }
        self.lens_slot.pack_start(&bar.container, true, true, 0);
        bar.container.show_all();
    }

    pub fn show_toast(&self, msg: &str, duration_ms: u64) {
        self.toast_label.set_text(msg);
        self.toast_label.show();
        let next_gen = self.toast_id.get().wrapping_add(1);
        self.toast_id.set(next_gen);
        let lbl = self.toast_label.clone();
        let gen_ref = self.toast_id.clone();
        glib::timeout_add_local_once(Duration::from_millis(duration_ms), move || {
            if gen_ref.get() == next_gen {
                lbl.hide();
            }
        });
    }

    pub fn show_all(&self) {
        self.window.show_all();
    }
}

/// Translucent frosted glass container card (`MuaGlassCard`).
pub struct MuaGlassCard {
    pub widget: gtk::Box,
}

impl MuaGlassCard {
    pub fn new(spacing: i32) -> Self {
        let widget = gtk::Box::new(gtk::Orientation::Vertical, spacing);
        widget.style_context().add_class("mua-card");
        Self { widget }
    }
}

/// Section header with symbolic icon (`MuaSectionHeader`).
pub fn mua_section_header(title: &str, icon_name: Option<&str>) -> gtk::Box {
    let hb = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    hb.style_context().add_class("mua-section-header");
    if let Some(ic) = icon_name {
        let img = gtk::Image::from_icon_name(Some(ic), gtk::IconSize::Menu);
        img.set_pixel_size(16);
        hb.pack_start(&img, false, false, 0);
    }
    let lbl = gtk::Label::new(Some(title));
    lbl.set_xalign(0.0);
    hb.pack_start(&lbl, true, true, 0);
    hb
}

/// Authentic Dash search entry (`MuaSearchBar`).
pub fn mua_search_bar<F: Fn(String) + 'static>(placeholder: &str, on_changed: F) -> gtk::Entry {
    let entry = gtk::Entry::new();
    entry.set_placeholder_text(Some(placeholder));
    entry.style_context().add_class("mua-search");
    entry.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some("system-search-symbolic"));
    entry.connect_changed(move |e| on_changed(e.text().to_string()));
    entry
}

/// MUA Glass Switch Row (`MuaSwitchRow`).
pub fn mua_switch_row<F: Fn(bool) + 'static>(title: &str, subtitle: &str, active: bool, on_toggle: F) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let vb = gtk::Box::new(gtk::Orientation::Vertical, 2);
    let lbl = gtk::Label::new(Some(title));
    lbl.set_xalign(0.0);
    vb.pack_start(&lbl, false, false, 0);
    if !subtitle.is_empty() {
        let sub = gtk::Label::new(None);
        sub.set_xalign(0.0);
        sub.style_context().add_class("mua-dim");
        sub.set_markup(&format!("<small>{}</small>", glib::markup_escape_text(subtitle)));
        vb.pack_start(&sub, false, false, 0);
    }
    row.pack_start(&vb, true, true, 0);

    let sw = gtk::Switch::new();
    sw.set_valign(gtk::Align::Center);
    sw.set_active(active);
    sw.style_context().add_class("mua-switch");
    sw.connect_active_notify(move |s| on_toggle(s.is_active()));
    row.pack_end(&sw, false, false, 0);
    row
}

/// MUA Glass Slider Row (`MuaSliderRow`).
pub fn mua_slider_row<F: Fn(f64) + 'static>(
    title: &str,
    min: f64,
    max: f64,
    step: f64,
    value: f64,
    on_change: F,
) -> gtk::Box {
    let vb = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let lbl = gtk::Label::new(Some(title));
    lbl.set_xalign(0.0);
    let val_lbl = gtk::Label::new(Some(&format!("{:.0}", value)));
    val_lbl.style_context().add_class("mua-dim");
    top.pack_start(&lbl, true, true, 0);
    top.pack_end(&val_lbl, false, false, 0);
    vb.pack_start(&top, false, false, 0);

    let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, max, step);
    scale.set_draw_value(false);
    scale.set_value(value);
    scale.style_context().add_class("mua-slider");
    scale.connect_value_changed(move |sc| {
        let v = sc.value();
        val_lbl.set_text(&format!("{:.0}", v));
        on_change(v);
    });
    vb.pack_start(&scale, false, false, 0);
    vb
}

/// Clickable Dash glass tile (`MuaTile`).
pub fn mua_tile<F: Fn() + 'static>(title: &str, subtitle: &str, icon_name: &str, on_click: F) -> gtk::Button {
    let btn = gtk::Button::new();
    btn.style_context().add_class("mua-tile");
    let vb = gtk::Box::new(gtk::Orientation::Vertical, 5);
    vb.set_halign(gtk::Align::Center);
    vb.set_valign(gtk::Align::Center);
    let img = gtk::Image::from_icon_name(Some(icon_name), gtk::IconSize::Dialog);
    img.set_pixel_size(32);
    vb.pack_start(&img, false, false, 0);
    let t = gtk::Label::new(None);
    t.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(title)));
    t.set_ellipsize(pango::EllipsizeMode::End);
    vb.pack_start(&t, false, false, 0);
    if !subtitle.is_empty() {
        let s = gtk::Label::new(None);
        s.style_context().add_class("mua-dim");
        s.set_markup(&format!("<small>{}</small>", glib::markup_escape_text(subtitle)));
        s.set_ellipsize(pango::EllipsizeMode::End);
        vb.pack_start(&s, false, false, 0);
    }
    btn.add(&vb);
    btn.connect_clicked(move |_| on_click());
    btn
}

/// Authentic Unity Dash white downward triangle pip above the active Lens icon.
struct DashLensPip {
    area: gtk::DrawingArea,
    active: Rc<Cell<bool>>,
}

impl DashLensPip {
    fn new() -> Self {
        let area = gtk::DrawingArea::new();
        area.set_size_request(14, 7);
        area.set_halign(gtk::Align::Center);
        let active = Rc::new(Cell::new(false));
        let act_c = active.clone();
        area.connect_draw(move |w, cr| {
            if !act_c.get() {
                return glib::Propagation::Proceed;
            }
            let cx = w.allocated_width() as f64 / 2.0;
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
            cr.move_to(cx - 5.0, 0.5);
            cr.line_to(cx + 5.0, 0.5);
            cr.line_to(cx, 6.0);
            cr.close_path();
            let _ = cr.fill();
            glib::Propagation::Proceed
        });
        Self { area, active }
    }

    fn set_active(&self, active: bool) {
        self.active.set(active);
        self.area.queue_draw();
    }
}

/// Authentic Unity 7 Dash Bottom Lens Bar (`MuaLensBar`) with white active triangle pip.
#[derive(Clone)]
pub struct MuaLensBar {
    pub container: gtk::Box,
    buttons: Rc<RefCell<HashMap<String, (gtk::Button, Rc<DashLensPip>)>>>,
    on_select: Rc<dyn Fn(&str)>,
}

impl MuaLensBar {
    pub fn new<F: Fn(&str) + 'static>(lenses: &[(&str, &str, &str)], on_select: F) -> Self {
        let container = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        container.style_context().add_class("mua-lens-bar");
        let inner = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        inner.set_halign(gtk::Align::Center);
        container.pack_start(&inner, true, true, 0);

        let buttons: Rc<RefCell<HashMap<String, (gtk::Button, Rc<DashLensPip>)>>> =
            Rc::new(RefCell::new(HashMap::new()));
        let on_sel: Rc<dyn Fn(&str)> = Rc::new(on_select);

        let bar = Self {
            container,
            buttons: buttons.clone(),
            on_select: on_sel.clone(),
        };

        for &(lid, title, icon) in lenses {
            let btn = gtk::Button::new();
            btn.style_context().add_class("mua-lens-btn");
            btn.set_tooltip_text(Some(title));

            let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
            col.set_halign(gtk::Align::Center);
            let pip = Rc::new(DashLensPip::new());
            col.pack_start(&pip.area, false, false, 0);

            let hb = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            hb.set_halign(gtk::Align::Center);
            let img = gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Menu);
            img.set_pixel_size(18);
            hb.pack_start(&img, false, false, 0);
            hb.pack_start(&gtk::Label::new(Some(title)), false, false, 0);
            col.pack_start(&hb, false, false, 0);

            btn.add(&col);
            inner.pack_start(&btn, false, false, 0);
            buttons.borrow_mut().insert(lid.to_string(), (btn.clone(), pip));

            let bar_c = bar.clone();
            let cb_c = on_sel.clone();
            let id_owned = lid.to_string();
            btn.connect_clicked(move |_| {
                bar_c.set_active(&id_owned);
                cb_c(&id_owned);
            });
        }

        if let Some(&(first_id, _, _)) = lenses.first() {
            bar.set_active(first_id);
        }
        bar
    }

    pub fn select(&self, lid: &str) {
        self.set_active(lid);
        (self.on_select)(lid);
    }

    pub fn set_active(&self, lid: &str) {
        for (k, (btn, pip)) in self.buttons.borrow().iter() {
            let is_sel = k == lid;
            let sc = btn.style_context();
            if is_sel {
                sc.add_class("mua-lens-active");
            } else {
                sc.remove_class("mua-lens-active");
            }
            pip.set_active(is_sel);
        }
    }
}

/// Frameless Chameleon Glass modal dialog matching Unity's Shutdown Prompt (`MuaDialog`).
pub fn show_mua_dialog(parent: &gtk::ApplicationWindow, chameleon: &ChameleonEngine, title: &str, message: &str) {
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
        mua_wayland::apply_mua_glass_hint_window(w, ch_r.glass_enabled(), 10);
    });
    let ch_d = chameleon.clone();
    dlg.connect_draw(move |w, cr| {
        let a = w.allocation();
        paint_mua_glass(cr, a.width() as f64, a.height() as f64, &ch_d, 10.0, true);
        glib::Propagation::Proceed
    });

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 12);
    vb.set_border_width(20);
    let t = gtk::Label::new(None);
    t.set_markup(&format!("<span size='large'><b>{}</b></span>", glib::markup_escape_text(title)));
    vb.pack_start(&t, false, false, 0);

    let m = gtk::Label::new(Some(message));
    m.set_line_wrap(true);
    m.set_max_width_chars(44);
    m.style_context().add_class("mua-dim");
    vb.pack_start(&m, false, false, 0);

    let ok = gtk::Button::with_label("Close");
    ok.style_context().add_class("mua-btn");
    ok.style_context().add_class("mua-btn-accent");
    ok.set_halign(gtk::Align::Center);
    let d_c = dlg.clone();
    ok.connect_clicked(move |_| d_c.close());
    vb.pack_start(&ok, false, false, 4);

    dlg.add(&vb);
    dlg.show_all();
}
