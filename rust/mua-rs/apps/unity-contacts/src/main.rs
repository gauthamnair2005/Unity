//! Contacts (`unity-contacts`) — Native Rust Modern Unity App (MUA)
//! Full contacts book with live search, add/edit/delete (Name, Email, Phone, Company, Notes),
//! quick mailto/copy/vCard export actions, JSON persistence, and Global Menu.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Clone)]
struct Contact {
    id: u64,
    name: String,
    email: String,
    phone: String,
    company: String,
    notes: String,
}

fn contacts_path() -> PathBuf {
    config_dir("contacts").join("contacts.json")
}

fn load_contacts() -> Vec<Contact> {
    let Some(val) = read_json(&contacts_path()) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    let mut list: Vec<Contact> = arr
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            Some(Contact {
                id: v.get("id").and_then(|x| x.as_u64()).unwrap_or((i + 1) as u64),
                name: v.get("name").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                email: v.get("email").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                phone: v.get("phone").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                company: v.get("company").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                notes: v.get("notes").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            })
        })
        .collect();
    list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    list
}

fn save_contacts(list: &[Contact]) {
    let arr: Vec<serde_json::Value> = list
        .iter()
        .map(|c| {
            serde_json::json!({
                "id": c.id,
                "name": c.name,
                "email": c.email,
                "phone": c.phone,
                "company": c.company,
                "notes": c.notes,
            })
        })
        .collect();
    let _ = write_json(&contacts_path(), &serde_json::Value::Array(arr));
}

fn initials_of(name: &str) -> String {
    let parts: Vec<&str> = name.split_whitespace().collect();
    match parts.as_slice() {
        [] => "?".to_string(),
        [a] => a.chars().next().unwrap_or('?').to_uppercase().to_string(),
        [a, b, ..] => format!(
            "{}{}",
            a.chars().next().unwrap_or('?').to_uppercase(),
            b.chars().next().unwrap_or('?').to_uppercase()
        ),
    }
}

fn build_avatar(initials: Rc<RefCell<String>>, chameleon: ChameleonEngine) -> gtk::DrawingArea {
    let area = gtk::DrawingArea::new();
    area.set_size_request(56, 56);
    area.connect_draw(move |w, cr| {
        let a = w.allocation();
        let cx = a.width() as f64 / 2.0;
        let cy = a.height() as f64 / 2.0;
        let r = cx.min(cy) - 2.0;
        if r <= 4.0 {
            return glib::Propagation::Proceed;
        }
        let (ar, ag, ab) = hex_to_rgb(&chameleon.accent_hex());
        cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
        cr.set_source_rgba(ar, ag, ab, 0.85);
        let _ = cr.fill();

        let txt = initials.borrow().clone();
        cr.select_font_face("Ubuntu", cairo::FontSlant::Normal, cairo::FontWeight::Bold);
        cr.set_font_size(20.0);
        if let Ok(ext) = cr.text_extents(&txt) {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.96);
            cr.move_to(
                cx - ext.width() / 2.0 - ext.x_bearing(),
                cy + ext.height() / 2.0,
            );
            let _ = cr.show_text(&txt);
        }
        glib::Propagation::Proceed
    });
    area
}

struct ContactsState {
    win: Rc<MuaWindow>,
    contacts: RefCell<Vec<Contact>>,
    selected_id: Cell<Option<u64>>,
    filter: RefCell<String>,
    visible_ids: RefCell<Vec<u64>>,

    listbox: gtk::ListBox,
    count_lbl: gtk::Label,
    avatar_text: Rc<RefCell<String>>,
    avatar_area: gtk::DrawingArea,
    header_name: gtk::Label,
    header_sub: gtk::Label,

    e_name: gtk::Entry,
    e_email: gtk::Entry,
    e_phone: gtk::Entry,
    e_company: gtk::Entry,
    tv_notes: gtk::TextView,
}

impl ContactsState {
    fn next_id(&self) -> u64 {
        self.contacts
            .borrow()
            .iter()
            .map(|c| c.id)
            .max()
            .unwrap_or(0)
            + 1
    }

    fn rebuild_list(self: &Rc<Self>) {
        for ch in self.listbox.children() {
            self.listbox.remove(&ch);
        }
        let q = self.filter.borrow().trim().to_lowercase();
        let contacts = self.contacts.borrow().clone();
        let sel_id = self.selected_id.get();

        let mut vis = Vec::new();
        let mut sel_idx: Option<i32> = None;

        for c in &contacts {
            let hay = format!("{} {} {} {}", c.name, c.email, c.phone, c.company).to_lowercase();
            if !q.is_empty() && !hay.contains(&q) {
                continue;
            }
            let idx = vis.len() as i32;
            vis.push(c.id);
            if sel_id == Some(c.id) {
                sel_idx = Some(idx);
            }

            let row = gtk::ListBoxRow::new();
            let vb = gtk::Box::new(gtk::Orientation::Vertical, 2);
            vb.set_border_width(6);
            let name_lbl = gtk::Label::new(None);
            name_lbl.set_xalign(0.0);
            name_lbl.set_ellipsize(pango::EllipsizeMode::End);
            let disp = if c.name.trim().is_empty() {
                "Unnamed Contact"
            } else {
                c.name.trim()
            };
            name_lbl.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(disp)));

            let detail = if !c.company.is_empty() {
                c.company.as_str()
            } else if !c.email.is_empty() {
                c.email.as_str()
            } else {
                c.phone.as_str()
            };
            let sub_lbl = gtk::Label::new(None);
            sub_lbl.set_xalign(0.0);
            sub_lbl.set_ellipsize(pango::EllipsizeMode::End);
            sub_lbl.style_context().add_class("mua-dim");
            sub_lbl.set_markup(&format!("<small>{}</small>", glib::markup_escape_text(detail)));

            vb.pack_start(&name_lbl, false, false, 0);
            vb.pack_start(&sub_lbl, false, false, 0);
            row.add(&vb);
            self.listbox.add(&row);
        }

        self.count_lbl.set_text(&format!("{} contacts", vis.len()));
        *self.visible_ids.borrow_mut() = vis;
        self.listbox.show_all();

        if let Some(i) = sel_idx {
            if let Some(r) = self.listbox.row_at_index(i) {
                self.listbox.select_row(Some(&r));
            }
        }
    }

    fn load_into_form(&self, id: Option<u64>) {
        self.selected_id.set(id);
        let found = id.and_then(|cid| self.contacts.borrow().iter().find(|c| c.id == cid).cloned());
        if let Some(c) = found {
            *self.avatar_text.borrow_mut() = initials_of(&c.name);
            self.avatar_area.queue_draw();
            self.header_name.set_markup(&format!(
                "<span size='large'><b>{}</b></span>",
                glib::markup_escape_text(if c.name.is_empty() { "New Contact" } else { &c.name })
            ));
            let sub = if !c.company.is_empty() {
                c.company.clone()
            } else {
                c.email.clone()
            };
            self.header_sub.set_text(&sub);

            self.e_name.set_text(&c.name);
            self.e_email.set_text(&c.email);
            self.e_phone.set_text(&c.phone);
            self.e_company.set_text(&c.company);
            if let Some(buf) = self.tv_notes.buffer() {
                buf.set_text(&c.notes);
            }
        } else {
            *self.avatar_text.borrow_mut() = "+".to_string();
            self.avatar_area.queue_draw();
            self.header_name
                .set_markup("<span size='large'><b>New Contact</b></span>");
            self.header_sub
                .set_text("Fill in contact details and click Save");
            self.e_name.set_text("");
            self.e_email.set_text("");
            self.e_phone.set_text("");
            self.e_company.set_text("");
            if let Some(buf) = self.tv_notes.buffer() {
                buf.set_text("");
            }
        }
    }

    fn new_contact(&self) {
        self.listbox.unselect_all();
        self.load_into_form(None);
        self.e_name.grab_focus();
    }

    fn save_contact(self: &Rc<Self>) {
        let name = self.e_name.text().trim().to_string();
        if name.is_empty() {
            self.win.show_toast("Please enter a contact name", 2200);
            self.e_name.grab_focus();
            return;
        }
        let email = self.e_email.text().trim().to_string();
        let phone = self.e_phone.text().trim().to_string();
        let company = self.e_company.text().trim().to_string();
        let notes = self
            .tv_notes
            .buffer()
            .and_then(|b| b.text(&b.start_iter(), &b.end_iter(), false))
            .map(|s| s.to_string())
            .unwrap_or_default();

        let id = if let Some(existing_id) = self.selected_id.get() {
            let mut list = self.contacts.borrow_mut();
            if let Some(c) = list.iter_mut().find(|x| x.id == existing_id) {
                c.name = name;
                c.email = email;
                c.phone = phone;
                c.company = company;
                c.notes = notes;
            }
            list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            save_contacts(&list);
            existing_id
        } else {
            let new_id = self.next_id();
            let mut list = self.contacts.borrow_mut();
            list.push(Contact {
                id: new_id,
                name,
                email,
                phone,
                company,
                notes,
            });
            list.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
            save_contacts(&list);
            new_id
        };

        self.load_into_form(Some(id));
        self.rebuild_list();
        self.win.show_toast("Contact saved", 1800);
    }

    fn delete_contact(self: &Rc<Self>) {
        let Some(id) = self.selected_id.get() else {
            return;
        };
        let next = {
            let mut list = self.contacts.borrow_mut();
            list.retain(|c| c.id != id);
            save_contacts(&list);
            list.first().map(|c| c.id)
        };
        self.load_into_form(next);
        self.rebuild_list();
        self.win.show_toast("Contact deleted", 1800);
    }

    fn mail_current(&self) {
        let email = self.e_email.text().trim().to_string();
        if email.is_empty() {
            self.win.show_toast("No email address set", 2000);
            return;
        }
        open_uri(&format!("mailto:{email}"));
        self.win.show_toast(&format!("Opening mail client for {email}"), 2000);
    }

    fn copy_field(&self, label: &str, value: &str) {
        if value.trim().is_empty() {
            self.win.show_toast(&format!("No {label} to copy"), 1800);
            return;
        }
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        cb.set_text(value.trim());
        self.win.show_toast(&format!("Copied {label}: {}", value.trim()), 1800);
    }

    fn export_vcard(&self) {
        let name = self.e_name.text().trim().to_string();
        if name.is_empty() {
            self.win.show_toast("Select or enter a contact first", 2000);
            return;
        }
        let vcard = format!(
            "BEGIN:VCARD\nVERSION:3.0\nFN:{name}\nORG:{}\nEMAIL:{}\nTEL:{}\nNOTE:{}\nEND:VCARD\n",
            self.e_company.text().trim(),
            self.e_email.text().trim(),
            self.e_phone.text().trim(),
            self.tv_notes
                .buffer()
                .and_then(|b| b.text(&b.start_iter(), &b.end_iter(), false))
                .map(|s| s.replace('\n', "\\n"))
                .unwrap_or_default()
        );
        let dlg = gtk::FileChooserDialog::with_buttons(
            Some("Export vCard"),
            Some(&self.win.window),
            gtk::FileChooserAction::Save,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("Export", gtk::ResponseType::Accept),
            ],
        );
        dlg.set_do_overwrite_confirmation(true);
        let fname: String = name
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        dlg.set_current_name(&format!("{fname}.vcf"));
        if dlg.run() == gtk::ResponseType::Accept {
            if let Some(p) = dlg.filename() {
                match std::fs::write(&p, vcard) {
                    Ok(_) => self.win.show_toast("vCard exported", 2000),
                    Err(e) => self.win.show_toast(&format!("Export failed: {e}"), 2500),
                }
            }
        }
        dlg.close();
    }
}

fn form_row(label: &str, widget: &impl IsA<gtk::Widget>) -> gtk::Box {
    let hb = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let lbl = gtk::Label::new(Some(label));
    lbl.set_xalign(0.0);
    lbl.set_size_request(86, -1);
    lbl.style_context().add_class("mua-dim");
    hb.pack_start(&lbl, false, false, 0);
    hb.pack_start(widget, true, true, 0);
    hb
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Contacts");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Contacts", 860, 560, 10.0));
        win.set_icon_name("unity-contacts");

        let b_add_hdr = gtk::Button::with_label("+ New Contact");
        b_add_hdr.style_context().add_class("mua-btn");
        b_add_hdr.style_context().add_class("mua-btn-accent");
        win.header_right.pack_end(&b_add_hdr, false, false, 0);

        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        paned.set_position(270);
        paned.set_border_width(12);
        win.content_area.pack_start(&paned, true, true, 0);

        // Sidebar
        let side = MuaGlassCard::new(8);
        let search_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
        side.widget.pack_start(&search_slot, false, false, 0);

        let sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let listbox = gtk::ListBox::new();
        listbox.set_selection_mode(gtk::SelectionMode::Single);
        sw.add(&listbox);
        side.widget.pack_start(&sw, true, true, 0);

        let count_lbl = gtk::Label::new(Some("0 contacts"));
        count_lbl.set_xalign(0.0);
        count_lbl.style_context().add_class("mua-dim");
        side.widget.pack_start(&count_lbl, false, false, 0);
        paned.pack1(&side.widget, false, false);

        // Detail / Editor pane
        let detail = MuaGlassCard::new(12);
        let hero = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        let avatar_text = Rc::new(RefCell::new("+".to_string()));
        let avatar_area = build_avatar(avatar_text.clone(), win.chameleon.clone());
        hero.pack_start(&avatar_area, false, false, 0);

        let hcol = gtk::Box::new(gtk::Orientation::Vertical, 3);
        hcol.set_valign(gtk::Align::Center);
        let header_name = gtk::Label::new(None);
        header_name.set_xalign(0.0);
        let header_sub = gtk::Label::new(None);
        header_sub.set_xalign(0.0);
        header_sub.style_context().add_class("mua-dim");
        hcol.pack_start(&header_name, false, false, 0);
        hcol.pack_start(&header_sub, false, false, 0);
        hero.pack_start(&hcol, true, true, 0);
        detail.widget.pack_start(&hero, false, false, 0);

        // Quick action bar
        let act_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_mail = gtk::Button::with_label("Send Email");
        b_mail.style_context().add_class("mua-btn");
        let b_cp_email = gtk::Button::with_label("Copy Email");
        b_cp_email.style_context().add_class("mua-btn");
        let b_cp_phone = gtk::Button::with_label("Copy Phone");
        b_cp_phone.style_context().add_class("mua-btn");
        let b_vcard = gtk::Button::with_label("Export vCard");
        b_vcard.style_context().add_class("mua-btn");
        act_row.pack_start(&b_mail, false, false, 0);
        act_row.pack_start(&b_cp_email, false, false, 0);
        act_row.pack_start(&b_cp_phone, false, false, 0);
        act_row.pack_start(&b_vcard, false, false, 0);
        detail.widget.pack_start(&act_row, false, false, 0);

        // Form fields
        let e_name = gtk::Entry::new();
        e_name.set_placeholder_text(Some("Full Name"));
        let e_email = gtk::Entry::new();
        e_email.set_placeholder_text(Some("email@example.com"));
        let e_phone = gtk::Entry::new();
        e_phone.set_placeholder_text(Some("+1 (555) 000-0000"));
        let e_company = gtk::Entry::new();
        e_company.set_placeholder_text(Some("Company / Organization"));

        detail.widget.pack_start(&form_row("Name", &e_name), false, false, 0);
        detail.widget.pack_start(&form_row("Email", &e_email), false, false, 0);
        detail.widget.pack_start(&form_row("Phone", &e_phone), false, false, 0);
        detail.widget.pack_start(&form_row("Company", &e_company), false, false, 0);

        let notes_lbl = gtk::Label::new(Some("Notes"));
        notes_lbl.set_xalign(0.0);
        notes_lbl.style_context().add_class("mua-dim");
        detail.widget.pack_start(&notes_lbl, false, false, 0);

        let n_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        n_sw.set_min_content_height(100);
        let tv_notes = gtk::TextView::new();
        tv_notes.set_wrap_mode(gtk::WrapMode::WordChar);
        tv_notes.set_left_margin(6);
        tv_notes.set_right_margin(6);
        n_sw.add(&tv_notes);
        detail.widget.pack_start(&n_sw, true, true, 0);

        // Save / Delete footer
        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_del = gtk::Button::with_label("Delete Contact");
        b_del.style_context().add_class("mua-btn");
        let b_save = gtk::Button::with_label("Save Contact");
        b_save.style_context().add_class("mua-btn");
        b_save.style_context().add_class("mua-btn-accent");
        foot.pack_start(&b_del, false, false, 0);
        foot.pack_end(&b_save, false, false, 0);
        detail.widget.pack_end(&foot, false, false, 0);

        paned.pack2(&detail.widget, true, false);

        let initial = load_contacts();
        let first_id = initial.first().map(|c| c.id);

        let state = Rc::new(ContactsState {
            win: win.clone(),
            contacts: RefCell::new(initial),
            selected_id: Cell::new(first_id),
            filter: RefCell::new(String::new()),
            visible_ids: RefCell::new(Vec::new()),
            listbox: listbox.clone(),
            count_lbl,
            avatar_text,
            avatar_area,
            header_name,
            header_sub,
            e_name,
            e_email,
            e_phone,
            e_company,
            tv_notes,
        });

        {
            let st = state.clone();
            let sb = mua_search_bar("Search contacts…", move |q| {
                *st.filter.borrow_mut() = q;
                st.rebuild_list();
            });
            search_slot.pack_start(&sb, false, false, 0);
        }

        {
            let st = state.clone();
            listbox.connect_row_selected(move |_, row| {
                if let Some(r) = row {
                    let idx = r.index();
                    if idx >= 0 {
                        if let Some(cid) = st.visible_ids.borrow().get(idx as usize).copied() {
                            st.load_into_form(Some(cid));
                        }
                    }
                }
            });
        }
        {
            let st = state.clone();
            b_add_hdr.connect_clicked(move |_| st.new_contact());
        }
        {
            let st = state.clone();
            b_save.connect_clicked(move |_| st.save_contact());
        }
        {
            let st = state.clone();
            b_del.connect_clicked(move |_| st.delete_contact());
        }
        {
            let st = state.clone();
            b_mail.connect_clicked(move |_| st.mail_current());
        }
        {
            let st = state.clone();
            b_cp_email.connect_clicked(move |_| st.copy_field("email", &st.e_email.text()));
        }
        {
            let st = state.clone();
            b_cp_phone.connect_clicked(move |_| st.copy_field("phone", &st.e_phone.text()));
        }
        {
            let st = state.clone();
            b_vcard.connect_clicked(move |_| st.export_vcard());
        }

        // Global Menu
        {
            let st_new = state.clone();
            let st_sv = state.clone();
            let st_del = state.clone();
            let st_vc = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Contacts",
                vec![
                    MuaMenuItem::action("_New Contact", "new-contact", Some("<Control>n"), move || st_new.new_contact()),
                    MuaMenuItem::action("_Save Contact", "save-contact", Some("<Control>s"), move || st_sv.save_contact()),
                    MuaMenuItem::action("_Delete Contact", "delete-contact", None, move || st_del.delete_contact()),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("Export _vCard…", "export-vcard", Some("<Control>e"), move || st_vc.export_vcard()),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Contacts", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Contacts 7.8.1 (Rust MUA)",
                        "Native Rust address book with instant search, quick mailto & copy actions, vCard export, and Chameleon glass.",
                    );
                })],
            );
        }

        state.rebuild_list();
        state.load_into_form(first_id);
        win.show_all();
    })
}
