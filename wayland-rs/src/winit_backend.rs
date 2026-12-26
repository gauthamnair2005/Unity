//! Nested Winit + GLES2 backend (`unity-compositor --nested`) for testing inside X11/Wayland
//! and capturing live visual screenshots.

use crate::state::UnityState;
use smithay::backend::renderer::damage::OutputDamageTracker;
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::winit::{self, WinitEvent};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::wayland_server::{Display, ListeningSocket};
use smithay::utils::{Rectangle, Transform};
use std::sync::Arc;
use std::time::Duration;

pub fn run_winit() -> anyhow::Result<()> {
    let (mut backend, mut winit_loop) = winit::init::<GlesRenderer>()
        .map_err(|e| anyhow::anyhow!("Winit init failed: {e:?}"))?;

    let init_size = backend.window_size();
    let mut display: Display<UnityState> = Display::new()?;
    let mut state = UnityState::new(&mut display, init_size.w, init_size.h)?;

    let listener = ListeningSocket::bind_auto("wayland", 1..33)?;
    let sock_name = listener
        .socket_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "wayland-1".to_string());
    state.socket_name = sock_name.clone();
    std::env::set_var("WAYLAND_DISPLAY", &sock_name);
    tracing::info!("Unity 7.8.1 Rust Wayland Compositor (nested) listening on WAYLAND_DISPLAY={sock_name}");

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

    let mut damage_tracker = OutputDamageTracker::from_output(&output);

    while state.running {
        // Accept new Wayland clients
        while let Ok(Some(stream)) = listener.accept() {
            let _ = display
                .handle()
                .insert_client(stream, Arc::new(crate::state::UnityClientState::default()));
        }

        // Dispatch Winit input & resize events
        let _ = winit_loop.dispatch_new_events(|event| match event {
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
        });

        state.tick_periodic();

        // Render frame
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

        let _ = display.dispatch_clients(&mut state);
        let _ = display.flush_clients();
        std::thread::sleep(Duration::from_millis(16));
    }

    Ok(())
}
