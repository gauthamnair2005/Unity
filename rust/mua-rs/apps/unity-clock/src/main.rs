//! Clock (`unity-clock`) — Native Rust Modern Unity App (MUA)
//! 100% pixel-identical Unity 7.8 Chameleon Blurred Glass World Clock, Alarms, Stopwatch & Timer.
//! Powered by `mua-rs` + `/opt/unity-7.8/share/mua/mua.css`.

use cairo::{FontSlant, FontWeight, LineCap};
use gtk::prelude::*;
use mua_chameleon::{hex_to_rgb, ChameleonEngine};
use mua_widgets::{
    mua_section_header, show_mua_dialog, MuaApplication, MuaGlassCard, MuaLensBar, MuaMenuItem,
    MuaWindow,
};
use std::cell::{Cell, RefCell};
use std::f64::consts::{FRAC_PI_2, PI};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

const WORLD_CITIES: &[(&str, &str)] = &[
    ("UTC", "UTC"),
    ("London", "Europe/London"),
    ("New York", "America/New_York"),
    ("San Francisco", "America/Los_Angeles"),
    ("Tokyo", "Asia/Tokyo"),
    ("Sydney", "Australia/Sydney"),
    ("Dubai", "Asia/Dubai"),
    ("Berlin", "Europe/Berlin"),
    ("Singapore", "Asia/Singapore"),
    ("Mumbai", "Asia/Kolkata"),
];

fn cfg_path() -> PathBuf {
    glib::user_config_dir().join("unity-7.8").join("clock.json")
}

fn trigger_alert(title: &str, body: &str) {
    let _ = Command::new("notify-send")
        .args(["-i", "unity-clock", title, body])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    let _ = Command::new("canberra-gtk-play")
        .args(["-i", "alarm-clock-elapsed"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[derive(Clone)]
struct AlarmEntry {
    time: String,
    label: String,
    enabled: bool,
}

#[derive(Clone)]
struct ClockConfig {
    cities: Vec<(String, String)>,
    alarms: Vec<AlarmEntry>,
}

impl ClockConfig {
    fn load() -> Self {
        let mut cfg = Self {
            cities: vec![
                ("London".into(), "Europe/London".into()),
                ("New York".into(), "America/New_York".into()),
                ("Tokyo".into(), "Asia/Tokyo".into()),
            ],
            alarms: Vec::new(),
        };
        let Ok(txt) = std::fs::read_to_string(cfg_path()) else {
            return cfg;
        };
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&txt) else {
            return cfg;
        };
        if let Some(arr) = val.get("cities").and_then(|v| v.as_array()) {
            let parsed: Vec<(String, String)> = arr
                .iter()
                .filter_map(|item| {
                    let pair = item.as_array()?;
                    Some((pair.first()?.as_str()?.to_string(), pair.get(1)?.as_str()?.to_string()))
                })
                .collect();
            cfg.cities = parsed;
        }
        if let Some(arr) = val.get("alarms").and_then(|v| v.as_array()) {
            cfg.alarms = arr
                .iter()
                .filter_map(|item| {
                    Some(AlarmEntry {
                        time: item.get("time")?.as_str()?.to_string(),
                        label: item.get("label")?.as_str()?.to_string(),
                        enabled: item.get("enabled").and_then(|b| b.as_bool()).unwrap_or(true),
                    })
                })
                .collect();
        }
        cfg
    }

    fn save(&self) {
        let cities_json: Vec<serde_json::Value> = self
            .cities
            .iter()
            .map(|(n, tz)| serde_json::json!([n, tz]))
            .collect();
        let alarms_json: Vec<serde_json::Value> = self
            .alarms
            .iter()
            .map(|a| serde_json::json!({ "time": a.time, "label": a.label, "enabled": a.enabled }))
            .collect();
        let root = serde_json::json!({ "cities": cities_json, "alarms": alarms_json });
        let path = cfg_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&root) {
            let _ = std::fs::write(&path, text);
        }
    }
}

fn build_analog_clock(chameleon: ChameleonEngine) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_size_request(156, 156);
    area.connect_draw(move |w, cr| {
        let alloc = w.allocation();
        let cx = alloc.width() as f64 / 2.0;
        let cy = alloc.height() as f64 / 2.0;
        let r = cx.min(cy) - 8.0;
        if r <= 8.0 {
            return glib::Propagation::Proceed;
        }
        let now = glib::DateTime::now_local().ok();
        let (hour, min, sec) = now
            .as_ref()
            .map(|dt| (dt.hour() as f64, dt.minute() as f64, dt.second() as f64))
            .unwrap_or((0.0, 0.0, 0.0));
        let (ar, ag, ab) = hex_to_rgb(&chameleon.accent_hex());

        // Frosted glass dial
        cr.arc(cx, cy, r, 0.0, 2.0 * PI);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.28);
        let _ = cr.fill_preserve();
        cr.set_source_rgba(1.0, 1.0, 1.0, 0.36);
        cr.set_line_width(1.6);
        let _ = cr.stroke();

        // 12 hour ticks
        for i in 0..12 {
            let ang = i as f64 * (PI / 6.0) - FRAC_PI_2;
            let inner = r - if i % 3 == 0 { 10.0 } else { 6.0 };
            cr.move_to(cx + ang.cos() * inner, cy + ang.sin() * inner);
            cr.line_to(cx + ang.cos() * (r - 2.0), cy + ang.sin() * (r - 2.0));
            cr.set_source_rgba(1.0, 1.0, 1.0, if i % 3 == 0 { 0.85 } else { 0.42 });
            cr.set_line_width(if i % 3 == 0 { 2.0 } else { 1.2 });
            let _ = cr.stroke();
        }

        let sec_a = (sec / 60.0) * 2.0 * PI - FRAC_PI_2;
        let min_a = ((min + sec / 60.0) / 60.0) * 2.0 * PI - FRAC_PI_2;
        let hr_a = (((hour % 12.0) + min / 60.0) / 12.0) * 2.0 * PI - FRAC_PI_2;

        let draw_hand = |ang: f64, len: f64, width: f64, rgba: (f64, f64, f64, f64)| {
            cr.move_to(cx, cy);
            cr.line_to(cx + ang.cos() * len, cy + ang.sin() * len);
            cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
            cr.set_line_width(width);
            cr.set_line_cap(LineCap::Round);
            let _ = cr.stroke();
        };

        draw_hand(hr_a, r * 0.52, 3.4, (1.0, 1.0, 1.0, 0.96));
        draw_hand(min_a, r * 0.74, 2.4, (1.0, 1.0, 1.0, 0.90));
        draw_hand(sec_a, r * 0.82, 1.3, (ar, ag, ab, 0.98));

        cr.arc(cx, cy, 3.6, 0.0, 2.0 * PI);
        cr.set_source_rgba(ar, ag, ab, 1.0);
        let _ = cr.fill();
        glib::Propagation::Proceed
    });
    area
}

struct TimerRing {
    area: gtk::DrawingArea,
    fraction: Rc<Cell<f64>>,
    text: Rc<RefCell<String>>,
}

impl TimerRing {
    fn new(chameleon: ChameleonEngine) -> Self {
        let area = gtk::DrawingArea::new();
        area.set_size_request(176, 176);
        let fraction = Rc::new(Cell::new(1.0_f64));
        let text = Rc::new(RefCell::new("05:00".to_string()));
        let frac_c = fraction.clone();
        let text_c = text.clone();

        area.connect_draw(move |w, cr| {
            let alloc = w.allocation();
            let cx = alloc.width() as f64 / 2.0;
            let cy = alloc.height() as f64 / 2.0;
            let r = cx.min(cy) - 10.0;
            if r <= 10.0 {
                return glib::Propagation::Proceed;
            }
            let (ar, ag, ab) = hex_to_rgb(&chameleon.accent_hex());

            cr.arc(cx, cy, r, 0.0, 2.0 * PI);
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.14);
            cr.set_line_width(7.0);
            let _ = cr.stroke();

            let f = frac_c.get().clamp(0.0, 1.0);
            if f > 0.0 {
                cr.arc(cx, cy, r, -FRAC_PI_2, -FRAC_PI_2 + 2.0 * PI * f);
                cr.set_source_rgba(ar, ag, ab, 0.95);
                cr.set_line_width(7.0);
                cr.set_line_cap(LineCap::Round);
                let _ = cr.stroke();
            }

            let txt = text_c.borrow().clone();
            cr.select_font_face("Ubuntu", FontSlant::Normal, FontWeight::Normal);
            cr.set_font_size(26.0);
            if let Ok(ext) = cr.text_extents(&txt) {
                cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
                cr.move_to(cx - ext.width() / 2.0 - ext.x_bearing(), cy + ext.height() / 2.0);
                let _ = cr.show_text(&txt);
            }
            glib::Propagation::Proceed
        });

        Self { area, fraction, text }
    }

    fn update(&self, frac: f64, label: String) {
        self.fraction.set(frac.clamp(0.0, 1.0));
        *self.text.borrow_mut() = label;
        self.area.queue_draw();
    }
}

struct ClockState {
    win: Rc<MuaWindow>,
    cfg: RefCell<ClockConfig>,
    fired_min: RefCell<String>,

    // World Clock
    analog: gtk::DrawingArea,
    local_time_lbl: gtk::Label,
    local_date_lbl: gtk::Label,
    city_combo: gtk::ComboBoxText,
    world_box: gtk::Box,
    world_labels: RefCell<Vec<(String, gtk::Label)>>,

    // Alarms
    al_hr: gtk::SpinButton,
    al_min: gtk::SpinButton,
    al_lbl: gtk::Entry,
    alarms_box: gtk::Box,

    // Stopwatch
    sw_lbl: gtk::Label,
    btn_sw_go: gtk::Button,
    lap_box: gtk::Box,
    sw_running: Cell<bool>,
    sw_elapsed: Cell<f64>,
    sw_start: RefCell<Instant>,
    sw_laps: RefCell<Vec<f64>>,

    // Timer
    tm_ring: TimerRing,
    btn_tm_go: gtk::Button,
    tm_running: Cell<bool>,
    tm_total: Cell<f64>,
    tm_rem: Cell<f64>,
    tm_last: RefCell<Instant>,
}

impl ClockState {
    fn rebuild_world_rows(self: &Rc<Self>) {
        for ch in self.world_box.children() {
            self.world_box.remove(&ch);
        }
        let mut labels = Vec::new();
        let cities = self.cfg.borrow().cities.clone();
        for (nm, tz) in cities {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let name_lbl = gtk::Label::new(Some(&format!("{nm}  ({tz})")));
            name_lbl.set_xalign(0.0);
            row.pack_start(&name_lbl, true, true, 0);

            let tl = gtk::Label::new(Some("--:--"));
            tl.set_xalign(1.0);
            row.pack_start(&tl, false, false, 8);

            let bx = gtk::Button::with_label("×");
            bx.style_context().add_class("mua-icon-btn");
            {
                let st = self.clone();
                let name_owned = nm.clone();
                bx.connect_clicked(move |_| {
                    st.cfg.borrow_mut().cities.retain(|c| c.0 != name_owned);
                    st.cfg.borrow().save();
                    st.rebuild_world_rows();
                });
            }
            row.pack_end(&bx, false, false, 0);
            self.world_box.pack_start(&row, false, false, 2);
            labels.push((tz, tl));
        }
        *self.world_labels.borrow_mut() = labels;
        self.world_box.show_all();
    }

    fn add_city(self: &Rc<Self>) {
        if let (Some(tz), Some(nm)) = (self.city_combo.active_id(), self.city_combo.active_text()) {
            let tz_s = tz.to_string();
            let nm_s = nm.to_string();
            {
                let mut cfg = self.cfg.borrow_mut();
                if cfg.cities.iter().any(|c| c.1 == tz_s) {
                    return;
                }
                cfg.cities.push((nm_s, tz_s));
                cfg.save();
            }
            self.rebuild_world_rows();
        }
    }

    fn rebuild_alarms(self: &Rc<Self>) {
        for ch in self.alarms_box.children() {
            self.alarms_box.remove(&ch);
        }
        let alarms = self.cfg.borrow().alarms.clone();
        if alarms.is_empty() {
            let l = gtk::Label::new(Some("No alarms configured"));
            l.set_xalign(0.0);
            l.style_context().add_class("mua-dim");
            self.alarms_box.pack_start(&l, false, false, 4);
        }
        for (idx, al) in alarms.iter().enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            let lbl = gtk::Label::new(Some(&format!("{}  —  {}", al.time, al.label)));
            lbl.set_xalign(0.0);
            row.pack_start(&lbl, true, true, 0);

            let sw = gtk::Switch::new();
            sw.set_active(al.enabled);
            sw.style_context().add_class("mua-switch");
            {
                let st = self.clone();
                sw.connect_active_notify(move |s| {
                    let mut cfg = st.cfg.borrow_mut();
                    if let Some(item) = cfg.alarms.get_mut(idx) {
                        item.enabled = s.is_active();
                        cfg.save();
                    }
                });
            }
            row.pack_start(&sw, false, false, 0);

            let bx = gtk::Button::with_label("×");
            bx.style_context().add_class("mua-icon-btn");
            {
                let st = self.clone();
                bx.connect_clicked(move |_| {
                    {
                        let mut cfg = st.cfg.borrow_mut();
                        if idx < cfg.alarms.len() {
                            cfg.alarms.remove(idx);
                            cfg.save();
                        }
                    }
                    st.rebuild_alarms();
                });
            }
            row.pack_end(&bx, false, false, 0);
            self.alarms_box.pack_start(&row, false, false, 2);
        }
        self.alarms_box.show_all();
    }

    fn add_alarm(self: &Rc<Self>) {
        let t = format!("{:02}:{:02}", self.al_hr.value() as i32, self.al_min.value() as i32);
        let raw_lbl = self.al_lbl.text().trim().to_string();
        let lbl = if raw_lbl.is_empty() { "Alarm".to_string() } else { raw_lbl };
        {
            let mut cfg = self.cfg.borrow_mut();
            cfg.alarms.push(AlarmEntry {
                time: t,
                label: lbl,
                enabled: true,
            });
            cfg.save();
        }
        self.al_lbl.set_text("");
        self.rebuild_alarms();
    }

    fn sw_toggle(&self) {
        if self.sw_running.get() {
            let dt = self.sw_start.borrow().elapsed().as_secs_f64();
            self.sw_elapsed.set(self.sw_elapsed.get() + dt);
            self.sw_running.set(false);
            self.btn_sw_go.set_label("Resume");
        } else {
            *self.sw_start.borrow_mut() = Instant::now();
            self.sw_running.set(true);
            self.btn_sw_go.set_label("Pause");
        }
    }

    fn sw_lap(&self) {
        let extra = if self.sw_running.get() {
            self.sw_start.borrow().elapsed().as_secs_f64()
        } else {
            0.0
        };
        let tot = self.sw_elapsed.get() + extra;
        let mins = (tot / 60.0).floor() as u64;
        let secs = tot % 60.0;
        let mut laps = self.sw_laps.borrow_mut();
        laps.push(tot);
        let lbl = gtk::Label::new(Some(&format!("Lap {}:  {:02}:{:05.2}", laps.len(), mins, secs)));
        lbl.set_xalign(0.0);
        self.lap_box.pack_start(&lbl, false, false, 2);
        self.lap_box.show_all();
    }

    fn sw_reset(&self) {
        self.sw_running.set(false);
        self.sw_elapsed.set(0.0);
        self.sw_laps.borrow_mut().clear();
        self.btn_sw_go.set_label("Start");
        self.sw_lbl.set_markup("<span size='38000' font_family='Ubuntu Mono'>00:00.00</span>");
        for ch in self.lap_box.children() {
            self.lap_box.remove(&ch);
        }
    }

    fn set_timer(&self, secs: f64) {
        self.tm_running.set(false);
        let total = secs.max(1.0);
        self.tm_total.set(total);
        self.tm_rem.set(total);
        self.btn_tm_go.set_label("Start Timer");
        self.update_ring();
    }

    fn tm_toggle(&self) {
        if self.tm_running.get() {
            self.tm_running.set(false);
            self.btn_tm_go.set_label("Resume");
        } else {
            if self.tm_rem.get() <= 0.1 {
                self.tm_rem.set(self.tm_total.get());
            }
            *self.tm_last.borrow_mut() = Instant::now();
            self.tm_running.set(true);
            self.btn_tm_go.set_label("Pause");
        }
    }

    fn update_ring(&self) {
        let rem = self.tm_rem.get().max(0.0);
        let s = rem.ceil() as u64;
        let m = s / 60;
        let sec = s % 60;
        let frac = if self.tm_total.get() > 0.0 {
            rem / self.tm_total.get()
        } else {
            0.0
        };
        self.tm_ring.update(frac, format!("{m:02}:{sec:02}"));
    }

    fn tick(&self) {
        if let Ok(now) = glib::DateTime::now_local() {
            if let Ok(tstr) = now.format("%-I:%M:%S %p") {
                self.local_time_lbl
                    .set_markup(&format!("<span size='28000' weight='light'>{tstr}</span>"));
            }
            if let Ok(dstr) = now.format("%A, %B %-d, %Y") {
                self.local_date_lbl.set_text(&dstr);
            }
            self.analog.queue_draw();

            if let Ok(hm) = now.format("%H:%M") {
                let hm_s = hm.to_string();
                if *self.fired_min.borrow() != hm_s {
                    let alarms = self.cfg.borrow().alarms.clone();
                    for al in alarms {
                        if al.enabled && al.time == hm_s {
                            *self.fired_min.borrow_mut() = hm_s.clone();
                            trigger_alert("Alarm", &format!("{} — {}", al.time, al.label));
                            self.win.show_toast(&format!("Alarm: {}", al.label), 5000);
                        }
                    }
                }
            }
        }

        for (tz_id, lbl) in self.world_labels.borrow().iter() {
            let tz = glib::TimeZone::new(Some(tz_id));
            if let Ok(dt) = glib::DateTime::now(&tz) {
                if let Ok(s) = dt.format("%-I:%M %p  %a") {
                    lbl.set_text(&s);
                }
            }
        }

        if self.sw_running.get() {
            let tot = self.sw_elapsed.get() + self.sw_start.borrow().elapsed().as_secs_f64();
            let mins = (tot / 60.0).floor() as u64;
            let secs = tot % 60.0;
            self.sw_lbl.set_markup(&format!(
                "<span size='38000' font_family='Ubuntu Mono'>{mins:02}:{secs:05.2}</span>"
            ));
        }

        if self.tm_running.get() {
            let dt = self.tm_last.borrow().elapsed().as_secs_f64();
            *self.tm_last.borrow_mut() = Instant::now();
            let rem = self.tm_rem.get() - dt;
            if rem <= 0.0 {
                self.tm_rem.set(0.0);
                self.tm_running.set(false);
                self.btn_tm_go.set_label("Start Timer");
                trigger_alert("Timer Complete", "Your countdown timer has finished.");
                self.win.show_toast("Timer Complete!", 4000);
            } else {
                self.tm_rem.set(rem);
            }
            self.update_ring();
        }
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Clock");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Clock", 720, 520, 10.0));
        win.set_icon_name("unity-clock");

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(150);
        win.content_area.pack_start(&stack, true, true, 0);

        // --- Page 1: World Clock ---
        let world_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        world_sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let world_vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
        world_vb.set_border_width(18);

        let hero = MuaGlassCard::new(10);
        let hb = gtk::Box::new(gtk::Orientation::Horizontal, 18);
        let analog = build_analog_clock(win.chameleon.clone());
        hb.pack_start(&analog, false, false, 0);
        let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
        col.set_valign(gtk::Align::Center);
        let local_time_lbl = gtk::Label::new(None);
        local_time_lbl.set_xalign(0.0);
        let local_date_lbl = gtk::Label::new(None);
        local_date_lbl.set_xalign(0.0);
        local_date_lbl.style_context().add_class("mua-dim");
        col.pack_start(&local_time_lbl, false, false, 0);
        col.pack_start(&local_date_lbl, false, false, 0);
        hb.pack_start(&col, true, true, 0);
        hero.widget.pack_start(&hb, false, false, 0);
        world_vb.pack_start(&hero.widget, false, false, 0);

        let w_card = MuaGlassCard::new(8);
        let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        hdr.pack_start(&mua_section_header("World Clocks", Some("preferences-system-time-symbolic")), true, true, 0);
        let city_combo = gtk::ComboBoxText::new();
        for &(nm, tz) in WORLD_CITIES {
            city_combo.append(Some(tz), nm);
        }
        city_combo.set_active(Some(0));
        let b_add_city = gtk::Button::with_label("+ Add City");
        b_add_city.style_context().add_class("mua-btn");
        hdr.pack_end(&city_combo, false, false, 0);
        hdr.pack_end(&b_add_city, false, false, 0);
        w_card.widget.pack_start(&hdr, false, false, 0);

        let world_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        w_card.widget.pack_start(&world_box, false, false, 0);
        world_vb.pack_start(&w_card.widget, false, false, 0);
        world_sw.add(&world_vb);
        stack.add_named(&world_sw, "world");

        // --- Page 2: Alarms ---
        let al_vb = gtk::Box::new(gtk::Orientation::Vertical, 12);
        al_vb.set_border_width(18);
        let c_add = MuaGlassCard::new(8);
        c_add.widget.pack_start(&mua_section_header("Add Alarm", Some("alarm-symbolic")), false, false, 0);
        let al_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let al_hr = gtk::SpinButton::with_range(0.0, 23.0, 1.0);
        al_hr.set_value(7.0);
        let al_min = gtk::SpinButton::with_range(0.0, 59.0, 1.0);
        al_min.set_value(0.0);
        let al_lbl = gtk::Entry::new();
        al_lbl.set_placeholder_text(Some("Alarm label (e.g. Wake up)"));
        let b_add_alarm = gtk::Button::with_label("Add Alarm");
        b_add_alarm.style_context().add_class("mua-btn");
        b_add_alarm.style_context().add_class("mua-btn-accent");
        al_row.pack_start(&al_hr, false, false, 0);
        al_row.pack_start(&gtk::Label::new(Some(":")), false, false, 0);
        al_row.pack_start(&al_min, false, false, 0);
        al_row.pack_start(&al_lbl, true, true, 0);
        al_row.pack_end(&b_add_alarm, false, false, 0);
        c_add.widget.pack_start(&al_row, false, false, 0);
        al_vb.pack_start(&c_add.widget, false, false, 0);

        let c_ls = MuaGlassCard::new(6);
        c_ls.widget.pack_start(&mua_section_header("Active Alarms", None), false, false, 0);
        let alarms_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        c_ls.widget.pack_start(&alarms_box, false, false, 0);
        al_vb.pack_start(&c_ls.widget, true, true, 0);
        stack.add_named(&al_vb, "alarms");

        // --- Page 3: Stopwatch ---
        let sw_vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
        sw_vb.set_border_width(18);
        let sw_card = MuaGlassCard::new(12);
        let sw_lbl = gtk::Label::new(None);
        sw_lbl.set_markup("<span size='38000' font_family='Ubuntu Mono'>00:00.00</span>");
        sw_card.widget.pack_start(&sw_lbl, false, false, 8);

        let sw_br = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        sw_br.set_halign(gtk::Align::Center);
        let btn_sw_go = gtk::Button::with_label("Start");
        btn_sw_go.style_context().add_class("mua-btn");
        btn_sw_go.style_context().add_class("mua-btn-accent");
        let b_lap = gtk::Button::with_label("Lap");
        b_lap.style_context().add_class("mua-btn");
        let b_sw_rst = gtk::Button::with_label("Reset");
        b_sw_rst.style_context().add_class("mua-btn");
        sw_br.pack_start(&btn_sw_go, false, false, 0);
        sw_br.pack_start(&b_lap, false, false, 0);
        sw_br.pack_start(&b_sw_rst, false, false, 0);
        sw_card.widget.pack_start(&sw_br, false, false, 0);
        sw_vb.pack_start(&sw_card.widget, false, false, 0);

        let sw_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        let lap_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        sw_sc.add(&lap_box);
        sw_vb.pack_start(&sw_sc, true, true, 0);
        stack.add_named(&sw_vb, "stopwatch");

        // --- Page 4: Timer ---
        let tm_vb = gtk::Box::new(gtk::Orientation::Vertical, 12);
        tm_vb.set_border_width(18);
        let tm_card = MuaGlassCard::new(12);
        let tm_ring = TimerRing::new(win.chameleon.clone());
        tm_ring.area.set_halign(gtk::Align::Center);
        tm_card.widget.pack_start(&tm_ring.area, false, false, 4);

        let presets = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        presets.set_halign(gtk::Align::Center);
        let mut preset_btns = Vec::new();
        for &(lbl, sec) in &[("1m", 60.0), ("5m", 300.0), ("10m", 600.0), ("15m", 900.0), ("25m", 1500.0)] {
            let b = gtk::Button::with_label(lbl);
            b.style_context().add_class("mua-btn");
            presets.pack_start(&b, false, false, 0);
            preset_btns.push((b, sec));
        }
        tm_card.widget.pack_start(&presets, false, false, 0);

        let tm_br = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        tm_br.set_halign(gtk::Align::Center);
        let btn_tm_go = gtk::Button::with_label("Start Timer");
        btn_tm_go.style_context().add_class("mua-btn");
        btn_tm_go.style_context().add_class("mua-btn-accent");
        let b_tm_rst = gtk::Button::with_label("Reset");
        b_tm_rst.style_context().add_class("mua-btn");
        tm_br.pack_start(&btn_tm_go, false, false, 0);
        tm_br.pack_start(&b_tm_rst, false, false, 0);
        tm_card.widget.pack_start(&tm_br, false, false, 0);
        tm_vb.pack_start(&tm_card.widget, false, false, 0);
        stack.add_named(&tm_vb, "timer");

        let state = Rc::new(ClockState {
            win: win.clone(),
            cfg: RefCell::new(ClockConfig::load()),
            fired_min: RefCell::new(String::new()),
            analog,
            local_time_lbl,
            local_date_lbl,
            city_combo,
            world_box,
            world_labels: RefCell::new(Vec::new()),
            al_hr,
            al_min,
            al_lbl,
            alarms_box,
            sw_lbl,
            btn_sw_go: btn_sw_go.clone(),
            lap_box,
            sw_running: Cell::new(false),
            sw_elapsed: Cell::new(0.0),
            sw_start: RefCell::new(Instant::now()),
            sw_laps: RefCell::new(Vec::new()),
            tm_ring,
            btn_tm_go: btn_tm_go.clone(),
            tm_running: Cell::new(false),
            tm_total: Cell::new(300.0),
            tm_rem: Cell::new(300.0),
            tm_last: RefCell::new(Instant::now()),
        });

        // Wire controls
        {
            let st = state.clone();
            b_add_city.connect_clicked(move |_| st.add_city());
        }
        {
            let st = state.clone();
            b_add_alarm.connect_clicked(move |_| st.add_alarm());
        }
        {
            let st = state.clone();
            btn_sw_go.connect_clicked(move |_| st.sw_toggle());
        }
        {
            let st = state.clone();
            b_lap.connect_clicked(move |_| st.sw_lap());
        }
        {
            let st = state.clone();
            b_sw_rst.connect_clicked(move |_| st.sw_reset());
        }
        for (btn, sec) in preset_btns {
            let st = state.clone();
            btn.connect_clicked(move |_| st.set_timer(sec));
        }
        {
            let st = state.clone();
            btn_tm_go.connect_clicked(move |_| st.tm_toggle());
        }
        {
            let st = state.clone();
            b_tm_rst.connect_clicked(move |_| st.set_timer(st.tm_total.get()));
        }

        // Bottom Lens Bar
        let st_stack = stack.clone();
        let lens_bar = MuaLensBar::new(
            &[
                ("world", "World", "preferences-system-time-symbolic"),
                ("alarms", "Alarms", "alarm-symbolic"),
                ("stopwatch", "Stopwatch", "media-playback-start-symbolic"),
                ("timer", "Timer", "appointment-soon-symbolic"),
            ],
            move |lid| st_stack.set_visible_child_name(lid),
        );
        win.set_lens_bar(&lens_bar);
        lens_bar.select("world");

        // Unity Global Menu & Alt HUD
        {
            let lb1 = lens_bar.clone();
            let lb2 = lens_bar.clone();
            let lb3 = lens_bar.clone();
            let lb4 = lens_bar.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Clock",
                vec![
                    MuaMenuItem::action("_World Clock", "world", Some("<Control>1"), move || lb1.select("world")),
                    MuaMenuItem::action("_Alarms", "alarms", Some("<Control>2"), move || lb2.select("alarms")),
                    MuaMenuItem::action("_Stopwatch", "stopwatch", Some("<Control>3"), move || lb3.select("stopwatch")),
                    MuaMenuItem::action("_Timer", "timer", Some("<Control>4"), move || lb4.select("timer")),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );
            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Clock", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Clock 7.8.1 (Rust MUA)",
                        "Native Rust Modern Unity App World Clock, Alarms, Stopwatch & Timer with live GPU Chameleon glass.",
                    );
                })],
            );
        }

        state.rebuild_world_rows();
        state.rebuild_alarms();
        state.set_timer(300.0);
        state.tick();

        {
            let st_weak = Rc::downgrade(&state);
            glib::timeout_add_local(Duration::from_millis(100), move || {
                if let Some(s) = st_weak.upgrade() {
                    s.tick();
                    glib::ControlFlow::Continue
                } else {
                    glib::ControlFlow::Break
                }
            });
        }

        win.show_all();
    })
}
