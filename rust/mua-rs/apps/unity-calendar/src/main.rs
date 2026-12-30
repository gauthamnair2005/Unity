//! Calendar (`unity-calendar`) — Native Rust Modern Unity App (MUA)
//! Interactive monthly grid with Chameleon accent Today highlight, Events Agenda pane,
//! Add/Edit/Delete events persisted in `config_dir("calendar")/events.json`, and Global Menu.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm: 0 = Sunday .. 6 = Saturday
fn weekday_of(y: i32, m: u32, d: u32) -> u32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    let w = (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d as i32).rem_euclid(7);
    w as u32
}

fn today_ymd() -> (i32, u32, u32) {
    glib::DateTime::now_local()
        .map(|dt| (dt.year(), dt.month() as u32, dt.day_of_month() as u32))
        .unwrap_or((2026, 1, 1))
}

fn fmt_date(y: i32, m: u32, d: u32) -> String {
    format!("{y:04}-{m:02}-{d:02}")
}

#[derive(Clone)]
struct CalEvent {
    id: u64,
    date: String, // YYYY-MM-DD
    title: String,
    time: String,
    location: String,
    notes: String,
}

fn events_path() -> PathBuf {
    config_dir("calendar").join("events.json")
}

fn load_events() -> Vec<CalEvent> {
    let Some(val) = read_json(&events_path()) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .enumerate()
        .filter_map(|(i, v)| {
            Some(CalEvent {
                id: v.get("id").and_then(|x| x.as_u64()).unwrap_or((i + 1) as u64),
                date: v.get("date")?.as_str()?.to_string(),
                title: v.get("title")?.as_str()?.to_string(),
                time: v
                    .get("time")
                    .and_then(|x| x.as_str())
                    .unwrap_or("09:00")
                    .to_string(),
                location: v
                    .get("location")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                notes: v
                    .get("notes")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect()
}

fn save_events(events: &[CalEvent]) {
    let arr: Vec<serde_json::Value> = events
        .iter()
        .map(|e| {
            serde_json::json!({
                "id": e.id,
                "date": e.date,
                "title": e.title,
                "time": e.time,
                "location": e.location,
                "notes": e.notes,
            })
        })
        .collect();
    let _ = write_json(&events_path(), &serde_json::Value::Array(arr));
}

struct CalendarState {
    win: Rc<MuaWindow>,
    month_lbl: gtk::Label,
    grid: gtk::Grid,
    agenda_date_lbl: gtk::Label,
    agenda_list: gtk::Box,
    upcoming_list: gtk::Box,

    view_year: Cell<i32>,
    view_month: Cell<u32>,
    selected_date: RefCell<String>,
    events: RefCell<Vec<CalEvent>>,
}

impl CalendarState {
    fn next_id(&self) -> u64 {
        self.events
            .borrow()
            .iter()
            .map(|e| e.id)
            .max()
            .unwrap_or(0)
            + 1
    }

    fn persist(&self) {
        save_events(&self.events.borrow());
    }

    fn step_month(self: &Rc<Self>, delta: i32) {
        let mut y = self.view_year.get();
        let mut m = self.view_month.get() as i32 + delta;
        while m < 1 {
            m += 12;
            y -= 1;
        }
        while m > 12 {
            m -= 12;
            y += 1;
        }
        self.view_year.set(y);
        self.view_month.set(m as u32);
        self.rebuild_grid();
    }

    fn go_today(self: &Rc<Self>) {
        let (y, m, d) = today_ymd();
        self.view_year.set(y);
        self.view_month.set(m);
        *self.selected_date.borrow_mut() = fmt_date(y, m, d);
        self.rebuild_grid();
        self.rebuild_agenda();
    }

    fn rebuild_grid(self: &Rc<Self>) {
        for ch in self.grid.children() {
            self.grid.remove(&ch);
        }
        let y = self.view_year.get();
        let m = self.view_month.get();
        let (ty, tm, td) = today_ymd();
        let today_str = fmt_date(ty, tm, td);
        let sel_str = self.selected_date.borrow().clone();

        self.month_lbl.set_markup(&format!(
            "<span size='x-large' weight='light'>{} {y}</span>",
            MONTHS[(m - 1) as usize]
        ));

        for (col, wd) in WEEKDAYS.iter().enumerate() {
            let lbl = gtk::Label::new(Some(wd));
            lbl.style_context().add_class("mua-dim");
            lbl.set_margin_bottom(4);
            self.grid.attach(&lbl, col as i32, 0, 1, 1);
        }

        let first_wd = weekday_of(y, m, 1);
        let total_days = days_in_month(y, m);
        let events = self.events.borrow().clone();

        for d in 1..=total_days {
            let slot = first_wd + (d - 1);
            let col = (slot % 7) as i32;
            let row = (slot / 7) as i32 + 1;
            let d_str = fmt_date(y, m, d);
            let count = events.iter().filter(|e| e.date == d_str).count();

            let btn = gtk::Button::new();
            btn.style_context().add_class("mua-btn");
            if d_str == today_str {
                btn.style_context().add_class("mua-btn-accent");
            }
            btn.set_hexpand(true);
            btn.set_vexpand(true);

            let vb = gtk::Box::new(gtk::Orientation::Vertical, 2);
            vb.set_halign(gtk::Align::Center);
            vb.set_valign(gtk::Align::Center);

            let num_lbl = gtk::Label::new(None);
            if d_str == sel_str {
                num_lbl.set_markup(&format!("<b><u>{d}</u></b>"));
            } else {
                num_lbl.set_markup(&format!("<b>{d}</b>"));
            }
            vb.pack_start(&num_lbl, false, false, 0);

            if count > 0 {
                let dots = "•".repeat(count.min(4));
                let dl = gtk::Label::new(None);
                dl.set_markup(&format!("<small>{dots}</small>"));
                vb.pack_start(&dl, false, false, 0);
            }
            btn.add(&vb);

            let st = self.clone();
            let ds = d_str.clone();
            btn.connect_clicked(move |_| {
                *st.selected_date.borrow_mut() = ds.clone();
                st.rebuild_grid();
                st.rebuild_agenda();
            });
            self.grid.attach(&btn, col, row, 1, 1);
        }
        self.grid.show_all();
    }

    fn rebuild_agenda(self: &Rc<Self>) {
        for ch in self.agenda_list.children() {
            self.agenda_list.remove(&ch);
        }
        let sel = self.selected_date.borrow().clone();
        self.agenda_date_lbl.set_markup(&format!(
            "<b>Events for {}</b>",
            glib::markup_escape_text(&sel)
        ));

        let mut day_events: Vec<CalEvent> = self
            .events
            .borrow()
            .iter()
            .filter(|e| e.date == sel)
            .cloned()
            .collect();
        day_events.sort_by(|a, b| a.time.cmp(&b.time));

        if day_events.is_empty() {
            let l = gtk::Label::new(Some("No events scheduled for this day."));
            l.style_context().add_class("mua-dim");
            l.set_xalign(0.0);
            self.agenda_list.pack_start(&l, false, false, 8);
        } else {
            for ev in day_events {
                self.agenda_list
                    .pack_start(&self.build_event_card(&ev, false), false, false, 4);
            }
        }
        self.agenda_list.show_all();
        self.rebuild_upcoming();
    }

    fn rebuild_upcoming(self: &Rc<Self>) {
        for ch in self.upcoming_list.children() {
            self.upcoming_list.remove(&ch);
        }
        let mut all = self.events.borrow().clone();
        all.sort_by(|a, b| a.date.cmp(&b.date).then(a.time.cmp(&b.time)));
        if all.is_empty() {
            let l = gtk::Label::new(Some("No events yet. Click + New Event to add one."));
            l.style_context().add_class("mua-dim");
            l.set_xalign(0.0);
            self.upcoming_list.pack_start(&l, false, false, 8);
        } else {
            for ev in all {
                self.upcoming_list
                    .pack_start(&self.build_event_card(&ev, true), false, false, 4);
            }
        }
        self.upcoming_list.show_all();
    }

    fn build_event_card(self: &Rc<Self>, ev: &CalEvent, show_date: bool) -> gtk::Box {
        let card = MuaGlassCard::new(4);
        let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let prefix = if show_date {
            format!("{}  {} — ", ev.date, ev.time)
        } else {
            format!("{} — ", ev.time)
        };
        let t = gtk::Label::new(None);
        t.set_xalign(0.0);
        t.set_line_wrap(true);
        t.set_markup(&format!(
            "<b>{}{}</b>",
            glib::markup_escape_text(&prefix),
            glib::markup_escape_text(&ev.title)
        ));
        top.pack_start(&t, true, true, 0);

        let b_edit = gtk::Button::with_label("Edit");
        b_edit.style_context().add_class("mua-btn");
        let b_del = gtk::Button::with_label("×");
        b_del.style_context().add_class("mua-icon-btn");
        top.pack_end(&b_del, false, false, 0);
        top.pack_end(&b_edit, false, false, 0);
        card.widget.pack_start(&top, false, false, 0);

        if !ev.location.trim().is_empty() {
            let loc = gtk::Label::new(Some(&format!("📍 {}", ev.location)));
            loc.set_xalign(0.0);
            loc.style_context().add_class("mua-dim");
            card.widget.pack_start(&loc, false, false, 0);
        }
        if !ev.notes.trim().is_empty() {
            let notes = gtk::Label::new(Some(&ev.notes));
            notes.set_xalign(0.0);
            notes.set_line_wrap(true);
            notes.style_context().add_class("mua-dim");
            card.widget.pack_start(&notes, false, false, 0);
        }

        let id = ev.id;
        {
            let st = self.clone();
            let ev_c = ev.clone();
            b_edit.connect_clicked(move |_| st.open_event_dialog(Some(ev_c.clone())));
        }
        {
            let st = self.clone();
            b_del.connect_clicked(move |_| {
                st.events.borrow_mut().retain(|x| x.id != id);
                st.persist();
                st.rebuild_grid();
                st.rebuild_agenda();
                st.win.show_toast("Event deleted", 2000);
            });
        }
        card.widget
    }

    fn open_event_dialog(self: &Rc<Self>, editing: Option<CalEvent>) {
        let title_str = if editing.is_some() {
            "Edit Event"
        } else {
            "New Event"
        };
        let dlg = gtk::Dialog::with_buttons(
            Some(title_str),
            Some(&self.win.window),
            gtk::DialogFlags::MODAL,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Save", gtk::ResponseType::Accept),
            ],
        );
        dlg.set_default_size(400, 320);

        let ca = dlg.content_area();
        ca.set_spacing(8);
        ca.set_border_width(14);

        let e_date = gtk::Entry::new();
        e_date.set_placeholder_text(Some("YYYY-MM-DD"));
        e_date.set_text(
            editing
                .as_ref()
                .map(|e| e.date.as_str())
                .unwrap_or(&self.selected_date.borrow()),
        );

        let e_title = gtk::Entry::new();
        e_title.set_placeholder_text(Some("Event title"));
        if let Some(ref e) = editing {
            e_title.set_text(&e.title);
        }

        let e_time = gtk::Entry::new();
        e_time.set_placeholder_text(Some("HH:MM (e.g. 14:30)"));
        e_time.set_text(
            editing
                .as_ref()
                .map(|e| e.time.as_str())
                .unwrap_or("09:00"),
        );

        let e_loc = gtk::Entry::new();
        e_loc.set_placeholder_text(Some("Location (optional)"));
        if let Some(ref e) = editing {
            e_loc.set_text(&e.location);
        }

        let e_notes = gtk::TextView::new();
        e_notes.set_wrap_mode(gtk::WrapMode::WordChar);
        if let Some(ref e) = editing {
            if let Some(buf) = e_notes.buffer() {
                buf.set_text(&e.notes);
            }
        }
        let notes_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        notes_sw.set_min_content_height(80);
        notes_sw.add(&e_notes);

        let add_row = |lbl: &str, w: &gtk::Entry| {
            let l = gtk::Label::new(Some(lbl));
            l.set_xalign(0.0);
            ca.pack_start(&l, false, false, 0);
            ca.pack_start(w, false, false, 0);
        };
        add_row("Date (YYYY-MM-DD):", &e_date);
        add_row("Title:", &e_title);
        add_row("Time:", &e_time);
        add_row("Location:", &e_loc);
        let nl = gtk::Label::new(Some("Notes:"));
        nl.set_xalign(0.0);
        ca.pack_start(&nl, false, false, 0);
        ca.pack_start(&notes_sw, true, true, 0);
        ca.show_all();

        if dlg.run() == gtk::ResponseType::Accept {
            let title = e_title.text().trim().to_string();
            if !title.is_empty() {
                let date = e_date.text().trim().to_string();
                let time = {
                    let t = e_time.text().trim().to_string();
                    if t.is_empty() {
                        "09:00".into()
                    } else {
                        t
                    }
                };
                let location = e_loc.text().trim().to_string();
                let notes = e_notes
                    .buffer()
                    .and_then(|b| b.text(&b.start_iter(), &b.end_iter(), true))
                    .map(|g| g.to_string())
                    .unwrap_or_default();

                if let Some(orig) = editing {
                    let mut list = self.events.borrow_mut();
                    if let Some(item) = list.iter_mut().find(|x| x.id == orig.id) {
                        item.date = date.clone();
                        item.title = title;
                        item.time = time;
                        item.location = location;
                        item.notes = notes;
                    }
                } else {
                    let id = self.next_id();
                    self.events.borrow_mut().push(CalEvent {
                        id,
                        date: date.clone(),
                        title,
                        time,
                        location,
                        notes,
                    });
                }
                *self.selected_date.borrow_mut() = date;
                self.persist();
                self.rebuild_grid();
                self.rebuild_agenda();
                self.win.show_toast("Event saved", 2000);
            }
        }
        dlg.close();
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Calendar");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Calendar", 1000, 640, 10.0));
        win.set_icon_name("unity-calendar");

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        win.content_area.pack_start(&stack, true, true, 0);

        // --- Page 1: Month + Right Agenda ---
        let month_root = gtk::Box::new(gtk::Orientation::Vertical, 10);
        month_root.set_border_width(14);

        let nav = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_prev = gtk::Button::with_label("◀ Prev");
        b_prev.style_context().add_class("mua-btn");
        let b_today = gtk::Button::with_label("Today");
        b_today.style_context().add_class("mua-btn");
        let b_next = gtk::Button::with_label("Next ▶");
        b_next.style_context().add_class("mua-btn");
        let month_lbl = gtk::Label::new(None);
        let b_new = gtk::Button::with_label("+ New Event");
        b_new.style_context().add_class("mua-btn");
        b_new.style_context().add_class("mua-btn-accent");

        nav.pack_start(&b_prev, false, false, 0);
        nav.pack_start(&b_today, false, false, 0);
        nav.pack_start(&b_next, false, false, 0);
        nav.pack_start(&month_lbl, true, true, 12);
        nav.pack_end(&b_new, false, false, 0);
        month_root.pack_start(&nav, false, false, 0);

        let split = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        let grid_card = MuaGlassCard::new(6);
        let grid = gtk::Grid::new();
        grid.set_row_spacing(6);
        grid.set_column_spacing(6);
        grid.set_column_homogeneous(true);
        grid.set_row_homogeneous(true);
        grid_card.widget.pack_start(&grid, true, true, 0);
        split.pack_start(&grid_card.widget, true, true, 0);

        let agenda_card = MuaGlassCard::new(8);
        agenda_card.widget.set_size_request(310, -1);
        let agenda_date_lbl = gtk::Label::new(None);
        agenda_date_lbl.set_xalign(0.0);
        agenda_card.widget.pack_start(&agenda_date_lbl, false, false, 0);
        let agenda_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        agenda_sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let agenda_list = gtk::Box::new(gtk::Orientation::Vertical, 6);
        agenda_sw.add(&agenda_list);
        agenda_card.widget.pack_start(&agenda_sw, true, true, 0);
        split.pack_end(&agenda_card.widget, false, true, 0);

        month_root.pack_start(&split, true, true, 0);
        stack.add_named(&month_root, "month");

        // --- Page 2: All / Upcoming Agenda ---
        let up_vb = gtk::Box::new(gtk::Orientation::Vertical, 10);
        up_vb.set_border_width(16);
        up_vb.pack_start(
            &mua_section_header("All Scheduled Events", Some("x-office-calendar-symbolic")),
            false,
            false,
            0,
        );
        let up_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        let upcoming_list = gtk::Box::new(gtk::Orientation::Vertical, 6);
        up_sw.add(&upcoming_list);
        up_vb.pack_start(&up_sw, true, true, 0);
        stack.add_named(&up_vb, "agenda");

        let st_stack = stack.clone();
        let lens_bar = MuaLensBar::new(
            &[
                ("month", "Month", "x-office-calendar-symbolic"),
                ("agenda", "Agenda", "view-list-symbolic"),
            ],
            move |lid| st_stack.set_visible_child_name(lid),
        );
        win.set_lens_bar(&lens_bar);
        lens_bar.select("month");

        let (ty, tm, td) = today_ymd();
        let state = Rc::new(CalendarState {
            win: win.clone(),
            month_lbl,
            grid,
            agenda_date_lbl,
            agenda_list,
            upcoming_list,
            view_year: Cell::new(ty),
            view_month: Cell::new(tm),
            selected_date: RefCell::new(fmt_date(ty, tm, td)),
            events: RefCell::new(load_events()),
        });

        {
            let st = state.clone();
            b_prev.connect_clicked(move |_| st.step_month(-1));
        }
        {
            let st = state.clone();
            b_next.connect_clicked(move |_| st.step_month(1));
        }
        {
            let st = state.clone();
            b_today.connect_clicked(move |_| st.go_today());
        }
        {
            let st = state.clone();
            b_new.connect_clicked(move |_| st.open_event_dialog(None));
        }

        // Global Menu (_Calendar, _View, _Help)
        {
            let s1 = state.clone();
            let s2 = state.clone();
            let s3 = state.clone();
            let s4 = state.clone();
            let wq = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Calendar",
                vec![
                    MuaMenuItem::action("_New Event…", "new-event", Some("<Control>n"), move || {
                        s1.open_event_dialog(None)
                    }),
                    MuaMenuItem::action("Go to _Today", "today", Some("<Control>t"), move || {
                        s2.go_today()
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Previous Month", "prev-month", None, move || {
                        s3.step_month(-1)
                    }),
                    MuaMenuItem::action("_Next Month", "next-month", None, move || {
                        s4.step_month(1)
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || wq.close()),
                ],
            );

            let lb1 = lens_bar.clone();
            let lb2 = lens_bar.clone();
            win.add_menu(
                gtk_app,
                "_View",
                vec![
                    MuaMenuItem::action("_Month View", "view-month", Some("<Control>1"), move || {
                        lb1.select("month")
                    }),
                    MuaMenuItem::action("_Agenda View", "view-agenda", Some("<Control>2"), move || {
                        lb2.select("agenda")
                    }),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Calendar", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Calendar 7.8 (Rust MUA)",
                        "Native Rust Modern Unity App Calendar with interactive monthly grid, Chameleon accent Today highlight, and JSON event persistence.",
                    );
                })],
            );
        }

        state.rebuild_grid();
        state.rebuild_agenda();
        win.show_all();
    })
}
