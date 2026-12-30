//! Core Smithay 0.7.1 Wayland Compositor State for Unity 7.8.1 (Wayland)
//! Handles all Wayland protocols (wl_compositor, wl_shm, wl_seat, wl_output, xdg_shell,
//! xdg_decoration SSD, wl_data_device), 4 Virtual Desktops, Ambiance SSD window frames,
//! native 3/4-finger libinput swipe/pinch gestures, live Dash scopes search, HUD, and Expo.

use crate::assets::{
    query_scope_daemon, running_comm_set, search_local_files, set_backlight_pct, set_volume_pct,
    spawn_detached, toggle_volume_mute, DashLayoutMode, DashSection, ScopeItem, TileKind,
    UnityAssets,
};
use crate::ui::{
    render_shell_overlay, render_wallpaper_buffer, render_window_frame, work_area, IndicatorMenu,
    UiHitAction, UiShellState, BORDER_W, TITLEBAR_H,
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

    pub fn tick_periodic(&mut self) {
        // Consume async Dash search & hydration results
        if let Ok(mut guard) = self.pending_dash_results.lock() {
            if let Some((seq, secs)) = guard.take() {
                if seq == self.dash_search_seq && self.ui.dash_open {
                    self.ui.dash_sections = secs;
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
        self.ui.dash_open = false;
        self.ui.expo_open = false;
        self.ui.hud_open = !self.ui.hud_open;
        if self.ui.hud_open {
            self.ui.hud_query.clear();
            self.refresh_hud_items();
        }
        self.overlay_dirty = true;
    }

    pub fn toggle_expo(&mut self) {
        self.ui.open_menu = IndicatorMenu::None;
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
            self.ui.active_title = Self::window_title(&w);
            self.ui.active_window_maximized =
                self.window_meta.get(&wid).map(|m| m.maximized).unwrap_or(false);
        } else {
            self.ui.active_title = self.assets.host_os_title.clone();
            self.ui.active_window_maximized = false;
        }
        self.ui.show_desktop_active = self.show_desktop;
    }

    fn refresh_hud_items(&mut self) {
        let q = self.ui.hud_query.trim().to_lowercase();
        let mut all: Vec<(String, String)> = vec![
            ("System Settings › Appearance & Wallpaper".into(), "/opt/unity-7.8/bin/unity-control-center appearance".into()),
            ("System Settings › Displays".into(), "/opt/unity-7.8/bin/unity-control-center display".into()),
            ("System Settings › Network".into(), "/opt/unity-7.8/bin/unity-control-center network".into()),
            ("System Settings › Sound".into(), "/opt/unity-7.8/bin/unity-control-center sound".into()),
            ("System Settings › Power".into(), "/opt/unity-7.8/bin/unity-control-center power".into()),
            ("System Settings › Details (Unity 7.8.1)".into(), "/opt/unity-7.8/bin/unity-control-center info".into()),
            ("Unity Tweak Tool › Touchpad Gestures".into(), "/opt/unity-7.8/bin/unity-tweak-tool --page gestures".into()),
            ("Unity Tweak Tool › Virtual Desktops".into(), "/opt/unity-7.8/bin/unity-tweak-tool --page desktops".into()),
            ("Unity Tweak Tool › Animations".into(), "/opt/unity-7.8/bin/unity-tweak-tool --page animations".into()),
            ("Files › Open Home".into(), "/opt/unity-7.8/bin/unity-files".into()),
            ("Clock › Open Unity Clock".into(), "/opt/unity-7.8/bin/unity-clock".into()),
            ("Calculator › Open Unity Calculator".into(), "/opt/unity-7.8/bin/unity-calculator".into()),
            ("Session › Log Out".into(), "__LOGOUT__".into()),
        ];
        for app in self.assets.apps_index.iter().take(60) {
            all.push((format!("Application › {}", app.name), app.exec_cmd.clone()));
        }
        self.ui.hud_items = all
            .into_iter()
            .filter(|(l, _)| q.is_empty() || l.to_lowercase().contains(&q))
            .take(6)
            .collect();
    }

    pub fn trigger_dash_search(&mut self) {
        self.dash_search_seq += 1;
        let seq = self.dash_search_seq;
        let q = self.ui.dash_query.trim().to_string();
        let lens = self.ui.dash_lens.clone();
        let apps = self.assets.apps_index.clone();
        let dest = Arc::clone(&self.pending_dash_results);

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

            // 2. Local Files SECOND
            if (lens == "home" || lens == "files") && !q.is_empty() {
                let files = search_local_files(&q, 6);
                if !files.is_empty() {
                    sections.push(DashSection {
                        title: "Files & Folders".to_string(),
                        kind: "file".to_string(),
                        items: files,
                    });
                }
            }

            // 3. Remote Scopes in strict Unity 7.8 hierarchy (Wikipedia -> Photos -> News -> Rest)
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

            let targets: Vec<(&str, &str)> = if let Some(fsc) = forced {
                vec![(fsc, fsc)]
            } else if lens != "home" && lens != "applications" && lens != "files" {
                vec![(lens.as_str(), lens.as_str())]
            } else if lens == "home" && !eff_q.is_empty() {
                vec![
                    ("knowledge", "Reference — Wikipedia"),
                    ("photos", "Photos & Pictures"),
                    ("news", "News"),
                    ("chat", "AI Chat"),
                    ("weather", "Weather"),
                    ("music", "Music"),
                ]
            } else {
                Vec::new()
            };

            for (sc_id, sc_title) in targets {
                let resp = query_scope_daemon(&serde_json::json!({
                    "action": "search",
                    "scope": sc_id,
                    "query": eff_q,
                }));
                if let Some(arr) = resp.get("results").and_then(|v| v.as_array()) {
                    let items: Vec<ScopeItem> = arr
                        .iter()
                        .take(6)
                        .filter_map(|v| serde_json::from_value(v.clone()).ok())
                        .collect();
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
                "action": "preview",
                "scope": scope_id,
                "uri": item.uri,
                "item": item,
            }));
            let desc = resp
                .get("description")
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

                    kb.input::<(), _>(self, code, state, serial, time, |st, mods, handle| {
                        // Sync hardware keyboard LEDs (Caps Lock / Num Lock) on every key transition
                        if st.led_caps != mods.caps_lock || st.led_num != mods.num_lock {
                            st.led_caps = mods.caps_lock;
                            st.led_num = mods.num_lock;
                            st.leds_dirty = true;
                        }
                        let sym = handle.modified_sym();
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

                            // Capture typing when Dash / HUD / Expo / Menu is open
                            if st.ui.dash_open || st.ui.hud_open || st.ui.expo_open || st.ui.open_menu != IndicatorMenu::None {
                                if sym == Keysym::Escape {
                                    is_escape = true;
                                } else if sym == Keysym::BackSpace {
                                    is_backspace = true;
                                } else if sym == Keysym::Return {
                                    is_enter = true;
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
                        }
                        self.overlay_dirty = true;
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
                            self.refresh_hud_items();
                            self.overlay_dirty = true;
                        } else if is_enter {
                            if let Some((_, cmd)) = self.ui.hud_items.first().cloned() {
                                self.ui.hud_open = false;
                                self.execute_command_or_logout(&cmd);
                                self.overlay_dirty = true;
                            }
                        } else if let Some(ch) = typed_char {
                            self.ui.hud_query.push(ch);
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

                if st == ButtonState::Released {
                    self.active_drag = None;
                }

                if st == ButtonState::Pressed && btn == 0x110 && !self.host_unity_mode && !self.greeter_mode {
                    // 1. Check Unity Shell chrome hit regions first
                    if self.try_handle_shell_click(self.pointer_pos.x, self.pointer_pos.y) {
                        return;
                    }
                    // Dismiss open indicator menu if clicking outside
                    if self.ui.open_menu != IndicatorMenu::None {
                        self.ui.open_menu = IndicatorMenu::None;
                        self.overlay_dirty = true;
                    }
                    // 2. Check Ambiance SSD titlebars & window focus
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
                }

                if let Some(ptr) = self.seat.get_pointer() {
                    ptr.button(self, &ButtonEvent { button: btn, state: st, serial, time });
                    ptr.frame(self);
                }
            }
            InputEvent::PointerAxis { event, .. } => {
                // Smooth scroll inside Dash (horizontal in Media Center, vertical in Classic!)
                if !self.host_unity_mode && !self.greeter_mode && self.ui.dash_open {
                    if self.assets.prefs.dash_layout_mode == DashLayoutMode::MediaCenter {
                        let delta = event
                            .amount(Axis::Horizontal)
                            .filter(|v| v.abs() > 0.01)
                            .or_else(|| event.amount(Axis::Vertical))
                            .unwrap_or(0.0);
                        if delta.abs() > 0.01 {
                            let step = (delta * 7.0).round() as i32;
                            self.ui.dash_scroll_x =
                                (self.ui.dash_scroll_x + step).clamp(0, self.ui.dash_max_scroll_x);
                            self.overlay_dirty = true;
                            return;
                        }
                    } else if let Some(v) = event.amount(Axis::Vertical) {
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

        // Update Launcher hover tooltip across Left/Right/Bottom/Dock hit rects
        let mut next_hov = None;
        for r in &self.ui.hit_rects {
            if r.contains(x, y) {
                match r.action {
                    UiHitAction::LauncherTile(i) => next_hov = Some(i as i32),
                    UiHitAction::LauncherTrash => next_hov = Some(-2),
                    _ => {}
                }
            }
        }
        if next_hov != self.ui.hovered_launcher_idx {
            self.ui.hovered_launcher_idx = next_hov;
            self.overlay_dirty = true;
        }

        // Window dragging via Ambiance titlebar
        if let Some(ref drag) = self.active_drag {
            let (wax, way, _, _) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
            let dx = (x - drag.start_pointer.x) as i32;
            let dy = (y - drag.start_pointer.y) as i32;
            let nx = (drag.start_win_loc.x + dx).max(wax + BORDER_W);
            let ny = (drag.start_win_loc.y + dy).max(way + TITLEBAR_H);
            self.space.map_element(drag.window.clone(), (nx, ny), false);
            return;
        }

        // Forward pointer motion to focused Wayland client surface under cursor
        let serial = SERIAL_COUNTER.next_serial();
        let under = if self.ui.dash_open || self.ui.hud_open || self.ui.expo_open || self.ui.open_menu != IndicatorMenu::None {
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
                self.ui.open_menu = if self.ui.open_menu == menu { IndicatorMenu::None } else { menu };
                if self.ui.open_menu != IndicatorMenu::None {
                    self.assets.cc.refresh_fast();
                }
                self.overlay_dirty = true;
            }
            UiHitAction::ClosePopups => {
                self.ui.open_menu = IndicatorMenu::None;
                self.overlay_dirty = true;
            }
            UiHitAction::CcToggleWifi => {
                let next = if self.assets.cc.wifi_on { "off" } else { "on" };
                self.assets.cc.wifi_on = !self.assets.cc.wifi_on;
                self.assets.cc.wifi_ssid = if self.assets.cc.wifi_on { "Connecting…".into() } else { "Off".into() };
                spawn_detached(&format!("nmcli radio wifi {next}"));
                self.overlay_dirty = true;
            }
            UiHitAction::CcToggleBt => {
                let next = if self.assets.cc.bt_on { "block" } else { "unblock" };
                self.assets.cc.bt_on = !self.assets.cc.bt_on;
                self.assets.cc.bt_label = if self.assets.cc.bt_on { "On".into() } else { "Off".into() };
                spawn_detached(&format!("rfkill {next} bluetooth"));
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
                self.ui.dash_scroll_x = 0;
                self.ui.dash_scroll_y = 0;
                self.overlay_dirty = true;
            }
            UiHitAction::MediaCenterCat(idx) => {
                self.ui.mc_category_idx = idx;
                self.ui.dash_scroll_x = 0;
                self.overlay_dirty = true;
            }
            UiHitAction::DashLens(lens) => {
                self.ui.dash_lens = lens;
                self.ui.dash_preview = None;
                self.ui.dash_scroll_x = 0;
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
            UiHitAction::DashScrollBy(delta) => {
                self.ui.dash_scroll_x =
                    (self.ui.dash_scroll_x + delta).clamp(0, self.ui.dash_max_scroll_x);
                self.overlay_dirty = true;
            }
            UiHitAction::DashScrollYBy(delta) => {
                self.ui.dash_scroll_y =
                    (self.ui.dash_scroll_y + delta).clamp(0, self.ui.dash_max_scroll_y);
                self.overlay_dirty = true;
            }
            UiHitAction::ToggleDashLayout => {
                self.assets.prefs.dash_layout_mode = match self.assets.prefs.dash_layout_mode {
                    DashLayoutMode::Classic => DashLayoutMode::MediaCenter,
                    DashLayoutMode::MediaCenter => DashLayoutMode::Classic,
                };
                let mode_str = match self.assets.prefs.dash_layout_mode {
                    DashLayoutMode::Classic => "Classic",
                    DashLayoutMode::MediaCenter => "Metro",
                };
                self.ui.dash_scroll_x = 0;
                self.ui.dash_scroll_y = 0;
                spawn_detached(&format!(
                    "gsettings set com.canonical.Unity.Dash layout-mode '{mode_str}'"
                ));
                self.overlay_dirty = true;
            }
            UiHitAction::OpenCommand(cmd) => {
                if self.ui.dash_open {
                    self.toggle_dash();
                }
                self.ui.open_menu = IndicatorMenu::None;
                spawn_detached(&cmd);
                self.overlay_dirty = true;
            }
            UiHitAction::PeekDesktop => {
                self.show_desktop = !self.show_desktop;
                self.ui.show_desktop_active = self.show_desktop;
                self.ui.open_menu = IndicatorMenu::None;
                self.overlay_dirty = true;
            }
            UiHitAction::HudItem(idx) => {
                if let Some((_, cmd)) = self.ui.hud_items.get(idx).cloned() {
                    self.ui.hud_open = false;
                    self.execute_command_or_logout(&cmd);
                    self.overlay_dirty = true;
                }
            }
            UiHitAction::ExpoDesktop(d) => {
                self.switch_desktop(d);
            }
        }
        true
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
                    let (wax, way, waw, wah) = work_area(&self.assets.prefs, self.screen_size.w, self.screen_size.h);
                    let half_w = waw / 2 - BORDER_W * 2;
                    let full_h = wah - TITLEBAR_H - BORDER_W;
                    let nx = if act == "snap-left" {
                        wax + BORDER_W
                    } else {
                        wax + waw / 2 + BORDER_W
                    };
                    if let Some(top) = w.toplevel() {
                        top.with_pending_state(|s| s.size = Some((half_w, full_h).into()));
                        top.send_configure();
                    }
                    self.space.map_element(w, (nx, way + TITLEBAR_H), true);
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
            let wid = Self::window_id(&win);
            if self.window_meta.get(&wid).map(|m| m.maximized).unwrap_or(false) {
                self.toggle_maximize_window(&win);
            }
            let loc = self.space.element_location(&win).unwrap_or((100, 60).into());
            self.active_drag = Some(ActiveDrag {
                window: win,
                start_pointer: self.pointer_pos,
                start_win_loc: loc,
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
