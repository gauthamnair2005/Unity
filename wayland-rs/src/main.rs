//! Unity 7.8.1 Native Rust Wayland Compositor Entry Point
//! Modes:
//!   unity-compositor                       -> Auto-select DRM/KMS on TTY or nested Winit inside X11/Wayland
//!   unity-compositor --drm                 -> Force native DRM/KMS + GBM + EGL + libseat + libinput
//!   unity-compositor --nested              -> Force nested Winit window
//!   unity-compositor --render-preview PNG  -> Render pixel-exact 1366x768 composite frame to PNG for visual QA

mod assets;
mod drm_backend;
mod state;
mod ui;
mod winit_backend;

use assets::{running_comm_set, ScopeItem, UnityAssets};
use cairo::{Context, Format, ImageSurface};
use std::fs::File;
use ui::{
    render_shell_overlay, render_wallpaper_buffer, render_window_frame, IndicatorMenu,
    UiShellState, BORDER_W, LAUNCHER_W, PANEL_H, TITLEBAR_H,
};

fn render_preview_png(out_path: &str, show_dash: bool, show_menu: bool) -> anyhow::Result<()> {
    let (w, h) = (1366, 768);
    let mut assets = UnityAssets::load();
    let mut ui_state = UiShellState::default();
    ui_state.running_bins = running_comm_set();
    ui_state.active_title = "System Settings".to_string();
    ui_state.dash_open = show_dash;
    if show_menu {
        ui_state.open_menu = IndicatorMenu::Power;
    }
    if show_dash {
        ui_state.dash_sections = vec![assets::DashSection {
            title: "Applications".to_string(),
            kind: "app".to_string(),
            items: assets
                .apps_index
                .iter()
                .take(12)
                .map(|a| ScopeItem {
                    title: a.name.clone(),
                    subtitle: a.comment.clone(),
                    comment: a.comment.clone(),
                    uri: a.exec_cmd.clone(),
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

    let out = ImageSurface::create(Format::ARgb32, w, h)?;
    {
        let cr = Context::new(&out)?;
        // 1. Wallpaper
        cr.set_source_surface(&wp_surf, 0.0, 0.0)?;
        cr.paint()?;

        // 2. Sample Ambiance System Settings window (matches X11 screenshot placement)
        let wx = (LAUNCHER_W + 225) as f64;
        let wy = (PANEL_H + 8) as f64;
        // Soft drop shadow
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.35);
        cr.rectangle(wx + 4.0, wy + 6.0, fw as f64, fh as f64);
        cr.fill()?;
        // Light Ambiance client interior
        cr.set_source_rgb(0.949, 0.945, 0.941);
        cr.rectangle(wx + BORDER_W as f64, wy + TITLEBAR_H as f64, 760.0, 560.0);
        cr.fill()?;
        // Ambiance SSD titlebar + border
        cr.set_source_surface(&win_surf, wx, wy)?;
        cr.paint()?;

        // 3. Shell overlay (24px Top Panel + 65px Launcher + optional Dash/Menu)
        cr.set_source_surface(&ov_surf, 0.0, 0.0)?;
        cr.paint()?;
    }

    let mut file = File::create(out_path)?;
    out.write_to_png(&mut file)?;
    println!("Rendered Unity 7.8.1 Rust Wayland preview -> {out_path} ({w}x{h})");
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
    if let Some(pos) = args.iter().position(|a| a == "--render-preview") {
        let out = args.get(pos + 1).map(|s| s.as_str()).unwrap_or("/tmp/unity_wl_preview.png");
        let dash = args.iter().any(|a| a == "--dash");
        let menu = args.iter().any(|a| a == "--menu");
        return render_preview_png(out, dash, menu);
    }

    let force_nested = args.iter().any(|a| a == "--nested");
    let force_drm = args.iter().any(|a| a == "--drm");
    let native_shell = args.iter().any(|a| a == "--native-shell");
    let host_unity = args.iter().any(|a| a == "--host-unity") || (!native_shell && force_drm);
    let has_parent_display =
        std::env::var("DISPLAY").is_ok() || std::env::var("WAYLAND_DISPLAY").is_ok();

    if force_nested || (!force_drm && has_parent_display) {
        winit_backend::run_winit(host_unity)
    } else {
        drm_backend::run_drm(host_unity)
    }
}
