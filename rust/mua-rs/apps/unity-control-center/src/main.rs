//! System Settings (`unity-control-center`) — Native Rust Modern Unity App (MUA)
//! Full Unity 7.8 System Settings Hub supporting deep-link page arguments:
//!   `unity-control-center [home|appearance|tweaks|display|sound|network|bluetooth|power|users|default-apps|accounts|accessibility|info]`
//!   AND `--page <name>`.

mod pages_appearance;
mod pages_hardware;
mod pages_system;
mod sys;

use mua_sdk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

const NAV_ITEMS: &[(&str, &str, &str)] = &[
    ("home", "Home", "go-home-symbolic"),
    ("appearance", "Appearance & Wallpaper", "preferences-desktop-wallpaper-symbolic"),
    ("tweaks", "Unity Tweaks", "preferences-desktop-symbolic"),
    ("display", "Displays", "video-display-symbolic"),
    ("sound", "Sound", "audio-volume-high-symbolic"),
    ("network", "Network & Bluetooth", "network-wireless-symbolic"),
    ("power", "Power", "battery-good-symbolic"),
    ("users", "Users & Profile", "avatar-default-symbolic"),
    ("default-apps", "Default Apps", "preferences-desktop-default-applications-symbolic"),
    ("accounts", "Online Accounts", "mail-unread-symbolic"),
    ("accessibility", "Accessibility", "preferences-desktop-accessibility-symbolic"),
    ("info", "Details (About)", "help-about-symbolic"),
];

fn normalize_page(raw: &str) -> &'static str {
    match raw.trim().to_lowercase().as_str() {
        "home" | "overview" => "home",
        "appearance" | "wallpaper" | "background" | "theme" | "themes" => "appearance",
        "tweaks" | "tweak" | "launcher" | "panel" | "touchpad" | "dash" => "tweaks",
        "display" | "displays" | "screen" | "monitor" | "night-light" => "display",
        "sound" | "audio" | "volume" | "mic" => "sound",
        "network" | "wifi" | "wi-fi" | "bluetooth" | "bt" | "connectivity" => "network",
        "power" | "battery" => "power",
        "users" | "user" | "profile" | "password" => "users",
        "default-apps" | "defaults" | "apps" => "default-apps",
        "accounts" | "online-accounts" | "mail-accounts" => "accounts",
        "accessibility" | "universal-access" | "a11y" | "osk" => "accessibility",
        "info" | "about" | "details" | "system" => "info",
        _ => "home",
    }
}

fn parse_page_args(args: &[String]) -> Option<&'static str> {
    let mut i = 0;
    while i < args.len() {
        let a = args[i].trim();
        if a == "--page" || a == "-p" {
            if let Some(next) = args.get(i + 1) {
                return Some(normalize_page(next));
            }
        } else if let Some(rest) = a.strip_prefix("--page=") {
            return Some(normalize_page(rest));
        } else if !a.starts_with('-') && !a.is_empty() {
            return Some(normalize_page(a));
        }
        i += 1;
    }
    None
}

struct NavController {
    win: Rc<MuaWindow>,
    stack: gtk::Stack,
    sidebar: gtk::ListBox,
}

impl NavController {
    fn open(&self, page_id: &str) {
        let norm = normalize_page(page_id);
        self.stack.set_visible_child_name(norm);
        sys::record_page_visit(norm);
        if let Some(idx) = NAV_ITEMS.iter().position(|(id, _, _)| *id == norm) {
            if let Some(row) = self.sidebar.row_at_index(idx as i32) {
                self.sidebar.select_row(Some(&row));
            }
        }
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.ControlCenter");
    app.app.set_flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE);

    let pending_page: Rc<RefCell<Option<&'static str>>> = Rc::new(RefCell::new(None));
    {
        let pp = pending_page.clone();
        app.app.connect_command_line(move |a, cmd| {
            let args: Vec<String> = cmd
                .arguments()
                .into_iter()
                .skip(1)
                .map(|s| s.to_string_lossy().into_owned())
                .collect();
            *pp.borrow_mut() = parse_page_args(&args);
            a.activate();
            0
        });
    }

    let nav_slot: Rc<RefCell<Option<Rc<NavController>>>> = Rc::new(RefCell::new(None));
    let pp_act = pending_page.clone();
    let ns_act = nav_slot.clone();

    app.run_with(move |gtk_app| {
        let req_page = pp_act.borrow_mut().take();
        if let Some(nav) = ns_act.borrow().as_ref() {
            if let Some(p) = req_page {
                nav.open(p);
            }
            nav.win.window.present();
            return;
        }

        let start_page = req_page.unwrap_or("home");

        let win = Rc::new(MuaWindow::new(
            gtk_app,
            "System Settings",
            1040,
            680,
            10.0,
        ));
        win.set_icon_name("preferences-system");

        // Header quick-search bar
        let search_wrap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        search_wrap.style_context().add_class("mua-search-wrap");
        let search_entry = mua_search_bar("Search settings…", |_| {});
        search_entry.set_width_chars(22);
        search_wrap.pack_start(&search_entry, true, true, 0);
        win.header_right.pack_end(&search_wrap, false, false, 4);

        // Main horizontal split: Left Sidebar + Right Stack
        let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 0);

        let side_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        side_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        side_sc.set_size_request(228, -1);
        side_sc.style_context().add_class("mua-sidebar");

        let sidebar = gtk::ListBox::new();
        sidebar.set_selection_mode(gtk::SelectionMode::Single);
        for &(_id, title, icon) in NAV_ITEMS {
            let row_box = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            row_box.set_margin_start(10);
            row_box.set_margin_end(10);
            row_box.set_margin_top(6);
            row_box.set_margin_bottom(6);
            let img = gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Menu);
            img.set_pixel_size(18);
            let lbl = gtk::Label::new(Some(title));
            lbl.set_xalign(0.0);
            row_box.pack_start(&img, false, false, 0);
            row_box.pack_start(&lbl, true, true, 0);
            sidebar.add(&row_box);
        }
        side_sc.add(&sidebar);
        hbox.pack_start(&side_sc, false, false, 0);

        let vsep = gtk::Separator::new(gtk::Orientation::Vertical);
        vsep.style_context().add_class("mua-sep");
        hbox.pack_start(&vsep, false, false, 0);

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        hbox.pack_start(&stack, true, true, 0);

        win.content_area.pack_start(&hbox, true, true, 0);

        let nav = Rc::new(NavController {
            win: win.clone(),
            stack: stack.clone(),
            sidebar: sidebar.clone(),
        });

        let nav_cb: Rc<dyn Fn(&str)> = {
            let n = nav.clone();
            Rc::new(move |id| n.open(id))
        };

        // Build and register all 12 settings pages
        stack.add_named(&pages_appearance::build_home_page(&win, nav_cb.clone()), "home");
        stack.add_named(&pages_appearance::build_appearance_page(&win), "appearance");
        stack.add_named(&pages_appearance::build_tweaks_page(&win), "tweaks");
        stack.add_named(&pages_hardware::build_display_page(&win), "display");
        stack.add_named(&pages_hardware::build_sound_page(&win), "sound");
        stack.add_named(&pages_hardware::build_network_bt_page(&win), "network");
        stack.add_named(&pages_hardware::build_power_page(&win), "power");
        stack.add_named(&pages_system::build_users_page(&win), "users");
        stack.add_named(&pages_system::build_default_apps_page(&win), "default-apps");
        stack.add_named(&pages_system::build_accounts_page(&win), "accounts");
        stack.add_named(&pages_system::build_accessibility_page(&win), "accessibility");
        stack.add_named(&pages_system::build_details_page(&win), "info");

        // Sidebar selection handler
        {
            let n = nav.clone();
            sidebar.connect_row_selected(move |_, row_opt| {
                if let Some(row) = row_opt {
                    let idx = row.index();
                    if idx >= 0 {
                        if let Some(&(id, _, _)) = NAV_ITEMS.get(idx as usize) {
                            n.stack.set_visible_child_name(id);
                            sys::record_page_visit(id);
                        }
                    }
                }
            });
        }

        // Quick search filter/jump
        {
            let n = nav.clone();
            search_entry.connect_activate(move |e| {
                let q = e.text().trim().to_lowercase();
                if q.is_empty() {
                    return;
                }
                for &(id, title, _) in NAV_ITEMS {
                    if title.to_lowercase().contains(&q) || id.contains(&q) {
                        n.open(id);
                        return;
                    }
                }
                let mapped = normalize_page(&q);
                n.open(mapped);
            });
        }

        // Global Menu (`_Settings`, `_Tweaks`, `_Tools`, `_Help`)
        {
            let n_home = nav.clone();
            let n_app = nav.clone();
            let n_disp = nav.clone();
            let n_snd = nav.clone();
            let n_net = nav.clone();
            let n_pwr = nav.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Settings",
                vec![
                    MuaMenuItem::action("_Home", "nav-home", Some("<Control>h"), move || n_home.open("home")),
                    MuaMenuItem::action("_Appearance & Wallpaper", "nav-appearance", Some("<Control>1"), move || n_app.open("appearance")),
                    MuaMenuItem::action("_Displays", "nav-display", Some("<Control>2"), move || n_disp.open("display")),
                    MuaMenuItem::action("_Sound", "nav-sound", Some("<Control>3"), move || n_snd.open("sound")),
                    MuaMenuItem::action("_Network & Bluetooth", "nav-network", Some("<Control>4"), move || n_net.open("network")),
                    MuaMenuItem::action("_Power", "nav-power", Some("<Control>5"), move || n_pwr.open("power")),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );

            let n_tw = nav.clone();
            let n_da = nav.clone();
            let n_ac = nav.clone();
            let n_us = nav.clone();
            let n_a11y = nav.clone();
            win.add_menu(
                gtk_app,
                "_Tweaks",
                vec![
                    MuaMenuItem::action("_Unity Tweaks", "nav-tweaks", Some("<Control>t"), move || n_tw.open("tweaks")),
                    MuaMenuItem::action("_Default Apps", "nav-defaults", None, move || n_da.open("default-apps")),
                    MuaMenuItem::action("_Online Accounts", "nav-accounts", None, move || n_ac.open("accounts")),
                    MuaMenuItem::action("_Users & Profile", "nav-users", None, move || n_us.open("users")),
                    MuaMenuItem::action("_Accessibility", "nav-a11y", None, move || n_a11y.open("accessibility")),
                ],
            );

            let w_css = win.clone();
            win.add_menu(
                gtk_app,
                "_Tools",
                vec![
                    MuaMenuItem::action("Open _Connectivity Manager", "tool-conn", None, || {
                        spawn_detached("/opt/unity-7.8/bin/unity-connectivity || unity-connectivity");
                    }),
                    MuaMenuItem::action("Launch On-Screen _Keyboard", "tool-osk", None, || {
                        spawn_detached("/opt/unity-7.8/bin/unity-osk || unity-osk");
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Reload MUA Theme CSS", "tool-reload-css", Some("<Control>r"), move || {
                        reload_mua_css();
                        w_css.chameleon.reload_from_disk();
                        w_css.show_toast("Reloaded MUA theme & Chameleon glass", 1600);
                    }),
                ],
            );

            let n_info = nav.clone();
            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![
                    MuaMenuItem::action("System _Details", "nav-info", None, move || n_info.open("info")),
                    MuaMenuItem::action("_About System Settings", "about", None, move || {
                        show_mua_dialog(
                            &w_ab.window,
                            &w_ab.chameleon,
                            "Unity System Settings 7.8.1 (Rust MUA)",
                            "Native Rust MUA System Settings Hub for Unity 7.8 — Unite Pure Wayland & live Chameleon Glass.",
                        );
                    }),
                ],
            );
        }

        nav.open(start_page);
        *ns_act.borrow_mut() = Some(nav);
        win.show_all();
    })
}
