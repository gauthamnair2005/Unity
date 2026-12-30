//! Notes (`unity-notes`) — Native Rust Modern Unity App (MUA)
//! Full notes app with sidebar list, live search, add/rename/delete, Markdown/plain editor,
//! atomic JSON persistence (`config_dir("notes")/notes.json`), copy & export, and Global Menu.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Clone)]
struct NoteItem {
    id: u64,
    title: String,
    body: String,
    updated: String,
}

fn notes_path() -> PathBuf {
    config_dir("notes").join("notes.json")
}

fn now_stamp() -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|dt| dt.format("%Y-%m-%d %H:%M").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "Now".to_string())
}

fn load_notes() -> Vec<NoteItem> {
    let Some(val) = read_json(&notes_path()) else {
        return vec![NoteItem {
            id: 1,
            title: "Welcome to Unity Notes".to_string(),
            body: "# Welcome to Unity Notes\n\nStart writing in Markdown or plain text.\n\n- Notes save automatically to JSON\n- Use the search bar to filter instantly\n- Export any note to `.md` or `.txt` from the Notes menu\n".to_string(),
            updated: now_stamp(),
        }];
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .enumerate()
        .filter_map(|(i, v)| {
            Some(NoteItem {
                id: v.get("id").and_then(|x| x.as_u64()).unwrap_or((i + 1) as u64),
                title: v
                    .get("title")
                    .and_then(|x| x.as_str())
                    .unwrap_or("Untitled")
                    .to_string(),
                body: v
                    .get("body")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
                updated: v
                    .get("updated")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect()
}

fn save_notes(notes: &[NoteItem]) {
    let arr: Vec<serde_json::Value> = notes
        .iter()
        .map(|n| {
            serde_json::json!({
                "id": n.id,
                "title": n.title,
                "body": n.body,
                "updated": n.updated,
            })
        })
        .collect();
    let _ = write_json(&notes_path(), &serde_json::Value::Array(arr));
}

struct NotesState {
    win: Rc<MuaWindow>,
    notes: RefCell<Vec<NoteItem>>,
    selected_id: Cell<Option<u64>>,
    filter: RefCell<String>,
    loading_ui: Cell<bool>,

    listbox: gtk::ListBox,
    visible_ids: RefCell<Vec<u64>>,
    title_entry: gtk::Entry,
    text_view: gtk::TextView,
    stats_lbl: gtk::Label,
}

impl NotesState {
    fn next_id(&self) -> u64 {
        self.notes
            .borrow()
            .iter()
            .map(|n| n.id)
            .max()
            .unwrap_or(0)
            + 1
    }

    fn rebuild_sidebar(self: &Rc<Self>) {
        for ch in self.listbox.children() {
            self.listbox.remove(&ch);
        }
        let q = self.filter.borrow().trim().to_lowercase();
        let notes = self.notes.borrow().clone();
        let sel_id = self.selected_id.get();

        let mut vis = Vec::new();
        let mut sel_idx: Option<i32> = None;

        for n in &notes {
            if !q.is_empty()
                && !n.title.to_lowercase().contains(&q)
                && !n.body.to_lowercase().contains(&q)
            {
                continue;
            }
            let idx = vis.len() as i32;
            vis.push(n.id);
            if sel_id == Some(n.id) {
                sel_idx = Some(idx);
            }

            let row = gtk::ListBoxRow::new();
            let ev = gtk::EventBox::new();
            ev.set_visible_window(false);
            let vb = gtk::Box::new(gtk::Orientation::Vertical, 2);
            vb.set_border_width(6);

            let t = gtk::Label::new(None);
            t.set_xalign(0.0);
            t.set_ellipsize(pango::EllipsizeMode::End);
            let display_title = if n.title.trim().is_empty() {
                "Untitled Note"
            } else {
                n.title.trim()
            };
            t.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(display_title)));

            let snippet = n
                .body
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("Empty note")
                .trim();
            let sub = gtk::Label::new(None);
            sub.set_xalign(0.0);
            sub.set_ellipsize(pango::EllipsizeMode::End);
            sub.style_context().add_class("mua-dim");
            sub.set_markup(&format!(
                "<small>{}  •  {}</small>",
                glib::markup_escape_text(&n.updated),
                glib::markup_escape_text(snippet)
            ));

            vb.pack_start(&t, false, false, 0);
            vb.pack_start(&sub, false, false, 0);
            ev.add(&vb);
            row.add(&ev);

            // Right-click context menu on sidebar note
            {
                let st = self.clone();
                let nid = n.id;
                ev.connect_button_press_event(move |_, e| {
                    if e.button() == 3 {
                        st.select_note(nid);
                        let st_dup = st.clone();
                        let st_cp = st.clone();
                        let st_del = st.clone();
                        let menu = build_context_menu(vec![
                            Some(("Duplicate Note".into(), Box::new(move || st_dup.duplicate_current()))),
                            Some(("Copy Content".into(), Box::new(move || st_cp.copy_current()))),
                            None,
                            Some(("Delete Note".into(), Box::new(move || st_del.delete_current()))),
                        ]);
                        menu.popup_at_pointer(Some(e));
                        return glib::Propagation::Stop;
                    }
                    glib::Propagation::Proceed
                });
            }

            self.listbox.add(&row);
        }

        *self.visible_ids.borrow_mut() = vis;
        self.listbox.show_all();

        if let Some(i) = sel_idx {
            if let Some(r) = self.listbox.row_at_index(i) {
                self.listbox.select_row(Some(&r));
            }
        }
    }

    fn select_note(&self, id: u64) {
        self.selected_id.set(Some(id));
        let note = self.notes.borrow().iter().find(|n| n.id == id).cloned();
        self.loading_ui.set(true);
        if let Some(n) = note {
            self.title_entry.set_sensitive(true);
            self.text_view.set_sensitive(true);
            self.title_entry.set_text(&n.title);
            if let Some(buf) = self.text_view.buffer() {
                buf.set_text(&n.body);
            }
            self.update_stats(&n.body, &n.updated);
        } else {
            self.title_entry.set_text("");
            self.title_entry.set_sensitive(false);
            self.text_view.set_sensitive(false);
            if let Some(buf) = self.text_view.buffer() {
                buf.set_text("");
            }
            self.stats_lbl.set_text("No note selected");
        }
        self.loading_ui.set(false);
    }

    fn update_stats(&self, body: &str, updated: &str) {
        let words = body.split_whitespace().count();
        let chars = body.chars().count();
        let lines = body.lines().count().max(1);
        self.stats_lbl.set_text(&format!(
            "{words} words  •  {chars} chars  •  {lines} lines  •  Saved {updated}"
        ));
    }

    fn save_current_edits(self: &Rc<Self>, refresh_list: bool) {
        if self.loading_ui.get() {
            return;
        }
        let Some(id) = self.selected_id.get() else {
            return;
        };
        let title = self.title_entry.text().to_string();
        let body = self
            .text_view
            .buffer()
            .and_then(|b| b.text(&b.start_iter(), &b.end_iter(), false))
            .map(|s| s.to_string())
            .unwrap_or_default();
        let stamp = now_stamp();
        {
            let mut notes = self.notes.borrow_mut();
            if let Some(n) = notes.iter_mut().find(|x| x.id == id) {
                n.title = title;
                n.body = body.clone();
                n.updated = stamp.clone();
            }
            save_notes(&notes);
        }
        self.update_stats(&body, &stamp);
        if refresh_list {
            self.rebuild_sidebar();
        }
    }

    fn new_note(self: &Rc<Self>) {
        let id = self.next_id();
        let item = NoteItem {
            id,
            title: "Untitled Note".to_string(),
            body: String::new(),
            updated: now_stamp(),
        };
        {
            let mut notes = self.notes.borrow_mut();
            notes.insert(0, item);
            save_notes(&notes);
        }
        self.select_note(id);
        self.rebuild_sidebar();
        self.title_entry.grab_focus();
        self.title_entry.select_region(0, -1);
    }

    fn duplicate_current(self: &Rc<Self>) {
        let Some(cur_id) = self.selected_id.get() else {
            return;
        };
        let Some(orig) = self.notes.borrow().iter().find(|n| n.id == cur_id).cloned() else {
            return;
        };
        let id = self.next_id();
        let copy = NoteItem {
            id,
            title: format!("{} (Copy)", orig.title),
            body: orig.body,
            updated: now_stamp(),
        };
        {
            let mut notes = self.notes.borrow_mut();
            notes.insert(0, copy);
            save_notes(&notes);
        }
        self.select_note(id);
        self.rebuild_sidebar();
        self.win.show_toast("Note duplicated", 1800);
    }

    fn delete_current(self: &Rc<Self>) {
        let Some(cur_id) = self.selected_id.get() else {
            return;
        };
        let next_sel = {
            let mut notes = self.notes.borrow_mut();
            notes.retain(|n| n.id != cur_id);
            save_notes(&notes);
            notes.first().map(|n| n.id)
        };
        if let Some(nid) = next_sel {
            self.select_note(nid);
        } else {
            self.selected_id.set(None);
            self.select_note(0);
        }
        self.rebuild_sidebar();
        self.win.show_toast("Note deleted", 1800);
    }

    fn copy_current(&self) {
        let body = self
            .text_view
            .buffer()
            .and_then(|b| b.text(&b.start_iter(), &b.end_iter(), false))
            .map(|s| s.to_string())
            .unwrap_or_default();
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        cb.set_text(&body);
        self.win.show_toast("Note copied to clipboard", 1800);
    }

    fn export_current(&self) {
        let title = self.title_entry.text().trim().to_string();
        let body = self
            .text_view
            .buffer()
            .and_then(|b| b.text(&b.start_iter(), &b.end_iter(), false))
            .map(|s| s.to_string())
            .unwrap_or_default();
        let safe_name: String = if title.is_empty() {
            "note.md".to_string()
        } else {
            let clean: String = title
                .chars()
                .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
                .collect();
            format!("{clean}.md")
        };

        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Export Note"),
            Some(&self.win.window),
            gtk::FileChooserAction::Save,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Export", gtk::ResponseType::Accept),
            ],
        );
        dlg.set_do_overwrite_confirmation(true);
        dlg.set_current_name(&safe_name);
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(path) = dlg.filename() {
                match std::fs::write(&path, format!("# {title}\n\n{body}")) {
                    Ok(_) => self
                        .win
                        .show_toast(&format!("Exported to {}", path.display()), 2500),
                    Err(e) => self.win.show_toast(&format!("Export failed: {e}"), 3000),
                }
            }
        }
        dlg.close();
    }

    fn insert_snippet(&self, prefix: &str, suffix: &str) {
        let Some(buf) = self.text_view.buffer() else {
            return;
        };
        if let Some((mut start, mut end)) = buf.selection_bounds() {
            let sel = buf.text(&start, &end, false).map(|s| s.to_string()).unwrap_or_default();
            buf.delete(&mut start, &mut end);
            buf.insert(&mut start, &format!("{prefix}{sel}{suffix}"));
        } else {
            buf.insert_at_cursor(&format!("{prefix}{suffix}"));
        }
        self.text_view.grab_focus();
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Notes");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Notes", 880, 580, 10.0));
        win.set_icon_name("unity-notes");

        // Header quick actions
        let b_new_hdr = gtk::Button::with_label("+ New Note");
        b_new_hdr.style_context().add_class("mua-btn");
        b_new_hdr.style_context().add_class("mua-btn-accent");
        win.header_right.pack_end(&b_new_hdr, false, false, 0);

        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        paned.set_position(255);
        paned.set_border_width(12);
        win.content_area.pack_start(&paned, true, true, 0);

        // Left Sidebar
        let side_card = MuaGlassCard::new(8);
        side_card.widget.set_size_request(220, -1);
        let search_holder = gtk::Box::new(gtk::Orientation::Vertical, 0);
        side_card.widget.pack_start(&search_holder, false, false, 0);

        let list_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        list_sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let listbox = gtk::ListBox::new();
        listbox.set_selection_mode(gtk::SelectionMode::Single);
        list_sw.add(&listbox);
        side_card.widget.pack_start(&list_sw, true, true, 0);
        paned.pack1(&side_card.widget, false, false);

        // Right Editor
        let ed_card = MuaGlassCard::new(8);
        let title_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let title_entry = gtk::Entry::new();
        title_entry.set_placeholder_text(Some("Note Title…"));
        let b_copy = gtk::Button::with_label("Copy");
        b_copy.style_context().add_class("mua-btn");
        let b_export = gtk::Button::with_label("Export");
        b_export.style_context().add_class("mua-btn");
        let b_delete = gtk::Button::with_label("Delete");
        b_delete.style_context().add_class("mua-btn");
        title_row.pack_start(&title_entry, true, true, 0);
        title_row.pack_start(&b_copy, false, false, 0);
        title_row.pack_start(&b_export, false, false, 0);
        title_row.pack_start(&b_delete, false, false, 0);
        ed_card.widget.pack_start(&title_row, false, false, 0);

        // Markdown formatting bar
        let fmt_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let fmt_items: &[(&str, &str, &str)] = &[
            ("B", "**", "**"),
            ("I", "_", "_"),
            ("H1", "# ", ""),
            ("• List", "\n- ", ""),
            ("☐ Task", "\n- [ ] ", ""),
            ("</>", "`", "`"),
        ];
        let mut fmt_btns = Vec::new();
        for &(lbl, pre, suf) in fmt_items {
            let b = gtk::Button::with_label(lbl);
            b.style_context().add_class("mua-btn");
            fmt_row.pack_start(&b, false, false, 0);
            fmt_btns.push((b, pre, suf));
        }
        ed_card.widget.pack_start(&fmt_row, false, false, 0);

        let ed_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        ed_sw.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        let text_view = gtk::TextView::new();
        text_view.set_wrap_mode(gtk::WrapMode::WordChar);
        text_view.set_left_margin(10);
        text_view.set_right_margin(10);
        text_view.set_top_margin(8);
        text_view.set_bottom_margin(8);
        text_view.set_monospace(false);
        ed_sw.add(&text_view);
        ed_card.widget.pack_start(&ed_sw, true, true, 0);

        let stats_lbl = gtk::Label::new(Some("Ready"));
        stats_lbl.set_xalign(0.0);
        stats_lbl.style_context().add_class("mua-dim");
        ed_card.widget.pack_start(&stats_lbl, false, false, 0);
        paned.pack2(&ed_card.widget, true, false);

        let initial_notes = load_notes();
        let first_id = initial_notes.first().map(|n| n.id);

        let state = Rc::new(NotesState {
            win: win.clone(),
            notes: RefCell::new(initial_notes),
            selected_id: Cell::new(first_id),
            filter: RefCell::new(String::new()),
            loading_ui: Cell::new(false),
            listbox: listbox.clone(),
            visible_ids: RefCell::new(Vec::new()),
            title_entry: title_entry.clone(),
            text_view: text_view.clone(),
            stats_lbl,
        });

        // Search bar
        {
            let st = state.clone();
            let sb = mua_search_bar("Search notes…", move |q| {
                *st.filter.borrow_mut() = q;
                st.rebuild_sidebar();
            });
            search_holder.pack_start(&sb, false, false, 0);
        }

        // Wire signals
        {
            let st = state.clone();
            listbox.connect_row_selected(move |_, row| {
                if let Some(r) = row {
                    let idx = r.index();
                    if idx >= 0 {
                        let id = st.visible_ids.borrow().get(idx as usize).copied();
                        if let Some(nid) = id {
                            if st.selected_id.get() != Some(nid) {
                                st.select_note(nid);
                            }
                        }
                    }
                }
            });
        }
        {
            let st = state.clone();
            title_entry.connect_changed(move |_| st.save_current_edits(true));
        }
        if let Some(buf) = text_view.buffer() {
            let st = state.clone();
            buf.connect_changed(move |_| st.save_current_edits(false));
        }
        {
            let st = state.clone();
            b_new_hdr.connect_clicked(move |_| st.new_note());
        }
        {
            let st = state.clone();
            b_copy.connect_clicked(move |_| st.copy_current());
        }
        {
            let st = state.clone();
            b_export.connect_clicked(move |_| st.export_current());
        }
        {
            let st = state.clone();
            b_delete.connect_clicked(move |_| st.delete_current());
        }
        for (b, pre, suf) in fmt_btns {
            let st = state.clone();
            b.connect_clicked(move |_| st.insert_snippet(pre, suf));
        }

        // Global Menu
        {
            let st_new = state.clone();
            let st_ren = state.clone();
            let st_exp = state.clone();
            let st_del = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Notes",
                vec![
                    MuaMenuItem::action("_New Note", "new-note", Some("<Control>n"), move || st_new.new_note()),
                    MuaMenuItem::action("_Rename Note", "rename-note", Some("F2"), move || {
                        st_ren.title_entry.grab_focus();
                        st_ren.title_entry.select_region(0, -1);
                    }),
                    MuaMenuItem::action("_Export Note…", "export-note", Some("<Control>e"), move || st_exp.export_current()),
                    MuaMenuItem::action("_Delete Note", "delete-note", None, move || st_del.delete_current()),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );

            let st_cp = state.clone();
            let st_ts = state.clone();
            let st_ck = state.clone();
            win.add_menu(
                gtk_app,
                "_Edit",
                vec![
                    MuaMenuItem::action("_Copy Content", "copy-note", Some("<Control><Shift>c"), move || st_cp.copy_current()),
                    MuaMenuItem::action("Insert _Timestamp", "insert-ts", Some("<Control>t"), move || {
                        let ts = now_stamp();
                        st_ts.insert_snippet(&ts, "");
                    }),
                    MuaMenuItem::action("Insert _Checklist Item", "insert-chk", None, move || {
                        st_ck.insert_snippet("\n- [ ] ", "");
                    }),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Notes", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Notes 7.8.1 (Rust MUA)",
                        "Fast Markdown & plain-text notes with live search, JSON persistence, and Chameleon glass.",
                    );
                })],
            );
        }

        state.rebuild_sidebar();
        if let Some(id) = first_id {
            state.select_note(id);
        }
        win.show_all();
    })
}
