//! Weather (`unity-weather`) — Native Rust Modern Unity App (MUA)
//! Live weather & 7-day forecast via Open-Meteo (with wttr.in fallback), city search,
//! °C/°F unit toggle, and `~/.cache/unity-7.8/weather-cache.json` sync for Unity Top Panel.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone)]
struct CitySpec {
    name: String,
    lat: f64,
    lon: f64,
}

#[derive(Clone)]
struct DayForecast {
    date: String,
    wmo: i64,
    max_c: f64,
    min_c: f64,
    precip_prob: i64,
}

#[derive(Clone)]
struct WeatherBundle {
    location: String,
    temp_c: f64,
    feels_c: f64,
    humidity: i64,
    wind_kmh: f64,
    pressure_hpa: f64,
    wmo: i64,
    condition: String,
    icon_name: String,
    daily: Vec<DayForecast>,
    source: String,
}

fn wmo_desc_icon(code: i64) -> (&'static str, &'static str) {
    match code {
        0 => ("Clear Sky", "weather-clear-symbolic"),
        1 => ("Mainly Clear", "weather-few-clouds-symbolic"),
        2 => ("Partly Cloudy", "weather-few-clouds-symbolic"),
        3 => ("Overcast", "weather-overcast-symbolic"),
        45 | 48 => ("Fog", "weather-fog-symbolic"),
        51 | 53 | 55 | 56 | 57 => ("Drizzle", "weather-showers-scattered-symbolic"),
        61 | 63 | 65 | 66 | 67 => ("Rain", "weather-showers-symbolic"),
        71 | 73 | 75 | 77 | 85 | 86 => ("Snow", "weather-snow-symbolic"),
        80 | 81 | 82 => ("Rain Showers", "weather-showers-symbolic"),
        95 | 96 | 99 => ("Thunderstorm", "weather-storm-symbolic"),
        _ => ("Cloudy", "weather-overcast-symbolic"),
    }
}

fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn weather_cfg_path() -> PathBuf {
    config_dir("weather").join("weather.json")
}

fn weather_cache_path() -> PathBuf {
    let base = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".cache"));
    let dir = base.join("unity-7.8");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("weather-cache.json")
}

fn write_panel_weather_cache(b: &WeatherBundle) {
    let payload = serde_json::json!({
        "temp_c": b.temp_c,
        "condition": b.condition,
        "location": b.location,
        "wmo_code": b.wmo,
        "icon": b.icon_name,
        "bundle": {
            "temp_c": b.temp_c,
            "feels_c": b.feels_c,
            "humidity": b.humidity,
            "wind_kmh": b.wind_kmh,
            "condition": b.condition,
            "wmo": b.wmo,
        }
    });
    let _ = write_json(&weather_cache_path(), &payload);

    // Notify Unity 7.8 Panel Shell if running on session bus
    if let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) {
        let _ = bus.call_sync(
            Some("org.unity78.PanelShell"),
            "/org/unity78/PanelShell",
            "org.unity78.PanelShell",
            "RefreshWeather",
            None,
            None,
            gio::DBusCallFlags::NONE,
            500,
            gio::Cancellable::NONE,
        );
    }
}

fn load_config() -> (Vec<CitySpec>, usize, bool) {
    let default_cities = vec![
        CitySpec { name: "London".into(), lat: 51.5074, lon: -0.1278 },
        CitySpec { name: "New York".into(), lat: 40.7128, lon: -74.0060 },
        CitySpec { name: "Tokyo".into(), lat: 35.6762, lon: 139.6503 },
        CitySpec { name: "Bengaluru".into(), lat: 12.9716, lon: 77.5946 },
    ];
    let Some(val) = read_json(&weather_cfg_path()) else {
        return (default_cities, 0, false);
    };
    let use_f = val
        .get("use_fahrenheit")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let idx = val.get("active_index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
    let cities = val
        .get("cities")
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|c| {
                    Some(CitySpec {
                        name: c.get("name")?.as_str()?.to_string(),
                        lat: c.get("lat")?.as_f64()?,
                        lon: c.get("lon")?.as_f64()?,
                    })
                })
                .collect::<Vec<_>>()
        })
        .filter(|v| !v.is_empty())
        .unwrap_or(default_cities);
    (cities, idx.min(100), use_f)
}

fn save_config(cities: &[CitySpec], active_idx: usize, use_f: bool) {
    let arr: Vec<serde_json::Value> = cities
        .iter()
        .map(|c| serde_json::json!({ "name": c.name, "lat": c.lat, "lon": c.lon }))
        .collect();
    let root = serde_json::json!({
        "cities": arr,
        "active_index": active_idx,
        "use_fahrenheit": use_f,
    });
    let _ = write_json(&weather_cfg_path(), &root);
}

fn geocode_city(query: &str) -> Vec<CitySpec> {
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={}&count=6&language=en&format=json",
        url_encode(query)
    );
    let Some(raw) = curl_get(&url, 8) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return Vec::new();
    };
    let Some(results) = val.get("results").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    results
        .iter()
        .filter_map(|r| {
            let name = r.get("name")?.as_str()?;
            let admin = r.get("admin1").and_then(|v| v.as_str()).unwrap_or("");
            let country = r.get("country_code").and_then(|v| v.as_str()).unwrap_or("");
            let display = if !admin.is_empty() && !country.is_empty() {
                format!("{name}, {admin}, {country}")
            } else if !country.is_empty() {
                format!("{name}, {country}")
            } else {
                name.to_string()
            };
            Some(CitySpec {
                name: display,
                lat: r.get("latitude")?.as_f64()?,
                lon: r.get("longitude")?.as_f64()?,
            })
        })
        .collect()
}

fn fetch_open_meteo(city: &CitySpec) -> Option<WeatherBundle> {
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,relative_humidity_2m,apparent_temperature,weather_code,wind_speed_10m,surface_pressure&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max&timezone=auto&forecast_days=7",
        city.lat, city.lon
    );
    let raw = curl_get(&url, 10)?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let cur = val.get("current")?;
    let temp_c = cur.get("temperature_2m")?.as_f64()?;
    let feels_c = cur
        .get("apparent_temperature")
        .and_then(|v| v.as_f64())
        .unwrap_or(temp_c);
    let humidity = cur
        .get("relative_humidity_2m")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let wind_kmh = cur
        .get("wind_speed_10m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let pressure_hpa = cur
        .get("surface_pressure")
        .and_then(|v| v.as_f64())
        .unwrap_or(1013.0);
    let wmo = cur.get("weather_code").and_then(|v| v.as_i64()).unwrap_or(0);
    let (cond, icon) = wmo_desc_icon(wmo);

    let mut daily = Vec::new();
    if let Some(d) = val.get("daily") {
        let dates = d.get("time").and_then(|v| v.as_array());
        let codes = d.get("weather_code").and_then(|v| v.as_array());
        let maxs = d.get("temperature_2m_max").and_then(|v| v.as_array());
        let mins = d.get("temperature_2m_min").and_then(|v| v.as_array());
        let probs = d
            .get("precipitation_probability_max")
            .and_then(|v| v.as_array());
        if let (Some(ds), Some(cs), Some(mxs), Some(mns)) = (dates, codes, maxs, mins) {
            for i in 0..ds.len().min(7) {
                daily.push(DayForecast {
                    date: ds[i].as_str().unwrap_or("").to_string(),
                    wmo: cs.get(i).and_then(|v| v.as_i64()).unwrap_or(0),
                    max_c: mxs.get(i).and_then(|v| v.as_f64()).unwrap_or(temp_c),
                    min_c: mns.get(i).and_then(|v| v.as_f64()).unwrap_or(temp_c),
                    precip_prob: probs
                        .and_then(|p| p.get(i))
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0),
                });
            }
        }
    }

    Some(WeatherBundle {
        location: city.name.clone(),
        temp_c,
        feels_c,
        humidity,
        wind_kmh,
        pressure_hpa,
        wmo,
        condition: cond.to_string(),
        icon_name: icon.to_string(),
        daily,
        source: "Open-Meteo".to_string(),
    })
}

fn fetch_wttr_fallback(city: &CitySpec) -> Option<WeatherBundle> {
    let url = format!("https://wttr.in/{}?format=j1", url_encode(&city.name));
    let raw = curl_get(&url, 10)?;
    let val: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let cur = val.get("current_condition")?.as_array()?.first()?;
    let temp_c: f64 = cur.get("temp_C")?.as_str()?.parse().ok()?;
    let feels_c: f64 = cur
        .get("FeelsLikeC")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse().ok())
        .unwrap_or(temp_c);
    let humidity: i64 = cur
        .get("humidity")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let wind_kmh: f64 = cur
        .get("windspeedKmph")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse().ok())
        .unwrap_or(0.0);
    let pressure_hpa: f64 = cur
        .get("pressure")
        .and_then(|v| v.as_str())
        .and_then(|s| s.parse().ok())
        .unwrap_or(1013.0);
    let desc = cur
        .get("weatherDesc")
        .and_then(|v| v.as_array())
        .and_then(|a| a.first())
        .and_then(|o| o.get("value"))
        .and_then(|s| s.as_str())
        .unwrap_or("Fair")
        .to_string();

    let mut daily = Vec::new();
    if let Some(arr) = val.get("weather").and_then(|v| v.as_array()) {
        for day in arr {
            daily.push(DayForecast {
                date: day.get("date").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                wmo: 2,
                max_c: day
                    .get("maxtempC")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(temp_c),
                min_c: day
                    .get("mintempC")
                    .and_then(|v| v.as_str())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(temp_c),
                precip_prob: 0,
            });
        }
    }

    Some(WeatherBundle {
        location: city.name.clone(),
        temp_c,
        feels_c,
        humidity,
        wind_kmh,
        pressure_hpa,
        wmo: 1,
        condition: desc,
        icon_name: "weather-few-clouds-symbolic".to_string(),
        daily,
        source: "wttr.in".to_string(),
    })
}

fn fmt_temp(c: f64, use_f: bool) -> String {
    if use_f {
        format!("{:.0}°F", c * 9.0 / 5.0 + 32.0)
    } else {
        format!("{:.0}°C", c)
    }
}

struct WeatherState {
    win: Rc<MuaWindow>,
    cities: RefCell<Vec<CitySpec>>,
    active_idx: Cell<usize>,
    use_f: Cell<bool>,
    last_bundle: RefCell<Option<WeatherBundle>>,

    city_box: gtk::Box,
    search_entry: gtk::Entry,
    search_results_box: gtk::Box,

    hero_icon: gtk::Image,
    hero_temp: gtk::Label,
    hero_cond: gtk::Label,
    hero_loc: gtk::Label,
    hero_meta: gtk::Label,
    forecast_box: gtk::Box,
    status_lbl: gtk::Label,
    unit_btn: gtk::Button,
}

impl WeatherState {
    fn rebuild_city_pills(self: &Rc<Self>) {
        for ch in self.city_box.children() {
            self.city_box.remove(&ch);
        }
        let cities = self.cities.borrow().clone();
        let active = self.active_idx.get();
        for (i, c) in cities.iter().enumerate() {
            let b = gtk::Button::with_label(&c.name);
            b.style_context().add_class("mua-btn");
            if i == active {
                b.style_context().add_class("mua-btn-accent");
            }
            let st = self.clone();
            b.connect_clicked(move |_| {
                st.active_idx.set(i);
                save_config(&st.cities.borrow(), i, st.use_f.get());
                st.rebuild_city_pills();
                st.refresh_weather();
            });
            self.city_box.pack_start(&b, false, false, 0);
        }
        self.city_box.show_all();
    }

    fn render_bundle(&self, b: &WeatherBundle) {
        let f = self.use_f.get();
        self.hero_icon
            .set_from_icon_name(Some(&b.icon_name), gtk::IconSize::Dialog);
        self.hero_icon.set_pixel_size(64);
        self.hero_temp.set_markup(&format!(
            "<span size='34000' weight='light'>{}</span>",
            glib::markup_escape_text(&fmt_temp(b.temp_c, f))
        ));
        self.hero_cond.set_markup(&format!(
            "<span size='large'><b>{}</b></span>",
            glib::markup_escape_text(&b.condition)
        ));
        self.hero_loc.set_text(&b.location);
        self.hero_meta.set_text(&format!(
            "Feels like {}  •  Humidity {}%  •  Wind {:.1} km/h  •  Pressure {:.0} hPa",
            fmt_temp(b.feels_c, f),
            b.humidity,
            b.wind_kmh,
            b.pressure_hpa
        ));

        for ch in self.forecast_box.children() {
            self.forecast_box.remove(&ch);
        }
        for d in &b.daily {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let date_lbl = gtk::Label::new(Some(&d.date));
            date_lbl.set_xalign(0.0);
            date_lbl.set_size_request(110, -1);

            let (desc, ic) = wmo_desc_icon(d.wmo);
            let img = gtk::Image::from_icon_name(Some(ic), gtk::IconSize::Menu);
            img.set_pixel_size(20);

            let cond_lbl = gtk::Label::new(Some(desc));
            cond_lbl.set_xalign(0.0);
            cond_lbl.style_context().add_class("mua-dim");

            let rain_lbl = gtk::Label::new(Some(&format!("{}% precip", d.precip_prob)));
            rain_lbl.style_context().add_class("mua-dim");

            let hi_lo = gtk::Label::new(None);
            hi_lo.set_xalign(1.0);
            hi_lo.set_markup(&format!(
                "<b>{}</b> / {}",
                glib::markup_escape_text(&fmt_temp(d.max_c, f)),
                glib::markup_escape_text(&fmt_temp(d.min_c, f))
            ));

            row.pack_start(&date_lbl, false, false, 0);
            row.pack_start(&img, false, false, 0);
            row.pack_start(&cond_lbl, true, true, 0);
            row.pack_start(&rain_lbl, false, false, 8);
            row.pack_end(&hi_lo, false, false, 0);
            self.forecast_box.pack_start(&row, false, false, 3);
        }
        self.forecast_box.show_all();
        self.status_lbl
            .set_text(&format!("Live weather via {}  •  Top Panel cache synced", b.source));
    }

    fn refresh_weather(self: &Rc<Self>) {
        let city = {
            let cities = self.cities.borrow();
            let idx = self.active_idx.get().min(cities.len().saturating_sub(1));
            cities.get(idx).cloned()
        };
        let Some(city) = city else {
            return;
        };
        self.status_lbl
            .set_text(&format!("Fetching live forecast for {}…", city.name));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let bundle = fetch_open_meteo(&city).or_else(|| fetch_wttr_fallback(&city));
            let _ = tx.send(bundle);
        });

        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(80), move || {
            let Some(st) = st_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match rx.try_recv() {
                Ok(Some(b)) => {
                    write_panel_weather_cache(&b);
                    st.render_bundle(&b);
                    *st.last_bundle.borrow_mut() = Some(b);
                    glib::ControlFlow::Break
                }
                Ok(None) => {
                    st.status_lbl
                        .set_text("Unable to fetch weather — check internet connection");
                    st.win.show_toast("Weather fetch failed", 2400);
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    fn search_city(self: &Rc<Self>) {
        let q = self.search_entry.text().trim().to_string();
        if q.len() < 2 {
            return;
        }
        self.status_lbl.set_text(&format!("Searching for “{q}”…"));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(geocode_city(&q));
        });

        let st_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(70), move || {
            let Some(st) = st_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            match rx.try_recv() {
                Ok(results) => {
                    for ch in st.search_results_box.children() {
                        st.search_results_box.remove(&ch);
                    }
                    if results.is_empty() {
                        st.win.show_toast("No matching cities found", 2000);
                    } else {
                        for city in results {
                            let b = gtk::Button::with_label(&format!(
                                "+ {} ({:.2}, {:.2})",
                                city.name, city.lat, city.lon
                            ));
                            b.style_context().add_class("mua-btn");
                            let st_c = st.clone();
                            let city_c = city.clone();
                            b.connect_clicked(move |_| {
                                let new_idx = {
                                    let mut list = st_c.cities.borrow_mut();
                                    if let Some(pos) = list.iter().position(|x| x.name == city_c.name) {
                                        pos
                                    } else {
                                        list.push(city_c.clone());
                                        list.len() - 1
                                    }
                                };
                                st_c.active_idx.set(new_idx);
                                save_config(&st_c.cities.borrow(), new_idx, st_c.use_f.get());
                                for ch in st_c.search_results_box.children() {
                                    st_c.search_results_box.remove(&ch);
                                }
                                st_c.search_entry.set_text("");
                                st_c.rebuild_city_pills();
                                st_c.refresh_weather();
                            });
                            st.search_results_box.pack_start(&b, false, false, 2);
                        }
                        st.search_results_box.show_all();
                    }
                    glib::ControlFlow::Break
                }
                Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
            }
        });
    }

    fn toggle_unit(&self) {
        let next = !self.use_f.get();
        self.use_f.set(next);
        self.unit_btn.set_label(if next { "°F" } else { "°C" });
        save_config(&self.cities.borrow(), self.active_idx.get(), next);
        if let Some(ref b) = *self.last_bundle.borrow() {
            self.render_bundle(b);
        }
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Weather");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Weather", 740, 580, 10.0));
        win.set_icon_name("unity-weather");

        let (cities, active_idx, use_f) = load_config();

        let unit_btn = gtk::Button::with_label(if use_f { "°F" } else { "°C" });
        unit_btn.style_context().add_class("mua-btn");
        let b_refresh = gtk::Button::with_label("Refresh");
        b_refresh.style_context().add_class("mua-btn");
        win.header_right.pack_end(&b_refresh, false, false, 0);
        win.header_right.pack_end(&unit_btn, false, false, 0);

        let sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let root = gtk::Box::new(gtk::Orientation::Vertical, 12);
        root.set_border_width(16);
        sw.add(&root);
        win.content_area.pack_start(&sw, true, true, 0);

        // City Search + Saved Cities
        let search_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let search_entry = gtk::Entry::new();
        search_entry.set_placeholder_text(Some("Search city (e.g. Paris, Seattle, Mumbai)…"));
        search_entry.style_context().add_class("mua-search");
        search_entry.set_icon_from_icon_name(gtk::EntryIconPosition::Primary, Some("system-search-symbolic"));
        let b_search = gtk::Button::with_label("Find City");
        b_search.style_context().add_class("mua-btn");
        b_search.style_context().add_class("mua-btn-accent");
        search_row.pack_start(&search_entry, true, true, 0);
        search_row.pack_end(&b_search, false, false, 0);
        root.pack_start(&search_row, false, false, 0);

        let search_results_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        root.pack_start(&search_results_box, false, false, 0);

        let city_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        root.pack_start(&city_box, false, false, 0);

        // Hero Current Conditions Card
        let hero = MuaGlassCard::new(8);
        let hb = gtk::Box::new(gtk::Orientation::Horizontal, 18);
        let hero_icon = gtk::Image::from_icon_name(Some("weather-clear-symbolic"), gtk::IconSize::Dialog);
        hero_icon.set_pixel_size(64);
        hb.pack_start(&hero_icon, false, false, 4);

        let hcol = gtk::Box::new(gtk::Orientation::Vertical, 4);
        let hero_temp = gtk::Label::new(None);
        hero_temp.set_xalign(0.0);
        hero_temp.set_markup("<span size='34000' weight='light'>--°</span>");
        let hero_cond = gtk::Label::new(Some("Loading…"));
        hero_cond.set_xalign(0.0);
        let hero_loc = gtk::Label::new(Some(""));
        hero_loc.set_xalign(0.0);
        hero_loc.style_context().add_class("mua-dim");
        hcol.pack_start(&hero_temp, false, false, 0);
        hcol.pack_start(&hero_cond, false, false, 0);
        hcol.pack_start(&hero_loc, false, false, 0);
        hb.pack_start(&hcol, true, true, 0);
        hero.widget.pack_start(&hb, false, false, 0);

        let hero_meta = gtk::Label::new(Some(""));
        hero_meta.set_xalign(0.0);
        hero_meta.style_context().add_class("mua-dim");
        hero.widget.pack_start(&hero_meta, false, false, 0);
        root.pack_start(&hero.widget, false, false, 0);

        // 7-Day Forecast Card
        let fc_card = MuaGlassCard::new(8);
        fc_card.widget.pack_start(
            &mua_section_header("7-Day Forecast", Some("x-office-calendar-symbolic")),
            false,
            false,
            0,
        );
        let forecast_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        fc_card.widget.pack_start(&forecast_box, false, false, 0);
        root.pack_start(&fc_card.widget, false, false, 0);

        let status_lbl = gtk::Label::new(Some("Ready"));
        status_lbl.set_xalign(0.0);
        status_lbl.style_context().add_class("mua-dim");
        root.pack_start(&status_lbl, false, false, 0);

        let state = Rc::new(WeatherState {
            win: win.clone(),
            cities: RefCell::new(cities),
            active_idx: Cell::new(active_idx),
            use_f: Cell::new(use_f),
            last_bundle: RefCell::new(None),
            city_box,
            search_entry: search_entry.clone(),
            search_results_box,
            hero_icon,
            hero_temp,
            hero_cond,
            hero_loc,
            hero_meta,
            forecast_box,
            status_lbl,
            unit_btn: unit_btn.clone(),
        });

        {
            let st = state.clone();
            b_refresh.connect_clicked(move |_| st.refresh_weather());
        }
        {
            let st = state.clone();
            unit_btn.connect_clicked(move |_| st.toggle_unit());
        }
        {
            let st = state.clone();
            b_search.connect_clicked(move |_| st.search_city());
        }
        {
            let st = state.clone();
            search_entry.connect_activate(move |_| st.search_city());
        }

        // Global Menu
        {
            let st_ref = state.clone();
            let st_un = state.clone();
            let st_sf = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Weather",
                vec![
                    MuaMenuItem::action("_Refresh Forecast", "refresh", Some("<Control>r"), move || st_ref.refresh_weather()),
                    MuaMenuItem::action("Toggle _°C / °F", "toggle-unit", Some("<Control>u"), move || st_un.toggle_unit()),
                    MuaMenuItem::action("_Search City", "focus-search", Some("<Control>f"), move || st_sf.search_entry.grab_focus()),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Weather", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Weather 7.8.1 (Rust MUA)",
                        "Live Open-Meteo & wttr.in forecasts with Top Panel pill synchronization and Chameleon glass.",
                    );
                })],
            );
        }

        state.rebuild_city_pills();
        state.refresh_weather();
        win.show_all();
    })
}
