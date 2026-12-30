//! Home, Appearance & Wallpaper, and Unity Tweaks pages for `unity-control-center`.

use crate::sys;
use mua_sdk::prelude::*;
use std::cell::RefCell;
use std::f64::consts::PI;
use std::path::PathBuf;
use std::rc::Rc;

fn page_meta(id: &str) -> (&'static str, &'static str, &'static str) {
    match id {
        "appearance" => ("Appearance", "Wallpaper & Chameleon", "preferences-desktop-wallpaper-symbolic"),
        "tweaks" => ("Unity Tweaks", "Launcher, Panel & Touchpad", "preferences-desktop-symbolic"),
        "display" => ("Displays", "Resolution & Night Light", "video-display-symbolic"),
        "sound" => ("Sound", "Volume, Output & Mic", "audio-volume-high-symbolic"),
        "network" => ("Network & BT", "Wi-Fi, Wired & Bluetooth", "network-wireless-symbolic"),
        "power" => ("Power", "Battery & Performance", "battery-good-symbolic"),
        "users" => ("Users & Profile", "Avatar, Name & Password", "avatar-default-symbolic"),
        "default-apps" => ("Default Apps", "Browser, Mail & Media", "preferences-desktop-default-applications-symbolic"),
        "accounts" => ("Online Accounts", "IMAP, CalDAV & Cloud", "mail-unread-symbolic"),
        "accessibility" => ("Accessibility", "OSK, Text & Contrast", "preferences-desktop-accessibility-symbolic"),
        "info" => ("Details", "OS, CPU, GPU & RAM", "help-about-symbolic"),
        _ => ("Home", "System Overview", "go-home-symbolic"),
    }
}

pub fn build_home_page(win: &Rc<MuaWindow>, navigate: Rc<dyn Fn(&str)>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 16);
    vb.set_border_width(20);

    // Hero welcome card
    let hero = MuaGlassCard::new(8);
    let hrow = gtk::Box::new(gtk::Orientation::Horizontal, 16);
    let icon = load_icon_widget("preferences-system", 48);
    hrow.pack_start(&icon, false, false, 0);

    let hcol = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let user = sys::current_username();
    let title = gtk::Label::new(None);
    title.set_xalign(0.0);
    title.style_context().add_class("mua-title");
    title.set_markup(&format!(
        "<b>Unity 7.8 System Settings</b>  <span alpha='75%'>— {}</span>",
        glib::markup_escape_text(&user)
    ));
    let sub = gtk::Label::new(Some(
        "Unite Pure Wayland + MUA Rust SDK · Live Chameleon Glass & System Controls",
    ));
    sub.set_xalign(0.0);
    sub.style_context().add_class("mua-dim");
    hcol.pack_start(&title, false, false, 0);
    hcol.pack_start(&sub, false, false, 0);
    hrow.pack_start(&hcol, true, true, 0);

    let accent_pill = gtk::Label::new(Some(&format!("Accent {}", win.chameleon.accent_hex())));
    accent_pill.style_context().add_class("mua-dim");
    accent_pill.set_valign(gtk::Align::Center);
    hrow.pack_end(&accent_pill, false, false, 4);

    hero.widget.pack_start(&hrow, false, false, 0);
    vb.pack_start(&hero.widget, false, false, 0);

    // Recommended quick tiles
    let rec_card = MuaGlassCard::new(10);
    rec_card.widget.pack_start(
        &mua_section_header("Recommended Settings", Some("starred-symbolic")),
        false,
        false,
        0,
    );
    let rec_flow = gtk::FlowBox::new();
    rec_flow.set_selection_mode(gtk::SelectionMode::None);
    rec_flow.set_max_children_per_line(3);
    rec_flow.set_min_children_per_line(2);
    rec_flow.set_row_spacing(10);
    rec_flow.set_column_spacing(10);
    rec_flow.set_homogeneous(true);

    for pid in ["appearance", "tweaks", "display", "sound", "network", "power"] {
        let (t, s, ic) = page_meta(pid);
        let nav = navigate.clone();
        let id = pid.to_string();
        let tile = mua_tile(t, s, ic, move || nav(&id));
        tile.set_size_request(160, 92);
        rec_flow.add(&tile);
    }
    rec_card.widget.pack_start(&rec_flow, false, false, 0);
    vb.pack_start(&rec_card.widget, false, false, 0);

    // Most Used quick tiles
    let used_card = MuaGlassCard::new(10);
    used_card.widget.pack_start(
        &mua_section_header("Most Used", Some("document-open-recent-symbolic")),
        false,
        false,
        0,
    );
    let used_flow = gtk::FlowBox::new();
    used_flow.set_selection_mode(gtk::SelectionMode::None);
    used_flow.set_max_children_per_line(3);
    used_flow.set_min_children_per_line(2);
    used_flow.set_row_spacing(10);
    used_flow.set_column_spacing(10);
    used_flow.set_homogeneous(true);

    for pid in sys::top_used_pages() {
        let (t, s, ic) = page_meta(&pid);
        let nav = navigate.clone();
        let id = pid.clone();
        let tile = mua_tile(t, s, ic, move || nav(&id));
        tile.set_size_request(160, 88);
        used_flow.add(&tile);
    }
    used_card.widget.pack_start(&used_flow, false, false, 0);
    vb.pack_start(&used_card.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}

fn build_swatch_button(name: &str, hex: &str, selected: bool) -> (gtk::Button, Rc<RefCell<bool>>) {
    let is_sel = Rc::new(RefCell::new(selected));
    let btn = gtk::Button::new();
    btn.style_context().add_class("mua-icon-btn");
    btn.set_tooltip_text(Some(&format!("{name} ({hex})")));
    btn.set_size_request(40, 40);

    let area = gtk::DrawingArea::new();
    area.set_size_request(32, 32);
    let (r, g, b) = hex_to_rgb(hex);
    let sel_c = is_sel.clone();
    area.connect_draw(move |w, cr| {
        let a = w.allocation();
        let cx = a.width() as f64 / 2.0;
        let cy = a.height() as f64 / 2.0;
        let rad = (cx.min(cy) - 3.0).max(6.0);

        cr.arc(cx, cy, rad, 0.0, 2.0 * PI);
        cr.set_source_rgba(r, g, b, 1.0);
        let _ = cr.fill_preserve();

        if *sel_c.borrow() {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
            cr.set_line_width(2.5);
            let _ = cr.stroke();
            // White center dot
            cr.arc(cx, cy, 4.0, 0.0, 2.0 * PI);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
            let _ = cr.fill();
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.35);
            cr.set_line_width(1.2);
            let _ = cr.stroke();
        }
        glib::Propagation::Proceed
    });

    btn.add(&area);
    (btn, is_sel)
}

pub fn build_appearance_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    let tweak = sys::load_tweak_map();
    let cur_mode = sys::tweak_get_str(&tweak, "accent_mode", "custom");
    let cur_hex = sys::tweak_get_str(&tweak, "accent_color", "#DD4814").to_uppercase();
    let cur_glass = sys::tweak_get_bool(&tweak, "mua_blur_transparency", true);
    let cur_anim = sys::tweak_get_bool(&tweak, "animations_enabled", true);

    // ── Chameleon Accent & Visual Effects Card ──
    let c_acc = MuaGlassCard::new(10);
    c_acc.widget.pack_start(
        &mua_section_header("Chameleon Accent & Glass Theme", Some("preferences-color-symbolic")),
        false,
        false,
        0,
    );

    let mode_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let mode_lbl = gtk::Label::new(Some("Accent Mode"));
    mode_lbl.set_xalign(0.0);
    let btn_chameleon = gtk::Button::with_label("Auto Chameleon");
    btn_chameleon.style_context().add_class("mua-btn");
    let btn_custom = gtk::Button::with_label("Custom Swatch");
    btn_custom.style_context().add_class("mua-btn");
    if cur_mode.eq_ignore_ascii_case("chameleon") {
        btn_chameleon.style_context().add_class("mua-btn-accent");
    } else {
        btn_custom.style_context().add_class("mua-btn-accent");
    }
    mode_row.pack_start(&mode_lbl, true, true, 0);
    mode_row.pack_end(&btn_custom, false, false, 0);
    mode_row.pack_end(&btn_chameleon, false, false, 0);
    c_acc.widget.pack_start(&mode_row, false, false, 0);

    {
        let w = win.clone();
        let bc = btn_chameleon.clone();
        let bu = btn_custom.clone();
        btn_chameleon.connect_clicked(move |_| {
            sys::save_tweak_kv("accent_mode", serde_json::json!("chameleon"));
            bc.style_context().add_class("mua-btn-accent");
            bu.style_context().remove_class("mua-btn-accent");
            w.chameleon.reload_from_disk();
            update_mua_accent_css(&w.chameleon.accent_hex());
            w.show_toast("Accent Mode: Auto Chameleon (live wallpaper match)", 2000);
        });
    }
    {
        let w = win.clone();
        let bc = btn_chameleon.clone();
        let bu = btn_custom.clone();
        btn_custom.connect_clicked(move |_| {
            sys::save_tweak_kv("accent_mode", serde_json::json!("custom"));
            bu.style_context().add_class("mua-btn-accent");
            bc.style_context().remove_class("mua-btn-accent");
            w.chameleon.reload_from_disk();
            update_mua_accent_css(&w.chameleon.accent_hex());
            w.show_toast("Accent Mode: Custom Accent Color", 2000);
        });
    }

    // 10 Accent Color Swatches
    let swatch_flow = gtk::FlowBox::new();
    swatch_flow.set_selection_mode(gtk::SelectionMode::None);
    swatch_flow.set_max_children_per_line(10);
    swatch_flow.set_row_spacing(6);
    swatch_flow.set_column_spacing(6);

    let swatch_states: Rc<RefCell<Vec<(String, gtk::Button, Rc<RefCell<bool>>)>>> =
        Rc::new(RefCell::new(Vec::new()));

    for &(name, hx) in sys::ACCENT_SWATCHES {
        let selected = cur_hex == hx.to_uppercase();
        let (btn, sel_rc) = build_swatch_button(name, hx, selected);
        swatch_flow.add(&btn);
        swatch_states
            .borrow_mut()
            .push((hx.to_uppercase(), btn.clone(), sel_rc));

        let w = win.clone();
        let all_sw = swatch_states.clone();
        let bc = btn_chameleon.clone();
        let bu = btn_custom.clone();
        let hx_owned = hx.to_uppercase();
        let name_owned = name.to_string();
        btn.connect_clicked(move |_| {
            sys::save_tweak_many(&[
                ("accent_mode", serde_json::json!("custom")),
                ("accent_color", serde_json::json!(hx_owned)),
            ]);
            bu.style_context().add_class("mua-btn-accent");
            bc.style_context().remove_class("mua-btn-accent");
            for (h, b, flag) in all_sw.borrow().iter() {
                *flag.borrow_mut() = *h == hx_owned;
                b.queue_draw();
            }
            w.chameleon.reload_from_disk();
            update_mua_accent_css(&hx_owned);
            w.show_toast(&format!("Accent color: {name_owned} ({hx_owned})"), 1800);
        });
    }
    c_acc.widget.pack_start(&swatch_flow, false, false, 4);

    // Frosted Glass & Animations toggles
    {
        let w = win.clone();
        c_acc.widget.pack_start(
            &mua_switch_row(
                "Frosted Chameleon Glass",
                "Real-time translucent blurred glass on Unite shell and MUA apps",
                cur_glass,
                move |on| {
                    sys::save_tweak_kv("mua_blur_transparency", serde_json::json!(on));
                    w.chameleon.reload_from_disk();
                    w.show_toast(
                        if on {
                            "Frosted Glass enabled live"
                        } else {
                            "Frosted Glass disabled (solid surface)"
                        },
                        1800,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }
    {
        let w = win.clone();
        c_acc.widget.pack_start(
            &mua_switch_row(
                "Window & Shell Animations",
                "Smooth open, close, fade, and workspace glide transitions",
                cur_anim,
                move |on| {
                    sys::save_tweak_kv("animations_enabled", serde_json::json!(on));
                    sys::gsettings_set_bool("org.gnome.desktop.interface", "enable-animations", on);
                    w.chameleon.reload_from_disk();
                    w.show_toast(
                        if on { "Animations enabled" } else { "Animations disabled" },
                        1800,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }
    vb.pack_start(&c_acc.widget, false, false, 0);

    // ── Wallpaper Grid Card ──
    let c_wp = MuaGlassCard::new(10);
    let wp_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    wp_hdr.pack_start(
        &mua_section_header("Desktop Wallpaper", Some("preferences-desktop-wallpaper-symbolic")),
        true,
        true,
        0,
    );
    let btn_pick_wp = gtk::Button::with_label("+ Choose Image…");
    btn_pick_wp.style_context().add_class("mua-btn");
    wp_hdr.pack_end(&btn_pick_wp, false, false, 0);
    c_wp.widget.pack_start(&wp_hdr, false, false, 0);

    let cur_wp_lbl = gtk::Label::new(Some(&format!(
        "Current: {}",
        current_wallpaper_path()
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .unwrap_or_else(|| "System Default".into())
    )));
    cur_wp_lbl.set_xalign(0.0);
    cur_wp_lbl.style_context().add_class("mua-dim");
    c_wp.widget.pack_start(&cur_wp_lbl, false, false, 0);

    let wp_flow = gtk::FlowBox::new();
    wp_flow.set_selection_mode(gtk::SelectionMode::None);
    wp_flow.set_max_children_per_line(4);
    wp_flow.set_min_children_per_line(2);
    wp_flow.set_row_spacing(8);
    wp_flow.set_column_spacing(8);
    wp_flow.set_homogeneous(true);

    let wallpapers = sys::scan_wallpapers(28);
    if wallpapers.is_empty() {
        let empty = gtk::Label::new(Some(
            "No wallpapers found in /usr/share/backgrounds or ~/Pictures. Use '+ Choose Image…' to browse.",
        ));
        empty.style_context().add_class("mua-dim");
        empty.set_line_wrap(true);
        c_wp.widget.pack_start(&empty, false, false, 8);
    } else {
        for wp in wallpapers {
            let btn = gtk::Button::new();
            btn.style_context().add_class("mua-tile");
            let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
            if let Ok(pb) = gdk_pixbuf::Pixbuf::from_file_at_scale(&wp, 152, 92, false) {
                let img = gtk::Image::from_pixbuf(Some(&pb));
                col.pack_start(&img, false, false, 0);
            } else {
                let img = load_icon_widget("image-x-generic-symbolic", 48);
                col.pack_start(&img, false, false, 0);
            }
            let fname = wp
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Wallpaper".into());
            let lbl = gtk::Label::new(Some(&fname));
            lbl.set_ellipsize(pango::EllipsizeMode::End);
            lbl.set_max_width_chars(18);
            col.pack_start(&lbl, false, false, 0);
            btn.add(&col);

            let w = win.clone();
            let wp_c = wp.clone();
            let lbl_c = cur_wp_lbl.clone();
            btn.connect_clicked(move |_| {
                sys::apply_wallpaper(&wp_c);
                lbl_c.set_text(&format!("Current: {fname}"));
                w.chameleon.reload_from_disk();
                update_mua_accent_css(&w.chameleon.accent_hex());
                w.show_toast(&format!("Wallpaper applied: {fname}"), 2000);
            });
            wp_flow.add(&btn);
        }
        c_wp.widget.pack_start(&wp_flow, false, false, 0);
    }

    {
        let w = win.clone();
        let lbl_c = cur_wp_lbl.clone();
        btn_pick_wp.connect_clicked(move |_| {
            let dlg = gtk::FileChooserDialog::with_buttons(
                Some("Choose Wallpaper Image"),
                Some(&w.window),
                gtk::FileChooserAction::Open,
                &[
                    ("Cancel", gtk::ResponseType::Cancel),
                    ("Apply", gtk::ResponseType::Accept),
                ],
            );
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Images (PNG, JPG, WebP)"));
            filter.add_mime_type("image/png");
            filter.add_mime_type("image/jpeg");
            filter.add_mime_type("image/webp");
            dlg.add_filter(filter);
            if dlg.run() == gtk::ResponseType::Accept {
                if let Some(p) = dlg.filename() {
                    sys::apply_wallpaper(&p);
                    let fname = p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| "Custom".into());
                    lbl_c.set_text(&format!("Current: {fname}"));
                    w.chameleon.reload_from_disk();
                    w.show_toast(&format!("Wallpaper applied: {fname}"), 2000);
                }
            }
            dlg.close();
        });
    }

    vb.pack_start(&c_wp.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}

pub fn build_tweaks_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    let tweak = sys::load_tweak_map();

    // ── Launcher Card ──
    let c_l = MuaGlassCard::new(10);
    c_l.widget.pack_start(
        &mua_section_header("Unity Launcher", Some("preferences-desktop-symbolic")),
        false,
        false,
        0,
    );

    let cur_lpos = sys::gsettings_get_string("com.canonical.Unity.Launcher", "launcher-position")
        .unwrap_or_else(|| sys::tweak_get_str(&tweak, "launcher_position", "Left"));

    let lpos_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let lpos_lbl = gtk::Label::new(Some("Launcher Position"));
    lpos_lbl.set_xalign(0.0);
    let lpos_combo = gtk::ComboBoxText::new();
    for pos in ["Left", "Right", "Bottom"] {
        lpos_combo.append(Some(pos), pos);
    }
    lpos_combo.set_active_id(Some(if matches!(cur_lpos.as_str(), "Left" | "Right" | "Bottom") {
        cur_lpos.as_str()
    } else {
        "Left"
    }));
    {
        let w = win.clone();
        lpos_combo.connect_changed(move |cb| {
            if let Some(pos) = cb.active_id() {
                let p = pos.to_string();
                sys::save_tweak_kv("launcher_position", serde_json::json!(p));
                sys::gsettings_set_string("com.canonical.Unity.Launcher", "launcher-position", &p);
                w.show_toast(&format!("Launcher position: {p}"), 1800);
            }
        });
    }
    lpos_row.pack_start(&lpos_lbl, true, true, 0);
    lpos_row.pack_end(&lpos_combo, false, false, 0);
    c_l.widget.pack_start(&lpos_row, false, false, 0);

    let cur_dock = sys::tweak_get_bool(&tweak, "launcher_dock_mode", false);
    {
        let w = win.clone();
        c_l.widget.pack_start(
            &mua_switch_row(
                "Floating Dock Mode",
                "Compact centered floating dock instead of full-edge launcher bar",
                cur_dock,
                move |on| {
                    sys::save_tweak_kv("launcher_dock_mode", serde_json::json!(on));
                    sys::gsettings_set_bool("com.canonical.Unity.Launcher", "launcher-dock-mode", on);
                    w.show_toast(
                        if on { "Floating Dock Mode enabled" } else { "Classic Full-Edge Launcher enabled" },
                        1800,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }

    let cur_tiles = sys::tweak_get_bool(&tweak, "launcher_glass_tiles", false);
    {
        let w = win.clone();
        c_l.widget.pack_start(
            &mua_switch_row(
                "Launcher Glass Tiles",
                "Show classic Unity translucent glass tile frames behind Launcher icons",
                cur_tiles,
                move |on| {
                    sys::save_tweak_kv("launcher_glass_tiles", serde_json::json!(on));
                    let mode = if on { "glass" } else { "clean" };
                    let src_dir = PathBuf::from(format!("/opt/unity-7.8/share/unity/icons/launcher-tiles/{mode}"));
                    let dst_dir = PathBuf::from("/opt/unity-7.8/share/unity/icons");
                    if let Ok(rd) = std::fs::read_dir(&src_dir) {
                        for ent in rd.flatten() {
                            let p = ent.path();
                            if p.extension().and_then(|e| e.to_str()) == Some("svg") {
                                if let Some(fnm) = p.file_name() {
                                    let _ = std::fs::copy(&p, dst_dir.join(fnm));
                                }
                            }
                        }
                    }
                    w.show_toast(
                        if on { "Launcher Glass Tiles enabled" } else { "Clean Launcher icons enabled" },
                        1800,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }

    let cur_lsize = sys::tweak_get_str(&tweak, "launcher_size", "48")
        .parse::<f64>()
        .unwrap_or(48.0)
        .clamp(32.0, 64.0);
    c_l.widget.pack_start(
        &mua_slider_row("Launcher Icon Size (px)", 32.0, 64.0, 2.0, cur_lsize, |v| {
            sys::save_tweak_kv("launcher_size", serde_json::json!(v.round() as i32));
        }),
        false,
        false,
        0,
    );

    let cur_autohide = sys::tweak_get_bool(&tweak, "launcher_autohide", false);
    {
        let w = win.clone();
        c_l.widget.pack_start(
            &mua_switch_row(
                "Auto-Hide Launcher",
                "Hide Launcher automatically and reveal on edge hover",
                cur_autohide,
                move |on| {
                    sys::save_tweak_kv("launcher_autohide", serde_json::json!(on));
                    w.show_toast(
                        if on { "Launcher Auto-Hide enabled" } else { "Launcher always visible" },
                        1600,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }
    vb.pack_start(&c_l.widget, false, false, 0);

    // ── Panel Card ──
    let c_p = MuaGlassCard::new(10);
    c_p.widget.pack_start(
        &mua_section_header("Unity Panel & Indicators", Some("preferences-system-windows-symbolic")),
        false,
        false,
        0,
    );

    let cur_ppos = sys::tweak_get_str(&tweak, "panel_position", "Top");
    let ppos_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let ppos_lbl = gtk::Label::new(Some("Panel Position"));
    ppos_lbl.set_xalign(0.0);
    let ppos_combo = gtk::ComboBoxText::new();
    ppos_combo.append(Some("Top"), "Top");
    ppos_combo.append(Some("Bottom"), "Bottom");
    ppos_combo.set_active_id(Some(if cur_ppos == "Bottom" { "Bottom" } else { "Top" }));
    {
        let w = win.clone();
        ppos_combo.connect_changed(move |cb| {
            if let Some(pos) = cb.active_id() {
                let p = pos.to_string();
                sys::save_tweak_kv("panel_position", serde_json::json!(p));
                sys::gsettings_set_string("com.canonical.Unity", "panel-position", &p);
                w.show_toast(&format!("Panel position: {p}"), 1800);
            }
        });
    }
    ppos_row.pack_start(&ppos_lbl, true, true, 0);
    ppos_row.pack_end(&ppos_combo, false, false, 0);
    c_p.widget.pack_start(&ppos_row, false, false, 0);

    let cur_weather = sys::tweak_get_bool(&tweak, "show_panel_weather", true);
    {
        let w = win.clone();
        c_p.widget.pack_start(
            &mua_switch_row(
                "Panel Weather Indicator",
                "Show live local temperature and condition in the Top Panel",
                cur_weather,
                move |on| {
                    sys::save_tweak_kv("show_panel_weather", serde_json::json!(on));
                    w.show_toast(
                        if on { "Panel Weather enabled" } else { "Panel Weather hidden" },
                        1600,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }
    vb.pack_start(&c_p.widget, false, false, 0);

    // ── Touchpad Card ──
    let c_tp = MuaGlassCard::new(10);
    c_tp.widget.pack_start(
        &mua_section_header("Touchpad", Some("input-touchpad-symbolic")),
        false,
        false,
        0,
    );

    const TP_SCHEMA: &str = "org.gnome.desktop.peripherals.touchpad";
    let tp_items = [
        ("Tap-to-Click", "Tap with one finger to click", "tap-to-click", true),
        ("Tap-and-Drag", "Double-tap and hold to drag items", "tap-and-drag", true),
        ("Natural Scroll", "Content tracks finger movement direction", "natural-scroll", true),
        ("Two-Finger Scroll", "Scroll vertically and horizontally with two fingers", "two-finger-scrolling-enabled", true),
    ];
    for (title, sub, key, def) in tp_items {
        let cur = sys::gsettings_get_bool(TP_SCHEMA, key, def);
        let w = win.clone();
        let k = key.to_string();
        let t = title.to_string();
        c_tp.widget.pack_start(
            &mua_switch_row(title, sub, cur, move |on| {
                sys::gsettings_set_bool(TP_SCHEMA, &k, on);
                w.show_toast(&format!("{t}: {}", if on { "On" } else { "Off" }), 1400);
            }),
            false,
            false,
            0,
        );
    }
    vb.pack_start(&c_tp.widget, false, false, 0);

    // ── Dash & Search Info Card (Pure Classic Dash — no Metro/Media Center toggle) ──
    let c_dash = MuaGlassCard::new(8);
    c_dash.widget.pack_start(
        &mua_section_header("Classic Unity Dash & HUD", Some("system-search-symbolic")),
        false,
        false,
        0,
    );
    let dash_info = gtk::Label::new(Some(
        "Unity 7.8 runs the pure Classic Dash with Gaussian-blurred Chameleon glass, universal Lenses \
         (Applications, Files, Music, Photos, Videos), and Alt-key HUD menu search.\n\
         • Press Super to open Classic Dash\n\
         • Tap Alt to search any active application's Global Menu via HUD",
    ));
    dash_info.set_xalign(0.0);
    dash_info.set_line_wrap(true);
    dash_info.style_context().add_class("mua-dim");
    c_dash.widget.pack_start(&dash_info, false, false, 0);
    vb.pack_start(&c_dash.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}
