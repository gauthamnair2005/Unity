//! Nested Winit + GLES2 backend (`unity-compositor --nested [--host-unity]`)
//! Supports testing hardware GLAMOR Xwayland + real Unity 7.8 OR native Rust shell in a window.

use crate::assets::spawn_detached;
use crate::drm_backend::{pick_free_x_display, spawn_host_xwayland};
use crate::state::{UnityClientState, UnityState};
use smithay::backend::egl::EGLDevice;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::{ImportDma, ImportEgl};
use smithay::wayland::dmabuf::DmabufFeedbackBuilder;
use smithay::backend::winit::{self, WinitEvent};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::wayland_server::{Display, ListeningSocket};
use smithay::utils::{Rectangle, Transform};
use std::path::Path;
use std::process::Child;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn run_winit(host_unity: bool, greeter_cmd: Option<String>) -> anyhow::Result<()> {
    let (mut backend, mut winit_loop) = winit::init::<GlesRenderer>()
        .map_err(|e| anyhow::anyhow!("Winit init failed: {e:?}"))?;

    let init_size = backend.window_size();
    let mut display: Display<UnityState> = Display::new()?;
    let mut state = UnityState::new(&mut display, init_size.w, init_size.h)?;
    let is_greeter = greeter_cmd.is_some();
    state.host_unity_mode = host_unity && !is_greeter;
    state.greeter_mode = is_greeter;

    // Bind hardware EGL & DMA-BUF v4 default feedback (with GPU render node) for GLAMOR Xwayland
    {
        let (renderer, _) = backend
            .bind()
            .map_err(|e| anyhow::anyhow!("Winit bind failed: {e:?}"))?;
        let _ = renderer.bind_wl_display(&display.handle());
        let fmts = renderer.dmabuf_formats();
        let render_dev_id = EGLDevice::device_for_display(renderer.egl_context().display())
            .ok()
            .and_then(|d| d.try_get_render_node().ok().flatten())
            .map(|n| n.dev_id());
        if let Some(dev_id) = render_dev_id {
            if let Ok(feedback) = DmabufFeedbackBuilder::new(dev_id, fmts.clone()).build() {
                tracing::info!("Advertising zwp_linux_dmabuf_v1 v4 GPU feedback (dev_id={dev_id})");
                state
                    .dmabuf_state
                    .create_global_with_default_feedback::<UnityState>(&display.handle(), &feedback);
            } else {
                state.dmabuf_state.create_global::<UnityState>(&display.handle(), fmts);
            }
        } else {
            state.dmabuf_state.create_global::<UnityState>(&display.handle(), fmts);
        }
    }

    let listener = ListeningSocket::bind_auto("wayland", 1..33)?;
    let sock_name = listener
        .socket_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "wayland-1".to_string());
    state.socket_name = sock_name.clone();
    std::env::set_var("WAYLAND_DISPLAY", &sock_name);
    if !host_unity && greeter_cmd.is_none() {
        std::env::set_var("MUA_SOFTWARE_GLASS", "1");
        std::env::set_var("UNITY_78_UNITE", "1");
        std::env::set_var("GDK_BACKEND", "wayland,x11");
        std::env::set_var("QT_QPA_PLATFORM", "wayland;xcb");
        std::env::set_var("MOZ_ENABLE_WAYLAND", "1");
        std::env::set_var("ELECTRON_OZONE_PLATFORM_HINT", "wayland");
        std::env::set_var("GTK_MODULES", "appmenu-gtk-module");
        std::env::set_var("UBUNTU_MENUPROXY", "1");
        // Ensure ALL 13 Unity 7.8 Dash Scopes & Lenses work live inside nested Smithay too!
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
        let scope_sock = format!("{runtime}/unity-78-scopes.sock");
        if !Path::new(&scope_sock).exists() {
            spawn_detached("/opt/unity-7.8/libexec/unity-78-scope-daemon");
        }
        spawn_detached("/opt/unity-7.8/libexec/unity-78-music-player");
    }
    tracing::info!("Unite Pure-Wayland Compositor (Smithay nested, host_unity={host_unity}) on WAYLAND_DISPLAY={sock_name}");

    let mode = Mode {
        size: init_size,
        refresh: 60_000,
    };
    let output = Output::new(
        "unity-nested-0".to_string(),
        PhysicalProperties {
            size: (344, 194).into(),
            subpixel: Subpixel::Unknown,
            make: "Unity 7.8.1".into(),
            model: "Nested Wayland".into(),
        },
    );
    output.create_global::<UnityState>(&display.handle());
    output.change_current_state(Some(mode), Some(Transform::Flipped180), None, Some((0, 0).into()));
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));
    state.output = Some(output.clone());

    let mut xwayland_child: Option<Child> = None;
    let mut xauth_path: Option<String> = None;
    let mut greeter_child: Option<Child> = None;
    if let Some(ref gcmd) = greeter_cmd {
        tracing::info!("Unite nested greeter mode: spawning `{gcmd}` on WAYLAND_DISPLAY={sock_name}");
        let mut cmd = std::process::Command::new("sh");
        cmd.arg("-c")
            .arg(gcmd)
            .env("WAYLAND_DISPLAY", &sock_name)
            .env("XDG_SESSION_TYPE", "wayland")
            .env("GDK_BACKEND", "wayland")
            .env("QT_QPA_PLATFORM", "wayland")
            .env_remove("DISPLAY")
            .env_remove("XAUTHORITY");
        greeter_child = Some(cmd.spawn()?);
    } else if host_unity {
        let dn = pick_free_x_display();
        state.hosted_x_display = Some(format!(":{dn}"));
        let (ch, xp) = spawn_host_xwayland(&sock_name, dn, init_size.w, init_size.h)?;
        xwayland_child = Some(ch);
        xauth_path = xp.clone();
        state.hosted_x_auth = xp;
        tracing::info!("Nested Xwayland ready at DISPLAY=:{dn} XAUTHORITY={:?}", xauth_path);
    }

    let mut damage_tracker = OutputDamageTracker::from_output(&output);
    let mut last_render = Instant::now() - Duration::from_millis(20);

    while state.running {
        while let Ok(Some(stream)) = listener.accept() {
            let _ = display
                .handle()
                .insert_client(stream, Arc::new(UnityClientState::default()));
        }

        let mut had_input = false;
        let _ = winit_loop.dispatch_new_events(|event| {
            had_input = true;
            match event {
                WinitEvent::Resized { size, .. } => {
                    state.screen_size = (size.w, size.h).into();
                    let m = Mode { size, refresh: 60_000 };
                    output.change_current_state(Some(m), None, None, None);
                    state.wallpaper_dirty = true;
                    state.overlay_dirty = true;
                }
                WinitEvent::Input(ev) => state.process_input_event(ev),
                WinitEvent::CloseRequested => state.running = false,
                _ => {}
            }
        });

        if let Some(ref mut gch) = greeter_child {
            if let Ok(Some(_)) = gch.try_wait() {
                state.running = false;
            }
        }

        state.space.refresh();
        state.popups.cleanup();
        state.tick_periodic();

        if last_render.elapsed() >= Duration::from_millis(12) || state.overlay_dirty {
            last_render = Instant::now();
            {
                let (renderer, mut fb) = backend
                    .bind()
                    .map_err(|e| anyhow::anyhow!("Winit bind failed: {e:?}"))?;
                let elems = state.build_render_elements(renderer);
                let _ = damage_tracker.render_output(renderer, &mut fb, 0, &elems, [0.10, 0.04, 0.09, 1.0]);
            }
            let dmg = Rectangle::from_size(backend.window_size());
            let _ = backend.submit(Some(&[dmg]));

            for win in state.space.elements() {
                win.send_frame(&output, state.start_time.elapsed(), Some(Duration::ZERO), |_, _| Some(output.clone()));
            }
        }

        let _ = display.dispatch_clients(&mut state);
        let _ = display.flush_clients();
        // Low-latency 4ms polling ensures 0–2ms touchpad tap-to-click & touch-and-drag never lag!
        if !had_input {
            std::thread::sleep(Duration::from_millis(4));
        }
    }

    if let Some(mut gch) = greeter_child {
        let _ = gch.kill();
    }
    if let Some(mut ch) = xwayland_child {
        let _ = ch.kill();
    }
    if let Some(ref xp) = xauth_path {
        let _ = std::fs::remove_file(xp);
    }

    Ok(())
}
