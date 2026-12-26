//! Native Hardware DRM/KMS + GBM + EGL + GLES2 + libseat + libinput TTY backend
//! Runs `unity-compositor` natively from LightDM (`Unity 7.8.1 (Wayland)`) — zero X11, zero labwc, zero Lomiri!

use crate::assets::spawn_detached;
use crate::state::{UnityClientState, UnityState};
use calloop::EventLoop;
use smithay::backend::allocator::gbm::{GbmAllocator, GbmBufferFlags, GbmDevice};
use smithay::backend::allocator::Fourcc;
use smithay::backend::drm::compositor::DrmCompositor;
use smithay::backend::drm::exporter::gbm::GbmFramebufferExporter;
use smithay::backend::drm::{DrmDevice, DrmDeviceFd, DrmEvent};
use smithay::backend::egl::{EGLContext, EGLDisplay};
use smithay::backend::libinput::{LibinputInputBackend, LibinputSessionInterface};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::ImportDma;
use smithay::backend::session::libseat::LibSeatSession;
use smithay::backend::session::Session;
use smithay::backend::udev::{all_gpus, primary_gpu};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::drm::control::{connector, Device as ControlDevice};
use smithay::reexports::input::Libinput;
use smithay::reexports::rustix::fs::OFlags;
use smithay::reexports::wayland_server::{Display, ListeningSocket};
use smithay::utils::{DeviceFd, Transform};
use std::os::unix::io::AsFd;
use std::sync::Arc;
use std::time::Duration;

pub fn run_drm() -> anyhow::Result<()> {
    let mut event_loop: EventLoop<UnityState> = EventLoop::try_new()?;
    let loop_handle = event_loop.handle();

    let (mut session, notifier) = LibSeatSession::new()?;
    let seat_name = session.seat();

    let gpu_path = primary_gpu(&seat_name)?
        .or_else(|| all_gpus(&seat_name).ok().and_then(|v| v.into_iter().next()))
        .ok_or_else(|| anyhow::anyhow!("No DRM GPU found for seat {seat_name}"))?;
    tracing::info!("Opening DRM GPU: {:?}", gpu_path);

    let fd = session.open(
        &gpu_path,
        OFlags::RDWR | OFlags::CLOEXEC | OFlags::NOCTTY | OFlags::NONBLOCK,
    )?;
    let drm_fd = DrmDeviceFd::new(DeviceFd::from(fd));

    let (mut drm, drm_notifier) = DrmDevice::new(drm_fd.clone(), true)?;
    let gbm = GbmDevice::new(drm_fd)?;
    let egl_display = unsafe { EGLDisplay::new(gbm.clone())? };
    let egl_ctx = EGLContext::new(&egl_display)?;
    let mut renderer = unsafe { GlesRenderer::new(egl_ctx)? };

    // Pick first connected monitor & preferred mode
    let res = drm.resource_handles()?;
    let mut chosen = None;
    for &conn_h in res.connectors() {
        let info = drm.get_connector(conn_h, true)?;
        if info.state() == connector::State::Connected && !info.modes().is_empty() {
            let mode = info
                .modes()
                .iter()
                .find(|m| m.mode_type().contains(smithay::reexports::drm::control::ModeTypeFlags::PREFERRED))
                .cloned()
                .unwrap_or_else(|| info.modes()[0]);
            let crtc = info
                .encoders()
                .iter()
                .filter_map(|&eh| drm.get_encoder(eh).ok())
                .find_map(|enc| {
                    res.filter_crtcs(enc.possible_crtcs()).into_iter().next()
                });
            if let Some(crtc_h) = crtc {
                chosen = Some((conn_h, crtc_h, mode, info.size().unwrap_or((344, 194))));
                break;
            }
        }
    }
    let (conn_h, crtc_h, drm_mode, (phys_w, phys_h)) =
        chosen.ok_or_else(|| anyhow::anyhow!("No connected DRM display found"))?;

    let (w, h) = (drm_mode.size().0 as i32, drm_mode.size().1 as i32);
    let refresh = (drm_mode.vrefresh() * 1000) as i32;
    tracing::info!("Active DRM output: {}x{} @ {}mHz", w, h, refresh);

    let mut display: Display<UnityState> = Display::new()?;
    let mut state = UnityState::new(&mut display, w, h)?;

    let listener = ListeningSocket::bind_auto("wayland", 1..33)?;
    let sock_name = listener
        .socket_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "wayland-0".to_string());
    state.socket_name = sock_name.clone();
    std::env::set_var("WAYLAND_DISPLAY", &sock_name);

    let output = Output::new(
        "unity-drm-0".to_string(),
        PhysicalProperties {
            size: (phys_w as i32, phys_h as i32).into(),
            subpixel: Subpixel::Unknown,
            make: "Unity 7.8.1".into(),
            model: "Native Wayland DRM".into(),
        },
    );
    let wl_mode = Mode { size: (w, h).into(), refresh };
    output.create_global::<UnityState>(&display.handle());
    output.change_current_state(Some(wl_mode), Some(Transform::Normal), None, Some((0, 0).into()));
    output.set_preferred(wl_mode);
    state.space.map_output(&output, (0, 0));
    state.output = Some(output.clone());

    let surface = drm.create_surface(crtc_h, drm_mode, &[conn_h])?;
    let allocator = GbmAllocator::new(gbm.clone(), GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT);
    let exporter = GbmFramebufferExporter::new(gbm.clone(), None);
    let color_formats = [Fourcc::Argb8888, Fourcc::Xrgb8888];
    let renderer_formats = renderer.dmabuf_formats();

    let mut drm_comp = DrmCompositor::new(
        &output,
        surface,
        None,
        allocator,
        exporter,
        color_formats,
        renderer_formats,
        drm.cursor_size(),
        Some(gbm.clone()),
    )?;

    // Native libinput backend (keyboard + mouse + 3/4-finger touchpad gestures!)
    let mut libinput_ctx = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    libinput_ctx
        .udev_assign_seat(&seat_name)
        .map_err(|_| anyhow::anyhow!("Failed to assign libinput seat {seat_name}"))?;
    let libinput_backend = LibinputInputBackend::new(libinput_ctx);

    loop_handle
        .insert_source(libinput_backend, |ev, _, st| {
            st.process_input_event(ev);
        })
        .map_err(|e| anyhow::anyhow!("libinput source error: {e}"))?;
    loop_handle
        .insert_source(notifier, |_, _, _| {})
        .map_err(|e| anyhow::anyhow!("session notifier error: {e}"))?;

    let vblank_ready = Arc::new(std::sync::atomic::AtomicBool::new(true));
    let vb_clone = Arc::clone(&vblank_ready);
    loop_handle
        .insert_source(drm_notifier, move |ev, _, _| {
            if let DrmEvent::VBlank(_) = ev {
                vb_clone.store(true, std::sync::atomic::Ordering::SeqCst);
            }
        })
        .map_err(|e| anyhow::anyhow!("drm notifier error: {e}"))?;

    // Autostart Unity 7.8.1 background scope & music daemons
    spawn_detached("/opt/unity-7.8/libexec/unity-78-scope-daemon");
    spawn_detached("/opt/unity-7.8/libexec/unity-78-music-player");
    let _ = std::process::Command::new("dbus-update-activation-environment")
        .args(["--systemd", "WAYLAND_DISPLAY", "XDG_SESSION_TYPE", "GDK_BACKEND", "QT_QPA_PLATFORM"])
        .spawn();

    // Main 60fps event + KMS scanout loop
    while state.running {
        while let Ok(Some(stream)) = listener.accept() {
            let _ = display
                .handle()
                .insert_client(stream, Arc::new(UnityClientState::default()));
        }

        let _ = event_loop.dispatch(Some(Duration::from_millis(8)), &mut state);
        state.tick_periodic();

        if vblank_ready.load(std::sync::atomic::Ordering::SeqCst) {
            let elems = state.build_render_elements(&mut renderer);
            match drm_comp.render_frame(&mut renderer, &elems, [0.10, 0.04, 0.09, 1.0], smithay::backend::drm::compositor::FrameFlags::empty()) {
                Ok(res) if !res.is_empty => {
                    if drm_comp.queue_frame(()).is_ok() {
                        vblank_ready.store(false, std::sync::atomic::Ordering::SeqCst);
                    }
                }
                _ => {}
            }
            let _ = drm_comp.frame_submitted();
        }

        for win in state.space.elements() {
            win.send_frame(&output, state.start_time.elapsed(), Some(Duration::ZERO), |_, _| Some(output.clone()));
        }

        let _ = display.dispatch_clients(&mut state);
        let _ = display.flush_clients();
        let _ = drm.as_fd();
    }

    Ok(())
}
