//! Passwords (`unity-passwords`) — Native Rust Modern Unity App (MUA)
//! Full MUA Password Manager & Cryptographically-Seeded Password Generator.
//! Persists vault to `config_dir("passwords")/vault.json` (0600 permissions) with Global Menu.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

// ---------------------------------------------------------------------------
// Cryptographically-seeded RNG (/dev/urandom with SplitMix64 fallback)
// ---------------------------------------------------------------------------

struct CryptoRng {
    urandom: Option<File>,
    fallback_state: u64,
}

impl CryptoRng {
    fn new() -> Self {
        let urandom = File::open("/dev/urandom").ok();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        let pid = std::process::id() as u64;
        Self {
            urandom,
            fallback_state: nanos ^ pid.rotate_left(21) ^ 0xA076_1D64_78BD_642F,
        }
    }

    fn next_u32(&mut self) -> u32 {
        if let Some(ref mut f) = self.urandom {
            let mut buf = [0u8; 4];
            if f.read_exact(&mut buf).is_ok() {
                return u32::from_le_bytes(buf);
            }
        }
        // SplitMix64 fallback
        self.fallback_state = self.fallback_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.fallback_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as u32
    }

    fn gen_range(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        let b = bound as u32;
        let limit = u32::MAX - (u32::MAX % b);
        loop {
            let v = self.next_u32();
            if v < limit {
                return (v % b) as usize;
            }
        }
    }
}

fn generate_password(
    len: usize,
    use_upper: bool,
    use_lower: bool,
    use_digits: bool,
    use_symbols: bool,
    no_ambiguous: bool,
) -> (String, f64) {
    let filter_amb = |s: &str| -> Vec<char> {
        s.chars()
            .filter(|c| !no_ambiguous || !matches!(c, 'O' | '0' | 'I' | 'l' | '1' | '|'))
            .collect()
    };

    let mut pools: Vec<Vec<char>> = Vec::new();
    if use_lower {
        pools.push(filter_amb("abcdefghijklmnopqrstuvwxyz"));
    }
    if use_upper {
        pools.push(filter_amb("ABCDEFGHIJKLMNOPQRSTUVWXYZ"));
    }
    if use_digits {
        pools.push(filter_amb("0123456789"));
    }
    if use_symbols {
        pools.push(filter_amb("!@#$%^&*()-_=+[]{}~?.,:;"));
    }
    if pools.is_empty() {
        pools.push(filter_amb("abcdefghijklmnopqrstuvwxyz"));
    }

    let combined: Vec<char> = pools.iter().flat_map(|p| p.iter().copied()).collect();
    let mut rng = CryptoRng::new();
    let mut out: Vec<char> = Vec::with_capacity(len);

    // Guarantee at least one character from each enabled pool
    for pool in &pools {
        if out.len() < len && !pool.is_empty() {
            let idx = rng.gen_range(pool.len());
            out.push(pool[idx]);
        }
    }
    while out.len() < len {
        let idx = rng.gen_range(combined.len());
        out.push(combined[idx]);
    }

    // Fisher-Yates shuffle
    for i in (1..out.len()).rev() {
        let j = rng.gen_range(i + 1);
        out.swap(i, j);
    }

    let entropy = (len as f64) * (combined.len().max(2) as f64).log2();
    (out.into_iter().collect(), entropy)
}

fn strength_info(entropy: f64) -> (&'static str, f64) {
    let frac = (entropy / 110.0).clamp(0.06, 1.0);
    let label = if entropy < 40.0 {
        "Weak"
    } else if entropy < 60.0 {
        "Fair"
    } else if entropy < 80.0 {
        "Good"
    } else if entropy < 100.0 {
        "Strong"
    } else {
        "Very Strong"
    };
    (label, frac)
}

// ---------------------------------------------------------------------------
// Vault Persistence
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct VaultEntry {
    id: u64,
    service: String,
    username: String,
    password: String,
    url: String,
    notes: String,
}

fn vault_path() -> PathBuf {
    config_dir("passwords").join("vault.json")
}

fn load_vault() -> Vec<VaultEntry> {
    let Some(val) = read_json(&vault_path()) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .enumerate()
        .filter_map(|(i, v)| {
            Some(VaultEntry {
                id: v.get("id").and_then(|x| x.as_u64()).unwrap_or((i + 1) as u64),
                service: v.get("service").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                username: v.get("username").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                password: v.get("password").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                url: v.get("url").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                notes: v.get("notes").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            })
        })
        .collect()
}

fn save_vault(entries: &[VaultEntry]) {
    let arr: Vec<serde_json::Value> = entries
        .iter()
        .map(|e| {
            serde_json::json!({
                "id": e.id,
                "service": e.service,
                "username": e.username,
                "password": e.password,
                "url": e.url,
                "notes": e.notes,
            })
        })
        .collect();
    let path = vault_path();
    if write_json(&path, &serde_json::Value::Array(arr)).is_ok() {
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
}

// ---------------------------------------------------------------------------
// App State
// ---------------------------------------------------------------------------

struct PassState {
    win: Rc<MuaWindow>,
    lens_bar: MuaLensBar,
    entries: RefCell<Vec<VaultEntry>>,
    selected_id: Cell<Option<u64>>,
    filter: RefCell<String>,
    visible_ids: RefCell<Vec<u64>>,

    listbox: gtk::ListBox,
    e_service: gtk::Entry,
    e_user: gtk::Entry,
    e_pass: gtk::Entry,
    e_url: gtk::Entry,
    e_notes: gtk::Entry,

    // Generator state
    gen_len: Cell<usize>,
    gen_upper: Cell<bool>,
    gen_lower: Cell<bool>,
    gen_digits: Cell<bool>,
    gen_symbols: Cell<bool>,
    gen_no_amb: Cell<bool>,
    gen_entry: gtk::Entry,
    gen_bar: gtk::ProgressBar,
    gen_strength_lbl: gtk::Label,
}

impl PassState {
    fn next_id(&self) -> u64 {
        self.entries
            .borrow()
            .iter()
            .map(|e| e.id)
            .max()
            .unwrap_or(0)
            + 1
    }

    fn rebuild_vault_list(self: &Rc<Self>) {
        for ch in self.listbox.children() {
            self.listbox.remove(&ch);
        }
        let q = self.filter.borrow().trim().to_lowercase();
        let entries = self.entries.borrow().clone();
        let sel_id = self.selected_id.get();

        let mut vis = Vec::new();
        let mut sel_idx: Option<i32> = None;

        for e in &entries {
            let hay = format!("{} {} {}", e.service, e.username, e.url).to_lowercase();
            if !q.is_empty() && !hay.contains(&q) {
                continue;
            }
            let idx = vis.len() as i32;
            vis.push(e.id);
            if sel_id == Some(e.id) {
                sel_idx = Some(idx);
            }

            let row = gtk::ListBoxRow::new();
            let hb = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            hb.set_border_width(6);

            let ic = load_icon_widget("dialog-password-symbolic", 20);
            hb.pack_start(&ic, false, false, 0);

            let vb = gtk::Box::new(gtk::Orientation::Vertical, 2);
            let t = gtk::Label::new(None);
            t.set_xalign(0.0);
            t.set_ellipsize(pango::EllipsizeMode::End);
            t.set_markup(&format!(
                "<b>{}</b>",
                glib::markup_escape_text(if e.service.is_empty() { "Untitled" } else { &e.service })
            ));
            let u = gtk::Label::new(None);
            u.set_xalign(0.0);
            u.set_ellipsize(pango::EllipsizeMode::End);
            u.style_context().add_class("mua-dim");
            u.set_markup(&format!("<small>{}</small>", glib::markup_escape_text(&e.username)));
            vb.pack_start(&t, false, false, 0);
            vb.pack_start(&u, false, false, 0);
            hb.pack_start(&vb, true, true, 0);

            row.add(&hb);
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

    fn load_entry(&self, id: Option<u64>) {
        self.selected_id.set(id);
        self.e_pass.set_visibility(false);
        let found = id.and_then(|eid| self.entries.borrow().iter().find(|e| e.id == eid).cloned());
        if let Some(e) = found {
            self.e_service.set_text(&e.service);
            self.e_user.set_text(&e.username);
            self.e_pass.set_text(&e.password);
            self.e_url.set_text(&e.url);
            self.e_notes.set_text(&e.notes);
        } else {
            self.e_service.set_text("");
            self.e_user.set_text("");
            self.e_pass.set_text("");
            self.e_url.set_text("");
            self.e_notes.set_text("");
        }
    }

    fn new_entry(&self) {
        self.listbox.unselect_all();
        self.load_entry(None);
        self.lens_bar.select("vault");
        self.e_service.grab_focus();
    }

    fn save_entry(self: &Rc<Self>) {
        let service = self.e_service.text().trim().to_string();
        if service.is_empty() {
            self.win.show_toast("Please enter a service or title name", 2000);
            self.e_service.grab_focus();
            return;
        }
        let username = self.e_user.text().trim().to_string();
        let password = self.e_pass.text().to_string();
        let url = self.e_url.text().trim().to_string();
        let notes = self.e_notes.text().trim().to_string();

        let id = if let Some(eid) = self.selected_id.get() {
            let mut list = self.entries.borrow_mut();
            if let Some(e) = list.iter_mut().find(|x| x.id == eid) {
                e.service = service;
                e.username = username;
                e.password = password;
                e.url = url;
                e.notes = notes;
            }
            save_vault(&list);
            eid
        } else {
            let nid = self.next_id();
            let mut list = self.entries.borrow_mut();
            list.insert(
                0,
                VaultEntry {
                    id: nid,
                    service,
                    username,
                    password,
                    url,
                    notes,
                },
            );
            save_vault(&list);
            nid
        };

        self.load_entry(Some(id));
        self.rebuild_vault_list();
        self.win.show_toast("Entry saved to vault", 1800);
    }

    fn delete_entry(self: &Rc<Self>) {
        let Some(id) = self.selected_id.get() else {
            return;
        };
        let next = {
            let mut list = self.entries.borrow_mut();
            list.retain(|e| e.id != id);
            save_vault(&list);
            list.first().map(|e| e.id)
        };
        self.load_entry(next);
        self.rebuild_vault_list();
        self.win.show_toast("Entry removed from vault", 1800);
    }

    fn copy_text(&self, label: &str, text: &str) {
        if text.is_empty() {
            self.win.show_toast(&format!("No {label} to copy"), 1800);
            return;
        }
        let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
        cb.set_text(text);
        self.win.show_toast(&format!("{label} copied to clipboard"), 1800);
    }

    fn regenerate(&self) {
        let (pw, ent) = generate_password(
            self.gen_len.get(),
            self.gen_upper.get(),
            self.gen_lower.get(),
            self.gen_digits.get(),
            self.gen_symbols.get(),
            self.gen_no_amb.get(),
        );
        self.gen_entry.set_text(&pw);
        let (rating, frac) = strength_info(ent);
        self.gen_bar.set_fraction(frac);
        self.gen_strength_lbl
            .set_text(&format!("Strength: {rating}  ({ent:.0} bits entropy)"));
    }
}

fn labeled_entry(label: &str, entry: &gtk::Entry) -> gtk::Box {
    let hb = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let lbl = gtk::Label::new(Some(label));
    lbl.set_xalign(0.0);
    lbl.set_size_request(90, -1);
    lbl.style_context().add_class("mua-dim");
    hb.pack_start(&lbl, false, false, 0);
    hb.pack_start(entry, true, true, 0);
    hb
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Passwords");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Passwords", 860, 560, 10.0));
        win.set_icon_name("unity-passwords");

        let b_new_hdr = gtk::Button::with_label("+ Add Entry");
        b_new_hdr.style_context().add_class("mua-btn");
        b_new_hdr.style_context().add_class("mua-btn-accent");
        win.header_right.pack_end(&b_new_hdr, false, false, 0);

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        win.content_area.pack_start(&stack, true, true, 0);

        // --- Page 1: Vault ---
        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        paned.set_position(265);
        paned.set_border_width(12);

        let side = MuaGlassCard::new(8);
        let search_slot = gtk::Box::new(gtk::Orientation::Vertical, 0);
        side.widget.pack_start(&search_slot, false, false, 0);

        let sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let listbox = gtk::ListBox::new();
        listbox.set_selection_mode(gtk::SelectionMode::Single);
        sw.add(&listbox);
        side.widget.pack_start(&sw, true, true, 0);
        paned.pack1(&side.widget, false, false);

        let detail = MuaGlassCard::new(10);
        detail.widget.pack_start(
            &mua_section_header("Vault Entry", Some("dialog-password-symbolic")),
            false,
            false,
            0,
        );

        let e_service = gtk::Entry::new();
        e_service.set_placeholder_text(Some("e.g. GitHub, Gmail, Server SSH"));
        let e_user = gtk::Entry::new();
        e_user.set_placeholder_text(Some("Username or email"));
        let e_pass = gtk::Entry::new();
        e_pass.set_visibility(false);
        e_pass.set_placeholder_text(Some("Password"));
        let e_url = gtk::Entry::new();
        e_url.set_placeholder_text(Some("https://example.com"));
        let e_notes = gtk::Entry::new();
        e_notes.set_placeholder_text(Some("Optional notes"));

        detail.widget.pack_start(&labeled_entry("Service", &e_service), false, false, 0);

        let user_row = labeled_entry("Username", &e_user);
        let b_cp_user = gtk::Button::with_label("Copy");
        b_cp_user.style_context().add_class("mua-btn");
        user_row.pack_end(&b_cp_user, false, false, 0);
        detail.widget.pack_start(&user_row, false, false, 0);

        let pass_row = labeled_entry("Password", &e_pass);
        let b_reveal = gtk::Button::with_label("Show");
        b_reveal.style_context().add_class("mua-btn");
        let b_cp_pass = gtk::Button::with_label("Copy");
        b_cp_pass.style_context().add_class("mua-btn");
        let b_fill_gen = gtk::Button::with_label("Generate");
        b_fill_gen.style_context().add_class("mua-btn");
        pass_row.pack_end(&b_fill_gen, false, false, 0);
        pass_row.pack_end(&b_cp_pass, false, false, 0);
        pass_row.pack_end(&b_reveal, false, false, 0);
        detail.widget.pack_start(&pass_row, false, false, 0);

        let url_row = labeled_entry("Website", &e_url);
        let b_open_url = gtk::Button::with_label("Open");
        b_open_url.style_context().add_class("mua-btn");
        url_row.pack_end(&b_open_url, false, false, 0);
        detail.widget.pack_start(&url_row, false, false, 0);

        detail.widget.pack_start(&labeled_entry("Notes", &e_notes), false, false, 0);

        let foot = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let b_del = gtk::Button::with_label("Delete");
        b_del.style_context().add_class("mua-btn");
        let b_save = gtk::Button::with_label("Save Entry");
        b_save.style_context().add_class("mua-btn");
        b_save.style_context().add_class("mua-btn-accent");
        foot.pack_start(&b_del, false, false, 0);
        foot.pack_end(&b_save, false, false, 0);
        detail.widget.pack_end(&foot, false, false, 0);

        paned.pack2(&detail.widget, true, false);
        stack.add_named(&paned, "vault");

        // --- Page 2: Password Generator ---
        let gen_sw = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        gen_sw.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let gen_vb = gtk::Box::new(gtk::Orientation::Vertical, 12);
        gen_vb.set_border_width(18);

        let out_card = MuaGlassCard::new(10);
        out_card.widget.pack_start(
            &mua_section_header("Cryptographic Password Generator", Some("security-high-symbolic")),
            false,
            false,
            0,
        );

        let gen_out_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let gen_entry = gtk::Entry::new();
        gen_entry.set_editable(false);
        let b_regen = gtk::Button::with_label("Regenerate");
        b_regen.style_context().add_class("mua-btn");
        b_regen.style_context().add_class("mua-btn-accent");
        let b_gen_copy = gtk::Button::with_label("Copy");
        b_gen_copy.style_context().add_class("mua-btn");
        let b_use_entry = gtk::Button::with_label("Use in Vault");
        b_use_entry.style_context().add_class("mua-btn");
        gen_out_row.pack_start(&gen_entry, true, true, 0);
        gen_out_row.pack_start(&b_regen, false, false, 0);
        gen_out_row.pack_start(&b_gen_copy, false, false, 0);
        gen_out_row.pack_start(&b_use_entry, false, false, 0);
        out_card.widget.pack_start(&gen_out_row, false, false, 0);

        let gen_bar = gtk::ProgressBar::new();
        gen_bar.set_fraction(0.8);
        out_card.widget.pack_start(&gen_bar, false, false, 2);

        let gen_strength_lbl = gtk::Label::new(Some("Strength: Strong"));
        gen_strength_lbl.set_xalign(0.0);
        gen_strength_lbl.style_context().add_class("mua-dim");
        out_card.widget.pack_start(&gen_strength_lbl, false, false, 0);
        gen_vb.pack_start(&out_card.widget, false, false, 0);

        let opt_card = MuaGlassCard::new(10);
        let opt_slot = gtk::Box::new(gtk::Orientation::Vertical, 10);
        opt_card.widget.pack_start(&opt_slot, false, false, 0);
        gen_vb.pack_start(&opt_card.widget, false, false, 0);
        gen_sw.add(&gen_vb);
        stack.add_named(&gen_sw, "generator");

        // Bottom Lens Bar
        let st_stack = stack.clone();
        let lens_bar = MuaLensBar::new(
            &[
                ("vault", "Vault", "dialog-password-symbolic"),
                ("generator", "Generator", "security-high-symbolic"),
            ],
            move |lid| st_stack.set_visible_child_name(lid),
        );
        win.set_lens_bar(&lens_bar);

        let initial = load_vault();
        let first_id = initial.first().map(|e| e.id);

        let state = Rc::new(PassState {
            win: win.clone(),
            lens_bar: lens_bar.clone(),
            entries: RefCell::new(initial),
            selected_id: Cell::new(first_id),
            filter: RefCell::new(String::new()),
            visible_ids: RefCell::new(Vec::new()),
            listbox: listbox.clone(),
            e_service,
            e_user,
            e_pass,
            e_url,
            e_notes,
            gen_len: Cell::new(20),
            gen_upper: Cell::new(true),
            gen_lower: Cell::new(true),
            gen_digits: Cell::new(true),
            gen_symbols: Cell::new(true),
            gen_no_amb: Cell::new(false),
            gen_entry,
            gen_bar,
            gen_strength_lbl,
        });

        // Search bar
        {
            let st = state.clone();
            let sb = mua_search_bar("Search vault…", move |q| {
                *st.filter.borrow_mut() = q;
                st.rebuild_vault_list();
            });
            search_slot.pack_start(&sb, false, false, 0);
        }

        // Generator options rows
        {
            let st = state.clone();
            let slider = mua_slider_row("Password Length", 8.0, 64.0, 1.0, 20.0, move |v| {
                st.gen_len.set(v.round() as usize);
                st.regenerate();
            });
            opt_slot.pack_start(&slider, false, false, 0);
        }
        {
            let st = state.clone();
            opt_slot.pack_start(
                &mua_switch_row("Uppercase Letters (A–Z)", "Include capital letters", true, move |a| {
                    st.gen_upper.set(a);
                    st.regenerate();
                }),
                false,
                false,
                0,
            );
        }
        {
            let st = state.clone();
            opt_slot.pack_start(
                &mua_switch_row("Lowercase Letters (a–z)", "Include lowercase letters", true, move |a| {
                    st.gen_lower.set(a);
                    st.regenerate();
                }),
                false,
                false,
                0,
            );
        }
        {
            let st = state.clone();
            opt_slot.pack_start(
                &mua_switch_row("Digits (0–9)", "Include numeric digits", true, move |a| {
                    st.gen_digits.set(a);
                    st.regenerate();
                }),
                false,
                false,
                0,
            );
        }
        {
            let st = state.clone();
            opt_slot.pack_start(
                &mua_switch_row("Symbols (!@#…)", "Include special punctuation", true, move |a| {
                    st.gen_symbols.set(a);
                    st.regenerate();
                }),
                false,
                false,
                0,
            );
        }
        {
            let st = state.clone();
            opt_slot.pack_start(
                &mua_switch_row("Exclude Ambiguous Characters", "Avoid O, 0, I, l, 1, |", false, move |a| {
                    st.gen_no_amb.set(a);
                    st.regenerate();
                }),
                false,
                false,
                0,
            );
        }

        // Wire Vault signals
        {
            let st = state.clone();
            listbox.connect_row_selected(move |_, row| {
                if let Some(r) = row {
                    let idx = r.index();
                    if idx >= 0 {
                        if let Some(eid) = st.visible_ids.borrow().get(idx as usize).copied() {
                            st.load_entry(Some(eid));
                        }
                    }
                }
            });
        }
        {
            let st = state.clone();
            b_new_hdr.connect_clicked(move |_| st.new_entry());
        }
        {
            let st = state.clone();
            b_save.connect_clicked(move |_| st.save_entry());
        }
        {
            let st = state.clone();
            b_del.connect_clicked(move |_| st.delete_entry());
        }
        {
            let st = state.clone();
            b_cp_user.connect_clicked(move |_| st.copy_text("Username", &st.e_user.text()));
        }
        {
            let st = state.clone();
            b_cp_pass.connect_clicked(move |_| st.copy_text("Password", &st.e_pass.text()));
        }
        {
            let st = state.clone();
            b_reveal.connect_clicked(move |b| {
                let vis = !gtk::prelude::EntryExt::is_visible(&st.e_pass);
                st.e_pass.set_visibility(vis);
                b.set_label(if vis { "Hide" } else { "Show" });
            });
        }
        {
            let st = state.clone();
            b_fill_gen.connect_clicked(move |_| {
                let (pw, _) = generate_password(
                    st.gen_len.get(),
                    st.gen_upper.get(),
                    st.gen_lower.get(),
                    st.gen_digits.get(),
                    st.gen_symbols.get(),
                    st.gen_no_amb.get(),
                );
                st.e_pass.set_text(&pw);
                st.win.show_toast("Generated strong password", 1800);
            });
        }
        {
            let st = state.clone();
            b_open_url.connect_clicked(move |_| {
                let u = st.e_url.text().trim().to_string();
                if !u.is_empty() {
                    let target = if u.starts_with("http://") || u.starts_with("https://") {
                        u
                    } else {
                        format!("https://{u}")
                    };
                    open_uri(&target);
                }
            });
        }

        // Wire Generator buttons
        {
            let st = state.clone();
            b_regen.connect_clicked(move |_| st.regenerate());
        }
        {
            let st = state.clone();
            b_gen_copy.connect_clicked(move |_| {
                st.copy_text("Generated password", &st.gen_entry.text());
            });
        }
        {
            let st = state.clone();
            b_use_entry.connect_clicked(move |_| {
                let pw = st.gen_entry.text().to_string();
                st.new_entry();
                st.e_pass.set_text(&pw);
                st.win.show_toast("Password filled into new vault entry", 2000);
            });
        }

        // Global Menu
        {
            let st_new = state.clone();
            let st_sv = state.clone();
            let st_hide = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Vault",
                vec![
                    MuaMenuItem::action("_New Entry", "new-entry", Some("<Control>n"), move || st_new.new_entry()),
                    MuaMenuItem::action("_Save Entry", "save-entry", Some("<Control>s"), move || st_sv.save_entry()),
                    MuaMenuItem::action("_Hide Passwords", "hide-pw", Some("<Control>h"), move || {
                        st_hide.e_pass.set_visibility(false);
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );

            let lb_gen = lens_bar.clone();
            let st_reg = state.clone();
            let st_gcp = state.clone();
            win.add_menu(
                gtk_app,
                "_Generator",
                vec![
                    MuaMenuItem::action("Open _Generator", "open-gen", Some("<Control>g"), move || lb_gen.select("generator")),
                    MuaMenuItem::action("_Regenerate Password", "regen", Some("<Control>r"), move || st_reg.regenerate()),
                    MuaMenuItem::action("_Copy Generated", "copy-gen", None, move || {
                        st_gcp.copy_text("Generated password", &st_gcp.gen_entry.text());
                    }),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Passwords", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Passwords 7.8.1 (Rust MUA)",
                        "Local password vault with OS CSPRNG (/dev/urandom) password generator, entropy meter, and Chameleon glass.",
                    );
                })],
            );
        }

        lens_bar.select("vault");
        state.rebuild_vault_list();
        state.load_entry(first_id);
        state.regenerate();
        win.show_all();
    })
}
