//! Core Smithay 0.7.1 Wayland Compositor State for Unity 7.8.1 (Wayland)
//! Handles all Wayland protocols (wl_compositor, wl_shm, wl_seat, wl_output, xdg_shell,
//! xdg_decoration SSD, wl_data_device), 4 Virtual Desktops, Ambiance SSD window frames,
//! native 3/4-finger libinput swipe/pinch gestures, live Dash scopes search, HUD, and Expo.

use crate::appmenu::{
    fetch_app_menu_for_window, invoke_dbus_menu_target, search_hud_items, AppMenuTree,
    MenuInvokeTarget,
};
use crate::assets::{
    query_scope_daemon, resolve_scope_icon, running_comm_set, scan_audio_sinks, scan_bt_devices,
    scan_wifi_networks, search_local_files, set_backlight_pct, set_volume_pct, spawn_detached,
    toggle_volume_mute, AudioSink, BtDevice, DashSection, ScopeItem, TileKind, UnityAssets,
    WifiNetwork,
};
use crate::ui::{
    render_shell_overlay, render_wallpaper_buffer, render_window_frame, work_area, CcPage,
    ContextMenuAction, ContextMenuItem, ContextMenuState, IndicatorMenu, UiHitAction,
    UiShellState, BORDER_W, PANEL_H, TITLEBAR_H,
};
use chrono::{Datelike, Local};
use cairo::{Context, Format, ImageSurface};
use smithay::backend::allocator::dmabuf::Dmabuf;
use smithay::backend::allocator::Fourcc;
use smithay::backend::input::{
    AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, GestureBeginEvent,
    GestureEndEvent, GesturePinchUpdateEvent, GestureSwipeUpdateEvent, InputBackend, InputEvent,
    KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
};
use smithay::backend::renderer::element::memory::{
    MemoryRenderBuffer, MemoryRenderBufferRenderElement,
};
use smithay::backend::renderer::element::surface::{
    render_elements_from_surface_tree, WaylandSurfaceRenderElement,
};
use smithay::backend::renderer::element::{AsRenderElements, Kind};
use smithay::backend::renderer::gles::GlesRenderer;
use smithay::delegate_compositor;
use smithay::delegate_data_device;
use smithay::delegate_dmabuf;
use smithay::delegate_output;
use smithay::delegate_seat;
use smithay::delegate_shm;
use smithay::delegate_viewporter;
use smithay::delegate_xdg_decoration;
use smithay::delegate_xdg_shell;
use smithay::desktop::{PopupKind, PopupManager, Space, Window, WindowSurfaceType};
use smithay::input::keyboard::{FilterResult, Keycode, Keysym, XkbConfig};
use smithay::input::pointer::{
    AxisFrame, ButtonEvent, CursorImageStatus, CursorImageSurfaceData, MotionEvent,
};
use smithay::input::{Seat, SeatHandler, SeatState};
use smithay::output::Output;
use smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode as DecoMode;
use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel;
use smithay::reexports::wayland_server::backend::{ClientData, ClientId, DisconnectReason};
use smithay::reexports::wayland_server::protocol::wl_buffer;
use smithay::reexports::wayland_server::protocol::wl_seat::WlSeat;
use smithay::reexports::wayland_server::protocol::wl_surface::WlSurface;
use smithay::reexports::wayland_server::{Display, DisplayHandle, Resource};
use smithay::render_elements;
use smithay::utils::{Logical, Point, Serial, Size, Transform, SERIAL_COUNTER};
use smithay::wayland::buffer::BufferHandler;
use smithay::wayland::compositor::{
    with_states, CompositorClientState, CompositorHandler, CompositorState,
};
use smithay::wayland::dmabuf::{DmabufGlobal, DmabufHandler, DmabufState, ImportNotifier};
use smithay::wayland::output::{OutputHandler, OutputManagerState};
use smithay::wayland::selection::data_device::{
    ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
};
use smithay::wayland::selection::SelectionHandler;
use smithay::wayland::shell::xdg::decoration::{XdgDecorationHandler, XdgDecorationState};
use smithay::wayland::shell::xdg::{
    PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
    XdgToplevelSurfaceData,
};
use smithay::wayland::shm::{ShmHandler, ShmState};
use smithay::wayland::viewporter::ViewporterState;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

render_elements! {
    pub UnityRenderElement<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Memory=MemoryRenderBufferRenderElement<GlesRenderer>,
}

#[derive(Default)]
pub struct UnityClientState {
    pub compositor_state: CompositorClientState,
}

impl ClientData for UnityClientState {
    fn initialized(&self, _client_id: ClientId) {}
    fn disconnected(&self, _client_id: ClientId, _reason: DisconnectReason) {}
}

pub struct WindowMeta {
    pub desktop: usize,
    pub maximized: bool,
    pub minimized: bool,
    pub uses_ssd: bool,
    pub saved_loc: Point<i32, Logical>,
    pub saved_size: Size<i32, Logical>,
    pub frame_buf: Option<MemoryRenderBuffer>,
    pub frame_key: (i32, i32, String, bool),
}

pub struct ActiveDrag {
    pub window: Window,
    pub start_pointer: Point<f64, Logical>,
    pub start_win_loc: Point<i32, Logical>,
}

pub struct ActiveResize {
    pub window: Window,
    pub edges: xdg_toplevel::ResizeEdge,
    pub start_pointer: Point<f64, Logical>,
    pub start_win_loc: Point<i32, Logical>,
    pub start_win_size: Size<i32, Logical>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActiveSlider {
    Brightness,
    Volume,
}

#[allow(dead_code)]
pub struct UnityState {
    pub display_handle: DisplayHandle,
    pub running: bool,
    pub start_time: Instant,
    pub screen_size: Size<i32, Logical>,

    // Smithay protocol states
    pub compositor_state: CompositorState,
    pub xdg_shell_state: XdgShellState,
    pub xdg_decoration_state: XdgDecorationState,
    pub shm_state: ShmState,
    pub dmabuf_state: DmabufState,
    pub viewporter_state: ViewporterState,
    pub output_manager_state: OutputManagerState,
    pub seat_state: SeatState<Self>,
    pub data_device_state: DataDeviceState,
    pub popups: PopupManager,

    // Host-Unity mode: hosts REAL unmodified /opt/unity-7.8 (Compiz/Nux/Panel/Indicators/HUD/Dash)
    // inside hardware-accelerated fullscreen GLAMOR Xwayland on top of Unite!
    pub host_unity_mode: bool,
    // Pure-Wayland Union Greeter mode: hosts fullscreen `union-greeter` directly on Unite with zero shell chrome!
    pub greeter_mode: bool,
    pub hosted_x_display: Option<String>,
    pub hosted_x_auth: Option<String>,
    pub host_xwl_has_pointer: bool,
    pub host_pointer_reenter: bool,
    pub last_pointer_reenter_try: Instant,
    pub cursor_status: CursorImageStatus,
    pub led_caps: bool,
    pub led_num: bool,
    pub leds_dirty: bool,
    pub pending_vt: Option<i32>,
    pub fn_lock_active: bool,
    pub hw_media_keys_seen: bool,

    pub space: Space<Window>,
    pub seat: Seat<Self>,
    pub output: Option<Output>,
    pub window_meta: HashMap<u32, WindowMeta>,
    pub active_drag: Option<ActiveDrag>,
    pub active_resize: Option<ActiveResize>,
    pub active_slider: Option<ActiveSlider>,
    pub last_slider_hw_apply: Instant,
    pub pointer_pos: Point<f64, Logical>,
    pub show_desktop: bool,

    // Native 3/4-finger libinput gesture accumulator + smooth key-release scheduler
    pub swipe_fingers: u32,
    pub swipe_dx: f64,
    pub swipe_dy: f64,
    pub pinch_scale: f64,
    pub last_gesture_time: Instant,
    pub pending_key_release: Option<(Instant, Vec<u32>)>,

    // Unity 7.8 assets & UI shell chrome
    pub assets: UnityAssets,
    pub ui: UiShellState,
    pub wallpaper_buf: Option<MemoryRenderBuffer>,
    pub overlay_buf: Option<MemoryRenderBuffer>,
    pub cursor_buf: MemoryRenderBuffer,
    pub overlay_dirty: bool,
    pub wallpaper_dirty: bool,
    pub last_status_tick: Instant,
    pub pending_dash_results: Arc<Mutex<Option<(u64, Vec<DashSection>)>>>,
    pub pending_dash_preview: Arc<Mutex<Option<(String, ScopeItem, String)>>>,
    pub pending_cc_wifi: Arc<Mutex<Option<Vec<WifiNetwork>>>>,
    pub pending_cc_bt: Arc<Mutex<Option<Vec<BtDevice>>>>,
    pub pending_cc_audio: Arc<Mutex<Option<Vec<AudioSink>>>>,
    pub pending_app_menu: Arc<Mutex<Option<AppMenuTree>>>,
    pub focused_menu_key: (u32, String),
    pub menu_retry_at: Option<(Instant, u32, String, String)>,
    pub alt_l_pressed_alone: bool,
    pub dash_search_seq: u64,
    pub socket_name: String,
}

fn build_cursor_buffer() -> MemoryRenderBuffer {
    let (w, h) = (24, 24);
    let mut surf = ImageSurface::create(Format::ARgb32, w, h).expect("cursor surface");
    {
        let cr = Context::new(&surf).expect("cursor ctx");
        cr.set_operator(cairo::Operator::Source);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.0);
        let _ = cr.paint();
        cr.set_operator(cairo::Operator::Over);
        // Classic crisp DMZ-White arrow cursor with black outline
        cr.move_to(2.0, 2.0);
        cr.line_to(2.0, 19.0);
        cr.line_to(6.5, 14.8);
        cr.line_to(9.8, 21.2);
        cr.line_to(12.2, 20.0);
        cr.line_to(8.9, 13.6);
        cr.line_to(14.8, 13.6);
        cr.close_path();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        let _ = cr.fill_preserve();
        cr.set_source_rgb(0.08, 0.08, 0.08);
        cr.set_line_width(1.3);
        let _ = cr.stroke();
    }
    surf.flush();
    let data = surf.data().expect("cursor data").to_vec();
    MemoryRenderBuffer::from_slice(&data, Fourcc::Argb8888, (w, h), 1, Transform::Normal, None)
}

impl UnityState {
    pub fn new(display: &mut Display<Self>, screen_w: i32, screen_h: i32) -> anyhow::Result<Self> {
        let dh = display.handle();
        let compositor_state = CompositorState::new::<Self>(&dh);
        let xdg_shell_state = XdgShellState::new::<Self>(&dh);
        let xdg_decoration_state = XdgDecorationState::new::<Self>(&dh);
        let shm_state = ShmState::new::<Self>(&dh, vec![]);
        let dmabuf_state = DmabufState::new();
        let viewporter_state = ViewporterState::new::<Self>(&dh);
        let output_manager_state = OutputManagerState::new_with_xdg_output::<Self>(&dh);
        let data_device_state = DataDeviceState::new::<Self>(&dh);
        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&dh, "seat0");
        let _ = seat.add_keyboard(XkbConfig::default(), 250, 30);
        seat.add_pointer();

        let assets = UnityAssets::load();
        let mut ui = UiShellState::default();
        ui.active_title = assets.host_os_title.clone();
        ui.running_bins = running_comm_set();

        let mut state = Self {
            display_handle: dh,
            running: true,
            start_time: Instant::now(),
            screen_size: (screen_w, screen_h).into(),
            compositor_state,
            xdg_shell_state,
            xdg_decoration_state,
            shm_state,
            dmabuf_state,
            viewporter_state,
            output_manager_state,
            seat_state,
            data_device_state,
            popups: PopupManager::default(),
            host_unity_mode: false,
            greeter_mode: false,
            hosted_x_display: None,
            hosted_x_auth: None,
            host_xwl_has_pointer: false,
            host_pointer_reenter: true,
            last_pointer_reenter_try: Instant::now() - Duration::from_secs(2),
            cursor_status: CursorImageStatus::default_named(),
            led_caps: false,
            led_num: false,
            leds_dirty: false,
            pending_vt: None,
            fn_lock_active: false,
            hw_media_keys_seen: false,
            space: Space::default(),
            seat,
            output: None,
            window_meta: HashMap::new(),
            active_drag: None,
            active_resize: None,
            active_slider: None,
            last_slider_hw_apply: Instant::now() - Duration::from_secs(1),
            pointer_pos: Point::from(((screen_w / 2) as f64, (screen_h / 2) as f64)),
            show_desktop: false,
            swipe_fingers: 0,
            swipe_dx: 0.0,
            swipe_dy: 0.0,
            pinch_scale: 1.0,
            last_gesture_time: Instant::now() - Duration::from_secs(2),
            pending_key_release: None,
            assets,
            ui,
            wallpaper_buf: None,
            overlay_buf: None,
            cursor_buf: build_cursor_buffer(),
            overlay_dirty: true,
            wallpaper_dirty: true,
            last_status_tick: Instant::now(),
            pending_dash_results: Arc::new(Mutex::new(None)),
            pending_dash_preview: Arc::new(Mutex::new(None)),
            pending_cc_wifi: Arc::new(Mutex::new(None)),
            pending_cc_bt: Arc::new(Mutex::new(None)),
            pending_cc_audio: Arc::new(Mutex::new(None)),
            pending_app_menu: Arc::new(Mutex::new(None)),
            focused_menu_key: (0, String::new()),
            menu_retry_at: None,
            alt_l_pressed_alone: false,
            dash_search_seq: 0,
            socket_name: String::new(),
        };
        state.refresh_hud_items();
        Ok(state)
    }

    pub fn window_id(w: &Window) -> u32 {
        w.toplevel().map(|t| t.wl_surface().id().protocol_id()).unwrap_or(0)
    }

    pub fn window_title(w: &Window) -> String {
        w.toplevel()
            .and_then(|t| {
                with_states(t.wl_surface(), |states| {
                    states
                        .data_map
                        .get::<XdgToplevelSurfaceData>()
                        .and_then(|d| d.lock().ok().and_then(|g| g.title.clone()))
                })
            })
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Application".to_string())
    }

    pub fn window_app_id(w: &Window) -> String {
        w.toplevel()
            .and_then(|t| {
                with_states(t.wl_surface(), |states| {
                    states
                        .data_map
                        .get::<XdgToplevelSurfaceData>()
                        .and_then(|d| d.lock().ok().and_then(|g| g.app_id.clone()))
                })
            })
            .unwrap_or_default()
    }

    pub fn window_client_pid(&self, w: &Window) -> u32 {
        w.toplevel()
            .and_then(|t| self.display_handle.get_client(t.wl_surface().id()).ok())
            .and_then(|c| c.get_credentials(&self.display_handle).ok())
            .map(|cr| cr.pid as u32)
            .unwrap_or(0)
    }

    fn resolve_icon_for_app(&self, app_id: &str, title: &str) -> String {
        let aid = app_id.trim().to_lowercase();
        let tl = title.trim().to_lowercase();
        if !aid.is_empty() {
            if let Some(found) = self.assets.apps_index.iter().find(|a| {
                let id_stem = a.id.trim_end_matches(".desktop").to_lowercase();
                id_stem == aid || a.bin_name == aid || aid.ends_with(&format!(".{}", a.bin_name))
            }) {
                return found.icon_name.clone();
            }
        }
        if !tl.is_empty() {
            if let Some(found) = self
                .assets
                .apps_index
                .iter()
                .find(|a| a.name.to_lowercase() == tl || tl.contains(&a.name.to_lowercase()))
            {
                return found.icon_name.clone();
            }
        }
        String::new()
    }

    fn spawn_app_menu_fetch(&mut self, pid: u32, app_id: String, title: String) {
        let dest = Arc::clone(&self.pending_app_menu);
        std::thread::spawn(move || {
            let tree = fetch_app_menu_for_window(pid, &app_id, &title);
            if let Ok(mut g) = dest.lock() {
                *g = Some(tree);
            }
        });
    }

    fn execute_menu_target(&mut self, target: MenuInvokeTarget) {
        match target {
            MenuInvokeTarget::None => {}
            MenuInvokeTarget::WmAction(act) => self.handle_wm_action(&act),
            MenuInvokeTarget::ShellCommand(cmd) => self.execute_command_or_logout(&cmd),
            other => invoke_dbus_menu_target(other),
        }
    }

    pub fn tick_periodic(&mut self) {
        // Consume async Dash search & hydration results
        if let Ok(mut guard) = self.pending_dash_results.lock() {
            if let Some((seq, secs)) = guard.take() {
                if seq == self.dash_search_seq && self.ui.dash_open {
                    self.ui.dash_sections = secs;
                    self.ui.dash_searching = false;
                    self.overlay_dirty = true;
                }
            }
        }
        if let Ok(mut guard) = self.pending_dash_preview.lock() {
            if let Some(prev) = guard.take() {
                if self.ui.dash_open {
                    self.ui.dash_preview = Some(prev);
                    self.overlay_dirty = true;
                }
            }
        }
        // Consume async Control Center Wi-Fi / Bluetooth / Audio scan results
        if let Ok(mut guard) = self.pending_cc_wifi.lock() {
            if let Some(nets) = guard.take() {
                self.assets.cc.wifi_networks = nets;
                self.overlay_dirty = true;
            }
        }
        if let Ok(mut guard) = self.pending_cc_bt.lock() {
            if let Some(devs) = guard.take() {
                self.assets.cc.bt_devices = devs;
                self.overlay_dirty = true;
            }
        }
        if let Ok(mut guard) = self.pending_cc_audio.lock() {
            if let Some(sinks) = guard.take() {
                self.assets.cc.audio_sinks = sinks;
                self.overlay_dirty = true;
            }
        }
        // Consume async live Global Menu / AppMenu D-Bus fetch results
        let incoming_menu = self
            .pending_app_menu
            .lock()
            .ok()
            .and_then(|mut g| g.take());
        if let Some(tree) = incoming_menu {
            if tree.pid == self.focused_menu_key.0 {
                let empty = tree.top_menus.is_empty();
                let pid = tree.pid;
                let aid = tree.app_id.clone();
                let title = tree.app_title.clone();
                self.ui.app_menu = tree;
                if self.ui.hud_open {
                    self.refresh_hud_items();
                }
                self.overlay_dirty = true;
                // Newly launched apps often export their D-Bus menu ~250ms after first map;
                // schedule a single retry if the initial fetch returned empty.
                if empty && pid > 0 && self.menu_retry_at.is_none() {
                    self.menu_retry_at =
                        Some((Instant::now() + Duration::from_millis(550), pid, aid, title));
                } else if !empty {
                    self.menu_retry_at = None;
                }
            }
        }
        if let Some((due, pid, _, _)) = self.menu_retry_at.as_ref() {
            if Instant::now() >= *due {
                let (_, rpid, raid, rtitle) = self.menu_retry_at.take().unwrap();
                if rpid == self.focused_menu_key.0 && self.ui.app_menu.top_menus.is_empty() {
                    self.spawn_app_menu_fetch(rpid, raid, rtitle);
                }
            } else if *pid != self.focused_menu_key.0 {
                self.menu_retry_at = None;
            }
        }

        // Complete delayed synthetic gesture key-combo release cleanly so Compiz never drops shortcuts
        if let Some((due, _)) = self.pending_key_release {
            if Instant::now() >= due {
                if let Some((_, codes)) = self.pending_key_release.take() {
                    if let Some(kb) = self.seat.get_keyboard() {
                        let t = self.start_time.elapsed().as_millis() as u32;
                        for &c in codes.iter().rev() {
                            let serial = SERIAL_COUNTER.next_serial();
                            kb.input::<(), _>(
                                self,
                                Keycode::from(c + 8),
                                KeyState::Released,
                                serial,
                                t,
                                |_, _, _| FilterResult::Forward,
                            );
                        }
                    }
                }
            }
        }

        // Closed-loop Xwayland pointer handshake:
        // Never assume Xwayland bound wl_pointer after an arbitrary fixed timeout (cold boots vary!).
        // Keep sending a clean leave+enter every 350ms until Xwayland acknowledges wl_pointer.enter
        // by calling wl_pointer.set_cursor (which flips host_xwl_has_pointer = true in cursor_image).
        if self.host_unity_mode
            && !self.host_xwl_has_pointer
            && self.last_pointer_reenter_try.elapsed() >= Duration::from_millis(350)
            && self.space.elements().next().is_some()
        {
            self.last_pointer_reenter_try = Instant::now();
            self.host_pointer_reenter = true;
            let t = self.start_time.elapsed().as_millis() as u32;
            self.update_pointer(self.pointer_pos.x, self.pointer_pos.y, t);
        }

        if self.last_status_tick.elapsed() >= Duration::from_secs(2) {
            self.last_status_tick = Instant::now();
            if !self.host_unity_mode && !self.greeter_mode {
                self.ui.running_bins = running_comm_set();
                if self.assets.reload_wallpaper_if_changed() {
                    self.wallpaper_dirty = true;
                }
                self.assets.reload_live_state();
                self.overlay_dirty = true;
            }
        }
    }

    pub fn ensure_buffers(&mut self) {
        let (w, h) = (self.screen_size.w.max(320), self.screen_size.h.max(240));
        if self.wallpaper_dirty || self.wallpaper_buf.is_none() {
            if let Ok(bytes) = render_wallpaper_buffer(&self.assets, w, h) {
                self.wallpaper_buf = Some(MemoryRenderBuffer::from_slice(
                    &bytes,
                    Fourcc::Argb8888,
                    (w, h),
                    1,
                    Transform::Normal,
                    None,
                ));
                self.wallpaper_dirty = false;
            }
        }
        if self.overlay_dirty || self.overlay_buf.is_none() {
            if let Ok(bytes) = render_shell_overlay(&mut self.assets, &mut self.ui, w, h) {
                self.overlay_buf = Some(MemoryRenderBuffer::from_slice(
                    &bytes,
                    Fourcc::Argb8888,
                    (w, h),
                    1,
                    Transform::Normal,
                    None,
                ));
                self.overlay_dirty = false;
            }
        }
    }

    /// Builds the full layered Unity 7.8.1 frame for Smithay's GLES2 renderer (top-to-bottom).
    pub fn build_render_elements(&mut self, renderer: &mut GlesRenderer) -> Vec<UnityRenderElement> {
        // In --host-unity or --greeter-cmd (Union) mode, render the cursor on top and the
        // hardware-accelerated fullscreen Wayland/Xwayland surface directly at (0,0) with zero shell chrome!
        if self.host_unity_mode || self.greeter_mode {
            let mut elems: Vec<UnityRenderElement> = Vec::new();

            // 1. Topmost layer: Xwayland cursor surface (arrow, I-beam, resize, hand, etc.)
            //    or our crisp DMZ-White fallback arrow cursor so the pointer is ALWAYS visible on DRM!
            let mut drew_surface_cursor = false;
            match &self.cursor_status {
                CursorImageStatus::Hidden => {
                    drew_surface_cursor = true;
                }
                CursorImageStatus::Surface(surf) => {
                    let hotspot: Point<i32, Logical> = with_states(surf, |states| {
                        states
                            .data_map
                            .get::<CursorImageSurfaceData>()
                            .map(|d| d.lock().unwrap().hotspot)
                            .unwrap_or_else(|| (0, 0).into())
                    });
                    let cur_loc: Point<i32, Logical> = (
                        self.pointer_pos.x as i32 - hotspot.x,
                        self.pointer_pos.y as i32 - hotspot.y,
                    )
                        .into();
                    let cur_elems: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                        render_elements_from_surface_tree(
                            renderer,
                            surf,
                            cur_loc.to_physical(1),
                            1.0,
                            1.0,
                            Kind::Cursor,
                        );
                    if !cur_elems.is_empty() {
                        drew_surface_cursor = true;
                        for ce in cur_elems {
                            elems.push(UnityRenderElement::Surface(ce));
                        }
                    }
                }
                _ => {}
            }
            if !drew_surface_cursor {
                if let Ok(el) = MemoryRenderBufferRenderElement::from_buffer(
                    renderer,
                    (self.pointer_pos.x, self.pointer_pos.y),
                    &self.cursor_buf,
                    None,
                    None,
                    None,
                    Kind::Cursor,
                ) {
                    elems.push(UnityRenderElement::Memory(el));
                }
            }

            // 2. Fullscreen surface + any client xdg_popups (Union Greeter / Xwayland!)
            let windows: Vec<Window> = self.space.elements().rev().cloned().collect();
            for win in windows {
                let loc = self.space.element_location(&win).unwrap_or((0, 0).into());
                if let Some(top) = win.toplevel() {
                    for (popup, popup_offset) in PopupManager::popups_for_surface(top.wl_surface()) {
                        let ploc = loc + popup_offset - popup.geometry().loc;
                        let pe: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                            render_elements_from_surface_tree(
                                renderer,
                                popup.wl_surface(),
                                ploc.to_physical(1),
                                1.0,
                                1.0,
                                Kind::Unspecified,
                            );
                        for e in pe {
                            elems.push(UnityRenderElement::Surface(e));
                        }
                    }
                }
                let surf_elems: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                    win.render_elements(renderer, loc.to_physical(1), 1.0.into(), 1.0);
                for se in surf_elems {
                    elems.push(UnityRenderElement::Surface(se));
                }
            }
            if elems.len() <= 1 {
                self.ensure_buffers();
                if let Some(ref wp) = self.wallpaper_buf {
                    if let Ok(el) = MemoryRenderBufferRenderElement::from_buffer(
                        renderer,
                        (0.0, 0.0),
                        wp,
                        None,
                        None,
                        None,
                        Kind::Unspecified,
                    ) {
                        elems.push(UnityRenderElement::Memory(el));
                    }
                }
            }
            return elems;
        }

        self.ensure_buffers();
        let mut elems: Vec<UnityRenderElement> = Vec::new();

        // 1. Topmost: Client cursor surface (I-beam, hand, resize) or crisp DMZ-White fallback arrow
        let mut drew_surface_cursor = false;
        match &self.cursor_status {
            CursorImageStatus::Hidden => {
                drew_surface_cursor = true;
            }
            CursorImageStatus::Surface(surf) => {
                let hotspot: Point<i32, Logical> = with_states(surf, |states| {
                    states
                        .data_map
                        .get::<CursorImageSurfaceData>()
                        .map(|d| d.lock().unwrap().hotspot)
                        .unwrap_or_else(|| (0, 0).into())
                });
                let cur_loc: Point<i32, Logical> = (
                    self.pointer_pos.x as i32 - hotspot.x,
                    self.pointer_pos.y as i32 - hotspot.y,
                )
                    .into();
                let cur_elems: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                    render_elements_from_surface_tree(
                        renderer,
                        surf,
                        cur_loc.to_physical(1),
                        1.0,
                        1.0,
                        Kind::Cursor,
                    );
                if !cur_elems.is_empty() {
                    drew_surface_cursor = true;
                    for ce in cur_elems {
                        elems.push(UnityRenderElement::Surface(ce));
                    }
                }
            }
            _ => {}
        }
        if !drew_surface_cursor {
            if let Ok(cur) = MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                (self.pointer_pos.x, self.pointer_pos.y),
                &self.cursor_buf,
                None,
                None,
                None,
                Kind::Cursor,
            ) {
                elems.push(UnityRenderElement::Memory(cur));
            }
        }

        // 2. Unity 7.8 Shell Overlay (Panel, Launcher, Control Center, Notification Center, Dash, HUD, Expo)
        if let Some(ref ov) = self.overlay_buf {
            if let Ok(el) = MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                (0.0, 0.0),
                ov,
                None,
                None,
                None,
                Kind::Unspecified,
            ) {
                elems.push(UnityRenderElement::Memory(el));
            }
        }

        // 3. Active Desktop's Wayland Windows (+ Unity 7.8 SSD frame ONLY for non-maximized SSD apps!)
        if !self.show_desktop && !self.ui.expo_open {
            let focused_surf = self.seat.get_keyboard().and_then(|k| k.current_focus());
            let windows: Vec<Window> = self.space.elements().rev().cloned().collect();
            for win in windows {
                let wid = Self::window_id(&win);
                let desktop = self.window_meta.get(&wid).map(|m| m.desktop).unwrap_or(0);
                let minimized = self.window_meta.get(&wid).map(|m| m.minimized).unwrap_or(false);
                if desktop != self.ui.current_desktop || minimized {
                    continue;
                }
                let (wax, way, _, _) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
                let loc = self.space.element_location(&win).unwrap_or((wax + 60, way + 50).into());
                let geo = win.geometry();
                let cw = geo.size.w.max(200);
                let ch = geo.size.h.max(120);
                let title = Self::window_title(&win);
                let is_focused = focused_surf
                    .as_ref()
                    .and_then(|fs| win.toplevel().map(|t| t.wl_surface() == fs))
                    .unwrap_or(false);

                // Client xdg_popup menus / dropdowns above window surface
                if let Some(top) = win.toplevel() {
                    for (popup, popup_offset) in PopupManager::popups_for_surface(top.wl_surface()) {
                        let ploc = loc + popup_offset - popup.geometry().loc;
                        let pe: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                            render_elements_from_surface_tree(
                                renderer,
                                popup.wl_surface(),
                                ploc.to_physical(1),
                                1.0,
                                1.0,
                                Kind::Unspecified,
                            );
                        for e in pe {
                            elems.push(UnityRenderElement::Surface(e));
                        }
                    }
                }

                // Client Wayland surface elements (including subsurfaces / popups)
                let surf_elems: Vec<WaylandSurfaceRenderElement<GlesRenderer>> =
                    win.render_elements(renderer, loc.to_physical(1), 1.0.into(), 1.0);
                for se in surf_elems {
                    elems.push(UnityRenderElement::Surface(se));
                }

                // Draw Unity 7.8 Chameleon SSD frame ONLY when window requested SSD and is not maximized
                let meta = self.window_meta.entry(wid).or_insert(WindowMeta {
                    desktop: self.ui.current_desktop,
                    maximized: false,
                    minimized: false,
                    uses_ssd: false,
                    saved_loc: loc,
                    saved_size: (cw, ch).into(),
                    frame_buf: None,
                    frame_key: (0, 0, String::new(), false),
                });
                if meta.uses_ssd && !meta.maximized {
                    let key = (cw, ch, title.clone(), is_focused);
                    if meta.frame_buf.is_none() || meta.frame_key != key {
                        if let Ok((bytes, fw, fh)) =
                            render_window_frame(&self.assets, cw, ch, &title, is_focused, None)
                        {
                            meta.frame_buf = Some(MemoryRenderBuffer::from_slice(
                                &bytes,
                                Fourcc::Argb8888,
                                (fw, fh),
                                1,
                                Transform::Normal,
                                None,
                            ));
                            meta.frame_key = key;
                        }
                    }
                    if let Some(ref fb) = meta.frame_buf {
                        if let Ok(el) = MemoryRenderBufferRenderElement::from_buffer(
                            renderer,
                            ((loc.x - BORDER_W) as f64, (loc.y - TITLEBAR_H) as f64),
                            fb,
                            None,
                            None,
                            None,
                            Kind::Unspecified,
                        ) {
                            elems.push(UnityRenderElement::Memory(el));
                        }
                    }
                }
            }
        }

        // 4. Bottommost: Desktop Wallpaper
        if let Some(ref wp) = self.wallpaper_buf {
            if let Ok(el) = MemoryRenderBufferRenderElement::from_buffer(
                renderer,
                (0.0, 0.0),
                wp,
                None,
                None,
                None,
                Kind::Unspecified,
            ) {
                elems.push(UnityRenderElement::Memory(el));
            }
        }

        elems
    }

    // ---------------- SHELL OVERLAY & DASH LOGIC ----------------
    pub fn toggle_dash(&mut self) {
        self.ui.open_menu = IndicatorMenu::None;
        self.ui.open_appmenu_idx = None;
        self.ui.open_appmenu_sub_idx = None;
        self.ui.hud_open = false;
        self.ui.expo_open = false;
        self.ui.dash_open = !self.ui.dash_open;
        if self.ui.dash_open {
            self.ui.dash_preview = None;
            self.trigger_dash_search();
        } else {
            self.ui.dash_query.clear();
            self.ui.dash_sections.clear();
            self.ui.dash_preview = None;
            spawn_detached("pkill -USR1 -f unity-78-scope-daemon");
        }
        self.overlay_dirty = true;
    }

    pub fn toggle_hud(&mut self) {
        self.ui.open_menu = IndicatorMenu::None;
        self.ui.open_appmenu_idx = None;
        self.ui.open_appmenu_sub_idx = None;
        self.ui.dash_open = false;
        self.ui.expo_open = false;
        self.ui.hud_open = !self.ui.hud_open;
        if self.ui.hud_open {
            self.ui.hud_query.clear();
            self.ui.hud_selected_idx = 0;
            // Refresh the focused app's live Global Menu tree so HUD is always up-to-date
            if self.focused_menu_key.0 > 0 {
                self.spawn_app_menu_fetch(
                    self.focused_menu_key.0,
                    self.ui.active_app_id.clone(),
                    self.ui.active_title.clone(),
                );
            }
            self.refresh_hud_items();
        }
        self.overlay_dirty = true;
    }

    pub fn toggle_expo(&mut self) {
        self.ui.open_menu = IndicatorMenu::None;
        self.ui.open_appmenu_idx = None;
        self.ui.open_appmenu_sub_idx = None;
        self.ui.dash_open = false;
        self.ui.hud_open = false;
        self.ui.expo_open = !self.ui.expo_open;
        self.overlay_dirty = true;
    }

    pub fn switch_desktop(&mut self, next: usize) {
        self.ui.current_desktop = next % self.ui.desktops_count.max(1);
        self.ui.expo_open = false;
        self.show_desktop = false;
        self.update_active_title();
        self.overlay_dirty = true;
    }

    fn update_active_title(&mut self) {
        let top = self
            .space
            .elements()
            .rev()
            .find(|w| {
                let wid = Self::window_id(w);
                self.window_meta.get(&wid).map(|m| m.desktop == self.ui.current_desktop && !m.minimized).unwrap_or(true)
            })
            .cloned();
        if let Some(w) = top {
            let wid = Self::window_id(&w);
            let title = Self::window_title(&w);
            let app_id = Self::window_app_id(&w);
            let pid = self.window_client_pid(&w);
            self.ui.active_title = title.clone();
            self.ui.active_app_id = app_id.clone();
            self.ui.active_app_icon = self.resolve_icon_for_app(&app_id, &title);
            self.ui.active_window_maximized =
                self.window_meta.get(&wid).map(|m| m.maximized).unwrap_or(false);

            let next_key = (pid, app_id.clone());
            if next_key != self.focused_menu_key {
                self.focused_menu_key = next_key;
                self.ui.open_appmenu_idx = None;
                self.ui.open_appmenu_sub_idx = None;
                self.ui.app_menu = AppMenuTree {
                    pid,
                    app_id: app_id.clone(),
                    app_title: title.clone(),
                    top_menus: Vec::new(),
                };
                self.menu_retry_at = None;
                if pid > 0 {
                    self.spawn_app_menu_fetch(pid, app_id, title);
                }
            }
        } else {
            self.ui.active_title = self.assets.host_os_title.clone();
            self.ui.active_app_id.clear();
            self.ui.active_app_icon.clear();
            self.ui.active_window_maximized = false;
            if self.focused_menu_key.0 != 0 {
                self.focused_menu_key = (0, String::new());
                self.ui.app_menu = AppMenuTree::default();
                self.ui.open_appmenu_idx = None;
                self.ui.open_appmenu_sub_idx = None;
                self.menu_retry_at = None;
            }
        }
        self.ui.show_desktop_active = self.show_desktop;
    }

    fn refresh_hud_items(&mut self) {
        let has_win = self.focused_menu_key.0 > 0;
        self.ui.hud_matches = search_hud_items(&self.ui.app_menu, has_win, &self.ui.hud_query);
        if self.ui.hud_selected_idx >= self.ui.hud_matches.len() {
            self.ui.hud_selected_idx = 0;
        }
    }

    pub fn spawn_cc_scan(&mut self, page: CcPage) {
        match page {
            CcPage::Wifi => {
                let dest = Arc::clone(&self.pending_cc_wifi);
                std::thread::spawn(move || {
                    let nets = scan_wifi_networks();
                    if let Ok(mut g) = dest.lock() {
                        *g = Some(nets);
                    }
                });
            }
            CcPage::Bluetooth => {
                let dest = Arc::clone(&self.pending_cc_bt);
                std::thread::spawn(move || {
                    let devs = scan_bt_devices();
                    if let Ok(mut g) = dest.lock() {
                        *g = Some(devs);
                    }
                });
            }
            CcPage::Audio => {
                let dest = Arc::clone(&self.pending_cc_audio);
                std::thread::spawn(move || {
                    let sinks = scan_audio_sinks();
                    if let Ok(mut g) = dest.lock() {
                        *g = Some(sinks);
                    }
                });
            }
            CcPage::Main => {}
        }
    }

    pub fn trigger_dash_search(&mut self) {
        self.dash_search_seq += 1;
        let seq = self.dash_search_seq;
        let q = self.ui.dash_query.trim().to_string();
        let lens = self.ui.dash_lens.clone();
        let apps = self.assets.apps_index.clone();
        let dest = Arc::clone(&self.pending_dash_results);
        self.ui.dash_searching = true;
        self.overlay_dirty = true;

        std::thread::spawn(move || {
            let mut sections: Vec<DashSection> = Vec::new();
            let ql = q.to_lowercase();

            // 1. ALL Local Applications ranked by relevance (exact -> prefix -> word -> keyword)
            if lens == "home" || lens == "applications" {
                let mut scored: Vec<(u8, &crate::assets::AppEntry)> = apps
                    .iter()
                    .filter_map(|a| {
                        if ql.is_empty() {
                            return Some((1, a));
                        }
                        let nl = a.name.to_lowercase();
                        if nl == ql {
                            Some((0, a))
                        } else if nl.starts_with(&ql) {
                            Some((1, a))
                        } else if nl.contains(&ql) {
                            Some((2, a))
                        } else if a.bin_name.contains(&ql) || a.generic_name.to_lowercase().contains(&ql) {
                            Some((3, a))
                        } else if a.keywords.contains(&ql) {
                            Some((4, a))
                        } else {
                            None
                        }
                    })
                    .collect();
                scored.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase())));
                let items: Vec<ScopeItem> = scored
                    .into_iter()
                    .take(120)
                    .map(|(_, a)| ScopeItem {
                        title: a.name.clone(),
                        subtitle: if !a.comment.is_empty() { a.comment.clone() } else { a.generic_name.clone() },
                        comment: a.comment.clone(),
                        uri: a.exec_cmd.clone(),
                        stream_uri: String::new(),
                        icon: a.icon_name.clone(),
                    })
                    .collect();
                if !items.is_empty() {
                    sections.push(DashSection {
                        title: "Applications".to_string(),
                        kind: "app".to_string(),
                        items,
                    });
                }
            }

            // 2. Local Files SECOND (always populated on Files lens, or on Home lens when typing)
            if lens == "files" || (lens == "home" && !q.is_empty()) {
                let files = search_local_files(&q, if lens == "files" { 36 } else { 6 });
                if !files.is_empty() {
                    sections.push(DashSection {
                        title: "Files & Folders".to_string(),
                        kind: "file".to_string(),
                        items: files,
                    });
                }
            }

            // 3. ALL 10 Online Unity 7.8 Scopes via persistent unity-78-scope-daemon Unix socket
            let spec_map = [
                ("wiki:", "knowledge"),
                ("weather:", "weather"),
                ("shop:", "amazon"),
                ("chat:", "chat"),
                ("ai:", "chat"),
                ("music:", "music"),
                ("video:", "video"),
                ("yt:", "video"),
                ("news:", "news"),
                ("photo:", "photos"),
                ("photos:", "photos"),
                ("book:", "books"),
                ("books:", "books"),
                ("recipe:", "recipes"),
            ];
            let mut forced: Option<&str> = None;
            let mut eff_q = q.clone();
            for (pref, sc) in spec_map {
                if ql.starts_with(pref) {
                    forced = Some(sc);
                    eff_q = q[pref.len()..].trim().to_string();
                    break;
                }
            }

            let scope_title = |id: &str| -> &'static str {
                match id {
                    "knowledge" => "Reference — Wikipedia",
                    "photos" => "Photos & Pictures",
                    "news" => "News & Headlines",
                    "chat" => "AI Chat",
                    "weather" => "Weather",
                    "video" => "Videos — YouTube",
                    "music" => "Music",
                    "amazon" => "Shopping",
                    "books" => "Books",
                    "recipes" => "Recipes",
                    _ => "Results",
                }
            };

            let dedicated_lens = forced.is_some() || (lens != "home" && lens != "applications" && lens != "files");
            let targets: Vec<(&str, &str)> = if let Some(fsc) = forced {
                vec![(fsc, scope_title(fsc))]
            } else if lens != "home" && lens != "applications" && lens != "files" {
                vec![(lens.as_str(), scope_title(lens.as_str()))]
            } else if lens == "home" && !eff_q.is_empty() {
                vec![
                    ("knowledge", "Reference — Wikipedia"),
                    ("photos", "Photos & Pictures"),
                    ("news", "News & Headlines"),
                    ("chat", "AI Chat"),
                    ("weather", "Weather"),
                    ("music", "Music"),
                    ("video", "Videos — YouTube"),
                ]
            } else {
                Vec::new()
            };

            let daemon_mode = if dedicated_lens { "local" } else { "global" };
            let per_scope_limit = if dedicated_lens { 24 } else { 6 };

            for (sc_id, sc_title) in targets {
                let resp = query_scope_daemon(&serde_json::json!({
                    "kind": sc_id,
                    "query": eff_q,
                    "mode": daemon_mode,
                    "filters": [],
                }));
                let arr_opt = resp
                    .as_array()
                    .or_else(|| resp.get("results").and_then(|v| v.as_array()));
                if let Some(arr) = arr_opt {
                    let mut items: Vec<ScopeItem> = arr
                        .iter()
                        .take(per_scope_limit)
                        .filter_map(|v| serde_json::from_value(v.clone()).ok())
                        .collect();
                    for it in &mut items {
                        it.icon = resolve_scope_icon(sc_id, &it.icon);
                    }
                    if !items.is_empty() {
                        sections.push(DashSection {
                            title: sc_title.to_string(),
                            kind: sc_id.to_string(),
                            items,
                        });
                    }
                }
            }

            if let Ok(mut g) = dest.lock() {
                *g = Some((seq, sections));
            }
        });
    }

    fn open_dash_preview(&mut self, scope_id: String, item: ScopeItem) {
        self.ui.dash_preview = Some((scope_id.clone(), item.clone(), "Loading detailed description…".to_string()));
        self.overlay_dirty = true;
        let dest = Arc::clone(&self.pending_dash_preview);
        std::thread::spawn(move || {
            let resp = query_scope_daemon(&serde_json::json!({
                "cmd": "detail",
                "kind": scope_id,
                "uri": item.uri,
                "title": item.title,
            }));
            let desc = resp
                .get("description")
                .or_else(|| resp.get("summary"))
                .or_else(|| resp.get("body"))
                .and_then(|v| v.as_str())
                .map(|s| s.to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| {
                    if !item.comment.is_empty() {
                        item.comment.clone()
                    } else if !item.subtitle.is_empty() {
                        item.subtitle.clone()
                    } else {
                        "No additional details available.".to_string()
                    }
                });
            if let Ok(mut g) = dest.lock() {
                *g = Some((scope_id, item, desc));
            }
        });
    }

    fn execute_command_or_logout(&mut self, cmd: &str) {
        if cmd == "__LOGOUT__" {
            self.running = false;
        } else if !cmd.is_empty() {
            spawn_detached(cmd);
        }
    }

    // ---------------- INPUT HANDLING (KEYBOARD, POINTER, 3/4-FINGER GESTURES) ----------------
    pub fn process_input_event<B: InputBackend>(&mut self, event: InputEvent<B>) {
        match event {
            InputEvent::Keyboard { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                let time = Event::time_msec(&event);
                let code = event.key_code();
                let state = event.state();

                if let Some(kb) = self.seat.get_keyboard() {
                    let passthrough_mode = self.host_unity_mode || self.greeter_mode;
                    let mut intercept_action: Option<String> = None;
                    let mut typed_char: Option<char> = None;
                    let mut is_backspace = false;
                    let mut is_enter = false;
                    let mut is_escape = false;
                    let mut nav_dir: i8 = 0; // -1=Up, 1=Down, -2=Left, 2=Right

                    kb.input::<(), _>(self, code, state, serial, time, |st, mods, handle| {
                        // Sync hardware keyboard LEDs (Caps Lock / Num Lock) on every key transition
                        if st.led_caps != mods.caps_lock || st.led_num != mods.num_lock {
                            st.led_caps = mods.caps_lock;
                            st.led_num = mods.num_lock;
                            st.leds_dirty = true;
                        }
                        let sym = handle.modified_sym();
                        // Iconic Canonical Unity 7 HUD trigger: bare Left-Alt press & release!
                        if !passthrough_mode {
                            if state == KeyState::Pressed {
                                if sym == Keysym::Alt_L && !mods.ctrl && !mods.logo && !mods.shift {
                                    st.alt_l_pressed_alone = true;
                                } else {
                                    st.alt_l_pressed_alone = false;
                                }
                            } else if state == KeyState::Released && sym == Keysym::Alt_L {
                                if st.alt_l_pressed_alone {
                                    st.alt_l_pressed_alone = false;
                                    intercept_action = Some("toggle-hud".into());
                                    return FilterResult::Intercept(());
                                }
                            }
                        }
                        if state == KeyState::Pressed {
                            // Standard Linux TTY/VT switch: Ctrl+Alt+F1..F12 (XF86_Switch_VT_1..12)
                            let raw_sym = sym.raw();
                            if (0x1008_FE01..=0x1008_FE0C).contains(&raw_sym) {
                                st.pending_vt = Some((raw_sym - 0x1008_FE01 + 1) as i32);
                                return FilterResult::Intercept(());
                            }
                            // Emergency / clean logout: Ctrl+Alt+Backspace
                            if mods.ctrl && mods.alt && sym == Keysym::BackSpace {
                                intercept_action = Some("logout".into());
                                return FilterResult::Intercept(());
                            }
                            // Hardware Fn-Lock toggle (KEY_FN_ESC = evdev 465, XKB raw 473)
                            let ev_code = code.raw().saturating_sub(8);
                            if ev_code == 465 {
                                st.fn_lock_active = !st.fn_lock_active;
                                st.hw_media_keys_seen = false;
                                spawn_detached("/opt/unity-7.8/libexec/unity-78-media-keys fnlock-toggle");
                                return FilterResult::Intercept(());
                            }
                            // Hardware multimedia/brightness/audio keys (XF86*)
                            let hw_media_act: Option<&str> = match raw_sym {
                                0x1008_FF03 => Some("brightness-down"), // XF86MonBrightnessDown
                                0x1008_FF02 => Some("brightness-up"),   // XF86MonBrightnessUp
                                0x1008_FF12 => Some("volume-mute"),     // XF86AudioMute
                                0x1008_FF11 => Some("volume-down"),     // XF86AudioLowerVolume
                                0x1008_FF13 => Some("volume-up"),       // XF86AudioRaiseVolume
                                0x1008_FFB2 => Some("mic-mute"),        // XF86AudioMicMute
                                0x1008_FF16 => Some("media-prev"),      // XF86AudioPrev
                                0x1008_FF14 | 0x1008_FF31 => Some("media-play-pause"), // XF86AudioPlay/Pause
                                0x1008_FF17 => Some("media-next"),      // XF86AudioNext
                                0x1008_FF15 => Some("media-stop"),      // XF86AudioStop
                                0x1008_FF59 => Some("display-switch"),  // XF86Display
                                0x1008_FF95 => Some("wifi-toggle"),     // XF86WLAN
                                _ => None,
                            };
                            if let Some(mact) = hw_media_act {
                                st.hw_media_keys_seen = true;
                                spawn_detached(&format!("/opt/unity-7.8/libexec/unity-78-media-keys {}", mact));
                                return FilterResult::Intercept(());
                            }
                            // In --host-unity or --greeter-cmd mode, forward ALL other keys directly
                            // to the fullscreen Unity / Union Greeter surface!
                            if passthrough_mode {
                                return FilterResult::Forward;
                            }
                            // Super_L toggles Dash
                            if sym == Keysym::Super_L {
                                intercept_action = Some("toggle-dash".into());
                                return FilterResult::Intercept(());
                            }
                            // Super+R opens native Rust MUA Run Command dialog (`unity-run`)
                            if mods.logo && sym == Keysym::r {
                                intercept_action = Some("run-dialog".into());
                                return FilterResult::Intercept(());
                            }
                            // Super+L locks the screen
                            if mods.logo && sym == Keysym::l {
                                intercept_action = Some("lock-screen".into());
                                return FilterResult::Intercept(());
                            }
                            // Alt+Space or Super+H toggles HUD
                            if (mods.alt && sym == Keysym::space) || (mods.logo && sym == Keysym::h) {
                                intercept_action = Some("toggle-hud".into());
                                return FilterResult::Intercept(());
                            }
                            // Super+S toggles 4-Desktop Expo
                            if mods.logo && sym == Keysym::s {
                                intercept_action = Some("toggle-expo".into());
                                return FilterResult::Intercept(());
                            }
                            // Ctrl+Alt+T opens Terminal
                            if mods.ctrl && mods.alt && sym == Keysym::t {
                                intercept_action = Some("terminal".into());
                                return FilterResult::Intercept(());
                            }
                            // Ctrl+Alt+Left/Right switches Virtual Desktop
                            if mods.ctrl && mods.alt && sym == Keysym::Right {
                                intercept_action = Some("desktop-next".into());
                                return FilterResult::Intercept(());
                            }
                            if mods.ctrl && mods.alt && sym == Keysym::Left {
                                intercept_action = Some("desktop-prev".into());
                                return FilterResult::Intercept(());
                            }
                            // Super+D toggles Show Desktop
                            if mods.logo && sym == Keysym::d {
                                intercept_action = Some("show-desktop".into());
                                return FilterResult::Intercept(());
                            }
                            // Alt+F4 closes focused window
                            if mods.alt && sym == Keysym::F4 {
                                intercept_action = Some("close-focused".into());
                                return FilterResult::Intercept(());
                            }
                            // Alt+Tab cycles windows on current desktop
                            if mods.alt && sym == Keysym::Tab {
                                intercept_action = Some("cycle-window".into());
                                return FilterResult::Intercept(());
                            }
                            // Super+Left / Super+Right / Super+Up Grid snapping
                            if mods.logo && sym == Keysym::Left {
                                intercept_action = Some("snap-left".into());
                                return FilterResult::Intercept(());
                            }
                            if mods.logo && sym == Keysym::Right {
                                intercept_action = Some("snap-right".into());
                                return FilterResult::Intercept(());
                            }
                            if mods.logo && sym == Keysym::Up {
                                intercept_action = Some("toggle-max".into());
                                return FilterResult::Intercept(());
                            }

                            // Capture typing & arrow navigation when Dash / HUD / Expo / Global Menu / Control Center / Context Menu is open
                            if st.ui.dash_open
                                || st.ui.hud_open
                                || st.ui.expo_open
                                || st.ui.open_menu != IndicatorMenu::None
                                || st.ui.open_appmenu_idx.is_some()
                                || st.ui.context_menu.is_some()
                            {
                                if sym == Keysym::Escape {
                                    is_escape = true;
                                } else if sym == Keysym::BackSpace {
                                    is_backspace = true;
                                } else if sym == Keysym::Return || sym == Keysym::KP_Enter {
                                    is_enter = true;
                                } else if sym == Keysym::Up {
                                    nav_dir = -1;
                                } else if sym == Keysym::Down {
                                    nav_dir = 1;
                                } else if sym == Keysym::Left {
                                    nav_dir = -2;
                                } else if sym == Keysym::Right {
                                    nav_dir = 2;
                                } else if let Some(ch) = sym.key_char() {
                                    if !ch.is_control() {
                                        typed_char = Some(ch);
                                    }
                                }
                                return FilterResult::Intercept(());
                            }
                        }
                        let _ = mods;
                        FilterResult::Forward
                    });

                    if let Some(act) = intercept_action {
                        self.handle_wm_action(&act);
                    } else if is_escape {
                        if self.ui.dash_preview.is_some() {
                            self.ui.dash_preview = None;
                        } else {
                            if self.ui.dash_open {
                                self.toggle_dash();
                            }
                            self.ui.hud_open = false;
                            self.ui.expo_open = false;
                            self.ui.open_menu = IndicatorMenu::None;
                            self.ui.cc_page = CcPage::Main;
                            self.ui.open_appmenu_idx = None;
                            self.ui.open_appmenu_sub_idx = None;
                            self.ui.context_menu = None;
                        }
                        self.overlay_dirty = true;
                    } else if self.ui.open_appmenu_idx.is_some() {
                        let count = self.ui.app_menu.top_menus.len();
                        if count > 0 {
                            let cur = self.ui.open_appmenu_idx.unwrap_or(0);
                            if nav_dir == 2 {
                                self.ui.open_appmenu_idx = Some((cur + 1) % count);
                                self.ui.open_appmenu_sub_idx = None;
                                self.ui.hovered_appmenu_item = None;
                                self.overlay_dirty = true;
                            } else if nav_dir == -2 {
                                self.ui.open_appmenu_idx = Some((cur + count - 1) % count);
                                self.ui.open_appmenu_sub_idx = None;
                                self.ui.hovered_appmenu_item = None;
                                self.overlay_dirty = true;
                            }
                        }
                    } else if self.ui.dash_open {
                        if is_backspace {
                            self.ui.dash_query.pop();
                            self.trigger_dash_search();
                            self.overlay_dirty = true;
                        } else if is_enter {
                            if let Some(sec) = self.ui.dash_sections.first() {
                                if let Some(it) = sec.items.first().cloned() {
                                    let kind = sec.kind.clone();
                                    self.activate_dash_item(kind, it);
                                }
                            }
                        } else if let Some(ch) = typed_char {
                            self.ui.dash_query.push(ch);
                            self.trigger_dash_search();
                            self.overlay_dirty = true;
                        }
                    } else if self.ui.hud_open {
                        if is_backspace {
                            self.ui.hud_query.pop();
                            self.ui.hud_selected_idx = 0;
                            self.refresh_hud_items();
                            self.overlay_dirty = true;
                        } else if nav_dir == 1 && !self.ui.hud_matches.is_empty() {
                            self.ui.hud_selected_idx =
                                (self.ui.hud_selected_idx + 1) % self.ui.hud_matches.len();
                            self.overlay_dirty = true;
                        } else if nav_dir == -1 && !self.ui.hud_matches.is_empty() {
                            let len = self.ui.hud_matches.len();
                            self.ui.hud_selected_idx = (self.ui.hud_selected_idx + len - 1) % len;
                            self.overlay_dirty = true;
                        } else if is_enter {
                            let idx = self
                                .ui
                                .hud_selected_idx
                                .min(self.ui.hud_matches.len().saturating_sub(1));
                            if let Some(item) = self.ui.hud_matches.get(idx).cloned() {
                                self.ui.hud_open = false;
                                self.overlay_dirty = true;
                                self.execute_menu_target(item.invoke);
                            }
                        } else if let Some(ch) = typed_char {
                            self.ui.hud_query.push(ch);
                            self.ui.hud_selected_idx = 0;
                            self.refresh_hud_items();
                            self.overlay_dirty = true;
                        }
                    }
                }
            }
            InputEvent::PointerMotion { event, .. } => {
                let d = event.delta();
                self.update_pointer(
                    (self.pointer_pos.x + d.x).clamp(0.0, (self.screen_size.w - 1) as f64),
                    (self.pointer_pos.y + d.y).clamp(0.0, (self.screen_size.h - 1) as f64),
                    Event::time_msec(&event),
                );
            }
            InputEvent::PointerMotionAbsolute { event, .. } => {
                let pos = event.position_transformed(self.screen_size);
                self.update_pointer(pos.x, pos.y, Event::time_msec(&event));
            }
            InputEvent::PointerButton { event, .. } => {
                let serial = SERIAL_COUNTER.next_serial();
                let btn = event.button_code();
                let st = event.state();
                let time = Event::time_msec(&event);

                // 1. Clean release for active slider drag, window move drag (with edge snap!), or window resize
                if st == ButtonState::Released {
                    if let Some(sl) = self.active_slider.take() {
                        self.apply_slider_from_x(sl, self.pointer_pos.x, true);
                        return;
                    }
                    if let Some(drag) = self.active_drag.take() {
                        let (wax, way, waw, _) =
                            work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
                        let px = self.pointer_pos.x;
                        let py = self.pointer_pos.y;
                        if py <= (way as f64) + 6.0 {
                            let wid = Self::window_id(&drag.window);
                            if !self.window_meta.get(&wid).map(|m| m.maximized).unwrap_or(false) {
                                self.toggle_maximize_window(&drag.window);
                            }
                        } else if px <= (wax as f64) + 10.0 {
                            self.snap_window(&drag.window, "snap-left");
                        } else if px >= (wax + waw - 10) as f64 {
                            self.snap_window(&drag.window, "snap-right");
                        }
                        // Immediately re-enter surface under cursor so the very next tap-to-click never drops!
                        self.update_pointer(self.pointer_pos.x, self.pointer_pos.y, time);
                        return;
                    }
                    if let Some(rz) = self.active_resize.take() {
                        if let Some(top) = rz.window.toplevel() {
                            top.with_pending_state(|s| {
                                s.states.unset(xdg_toplevel::State::Resizing);
                            });
                            top.send_configure();
                        }
                        self.update_pointer(self.pointer_pos.x, self.pointer_pos.y, time);
                        return;
                    }
                }

                if st == ButtonState::Pressed {
                    // Clicking while Alt is held cancels bare Alt-tap HUD trigger
                    self.alt_l_pressed_alone = false;
                }

                // 2. Right-Click Support (BTN_RIGHT = 0x111):
                //    Launcher Quicklists, Top Panel Menu, Client Wayland Window Right-Click, & Desktop Menu!
                if st == ButtonState::Pressed && btn == 0x111 && !self.host_unity_mode && !self.greeter_mode {
                    let (px, py) = (self.pointer_pos.x, self.pointer_pos.y);
                    self.ui.open_menu = IndicatorMenu::None;
                    self.ui.cc_page = CcPage::Main;
                    self.ui.open_appmenu_idx = None;
                    self.ui.open_appmenu_sub_idx = None;
                    self.ui.context_menu = None;

                    if self.try_handle_right_click(px, py, serial) {
                        return;
                    }
                    // Otherwise fall through so Wayland client window receives BTN_RIGHT cleanly!
                }

                // Middle-click (0x112) also raises/focuses window under cursor before forwarding
                if st == ButtonState::Pressed && btn == 0x112 && !self.host_unity_mode && !self.greeter_mode {
                    let _ = self.try_handle_window_click(serial);
                }

                if st == ButtonState::Pressed && btn == 0x110 && !self.host_unity_mode && !self.greeter_mode {
                    let (px, py) = (self.pointer_pos.x, self.pointer_pos.y);

                    // 1a. Press-and-drag Control Center Brightness / Volume sliders with generous touch target!
                    if self.ui.open_menu == IndicatorMenu::ControlCenter && self.ui.cc_page == CcPage::Main {
                        if let Some((rx, ry, rw, rh)) = self.ui.cc_brightness_rect {
                            if px >= (rx - 6) as f64
                                && px <= (rx + rw + 6) as f64
                                && py >= (ry - 10) as f64
                                && py <= (ry + rh + 10) as f64
                            {
                                self.active_slider = Some(ActiveSlider::Brightness);
                                self.apply_slider_from_x(ActiveSlider::Brightness, px, true);
                                return;
                            }
                        }
                        if let Some((rx, ry, rw, rh)) = self.ui.cc_volume_rect {
                            if px >= (rx - 6) as f64
                                && px <= (rx + rw + 6) as f64
                                && py >= (ry - 10) as f64
                                && py <= (ry + rh + 10) as f64
                            {
                                self.active_slider = Some(ActiveSlider::Volume);
                                self.apply_slider_from_x(ActiveSlider::Volume, px, true);
                                return;
                            }
                        }
                    }

                    // 1b. Check Unity Shell chrome hit regions first
                    if self.try_handle_shell_click(px, py) {
                        return;
                    }
                    // Dismiss open Right-Click Context Menu if clicking outside
                    if self.ui.context_menu.is_some() {
                        self.ui.context_menu = None;
                        self.overlay_dirty = true;
                        self.update_pointer(px, py, time);
                        return;
                    }
                    // Dismiss open indicator menu if clicking outside (and consume click so windows below aren't misfired)
                    if self.ui.open_menu != IndicatorMenu::None {
                        self.ui.open_menu = IndicatorMenu::None;
                        self.ui.cc_page = CcPage::Main;
                        self.overlay_dirty = true;
                        self.update_pointer(px, py, time);
                        return;
                    }
                    // Dismiss open Global Menu dropdown if clicking outside
                    if self.ui.open_appmenu_idx.is_some() {
                        self.ui.open_appmenu_idx = None;
                        self.ui.open_appmenu_sub_idx = None;
                        self.ui.hovered_appmenu_item = None;
                        self.ui.hovered_appmenu_sub_item = None;
                        self.overlay_dirty = true;
                        self.update_pointer(px, py, time);
                        return;
                    }
                    // Dismiss Dash / HUD / Expo if clicking outside them
                    if self.ui.dash_open {
                        self.toggle_dash();
                        self.update_pointer(px, py, time);
                        return;
                    }
                    if self.ui.hud_open || self.ui.expo_open {
                        self.ui.hud_open = false;
                        self.ui.expo_open = false;
                        self.overlay_dirty = true;
                        self.update_pointer(px, py, time);
                        return;
                    }
                    // 2. Check Ambiance SSD titlebars & raise/focus clicked window
                    if self.try_handle_window_click(serial) {
                        return;
                    }
                }

                if self.host_unity_mode {
                    // Ensure Xwayland has received a real wl_pointer.enter BEFORE forwarding clicks!
                    let need_focus = !self.host_xwl_has_pointer
                        || self.host_pointer_reenter
                        || self
                            .seat
                            .get_pointer()
                            .map(|p| p.current_focus().is_none())
                            .unwrap_or(false);
                    if need_focus {
                        self.host_pointer_reenter = true;
                        self.update_pointer(self.pointer_pos.x, self.pointer_pos.y, time);
                    }
                } else if !self.greeter_mode {
                    // CRITICAL FOR TOUCHPAD TAP-TO-CLICK:
                    // Always sync wl_pointer surface focus to the exact surface under pointer_pos
                    // BEFORE delivering PointerButton so rapid 0–2ms libinput tap-to-click bursts
                    // (or clicks right after raising a window / closing Dash) NEVER drop!
                    let under = if self.ui.dash_open
                        || self.ui.hud_open
                        || self.ui.expo_open
                        || self.ui.open_menu != IndicatorMenu::None
                        || self.ui.open_appmenu_idx.is_some()
                        || self.ui.context_menu.is_some()
                    {
                        None
                    } else {
                        self.surface_under(self.pointer_pos)
                    };
                    if let Some(ptr) = self.seat.get_pointer() {
                        let cur_focus = ptr.current_focus();
                        let mismatch = match (&cur_focus, &under) {
                            (Some(a), Some((b, _))) => a != b,
                            (None, Some(_)) => true,
                            (Some(_), None) => true,
                            (None, None) => false,
                        };
                        if mismatch {
                            ptr.motion(
                                self,
                                under,
                                &MotionEvent {
                                    location: self.pointer_pos,
                                    serial: SERIAL_COUNTER.next_serial(),
                                    time,
                                },
                            );
                            ptr.frame(self);
                        }
                    }
                }

                if let Some(ptr) = self.seat.get_pointer() {
                    ptr.button(self, &ButtonEvent { button: btn, state: st, serial, time });
                    ptr.frame(self);
                }
            }
            InputEvent::PointerAxis { event, .. } => {
                // Smooth vertical scroll inside Classic Unity 7.8 Dash
                if !self.host_unity_mode && !self.greeter_mode && self.ui.dash_open {
                    if let Some(v) = event.amount(Axis::Vertical) {
                        if v.abs() > 0.01 {
                            let step = (v * 6.0).round() as i32;
                            self.ui.dash_scroll_y =
                                (self.ui.dash_scroll_y + step).clamp(0, self.ui.dash_max_scroll_y);
                            self.overlay_dirty = true;
                            return;
                        }
                    }
                }
                let source = event.source();
                let mut frame = AxisFrame::new(Event::time_msec(&event)).source(source);
                if let Some(v) = event.amount(Axis::Vertical) {
                    frame = frame.value(Axis::Vertical, v);
                }
                if let Some(h) = event.amount(Axis::Horizontal) {
                    frame = frame.value(Axis::Horizontal, h);
                }
                if source == AxisSource::Wheel {
                    if let Some(v) = event.amount_v120(Axis::Vertical) {
                        frame = frame.v120(Axis::Vertical, v as i32);
                    }
                }
                if let Some(ptr) = self.seat.get_pointer() {
                    ptr.axis(self, frame);
                    ptr.frame(self);
                }
            }
            // Native 3-Finger & 4-Finger libinput Touchpad Gestures (reads ~/.config/unity-7.8/gestures.json live!)
            InputEvent::GestureSwipeBegin { event, .. } => {
                self.swipe_fingers = event.fingers();
                self.swipe_dx = 0.0;
                self.swipe_dy = 0.0;
            }
            InputEvent::GestureSwipeUpdate { event, .. } => {
                let d = event.delta();
                self.swipe_dx += d.x;
                self.swipe_dy += d.y;
            }
            InputEvent::GestureSwipeEnd { event, .. } => {
                if !event.cancelled()
                    && (self.swipe_fingers == 3 || self.swipe_fingers == 4)
                    && self.last_gesture_time.elapsed() >= Duration::from_millis(320)
                {
                    let ax = self.swipe_dx.abs();
                    let ay = self.swipe_dy.abs();
                    let (major, minor) = if ax >= ay { (ax, ay) } else { (ay, ax) };
                    // Require deliberate travel + clear dominant axis to avoid accidental diagonal misfires
                    if major >= 38.0 && major >= minor * 1.35 {
                        let dir = if ax > ay {
                            if self.swipe_dx > 0.0 { "right" } else { "left" }
                        } else if self.swipe_dy < 0.0 {
                            "up"
                        } else {
                            "down"
                        };
                        let key = format!("swipe_{}_{}", self.swipe_fingers, dir);
                        if let Some(act) = self.resolve_gesture_action(&key) {
                            self.last_gesture_time = Instant::now();
                            self.handle_wm_action(&act);
                        }
                    }
                }
                self.swipe_fingers = 0;
                self.swipe_dx = 0.0;
                self.swipe_dy = 0.0;
            }
            InputEvent::GesturePinchBegin { .. } => {
                self.pinch_scale = 1.0;
            }
            InputEvent::GesturePinchUpdate { event, .. } => {
                self.pinch_scale = event.scale();
            }
            InputEvent::GesturePinchEnd { event, .. } => {
                if !event.cancelled() && self.last_gesture_time.elapsed() >= Duration::from_millis(320) {
                    if self.pinch_scale < 0.74 {
                        if let Some(act) = self.resolve_gesture_action("pinch_in") {
                            self.last_gesture_time = Instant::now();
                            self.handle_wm_action(&act);
                        }
                    } else if self.pinch_scale > 1.32 {
                        if let Some(act) = self.resolve_gesture_action("pinch_out") {
                            self.last_gesture_time = Instant::now();
                            self.handle_wm_action(&act);
                        }
                    }
                }
                self.pinch_scale = 1.0;
            }
            _ => {}
        }
    }

    fn apply_slider_from_x(&mut self, slider: ActiveSlider, x: f64, force_hw: bool) {
        let rect = match slider {
            ActiveSlider::Brightness => self.ui.cc_brightness_rect,
            ActiveSlider::Volume => self.ui.cc_volume_rect,
        };
        let Some((rx, _, rw, _)) = rect else { return };
        if rw <= 0 {
            return;
        }
        let frac = ((x - rx as f64) / rw as f64).clamp(0.0, 1.0);
        let pct = (frac * 100.0).round() as i32;
        let should_hw = force_hw || self.last_slider_hw_apply.elapsed() >= Duration::from_millis(45);
        match slider {
            ActiveSlider::Brightness => {
                let p = pct.clamp(5, 100);
                let changed = self.assets.cc.brightness_pct != p;
                self.assets.cc.brightness_pct = p;
                if changed || force_hw {
                    self.overlay_dirty = true;
                    if should_hw {
                        self.last_slider_hw_apply = Instant::now();
                        set_backlight_pct(p);
                    }
                }
            }
            ActiveSlider::Volume => {
                let p = pct.clamp(0, 100);
                let changed = self.assets.cc.volume_pct != p || self.assets.cc.volume_muted;
                self.assets.cc.volume_pct = p;
                self.assets.cc.volume_muted = false;
                if changed || force_hw {
                    self.overlay_dirty = true;
                    if should_hw {
                        self.last_slider_hw_apply = Instant::now();
                        set_volume_pct(p);
                    }
                }
            }
        }
    }

    fn snap_window(&mut self, win: &Window, side: &str) {
        let wid = Self::window_id(win);
        let (wax, way, waw, wah) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
        let uses_ssd = self.window_meta.get(&wid).map(|m| m.uses_ssd).unwrap_or(false);
        let half_w = waw / 2 - if uses_ssd { BORDER_W * 2 } else { 0 };
        let full_h = wah - if uses_ssd { TITLEBAR_H + BORDER_W } else { 0 };
        let nx = if side == "snap-left" {
            wax + if uses_ssd { BORDER_W } else { 0 }
        } else {
            wax + waw / 2 + if uses_ssd { BORDER_W } else { 0 }
        };
        let ny = way + if uses_ssd { TITLEBAR_H } else { 0 };
        if let Some(m) = self.window_meta.get_mut(&wid) {
            m.maximized = false;
        }
        if let Some(top) = win.toplevel() {
            top.with_pending_state(|s| {
                s.size = Some((half_w, full_h).into());
                s.states.unset(xdg_toplevel::State::Maximized);
                s.states.set(xdg_toplevel::State::Activated);
            });
            top.send_configure();
        }
        self.space.map_element(win.clone(), (nx, ny), true);
        self.update_active_title();
        self.overlay_dirty = true;
    }

    fn update_pointer(&mut self, x: f64, y: f64, time: u32) {
        self.pointer_pos = (x, y).into();

        if self.host_unity_mode || self.greeter_mode {
            let serial = SERIAL_COUNTER.next_serial();
            // Always deliver pointer enter/motion/button directly to the fullscreen Xwayland
            // or Union Greeter surface at (0, 0) — never let bbox/input-region mismatches drop clicks!
            let under = self.space.elements().last().and_then(|win| {
                win.toplevel()
                    .map(|t| (t.wl_surface().clone(), Point::<f64, Logical>::from((0.0, 0.0))))
            });
            if let Some(ptr) = self.seat.get_pointer() {
                if self.host_pointer_reenter && under.is_some() {
                    self.host_pointer_reenter = false;
                    ptr.motion(self, None, &MotionEvent { location: self.pointer_pos, serial: SERIAL_COUNTER.next_serial(), time });
                    ptr.frame(self);
                }
                ptr.motion(self, under, &MotionEvent { location: self.pointer_pos, serial, time });
                ptr.frame(self);
            }
            return;
        }

        // 1. Live smooth slider dragging in Control Center (touchpad & mouse!)
        if let Some(sl) = self.active_slider {
            self.apply_slider_from_x(sl, x, false);
            return;
        }

        // 2. Smooth unconstrained window dragging (SSD titlebar or CSD xdg_toplevel.move!)
        if let Some(ref drag) = self.active_drag {
            let (wax, way, _, _) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
            let wid = Self::window_id(&drag.window);
            let uses_ssd = self.window_meta.get(&wid).map(|m| m.uses_ssd).unwrap_or(false);
            let win_w = drag.window.geometry().size.w.max(240);
            let dx = (x - drag.start_pointer.x).round() as i32;
            let dy = (y - drag.start_pointer.y).round() as i32;
            let min_x = wax - win_w + 80;
            let max_x = self.screen_size.w - 80;
            let min_y = way + if uses_ssd { TITLEBAR_H } else { 0 };
            let max_y = self.screen_size.h - 40;
            let nx = (drag.start_win_loc.x + dx).clamp(min_x, max_x);
            let ny = (drag.start_win_loc.y + dy).clamp(min_y, max_y);
            self.space.map_element(drag.window.clone(), (nx, ny), false);
            return;
        }

        // 3. Smooth live edge/corner window resizing (xdg_toplevel.resize!)
        if let Some(ref rz) = self.active_resize {
            let dx = (x - rz.start_pointer.x).round() as i32;
            let dy = (y - rz.start_pointer.y).round() as i32;
            let mut nx = rz.start_win_loc.x;
            let mut ny = rz.start_win_loc.y;
            let mut nw = rz.start_win_size.w.max(320);
            let mut nh = rz.start_win_size.h.max(220);

            use xdg_toplevel::ResizeEdge as RE;
            let resize_left = matches!(rz.edges, RE::Left | RE::TopLeft | RE::BottomLeft);
            let resize_right = matches!(rz.edges, RE::Right | RE::TopRight | RE::BottomRight);
            let resize_top = matches!(rz.edges, RE::Top | RE::TopLeft | RE::TopRight);
            let resize_bottom = matches!(rz.edges, RE::Bottom | RE::BottomLeft | RE::BottomRight);

            if resize_right {
                nw = (rz.start_win_size.w + dx).max(320);
            }
            if resize_bottom {
                nh = (rz.start_win_size.h + dy).max(220);
            }
            if resize_left {
                let target_w = (rz.start_win_size.w - dx).max(320);
                nx = rz.start_win_loc.x + (rz.start_win_size.w - target_w);
                nw = target_w;
            }
            if resize_top {
                let (_, way, _, _) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
                let target_h = (rz.start_win_size.h - dy).max(220);
                let cand_y = (rz.start_win_loc.y + (rz.start_win_size.h - target_h)).max(way);
                nh = (rz.start_win_loc.y + rz.start_win_size.h - cand_y).max(220);
                ny = cand_y;
            }
            if let Some(top) = rz.window.toplevel() {
                top.with_pending_state(|s| {
                    s.size = Some((nw, nh).into());
                    s.states.set(xdg_toplevel::State::Resizing);
                });
                top.send_configure();
            }
            self.space.map_element(rz.window.clone(), (nx, ny), false);
            return;
        }

        // Update hover state across ALL interactive Unite Shell chrome (zero-overhead dirty tracking!)
        self.ui.hover_pos = (x, y);
        let mut next_hov = None;
        let mut next_hit_idx = None;
        for (i, r) in self.ui.hit_rects.iter().enumerate().rev() {
            if r.contains(x, y) {
                if next_hit_idx.is_none() {
                    next_hit_idx = Some(i);
                }
                match r.action {
                    UiHitAction::LauncherTile(idx) => next_hov = Some(idx as i32),
                    UiHitAction::LauncherTrash => next_hov = Some(-2),
                    _ => {}
                }
            }
        }
        // Also detect hover over Control Center sliders (brightness / volume)
        let mut over_slider = false;
        if self.ui.open_menu == IndicatorMenu::ControlCenter && self.ui.cc_page == CcPage::Main {
            for rect in [self.ui.cc_brightness_rect, self.ui.cc_volume_rect].into_iter().flatten() {
                if x >= (rect.0 - 6) as f64
                    && x <= (rect.0 + rect.2 + 6) as f64
                    && y >= (rect.1 - 6) as f64
                    && y <= (rect.1 + rect.3 + 6) as f64
                {
                    over_slider = true;
                }
            }
        }
        let next_hit_token = if over_slider { Some(usize::MAX) } else { next_hit_idx };
        if next_hov != self.ui.hovered_launcher_idx || next_hit_token != self.ui.hovered_hit_idx {
            self.ui.hovered_launcher_idx = next_hov;
            self.ui.hovered_hit_idx = next_hit_token;
            self.overlay_dirty = true;
        }

        // Update Top Panel Global Menu hover & seamless dropdown switching (File -> Edit -> View!)
        let mut next_gtop = None;
        for &(gx, gy, gw, gh, tidx) in &self.ui.global_menu_rects {
            if x >= gx as f64 && x <= (gx + gw) as f64 && y >= gy as f64 && y <= (gy + gh) as f64 {
                next_gtop = Some(tidx);
                break;
            }
        }
        if next_gtop != self.ui.hovered_appmenu_top {
            self.ui.hovered_appmenu_top = next_gtop;
            if let Some(new_idx) = next_gtop {
                if self.ui.open_appmenu_idx.is_some() && self.ui.open_appmenu_idx != Some(new_idx) {
                    self.ui.open_appmenu_idx = Some(new_idx);
                    self.ui.open_appmenu_sub_idx = None;
                    self.ui.hovered_appmenu_item = None;
                    self.ui.hovered_appmenu_sub_item = None;
                }
            }
            self.overlay_dirty = true;
        }

        // Update Global Menu dropdown item & cascading submenu hover
        if self.ui.open_appmenu_idx.is_some() {
            let mut next_item = None;
            let mut next_sub_open = self.ui.open_appmenu_sub_idx;
            for &(ix, iy, iw, ih, iidx, has_sub) in &self.ui.appmenu_item_rects {
                if x >= ix as f64 && x <= (ix + iw) as f64 && y >= iy as f64 && y <= (iy + ih) as f64 {
                    next_item = Some(iidx);
                    next_sub_open = if has_sub { Some(iidx) } else { None };
                    break;
                }
            }
            let mut next_sub_item = None;
            for &(sx, sy, sw, sh, sidx) in &self.ui.appmenu_sub_rects {
                if x >= sx as f64 && x <= (sx + sw) as f64 && y >= sy as f64 && y <= (sy + sh) as f64 {
                    next_sub_item = Some(sidx);
                    break;
                }
            }
            if next_item != self.ui.hovered_appmenu_item
                || next_sub_open != self.ui.open_appmenu_sub_idx
                || next_sub_item != self.ui.hovered_appmenu_sub_item
            {
                self.ui.hovered_appmenu_item = next_item;
                if next_item.is_some() {
                    self.ui.open_appmenu_sub_idx = next_sub_open;
                }
                self.ui.hovered_appmenu_sub_item = next_sub_item;
                self.overlay_dirty = true;
            }
        }

        // Update HUD hover selection
        if self.ui.hud_open {
            for &(rx, ry, rw, rh, idx) in &self.ui.hud_row_rects {
                if x >= rx as f64 && x <= (rx + rw) as f64 && y >= ry as f64 && y <= (ry + rh) as f64 {
                    if self.ui.hud_selected_idx != idx {
                        self.ui.hud_selected_idx = idx;
                        self.overlay_dirty = true;
                    }
                    break;
                }
            }
        }

        // Forward pointer motion to focused Wayland client surface under cursor
        let serial = SERIAL_COUNTER.next_serial();
        let under = if self.ui.dash_open
            || self.ui.hud_open
            || self.ui.expo_open
            || self.ui.open_menu != IndicatorMenu::None
            || self.ui.open_appmenu_idx.is_some()
            || self.ui.context_menu.is_some()
        {
            None
        } else {
            self.surface_under(self.pointer_pos)
        };
        if let Some(ptr) = self.seat.get_pointer() {
            ptr.motion(
                self,
                under,
                &MotionEvent {
                    location: self.pointer_pos,
                    serial,
                    time,
                },
            );
            ptr.frame(self);
        }
    }

    fn surface_under(&self, pos: Point<f64, Logical>) -> Option<(WlSurface, Point<f64, Logical>)> {
        let (wax, way, waw, wah) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
        if pos.x < wax as f64
            || pos.x > (wax + waw) as f64
            || pos.y < way as f64
            || pos.y > (way + wah) as f64
            || self.show_desktop
        {
            return None;
        }
        for win in self.space.elements().rev() {
            let wid = Self::window_id(win);
            if self.window_meta.get(&wid).map(|m| m.desktop != self.ui.current_desktop || m.minimized).unwrap_or(false) {
                continue;
            }
            let loc = self.space.element_location(win)?;
            if let Some((surf, sloc)) = win.surface_under(pos - loc.to_f64(), WindowSurfaceType::ALL) {
                return Some((surf, (sloc + loc).to_f64()));
            }
        }
        None
    }

    fn try_handle_shell_click(&mut self, x: f64, y: f64) -> bool {
        let hit = self.ui.hit_rects.iter().rev().find(|r| r.contains(x, y)).map(|r| r.action.clone());
        let Some(action) = hit else { return false };

        match action {
            UiHitAction::LauncherTile(idx) => {
                if let Some(tile) = self.assets.launcher_tiles.get(idx).cloned() {
                    match tile.kind {
                        TileKind::Bfb => self.toggle_dash(),
                        TileKind::Expo => self.toggle_expo(),
                        TileKind::App | TileKind::Trash => {
                            if self.ui.dash_open {
                                self.toggle_dash();
                            }
                            self.ui.open_menu = IndicatorMenu::None;
                            spawn_detached(&tile.exec_cmd);
                        }
                    }
                }
            }
            UiHitAction::LauncherTrash => {
                let cmd = self.assets.trash_tile.exec_cmd.clone();
                self.ui.open_menu = IndicatorMenu::None;
                spawn_detached(&cmd);
            }
            UiHitAction::Indicator(menu) => {
                self.ui.dash_open = false;
                self.ui.hud_open = false;
                self.ui.expo_open = false;
                self.ui.cc_page = CcPage::Main;
                self.ui.open_menu = if self.ui.open_menu == menu { IndicatorMenu::None } else { menu };
                if self.ui.open_menu != IndicatorMenu::None {
                    self.assets.cc.refresh_fast();
                }
                self.overlay_dirty = true;
            }
            UiHitAction::ClosePopups => {
                self.ui.open_menu = IndicatorMenu::None;
                self.ui.cc_page = CcPage::Main;
                self.overlay_dirty = true;
            }
            UiHitAction::CcOpenPage(page) => {
                self.ui.cc_page = page;
                self.spawn_cc_scan(page);
                self.overlay_dirty = true;
            }
            UiHitAction::CcRefreshSubpage => {
                let page = self.ui.cc_page;
                self.spawn_cc_scan(page);
                self.overlay_dirty = true;
            }
            UiHitAction::CcToggleWifi => {
                let next = if self.assets.cc.wifi_on { "off" } else { "on" };
                self.assets.cc.wifi_on = !self.assets.cc.wifi_on;
                self.assets.cc.wifi_ssid = if self.assets.cc.wifi_on { "Connecting…".into() } else { "Off".into() };
                spawn_detached(&format!("nmcli radio wifi {next}"));
                if self.assets.cc.wifi_on && self.ui.cc_page == CcPage::Wifi {
                    self.spawn_cc_scan(CcPage::Wifi);
                }
                self.overlay_dirty = true;
            }
            UiHitAction::CcConnectWifi(ssid, _secured) => {
                self.assets.cc.wifi_ssid = format!("Connecting to {ssid}…");
                self.overlay_dirty = true;
                let dest = Arc::clone(&self.pending_cc_wifi);
                std::thread::spawn(move || {
                    let ok = std::process::Command::new("nmcli")
                        .args(["dev", "wifi", "connect", &ssid])
                        .status()
                        .map(|s| s.success())
                        .unwrap_or(false);
                    if !ok {
                        // If network needs a brand-new password/key, open MUA Connectivity Manager
                        spawn_detached("/opt/unity-7.8/bin/unity-connectivity");
                    }
                    let nets = scan_wifi_networks();
                    if let Ok(mut g) = dest.lock() {
                        *g = Some(nets);
                    }
                });
            }
            UiHitAction::CcToggleBt => {
                let next = if self.assets.cc.bt_on { "block" } else { "unblock" };
                self.assets.cc.bt_on = !self.assets.cc.bt_on;
                self.assets.cc.bt_label = if self.assets.cc.bt_on { "On".into() } else { "Off".into() };
                spawn_detached(&format!("rfkill {next} bluetooth"));
                if self.assets.cc.bt_on && self.ui.cc_page == CcPage::Bluetooth {
                    self.spawn_cc_scan(CcPage::Bluetooth);
                }
                self.overlay_dirty = true;
            }
            UiHitAction::CcToggleBtDevice(mac, connected) => {
                let dest = Arc::clone(&self.pending_cc_bt);
                std::thread::spawn(move || {
                    let verb = if connected { "disconnect" } else { "connect" };
                    let _ = std::process::Command::new("bluetoothctl")
                        .args([verb, &mac])
                        .status();
                    let devs = scan_bt_devices();
                    if let Ok(mut g) = dest.lock() {
                        *g = Some(devs);
                    }
                });
                self.overlay_dirty = true;
            }
            UiHitAction::CcSelectAudioSink(sink_name) => {
                let dest = Arc::clone(&self.pending_cc_audio);
                std::thread::spawn(move || {
                    let _ = std::process::Command::new("pactl")
                        .args(["set-default-sink", &sink_name])
                        .status();
                    let sinks = scan_audio_sinks();
                    if let Ok(mut g) = dest.lock() {
                        *g = Some(sinks);
                    }
                });
                self.overlay_dirty = true;
            }
            UiHitAction::CcToggleDnd => {
                self.assets.cc.dnd_on = !self.assets.cc.dnd_on;
                let home = std::env::var("HOME").unwrap_or_default();
                let _ = std::fs::create_dir_all(format!("{home}/.config/unity-7.8"));
                let _ = std::fs::write(
                    format!("{home}/.config/unity-7.8/dnd"),
                    if self.assets.cc.dnd_on { "1" } else { "0" },
                );
                self.overlay_dirty = true;
            }
            UiHitAction::CcCyclePower => {
                let (next_cli, next_lbl) = match self.assets.cc.power_profile.as_str() {
                    "Balanced" => ("performance", "Performance"),
                    "Performance" => ("power-saver", "Power Saver"),
                    _ => ("balanced", "Balanced"),
                };
                self.assets.cc.power_profile = next_lbl.to_string();
                spawn_detached(&format!("powerprofilesctl set {next_cli}"));
                self.overlay_dirty = true;
            }
            UiHitAction::CcToggleFnLock => {
                self.assets.cc.fn_lock = !self.assets.cc.fn_lock;
                self.fn_lock_active = self.assets.cc.fn_lock;
                let home = std::env::var("HOME").unwrap_or_default();
                let _ = std::fs::create_dir_all(format!("{home}/.config/unity-7.8"));
                let _ = std::fs::write(
                    format!("{home}/.config/unity-7.8/fn-lock"),
                    if self.assets.cc.fn_lock { "1" } else { "0" },
                );
                self.overlay_dirty = true;
            }
            UiHitAction::CcBrightnessSlider(pct) => {
                self.assets.cc.brightness_pct = pct;
                set_backlight_pct(pct);
                self.overlay_dirty = true;
            }
            UiHitAction::CcVolumeSlider(pct) => {
                self.assets.cc.volume_pct = pct;
                self.assets.cc.volume_muted = false;
                set_volume_pct(pct);
                self.overlay_dirty = true;
            }
            UiHitAction::CcVolumeMute => {
                self.assets.cc.volume_muted = !self.assets.cc.volume_muted;
                toggle_volume_mute();
                self.overlay_dirty = true;
            }
            UiHitAction::CcMediaCmd(cmd) => {
                spawn_detached(&format!("playerctl {cmd}"));
                self.overlay_dirty = true;
            }
            UiHitAction::CcPowerAction(act) => {
                self.ui.open_menu = IndicatorMenu::None;
                match act.as_str() {
                    "lock" => spawn_detached("/opt/unity-7.8/bin/unity-78-lock"),
                    "logout" => self.running = false,
                    "reboot" => spawn_detached("systemctl reboot"),
                    "poweroff" => spawn_detached("systemctl poweroff"),
                    _ => {}
                }
                self.overlay_dirty = true;
            }
            UiHitAction::NotifClearAll => {
                self.assets.cc.notifications.clear();
                self.overlay_dirty = true;
            }
            UiHitAction::CalShiftMonth(delta) => {
                let mut m = self.ui.cal_month as i32 + delta;
                let mut y = self.ui.cal_year;
                if m < 1 {
                    m = 12;
                    y -= 1;
                } else if m > 12 {
                    m = 1;
                    y += 1;
                }
                self.ui.cal_year = y;
                self.ui.cal_month = m as u32;
                self.overlay_dirty = true;
            }
            UiHitAction::CalJumpToday => {
                let today = Local::now().date_naive();
                self.ui.cal_year = today.year();
                self.ui.cal_month = today.month();
                self.overlay_dirty = true;
            }
            UiHitAction::PanelWinClose => {
                self.handle_wm_action("close-focused");
            }
            UiHitAction::PanelWinMin => {
                if let Some(w) = self.space.elements().last().cloned() {
                    let wid = Self::window_id(&w);
                    if let Some(m) = self.window_meta.get_mut(&wid) {
                        m.minimized = true;
                    }
                    self.update_active_title();
                    self.overlay_dirty = true;
                }
            }
            UiHitAction::PanelWinUnmax => {
                self.handle_wm_action("toggle-max");
            }
            UiHitAction::DashClose => {
                if self.ui.dash_open {
                    self.toggle_dash();
                }
            }
            UiHitAction::DashToggleMaximize => {
                self.ui.dash_maximized = !self.ui.dash_maximized;
                self.ui.dash_scroll_y = 0;
                self.overlay_dirty = true;
            }
            UiHitAction::DashLens(lens) => {
                self.ui.dash_lens = lens;
                self.ui.dash_preview = None;
                self.ui.dash_scroll_y = 0;
                self.trigger_dash_search();
                self.overlay_dirty = true;
            }
            UiHitAction::DashResult(kind, item) => {
                self.activate_dash_item(kind, item);
            }
            UiHitAction::DashPreviewBack => {
                self.ui.dash_preview = None;
                self.overlay_dirty = true;
            }
            UiHitAction::DashPreviewOpen(uri) => {
                self.toggle_dash();
                spawn_detached(&format!("xdg-open '{}'", uri.replace('\'', "'\\''")));
            }
            UiHitAction::DashPreviewPlay(uri) => {
                spawn_detached(&format!(
                    "gdbus call --session --dest org.mpris.MediaPlayer2.UnityDashMusic --object-path /org/mpris/MediaPlayer2 --method org.mpris.MediaPlayer2.Player.OpenUri '{}'",
                    uri.replace('\'', "'\\''")
                ));
            }
            UiHitAction::GlobalMenuTop(idx) => {
                self.ui.open_menu = IndicatorMenu::None;
                self.ui.dash_open = false;
                self.ui.hud_open = false;
                self.ui.expo_open = false;
                self.ui.open_appmenu_sub_idx = None;
                self.ui.hovered_appmenu_item = None;
                self.ui.hovered_appmenu_sub_item = None;
                self.ui.open_appmenu_idx = if self.ui.open_appmenu_idx == Some(idx) {
                    None
                } else {
                    Some(idx)
                };
                self.overlay_dirty = true;
            }
            UiHitAction::GlobalMenuSub(sub_idx) => {
                self.ui.open_appmenu_sub_idx = Some(sub_idx);
                self.overlay_dirty = true;
            }
            UiHitAction::GlobalMenuItem(target) => {
                self.ui.open_appmenu_idx = None;
                self.ui.open_appmenu_sub_idx = None;
                self.ui.hovered_appmenu_item = None;
                self.ui.hovered_appmenu_sub_item = None;
                self.overlay_dirty = true;
                self.execute_menu_target(target);
            }
            UiHitAction::ContextMenuItem(idx) => {
                let act = self
                    .ui
                    .context_menu
                    .as_ref()
                    .and_then(|m| m.items.get(idx))
                    .map(|it| it.action.clone());
                self.ui.context_menu = None;
                self.overlay_dirty = true;
                if let Some(a) = act {
                    self.execute_context_menu_action(a);
                }
            }
            UiHitAction::OpenCommand(cmd) => {
                if self.ui.dash_open {
                    self.toggle_dash();
                }
                self.ui.open_menu = IndicatorMenu::None;
                self.ui.open_appmenu_idx = None;
                spawn_detached(&cmd);
                self.overlay_dirty = true;
            }
            UiHitAction::PeekDesktop => {
                self.show_desktop = !self.show_desktop;
                self.ui.show_desktop_active = self.show_desktop;
                self.ui.open_menu = IndicatorMenu::None;
                self.ui.open_appmenu_idx = None;
                self.overlay_dirty = true;
            }
            UiHitAction::HudItem(idx) => {
                if let Some(item) = self.ui.hud_matches.get(idx).cloned() {
                    self.ui.hud_open = false;
                    self.overlay_dirty = true;
                    self.execute_menu_target(item.invoke);
                }
            }
            UiHitAction::ExpoDesktop(d) => {
                self.switch_desktop(d);
            }
        }
        true
    }

    /// Handles Right-Click (`BTN_RIGHT`):
    ///   - Launcher tiles -> Quicklist context menu (Open, New Window, Unpin, Trash)
    ///   - Top Panel -> Unity Panel context menu
    ///   - Client Wayland window -> Focus & forward right-click natively to client!
    ///   - Desktop wallpaper -> Unity 7.8 Desktop context menu (New Folder, Terminal, Change Background…)
    fn try_handle_right_click(&mut self, x: f64, y: f64, serial: Serial) -> bool {
        let mk = |label: &str, shortcut: &str, action: ContextMenuAction| ContextMenuItem {
            label: label.to_string(),
            shortcut: shortcut.to_string(),
            is_separator: false,
            action,
        };
        let sep = || ContextMenuItem {
            label: String::new(),
            shortcut: String::new(),
            is_separator: true,
            action: ContextMenuAction::None,
        };

        // 1. Launcher Quicklist Right-Click
        if let Some(hit) = self.ui.hit_rects.iter().rev().find(|r| r.contains(x, y)).map(|r| r.action.clone()) {
            match hit {
                UiHitAction::LauncherTile(idx) => {
                    if let Some(tile) = self.assets.launcher_tiles.get(idx).cloned() {
                        let items = match tile.kind {
                            TileKind::Bfb => vec![
                                mk("Open Dash", "Super", ContextMenuAction::WmAction("toggle-dash".into())),
                                mk("Search Applications", "", ContextMenuAction::OpenDashLens("applications".into())),
                                mk("Search Files", "", ContextMenuAction::OpenDashLens("files".into())),
                                sep(),
                                mk("System Settings…", "", ContextMenuAction::OpenCommand("/opt/unity-7.8/bin/unity-control-center".into())),
                            ],
                            TileKind::Expo => vec![
                                mk("Workspace Switcher", "Super+S", ContextMenuAction::WmAction("toggle-expo".into())),
                                mk("Show Desktop", "Super+D", ContextMenuAction::WmAction("show-desktop".into())),
                            ],
                            TileKind::App | TileKind::Trash => vec![
                                mk(&format!("Open {}", tile.name), "", ContextMenuAction::OpenCommand(tile.exec_cmd.clone())),
                                mk("New Window", "", ContextMenuAction::OpenCommand(tile.exec_cmd.clone())),
                                sep(),
                                mk("Unpin from Launcher", "", ContextMenuAction::UnpinLauncherApp(tile.bin_name.clone())),
                            ],
                        };
                        self.ui.context_menu = Some(ContextMenuState { x: x as i32, y: y as i32, items });
                        self.overlay_dirty = true;
                        return true;
                    }
                }
                UiHitAction::LauncherTrash => {
                    let items = vec![
                        mk("Open Trash", "", ContextMenuAction::OpenCommand("/opt/unity-7.8/bin/unity-files --trash".into())),
                        sep(),
                        mk("Empty Trash", "", ContextMenuAction::EmptyTrash),
                    ];
                    self.ui.context_menu = Some(ContextMenuState { x: x as i32, y: y as i32, items });
                    self.overlay_dirty = true;
                    return true;
                }
                _ => {}
            }
        }

        // 2. Top/Bottom Panel Right-Click
        let in_panel = match self.assets.prefs.panel_pos {
            crate::assets::PanelPos::Top => (y as i32) < PANEL_H,
            crate::assets::PanelPos::Bottom => (y as i32) >= self.screen_size.h - PANEL_H,
        };
        if in_panel {
            let items = vec![
                mk("Control Center", "", ContextMenuAction::OpenMenu(IndicatorMenu::ControlCenter)),
                mk("Notification Center", "", ContextMenuAction::OpenMenu(IndicatorMenu::NotificationCenter)),
                sep(),
                mk("Panel & Launcher Tweaks…", "", ContextMenuAction::OpenCommand("/opt/unity-7.8/bin/unity-control-center tweaks".into())),
                mk("System Settings…", "", ContextMenuAction::OpenCommand("/opt/unity-7.8/bin/unity-control-center".into())),
                sep(),
                mk("Show Desktop", "Super+D", ContextMenuAction::WmAction("show-desktop".into())),
            ];
            self.ui.context_menu = Some(ContextMenuState { x: x as i32, y: y as i32, items });
            self.overlay_dirty = true;
            return true;
        }

        // 3. If pointer is over a visible Wayland Client Window -> raise/focus it & let client handle right-click!
        if !self.ui.dash_open && !self.ui.hud_open && !self.ui.expo_open && !self.show_desktop {
            if self.surface_under(self.pointer_pos).is_some() {
                let _ = self.try_handle_window_click(serial);
                return false;
            }
        }

        // 4. Desktop Wallpaper Right-Click -> Authentic Unity 7.8 Desktop Context Menu!
        let items = vec![
            mk("New Folder", "", ContextMenuAction::NewDesktopFolder),
            mk("Open Terminal Here", "Ctrl+Alt+T", ContextMenuAction::OpenCommand("/opt/unity-7.8/bin/unity-terminal".into())),
            mk("Open Files", "", ContextMenuAction::OpenCommand("/opt/unity-7.8/bin/unity-files".into())),
            sep(),
            mk("Change Desktop Background…", "", ContextMenuAction::OpenCommand("/opt/unity-7.8/bin/unity-control-center appearance".into())),
            mk("Display Settings…", "", ContextMenuAction::OpenCommand("/opt/unity-7.8/bin/unity-control-center display".into())),
            mk("Unity Tweaks…", "", ContextMenuAction::OpenCommand("/opt/unity-7.8/bin/unity-control-center tweaks".into())),
            sep(),
            mk("Show Desktop", "Super+D", ContextMenuAction::WmAction("show-desktop".into())),
            mk("Lock Screen", "Super+L", ContextMenuAction::WmAction("lock-screen".into())),
        ];
        self.ui.context_menu = Some(ContextMenuState { x: x as i32, y: y as i32, items });
        self.overlay_dirty = true;
        true
    }

    fn execute_context_menu_action(&mut self, action: ContextMenuAction) {
        match action {
            ContextMenuAction::None => {}
            ContextMenuAction::OpenCommand(cmd) => spawn_detached(&cmd),
            ContextMenuAction::WmAction(act) => self.handle_wm_action(&act),
            ContextMenuAction::OpenMenu(menu) => {
                self.ui.dash_open = false;
                self.ui.hud_open = false;
                self.ui.expo_open = false;
                self.ui.open_menu = menu;
                self.ui.cc_page = CcPage::Main;
                self.assets.cc.refresh_fast();
                self.overlay_dirty = true;
            }
            ContextMenuAction::OpenDashLens(lens) => {
                self.ui.dash_lens = lens;
                if !self.ui.dash_open {
                    self.toggle_dash();
                } else {
                    self.trigger_dash_search();
                }
            }
            ContextMenuAction::NewDesktopFolder => {
                let home = std::env::var("HOME").unwrap_or_default();
                let desk = format!("{home}/Desktop");
                let _ = std::fs::create_dir_all(&desk);
                for n in 1..100 {
                    let cand = if n == 1 {
                        format!("{desk}/Untitled Folder")
                    } else {
                        format!("{desk}/Untitled Folder {n}")
                    };
                    if !std::path::Path::new(&cand).exists() {
                        let _ = std::fs::create_dir(&cand);
                        break;
                    }
                }
            }
            ContextMenuAction::EmptyTrash => {
                spawn_detached("gio trash --empty || rm -rf ~/.local/share/Trash/files/* ~/.local/share/Trash/info/*");
            }
            ContextMenuAction::UnpinLauncherApp(bin_name) => {
                if !bin_name.is_empty() {
                    if let Ok(out) = std::process::Command::new("gsettings")
                        .args(["get", "com.canonical.Unity.Launcher", "favorites"])
                        .output()
                    {
                        let raw = String::from_utf8_lossy(&out.stdout);
                        let filtered: Vec<String> = raw
                            .trim()
                            .trim_matches(&['[', ']'][..])
                            .split(',')
                            .map(|s| s.trim().trim_matches('\'').to_string())
                            .filter(|s| !s.is_empty() && !s.to_lowercase().contains(&bin_name.to_lowercase()))
                            .map(|s| format!("'{s}'"))
                            .collect();
                        let val = format!("[{}]", filtered.join(", "));
                        let _ = std::process::Command::new("gsettings")
                            .args(["set", "com.canonical.Unity.Launcher", "favorites", &val])
                            .status();
                        self.assets.reload_launcher_tiles();
                        self.overlay_dirty = true;
                    }
                }
            }
        }
    }

    fn activate_dash_item(&mut self, kind: String, item: ScopeItem) {
        if kind == "app" {
            self.toggle_dash();
            spawn_detached(&item.uri);
        } else if kind == "file" {
            self.toggle_dash();
            if item.icon == "folder" {
                spawn_detached(&format!("/opt/unity-7.8/bin/unity-files '{}'", item.uri.replace('\'', "'\\''")));
            } else {
                spawn_detached(&format!("xdg-open '{}'", item.uri.replace('\'', "'\\''")));
            }
        } else {
            self.open_dash_preview(kind, item);
        }
    }

    fn try_handle_window_click(&mut self, serial: Serial) -> bool {
        let (px, py) = (self.pointer_pos.x as i32, self.pointer_pos.y as i32);
        let windows: Vec<Window> = self.space.elements().rev().cloned().collect();
        for win in windows {
            let wid = Self::window_id(&win);
            if self.window_meta.get(&wid).map(|m| m.desktop != self.ui.current_desktop || m.minimized).unwrap_or(false) {
                continue;
            }
            let Some(loc) = self.space.element_location(&win) else { continue };
            let geo = win.geometry();
            let (uses_ssd, is_max) = self
                .window_meta
                .get(&wid)
                .map(|m| (m.uses_ssd, m.maximized))
                .unwrap_or((false, false));
            let has_frame = uses_ssd && !is_max;
            let fx = if has_frame { loc.x - BORDER_W } else { loc.x };
            let fy = if has_frame { loc.y - TITLEBAR_H } else { loc.y };
            let fw = geo.size.w.max(200) + if has_frame { BORDER_W * 2 } else { 0 };
            let fh = geo.size.h.max(120) + if has_frame { TITLEBAR_H + BORDER_W } else { 0 };

            if px >= fx && px <= fx + fw && py >= fy && py <= fy + fh {
                self.space.raise_element(&win, true);
                if let (Some(kb), Some(top)) = (self.seat.get_keyboard(), win.toplevel()) {
                    kb.set_focus(self, Some(top.wl_surface().clone()), serial);
                }
                self.update_active_title();
                self.overlay_dirty = true;

                // Click inside 28px SSD titlebar (only when window uses SSD and is not maximized!)
                if has_frame && py >= fy && py < loc.y {
                    let rel_x = px - fx;
                    if rel_x >= 6 && rel_x <= 27 {
                        if let Some(top) = win.toplevel() {
                            top.send_close();
                        }
                        return true;
                    } else if rel_x >= 28 && rel_x <= 49 {
                        if let Some(m) = self.window_meta.get_mut(&wid) {
                            m.minimized = true;
                        }
                        self.update_active_title();
                        return true;
                    } else if rel_x >= 50 && rel_x <= 72 {
                        self.toggle_maximize_window(&win);
                        return true;
                    } else {
                        self.active_drag = Some(ActiveDrag {
                            window: win,
                            start_pointer: self.pointer_pos,
                            start_win_loc: loc,
                        });
                        return true;
                    }
                }
                return false;
            }
        }
        false
    }

    fn toggle_maximize_window(&mut self, win: &Window) {
        let wid = Self::window_id(win);
        let (wax, way, waw, wah) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
        let cur_loc = self.space.element_location(win).unwrap_or((wax + 40, way + 40).into());
        let cur_sz = win.geometry().size;

        let entry = self.window_meta.entry(wid).or_insert(WindowMeta {
            desktop: self.ui.current_desktop,
            maximized: false,
            minimized: false,
            uses_ssd: false,
            saved_loc: cur_loc,
            saved_size: cur_sz,
            frame_buf: None,
            frame_key: (0, 0, String::new(), false),
        });

        if !entry.maximized {
            entry.saved_loc = cur_loc;
            entry.saved_size = cur_sz;
            entry.maximized = true;
            // Full flush work-area maximize (Unity 7.8 Top Panel merges window title & controls!)
            if let Some(top) = win.toplevel() {
                top.with_pending_state(|s| {
                    s.size = Some((waw, wah).into());
                    s.states.set(xdg_toplevel::State::Maximized);
                    s.states.set(xdg_toplevel::State::Activated);
                });
                top.send_configure();
            }
            self.space.map_element(win.clone(), (wax, way), true);
        } else {
            let sloc = entry.saved_loc;
            let ssz = entry.saved_size;
            entry.maximized = false;
            if let Some(top) = win.toplevel() {
                top.with_pending_state(|s| {
                    s.size = Some(ssz);
                    s.states.unset(xdg_toplevel::State::Maximized);
                    s.states.set(xdg_toplevel::State::Activated);
                });
                top.send_configure();
            }
            self.space.map_element(win.clone(), sloc, true);
        }
        self.update_active_title();
        self.overlay_dirty = true;
    }

    fn resolve_gesture_action(&self, key: &str) -> Option<String> {
        let defaults = |k: &str| -> &'static str {
            match k {
                "swipe_3_up" => "overview",
                "swipe_3_down" => "show-desktop",
                "swipe_3_left" => "next-window",
                "swipe_3_right" => "prev-window",
                "swipe_4_left" => "desktop-next",
                "swipe_4_right" => "desktop-prev",
                "swipe_4_up" => "expo",
                "swipe_4_down" => "toggle-dash",
                "pinch_in" => "expo",
                "pinch_out" => "toggle-dash",
                _ => "none",
            }
        };
        let home = std::env::var("HOME").unwrap_or_default();
        let cfg_path = format!("{home}/.config/unity-7.8/gestures.json");
        if let Ok(raw) = std::fs::read_to_string(&cfg_path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if val.get("enabled").and_then(|v| v.as_str()) == Some("false") {
                    return None;
                }
                if let Some(act) = val.get(key).and_then(|v| v.as_str()) {
                    if act == "none" || act.is_empty() {
                        return None;
                    }
                    return Some(act.to_string());
                }
            }
        }
        let d = defaults(key);
        if d == "none" { None } else { Some(d.to_string()) }
    }

    fn send_key_combo(&mut self, evdev_codes: &[u32]) {
        // Flush any previous pending release first so keys never get stuck
        if let Some((_, prev)) = self.pending_key_release.take() {
            if let Some(kb) = self.seat.get_keyboard() {
                let t = self.start_time.elapsed().as_millis() as u32;
                for &c in prev.iter().rev() {
                    let serial = SERIAL_COUNTER.next_serial();
                    kb.input::<(), _>(self, Keycode::from(c + 8), KeyState::Released, serial, t, |_, _, _| {
                        FilterResult::Forward
                    });
                }
            }
        }
        let Some(kb) = self.seat.get_keyboard() else { return };
        let t = self.start_time.elapsed().as_millis() as u32;
        for &c in evdev_codes {
            let serial = SERIAL_COUNTER.next_serial();
            kb.input::<(), _>(self, Keycode::from(c + 8), KeyState::Pressed, serial, t, |_, _, _| {
                FilterResult::Forward
            });
        }
        // Hold for 35ms across Wayland frames before releasing so Compiz processes every combo consistently
        self.pending_key_release = Some((Instant::now() + Duration::from_millis(35), evdev_codes.to_vec()));
    }

    fn handle_wm_action(&mut self, act: &str) {
        if act == "logout" {
            self.running = false;
            return;
        }
        // In --host-unity mode, dispatch native Wayland libinput 3/4-finger gestures directly
        // as real wl_keyboard shortcuts to Compiz + Unity 7.8 (0ms latency, zero D-Bus plugin needed!):
        // evdev codes: Ctrl=29, Shift=42, Alt=56, Super=125, Tab=15, W=17, S=31, D=32, Left=105, Right=106
        if self.host_unity_mode {
            match act {
                "toggle-dash" => self.send_key_combo(&[125]),                 // Super
                "toggle-hud" => self.send_key_combo(&[56]),                   // Alt
                "overview" | "scale" => self.send_key_combo(&[125, 17]),      // Super+W (Scale/Spread)
                "expo" | "toggle-expo" => self.send_key_combo(&[125, 31]),    // Super+S (Expo)
                "show-desktop" => self.send_key_combo(&[29, 125, 32]),        // Ctrl+Super+D
                "desktop-next" => self.send_key_combo(&[29, 56, 106]),        // Ctrl+Alt+Right
                "desktop-prev" => self.send_key_combo(&[29, 56, 105]),        // Ctrl+Alt+Left
                "next-window" | "cycle-window" => self.send_key_combo(&[56, 15]), // Alt+Tab
                "prev-window" => self.send_key_combo(&[56, 42, 15]),          // Alt+Shift+Tab
                _ => {}
            }
            return;
        }
        match act {
            "logout" => self.running = false,
            "toggle-dash" => self.toggle_dash(),
            "toggle-hud" => self.toggle_hud(),
            "toggle-expo" | "expo" | "overview" => self.toggle_expo(),
            "run-dialog" => spawn_detached("/opt/unity-7.8/bin/unity-run"),
            "lock-screen" => spawn_detached("/opt/unity-7.8/bin/unity-78-lock"),
            "terminal" => spawn_detached("/opt/unity-7.8/bin/unity-terminal"),
            "desktop-next" => self.switch_desktop((self.ui.current_desktop + 1) % self.ui.desktops_count),
            "desktop-prev" => self.switch_desktop((self.ui.current_desktop + self.ui.desktops_count - 1) % self.ui.desktops_count),
            "show-desktop" => {
                self.show_desktop = !self.show_desktop;
                self.overlay_dirty = true;
            }
            "close-focused" => {
                if let Some(w) = self.space.elements().last().cloned() {
                    if let Some(top) = w.toplevel() {
                        top.send_close();
                    }
                }
            }
            "cycle-window" | "next-window" | "prev-window" => {
                let desk_wins: Vec<Window> = self
                    .space
                    .elements()
                    .filter(|w| {
                        let wid = Self::window_id(w);
                        self.window_meta.get(&wid).map(|m| m.desktop == self.ui.current_desktop).unwrap_or(true)
                    })
                    .cloned()
                    .collect();
                if let Some(first) = desk_wins.first().cloned() {
                    let wid = Self::window_id(&first);
                    if let Some(m) = self.window_meta.get_mut(&wid) {
                        m.minimized = false;
                    }
                    self.space.raise_element(&first, true);
                    if let (Some(kb), Some(top)) = (self.seat.get_keyboard(), first.toplevel()) {
                        kb.set_focus(self, Some(top.wl_surface().clone()), SERIAL_COUNTER.next_serial());
                    }
                    self.update_active_title();
                    self.overlay_dirty = true;
                }
            }
            "snap-left" | "snap-right" => {
                if let Some(w) = self.space.elements().last().cloned() {
                    self.snap_window(&w, act);
                }
            }
            "toggle-max" => {
                if let Some(w) = self.space.elements().last().cloned() {
                    self.toggle_maximize_window(&w);
                }
            }
            _ => {}
        }
    }
}

// ---------------- SMITHAY PROTOCOL HANDLER IMPLEMENTATIONS ----------------

impl BufferHandler for UnityState {
    fn buffer_destroyed(&mut self, _buffer: &wl_buffer::WlBuffer) {}
}

impl CompositorHandler for UnityState {
    fn compositor_state(&mut self) -> &mut CompositorState {
        &mut self.compositor_state
    }

    fn client_compositor_state<'a>(
        &self,
        client: &'a smithay::reexports::wayland_server::Client,
    ) -> &'a CompositorClientState {
        &client.get_data::<UnityClientState>().unwrap().compositor_state
    }

    fn commit(&mut self, surface: &WlSurface) {
        smithay::backend::renderer::utils::on_commit_buffer_handler::<Self>(surface);
        let found = self
            .space
            .elements()
            .find(|w| w.toplevel().map(|t| t.wl_surface() == surface).unwrap_or(false))
            .cloned();
        if let Some(win) = found {
            win.on_commit();
            let initial_done = with_states(surface, |states| {
                states
                    .data_map
                    .get::<XdgToplevelSurfaceData>()
                    .and_then(|d| d.lock().ok().map(|g| g.initial_configure_sent))
                    .unwrap_or(false)
            });
            if !initial_done {
                if let Some(top) = win.toplevel() {
                    top.send_configure();
                }
            }
            if self.host_unity_mode || self.greeter_mode {
                let serial = SERIAL_COUNTER.next_serial();
                if let Some(kb) = self.seat.get_keyboard() {
                    if kb.current_focus().is_none() {
                        kb.set_focus(self, Some(surface.clone()), serial);
                    }
                }
            }
            self.update_active_title();
            self.overlay_dirty = true;
        }
        self.popups.commit(surface);
    }
}

impl ShmHandler for UnityState {
    fn shm_state(&self) -> &ShmState {
        &self.shm_state
    }
}

impl SeatHandler for UnityState {
    type KeyboardFocus = WlSurface;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;

    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }

    fn cursor_image(&mut self, _seat: &Seat<Self>, image: CursorImageStatus) {
        self.cursor_status = image;
        // Xwayland only calls wl_pointer.set_cursor AFTER binding wl_pointer and receiving
        // wl_pointer.enter — once this fires, the pointer handshake is confirmed complete!
        if self.host_unity_mode {
            self.host_xwl_has_pointer = true;
        }
    }
}

impl SelectionHandler for UnityState {
    type SelectionUserData = ();
}

impl DataDeviceHandler for UnityState {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device_state
    }
}

impl ClientDndGrabHandler for UnityState {}
impl ServerDndGrabHandler for UnityState {}
impl OutputHandler for UnityState {}

impl XdgShellHandler for UnityState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell_state
    }

    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        if self.host_unity_mode || self.greeter_mode {
            let sz = self.screen_size;
            surface.with_pending_state(|s| {
                s.size = Some(sz);
                s.states.set(xdg_toplevel::State::Fullscreen);
                s.decoration_mode = Some(DecoMode::ServerSide);
            });
            surface.send_configure();
            let win = Window::new_wayland_window(surface.clone());
            self.space.map_element(win, (0, 0), true);
            let serial = SERIAL_COUNTER.next_serial();
            if let Some(kb) = self.seat.get_keyboard() {
                kb.set_focus(self, Some(surface.wl_surface().clone()), serial);
            }
            self.host_pointer_reenter = true;
            return;
        }
        surface.with_pending_state(|s| {
            s.states.set(xdg_toplevel::State::Activated);
        });
        surface.send_configure();
        let win = Window::new_wayland_window(surface.clone());
        let wid = Self::window_id(&win);
        let (wax, way, _, _) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
        let offset = ((self.space.elements().count() as i32) % 6) * 28;
        let loc: Point<i32, Logical> = (wax + 80 + offset, way + 36 + offset).into();
        self.window_meta.insert(
            wid,
            WindowMeta {
                desktop: self.ui.current_desktop,
                maximized: false,
                minimized: false,
                uses_ssd: false,
                saved_loc: loc,
                saved_size: (860, 580).into(),
                frame_buf: None,
                frame_key: (0, 0, String::new(), false),
            },
        );
        self.space.map_element(win.clone(), loc, true);
        self.show_desktop = false;
        if self.ui.dash_open {
            self.ui.dash_open = false;
        }
        if let Some(kb) = self.seat.get_keyboard() {
            kb.set_focus(self, Some(surface.wl_surface().clone()), SERIAL_COUNTER.next_serial());
        }
        self.update_active_title();
        self.overlay_dirty = true;
    }

    fn move_request(&mut self, surface: ToplevelSurface, _seat: WlSeat, _serial: Serial) {
        if self.host_unity_mode || self.greeter_mode {
            return;
        }
        let found = self
            .space
            .elements()
            .find(|w| w.toplevel().map(|t| t == &surface).unwrap_or(false))
            .cloned();
        if let Some(win) = found {
            // Send clean pointer leave so CSD client releases its press state while Unite owns the drag!
            if let Some(ptr) = self.seat.get_pointer() {
                ptr.motion(
                    self,
                    None,
                    &MotionEvent {
                        location: self.pointer_pos,
                        serial: SERIAL_COUNTER.next_serial(),
                        time: self.start_time.elapsed().as_millis() as u32,
                    },
                );
                ptr.frame(self);
            }
            let wid = Self::window_id(&win);
            if self.window_meta.get(&wid).map(|m| m.maximized).unwrap_or(false) {
                self.toggle_maximize_window(&win);
                // Keep unmaximized window anchored cleanly under the cursor/finger!
                let (wax, way, _, _) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
                let restored_w = self
                    .window_meta
                    .get(&wid)
                    .map(|m| m.saved_size.w)
                    .unwrap_or(860)
                    .max(320);
                let nx = (self.pointer_pos.x as i32 - restored_w / 2).max(wax);
                let ny = way;
                self.space.map_element(win.clone(), (nx, ny), true);
            }
            let loc = self.space.element_location(&win).unwrap_or((100, 60).into());
            self.active_resize = None;
            self.active_drag = Some(ActiveDrag {
                window: win,
                start_pointer: self.pointer_pos,
                start_win_loc: loc,
            });
        }
    }

    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        _seat: WlSeat,
        _serial: Serial,
        edges: xdg_toplevel::ResizeEdge,
    ) {
        if self.host_unity_mode || self.greeter_mode {
            return;
        }
        let found = self
            .space
            .elements()
            .find(|w| w.toplevel().map(|t| t == &surface).unwrap_or(false))
            .cloned();
        if let Some(win) = found {
            if let Some(ptr) = self.seat.get_pointer() {
                ptr.motion(
                    self,
                    None,
                    &MotionEvent {
                        location: self.pointer_pos,
                        serial: SERIAL_COUNTER.next_serial(),
                        time: self.start_time.elapsed().as_millis() as u32,
                    },
                );
                ptr.frame(self);
            }
            let wid = Self::window_id(&win);
            if self.window_meta.get(&wid).map(|m| m.maximized).unwrap_or(false) {
                self.toggle_maximize_window(&win);
            }
            let loc = self.space.element_location(&win).unwrap_or((100, 60).into());
            let sz = win.geometry().size;
            self.active_drag = None;
            self.active_resize = Some(ActiveResize {
                window: win,
                edges,
                start_pointer: self.pointer_pos,
                start_win_loc: loc,
                start_win_size: (sz.w.max(320), sz.h.max(220)).into(),
            });
        }
    }

    fn maximize_request(&mut self, surface: ToplevelSurface) {
        if self.host_unity_mode || self.greeter_mode {
            return;
        }
        let found = self
            .space
            .elements()
            .find(|w| w.toplevel().map(|t| t == &surface).unwrap_or(false))
            .cloned();
        if let Some(win) = found {
            let wid = Self::window_id(&win);
            if !self.window_meta.get(&wid).map(|m| m.maximized).unwrap_or(false) {
                self.toggle_maximize_window(&win);
            }
        }
    }

    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if self.host_unity_mode || self.greeter_mode {
            return;
        }
        let found = self
            .space
            .elements()
            .find(|w| w.toplevel().map(|t| t == &surface).unwrap_or(false))
            .cloned();
        if let Some(win) = found {
            let wid = Self::window_id(&win);
            if self.window_meta.get(&wid).map(|m| m.maximized).unwrap_or(false) {
                self.toggle_maximize_window(&win);
            }
        }
    }

    fn minimize_request(&mut self, surface: ToplevelSurface) {
        if self.host_unity_mode || self.greeter_mode {
            return;
        }
        let found = self
            .space
            .elements()
            .find(|w| w.toplevel().map(|t| t == &surface).unwrap_or(false))
            .cloned();
        if let Some(win) = found {
            let wid = Self::window_id(&win);
            if let Some(m) = self.window_meta.get_mut(&wid) {
                m.minimized = true;
            }
            self.update_active_title();
            self.overlay_dirty = true;
        }
    }

    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        _output: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        self.maximize_request(surface);
    }

    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        self.unmaximize_request(surface);
    }

    fn new_popup(&mut self, surface: PopupSurface, _positioner: PositionerState) {
        let _ = surface.send_configure();
        let _ = self.popups.track_popup(PopupKind::Xdg(surface));
    }

    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        let found = self
            .space
            .elements()
            .find(|w| w.toplevel().map(|t| t == &surface).unwrap_or(false))
            .cloned();
        if let Some(win) = found {
            let wid = Self::window_id(&win);
            self.window_meta.remove(&wid);
            self.space.unmap_elem(&win);
            self.update_active_title();
            self.overlay_dirty = true;
        }
    }

    fn grab(&mut self, _surface: PopupSurface, _seat: WlSeat, _serial: Serial) {}

    fn reposition_request(&mut self, surface: PopupSurface, positioner: PositionerState, token: u32) {
        surface.with_pending_state(|s| {
            s.geometry = positioner.get_geometry();
            s.positioner = positioner;
        });
        surface.send_repositioned(token);
    }
}

impl XdgDecorationHandler for UnityState {
    fn new_decoration(&mut self, toplevel: ToplevelSurface) {
        let wid = toplevel.wl_surface().id().protocol_id();
        if let Some(m) = self.window_meta.get_mut(&wid) {
            m.uses_ssd = true;
        }
        toplevel.with_pending_state(|s| {
            s.decoration_mode = Some(DecoMode::ServerSide);
        });
        toplevel.send_configure();
    }

    fn request_mode(&mut self, toplevel: ToplevelSurface, mode: DecoMode) {
        let wid = toplevel.wl_surface().id().protocol_id();
        let use_ssd = mode != DecoMode::ClientSide;
        if let Some(m) = self.window_meta.get_mut(&wid) {
            m.uses_ssd = use_ssd;
        }
        toplevel.with_pending_state(|s| {
            s.decoration_mode = Some(if use_ssd { DecoMode::ServerSide } else { DecoMode::ClientSide });
        });
        toplevel.send_configure();
    }

    fn unset_mode(&mut self, toplevel: ToplevelSurface) {
        let wid = toplevel.wl_surface().id().protocol_id();
        if let Some(m) = self.window_meta.get_mut(&wid) {
            m.uses_ssd = true;
        }
        toplevel.with_pending_state(|s| {
            s.decoration_mode = Some(DecoMode::ServerSide);
        });
        toplevel.send_configure();
    }
}

impl DmabufHandler for UnityState {
    fn dmabuf_state(&mut self) -> &mut DmabufState {
        &mut self.dmabuf_state
    }

    fn dmabuf_imported(&mut self, _global: &DmabufGlobal, _dmabuf: Dmabuf, notifier: ImportNotifier) {
        let _ = notifier.successful::<UnityState>();
    }
}

delegate_compositor!(UnityState);
delegate_shm!(UnityState);
delegate_dmabuf!(UnityState);
delegate_viewporter!(UnityState);
delegate_seat!(UnityState);
delegate_data_device!(UnityState);
delegate_output!(UnityState);
delegate_xdg_shell!(UnityState);
delegate_xdg_decoration!(UnityState);
