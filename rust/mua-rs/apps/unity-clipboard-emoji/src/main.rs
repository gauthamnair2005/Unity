//! Unity 7.8 Clipboard History & Emoji Picker (`unity-clipboard-emoji`) — Native Rust MUA
//! Supports `--clipboard` and `--emoji` CLI flags, two lenses via `MuaLensBar`:
//!   1. Clipboard: live 1.2s watcher (`wl-paste` / `xclip` / GTK), up to 50 items persisted in
//!      `~/.cache/unity-7.8/clipboard-history.json`, search, pin, delete, click-to-copy, clear.
//!   2. Emoji & Symbols: categorized searchable emoji grid (Smileys, People, Nature, Food,
//!      Objects, Symbols, Flags), recently used bar, click-to-copy with toast notification.

use mua_sdk::prelude::*;
use std::cell::RefCell;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_CLIPS: usize = 50;

#[derive(Clone)]
struct ClipItem {
    text: String,
    timestamp: u64,
    pinned: bool,
}

fn cache_dir() -> PathBuf {
    let base = std::env::var("XDG_CACHE_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir().join(".cache"));
    let dir = base.join("unity-7.8");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn history_path() -> PathBuf {
    cache_dir().join("clipboard-history.json")
}

fn recent_emoji_path() -> PathBuf {
    cache_dir().join("emoji-recent.json")
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn format_age(ts: u64) -> String {
    let now = now_unix();
    let diff = now.saturating_sub(ts);
    if diff < 60 {
        "just now".to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86400)
    }
}

fn load_clips() -> Vec<ClipItem> {
    let Some(val) = read_json(&history_path()) else {
        return Vec::new();
    };
    let Some(arr) = val.as_array() else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|item| {
            let text = item.get("text")?.as_str()?.to_string();
            let timestamp = item.get("timestamp").and_then(|v| v.as_u64()).unwrap_or(0);
            let pinned = item.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false);
            Some(ClipItem {
                text,
                timestamp,
                pinned,
            })
        })
        .take(MAX_CLIPS)
        .collect()
}

fn save_clips(clips: &[ClipItem]) {
    let arr: Vec<serde_json::Value> = clips
        .iter()
        .take(MAX_CLIPS)
        .map(|c| {
            serde_json::json!({
                "text": c.text,
                "timestamp": c.timestamp,
                "pinned": c.pinned,
            })
        })
        .collect();
    let _ = write_json(&history_path(), &serde_json::Value::Array(arr));
}

fn load_recent_emojis() -> Vec<String> {
    read_json(&recent_emoji_path())
        .and_then(|v| v.as_array().cloned())
        .map(|arr| {
            arr.into_iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .take(16)
                .collect()
        })
        .unwrap_or_default()
}

fn save_recent_emojis(recent: &[String]) {
    let arr: Vec<serde_json::Value> = recent
        .iter()
        .take(16)
        .map(|s| serde_json::Value::String(s.clone()))
        .collect();
    let _ = write_json(&recent_emoji_path(), &serde_json::Value::Array(arr));
}

fn read_system_clipboard() -> Option<String> {
    let is_wayland = std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);
    if is_wayland {
        if let Some(txt) = cmd_output("wl-paste", &["--no-newline", "--type", "text/plain"]) {
            if !txt.trim().is_empty() {
                return Some(txt);
            }
        }
        if let Some(txt) = cmd_output("wl-paste", &["--no-newline"]) {
            if !txt.trim().is_empty() {
                return Some(txt);
            }
        }
    }
    if let Some(txt) = cmd_output("xclip", &["-o", "-selection", "clipboard"]) {
        if !txt.trim().is_empty() {
            return Some(txt);
        }
    }
    let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    cb.wait_for_text()
        .map(|s| s.to_string())
        .filter(|s| !s.trim().is_empty())
}

fn copy_to_system_clipboard(text: &str) {
    let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
    cb.set_text(text);
    cb.store();

    let is_wayland = std::env::var("WAYLAND_DISPLAY")
        .map(|v| !v.trim().is_empty())
        .unwrap_or(false);

    if is_wayland {
        if let Ok(mut child) = Command::new("wl-copy")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            return;
        }
    }
    if let Ok(mut child) = Command::new("xclip")
        .args(["-selection", "clipboard", "-in"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
    }
}

const EMOJI_CATS: &[(&str, &str, &[(&str, &str)])] = &[
    (
        "Smileys",
        "😀",
        &[
            ("😀", "grinning smile happy joy"),
            ("😃", "smiley happy grin"),
            ("😄", "smile laugh happy"),
            ("😁", "beaming grin teeth"),
            ("😆", "laughing haha xd"),
            ("😅", "sweat smile nervous relief"),
            ("🤣", "rofl rolling laughing"),
            ("😂", "joy tears laugh lol"),
            ("🙂", "slightly smiling"),
            ("🙃", "upside down silly"),
            ("😉", "wink flirt"),
            ("😊", "blush warm happy"),
            ("😇", "angel halo innocent"),
            ("🥰", "smiling hearts love adore"),
            ("😍", "heart eyes love crush"),
            ("🤩", "star struck wow excited"),
            ("😘", "kiss blow heart"),
            ("😋", "yum delicious food"),
            ("😛", "tongue playful"),
            ("😜", "wink tongue crazy"),
            ("🤪", "zany goofy wild"),
            ("🤑", "money rich dollar"),
            ("🤗", "hug warm hands"),
            ("🤭", "oops giggle hand mouth"),
            ("🤫", "shush quiet secret"),
            ("🤔", "thinking hmm wonder"),
            ("🤨", "raised eyebrow skeptical"),
            ("😐", "neutral meh blank"),
            ("😏", "smirk sly smug"),
            ("🙄", "eye roll whatever"),
            ("😬", "grimace awkward"),
            ("😌", "relieved peaceful calm"),
            ("😔", "pensive sad down"),
            ("😴", "sleeping zzz tired"),
            ("😷", "mask sick medical"),
            ("🤒", "thermometer fever sick"),
            ("🥵", "hot heat sweat"),
            ("🥶", "cold freezing ice"),
            ("🤯", "exploding head mind blown"),
            ("🥳", "party celebrate birthday"),
            ("😎", "cool sunglasses awesome"),
            ("🤓", "nerd glasses geek"),
            ("🧐", "monocle inspect"),
            ("😕", "confused unsure"),
            ("😮", "open mouth surprised"),
            ("😲", "astonished shocked"),
            ("😳", "flushed embarrassed"),
            ("🥺", "pleading puppy eyes"),
            ("😢", "cry tear sad"),
            ("😭", "loudly crying sob"),
            ("😱", "scream fear omg"),
            ("😤", "triumph steam angry"),
            ("😡", "mad angry red"),
            ("🤬", "cursing angry"),
            ("😈", "smiling imp devil"),
            ("💀", "skull dead rip"),
            ("💩", "poop pile"),
            ("🤡", "clown silly"),
            ("👻", "ghost spooky boo"),
            ("👽", "alien ufo space"),
            ("🤖", "robot bot ai"),
        ],
    ),
    (
        "People",
        "👋",
        &[
            ("👋", "wave hello bye hi"),
            ("🤚", "raised back hand"),
            ("✋", "raised hand stop"),
            ("🖖", "vulcan spock"),
            ("👌", "ok okay perfect"),
            ("🤌", "pinched fingers"),
            ("✌️", "victory peace two"),
            ("🤞", "crossed fingers luck hope"),
            ("🤟", "love you gesture"),
            ("🤘", "rock on metal"),
            ("🤙", "call me shaka"),
            ("👈", "point left"),
            ("👉", "point right"),
            ("👆", "point up"),
            ("👇", "point down"),
            ("👍", "thumbs up yes like approve"),
            ("👎", "thumbs down no dislike"),
            ("✊", "raised fist power"),
            ("👊", "fist bump punch"),
            ("👏", "clap applause bravo"),
            ("🙌", "raising hands hooray praise"),
            ("🤝", "handshake deal agree"),
            ("🙏", "pray please thanks namaste"),
            ("✍️", "writing hand pen"),
            ("💪", "muscle strong flex"),
            ("🧠", "brain smart mind"),
            ("👀", "eyes look watch"),
            ("🤷", "shrug dunno idk"),
            ("🤦", "facepalm doh"),
            ("🙋", "raising hand volunteer"),
            ("🙇", "bowing sorry thanks"),
            ("🧑‍💻", "technologist coder developer"),
            ("👨‍💻", "man technologist coder"),
            ("👩‍💻", "woman technologist coder"),
            ("🧑‍🚀", "astronaut space"),
            ("🧑‍🎨", "artist painter"),
            ("💃", "dancer party"),
            ("🏃", "runner sprint"),
        ],
    ),
    (
        "Nature",
        "🌿",
        &[
            ("🐶", "dog puppy pet"),
            ("🐱", "cat kitty pet"),
            ("🦊", "fox"),
            ("🐻", "bear"),
            ("🐼", "panda"),
            ("🐨", "koala"),
            ("🦁", "lion"),
            ("🐯", "tiger"),
            ("🐸", "frog"),
            ("🐵", "monkey"),
            ("🙈", "see no evil monkey"),
            ("🐧", "penguin linux tux"),
            ("🦅", "eagle"),
            ("🦉", "owl wise"),
            ("🐺", "wolf"),
            ("🦄", "unicorn magic"),
            ("🐝", "bee honey"),
            ("🦋", "butterfly"),
            ("🐢", "turtle slow"),
            ("🐍", "snake python"),
            ("🐙", "octopus"),
            ("🐬", "dolphin"),
            ("🐳", "whale docker"),
            ("🌸", "cherry blossom flower"),
            ("🌹", "rose flower"),
            ("🌻", "sunflower"),
            ("🌲", "evergreen tree"),
            ("🍀", "four leaf clover luck"),
            ("🌿", "herb leaf plant"),
            ("🌍", "earth globe world"),
            ("🌙", "crescent moon night"),
            ("☀️", "sun bright sunny"),
            ("⛅", "partly cloudy weather"),
            ("🌧️", "rain cloud weather"),
            ("❄️", "snowflake winter"),
            ("⛈️", "thunderstorm"),
            ("🌈", "rainbow pride"),
            ("🔥", "fire flame hot lit"),
            ("⚡", "lightning zap fast"),
            ("✨", "sparkles magic shine"),
            ("⭐", "star favorite"),
            ("🌊", "ocean wave water"),
        ],
    ),
    (
        "Food",
        "🍕",
        &[
            ("🍎", "red apple fruit"),
            ("🍊", "orange tangerine"),
            ("🍋", "lemon"),
            ("🍌", "banana"),
            ("🍉", "watermelon"),
            ("🍇", "grapes"),
            ("🍓", "strawberry"),
            ("🍒", "cherries"),
            ("🥭", "mango"),
            ("🍍", "pineapple"),
            ("🥑", "avocado"),
            ("🍅", "tomato"),
            ("🥕", "carrot"),
            ("🌶️", "hot pepper spicy"),
            ("🍞", "bread"),
            ("🥐", "croissant"),
            ("🧀", "cheese"),
            ("🥞", "pancakes"),
            ("🍔", "burger hamburger"),
            ("🍟", "fries french"),
            ("🍕", "pizza slice"),
            ("🥪", "sandwich"),
            ("🌮", "taco"),
            ("🌯", "burrito"),
            ("🍜", "ramen noodles soup"),
            ("🍝", "spaghetti pasta"),
            ("🍣", "sushi"),
            ("🍛", "curry rice"),
            ("🍦", "ice cream"),
            ("🍩", "donut doughnut"),
            ("🍪", "cookie"),
            ("🎂", "birthday cake"),
            ("🍰", "shortcake"),
            ("🍫", "chocolate bar"),
            ("🍿", "popcorn movie"),
            ("☕", "coffee hot cafe"),
            ("🍵", "tea green"),
            ("🍺", "beer mug"),
            ("🍷", "wine glass"),
            ("🥂", "clinking glasses cheers"),
            ("🧋", "bubble tea boba"),
        ],
    ),
    (
        "Objects",
        "💡",
        &[
            ("💻", "laptop computer pc"),
            ("🖥️", "desktop computer monitor"),
            ("⌨️", "keyboard typing"),
            ("🖱️", "mouse computer"),
            ("🖨️", "printer"),
            ("📱", "mobile phone smartphone"),
            ("🔋", "battery power"),
            ("🔌", "electric plug"),
            ("💡", "light bulb idea"),
            ("📷", "camera photo"),
            ("🎥", "movie camera video"),
            ("🎧", "headphones audio music"),
            ("🎤", "microphone mic"),
            ("🎵", "musical note music"),
            ("🔊", "speaker loud volume"),
            ("🔇", "muted speaker silent"),
            ("🔔", "bell notification"),
            ("📚", "books study library"),
            ("📝", "memo note edit"),
            ("📄", "page document file"),
            ("📁", "file folder directory"),
            ("📦", "package box archive"),
            ("✉️", "envelope mail email"),
            ("📎", "paperclip attach"),
            ("📌", "pushpin pin"),
            ("✂️", "scissors cut"),
            ("🗑️", "wastebasket trash delete"),
            ("🔒", "locked security"),
            ("🔓", "unlocked"),
            ("🔑", "key password"),
            ("🔨", "hammer build"),
            ("🔧", "wrench tool fix"),
            ("⚙️", "gear settings config"),
            ("🧪", "test tube science"),
            ("🎁", "wrapped gift present"),
            ("🎉", "party popper tada"),
            ("🏆", "trophy winner award"),
            ("🎯", "bullseye target goal"),
            ("🎮", "video game controller"),
            ("🚀", "rocket launch space"),
            ("✈️", "airplane flight travel"),
            ("🚗", "car auto drive"),
        ],
    ),
    (
        "Symbols",
        "✅",
        &[
            ("❤️", "red heart love"),
            ("🧡", "orange heart ubuntu"),
            ("💛", "yellow heart"),
            ("💚", "green heart"),
            ("💙", "blue heart"),
            ("💜", "purple heart unity"),
            ("🖤", "black heart"),
            ("🤍", "white heart"),
            ("💔", "broken heart sad"),
            ("💯", "hundred 100 perfect"),
            ("✅", "check mark button yes done ok"),
            ("❌", "cross mark no error wrong"),
            ("⚠️", "warning alert caution"),
            ("❗", "exclamation mark important"),
            ("❓", "question mark help"),
            ("ℹ️", "information info"),
            ("🚫", "prohibited forbidden"),
            ("⛔", "no entry stop"),
            ("♻️", "recycling"),
            ("➕", "plus add"),
            ("➖", "minus subtract"),
            ("✖️", "multiply"),
            ("♾️", "infinity"),
            ("➡️", "right arrow next"),
            ("⬅️", "left arrow back"),
            ("⬆️", "up arrow"),
            ("⬇️", "down arrow"),
            ("↩️", "return back arrow"),
            ("🔄", "refresh reload sync"),
            ("▶️", "play button"),
            ("⏸️", "pause button"),
            ("⏹️", "stop button"),
            ("🔍", "magnifying glass search"),
            ("💬", "speech balloon chat"),
            ("©️", "copyright"),
            ("®️", "registered"),
            ("™️", "trademark"),
            ("🔴", "red circle"),
            ("🟠", "orange circle"),
            ("🟡", "yellow circle"),
            ("🟢", "green circle"),
            ("🔵", "blue circle"),
            ("🟣", "purple circle"),
        ],
    ),
    (
        "Flags",
        "🏁",
        &[
            ("🏁", "checkered flag finish race"),
            ("🚩", "triangular flag red"),
            ("🏳️", "white flag"),
            ("🏴", "black flag"),
            ("🏳️‍🌈", "rainbow pride flag"),
            ("🇮🇳", "india flag in"),
            ("🇺🇸", "usa united states america flag"),
            ("🇬🇧", "uk united kingdom britain flag"),
            ("🇪🇺", "eu european union flag"),
            ("🇨🇦", "canada flag ca"),
            ("🇦🇺", "australia flag au"),
            ("🇩🇪", "germany flag de"),
            ("🇫🇷", "france flag fr"),
            ("🇯🇵", "japan flag jp"),
            ("🇰🇷", "south korea flag kr"),
            ("🇧🇷", "brazil flag br"),
            ("🇮🇹", "italy flag it"),
            ("🇪🇸", "spain flag es"),
            ("🇳🇱", "netherlands flag nl"),
            ("🇸🇪", "sweden flag se"),
            ("🇨🇭", "switzerland flag ch"),
            ("🇸🇬", "singapore flag sg"),
            ("🇺🇦", "ukraine flag ua"),
            ("🇲🇽", "mexico flag mx"),
        ],
    ),
];

struct AppState {
    win: Rc<MuaWindow>,
    stack: gtk::Stack,
    lens_bar: MuaLensBar,
    clips: RefCell<Vec<ClipItem>>,
    last_seen: RefCell<String>,
    clip_query: RefCell<String>,
    clip_list: gtk::Box,
    clip_count_lbl: gtk::Label,
    clip_search: gtk::Entry,
    emoji_query: RefCell<String>,
    emoji_cat: RefCell<String>,
    emoji_flow: gtk::FlowBox,
    emoji_recent_box: gtk::Box,
    emoji_recent: RefCell<Vec<String>>,
    emoji_search: gtk::Entry,
}

impl AppState {
    fn rebuild_clips(self: &Rc<Self>) {
        for ch in self.clip_list.children() {
            self.clip_list.remove(&ch);
        }
        let q = self.clip_query.borrow().to_lowercase();
        let clips = self.clips.borrow().clone();
        self.clip_count_lbl
            .set_text(&format!("{} / {} items", clips.len(), MAX_CLIPS));

        // Show pinned items first, then newest
        let mut indices: Vec<usize> = (0..clips.len()).collect();
        indices.sort_by_key(|&i| (!clips[i].pinned, i));

        let mut shown = 0usize;
        for idx in indices {
            let item = &clips[idx];
            if !q.is_empty() && !item.text.to_lowercase().contains(&q) {
                continue;
            }
            shown += 1;

            let card = MuaGlassCard::new(4);
            let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 8);

            let preview_lines: Vec<&str> = item.text.lines().take(3).collect();
            let mut preview = preview_lines.join("\n");
            if preview.chars().count() > 160 {
                preview = preview.chars().take(160).collect::<String>() + "…";
            } else if item.text.lines().count() > 3 {
                preview.push('…');
            }

            let click_btn = gtk::Button::new();
            click_btn.style_context().add_class("mua-tile");
            let col = gtk::Box::new(gtk::Orientation::Vertical, 3);
            let txt_lbl = gtk::Label::new(Some(&preview));
            txt_lbl.set_xalign(0.0);
            txt_lbl.set_line_wrap(true);
            txt_lbl.set_ellipsize(pango::EllipsizeMode::End);
            txt_lbl.set_max_width_chars(46);
            col.pack_start(&txt_lbl, false, false, 0);

            let meta_lbl = gtk::Label::new(None);
            meta_lbl.set_xalign(0.0);
            meta_lbl.style_context().add_class("mua-dim");
            let pin_tag = if item.pinned { "📌 Pinned · " } else { "" };
            meta_lbl.set_markup(&format!(
                "<small>{}{} chars · {}</small>",
                pin_tag,
                item.text.chars().count(),
                format_age(item.timestamp)
            ));
            col.pack_start(&meta_lbl, false, false, 0);
            click_btn.add(&col);

            {
                let st = self.clone();
                let txt = item.text.clone();
                click_btn.connect_clicked(move |_| {
                    *st.last_seen.borrow_mut() = txt.clone();
                    copy_to_system_clipboard(&txt);
                    st.win.show_toast("Copied to clipboard!", 1600);
                });
            }
            hbox.pack_start(&click_btn, true, true, 0);

            let btn_col = gtk::Box::new(gtk::Orientation::Vertical, 4);
            btn_col.set_valign(gtk::Align::Center);

            let b_pin = gtk::Button::with_label(if item.pinned { "★" } else { "☆" });
            b_pin.style_context().add_class("mua-icon-btn");
            b_pin.set_tooltip_text(Some(if item.pinned { "Unpin" } else { "Pin item" }));
            {
                let st = self.clone();
                b_pin.connect_clicked(move |_| {
                    {
                        let mut list = st.clips.borrow_mut();
                        if let Some(c) = list.get_mut(idx) {
                            c.pinned = !c.pinned;
                        }
                        save_clips(&list);
                    }
                    st.rebuild_clips();
                });
            }

            let b_del = gtk::Button::with_label("×");
            b_del.style_context().add_class("mua-icon-btn");
            b_del.set_tooltip_text(Some("Delete item"));
            {
                let st = self.clone();
                b_del.connect_clicked(move |_| {
                    {
                        let mut list = st.clips.borrow_mut();
                        if idx < list.len() {
                            list.remove(idx);
                        }
                        save_clips(&list);
                    }
                    st.rebuild_clips();
                });
            }

            btn_col.pack_start(&b_pin, false, false, 0);
            btn_col.pack_start(&b_del, false, false, 0);
            hbox.pack_end(&btn_col, false, false, 0);

            card.widget.pack_start(&hbox, false, false, 0);
            self.clip_list.pack_start(&card.widget, false, false, 0);
        }

        if shown == 0 {
            let empty = gtk::Label::new(Some(if clips.is_empty() {
                "Clipboard history is empty — copy any text to capture it automatically."
            } else {
                "No clipboard items match your search."
            }));
            empty.style_context().add_class("mua-dim");
            empty.set_margin_top(32);
            empty.set_line_wrap(true);
            self.clip_list.pack_start(&empty, false, false, 0);
        }
        self.clip_list.show_all();
    }

    fn poll_clipboard(self: &Rc<Self>) {
        let Some(txt) = read_system_clipboard() else {
            return;
        };
        if *self.last_seen.borrow() == txt {
            return;
        }
        *self.last_seen.borrow_mut() = txt.clone();

        {
            let mut list = self.clips.borrow_mut();
            let was_pinned = list
                .iter()
                .find(|c| c.text == txt)
                .map(|c| c.pinned)
                .unwrap_or(false);
            list.retain(|c| c.text != txt);
            list.insert(
                0,
                ClipItem {
                    text: txt,
                    timestamp: now_unix(),
                    pinned: was_pinned,
                },
            );
            // Keep max 50 items (prefer keeping pinned items)
            while list.len() > MAX_CLIPS {
                if let Some(pos) = list.iter().rposition(|c| !c.pinned) {
                    list.remove(pos);
                } else {
                    list.pop();
                }
            }
            save_clips(&list);
        }
        self.rebuild_clips();
    }

    fn clear_history(self: &Rc<Self>) {
        {
            let mut list = self.clips.borrow_mut();
            list.clear();
            save_clips(&list);
        }
        self.rebuild_clips();
        self.win.show_toast("Clipboard history cleared", 1800);
    }

    fn rebuild_recent_emojis(self: &Rc<Self>) {
        for ch in self.emoji_recent_box.children() {
            self.emoji_recent_box.remove(&ch);
        }
        let recents = self.emoji_recent.borrow().clone();
        if recents.is_empty() {
            let lbl = gtk::Label::new(Some("Recently used emojis appear here"));
            lbl.style_context().add_class("mua-dim");
            self.emoji_recent_box.pack_start(&lbl, false, false, 4);
        } else {
            for em in recents.into_iter().take(12) {
                let b = gtk::Button::new();
                b.style_context().add_class("mua-tile");
                let l = gtk::Label::new(None);
                l.set_markup(&format!("<span size='16000'>{em}</span>"));
                b.add(&l);
                let st = self.clone();
                let em_c = em.clone();
                b.connect_clicked(move |_| st.pick_emoji(&em_c));
                self.emoji_recent_box.pack_start(&b, false, false, 0);
            }
        }
        self.emoji_recent_box.show_all();
    }

    fn pick_emoji(self: &Rc<Self>, em: &str) {
        *self.last_seen.borrow_mut() = em.to_string();
        copy_to_system_clipboard(em);
        {
            let mut rec = self.emoji_recent.borrow_mut();
            rec.retain(|e| e != em);
            rec.insert(0, em.to_string());
            rec.truncate(16);
            save_recent_emojis(&rec);
        }
        self.rebuild_recent_emojis();
        self.win
            .show_toast(&format!("Copied {em} to clipboard!"), 1600);
    }

    fn rebuild_emojis(self: &Rc<Self>) {
        for ch in self.emoji_flow.children() {
            self.emoji_flow.remove(&ch);
        }
        let q = self.emoji_query.borrow().to_lowercase();
        let cat = self.emoji_cat.borrow().clone();

        for &(cat_name, _icon, items) in EMOJI_CATS {
            if cat != "All" && cat != cat_name && q.is_empty() {
                continue;
            }
            for &(em, kw) in items {
                if !q.is_empty()
                    && !kw.to_lowercase().contains(&q)
                    && !cat_name.to_lowercase().contains(&q)
                    && !em.contains(&q)
                {
                    continue;
                }
                let btn = gtk::Button::new();
                btn.style_context().add_class("mua-tile");
                btn.set_tooltip_text(Some(&format!("{kw} ({cat_name})")));
                btn.set_size_request(46, 46);
                let lbl = gtk::Label::new(None);
                lbl.set_markup(&format!("<span size='20000'>{em}</span>"));
                btn.add(&lbl);
                let st = self.clone();
                let em_owned = em.to_string();
                btn.connect_clicked(move |_| st.pick_emoji(&em_owned));
                self.emoji_flow.add(&btn);
            }
        }
        self.emoji_flow.show_all();
    }

    fn select_lens(&self, lens: &str) {
        self.lens_bar.select(lens);
        self.stack.set_visible_child_name(lens);
    }
}

fn parse_lens_arg(args: &[String]) -> Option<&'static str> {
    for a in args {
        match a.trim().to_lowercase().as_str() {
            "--emoji" | "emoji" | "-e" => return Some("emoji"),
            "--clipboard" | "clipboard" | "-c" => return Some("clipboard"),
            _ => {}
        }
    }
    None
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.ClipboardEmoji");
    app.app.set_flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE);

    let pending_lens: Rc<RefCell<Option<&'static str>>> = Rc::new(RefCell::new(None));
    {
        let pl = pending_lens.clone();
        app.app.connect_command_line(move |a, cmd| {
            let args: Vec<String> = cmd
                .arguments()
                .into_iter()
                .skip(1)
                .map(|s| s.to_string_lossy().into_owned())
                .collect();
            *pl.borrow_mut() = parse_lens_arg(&args);
            a.activate();
            0
        });
    }

    let state_slot: Rc<RefCell<Option<Rc<AppState>>>> = Rc::new(RefCell::new(None));
    let pl_act = pending_lens.clone();
    let ss_act = state_slot.clone();

    app.run_with(move |gtk_app| {
        let req_lens = pl_act.borrow_mut().take();
        if let Some(st) = ss_act.borrow().as_ref() {
            if let Some(l) = req_lens {
                st.select_lens(l);
            }
            st.win.window.present();
            return;
        }

        let start_lens = req_lens.unwrap_or("clipboard");

        let win = Rc::new(MuaWindow::new(
            gtk_app,
            "Clipboard & Emoji",
            560,
            640,
            10.0,
        ));
        win.set_icon_name("edit-paste-symbolic");

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        win.content_area.pack_start(&stack, true, true, 0);

        // --- Lens 1: Clipboard History ---
        let clip_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        clip_page.set_border_width(14);

        let clip_top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let clip_count_lbl = gtk::Label::new(Some("0 / 50 items"));
        clip_count_lbl.style_context().add_class("mua-dim");
        let btn_clear = gtk::Button::with_label("Clear History");
        btn_clear.style_context().add_class("mua-btn");
        clip_top.pack_start(
            &mua_section_header("Clipboard History", Some("edit-paste-symbolic")),
            true,
            true,
            0,
        );
        clip_top.pack_end(&btn_clear, false, false, 0);
        clip_top.pack_end(&clip_count_lbl, false, false, 6);
        clip_page.pack_start(&clip_top, false, false, 0);

        let clip_search_wrap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        clip_search_wrap.style_context().add_class("mua-search-wrap");
        let clip_search = mua_search_bar("Search clipboard history…", |_| {});
        clip_search_wrap.pack_start(&clip_search, true, true, 0);
        clip_page.pack_start(&clip_search_wrap, false, false, 0);

        let clip_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        clip_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let clip_list = gtk::Box::new(gtk::Orientation::Vertical, 8);
        clip_sc.add(&clip_list);
        clip_page.pack_start(&clip_sc, true, true, 0);
        stack.add_named(&clip_page, "clipboard");

        // --- Lens 2: Emoji & Symbols ---
        let emoji_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        emoji_page.set_border_width(14);

        emoji_page.pack_start(
            &mua_section_header("Emoji & Symbols", Some("face-smile-symbolic")),
            false,
            false,
            0,
        );

        let em_search_wrap = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        em_search_wrap.style_context().add_class("mua-search-wrap");
        let emoji_search = mua_search_bar("Search emoji by name or keyword…", |_| {});
        em_search_wrap.pack_start(&emoji_search, true, true, 0);
        emoji_page.pack_start(&em_search_wrap, false, false, 0);

        // Recent bar
        let recent_card = MuaGlassCard::new(4);
        let emoji_recent_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        recent_card.widget.pack_start(&emoji_recent_box, false, false, 0);
        emoji_page.pack_start(&recent_card.widget, false, false, 0);

        // Category pills
        let cat_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        cat_sc.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
        let cat_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let mut cat_btns: Vec<(String, gtk::Button)> = Vec::new();
        {
            let b_all = gtk::Button::with_label("All");
            b_all.style_context().add_class("mua-btn");
            b_all.style_context().add_class("mua-btn-accent");
            cat_row.pack_start(&b_all, false, false, 0);
            cat_btns.push(("All".to_string(), b_all));
        }
        for &(cname, icon, _) in EMOJI_CATS {
            let b = gtk::Button::with_label(&format!("{icon} {cname}"));
            b.style_context().add_class("mua-btn");
            cat_row.pack_start(&b, false, false, 0);
            cat_btns.push((cname.to_string(), b));
        }
        cat_sc.add(&cat_row);
        emoji_page.pack_start(&cat_sc, false, false, 0);

        // Emoji FlowBox
        let em_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        em_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let emoji_flow = gtk::FlowBox::new();
        emoji_flow.set_selection_mode(gtk::SelectionMode::None);
        emoji_flow.set_row_spacing(4);
        emoji_flow.set_column_spacing(4);
        emoji_flow.set_max_children_per_line(9);
        emoji_flow.set_homogeneous(true);
        em_sc.add(&emoji_flow);
        emoji_page.pack_start(&em_sc, true, true, 0);
        stack.add_named(&emoji_page, "emoji");

        // Bottom Lens Bar
        let stack_c = stack.clone();
        let lens_bar = MuaLensBar::new(
            &[
                ("clipboard", "Clipboard", "edit-paste-symbolic"),
                ("emoji", "Emoji & Symbols", "face-smile-symbolic"),
            ],
            move |lid| stack_c.set_visible_child_name(lid),
        );
        win.set_lens_bar(&lens_bar);

        let initial_clips = load_clips();
        let initial_last = initial_clips
            .first()
            .map(|c| c.text.clone())
            .unwrap_or_default();

        let state = Rc::new(AppState {
            win: win.clone(),
            stack: stack.clone(),
            lens_bar: lens_bar.clone(),
            clips: RefCell::new(initial_clips),
            last_seen: RefCell::new(initial_last),
            clip_query: RefCell::new(String::new()),
            clip_list,
            clip_count_lbl,
            clip_search: clip_search.clone(),
            emoji_query: RefCell::new(String::new()),
            emoji_cat: RefCell::new("All".to_string()),
            emoji_flow,
            emoji_recent_box,
            emoji_recent: RefCell::new(load_recent_emojis()),
            emoji_search: emoji_search.clone(),
        });

        // Wire search, clear, and category buttons
        {
            let st = state.clone();
            clip_search.connect_changed(move |e| {
                *st.clip_query.borrow_mut() = e.text().to_string();
                st.rebuild_clips();
            });
        }
        {
            let st = state.clone();
            btn_clear.connect_clicked(move |_| st.clear_history());
        }
        {
            let st = state.clone();
            emoji_search.connect_changed(move |e| {
                *st.emoji_query.borrow_mut() = e.text().to_string();
                st.rebuild_emojis();
            });
        }
        let cat_btns_rc = Rc::new(cat_btns);
        for (cname, btn) in cat_btns_rc.iter() {
            let st = state.clone();
            let all_btns = cat_btns_rc.clone();
            let target = cname.clone();
            btn.connect_clicked(move |_| {
                *st.emoji_cat.borrow_mut() = target.clone();
                for (n, b) in all_btns.iter() {
                    if n == &target {
                        b.style_context().add_class("mua-btn-accent");
                    } else {
                        b.style_context().remove_class("mua-btn-accent");
                    }
                }
                st.rebuild_emojis();
            });
        }

        // Global Menu (_Edit, _View, _Help)
        {
            let st_cp = state.clone();
            let st_cl = state.clone();
            let st_fs = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Edit",
                vec![
                    MuaMenuItem::action("_Copy Latest Clip", "copy-latest", Some("<Control>c"), move || {
                        if let Some(first) = st_cp.clips.borrow().first() {
                            copy_to_system_clipboard(&first.text);
                            st_cp.win.show_toast("Copied latest item!", 1500);
                        }
                    }),
                    MuaMenuItem::action("_Focus Search", "focus-search", Some("<Control>f"), move || {
                        if st_fs.stack.visible_child_name().as_deref() == Some("emoji") {
                            st_fs.emoji_search.grab_focus();
                        } else {
                            st_fs.clip_search.grab_focus();
                        }
                    }),
                    MuaMenuItem::action("C_lear Clipboard History", "clear-history", Some("<Control><Shift>Delete"), move || {
                        st_cl.clear_history();
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Control>q"), move || w_q.close()),
                ],
            );

            let st_v1 = state.clone();
            let st_v2 = state.clone();
            win.add_menu(
                gtk_app,
                "_View",
                vec![
                    MuaMenuItem::action("_Clipboard History", "view-clipboard", Some("<Control>1"), move || {
                        st_v1.select_lens("clipboard");
                    }),
                    MuaMenuItem::action("_Emoji & Symbols", "view-emoji", Some("<Control>2"), move || {
                        st_v2.select_lens("emoji");
                    }),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action(
                    "_About Clipboard & Emoji",
                    "about",
                    None,
                    move || {
                        show_mua_dialog(
                            &w_ab.window,
                            &w_ab.chameleon,
                            "Clipboard & Emoji 7.8.1 (Rust MUA)",
                            "Native Rust MUA Clipboard History manager and categorized Emoji & Symbols picker with live Wayland/X11 clipboard sync.",
                        );
                    },
                )],
            );
        }

        state.select_lens(start_lens);
        state.rebuild_clips();
        state.rebuild_recent_emojis();
        state.rebuild_emojis();
        state.poll_clipboard();

        // Live 1.2s clipboard watcher
        {
            let st = state.clone();
            glib::timeout_add_local(Duration::from_millis(1200), move || {
                st.poll_clipboard();
                glib::ControlFlow::Continue
            });
        }

        *ss_act.borrow_mut() = Some(state);
        win.show_all();
    })
}
