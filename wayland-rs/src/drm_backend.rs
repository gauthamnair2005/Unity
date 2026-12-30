//! Native Hardware DRM/KMS + GBM + EGL + GLES2 + libseat + libinput TTY backend
//! Supports TWO modes:
//!   1. `--host-unity` (default for LightDM `Unity 7.8 (Wayland)`):
//!      Drives GPU/KMS + libinput 3/4-finger gestures natively in Rust/Wayland (zero Xorg!)
//!      and hosts the 100% REAL unmodified `/opt/unity-7.8/` C++ Unity 7.8 desktop
//!      (Compiz + Nux + real hover animations + real unity-panel-service + all 11 real indicators
//!      + real HUD + real Dash + all X11 & Wayland apps) via hardware GLAMOR fullscreen Xwayland!
//!   2. `--native-shell`: Pure Rust Wayland shell without Xwayland.

use crate::assets::spawn_detached;
use crate::state::{UnityClientState, UnityState};
use calloop::EventLoop;
use smithay::backend::allocator::gbm::{GbmAllocator, GbmBufferFlags, GbmDevice};
use smithay::backend::allocator::Fourcc;
use smithay::backend::drm::compositor::DrmCompositor;
use smithay::backend::drm::exporter::gbm::GbmFramebufferExporter;
use smithay::backend::drm::{DrmDevice, DrmDeviceFd, DrmEvent};
use smithay::backend::egl::{EGLContext, EGLDevice, EGLDisplay};
use smithay::backend::input::InputEvent;
use smithay::backend::libinput::{LibinputInputBackend, LibinputSessionInterface};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::backend::renderer::{ImportDma, ImportEgl};
use smithay::backend::session::libseat::LibSeatSession;
use smithay::backend::session::{Event as SessionEvent, Session};
use smithay::backend::udev::{all_gpus, primary_gpu};
use smithay::output::{Mode, Output, PhysicalProperties, Subpixel};
use smithay::reexports::drm::control::{connector, Device as ControlDevice};
use smithay::reexports::input::{
    ClickMethod, Device as InputDevice, Led, Libinput, ScrollMethod, TapButtonMap,
};
use smithay::reexports::rustix::fs::OFlags;
use smithay::reexports::wayland_server::{Display, ListeningSocket};
use smithay::utils::{DeviceFd, Transform};
use smithay::wayland::dmabuf::DmabufFeedbackBuilder;
use std::cell::RefCell;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::io::AsFd;
use std::path::Path;
use std::process::{Child, Command};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq)]
struct InputPrefs {
    touchpad_natural_scroll: bool,
    touchpad_tap_to_click: bool,
    touchpad_tap_and_drag: bool,
    touchpad_dwt: bool,
    touchpad_two_finger_scroll: bool,
    touchpad_speed: f64,
    mouse_natural_scroll: bool,
    mouse_speed: f64,
    left_handed: bool,
}

impl Default for InputPrefs {
    fn default() -> Self {
        Self {
            touchpad_natural_scroll: true,
            touchpad_tap_to_click: true,
            touchpad_tap_and_drag: true,
            touchpad_dwt: true,
            touchpad_two_finger_scroll: true,
            touchpad_speed: 0.0,
            mouse_natural_scroll: false,
            mouse_speed: 0.0,
            left_handed: false,
        }
    }
}

fn read_input_prefs() -> InputPrefs {
    let mut prefs = InputPrefs::default();
    if let Ok(out) = Command::new("gsettings")
        .args(["list-recursively", "org.gnome.desktop.peripherals.touchpad"])
        .output()
    {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            for line in txt.lines() {
                let mut parts = line.split_whitespace();
                let _schema = parts.next();
                let Some(key) = parts.next() else { continue };
                let Some(val) = parts.next() else { continue };
                match key {
                    "natural-scroll" => prefs.touchpad_natural_scroll = val == "true",
                    "tap-to-click" => prefs.touchpad_tap_to_click = val == "true",
                    "tap-and-drag" => prefs.touchpad_tap_and_drag = val == "true",
                    "disable-while-typing" => prefs.touchpad_dwt = val == "true",
                    "two-finger-scrolling-enabled" => prefs.touchpad_two_finger_scroll = val == "true",
                    "speed" => {
                        if let Ok(v) = val.parse::<f64>() {
                            prefs.touchpad_speed = v.clamp(-1.0, 1.0);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    if let Ok(out) = Command::new("gsettings")
        .args(["list-recursively", "org.gnome.desktop.peripherals.mouse"])
        .output()
    {
        if out.status.success() {
            let txt = String::from_utf8_lossy(&out.stdout);
            for line in txt.lines() {
                let mut parts = line.split_whitespace();
                let _schema = parts.next();
                let Some(key) = parts.next() else { continue };
                let Some(val) = parts.next() else { continue };
                match key {
                    "natural-scroll" => prefs.mouse_natural_scroll = val == "true",
                    "left-handed" => prefs.left_handed = val == "true",
                    "speed" => {
                        if let Ok(v) = val.parse::<f64>() {
                            prefs.mouse_speed = v.clamp(-1.0, 1.0);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    prefs
}

fn apply_input_prefs(dev: &mut InputDevice, prefs: &InputPrefs) {
    let is_touchpad = dev.config_tap_finger_count() > 0;
    if is_touchpad {
        let _ = dev.config_tap_set_enabled(prefs.touchpad_tap_to_click);
        let _ = dev.config_tap_set_button_map(TapButtonMap::LeftRightMiddle);
        let _ = dev.config_tap_set_drag_enabled(prefs.touchpad_tap_and_drag);
        let _ = dev.config_tap_set_drag_lock_enabled(prefs.touchpad_tap_and_drag);
        let _ = dev.config_click_set_method(ClickMethod::Clickfinger);
        let _ = dev.config_dwt_set_enabled(prefs.touchpad_dwt);
        let _ = dev.config_scroll_set_natural_scroll_enabled(prefs.touchpad_natural_scroll);
        let _ = dev.config_scroll_set_method(if prefs.touchpad_two_finger_scroll {
            ScrollMethod::TwoFinger
        } else {
            ScrollMethod::Edge
        });
        let _ = dev.config_accel_set_speed(prefs.touchpad_speed);
        let _ = dev.config_left_handed_set(prefs.left_handed);
    } else {
        let _ = dev.config_scroll_set_natural_scroll_enabled(prefs.mouse_natural_scroll);
        let _ = dev.config_accel_set_speed(prefs.mouse_speed);
        let _ = dev.config_left_handed_set(prefs.left_handed);
    }
}

pub fn pick_free_x_display() -> u32 {
    for n in 10..64 {
        let sock = format!("/tmp/.X11-unix/X{n}");
        let lock = format!("/tmp/.X{n}-lock");
        if !Path::new(&sock).exists() && !Path::new(&lock).exists() {
            return n;
        }
    }
    20
}

fn create_xauth_file(disp_num: u32) -> Option<String> {
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".to_string());
    let path = format!("{runtime}/unity-78-wl-{disp_num}.xauth");
    let _ = std::fs::remove_file(&path);

    let mut rand_bytes = [0u8; 16];
    let mut f = std::fs::File::open("/dev/urandom").ok()?;
    f.read_exact(&mut rand_bytes).ok()?;
    let cookie: String = rand_bytes.iter().map(|b| format!("{b:02x}")).collect();

    // Pre-create 0600 file so only this user can read the Xauthority cookie
    let _ = std::fs::File::create(&path);
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));

    let status = Command::new("/usr/bin/xauth")
        .args(["-f", &path, "add", &format!(":{disp_num}"), ".", &cookie])
        .status()
        .ok()?;
    if status.success() {
        Some(path)
    } else {
        let _ = std::fs::remove_file(&path);
        None
    }
}

pub fn spawn_host_xwayland(
    wl_sock: &str,
    disp_num: u32,
    w: i32,
    h: i32,
) -> anyhow::Result<(Child, Option<String>)> {
    let disp = format!(":{disp_num}");
    let geom = format!("{w}x{h}");
    let xauth = create_xauth_file(disp_num);
    tracing::info!(
        "Spawning hardware GLAMOR Xwayland {disp} ({geom}) on WAYLAND_DISPLAY={wl_sock} (xauth={xauth:?})"
    );
    let mut cmd = Command::new("/usr/bin/Xwayland");
    cmd.args([
        &disp,
        "-br",
        "-fullscreen",
        "-geometry",
        &geom,
        "-glamor",
        "gl",
        "-noreset",
    ]);
    if let Some(ref xp) = xauth {
        cmd.args(["-auth", xp]);
    }
    cmd.env("WAYLAND_DISPLAY", wl_sock)
        .env("XCURSOR_THEME", "DMZ-White")
        .env("XCURSOR_SIZE", "24")
        .env_remove("DISPLAY")
        .env_remove("XAUTHORITY");
    let child = cmd.spawn()?;
    Ok((child, xauth))
}

pub fn run_drm(host_unity: bool, greeter_cmd: Option<String>) -> anyhow::Result<()> {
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
    let drm_dev_id = drm_fd.dev_id().ok();

    let (mut drm, drm_notifier) = DrmDevice::new(drm_fd.clone(), true)?;
    let gbm = GbmDevice::new(drm_fd)?;
    let egl_display = unsafe { EGLDisplay::new(gbm.clone())? };
    let egl_ctx = EGLContext::new(&egl_display)?;
    let mut renderer = unsafe { GlesRenderer::new(egl_ctx)? };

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
                .find_map(|enc| res.filter_crtcs(enc.possible_crtcs()).into_iter().next());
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
    tracing::info!("Active DRM output: {}x{} @ {}mHz (host_unity={})", w, h, refresh, host_unity);

    let mut display: Display<UnityState> = Display::new()?;
    let mut state = UnityState::new(&mut display, w, h)?;
    let is_greeter = greeter_cmd.is_some();
    state.host_unity_mode = host_unity && !is_greeter;
    state.greeter_mode = is_greeter;

    // Bind hardware EGL & DMA-BUF v4 default feedback (with GPU render node)
    // so GLAMOR Xwayland & Mesa Wayland clients initialize full hardware GPU acceleration!
    let _ = renderer.bind_wl_display(&display.handle());
    let dmabuf_formats = renderer.dmabuf_formats();
    let render_dev_id = EGLDevice::device_for_display(&egl_display)
        .ok()
        .and_then(|d| d.try_get_render_node().ok().flatten())
        .map(|n| n.dev_id())
        .or(drm_dev_id);
    if let Some(dev_id) = render_dev_id {
        match DmabufFeedbackBuilder::new(dev_id, dmabuf_formats.clone()).build() {
            Ok(feedback) => {
                tracing::info!("Advertising zwp_linux_dmabuf_v1 v4 GPU feedback (dev_id={dev_id})");
                state
                    .dmabuf_state
                    .create_global_with_default_feedback::<UnityState>(&display.handle(), &feedback);
            }
            Err(_) => {
                state
                    .dmabuf_state
                    .create_global::<UnityState>(&display.handle(), dmabuf_formats.clone());
            }
        }
    } else {
        state
            .dmabuf_state
            .create_global::<UnityState>(&display.handle(), dmabuf_formats.clone());
    }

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

    let mut drm_comp = DrmCompositor::new(
        &output,
        surface,
        None,
        allocator,
        exporter,
        color_formats,
        dmabuf_formats,
        drm.cursor_size(),
        Some(gbm.clone()),
    )?;

    let mut libinput_ctx = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    libinput_ctx
        .udev_assign_seat(&seat_name)
        .map_err(|_| anyhow::anyhow!("Failed to assign libinput seat {seat_name}"))?;
    let mut libinput_handle = libinput_ctx.clone();
    let libinput_backend = LibinputInputBackend::new(libinput_ctx);

    let shared_prefs = Arc::new(Mutex::new(read_input_prefs()));
    let prefs_running = Arc::new(AtomicBool::new(true));
    {
        let sp = Arc::clone(&shared_prefs);
        let pr = Arc::clone(&prefs_running);
        std::thread::spawn(move || {
            while pr.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1200));
                if !pr.load(Ordering::SeqCst) {
                    break;
                }
                let next = read_input_prefs();
                if let Ok(mut g) = sp.lock() {
                    *g = next;
                }
            }
        });
    }

    let input_devices: Rc<RefCell<Vec<InputDevice>>> = Rc::new(RefCell::new(Vec::new()));
    let devs_for_input = Rc::clone(&input_devices);
    let prefs_for_input = Arc::clone(&shared_prefs);
    loop_handle
        .insert_source(libinput_backend, move |ev, _, st| {
            match &ev {
                InputEvent::DeviceAdded { device } => {
                    let mut dev = device.clone();
                    if let Ok(prefs) = prefs_for_input.lock() {
                        apply_input_prefs(&mut dev, &prefs);
                    } else {
                        apply_input_prefs(&mut dev, &InputPrefs::default());
                    }
                    let mut leds = Led::empty();
                    if st.led_caps {
                        leds |= Led::CAPSLOCK;
                    }
                    if st.led_num {
                        leds |= Led::NUMLOCK;
                    }
                    dev.led_update(leds);
                    devs_for_input.borrow_mut().push(dev);
                }
                InputEvent::DeviceRemoved { device } => {
                    devs_for_input.borrow_mut().retain(|d| d != device);
                }
                _ => {}
            }
            st.process_input_event(ev);
        })
        .map_err(|e| anyhow::anyhow!("libinput source error: {e}"))?;

    let session_paused = Arc::new(AtomicBool::new(false));
    let session_just_paused = Arc::new(AtomicBool::new(false));
    let session_just_activated = Arc::new(AtomicBool::new(false));
    let sp_flag = Arc::clone(&session_paused);
    let sjp_flag = Arc::clone(&session_just_paused);
    let sja_flag = Arc::clone(&session_just_activated);
    loop_handle
        .insert_source(notifier, move |ev, _, _| match ev {
            SessionEvent::PauseSession => {
                sp_flag.store(true, Ordering::SeqCst);
                sjp_flag.store(true, Ordering::SeqCst);
            }
            SessionEvent::ActivateSession => {
                sp_flag.store(false, Ordering::SeqCst);
                sja_flag.store(true, Ordering::SeqCst);
            }
        })
        .map_err(|e| anyhow::anyhow!("session notifier error: {e}"))?;

    let vblank_arrived = Arc::new(AtomicBool::new(false));
    let vb_clone = Arc::clone(&vblank_arrived);
    loop_handle
        .insert_source(drm_notifier, move |ev, _, _| {
            if let DrmEvent::VBlank(_) = ev {
                vb_clone.store(true, Ordering::SeqCst);
            }
        })
        .map_err(|e| anyhow::anyhow!("drm notifier error: {e}"))?;

    let mut last_applied_prefs = shared_prefs.lock().map(|g| g.clone()).unwrap_or_default();
    let mut pending_vblank = false;
    let mut last_flip = Instant::now();
    let mut xwayland_child: Option<Child> = None;
    let mut xauth_path: Option<String> = None;
    let mut unity_session_child: Option<Child> = None;
    let mut greeter_child: Option<Child> = None;
    let mut x_disp_num: u32 = 0;
    let mut session_launched = false;
    let xw_launch_time = Instant::now();

    if let Some(ref gcmd) = greeter_cmd {
        tracing::info!("Unite pure-Wayland Greeter mode: spawning `{gcmd}` on WAYLAND_DISPLAY={sock_name}");
        let mut cmd = Command::new("sh");
        cmd.arg("-c")
            .arg(gcmd)
            .env("WAYLAND_DISPLAY", &sock_name)
            .env("XDG_SESSION_TYPE", "wayland")
            .env("GDK_BACKEND", "wayland")
            .env("QT_QPA_PLATFORM", "wayland")
            .env("XCURSOR_THEME", "DMZ-White")
            .env("XCURSOR_SIZE", "24")
            .env_remove("DISPLAY")
            .env_remove("XAUTHORITY");
        greeter_child = Some(cmd.spawn()?);
    } else if host_unity {
        x_disp_num = pick_free_x_display();
        state.hosted_x_display = Some(format!(":{x_disp_num}"));
        let (ch, xp) = spawn_host_xwayland(&sock_name, x_disp_num, w, h)?;
        xwayland_child = Some(ch);
        xauth_path = xp.clone();
        state.hosted_x_auth = xp;
    } else {
        std::env::set_var("MUA_SOFTWARE_GLASS", "1");
        std::env::set_var("XDG_SESSION_TYPE", "wayland");
        std::env::set_var("GDK_BACKEND", "wayland,x11");
        std::env::set_var("QT_QPA_PLATFORM", "wayland;xcb");
        std::env::set_var("MOZ_ENABLE_WAYLAND", "1");
        std::env::set_var("ELECTRON_OZONE_PLATFORM_HINT", "wayland");
        std::env::set_var("GTK_MODULES", "appmenu-gtk-module");
        std::env::set_var("UBUNTU_MENUPROXY", "1");
        std::env::set_var("UNITY_78_UNITE", "1");
        std::env::remove_var("DISPLAY");
        std::env::remove_var("XAUTHORITY");
        let _ = Command::new("dbus-update-activation-environment")
            .args([
                "--systemd",
                "WAYLAND_DISPLAY",
                "XDG_SESSION_TYPE",
                "XDG_CURRENT_DESKTOP",
                "GDK_BACKEND",
                "QT_QPA_PLATFORM",
                "MOZ_ENABLE_WAYLAND",
                "ELECTRON_OZONE_PLATFORM_HINT",
                "GTK_MODULES",
                "UBUNTU_MENUPROXY",
                "MUA_SOFTWARE_GLASS",
                "UNITY_78_UNITE",
            ])
            .status();
        spawn_detached("/opt/unity-7.8/libexec/unity-78-scope-daemon");
        spawn_detached("/opt/unity-7.8/libexec/unity-78-music-player");
        spawn_detached("/opt/unity-7.8/libexec/unity-78-settings-daemon");
        spawn_detached("/opt/unity-7.8/libexec/unity-polkit-agent");
    }

    while state.running {
        while let Ok(Some(stream)) = listener.accept() {
            let _ = display
                .handle()
                .insert_client(stream, Arc::new(UnityClientState::default()));
        }

        // Launch REAL /opt/unity-7.8/bin/unity-7.8-session as soon as GLAMOR Xwayland socket is up!
        if state.host_unity_mode && !session_launched {
            let xs_path = format!("/tmp/.X11-unix/X{x_disp_num}");
            if Path::new(&xs_path).exists() && xw_launch_time.elapsed() >= Duration::from_millis(300) {
                session_launched = true;
                let disp = format!(":{x_disp_num}");
                let target_mode = format!("{w}x{h}");
                tracing::info!("Launching REAL Unity 7.8 session on hosted GLAMOR Xwayland {disp} (native mode {target_mode})");
                let mut cmd = Command::new("/opt/unity-7.8/bin/unity-7.8-session");
                // Keep WAYLAND_DISPLAY private to Xwayland and set XDG_SESSION_TYPE=x11 +
                // libgtk-nocsd for hosted apps so Electron/Chromium (Antigravity, Chrome, VS Code),
                // GTK, and Qt render inside Compiz + Unity 7.8 with classic decorations & menus!
                cmd.env("DISPLAY", &disp)
                    .env_remove("WAYLAND_DISPLAY")
                    .env("XDG_SESSION_TYPE", "x11")
                    .env("XDG_SESSION_DESKTOP", "unity-7.8")
                    .env("GDK_BACKEND", "x11")
                    .env("QT_QPA_PLATFORM", "xcb")
                    .env("ELECTRON_OZONE_PLATFORM_HINT", "x11")
                    .env("GTK_CSD", "0")
                    .env("LD_PRELOAD", "libgtk-nocsd.so.0")
                    .env("UNITY_78_WAYLAND_HOSTED", "1")
                    .env("UNITY_78_TARGET_MODE", &target_mode)
                    .env("XCURSOR_THEME", "DMZ-White")
                    .env("XCURSOR_SIZE", "24");
                if let Some(ref xp) = xauth_path {
                    cmd.env("XAUTHORITY", xp);
                } else {
                    cmd.env_remove("XAUTHORITY");
                }
                if let Ok(ch) = cmd.spawn() {
                    unity_session_child = Some(ch);
                }
            }
        }

        // Exit compositor cleanly when Union Greeter finishes authentication!
        if let Some(ref mut gch) = greeter_child {
            if let Ok(Some(st)) = gch.try_wait() {
                tracing::info!("Union Greeter exited ({st}) — shutting down Unite greeter compositor.");
                state.running = false;
            }
        }

        // Exit compositor cleanly when user clicks Log Out in real Unity 7.8 top bar!
        if let Some(ref mut ch) = unity_session_child {
            if let Ok(Some(_)) = ch.try_wait() {
                tracing::info!("Hosted Unity 7.8 session exited — shutting down Unite Wayland compositor.");
                state.running = false;
            }
        }

        let _ = event_loop.dispatch(Some(Duration::from_millis(6)), &mut state);
        state.space.refresh();
        state.popups.cleanup();
        state.tick_periodic();

        // Live-apply Mouse & Touchpad Settings (reverse/natural scroll, tap, speed, left-handed)
        if let Ok(prefs) = shared_prefs.try_lock() {
            if *prefs != last_applied_prefs {
                last_applied_prefs = prefs.clone();
                for dev in input_devices.borrow_mut().iter_mut() {
                    apply_input_prefs(dev, &last_applied_prefs);
                }
                tracing::info!("Applied live Mouse/Touchpad prefs: {:?}", last_applied_prefs);
            }
        }

        // Sync Caps Lock / Num Lock hardware keyboard LEDs immediately
        if state.leds_dirty {
            state.leds_dirty = false;
            let mut leds = Led::empty();
            if state.led_caps {
                leds |= Led::CAPSLOCK;
            }
            if state.led_num {
                leds |= Led::NUMLOCK;
            }
            for dev in input_devices.borrow_mut().iter_mut() {
                dev.led_update(leds);
            }
        }

        // Handle Ctrl+Alt+F1..F12 VT switching via libseat
        if let Some(vt) = state.pending_vt.take() {
            tracing::info!("Switching TTY to VT {vt}");
            let _ = session.change_vt(vt);
        }

        // Pause / resume DRM + libinput cleanly on VT switch
        if session_just_paused.swap(false, Ordering::SeqCst) {
            libinput_handle.suspend();
            drm.pause();
            pending_vblank = false;
        }
        if session_just_activated.swap(false, Ordering::SeqCst) {
            let _ = drm.activate(false);
            let _ = drm_comp.reset_state();
            let _ = libinput_handle.resume();
            pending_vblank = false;
            state.leds_dirty = true;
            state.host_xwl_has_pointer = false;
            state.host_pointer_reenter = true;
        }

        if vblank_arrived.swap(false, Ordering::SeqCst) {
            let _ = drm_comp.frame_submitted();
            pending_vblank = false;
        } else if pending_vblank && last_flip.elapsed() > Duration::from_millis(250) {
            let _ = drm_comp.frame_submitted();
            pending_vblank = false;
        }

        if !session_paused.load(Ordering::SeqCst) && !pending_vblank {
            let elems = state.build_render_elements(&mut renderer);
            match drm_comp.render_frame(
                &mut renderer,
                &elems,
                [0.10, 0.04, 0.09, 1.0],
                smithay::backend::drm::compositor::FrameFlags::empty(),
            ) {
                Ok(res) if !res.is_empty => {
                    if drm_comp.queue_frame(()).is_ok() {
                        pending_vblank = true;
                        last_flip = Instant::now();
                    }
                }
                _ => {}
            }
        }

        for win in state.space.elements() {
            win.send_frame(&output, state.start_time.elapsed(), Some(Duration::ZERO), |_, _| Some(output.clone()));
        }
        // CRITICAL for Xwayland cursors: xwayland-cursor.c attaches a wl_surface.frame callback
        // to the cursor WlSurface on every cursor change (e.g. arrow -> I-beam -> arrow) and will
        // NOT commit subsequent cursor updates until that frame callback fires!
        if let smithay::input::pointer::CursorImageStatus::Surface(ref surf) = state.cursor_status {
            smithay::desktop::utils::send_frames_surface_tree(
                surf,
                &output,
                state.start_time.elapsed(),
                Some(Duration::ZERO),
                |_, _| Some(output.clone()),
            );
        }

        let _ = display.dispatch_clients(&mut state);
        let _ = display.flush_clients();
        let _ = drm.as_fd();
    }

    prefs_running.store(false, Ordering::SeqCst);
    if !is_greeter {
        let _ = Command::new("systemctl")
            .args(["--user", "stop", "unity-78-session.target", "graphical-session.target"])
            .status();
    }
    if let Some(mut gch) = greeter_child {
        let _ = gch.kill();
    }
    if let Some(mut ch) = unity_session_child {
        let _ = ch.kill();
    }
    if let Some(mut ch) = xwayland_child {
        let _ = ch.kill();
    }
    if let Some(ref xp) = xauth_path {
        let _ = std::fs::remove_file(xp);
    }

    Ok(())
}
