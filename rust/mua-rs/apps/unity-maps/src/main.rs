//! Maps (`unity-maps`) — Native Rust Modern Unity App (MUA)
//! Keyless OpenStreetMap slippy-tile renderer (`tile.openstreetmap.org/{z}/{x}/{y}.png`)
//! cached in `~/.cache/unity-7.8/maps-tiles/`, smooth Cairo DrawingArea with drag-pan &
//! wheel/+/- zoom (z=2..17), keyless Nominatim search, Saved Places, and Global Menu.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

const TILE_SIZE: f64 = 256.0;
const MIN_ZOOM: u32 = 2;
const MAX_ZOOM: u32 = 17;

fn tile_cache_root() -> PathBuf {
    let base = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".cache"));
    let dir = base.join("unity-7.8").join("maps-tiles");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn tile_path(z: u32, x: i32, y: i32) -> PathBuf {
    tile_cache_root()
        .join(z.to_string())
        .join(x.to_string())
        .join(format!("{y}.png"))
}

fn lat_lon_to_world_px(lat: f64, lon: f64, zoom: u32) -> (f64, f64) {
    let n = (1u64 << zoom) as f64;
    let lat_rad = lat.clamp(-85.05112878, 85.05112878).to_radians();
    let x = ((lon + 180.0) / 360.0) * n * TILE_SIZE;
    let y = (1.0 - (lat_rad.tan() + 1.0 / lat_rad.cos()).ln() / PI) * 0.5 * n * TILE_SIZE;
    (x, y)
}

fn world_px_to_lat_lon(wx: f64, wy: f64, zoom: u32) -> (f64, f64) {
    let n = (1u64 << zoom) as f64;
    let lon = (wx / (n * TILE_SIZE)) * 360.0 - 180.0;
    let merc = PI * (1.0 - 2.0 * wy / (n * TILE_SIZE));
    let lat = merc.sinh().atan().to_degrees();
    (lat.clamp(-85.05112878, 85.05112878), ((lon + 540.0) % 360.0) - 180.0)
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[derive(Clone)]
struct PlacePin {
    name: String,
    lat: f64,
    lon: f64,
}

fn bookmarks_path() -> PathBuf {
    config_dir("maps").join("bookmarks.json")
}

fn load_bookmarks() -> Vec<PlacePin> {
    if let Some(val) = read_json(&bookmarks_path()) {
        if let Some(arr) = val.as_array() {
            return arr
                .iter()
                .filter_map(|v| {
                    Some(PlacePin {
                        name: v.get("name")?.as_str()?.to_string(),
                        lat: v.get("lat")?.as_f64()?,
                        lon: v.get("lon")?.as_f64()?,
                    })
                })
                .collect();
        }
    }
    vec![
        PlacePin {
            name: "London, UK".into(),
            lat: 51.5074,
            lon: -0.1278,
        },
        PlacePin {
            name: "San Francisco, USA".into(),
            lat: 37.7749,
            lon: -122.4194,
        },
        PlacePin {
            name: "Tokyo, Japan".into(),
            lat: 35.6762,
            lon: 139.6503,
        },
    ]
}

fn save_bookmarks(pins: &[PlacePin]) {
    let arr: Vec<serde_json::Value> = pins
        .iter()
        .map(|p| serde_json::json!({ "name": p.name, "lat": p.lat, "lon": p.lon }))
        .collect();
    let _ = write_json(&bookmarks_path(), &serde_json::Value::Array(arr));
}

struct MapsState {
    win: Rc<MuaWindow>,
    area: gtk::DrawingArea,
    sidebar: gtk::Box,
    search_entry: gtk::Entry,
    results_box: gtk::Box,
    bookmarks_box: gtk::Box,
    coords_lbl: gtk::Label,

    center_lat: Cell<f64>,
    center_lon: Cell<f64>,
    zoom: Cell<u32>,

    dragging: Cell<bool>,
    drag_last: Cell<(f64, f64)>,

    tiles: RefCell<HashMap<(u32, i32, i32), cairo::ImageSurface>>,
    in_flight: RefCell<HashSet<(u32, i32, i32)>>,
    tile_tx: mpsc::Sender<(u32, i32, i32)>,

    active_pin: RefCell<Option<PlacePin>>,
    bookmarks: RefCell<Vec<PlacePin>>,
}

impl MapsState {
    fn update_coords_label(&self) {
        self.coords_lbl.set_text(&format!(
            "{:.4}°, {:.4}°  •  Zoom {}  •  © OpenStreetMap contributors",
            self.center_lat.get(),
            self.center_lon.get(),
            self.zoom.get()
        ));
    }

    fn request_tile(&self, z: u32, x: i32, y: i32) {
        let key = (z, x, y);
        if self.tiles.borrow().contains_key(&key) || self.in_flight.borrow().contains(&key) {
            return;
        }
        let path = tile_path(z, x, y);
        if path.is_file() {
            if let Ok(mut f) = std::fs::File::open(&path) {
                if let Ok(surf) = cairo::ImageSurface::create_from_png(&mut f) {
                    let mut map = self.tiles.borrow_mut();
                    if map.len() > 260 {
                        map.clear();
                    }
                    map.insert(key, surf);
                    return;
                }
            }
        }
        self.in_flight.borrow_mut().insert(key);
        let tx = self.tile_tx.clone();
        std::thread::spawn(move || {
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let tmp = path.with_extension("png.tmp");
            let url = format!("https://tile.openstreetmap.org/{z}/{x}/{y}.png");
            let ok = Command::new("curl")
                .args([
                    "-fsSL",
                    "--max-time",
                    "10",
                    "-A",
                    "Unity-7.8-Maps/1.0 (https://ubuntuunity.org)",
                    "-o",
                ])
                .arg(&tmp)
                .arg(&url)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if ok && tmp.is_file() {
                let _ = std::fs::rename(&tmp, &path);
            } else {
                let _ = std::fs::remove_file(&tmp);
            }
            let _ = tx.send(key);
        });
    }

    fn set_view(&self, lat: f64, lon: f64, zoom: u32) {
        self.center_lat.set(lat.clamp(-85.0, 85.0));
        self.center_lon.set(((lon + 540.0) % 360.0) - 180.0);
        self.zoom.set(zoom.clamp(MIN_ZOOM, MAX_ZOOM));
        self.update_coords_label();
        self.area.queue_draw();
    }

    fn zoom_by(&self, delta: i32) {
        let z = (self.zoom.get() as i32 + delta).clamp(MIN_ZOOM as i32, MAX_ZOOM as i32) as u32;
        self.zoom.set(z);
        self.update_coords_label();
        self.area.queue_draw();
    }

    fn perform_search(self: &Rc<Self>) {
        let q = self.search_entry.text().trim().to_string();
        if q.is_empty() {
            return;
        }
        for ch in self.results_box.children() {
            self.results_box.remove(&ch);
        }
        let wait = gtk::Label::new(Some("Searching Nominatim…"));
        wait.style_context().add_class("mua-dim");
        self.results_box.pack_start(&wait, false, false, 4);
        self.results_box.show_all();

        let url = format!(
            "https://nominatim.openstreetmap.org/search?format=json&limit=8&q={}",
            url_encode(&q)
        );
        let (tx, rx) = mpsc::channel::<Vec<PlacePin>>();
        std::thread::spawn(move || {
            let mut found = Vec::new();
            if let Some(body) = curl_get(&url, 10) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
                    if let Some(arr) = val.as_array() {
                        for item in arr {
                            let name = item
                                .get("display_name")
                                .and_then(|s| s.as_str())
                                .unwrap_or("Place")
                                .to_string();
                            let lat = item
                                .get("lat")
                                .and_then(|s| s.as_str())
                                .and_then(|s| s.parse::<f64>().ok());
                            let lon = item
                                .get("lon")
                                .and_then(|s| s.as_str())
                                .and_then(|s| s.parse::<f64>().ok());
                            if let (Some(lat), Some(lon)) = (lat, lon) {
                                found.push(PlacePin { name, lat, lon });
                            }
                        }
                    }
                }
            }
            let _ = tx.send(found);
        });

        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(40), move || match rx.try_recv() {
            Ok(results) => {
                if let Some(st) = st_weak.upgrade() {
                    for ch in st.results_box.children() {
                        st.results_box.remove(&ch);
                    }
                    if results.is_empty() {
                        let l = gtk::Label::new(Some("No matching locations found."));
                        l.style_context().add_class("mua-dim");
                        st.results_box.pack_start(&l, false, false, 4);
                    } else {
                        for pin in results {
                            let btn = gtk::Button::new();
                            btn.style_context().add_class("mua-btn");
                            let l = gtk::Label::new(Some(&pin.name));
                            l.set_xalign(0.0);
                            l.set_ellipsize(pango::EllipsizeMode::End);
                            l.set_max_width_chars(28);
                            btn.add(&l);
                            btn.set_tooltip_text(Some(&pin.name));
                            let st_c = st.clone();
                            btn.connect_clicked(move |_| {
                                *st_c.active_pin.borrow_mut() = Some(pin.clone());
                                st_c.set_view(pin.lat, pin.lon, 13);
                            });
                            st.results_box.pack_start(&btn, false, false, 2);
                        }
                    }
                    st.results_box.show_all();
                }
                glib::ControlFlow::Break
            }
            Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
            Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
        });
    }

    fn rebuild_bookmarks(self: &Rc<Self>) {
        for ch in self.bookmarks_box.children() {
            self.bookmarks_box.remove(&ch);
        }
        let pins = self.bookmarks.borrow().clone();
        for (idx, pin) in pins.into_iter().enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
            let btn = gtk::Button::new();
            btn.style_context().add_class("mua-btn");
            let l = gtk::Label::new(Some(&pin.name));
            l.set_xalign(0.0);
            l.set_ellipsize(pango::EllipsizeMode::End);
            btn.add(&l);
            {
                let st = self.clone();
                let p = pin.clone();
                btn.connect_clicked(move |_| {
                    *st.active_pin.borrow_mut() = Some(p.clone());
                    st.set_view(p.lat, p.lon, 13);
                });
            }
            let b_del = gtk::Button::with_label("×");
            b_del.style_context().add_class("mua-icon-btn");
            {
                let st = self.clone();
                b_del.connect_clicked(move |_| {
                    {
                        let mut bm = st.bookmarks.borrow_mut();
                        if idx < bm.len() {
                            bm.remove(idx);
                            save_bookmarks(&bm);
                        }
                    }
                    st.rebuild_bookmarks();
                });
            }
            row.pack_start(&btn, true, true, 0);
            row.pack_end(&b_del, false, false, 0);
            self.bookmarks_box.pack_start(&row, false, false, 2);
        }
        self.bookmarks_box.show_all();
    }

    fn save_current_bookmark(self: &Rc<Self>) {
        let pin = self.active_pin.borrow().clone().unwrap_or_else(|| PlacePin {
            name: format!(
                "Pin ({:.3}°, {:.3}°)",
                self.center_lat.get(),
                self.center_lon.get()
            ),
            lat: self.center_lat.get(),
            lon: self.center_lon.get(),
        });
        let short_name = pin
            .name
            .split(',')
            .take(2)
            .collect::<Vec<_>>()
            .join(",")
            .trim()
            .to_string();
        {
            let mut bm = self.bookmarks.borrow_mut();
            bm.push(PlacePin {
                name: if short_name.is_empty() {
                    pin.name
                } else {
                    short_name
                },
                lat: pin.lat,
                lon: pin.lon,
            });
            save_bookmarks(&bm);
        }
        self.rebuild_bookmarks();
        self.win.show_toast("Saved to Places", 2000);
    }

    fn draw_map(&self, w: &gtk::DrawingArea, cr: &cairo::Context) {
        let alloc = w.allocation();
        let width = alloc.width() as f64;
        let height = alloc.height() as f64;
        if width <= 1.0 || height <= 1.0 {
            return;
        }

        // Background
        cr.set_source_rgba(0.08, 0.10, 0.14, 0.92);
        cr.rectangle(0.0, 0.0, width, height);
        let _ = cr.fill();

        let z = self.zoom.get();
        let n_tiles = 1i32 << z;
        let (cx_px, cy_px) = lat_lon_to_world_px(self.center_lat.get(), self.center_lon.get(), z);
        let tl_x = cx_px - width / 2.0;
        let tl_y = cy_px - height / 2.0;

        let min_tx = (tl_x / TILE_SIZE).floor() as i32;
        let max_tx = ((tl_x + width) / TILE_SIZE).floor() as i32;
        let min_ty = (tl_y / TILE_SIZE).floor() as i32;
        let max_ty = ((tl_y + height) / TILE_SIZE).floor() as i32;

        let mut to_request = Vec::new();
        {
            let tiles = self.tiles.borrow();
            for ty in min_ty..=max_ty {
                if ty < 0 || ty >= n_tiles {
                    continue;
                }
                for tx in min_tx..=max_tx {
                    let wrapped_tx = tx.rem_euclid(n_tiles);
                    let sx = (tx as f64 * TILE_SIZE - tl_x).round();
                    let sy = (ty as f64 * TILE_SIZE - tl_y).round();

                    if let Some(surf) = tiles.get(&(z, wrapped_tx, ty)) {
                        let _ = cr.set_source_surface(surf, sx, sy);
                        cr.rectangle(sx, sy, TILE_SIZE, TILE_SIZE);
                        let _ = cr.fill();
                    } else {
                        cr.set_source_rgba(1.0, 1.0, 1.0, 0.06);
                        cr.rectangle(sx + 1.0, sy + 1.0, TILE_SIZE - 2.0, TILE_SIZE - 2.0);
                        let _ = cr.stroke();
                        to_request.push((z, wrapped_tx, ty));
                    }
                }
            }
        }
        for (tz, tx, ty) in to_request {
            self.request_tile(tz, tx, ty);
        }

        // Draw active pin marker in Chameleon accent color
        if let Some(ref pin) = *self.active_pin.borrow() {
            let (px, py) = lat_lon_to_world_px(pin.lat, pin.lon, z);
            let sx = px - tl_x;
            let sy = py - tl_y;
            if sx >= -40.0 && sx <= width + 40.0 && sy >= -40.0 && sy <= height + 40.0 {
                let (ar, ag, ab) = hex_to_rgb(&self.win.chameleon.accent_hex());
                cr.arc(sx, sy, 9.0, 0.0, 2.0 * PI);
                cr.set_source_rgba(ar, ag, ab, 0.95);
                let _ = cr.fill_preserve();
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.98);
                cr.set_line_width(2.5);
                let _ = cr.stroke();
            }
        }
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Maps");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Maps", 1080, 700, 10.0));
        win.set_icon_name("unity-maps");

        let root = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        root.set_border_width(10);
        win.content_area.pack_start(&root, true, true, 0);

        // Left sidebar (Search + Saved Places)
        let sidebar_card = MuaGlassCard::new(8);
        sidebar_card.widget.set_size_request(280, -1);

        sidebar_card.widget.pack_start(
            &mua_section_header("Search Places", Some("find-location-symbolic")),
            false,
            false,
            0,
        );
        let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let search_entry = gtk::Entry::new();
        search_entry.set_placeholder_text(Some("City, address, landmark…"));
        search_entry.style_context().add_class("mua-search");
        let b_go = gtk::Button::with_label("Go");
        b_go.style_context().add_class("mua-btn");
        b_go.style_context().add_class("mua-btn-accent");
        search_row.pack_start(&search_entry, true, true, 0);
        search_row.pack_end(&b_go, false, false, 0);
        sidebar_card.widget.pack_start(&search_row, false, false, 0);

        let res_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        res_sw.set_min_content_height(140);
        let results_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        res_sw.add(&results_box);
        sidebar_card.widget.pack_start(&res_sw, false, true, 0);

        let bm_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        bm_hdr.pack_start(
            &mua_section_header("Saved Places", Some("user-bookmarks-symbolic")),
            true,
            true,
            0,
        );
        let b_save_bm = gtk::Button::with_label("+ Save");
        b_save_bm.style_context().add_class("mua-btn");
        bm_hdr.pack_end(&b_save_bm, false, false, 0);
        sidebar_card.widget.pack_start(&bm_hdr, false, false, 4);

        let bm_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        let bookmarks_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        bm_sw.add(&bookmarks_box);
        sidebar_card.widget.pack_start(&bm_sw, true, true, 0);

        root.pack_start(&sidebar_card.widget, false, true, 0);

        // Right interactive map overlay
        let map_col = gtk::Box::new(gtk::Orientation::Vertical, 6);
        let overlay = gtk::Overlay::new();
        let area = gtk::DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.add_events(
            gdk::EventMask::BUTTON_PRESS_MASK
                | gdk::EventMask::BUTTON_RELEASE_MASK
                | gdk::EventMask::POINTER_MOTION_MASK
                | gdk::EventMask::SCROLL_MASK,
        );
        overlay.add(&area);

        // Floating zoom buttons
        let zoom_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        zoom_box.set_halign(gtk::Align::End);
        zoom_box.set_valign(gtk::Align::End);
        zoom_box.set_margin_end(14);
        zoom_box.set_margin_bottom(14);
        let b_zin = gtk::Button::with_label("+");
        b_zin.style_context().add_class("maps-zoom-btn");
        let b_zout = gtk::Button::with_label("−");
        b_zout.style_context().add_class("maps-zoom-btn");
        let b_reset = gtk::Button::with_label("⌖");
        b_reset.style_context().add_class("maps-zoom-btn");
        b_reset.set_tooltip_text(Some("Reset View"));
        zoom_box.pack_start(&b_zin, false, false, 0);
        zoom_box.pack_start(&b_zout, false, false, 0);
        zoom_box.pack_start(&b_reset, false, false, 0);
        overlay.add_overlay(&zoom_box);

        map_col.pack_start(&overlay, true, true, 0);
        let coords_lbl = gtk::Label::new(Some("© OpenStreetMap contributors"));
        coords_lbl.set_xalign(0.0);
        coords_lbl.style_context().add_class("mua-dim");
        map_col.pack_end(&coords_lbl, false, false, 0);
        root.pack_start(&map_col, true, true, 0);

        let (tile_tx, tile_rx) = mpsc::channel::<(u32, i32, i32)>();

        let state = Rc::new(MapsState {
            win: win.clone(),
            area: area.clone(),
            sidebar: sidebar_card.widget.clone(),
            search_entry: search_entry.clone(),
            results_box,
            bookmarks_box,
            coords_lbl,
            center_lat: Cell::new(51.5074),
            center_lon: Cell::new(-0.1278),
            zoom: Cell::new(11),
            dragging: Cell::new(false),
            drag_last: Cell::new((0.0, 0.0)),
            tiles: RefCell::new(HashMap::new()),
            in_flight: RefCell::new(HashSet::new()),
            tile_tx,
            active_pin: RefCell::new(None),
            bookmarks: RefCell::new(load_bookmarks()),
        });

        // Draw map
        {
            let st = state.clone();
            area.connect_draw(move |w, cr| {
                st.draw_map(w, cr);
                glib::Propagation::Proceed
            });
        }

        // Mouse drag pan & wheel zoom
        {
            let st = state.clone();
            area.connect_button_press_event(move |_, ev| {
                if ev.button() == 1 {
                    st.dragging.set(true);
                    st.drag_last.set(ev.position());
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let st = state.clone();
            area.connect_button_release_event(move |_, ev| {
                if ev.button() == 1 {
                    st.dragging.set(false);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let st = state.clone();
            area.connect_motion_notify_event(move |_, ev| {
                if st.dragging.get() {
                    let (nx, ny) = ev.position();
                    let (lx, ly) = st.drag_last.get();
                    st.drag_last.set((nx, ny));
                    let z = st.zoom.get();
                    let (wx, wy) =
                        lat_lon_to_world_px(st.center_lat.get(), st.center_lon.get(), z);
                    let (lat, lon) = world_px_to_lat_lon(wx - (nx - lx), wy - (ny - ly), z);
                    st.center_lat.set(lat);
                    st.center_lon.set(lon);
                    st.update_coords_label();
                    st.area.queue_draw();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        {
            let st = state.clone();
            area.connect_scroll_event(move |_, ev| {
                match ev.direction() {
                    gdk::ScrollDirection::Up => st.zoom_by(1),
                    gdk::ScrollDirection::Down => st.zoom_by(-1),
                    _ => {}
                }
                glib::Propagation::Stop
            });
        }

        // Tile completion poll loop
        {
            let st_w = Rc::downgrade(&state);
            glib::timeout_add_local(Duration::from_millis(50), move || {
                let Some(st) = st_w.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let mut any = false;
                while let Ok((z, x, y)) = tile_rx.try_recv() {
                    st.in_flight.borrow_mut().remove(&(z, x, y));
                    let p = tile_path(z, x, y);
                    if let Ok(mut f) = std::fs::File::open(&p) {
                        if let Ok(surf) = cairo::ImageSurface::create_from_png(&mut f) {
                            let mut map = st.tiles.borrow_mut();
                            if map.len() > 260 {
                                map.clear();
                            }
                            map.insert((z, x, y), surf);
                            any = true;
                        }
                    }
                }
                if any {
                    st.area.queue_draw();
                }
                glib::ControlFlow::Continue
            });
        }

        // Buttons & search
        {
            let st = state.clone();
            b_zin.connect_clicked(move |_| st.zoom_by(1));
        }
        {
            let st = state.clone();
            b_zout.connect_clicked(move |_| st.zoom_by(-1));
        }
        {
            let st = state.clone();
            b_reset.connect_clicked(move |_| st.set_view(51.5074, -0.1278, 11));
        }
        {
            let st = state.clone();
            b_go.connect_clicked(move |_| st.perform_search());
        }
        {
            let st = state.clone();
            search_entry.connect_activate(move |_| st.perform_search());
        }
        {
            let st = state.clone();
            b_save_bm.connect_clicked(move |_| st.save_current_bookmark());
        }

        // Global Menu (_Map, _View, _Help)
        {
            let se = search_entry.clone();
            let s_bm = state.clone();
            let s_rst = state.clone();
            let wq = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Map",
                vec![
                    MuaMenuItem::action("_Search Location", "search", Some("<Control>f"), move || {
                        se.grab_focus();
                    }),
                    MuaMenuItem::action(
                        "Save _Bookmark",
                        "save-bookmark",
                        Some("<Control>d"),
                        move || s_bm.save_current_bookmark(),
                    ),
                    MuaMenuItem::action("_Reset View", "reset-view", None, move || {
                        s_rst.set_view(51.5074, -0.1278, 11)
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || wq.close()),
                ],
            );

            let sz1 = state.clone();
            let sz2 = state.clone();
            let sb = state.sidebar.clone();
            win.add_menu(
                gtk_app,
                "_View",
                vec![
                    MuaMenuItem::action("Zoom _In", "zoom-in", Some("<Control>plus"), move || {
                        sz1.zoom_by(1)
                    }),
                    MuaMenuItem::action("Zoom _Out", "zoom-out", Some("<Control>minus"), move || {
                        sz2.zoom_by(-1)
                    }),
                    MuaMenuItem::action(
                        "Toggle _Sidebar",
                        "toggle-sidebar",
                        Some("<Control>b"),
                        move || {
                            if sb.is_visible() {
                                sb.hide();
                            } else {
                                sb.show_all();
                            }
                        },
                    ),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Maps", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Maps 7.8 (Rust MUA)",
                        "Native Rust Modern Unity App interactive OpenStreetMap slippy-tile Maps with keyless Nominatim search, tile cache, and Saved Places.",
                    );
                })],
            );
        }

        state.rebuild_bookmarks();
        state.update_coords_label();
        win.show_all();
    })
}
