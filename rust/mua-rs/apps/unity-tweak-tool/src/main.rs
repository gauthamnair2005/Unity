//! Tweak Tool (`unity-tweak-tool`) — Native Rust Unity 7.8 Launcher Shim
//! Parses optional `--page <name>` (or positional `<name>`) and launches
//! `/opt/unity-7.8/bin/unity-control-center tweaks` (or the requested integrated page).

use mua_sdk::prelude::*;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

fn map_page(raw: &str) -> String {
    match raw.trim().to_lowercase().as_str() {
        "" | "overview" | "tweaks" => "tweaks".to_string(),
        "launcher" => "tweaks-launcher".to_string(),
        "panel" => "tweaks-panel".to_string(),
        "theme" | "themes" | "icons" | "cursors" => "tweaks-theme".to_string(),
        "fonts" => "tweaks-fonts".to_string(),
        "workspaces" => "tweaks-workspaces".to_string(),
        "animations" => "tweaks-animations".to_string(),
        "gestures" => "tweaks-gestures".to_string(),
        "desktop" | "scrolling" => "tweaks-desktop".to_string(),
        other => other.to_string(),
    }
}

fn parse_page_arg() -> Result<String, i32> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0usize;
    let mut page: Option<String> = None;

    while i < args.len() {
        let a = &args[i];
        match a.as_str() {
            "-h" | "--help" => {
                println!(
                    "Unity Tweak Tool 7.8.1\nUsage: unity-tweak-tool [--page <name> | <name>]\n\nPages: overview, launcher, panel, theme, fonts, workspaces, animations, gestures, desktop"
                );
                return Err(0);
            }
            "--page" | "-p" => {
                i += 1;
                if let Some(val) = args.get(i) {
                    page = Some(val.clone());
                }
            }
            _ => {
                if let Some(val) = a.strip_prefix("--page=") {
                    page = Some(val.to_string());
                } else if !a.starts_with('-') && page.is_none() {
                    page = Some(a.clone());
                }
            }
        }
        i += 1;
    }

    Ok(map_page(page.as_deref().unwrap_or("overview")))
}

fn find_control_center() -> Option<PathBuf> {
    let prefix = std::env::var("UNITY_78_PREFIX").unwrap_or_else(|_| "/opt/unity-7.8".to_string());
    let primary = Path::new(&prefix).join("bin").join("unity-control-center");
    if primary.is_file() {
        return Some(primary);
    }
    let fallback = Path::new("/opt/unity-7.8/bin/unity-control-center");
    if fallback.is_file() {
        return Some(fallback.to_path_buf());
    }
    if let Some(paths) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&paths) {
            let cand = dir.join("unity-control-center");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn show_fallback_window(target: String, err_msg: String) {
    let mua_app = MuaApplication::new("org.unity78.TweakTool");
    mua_app.app.set_flags(gio::ApplicationFlags::NON_UNIQUE);
    mua_app.app.connect_activate(move |gtk_app| {
        let win = Rc::new(MuaWindow::new(gtk_app, "Unity Tweak Tool", 480, 240, 10.0));
        win.set_icon_name("preferences-desktop");

        let vb = gtk::Box::new(gtk::Orientation::Vertical, 12);
        vb.set_border_width(18);
        let card = MuaGlassCard::new(8);
        card.widget.pack_start(
            &mua_section_header("Unity Tweak Tool", Some("preferences-desktop-symbolic")),
            false,
            false,
            0,
        );
        let lbl = gtk::Label::new(Some(&format!(
            "Tweaks are integrated into Unity System Settings (page: “{target}”).\n\n{err_msg}"
        )));
        lbl.set_xalign(0.0);
        lbl.set_line_wrap(true);
        lbl.style_context().add_class("mua-dim");
        card.widget.pack_start(&lbl, true, true, 0);

        let b_close = gtk::Button::with_label("Close");
        b_close.style_context().add_class("mua-btn");
        b_close.style_context().add_class("mua-btn-accent");
        b_close.set_halign(gtk::Align::End);
        let w_c = win.window.clone();
        b_close.connect_clicked(move |_| w_c.close());
        card.widget.pack_end(&b_close, false, false, 0);

        vb.pack_start(&card.widget, true, true, 0);
        win.content_area.pack_start(&vb, true, true, 0);

        let w_q = win.window.clone();
        win.add_menu(
            gtk_app,
            "_Tweaks",
            vec![MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close())],
        );

        win.show_all();
    });
    let _ = mua_app.app.run_with_args(&["unity-tweak-tool"]);
}

fn main() {
    let target = match parse_page_arg() {
        Ok(p) => p,
        Err(code) => std::process::exit(code),
    };

    if let Some(cc_bin) = find_control_center() {
        let err = Command::new(&cc_bin).arg(&target).exec();
        show_fallback_window(
            target,
            format!("Failed to launch {}: {err}", cc_bin.display()),
        );
    } else {
        show_fallback_window(
            target,
            "Could not locate /opt/unity-7.8/bin/unity-control-center.".to_string(),
        );
    }
}
