//! `mua-showcase` — Compiled Native Rust Modern Unity App (MUA)
//! Demonstrates 100% identical Unity 7.8 Chameleon Blurred Glass UI powered by `mua-rs`.

use gtk::prelude::*;
use mua_widgets::{
    mua_search_bar, mua_section_header, mua_slider_row, mua_switch_row, mua_tile, show_mua_dialog,
    DisplayBackend, MuaApplication, MuaGlassCard, MuaLensBar, MuaWindow,
};
use std::rc::Rc;

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.MuaRustShowcase");
    app.run_with(|gtk_app| {
        let win = Rc::new(MuaWindow::new(gtk_app, "MUA Rust SDK Showcase", 860, 560, 10.0));

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(150);
        win.content_area.pack_start(&stack, true, true, 0);

        // --- Lens 1: Overview ---
        let p_home = gtk::Box::new(gtk::Orientation::Vertical, 12);
        p_home.set_border_width(16);

        let hero = MuaGlassCard::new(8);
        hero.widget.pack_start(&mua_section_header("Native Rust MUA SDK (mua-rs)", Some("antigravity-symbolic")), false, false, 0);
        let backend = DisplayBackend::detect();
        let info = gtk::Label::new(Some(&format!(
            "Memory-safe Rust UI matching Python MUA 100% pixel-for-pixel • Active Backend: {} • Accent: {}",
            backend.label(),
            win.chameleon.accent_hex(),
        )));
        info.set_xalign(0.0);
        info.set_line_wrap(true);
        info.style_context().add_class("mua-dim");
        hero.widget.pack_start(&info, false, false, 0);
        p_home.pack_start(&hero.widget, false, false, 0);

        let search = mua_search_bar("Search Rust MUA widgets…", |_| {});
        p_home.pack_start(&search, false, false, 0);

        let grid = gtk::FlowBox::new();
        grid.set_selection_mode(gtk::SelectionMode::None);
        grid.set_max_children_per_line(4);
        grid.set_homogeneous(true);
        grid.set_row_spacing(10);
        grid.set_column_spacing(10);

        for (title, sub, icon) in [
            ("mua-chameleon", "BGHash + Live Accent", "preferences-desktop-theme-symbolic"),
            ("mua-theme", "GPU Glass & CSS", "preferences-desktop-wallpaper-symbolic"),
            ("mua-widgets", "100% Same MUA UI", "view-grid-symbolic"),
            ("mua-wayland", "X11 → Native Wayland", "computer-symbolic"),
        ] {
            let w_c = win.clone();
            let t_s = title.to_string();
            let tile = mua_tile(title, sub, icon, move || {
                w_c.show_toast(&format!("Crate `{}` active in native Rust!", t_s), 1800);
            });
            tile.set_size_request(150, 96);
            grid.add(&tile);
        }
        p_home.pack_start(&grid, false, false, 0);
        stack.add_named(&p_home, "overview");

        // --- Lens 2: Controls ---
        let p_ctrl = gtk::Box::new(gtk::Orientation::Vertical, 12);
        p_ctrl.set_border_width(16);

        let ctrl_card = MuaGlassCard::new(10);
        ctrl_card.widget.pack_start(&mua_section_header("Live Interactive Rust Controls", Some("preferences-desktop-symbolic")), false, false, 0);
        {
            let w_c = win.clone();
            ctrl_card.widget.pack_start(
                &mua_switch_row("GPU Chameleon Glass", "Live synced with ~/.config/unity-7.8/tweak.json", win.chameleon.glass_enabled(), move |on| {
                    w_c.show_toast(if on { "Glass Preview: ON" } else { "Glass Preview: OFF" }, 1500);
                }),
                false,
                false,
                0,
            );
        }
        ctrl_card.widget.pack_start(
            &mua_slider_row("Animation Smoothness", 0.0, 100.0, 1.0, 85.0, |_| {}),
            false,
            false,
            0,
        );

        let btn_dlg = gtk::Button::with_label("Open Frameless MuaDialog");
        btn_dlg.style_context().add_class("mua-btn");
        btn_dlg.style_context().add_class("mua-btn-accent");
        btn_dlg.set_halign(gtk::Align::Start);
        {
            let w_c = win.clone();
            btn_dlg.connect_clicked(move |_| {
                show_mua_dialog(
                    &w_c.window,
                    &w_c.chameleon,
                    "MUA Rust Dialog",
                    "This dialog is rendered in compiled Rust with 100% identical Unity 7.8 Chameleon Glass styling!",
                );
            });
        }
        ctrl_card.widget.pack_start(&btn_dlg, false, false, 4);
        p_ctrl.pack_start(&ctrl_card.widget, false, false, 0);
        stack.add_named(&p_ctrl, "controls");

        let st_c = stack.clone();
        let lens = MuaLensBar::new(
            &[
                ("overview", "Crates", "view-grid-symbolic"),
                ("controls", "Controls", "preferences-desktop-symbolic"),
            ],
            move |id| st_c.set_visible_child_name(id),
        );
        win.set_lens_bar(&lens);
        win.show_all();
    })
}
