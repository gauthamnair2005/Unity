//! Mail (`unity-mail`) — Native Rust Modern Unity App (MUA)
//! Reads online accounts from `config_dir("")/accounts.json` (+ Add Account),
//! Inbox / Sent / Drafts / Archive / Trash persisted in `config_dir("mail")/messages.json`,
//! Search, Preview, Compose / Reply / Delete, Sync, and Unity Global Menu.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

const FOLDERS: &[(&str, &str)] = &[
    ("Inbox", "mail-inbox-symbolic"),
    ("Sent", "mail-send-symbolic"),
    ("Drafts", "document-edit-symbolic"),
    ("Archive", "folder-saved-search-symbolic"),
    ("Trash", "user-trash-symbolic"),
];

#[derive(Clone)]
struct MailAccount {
    name: String,
    email: String,
    provider: String,
    imap_host: String,
    smtp_host: String,
}

#[derive(Clone)]
struct MailMessage {
    id: u64,
    folder: String,
    from: String,
    to: String,
    subject: String,
    date: String,
    body: String,
    unread: bool,
    account: String,
}

fn accounts_path() -> PathBuf {
    config_dir("").join("accounts.json")
}

fn messages_path() -> PathBuf {
    config_dir("mail").join("messages.json")
}

fn now_timestamp() -> String {
    glib::DateTime::now_local()
        .and_then(|dt| dt.format("%Y-%m-%d %H:%M"))
        .map(|s| s.to_string())
        .unwrap_or_else(|_| "2026-01-01 09:00".into())
}

fn load_accounts() -> Vec<MailAccount> {
    let Some(val) = read_json(&accounts_path()) else {
        return Vec::new();
    };
    let arr = val
        .as_array()
        .or_else(|| val.get("accounts").and_then(|a| a.as_array()));
    let Some(items) = arr else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|v| {
            let email = v
                .get("email")
                .or_else(|| v.get("address"))
                .or_else(|| v.get("username"))
                .and_then(|s| s.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let name = v
                .get("name")
                .or_else(|| v.get("label"))
                .and_then(|s| s.as_str())
                .unwrap_or(if email.is_empty() { "Account" } else { &email })
                .to_string();
            if email.is_empty() && name == "Account" {
                return None;
            }
            Some(MailAccount {
                name,
                email,
                provider: v
                    .get("provider")
                    .and_then(|s| s.as_str())
                    .unwrap_or("IMAP/SMTP")
                    .to_string(),
                imap_host: v
                    .get("imap_host")
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_string(),
                smtp_host: v
                    .get("smtp_host")
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect()
}

fn save_accounts(accounts: &[MailAccount]) {
    let arr: Vec<serde_json::Value> = accounts
        .iter()
        .map(|a| {
            serde_json::json!({
                "name": a.name,
                "email": a.email,
                "provider": a.provider,
                "imap_host": a.imap_host,
                "smtp_host": a.smtp_host,
            })
        })
        .collect();
    let _ = write_json(&accounts_path(), &serde_json::Value::Array(arr));
}

fn load_messages() -> Vec<MailMessage> {
    if let Some(val) = read_json(&messages_path()) {
        if let Some(arr) = val.as_array() {
            return arr
                .iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    Some(MailMessage {
                        id: v.get("id").and_then(|x| x.as_u64()).unwrap_or((i + 1) as u64),
                        folder: v
                            .get("folder")
                            .and_then(|x| x.as_str())
                            .unwrap_or("Inbox")
                            .to_string(),
                        from: v
                            .get("from")
                            .and_then(|x| x.as_str())
                            .unwrap_or("Unknown")
                            .to_string(),
                        to: v
                            .get("to")
                            .and_then(|x| x.as_str())
                            .unwrap_or("me@local")
                            .to_string(),
                        subject: v
                            .get("subject")
                            .and_then(|x| x.as_str())
                            .unwrap_or("(No Subject)")
                            .to_string(),
                        date: v
                            .get("date")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        body: v
                            .get("body")
                            .and_then(|x| x.as_str())
                            .unwrap_or("")
                            .to_string(),
                        unread: v.get("unread").and_then(|x| x.as_bool()).unwrap_or(false),
                        account: v
                            .get("account")
                            .and_then(|x| x.as_str())
                            .unwrap_or("Local")
                            .to_string(),
                    })
                })
                .collect();
        }
    }

    // Seed welcome message on first run
    let seed = vec![MailMessage {
        id: 1,
        folder: "Inbox".into(),
        from: "Unity 7.8 Desktop <welcome@ubuntuunity.org>".into(),
        to: "You".into(),
        subject: "Welcome to Unity Mail (Rust MUA)".into(),
        date: now_timestamp(),
        body: "Welcome to Unity Mail!\n\nYour online accounts are read from ~/.config/unity-7.8/accounts.json, and your folders (Inbox, Sent, Drafts, Archive, Trash) are stored locally in ~/.config/unity-7.8/mail/messages.json.\n\nUse '+ Add Account' to connect an account, or click 'Compose' to write your first message.".into(),
        unread: true,
        account: "Local".into(),
    }];
    save_messages(&seed);
    seed
}

fn save_messages(msgs: &[MailMessage]) {
    let arr: Vec<serde_json::Value> = msgs
        .iter()
        .map(|m| {
            serde_json::json!({
                "id": m.id,
                "folder": m.folder,
                "from": m.from,
                "to": m.to,
                "subject": m.subject,
                "date": m.date,
                "body": m.body,
                "unread": m.unread,
                "account": m.account,
            })
        })
        .collect();
    let _ = write_json(&messages_path(), &serde_json::Value::Array(arr));
}

struct MailState {
    win: Rc<MuaWindow>,
    accounts_box: gtk::Box,
    folders_box: gtk::Box,
    list_box: gtk::Box,
    preview_subj: gtk::Label,
    preview_meta: gtk::Label,
    preview_view: gtk::TextView,
    status_lbl: gtk::Label,

    accounts: RefCell<Vec<MailAccount>>,
    messages: RefCell<Vec<MailMessage>>,
    active_folder: RefCell<String>,
    selected_msg_id: Cell<Option<u64>>,
    search_query: RefCell<String>,
}

impl MailState {
    fn next_id(&self) -> u64 {
        self.messages
            .borrow()
            .iter()
            .map(|m| m.id)
            .max()
            .unwrap_or(0)
            + 1
    }

    fn persist_messages(&self) {
        save_messages(&self.messages.borrow());
    }

    fn rebuild_accounts(self: &Rc<Self>) {
        for ch in self.accounts_box.children() {
            self.accounts_box.remove(&ch);
        }
        let accs = self.accounts.borrow().clone();
        if accs.is_empty() {
            let l = gtk::Label::new(Some("No online accounts configured"));
            l.set_xalign(0.0);
            l.style_context().add_class("mua-dim");
            self.accounts_box.pack_start(&l, false, false, 2);
        } else {
            for acc in accs {
                let row = gtk::Box::new(gtk::Orientation::Vertical, 1);
                let l1 = gtk::Label::new(None);
                l1.set_xalign(0.0);
                l1.set_ellipsize(pango::EllipsizeMode::End);
                l1.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(&acc.name)));
                let l2 = gtk::Label::new(Some(&acc.email));
                l2.set_xalign(0.0);
                l2.set_ellipsize(pango::EllipsizeMode::End);
                l2.style_context().add_class("mua-dim");
                row.pack_start(&l1, false, false, 0);
                row.pack_start(&l2, false, false, 0);
                self.accounts_box.pack_start(&row, false, false, 3);
            }
        }
        self.accounts_box.show_all();
    }

    fn rebuild_folders(self: &Rc<Self>) {
        for ch in self.folders_box.children() {
            self.folders_box.remove(&ch);
        }
        let cur = self.active_folder.borrow().clone();
        let msgs = self.messages.borrow();

        for &(fname, icon) in FOLDERS {
            let total = msgs.iter().filter(|m| m.folder == fname).count();
            let unread = msgs
                .iter()
                .filter(|m| m.folder == fname && m.unread)
                .count();

            let btn = gtk::Button::new();
            btn.style_context().add_class("mua-btn");
            if cur == fname {
                btn.style_context().add_class("mua-btn-accent");
            }
            let hb = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let ic = gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Menu);
            ic.set_pixel_size(16);
            hb.pack_start(&ic, false, false, 0);
            let lbl = gtk::Label::new(Some(fname));
            lbl.set_xalign(0.0);
            hb.pack_start(&lbl, true, true, 0);

            let badge_txt = if unread > 0 {
                format!("{unread}/{total}")
            } else if total > 0 {
                format!("{total}")
            } else {
                String::new()
            };
            if !badge_txt.is_empty() {
                let bl = gtk::Label::new(Some(&badge_txt));
                bl.style_context().add_class("mua-dim");
                hb.pack_end(&bl, false, false, 0);
            }
            btn.add(&hb);

            let st = self.clone();
            let f_owned = fname.to_string();
            btn.connect_clicked(move |_| {
                *st.active_folder.borrow_mut() = f_owned.clone();
                st.selected_msg_id.set(None);
                st.rebuild_folders();
                st.rebuild_list();
                st.refresh_preview();
            });
            self.folders_box.pack_start(&btn, false, false, 2);
        }
        self.folders_box.show_all();
    }

    fn rebuild_list(self: &Rc<Self>) {
        for ch in self.list_box.children() {
            self.list_box.remove(&ch);
        }
        let folder = self.active_folder.borrow().clone();
        let q = self.search_query.borrow().to_ascii_lowercase();
        let sel_id = self.selected_msg_id.get();

        let filtered: Vec<MailMessage> = self
            .messages
            .borrow()
            .iter()
            .rev()
            .filter(|m| {
                m.folder == folder
                    && (q.is_empty()
                        || m.subject.to_ascii_lowercase().contains(&q)
                        || m.from.to_ascii_lowercase().contains(&q)
                        || m.to.to_ascii_lowercase().contains(&q)
                        || m.body.to_ascii_lowercase().contains(&q))
            })
            .cloned()
            .collect();

        if filtered.is_empty() {
            let l = gtk::Label::new(Some("No messages in this folder."));
            l.style_context().add_class("mua-dim");
            l.set_margin_top(24);
            self.list_box.pack_start(&l, false, false, 0);
        } else {
            for msg in filtered {
                let btn = gtk::Button::new();
                btn.style_context().add_class("mua-btn");
                if sel_id == Some(msg.id) {
                    btn.style_context().add_class("mua-btn-accent");
                }
                let vb = gtk::Box::new(gtk::Orientation::Vertical, 2);
                let top = gtk::Box::new(gtk::Orientation::Horizontal, 6);
                let peer = if msg.folder == "Sent" || msg.folder == "Drafts" {
                    format!("To: {}", msg.to)
                } else {
                    msg.from.clone()
                };
                let l_from = gtk::Label::new(None);
                l_from.set_xalign(0.0);
                l_from.set_ellipsize(pango::EllipsizeMode::End);
                if msg.unread {
                    l_from.set_markup(&format!("● <b>{}</b>", glib::markup_escape_text(&peer)));
                } else {
                    l_from.set_text(&peer);
                }
                let l_date = gtk::Label::new(Some(&msg.date));
                l_date.style_context().add_class("mua-dim");
                top.pack_start(&l_from, true, true, 0);
                top.pack_end(&l_date, false, false, 0);

                let l_subj = gtk::Label::new(None);
                l_subj.set_xalign(0.0);
                l_subj.set_ellipsize(pango::EllipsizeMode::End);
                if msg.unread {
                    l_subj.set_markup(&format!(
                        "<b>{}</b>",
                        glib::markup_escape_text(&msg.subject)
                    ));
                } else {
                    l_subj.set_text(&msg.subject);
                }

                let snip = msg.body.lines().next().unwrap_or("").trim().to_string();
                let l_snip = gtk::Label::new(Some(&snip));
                l_snip.set_xalign(0.0);
                l_snip.set_ellipsize(pango::EllipsizeMode::End);
                l_snip.style_context().add_class("mua-dim");

                vb.pack_start(&top, false, false, 0);
                vb.pack_start(&l_subj, false, false, 0);
                vb.pack_start(&l_snip, false, false, 0);
                btn.add(&vb);

                let st = self.clone();
                let mid = msg.id;
                btn.connect_clicked(move |_| {
                    st.select_message(mid);
                });
                self.list_box.pack_start(&btn, false, false, 2);
            }
        }
        self.list_box.show_all();
    }

    fn select_message(self: &Rc<Self>, id: u64) {
        self.selected_msg_id.set(Some(id));
        let mut changed = false;
        {
            let mut msgs = self.messages.borrow_mut();
            if let Some(m) = msgs.iter_mut().find(|x| x.id == id) {
                if m.unread {
                    m.unread = false;
                    changed = true;
                }
            }
        }
        if changed {
            self.persist_messages();
            self.rebuild_folders();
        }
        self.rebuild_list();
        self.refresh_preview();
    }

    fn refresh_preview(&self) {
        let sel = self.selected_msg_id.get();
        let msg = sel.and_then(|id| {
            self.messages
                .borrow()
                .iter()
                .find(|m| m.id == id)
                .cloned()
        });
        if let Some(m) = msg {
            self.preview_subj.set_markup(&format!(
                "<span size='large'><b>{}</b></span>",
                glib::markup_escape_text(&m.subject)
            ));
            self.preview_meta.set_text(&format!(
                "From: {}\nTo: {}\nDate: {}   •   Folder: {}",
                m.from, m.to, m.date, m.folder
            ));
            if let Some(buf) = self.preview_view.buffer() {
                buf.set_text(&m.body);
            }
        } else {
            self.preview_subj.set_markup(
                "<span size='large' weight='light'>Select a message to read</span>",
            );
            self.preview_meta.set_text("");
            if let Some(buf) = self.preview_view.buffer() {
                buf.set_text("");
            }
        }
    }

    fn open_compose_dialog(self: &Rc<Self>, reply_to: Option<MailMessage>) {
        let title = if reply_to.is_some() {
            "Reply Message"
        } else {
            "Compose Message"
        };
        let dlg = gtk::Dialog::with_buttons(
            Some(title),
            Some(&self.win.window),
            gtk::DialogFlags::MODAL,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("Save _Draft", gtk::ResponseType::Apply),
                ("_Send", gtk::ResponseType::Accept),
            ],
        );
        dlg.set_default_size(520, 420);
        let ca = dlg.content_area();
        ca.set_spacing(8);
        ca.set_border_width(14);

        let acc_combo = gtk::ComboBoxText::new();
        let accs = self.accounts.borrow().clone();
        if accs.is_empty() {
            acc_combo.append_text("Local Account <me@local>");
        } else {
            for a in &accs {
                acc_combo.append_text(&format!("{} <{}>", a.name, a.email));
            }
        }
        acc_combo.set_active(Some(0));

        let e_to = gtk::Entry::new();
        e_to.set_placeholder_text(Some("recipient@example.com"));
        let e_subj = gtk::Entry::new();
        e_subj.set_placeholder_text(Some("Subject"));
        let tv = gtk::TextView::new();
        tv.set_wrap_mode(gtk::WrapMode::WordChar);

        if let Some(ref orig) = reply_to {
            e_to.set_text(&orig.from);
            let subj = if orig.subject.starts_with("Re:") {
                orig.subject.clone()
            } else {
                format!("Re: {}", orig.subject)
            };
            e_subj.set_text(&subj);
            if let Some(buf) = tv.buffer() {
                buf.set_text(&format!(
                    "\n\n--- On {}, {} wrote ---\n{}",
                    orig.date, orig.from, orig.body
                ));
            }
        }

        let sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        sw.set_min_content_height(180);
        sw.add(&tv);

        for (lbl, w) in [
            ("From Account:", acc_combo.upcast_ref::<gtk::Widget>()),
            ("To:", e_to.upcast_ref::<gtk::Widget>()),
            ("Subject:", e_subj.upcast_ref::<gtk::Widget>()),
        ] {
            let l = gtk::Label::new(Some(lbl));
            l.set_xalign(0.0);
            ca.pack_start(&l, false, false, 0);
            ca.pack_start(w, false, false, 0);
        }
        let bl = gtk::Label::new(Some("Message:"));
        bl.set_xalign(0.0);
        ca.pack_start(&bl, false, false, 0);
        ca.pack_start(&sw, true, true, 0);
        ca.show_all();

        let resp = dlg.run();
        if resp == gtk::ResponseType::Accept || resp == gtk::ResponseType::Apply {
            let from = acc_combo
                .active_text()
                .map(|s| s.to_string())
                .unwrap_or_else(|| "me@local".into());
            let to = e_to.text().trim().to_string();
            let subject = {
                let s = e_subj.text().trim().to_string();
                if s.is_empty() {
                    "(No Subject)".into()
                } else {
                    s
                }
            };
            let body = tv
                .buffer()
                .and_then(|b| b.text(&b.start_iter(), &b.end_iter(), true))
                .map(|s| s.to_string())
                .unwrap_or_default();

            let is_draft = resp == gtk::ResponseType::Apply;
            let folder = if is_draft { "Drafts" } else { "Sent" }.to_string();
            let id = self.next_id();
            self.messages.borrow_mut().push(MailMessage {
                id,
                folder: folder.clone(),
                from: from.clone(),
                to: if to.is_empty() {
                    "(unspecified)".into()
                } else {
                    to
                },
                subject,
                date: now_timestamp(),
                body,
                unread: false,
                account: from,
            });
            self.persist_messages();
            self.rebuild_folders();
            self.rebuild_list();
            self.win.show_toast(
                if is_draft {
                    "Saved to Drafts"
                } else {
                    "Message sent and archived in Sent"
                },
                2400,
            );
        }
        dlg.close();
    }

    fn open_add_account_dialog(self: &Rc<Self>) {
        let dlg = gtk::Dialog::with_buttons(
            Some("Add Online Mail Account"),
            Some(&self.win.window),
            gtk::DialogFlags::MODAL,
            &[
                ("_Cancel", gtk::ResponseType::Cancel),
                ("_Add Account", gtk::ResponseType::Accept),
            ],
        );
        dlg.set_default_size(400, 280);
        let ca = dlg.content_area();
        ca.set_spacing(8);
        ca.set_border_width(14);

        let e_name = gtk::Entry::new();
        e_name.set_placeholder_text(Some("Display Name (e.g. Work Mail)"));
        let e_email = gtk::Entry::new();
        e_email.set_placeholder_text(Some("user@example.com"));
        let e_provider = gtk::Entry::new();
        e_provider.set_placeholder_text(Some("Provider (Gmail, Fastmail, IMAP)"));
        let e_imap = gtk::Entry::new();
        e_imap.set_placeholder_text(Some("imap.example.com:993"));
        let e_smtp = gtk::Entry::new();
        e_smtp.set_placeholder_text(Some("smtp.example.com:587"));

        for (lbl, w) in [
            ("Account Name:", &e_name),
            ("Email Address:", &e_email),
            ("Provider:", &e_provider),
            ("IMAP Server:", &e_imap),
            ("SMTP Server:", &e_smtp),
        ] {
            let l = gtk::Label::new(Some(lbl));
            l.set_xalign(0.0);
            ca.pack_start(&l, false, false, 0);
            ca.pack_start(w, false, false, 0);
        }
        ca.show_all();

        if dlg.run() == gtk::ResponseType::Accept {
            let email = e_email.text().trim().to_string();
            if !email.is_empty() {
                let name = {
                    let n = e_name.text().trim().to_string();
                    if n.is_empty() {
                        email.clone()
                    } else {
                        n
                    }
                };
                self.accounts.borrow_mut().push(MailAccount {
                    name,
                    email,
                    provider: e_provider.text().trim().to_string(),
                    imap_host: e_imap.text().trim().to_string(),
                    smtp_host: e_smtp.text().trim().to_string(),
                });
                save_accounts(&self.accounts.borrow());
                self.rebuild_accounts();
                self.win.show_toast("Account saved to accounts.json", 2400);
            }
        }
        dlg.close();
    }

    fn move_selected_to(self: &Rc<Self>, target_folder: &str) {
        let Some(id) = self.selected_msg_id.get() else {
            return;
        };
        let mut deleted_perm = false;
        {
            let mut msgs = self.messages.borrow_mut();
            if target_folder == "Trash" {
                if let Some(pos) = msgs.iter().position(|m| m.id == id) {
                    if msgs[pos].folder == "Trash" {
                        msgs.remove(pos);
                        deleted_perm = true;
                    } else {
                        msgs[pos].folder = "Trash".into();
                    }
                }
            } else if let Some(m) = msgs.iter_mut().find(|m| m.id == id) {
                m.folder = target_folder.to_string();
            }
        }
        self.selected_msg_id.set(None);
        self.persist_messages();
        self.rebuild_folders();
        self.rebuild_list();
        self.refresh_preview();
        let toast_msg = if deleted_perm {
            "Message permanently deleted".to_string()
        } else {
            format!("Moved message to {target_folder}")
        };
        self.win.show_toast(&toast_msg, 2200);
    }

    fn toggle_read(self: &Rc<Self>) {
        let Some(id) = self.selected_msg_id.get() else {
            return;
        };
        {
            let mut msgs = self.messages.borrow_mut();
            if let Some(m) = msgs.iter_mut().find(|m| m.id == id) {
                m.unread = !m.unread;
            }
        }
        self.persist_messages();
        self.rebuild_folders();
        self.rebuild_list();
    }

    fn sync_mail(self: &Rc<Self>) {
        *self.accounts.borrow_mut() = load_accounts();
        *self.messages.borrow_mut() = load_messages();
        self.rebuild_accounts();
        self.rebuild_folders();
        self.rebuild_list();
        self.refresh_preview();
        let ts = now_timestamp();
        self.status_lbl.set_text(&format!(
            "Synced {} account(s) • {} messages • Last sync: {ts}",
            self.accounts.borrow().len(),
            self.messages.borrow().len()
        ));
        self.win.show_toast("Mail synchronized", 2000);
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Mail");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Mail", 1080, 680, 10.0));
        win.set_icon_name("unity-mail");

        let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
        root.set_border_width(12);
        win.content_area.pack_start(&root, true, true, 0);

        // Top toolbar
        let tb = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_compose = gtk::Button::with_label("✎ Compose");
        b_compose.style_context().add_class("mua-btn");
        b_compose.style_context().add_class("mua-btn-accent");
        let b_sync = gtk::Button::with_label("↻ Sync");
        b_sync.style_context().add_class("mua-btn");
        let b_reply = gtk::Button::with_label("↩ Reply");
        b_reply.style_context().add_class("mua-btn");
        let b_archive = gtk::Button::with_label("Archive");
        b_archive.style_context().add_class("mua-btn");
        let b_delete = gtk::Button::with_label("🗑 Delete");
        b_delete.style_context().add_class("mua-btn");

        tb.pack_start(&b_compose, false, false, 0);
        tb.pack_start(&b_sync, false, false, 0);
        tb.pack_start(&b_reply, false, false, 0);
        tb.pack_start(&b_archive, false, false, 0);
        tb.pack_start(&b_delete, false, false, 0);
        root.pack_start(&tb, false, false, 0);

        // 3-pane workspace
        let panes = gtk::Box::new(gtk::Orientation::Horizontal, 10);

        // Sidebar (Accounts + Folders)
        let side_card = MuaGlassCard::new(8);
        side_card.widget.set_size_request(210, -1);
        side_card
            .widget
            .pack_start(&mua_section_header("Folders", Some("mail-unread-symbolic")), false, false, 0);
        let folders_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        side_card.widget.pack_start(&folders_box, false, false, 0);

        side_card.widget.pack_start(
            &mua_section_header("Online Accounts", Some("system-users-symbolic")),
            false,
            false,
            6,
        );
        let accounts_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        side_card.widget.pack_start(&accounts_box, true, true, 0);
        let b_add_acc = gtk::Button::with_label("+ Add Account");
        b_add_acc.style_context().add_class("mua-btn");
        side_card.widget.pack_end(&b_add_acc, false, false, 0);
        panes.pack_start(&side_card.widget, false, true, 0);

        // Message List
        let list_card = MuaGlassCard::new(6);
        list_card.widget.set_size_request(320, -1);
        let list_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        list_sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let list_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        list_sw.add(&list_box);
        list_card.widget.pack_start(&list_sw, true, true, 0);
        panes.pack_start(&list_card.widget, false, true, 0);

        // Message Preview
        let prev_card = MuaGlassCard::new(8);
        let preview_subj = gtk::Label::new(None);
        preview_subj.set_xalign(0.0);
        preview_subj.set_line_wrap(true);
        let preview_meta = gtk::Label::new(None);
        preview_meta.set_xalign(0.0);
        preview_meta.style_context().add_class("mua-dim");
        let prev_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        let preview_view = gtk::TextView::new();
        preview_view.set_editable(false);
        preview_view.set_wrap_mode(gtk::WrapMode::WordChar);
        preview_view.set_left_margin(10);
        preview_view.set_right_margin(10);
        preview_view.set_top_margin(8);
        prev_sw.add(&preview_view);
        prev_card.widget.pack_start(&preview_subj, false, false, 0);
        prev_card.widget.pack_start(&preview_meta, false, false, 0);
        prev_card.widget.pack_start(&prev_sw, true, true, 0);
        panes.pack_start(&prev_card.widget, true, true, 0);

        root.pack_start(&panes, true, true, 0);

        let status_lbl = gtk::Label::new(Some("Ready"));
        status_lbl.set_xalign(0.0);
        status_lbl.style_context().add_class("mua-dim");
        root.pack_end(&status_lbl, false, false, 0);

        let state = Rc::new(MailState {
            win: win.clone(),
            accounts_box,
            folders_box,
            list_box,
            preview_subj,
            preview_meta,
            preview_view,
            status_lbl,
            accounts: RefCell::new(load_accounts()),
            messages: RefCell::new(load_messages()),
            active_folder: RefCell::new("Inbox".into()),
            selected_msg_id: Cell::new(None),
            search_query: RefCell::new(String::new()),
        });

        // Search bar in toolbar
        {
            let st = state.clone();
            let search = mua_search_bar("Search mail…", move |q| {
                *st.search_query.borrow_mut() = q;
                st.rebuild_list();
            });
            search.set_width_chars(26);
            tb.pack_end(&search, false, false, 0);
        }

        // Wire controls
        {
            let st = state.clone();
            b_compose.connect_clicked(move |_| st.open_compose_dialog(None));
        }
        {
            let st = state.clone();
            b_sync.connect_clicked(move |_| st.sync_mail());
        }
        {
            let st = state.clone();
            b_reply.connect_clicked(move |_| {
                let msg = st.selected_msg_id.get().and_then(|id| {
                    st.messages.borrow().iter().find(|m| m.id == id).cloned()
                });
                if let Some(m) = msg {
                    st.open_compose_dialog(Some(m));
                } else {
                    st.win.show_toast("Select a message to reply to", 2000);
                }
            });
        }
        {
            let st = state.clone();
            b_archive.connect_clicked(move |_| st.move_selected_to("Archive"));
        }
        {
            let st = state.clone();
            b_delete.connect_clicked(move |_| st.move_selected_to("Trash"));
        }
        {
            let st = state.clone();
            b_add_acc.connect_clicked(move |_| st.open_add_account_dialog());
        }

        // Global Menu (_Mail, _Message, _Help)
        {
            let s1 = state.clone();
            let s2 = state.clone();
            let s3 = state.clone();
            let wq = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Mail",
                vec![
                    MuaMenuItem::action("_Compose…", "compose", Some("<Control>n"), move || {
                        s1.open_compose_dialog(None)
                    }),
                    MuaMenuItem::action("_Sync Mail", "sync", Some("<Control>r"), move || {
                        s2.sync_mail()
                    }),
                    MuaMenuItem::action("_Add Account…", "add-account", None, move || {
                        s3.open_add_account_dialog()
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || wq.close()),
                ],
            );

            let sm1 = state.clone();
            let sm2 = state.clone();
            let sm3 = state.clone();
            let sm4 = state.clone();
            win.add_menu(
                gtk_app,
                "_Message",
                vec![
                    MuaMenuItem::action("_Reply…", "reply", Some("<Control>l"), move || {
                        let msg = sm1.selected_msg_id.get().and_then(|id| {
                            sm1.messages.borrow().iter().find(|m| m.id == id).cloned()
                        });
                        if let Some(m) = msg {
                            sm1.open_compose_dialog(Some(m));
                        }
                    }),
                    MuaMenuItem::action("_Archive", "archive", None, move || {
                        sm2.move_selected_to("Archive")
                    }),
                    MuaMenuItem::action("Toggle _Read", "toggle-read", None, move || {
                        sm3.toggle_read()
                    }),
                    MuaMenuItem::action("_Delete", "delete", None, move || {
                        sm4.move_selected_to("Trash")
                    }),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Mail", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Mail 7.8 (Rust MUA)",
                        "Native Rust Modern Unity App Mail Client with Online Accounts integration, local folders, search, compose/reply, and Chameleon Glass UI.",
                    );
                })],
            );
        }

        state.sync_mail();
        win.show_all();
    })
}
