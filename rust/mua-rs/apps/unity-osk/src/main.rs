//! Unity 7.8 On-Screen Keyboard (`unity-osk`) — Native Rust MUA Desktop Component
//! Frameless Chameleon Glass dockable bottom keyboard with Compact / Medium / Large height
//! presets, QWERTY / Shift / Symbols (?123) / Navigation layers, sticky modifiers
//! (Shift, Caps, Ctrl, Alt, Super), and non-blocking Wayland/X11 keystroke injection
//! (`wtype` -> `ydotool` -> `xdotool`).

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::process::{Command, Stdio};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Layer {
    Qwerty,
    Symbols,
    Nav,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SizePreset {
    Compact,
    Medium,
    Large,
}

impl SizePreset {
    fn height(self) -> i32 {
        match self {
            SizePreset::Compact => 220,
            SizePreset::Medium => 285,
            SizePreset::Large => 355,
        }
    }

    fn key(self) -> &'static str {
        match self {
            SizePreset::Compact => "compact",
            SizePreset::Medium => "medium",
            SizePreset::Large => "large",
        }
    }

    fn from_str(s: &str) -> Self {
        match s.trim().to_lowercase().as_str() {
            "compact" | "small" | "s" => SizePreset::Compact,
            "large" | "l" => SizePreset::Large,
            _ => SizePreset::Medium,
        }
    }
}

#[derive(Clone)]
enum KeyAction {
    Char(String),
    Special(String),
    Combo(Vec<String>, String),
    ToggleShift,
    ToggleCaps,
    ToggleMod(&'static str),
    SwitchLayer(Layer),
}

#[derive(Clone)]
struct KeySpec {
    label: String,
    action: KeyAction,
    weight: i32,
    is_fn: bool,
}

impl KeySpec {
    fn ch(s: &str) -> Self {
        Self {
            label: s.to_string(),
            action: KeyAction::Char(s.to_string()),
            weight: 10,
            is_fn: false,
        }
    }

    fn special(label: &str, sym: &str, weight: i32) -> Self {
        Self {
            label: label.to_string(),
            action: KeyAction::Special(sym.to_string()),
            weight,
            is_fn: true,
        }
    }

    fn combo(label: &str, mods: &[&str], sym: &str, weight: i32) -> Self {
        Self {
            label: label.to_string(),
            action: KeyAction::Combo(mods.iter().map(|s| s.to_string()).collect(), sym.to_string()),
            weight,
            is_fn: true,
        }
    }

    fn action(label: &str, action: KeyAction, weight: i32) -> Self {
        Self {
            label: label.to_string(),
            action,
            weight,
            is_fn: true,
        }
    }
}

fn has_tool(name: &str) -> bool {
    Command::new("which")
        .arg(name)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

#[derive(Clone, Copy)]
enum KeyBackend {
    Wtype,
    Ydotool,
    Xdotool,
}

fn detect_backend() -> KeyBackend {
    let is_wayland = std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    if is_wayland {
        if has_tool("wtype") {
            return KeyBackend::Wtype;
        }
        if has_tool("ydotool") {
            return KeyBackend::Ydotool;
        }
        if has_tool("xdotool") {
            return KeyBackend::Xdotool;
        }
        KeyBackend::Wtype
    } else {
        if has_tool("xdotool") {
            return KeyBackend::Xdotool;
        }
        if has_tool("wtype") {
            return KeyBackend::Wtype;
        }
        if has_tool("ydotool") {
            return KeyBackend::Ydotool;
        }
        KeyBackend::Xdotool
    }
}

fn wtype_mod_name(m: &str) -> &'static str {
    match m {
        "shift" => "shift",
        "ctrl" => "ctrl",
        "alt" => "alt",
        "super" => "logo",
        _ => "shift",
    }
}

fn xdotool_mod_name(m: &str) -> &'static str {
    match m {
        "shift" => "shift",
        "ctrl" => "ctrl",
        "alt" => "alt",
        "super" => "super",
        _ => "shift",
    }
}

fn ydotool_keycode(sym: &str) -> Option<&'static str> {
    Some(match sym {
        "BackSpace" => "14",
        "Tab" => "15",
        "Return" => "28",
        "Escape" => "1",
        "space" => "57",
        "Up" => "103",
        "Down" => "108",
        "Left" => "105",
        "Right" => "106",
        "Home" => "102",
        "End" => "107",
        "Prior" => "104",
        "Next" => "109",
        "Insert" => "110",
        "Delete" => "111",
        _ => return None,
    })
}

fn send_key_event(backend: KeyBackend, text_or_sym: &str, is_special: bool, mods: &[String]) {
    match backend {
        KeyBackend::Wtype => {
            let mut cmd = Command::new("wtype");
            for m in mods {
                cmd.args(["-M", wtype_mod_name(m)]);
            }
            if is_special {
                cmd.args(["-k", text_or_sym]);
            } else if mods.is_empty() {
                cmd.args(["--", text_or_sym]);
            } else {
                cmd.args(["-k", text_or_sym]);
            }
            for m in mods.iter().rev() {
                cmd.args(["-m", wtype_mod_name(m)]);
            }
            let _ = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
        KeyBackend::Ydotool => {
            let mut cmd = Command::new("ydotool");
            if is_special {
                if let Some(kc) = ydotool_keycode(text_or_sym) {
                    cmd.args(["key", &format!("{kc}:1"), &format!("{kc}:0")]);
                } else {
                    cmd.args(["type", "--", text_or_sym]);
                }
            } else if mods.is_empty() {
                cmd.args(["type", "--", text_or_sym]);
            } else {
                cmd.args(["type", "--", text_or_sym]);
            }
            let _ = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
        KeyBackend::Xdotool => {
            let mut cmd = Command::new("xdotool");
            if !is_special && mods.is_empty() {
                cmd.args(["type", "--delay", "0", "--clearmodifiers", "--", text_or_sym]);
            } else {
                let mut seq: Vec<String> = mods.iter().map(|m| xdotool_mod_name(m).to_string()).collect();
                seq.push(text_or_sym.to_string());
                let combo = seq.join("+");
                cmd.args(["key", "--clearmodifiers", &combo]);
            }
            let _ = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
    }
}

fn build_rows(layer: Layer, shifted: bool) -> Vec<Vec<KeySpec>> {
    match layer {
        Layer::Qwerty => {
            let num_row: Vec<KeySpec> = if shifted {
                vec!["!", "@", "#", "$", "%", "^", "&", "*", "(", ")", "_", "+"]
            } else {
                vec!["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "="]
            }
            .into_iter()
            .map(KeySpec::ch)
            .chain(std::iter::once(KeySpec::special("⌫", "BackSpace", 18)))
            .collect();

            let r2_chars = if shifted {
                ["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P", "{", "}"]
            } else {
                ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p", "[", "]"]
            };
            let mut r2 = vec![KeySpec::special("Tab", "Tab", 14)];
            r2.extend(r2_chars.into_iter().map(KeySpec::ch));

            let r3_chars = if shifted {
                ["A", "S", "D", "F", "G", "H", "J", "K", "L", ":", "\""]
            } else {
                ["a", "s", "d", "f", "g", "h", "j", "k", "l", ";", "'"]
            };
            let mut r3 = vec![KeySpec::action("Caps", KeyAction::ToggleCaps, 16)];
            r3.extend(r3_chars.into_iter().map(KeySpec::ch));
            r3.push(KeySpec::special("Enter", "Return", 19));

            let r4_chars = if shifted {
                ["Z", "X", "C", "V", "B", "N", "M", "<", ">", "?"]
            } else {
                ["z", "x", "c", "v", "b", "n", "m", ",", ".", "/"]
            };
            let mut r4 = vec![KeySpec::action("Shift", KeyAction::ToggleShift, 19)];
            r4.extend(r4_chars.into_iter().map(KeySpec::ch));
            r4.push(KeySpec::special("↑", "Up", 11));
            r4.push(KeySpec::action("Shift", KeyAction::ToggleShift, 15));

            let r5 = vec![
                KeySpec::action("?123", KeyAction::SwitchLayer(Layer::Symbols), 14),
                KeySpec::action("Nav", KeyAction::SwitchLayer(Layer::Nav), 12),
                KeySpec::action("Ctrl", KeyAction::ToggleMod("ctrl"), 12),
                KeySpec::action("Super", KeyAction::ToggleMod("super"), 13),
                KeySpec::action("Alt", KeyAction::ToggleMod("alt"), 12),
                KeySpec::special("Space", "space", 48),
                KeySpec::special("←", "Left", 11),
                KeySpec::special("↓", "Down", 11),
                KeySpec::special("→", "Right", 11),
            ];

            vec![num_row, r2, r3, r4, r5]
        }
        Layer::Symbols => {
            let r1: Vec<KeySpec> = ["!", "@", "#", "$", "%", "^", "&", "*", "(", ")", "_", "+"]
                .into_iter()
                .map(KeySpec::ch)
                .chain(std::iter::once(KeySpec::special("⌫", "BackSpace", 18)))
                .collect();
            let mut r2 = vec![KeySpec::special("Esc", "Escape", 14)];
            r2.extend(
                ["`", "~", "{", "}", "|", "\\", ":", "\"", "<", ">", "?", "/"]
                    .into_iter()
                    .map(KeySpec::ch),
            );
            let mut r3 = vec![KeySpec::special("Home", "Home", 14)];
            r3.extend(
                ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"]
                    .into_iter()
                    .map(KeySpec::ch),
            );
            r3.push(KeySpec::special("End", "End", 14));
            r3.push(KeySpec::special("Enter", "Return", 16));

            let mut r4 = vec![KeySpec::special("PgUp", "Prior", 14)];
            for f in ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10"] {
                r4.push(KeySpec::special(f, f, 10));
            }
            r4.push(KeySpec::special("Del", "Delete", 14));

            let r5 = vec![
                KeySpec::action("ABC", KeyAction::SwitchLayer(Layer::Qwerty), 14),
                KeySpec::action("Nav", KeyAction::SwitchLayer(Layer::Nav), 12),
                KeySpec::action("Ctrl", KeyAction::ToggleMod("ctrl"), 12),
                KeySpec::action("Super", KeyAction::ToggleMod("super"), 13),
                KeySpec::action("Alt", KeyAction::ToggleMod("alt"), 12),
                KeySpec::special("Space", "space", 48),
                KeySpec::special("←", "Left", 11),
                KeySpec::special("↓", "Down", 11),
                KeySpec::special("→", "Right", 11),
            ];
            vec![r1, r2, r3, r4, r5]
        }
        Layer::Nav => {
            let r1 = vec![
                KeySpec::special("Esc", "Escape", 14),
                KeySpec::special("F1", "F1", 10),
                KeySpec::special("F2", "F2", 10),
                KeySpec::special("F3", "F3", 10),
                KeySpec::special("F4", "F4", 10),
                KeySpec::special("F5", "F5", 10),
                KeySpec::special("F6", "F6", 10),
                KeySpec::special("F11", "F11", 10),
                KeySpec::special("F12", "F12", 10),
                KeySpec::special("⌫", "BackSpace", 18),
            ];
            let r2 = vec![
                KeySpec::combo("Select All", &["ctrl"], "a", 18),
                KeySpec::combo("Cut", &["ctrl"], "x", 15),
                KeySpec::combo("Copy", &["ctrl"], "c", 15),
                KeySpec::combo("Paste", &["ctrl"], "v", 15),
                KeySpec::combo("Undo", &["ctrl"], "z", 15),
                KeySpec::special("Ins", "Insert", 14),
                KeySpec::special("Home", "Home", 15),
                KeySpec::special("PgUp", "Prior", 15),
            ];
            let r3 = vec![
                KeySpec::special("Tab", "Tab", 16),
                KeySpec::combo("Find", &["ctrl"], "f", 16),
                KeySpec::combo("Save", &["ctrl"], "s", 16),
                KeySpec::special("Del", "Delete", 16),
                KeySpec::special("End", "End", 16),
                KeySpec::special("PgDn", "Next", 16),
                KeySpec::special("Enter", "Return", 20),
            ];
            let r4 = vec![
                KeySpec::action("Shift", KeyAction::ToggleShift, 18),
                KeySpec::action("Ctrl", KeyAction::ToggleMod("ctrl"), 18),
                KeySpec::action("Alt", KeyAction::ToggleMod("alt"), 18),
                KeySpec::action("Super", KeyAction::ToggleMod("super"), 18),
                KeySpec::special("↑", "Up", 16),
                KeySpec::special("↓", "Down", 16),
            ];
            let r5 = vec![
                KeySpec::action("ABC", KeyAction::SwitchLayer(Layer::Qwerty), 16),
                KeySpec::action("?123", KeyAction::SwitchLayer(Layer::Symbols), 16),
                KeySpec::special("Space", "space", 48),
                KeySpec::special("←", "Left", 14),
                KeySpec::special("→", "Right", 14),
            ];
            vec![r1, r2, r3, r4, r5]
        }
    }
}

fn load_saved_size() -> SizePreset {
    let path = config_dir("").join("tweak.json");
    if let Some(val) = read_json(&path) {
        if let Some(s) = val.get("osk_size").and_then(|v| v.as_str()) {
            return SizePreset::from_str(s);
        }
    }
    SizePreset::Medium
}

fn save_size_pref(sz: SizePreset) {
    let path = config_dir("").join("tweak.json");
    let mut obj = read_json(&path)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    obj.insert("osk_size".to_string(), serde_json::Value::String(sz.key().to_string()));
    let _ = write_json(&path, &serde_json::Value::Object(obj));
}

struct OskState {
    win: Rc<MuaWindow>,
    keys_box: gtk::Box,
    layer_lbl: gtk::Label,
    backend: KeyBackend,
    layer: Cell<Layer>,
    shift: Cell<bool>,
    caps: Cell<bool>,
    mods: RefCell<HashSet<String>>,
    size: Cell<SizePreset>,
}

impl OskState {
    fn dock_bottom(&self) {
        let h = self.size.get().height();
        let (mx, my, mw, mh) = gdk::Display::default()
            .and_then(|d| d.primary_monitor().or_else(|| d.monitor(0)))
            .map(|m| {
                let g = m.geometry();
                (g.x(), g.y(), g.width(), g.height())
            })
            .unwrap_or((0, 0, 1280, 800));
        let w = ((mw as f64) * 0.80).round().clamp(680.0, 1240.0) as i32;
        let x = mx + (mw - w) / 2;
        let y = my + mh - h - 8;
        self.win.window.set_size_request(w, h);
        self.win.window.resize(w, h);
        self.win.window.move_(x, y);
    }

    fn set_size(&self, preset: SizePreset) {
        self.size.set(preset);
        save_size_pref(preset);
        self.dock_bottom();
        self.win
            .show_toast(&format!("Keyboard size: {}", preset.key()), 1200);
    }

    fn rebuild(self: &Rc<Self>) {
        for ch in self.keys_box.children() {
            self.keys_box.remove(&ch);
        }

        let layer = self.layer.get();
        let shifted = self.shift.get() ^ self.caps.get();
        let layer_name = match layer {
            Layer::Qwerty => {
                if self.caps.get() {
                    "CAPS"
                } else if self.shift.get() {
                    "SHIFT"
                } else {
                    "QWERTY"
                }
            }
            Layer::Symbols => "?123 Symbols",
            Layer::Nav => "Navigation",
        };
        self.layer_lbl.set_text(layer_name);

        let rows = build_rows(layer, shifted);
        let active_mods = self.mods.borrow().clone();

        for row_keys in rows {
            let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 5);
            hbox.set_homogeneous(false);
            for spec in row_keys {
                let btn = gtk::Button::with_label(&spec.label);
                btn.set_can_focus(false);
                btn.style_context().add_class("osk-key");
                if spec.is_fn {
                    btn.style_context().add_class("osk-key-fn");
                }
                let is_active = match &spec.action {
                    KeyAction::ToggleShift => self.shift.get(),
                    KeyAction::ToggleCaps => self.caps.get(),
                    KeyAction::ToggleMod(m) => active_mods.contains(*m),
                    _ => false,
                };
                if is_active {
                    btn.style_context().add_class("osk-active");
                }

                btn.set_size_request((spec.weight * 5).max(38), 32);
                let expand = spec.weight >= 14;
                hbox.pack_start(&btn, expand, true, 0);

                let st = self.clone();
                let act = spec.action.clone();
                btn.connect_clicked(move |_| st.handle_action(&act));
            }
            self.keys_box.pack_start(&hbox, true, true, 0);
        }

        self.keys_box.show_all();
    }

    fn handle_action(self: &Rc<Self>, action: &KeyAction) {
        match action {
            KeyAction::ToggleShift => {
                self.shift.set(!self.shift.get());
                self.rebuild();
            }
            KeyAction::ToggleCaps => {
                self.caps.set(!self.caps.get());
                self.rebuild();
            }
            KeyAction::ToggleMod(m) => {
                {
                    let mut set = self.mods.borrow_mut();
                    if set.contains(*m) {
                        set.remove(*m);
                    } else {
                        set.insert((*m).to_string());
                    }
                }
                self.rebuild();
            }
            KeyAction::SwitchLayer(layer) => {
                self.layer.set(*layer);
                self.rebuild();
            }
            KeyAction::Char(s) => {
                let mods: Vec<String> = self.mods.borrow().iter().cloned().collect();
                send_key_event(self.backend, s, false, &mods);
                let mut changed = false;
                if self.shift.replace(false) {
                    changed = true;
                }
                if !self.mods.borrow().is_empty() {
                    self.mods.borrow_mut().clear();
                    changed = true;
                }
                if changed {
                    self.rebuild();
                }
            }
            KeyAction::Special(sym) => {
                let mut mods: Vec<String> = self.mods.borrow().iter().cloned().collect();
                if self.shift.get() && !mods.iter().any(|m| m == "shift") {
                    mods.push("shift".to_string());
                }
                send_key_event(self.backend, sym, true, &mods);
                let mut changed = false;
                if self.shift.replace(false) {
                    changed = true;
                }
                if !self.mods.borrow().is_empty() {
                    self.mods.borrow_mut().clear();
                    changed = true;
                }
                if changed {
                    self.rebuild();
                }
            }
            KeyAction::Combo(cmods, sym) => {
                send_key_event(self.backend, sym, false, cmods);
            }
        }
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.OSK");
    app.app.set_flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE);

    let pending_action: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    {
        let pa = pending_action.clone();
        app.app.connect_command_line(move |a, cmd| {
            let args: Vec<String> = cmd
                .arguments()
                .into_iter()
                .skip(1)
                .map(|s| s.to_string_lossy().into_owned())
                .collect();
            *pa.borrow_mut() = args.into_iter().next();
            a.activate();
            0
        });
    }

    let state_slot: Rc<RefCell<Option<Rc<OskState>>>> = Rc::new(RefCell::new(None));
    let pa_act = pending_action.clone();
    let ss_act = state_slot.clone();

    app.run_with(move |gtk_app| {
        let arg = pa_act.borrow_mut().take();
        if let Some(existing_state) = ss_act.borrow().as_ref() {
            match arg.as_deref() {
                Some("--hide") | Some("hide") => existing_state.win.window.hide(),
                Some("--toggle") | Some("toggle") => {
                    if existing_state.win.window.is_visible() {
                        existing_state.win.window.hide();
                    } else {
                        existing_state.dock_bottom();
                        existing_state.win.window.show_all();
                    }
                }
                Some("--compact") => existing_state.set_size(SizePreset::Compact),
                Some("--medium") => existing_state.set_size(SizePreset::Medium),
                Some("--large") => existing_state.set_size(SizePreset::Large),
                _ => {
                    existing_state.dock_bottom();
                    existing_state.win.window.show_all();
                }
            }
            return;
        }

        let initial_size = match arg.as_deref() {
            Some("--compact") => SizePreset::Compact,
            Some("--medium") => SizePreset::Medium,
            Some("--large") => SizePreset::Large,
            _ => load_saved_size(),
        };

        let win = Rc::new(MuaWindow::new(
            gtk_app,
            "Unity Keyboard",
            960,
            initial_size.height(),
            10.0,
        ));
        win.set_icon_name("input-keyboard-symbolic");
        win.window.style_context().add_class("osk-window");
        win.window.set_keep_above(true);
        win.window.set_accept_focus(false);
        win.window.set_focus_on_map(false);
        win.window.set_skip_taskbar_hint(true);
        win.window.set_skip_pager_hint(true);
        win.window.set_type_hint(gdk::WindowTypeHint::Dock);
        win.window.stick();

        let layer_lbl = gtk::Label::new(Some("QWERTY"));
        layer_lbl.style_context().add_class("mua-dim");
        win.header_right.pack_start(&layer_lbl, false, false, 8);

        let btn_compact = gtk::Button::with_label("Compact");
        btn_compact.style_context().add_class("osk-mini");
        btn_compact.set_can_focus(false);

        let btn_medium = gtk::Button::with_label("Medium");
        btn_medium.style_context().add_class("osk-mini");
        btn_medium.set_can_focus(false);

        let btn_large = gtk::Button::with_label("Large");
        btn_large.style_context().add_class("osk-mini");
        btn_large.set_can_focus(false);

        let btn_hide = gtk::Button::with_label("Hide");
        btn_hide.style_context().add_class("osk-mini");
        btn_hide.set_can_focus(false);

        let btn_close = gtk::Button::with_label("Close");
        btn_close.style_context().add_class("osk-mini");
        btn_close.set_can_focus(false);

        win.header_right.pack_start(&btn_compact, false, false, 2);
        win.header_right.pack_start(&btn_medium, false, false, 2);
        win.header_right.pack_start(&btn_large, false, false, 2);
        win.header_right.pack_start(&btn_hide, false, false, 4);
        win.header_right.pack_start(&btn_close, false, false, 2);

        let keys_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        keys_box.set_border_width(8);
        win.content_area.pack_start(&keys_box, true, true, 0);

        let state = Rc::new(OskState {
            win: win.clone(),
            keys_box,
            layer_lbl,
            backend: detect_backend(),
            layer: Cell::new(Layer::Qwerty),
            shift: Cell::new(false),
            caps: Cell::new(false),
            mods: RefCell::new(HashSet::new()),
            size: Cell::new(initial_size),
        });

        {
            let st = state.clone();
            btn_compact.connect_clicked(move |_| st.set_size(SizePreset::Compact));
        }
        {
            let st = state.clone();
            btn_medium.connect_clicked(move |_| st.set_size(SizePreset::Medium));
        }
        {
            let st = state.clone();
            btn_large.connect_clicked(move |_| st.set_size(SizePreset::Large));
        }
        {
            let w = win.window.clone();
            btn_hide.connect_clicked(move |_| w.iconify());
        }
        {
            let w = win.window.clone();
            btn_close.connect_clicked(move |_| w.close());
        }

        // Global Menu for Unity Top Panel / HUD
        {
            let s1 = state.clone();
            let s2 = state.clone();
            let s3 = state.clone();
            let sc = state.clone();
            let sm = state.clone();
            let sl = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Keyboard",
                vec![
                    MuaMenuItem::action("_QWERTY Layer", "layer-qwerty", None, move || {
                        s1.layer.set(Layer::Qwerty);
                        s1.rebuild();
                    }),
                    MuaMenuItem::action("_Symbols (?123)", "layer-symbols", None, move || {
                        s2.layer.set(Layer::Symbols);
                        s2.rebuild();
                    }),
                    MuaMenuItem::action("_Navigation Layer", "layer-nav", None, move || {
                        s3.layer.set(Layer::Nav);
                        s3.rebuild();
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("Size: _Compact", "size-compact", None, move || {
                        sc.set_size(SizePreset::Compact);
                    }),
                    MuaMenuItem::action("Size: _Medium", "size-medium", None, move || {
                        sm.set_size(SizePreset::Medium);
                    }),
                    MuaMenuItem::action("Size: _Large", "size-large", None, move || {
                        sl.set_size(SizePreset::Large);
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Close Keyboard", "quit", Some("<Control>q"), move || {
                        w_q.close();
                    }),
                ],
            );
        }

        state.rebuild();
        state.dock_bottom();
        *ss_act.borrow_mut() = Some(state.clone());

        if arg.as_deref() != Some("--hide") {
            win.show_all();
            state.dock_bottom();
        }
    })
}
