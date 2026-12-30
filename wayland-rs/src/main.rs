//! Unite — Native Pure-Wayland Rust Compositor for Unity 7.8.1 (Smithay 0.7 + Cairo/GLES2)
//! Modes:
//!   unite                                  -> Auto-select DRM/KMS on TTY or nested Winit
//!   unite --drm --native-shell             -> Pure-Wayland Unity 7.8 + MUA shell (zero XWayland!)
//!   unite --drm --host-unity               -> Hardware DRM/KMS hosting classic C++ Unity 7.8
//!   unite --drm --greeter-cmd <CMD>        -> Pure-Wayland Union Greeter compositor mode
//!   unite --nested                         -> Nested Winit Wayland window
//!   unite --render-preview PNG [--dash] [--metro] [--dock] [--right] [--bottom-panel] [--menu]

mod appmenu;
mod assets;
mod drm_backend;
mod state;
mod ui;
mod winit_backend;

use appmenu::{search_hud_items, AppMenuItem, AppMenuTree, MenuInvokeTarget};
use assets::{
    running_comm_set, scan_audio_sinks, scan_bt_devices, scan_wifi_networks, LauncherPos, PanelPos,
    ScopeItem, UnityAssets,
};
use cairo::{Context, Format, ImageSurface};
use std::fs::File;
use ui::{
    render_shell_overlay, render_wallpaper_buffer, render_window_frame, work_area, CcPage,
    IndicatorMenu, UiShellState, BORDER_W, TITLEBAR_H,
};

fn sample_app_menu() -> AppMenuTree {
    let mk = |lbl: &str, acc: &str| AppMenuItem {
        label: lbl.into(),
        accel: acc.into(),
        enabled: true,
        is_separator: false,
        children: Vec::new(),
        invoke: MenuInvokeTarget::WmAction("noop".into()),
    };
    let sep = || AppMenuItem {
        label: String::new(),
        accel: String::new(),
        enabled: false,
        is_separator: true,
        children: Vec::new(),
        invoke: MenuInvokeTarget::None,
    };
    AppMenuTree {
        pid: 0,
        app_id: "org.unity78.Files".into(),
        app_title: "Files".into(),
        top_menus: vec![
            AppMenuItem {
                label: "File".into(),
                accel: String::new(),
                enabled: true,
                is_separator: false,
                children: vec![
                    mk("New Window", "Ctrl+N"),
                    mk("New Tab", "Ctrl+T"),
                    mk("New Folder", "Ctrl+Shift+N"),
                    sep(),
                    mk("Open Terminal Here", "F4"),
                    mk("Properties", "Alt+Return"),
                    sep(),
                    mk("Close Window", "Ctrl+Q"),
                ],
                invoke: MenuInvokeTarget::None,
            },
            AppMenuItem {
                label: "Edit".into(),
                accel: String::new(),
                enabled: true,
                is_separator: false,
                children: vec![
                    mk("Cut", "Ctrl+X"),
                    mk("Copy", "Ctrl+C"),
                    mk("Paste", "Ctrl+V"),
                    sep(),
                    mk("Select All", "Ctrl+A"),
                    mk("Preferences", "Ctrl+,"),
                ],
                invoke: MenuInvokeTarget::None,
            },
            AppMenuItem {
                label: "View".into(),
                accel: String::new(),
                enabled: true,
                is_separator: false,
                children: vec![
                    mk("Show Hidden Files", "Ctrl+H"),
                    mk("Zoom In", "Ctrl++"),
                    mk("Zoom Out", "Ctrl+-"),
                    sep(),
                    mk("Toggle Fullscreen", "F11"),
                ],
                invoke: MenuInvokeTarget::None,
            },
            AppMenuItem {
                label: "Go".into(),
                accel: String::new(),
                enabled: true,
                is_separator: false,
                children: vec![
                    mk("Home", "Alt+Home"),
                    mk("Back", "Alt+Left"),
                    mk("Forward", "Alt+Right"),
                ],
                invoke: MenuInvokeTarget::None,
            },
            AppMenuItem {
                label: "Help".into(),
                accel: String::new(),
                enabled: true,
                is_separator: false,
                children: vec![mk("About Files", "")],
                invoke: MenuInvokeTarget::None,
            },
        ],
    }
}

fn render_preview_png(
    out_path: &str,
    show_dash: bool,
    show_hud: bool,
    show_global_menu: bool,
    show_cc: bool,
    cc_page: CcPage,
    show_nc: bool,
    dash_max: bool,
    dock: bool,
    right_launcher: bool,
    bottom_panel: bool,
) -> anyhow::Result<()> {
    let (w, h) = (1366, 768);
    let mut assets = UnityAssets::load();
    if dock {
        assets.prefs.launcher_dock_mode = true;
    }
    if right_launcher {
        assets.prefs.launcher_pos = LauncherPos::Right;
    }
    if bottom_panel {
        assets.prefs.panel_pos = PanelPos::Bottom;
    }
    let mut ui_state = UiShellState::default();
    ui_state.running_bins = running_comm_set();
    ui_state.active_title = if show_hud || show_global_menu { "Files".to_string() } else { "System Settings".to_string() };
    ui_state.active_app_icon = "system-file-manager".to_string();
    ui_state.dash_open = show_dash;
    ui_state.dash_maximized = dash_max;
    if show_hud || show_global_menu {
        ui_state.app_menu = sample_app_menu();
    }
    if show_global_menu {
        ui_state.open_appmenu_idx = Some(0);
        ui_state.hovered_appmenu_item = Some(2);
    }
    if show_hud {
        ui_state.hud_open = true;
        ui_state.hud_query = "new".to_string();
        ui_state.hud_matches = search_hud_items(&ui_state.app_menu, true, &ui_state.hud_query);
        ui_state.hud_selected_idx = 0;
    }
    if show_cc {
        ui_state.open_menu = IndicatorMenu::ControlCenter;
        ui_state.cc_page = cc_page;
        match cc_page {
            CcPage::Wifi => assets.cc.wifi_networks = scan_wifi_networks(),
            CcPage::Bluetooth => assets.cc.bt_devices = scan_bt_devices(),
            CcPage::Audio => assets.cc.audio_sinks = scan_audio_sinks(),
            CcPage::Main => {}
        }
    } else if show_nc {
        ui_state.open_menu = IndicatorMenu::NotificationCenter;
    }
    if show_dash {
        ui_state.dash_sections = vec![assets::DashSection {
            title: "Applications".to_string(),
            kind: "app".to_string(),
            items: assets
                .apps_index
                .iter()
                .take(48)
                .map(|a| ScopeItem {
                    title: a.name.clone(),
                    subtitle: a.comment.clone(),
                    comment: a.comment.clone(),
                    uri: a.exec_cmd.clone(),
                    stream_uri: String::new(),
                    icon: a.icon_name.clone(),
                })
                .collect(),
        }];
    }

    let wp_bytes = render_wallpaper_buffer(&assets, w, h)?;
    let (win_bytes, fw, fh) = render_window_frame(&assets, 760, 560, "System Settings", true, None)?;
    let ov_bytes = render_shell_overlay(&mut assets, &mut ui_state, w, h)?;

    let wp_surf = ImageSurface::create_for_data(wp_bytes, Format::ARgb32, w, h, w * 4)?;
    let win_surf = ImageSurface::create_for_data(win_bytes, Format::ARgb32, fw, fh, fw * 4)?;
    let ov_surf = ImageSurface::create_for_data(ov_bytes, Format::ARgb32, w, h, w * 4)?;

    let (wax, way, _, _) = work_area(&assets.prefs, w, h);

    let out = ImageSurface::create(Format::ARgb32, w, h)?;
    {
        let cr = Context::new(&out)?;
        cr.set_source_surface(&wp_surf, 0.0, 0.0)?;
        cr.paint()?;

        if !show_dash {
            let wx = (wax + 180) as f64;
            let wy = (way + 24) as f64;
            cr.set_source_rgba(0.0, 0.0, 0.0, 0.35);
            cr.rectangle(wx + 4.0, wy + 6.0, fw as f64, fh as f64);
            cr.fill()?;
            cr.set_source_rgb(0.949, 0.945, 0.941);
            cr.rectangle(wx + BORDER_W as f64, wy + TITLEBAR_H as f64, 760.0, 560.0);
            cr.fill()?;
            cr.set_source_surface(&win_surf, wx, wy)?;
            cr.paint()?;
        }

        cr.set_source_surface(&ov_surf, 0.0, 0.0)?;
        cr.paint()?;
    }

    let mut file = File::create(out_path)?;
    out.write_to_png(&mut file)?;
    println!("Rendered Unite (Unity 7.8.1 Pure Wayland) preview -> {out_path} ({w}x{h})");
    Ok(())
}

fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("unite 7.8.1 (Unity 7.8 Native Pure-Wayland Rust Compositor)");
        return Ok(());
    }
    if let Some(pos) = args.iter().position(|a| a == "--render-preview") {
        let out = args.get(pos + 1).map(|s| s.as_str()).unwrap_or("/tmp/unite_preview.png");
        let dash = args.iter().any(|a| a == "--dash");
        let hud = args.iter().any(|a| a == "--hud");
        let gmenu = args.iter().any(|a| a == "--global-menu");
        let cc_wifi = args.iter().any(|a| a == "--cc-wifi");
        let cc_bt = args.iter().any(|a| a == "--cc-bt");
        let cc_audio = args.iter().any(|a| a == "--cc-audio");
        let show_cc = cc_wifi || cc_bt || cc_audio || args.iter().any(|a| a == "--cc" || a == "--menu");
        let cc_page = if cc_wifi {
            CcPage::Wifi
        } else if cc_bt {
            CcPage::Bluetooth
        } else if cc_audio {
            CcPage::Audio
        } else {
            CcPage::Main
        };
        let show_nc = args.iter().any(|a| a == "--nc");
        let dash_max = args.iter().any(|a| a == "--maximized");
        let dock = args.iter().any(|a| a == "--dock");
        let right = args.iter().any(|a| a == "--right");
        let bottom_panel = args.iter().any(|a| a == "--bottom-panel");
        return render_preview_png(out, dash, hud, gmenu, show_cc, cc_page, show_nc, dash_max, dock, right, bottom_panel);
    }

    let greeter_cmd = args
        .iter()
        .position(|a| a == "--greeter-cmd")
        .and_then(|i| args.get(i + 1))
        .cloned();
    let force_nested = args.iter().any(|a| a == "--nested");
    let force_drm = args.iter().any(|a| a == "--drm");
    let native_shell = args.iter().any(|a| a == "--native-shell");
    let host_unity = args.iter().any(|a| a == "--host-unity")
        || (!native_shell && greeter_cmd.is_none() && force_drm);
    let has_parent_display =
        std::env::var("DISPLAY").is_ok() || std::env::var("WAYLAND_DISPLAY").is_ok();

    if force_nested || (!force_drm && has_parent_display) {
        winit_backend::run_winit(host_unity, greeter_cmd)
    } else {
        drm_backend::run_drm(host_unity, greeter_cmd)
    }
}
