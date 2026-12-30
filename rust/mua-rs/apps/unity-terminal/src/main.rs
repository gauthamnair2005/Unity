//! Terminal (`unity-terminal`) — Native Rust Modern Unity App (MUA)
//! Multi-tab interactive shell emulator with live streaming stdout/stderr, ANSI colors,
//! command history (Up/Down), Tab completion, Ctrl+C interrupt, zoom, and shell switching.

use mua_sdk::gio::prelude::*;
use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

struct CliOpts {
    workdir: PathBuf,
    exec_cmd: Option<String>,
}

fn parse_cli() -> CliOpts {
    let mut workdir = std::env::current_dir().unwrap_or_else(|_| home_dir());
    let mut exec_cmd = None;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--working-directory" || a == "-d" {
            if let Some(next) = args.get(i + 1) {
                let p = PathBuf::from(next);
                if p.is_dir() {
                    workdir = p;
                }
                i += 2;
                continue;
            }
        } else if let Some(val) = a.strip_prefix("--working-directory=") {
            let p = PathBuf::from(val);
            if p.is_dir() {
                workdir = p;
            }
        } else if a == "-e" || a == "-c" || a == "--command" {
            if i + 1 < args.len() {
                exec_cmd = Some(args[i + 1..].join(" "));
                break;
            }
        } else if Path::new(a).is_dir() {
            workdir = PathBuf::from(a);
        }
        i += 1;
    }
    CliOpts { workdir, exec_cmd }
}

fn detect_shells() -> Vec<String> {
    let mut shells = Vec::new();
    if let Ok(env_sh) = std::env::var("SHELL") {
        if Path::new(&env_sh).is_file() {
            shells.push(env_sh);
        }
    }
    for cand in [
        "/bin/bash",
        "/usr/bin/bash",
        "/bin/zsh",
        "/usr/bin/zsh",
        "/usr/bin/fish",
        "/bin/sh",
    ] {
        if Path::new(cand).is_file() && !shells.iter().any(|s| s == cand) {
            shells.push(cand.to_string());
        }
    }
    if shells.is_empty() {
        shells.push("/bin/sh".to_string());
    }
    shells
}

fn get_username() -> String {
    std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "user".to_string())
}

fn get_hostname() -> String {
    fs::read_to_string("/etc/hostname")
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unity".to_string())
}

fn shorten_cwd(cwd: &Path) -> String {
    let h = home_dir();
    if cwd == h {
        "~".to_string()
    } else if let Ok(rel) = cwd.strip_prefix(&h) {
        format!("~/{}", rel.to_string_lossy())
    } else {
        cwd.to_string_lossy().to_string()
    }
}

fn history_file() -> PathBuf {
    config_dir("terminal").join("history.txt")
}

fn load_history() -> Vec<String> {
    fs::read_to_string(history_file())
        .map(|txt| {
            txt.lines()
                .map(|l| l.to_string())
                .filter(|l| !l.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn save_history(hist: &[String]) {
    let start = hist.len().saturating_sub(500);
    let data = hist[start..].join("\n");
    let _ = fs::write(history_file(), format!("{data}\n"));
}

#[derive(Clone)]
enum StreamEvent {
    Stdout(String),
    Stderr(String),
    Finished(i32),
}

struct AnsiSegment {
    text: String,
    fg_tag: Option<&'static str>,
    bold: bool,
}

fn parse_ansi_segments(input: &str) -> Vec<AnsiSegment> {
    let mut out = Vec::new();
    let mut fg: Option<&'static str> = None;
    let mut bold = false;
    let bytes = input.as_bytes();
    let mut i = 0;
    let mut cur = String::new();

    while i < bytes.len() {
        if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'[' {
            if !cur.is_empty() {
                out.push(AnsiSegment {
                    text: std::mem::take(&mut cur),
                    fg_tag: fg,
                    bold,
                });
            }
            i += 2;
            let start = i;
            while i < bytes.len() && !(bytes[i] >= 0x40 && bytes[i] <= 0x7e) {
                i += 1;
            }
            if i < bytes.len() {
                let code = bytes[i];
                let params = std::str::from_utf8(&bytes[start..i]).unwrap_or("");
                i += 1;
                if code == b'm' {
                    if params.is_empty() {
                        fg = None;
                        bold = false;
                    } else {
                        for p in params.split(';') {
                            match p {
                                "0" | "" => {
                                    fg = None;
                                    bold = false;
                                }
                                "1" => bold = true,
                                "22" => bold = false,
                                "30" | "90" => fg = Some("ansi-gray"),
                                "31" | "91" => fg = Some("ansi-red"),
                                "32" | "92" => fg = Some("ansi-green"),
                                "33" | "93" => fg = Some("ansi-yellow"),
                                "34" | "94" => fg = Some("ansi-blue"),
                                "35" | "95" => fg = Some("ansi-magenta"),
                                "36" | "96" => fg = Some("ansi-cyan"),
                                "37" | "97" => fg = Some("ansi-white"),
                                "39" => fg = None,
                                _ => {}
                            }
                        }
                    }
                }
            }
        } else if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b']' {
            // OSC sequence — skip until BEL or ST
            i += 2;
            while i < bytes.len() && bytes[i] != 0x07 {
                if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                    i += 2;
                    break;
                }
                i += 1;
            }
            if i < bytes.len() && bytes[i] == 0x07 {
                i += 1;
            }
        } else if bytes[i] == b'\r' {
            i += 1;
        } else {
            let ch = input[i..].chars().next().unwrap();
            cur.push(ch);
            i += ch.len_utf8();
        }
    }
    if !cur.is_empty() {
        out.push(AnsiSegment {
            text: cur,
            fg_tag: fg,
            bold,
        });
    }
    out
}

fn setup_text_tags(buf: &gtk::TextBuffer) {
    let palette = [
        ("ansi-gray", "#9CA3AF"),
        ("ansi-red", "#FF6B6B"),
        ("ansi-green", "#50FA7B"),
        ("ansi-yellow", "#F1FA8C"),
        ("ansi-blue", "#6CA6FF"),
        ("ansi-magenta", "#FF79C6"),
        ("ansi-cyan", "#8BE9FD"),
        ("ansi-white", "#FFFFFF"),
        ("prompt", "#FF9E64"),
        ("stderr", "#FF7B72"),
        ("meta", "#94A3B8"),
    ];
    let Some(tt) = buf.tag_table() else {
        return;
    };
    for (name, color) in palette {
        let tag = gtk::TextTag::new(Some(name));
        tag.set_foreground(Some(color));
        tt.add(&tag);
    }
    let bold = gtk::TextTag::new(Some("bold"));
    bold.set_weight(700);
    tt.add(&bold);
}

fn complete_input(cwd: &Path, text: &str) -> (Option<String>, Vec<String>) {
    let parts: Vec<&str> = text.split_whitespace().collect();
    let ends_space = text.ends_with(' ');
    let (prefix_str, token, is_first_word) = if ends_space || parts.is_empty() {
        (text.to_string(), "", parts.is_empty())
    } else {
        let last = *parts.last().unwrap();
        let before = &text[..text.len() - last.len()];
        (before.to_string(), last, parts.len() == 1)
    };

    let mut matches = Vec::new();
    // Path completion
    let (dir_part, name_prefix) = match token.rfind('/') {
        Some(idx) => (&token[..=idx], &token[idx + 1..]),
        None => ("", token),
    };
    let search_dir = if dir_part.is_empty() {
        cwd.to_path_buf()
    } else if dir_part.starts_with("~/") {
        home_dir().join(&dir_part[2..])
    } else if dir_part.starts_with('/') {
        PathBuf::from(dir_part)
    } else {
        cwd.join(dir_part)
    };
    if let Ok(rd) = fs::read_dir(&search_dir) {
        for ent in rd.flatten() {
            let n = ent.file_name().to_string_lossy().to_string();
            if n.starts_with(name_prefix) {
                let mut cand = format!("{dir_part}{n}");
                if ent.path().is_dir() {
                    cand.push('/');
                }
                matches.push(cand);
            }
        }
    }

    // Command completion from $PATH if completing first word with no slash
    if is_first_word && !token.contains('/') && !token.is_empty() {
        if let Ok(path_env) = std::env::var("PATH") {
            let mut seen = std::collections::HashSet::new();
            for dir in path_env.split(':') {
                if let Ok(rd) = fs::read_dir(dir) {
                    for ent in rd.flatten() {
                        let n = ent.file_name().to_string_lossy().to_string();
                        if n.starts_with(token) && seen.insert(n.clone()) {
                            matches.push(n);
                        }
                    }
                }
            }
        }
    }

    matches.sort();
    matches.dedup();
    if matches.is_empty() {
        return (None, matches);
    }
    if matches.len() == 1 {
        let mut completed = format!("{prefix_str}{}", matches[0]);
        if !completed.ends_with('/') {
            completed.push(' ');
        }
        return (Some(completed), matches);
    }
    // Common prefix
    let first = &matches[0];
    let mut common_len = first.len();
    for m in &matches[1..] {
        common_len = first
            .chars()
            .zip(m.chars())
            .take(common_len)
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
    }
    let common = &first[..common_len];
    if common.len() > token.len() {
        (Some(format!("{prefix_str}{common}")), matches)
    } else {
        (None, matches)
    }
}

struct TermTab {
    root: gtk::Box,
    tab_title: gtk::Label,
    textview: gtk::TextView,
    buffer: gtk::TextBuffer,
    prompt_lbl: gtk::Label,
    cmd_entry: gtk::Entry,
    btn_stop: gtk::Button,
    cwd: RefCell<PathBuf>,
    prev_cwd: RefCell<Option<PathBuf>>,
    env_vars: RefCell<HashMap<String, String>>,
    shell: RefCell<String>,
    history: RefCell<Vec<String>>,
    hist_idx: RefCell<Option<usize>>,
    running_pid: Arc<Mutex<Option<u32>>>,
}

impl TermTab {
    fn update_prompt(&self) {
        let cwd = self.cwd.borrow();
        let short = shorten_cwd(&cwd);
        let prompt = format!("{}@{}:{}$", get_username(), get_hostname(), short);
        self.prompt_lbl.set_text(&prompt);
        let tab_name = cwd
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("/")
            .to_string();
        self.tab_title.set_text(&tab_name);
    }

    fn append_styled(&self, text: &str, tags: &[&str]) {
        let mut end = self.buffer.end_iter();
        let start_offset = end.offset();
        self.buffer.insert(&mut end, text);
        if !tags.is_empty() {
            let start_it = self.buffer.iter_at_offset(start_offset);
            let end_it = self.buffer.end_iter();
            for &tname in tags {
                self.buffer.apply_tag_by_name(tname, &start_it, &end_it);
            }
        }
        let end2 = self.buffer.end_iter();
        if let Some(mark) = self.buffer.create_mark(None, &end2, false) {
            self.textview
                .scroll_to_mark(&mark, 0.0, false, 0.0, 1.0);
        }
    }

    fn append_ansi(&self, text: &str, is_stderr: bool) {
        let segs = parse_ansi_segments(text);
        for seg in segs {
            let mut tags: Vec<&str> = Vec::new();
            if let Some(fg) = seg.fg_tag {
                tags.push(fg);
            } else if is_stderr {
                tags.push("stderr");
            }
            if seg.bold {
                tags.push("bold");
            }
            self.append_styled(&seg.text, &tags);
        }
    }

    fn clear(&self) {
        self.buffer.set_text("");
    }

    fn interrupt(&self) {
        let pid_opt = *self.running_pid.lock().unwrap();
        if let Some(pid) = pid_opt {
            let p = pid.to_string();
            let _ = Command::new("pkill").args(["-INT", "-P", &p]).status();
            let _ = Command::new("kill").args(["-INT", &p]).status();
            let _ = Command::new("kill").args(["-TERM", &p]).status();
            self.append_styled("^C\n", &["ansi-red", "bold"]);
        }
    }

    fn run_command(self: &Rc<Self>, raw: &str, on_exit_tab: Rc<dyn Fn()>) {
        let cmd = raw.trim();
        if cmd.is_empty() {
            return;
        }
        // Record history
        {
            let mut hist = self.history.borrow_mut();
            if hist.last().map(|s| s.as_str()) != Some(cmd) {
                hist.push(cmd.to_string());
                save_history(&hist);
            }
        }
        *self.hist_idx.borrow_mut() = None;

        let prompt = self.prompt_lbl.text().to_string();
        self.append_styled(&format!("{prompt} "), &["prompt", "bold"]);
        self.append_styled(&format!("{cmd}\n"), &["ansi-white"]);

        // Builtins: clear, exit, cd, export, unset, history
        if cmd == "clear" {
            self.clear();
            return;
        }
        if cmd == "exit" {
            on_exit_tab();
            return;
        }
        if cmd == "history" {
            let hist = self.history.borrow();
            let mut out = String::new();
            for (i, h) in hist.iter().enumerate() {
                out.push_str(&format!("{:>4}  {}\n", i + 1, h));
            }
            self.append_styled(&out, &["meta"]);
            return;
        }
        if cmd == "cd" || cmd.starts_with("cd ") {
            let arg = cmd.strip_prefix("cd").unwrap_or("").trim();
            let target = if arg.is_empty() || arg == "~" {
                home_dir()
            } else if arg == "-" {
                self.prev_cwd.borrow().clone().unwrap_or_else(home_dir)
            } else if let Some(rest) = arg.strip_prefix("~/") {
                home_dir().join(rest)
            } else {
                let p = PathBuf::from(arg);
                if p.is_absolute() {
                    p
                } else {
                    self.cwd.borrow().join(p)
                }
            };
            match fs::canonicalize(&target) {
                Ok(canon) if canon.is_dir() => {
                    let old = self.cwd.borrow().clone();
                    *self.prev_cwd.borrow_mut() = Some(old);
                    *self.cwd.borrow_mut() = canon;
                    self.update_prompt();
                }
                _ => {
                    self.append_styled(&format!("cd: no such directory: {arg}\n"), &["stderr"]);
                }
            }
            return;
        }
        if let Some(rest) = cmd.strip_prefix("export ") {
            if let Some((k, v)) = rest.trim().split_once('=') {
                let key = k.trim().to_string();
                let val = v.trim().trim_matches('"').trim_matches('\'').to_string();
                self.env_vars.borrow_mut().insert(key, val);
                return;
            }
        }
        if let Some(rest) = cmd.strip_prefix("unset ") {
            self.env_vars.borrow_mut().remove(rest.trim());
            return;
        }

        // Prevent overlapping command if one is still running
        if self.running_pid.lock().unwrap().is_some() {
            self.append_styled(
                "[A command is currently running — press Ctrl+C or Stop first]\n",
                &["ansi-yellow"],
            );
            return;
        }

        let shell = self.shell.borrow().clone();
        let cwd = self.cwd.borrow().clone();
        let envs = self.env_vars.borrow().clone();
        let cmd_owned = cmd.to_string();
        let pid_slot = self.running_pid.clone();
        self.btn_stop.set_sensitive(true);

        let (tx, rx) = mpsc::channel::<StreamEvent>();
        std::thread::spawn(move || {
            let mut proc_cmd = Command::new(&shell);
            proc_cmd
                .arg("-c")
                .arg(&cmd_owned)
                .current_dir(&cwd)
                .env("TERM", "xterm-256color")
                .env("CLICOLOR", "1")
                .env("CLICOLOR_FORCE", "1")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            for (k, v) in envs {
                proc_cmd.env(k, v);
            }
            match proc_cmd.spawn() {
                Ok(mut child) => {
                    let pid = child.id();
                    *pid_slot.lock().unwrap() = Some(pid);

                    let stdout = child.stdout.take();
                    let stderr = child.stderr.take();

                    let tx_out = tx.clone();
                    let t_out = std::thread::spawn(move || {
                        if let Some(out) = stdout {
                            let mut reader = BufReader::new(out);
                            let mut line = String::new();
                            while let Ok(n) = reader.read_line(&mut line) {
                                if n == 0 {
                                    break;
                                }
                                let _ = tx_out.send(StreamEvent::Stdout(line.clone()));
                                line.clear();
                            }
                        }
                    });
                    let tx_err = tx.clone();
                    let t_err = std::thread::spawn(move || {
                        if let Some(err) = stderr {
                            let mut reader = BufReader::new(err);
                            let mut line = String::new();
                            while let Ok(n) = reader.read_line(&mut line) {
                                if n == 0 {
                                    break;
                                }
                                let _ = tx_err.send(StreamEvent::Stderr(line.clone()));
                                line.clear();
                            }
                        }
                    });

                    let code = child
                        .wait()
                        .ok()
                        .and_then(|s| s.code())
                        .unwrap_or(-1);
                    let _ = t_out.join();
                    let _ = t_err.join();
                    *pid_slot.lock().unwrap() = None;
                    let _ = tx.send(StreamEvent::Finished(code));
                }
                Err(e) => {
                    let _ = tx.send(StreamEvent::Stderr(format!("Failed to start shell: {e}\n")));
                    let _ = tx.send(StreamEvent::Finished(127));
                }
            }
        });

        let tab_weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(25), move || {
            let Some(tab) = tab_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            let mut finished = false;
            while let Ok(ev) = rx.try_recv() {
                match ev {
                    StreamEvent::Stdout(s) => tab.append_ansi(&s, false),
                    StreamEvent::Stderr(s) => tab.append_ansi(&s, true),
                    StreamEvent::Finished(code) => {
                        if code != 0 {
                            tab.append_styled(
                                &format!("[exited with code {code}]\n"),
                                &["meta"],
                            );
                        }
                        tab.btn_stop.set_sensitive(false);
                        finished = true;
                    }
                }
            }
            if finished {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }
}

struct TerminalAppState {
    win: Rc<MuaWindow>,
    notebook: gtk::Notebook,
    tabs: RefCell<Vec<Rc<TermTab>>>,
    shell_combo: gtk::ComboBoxText,
    font_size: Cell<i32>,
    css_provider: gtk::CssProvider,
    active_menu: RefCell<Option<gtk::Menu>>,
}

impl TerminalAppState {
    fn apply_font_size(&self) {
        let sz = self.font_size.get().clamp(8, 28);
        let css = format!(
            ".mua-term-view, .mua-term-entry {{ font-family: 'Ubuntu Mono', monospace; font-size: {sz}pt; }}"
        );
        let _ = self.css_provider.load_from_data(css.as_bytes());
    }

    fn zoom(&self, delta: i32) {
        self.font_size.set((self.font_size.get() + delta).clamp(8, 28));
        self.apply_font_size();
    }

    fn reset_zoom(&self) {
        self.font_size.set(11);
        self.apply_font_size();
    }

    fn current_tab(&self) -> Option<Rc<TermTab>> {
        let idx = self.notebook.current_page()? as usize;
        self.tabs.borrow().get(idx).cloned()
    }

    fn current_shell(&self) -> String {
        self.shell_combo
            .active_text()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "/bin/bash".to_string())
    }

    fn close_tab_by_widget(self: &Rc<Self>, widget: &gtk::Box) {
        if let Some(page_num) = self.notebook.page_num(widget) {
            let idx = page_num as usize;
            if let Some(tab) = self.tabs.borrow().get(idx) {
                tab.interrupt();
            }
            self.notebook.remove_page(Some(page_num));
            let mut tabs = self.tabs.borrow_mut();
            if idx < tabs.len() {
                tabs.remove(idx);
            }
            if tabs.is_empty() {
                self.win.window.close();
            }
        }
    }

    fn close_current_tab(self: &Rc<Self>) {
        if let Some(tab) = self.current_tab() {
            self.close_tab_by_widget(&tab.root);
        }
    }

    fn add_tab(self: &Rc<Self>, start_dir: PathBuf, initial_cmd: Option<String>) {
        let root = gtk::Box::new(gtk::Orientation::Vertical, 6);
        root.set_border_width(8);

        let textview = gtk::TextView::new();
        textview.set_editable(false);
        textview.set_monospace(true);
        textview.set_wrap_mode(gtk::WrapMode::WordChar);
        textview.style_context().add_class("mua-code");
        textview.style_context().add_class("mua-term-view");
        let buffer = textview.buffer().unwrap();
        setup_text_tags(&buffer);

        let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        sc.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Automatic);
        sc.add(&textview);
        root.pack_start(&sc, true, true, 0);

        // Prompt bar
        let prompt_bar = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let prompt_lbl = gtk::Label::new(None);
        prompt_lbl.style_context().add_class("mua-term-entry");
        let cmd_entry = gtk::Entry::new();
        cmd_entry.style_context().add_class("mua-search");
        cmd_entry.style_context().add_class("mua-term-entry");
        cmd_entry.set_placeholder_text(Some("Type command… (Tab complete, ↑/↓ history, Ctrl+C interrupt)"));
        let btn_stop = gtk::Button::with_label("■ Stop");
        btn_stop.style_context().add_class("mua-btn");
        btn_stop.set_sensitive(false);

        prompt_bar.pack_start(&prompt_lbl, false, false, 2);
        prompt_bar.pack_start(&cmd_entry, true, true, 0);
        prompt_bar.pack_end(&btn_stop, false, false, 0);
        root.pack_start(&prompt_bar, false, false, 0);

        // Notebook tab header
        let tab_hdr = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let tab_title = gtk::Label::new(Some("Terminal"));
        let tab_close = gtk::Button::with_label("×");
        tab_close.set_relief(gtk::ReliefStyle::None);
        tab_close.style_context().add_class("mua-icon-btn");
        tab_hdr.pack_start(&tab_title, false, false, 0);
        tab_hdr.pack_start(&tab_close, false, false, 0);
        tab_hdr.show_all();

        let shell = self.current_shell();
        let tab = Rc::new(TermTab {
            root: root.clone(),
            tab_title,
            textview: textview.clone(),
            buffer,
            prompt_lbl,
            cmd_entry: cmd_entry.clone(),
            btn_stop: btn_stop.clone(),
            cwd: RefCell::new(start_dir),
            prev_cwd: RefCell::new(None),
            env_vars: RefCell::new(HashMap::new()),
            shell: RefCell::new(shell.clone()),
            history: RefCell::new(load_history()),
            hist_idx: RefCell::new(None),
            running_pid: Arc::new(Mutex::new(None)),
        });
        tab.update_prompt();
        tab.append_styled(
            &format!("Unity 7.8 Terminal (Rust MUA) — Shell: {shell}\n"),
            &["meta"],
        );

        let page_idx = self.notebook.append_page(&root, Some(&tab_hdr));
        self.tabs.borrow_mut().push(tab.clone());
        root.show_all();
        self.notebook.set_current_page(Some(page_idx));

        // Tab close button
        {
            let st = self.clone();
            let r = root.clone();
            tab_close.connect_clicked(move |_| st.close_tab_by_widget(&r));
        }

        // Stop button
        {
            let t = tab.clone();
            btn_stop.connect_clicked(move |_| t.interrupt());
        }

        // Command execution on Enter
        {
            let t = tab.clone();
            let st = self.clone();
            let r = root.clone();
            cmd_entry.connect_activate(move |e| {
                let cmd = e.text().to_string();
                e.set_text("");
                let st2 = st.clone();
                let r2 = r.clone();
                t.run_command(&cmd, Rc::new(move || st2.close_tab_by_widget(&r2)));
            });
        }

        // Key handling on command entry: Up/Down history, Tab completion, Ctrl+C, Ctrl+L
        {
            let t = tab.clone();
            cmd_entry.connect_key_press_event(move |e, ev| {
                let key = ev.keyval();
                let ctrl = ev.state().contains(gdk::ModifierType::CONTROL_MASK);
                if ctrl && (key == gdk::keys::constants::c || key == gdk::keys::constants::C) {
                    if t.running_pid.lock().unwrap().is_some() {
                        t.interrupt();
                        return glib::Propagation::Stop;
                    }
                    if e.selection_bounds().is_none() {
                        t.append_styled("^C\n", &["ansi-red"]);
                        e.set_text("");
                        return glib::Propagation::Stop;
                    }
                }
                if ctrl && (key == gdk::keys::constants::l || key == gdk::keys::constants::L) {
                    t.clear();
                    return glib::Propagation::Stop;
                }
                if key == gdk::keys::constants::Up {
                    let hist = t.history.borrow();
                    if !hist.is_empty() {
                        let next_idx = match *t.hist_idx.borrow() {
                            None => hist.len() - 1,
                            Some(i) => i.saturating_sub(1),
                        };
                        *t.hist_idx.borrow_mut() = Some(next_idx);
                        e.set_text(&hist[next_idx]);
                        e.set_position(-1);
                    }
                    return glib::Propagation::Stop;
                }
                if key == gdk::keys::constants::Down {
                    let hist = t.history.borrow();
                    let cur = *t.hist_idx.borrow();
                    if let Some(i) = cur {
                        if i + 1 < hist.len() {
                            *t.hist_idx.borrow_mut() = Some(i + 1);
                            e.set_text(&hist[i + 1]);
                            e.set_position(-1);
                        } else {
                            *t.hist_idx.borrow_mut() = None;
                            e.set_text("");
                        }
                    }
                    return glib::Propagation::Stop;
                }
                if key == gdk::keys::constants::Tab {
                    let cwd = t.cwd.borrow().clone();
                    let cur = e.text().to_string();
                    let (completed, matches) = complete_input(&cwd, &cur);
                    if let Some(new_text) = completed {
                        e.set_text(&new_text);
                        e.set_position(-1);
                    } else if matches.len() > 1 {
                        let preview = matches
                            .iter()
                            .take(24)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("   ");
                        t.append_styled(&format!("{preview}\n"), &["ansi-cyan"]);
                    }
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }

        // Right-click context menu on output view
        {
            let st = self.clone();
            let t = tab.clone();
            textview.connect_button_press_event(move |_, ev| {
                if ev.button() == 3 {
                    st.popup_context_menu(t.clone(), ev);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }

        cmd_entry.grab_focus();

        if let Some(cmd) = initial_cmd {
            let st2 = self.clone();
            let r2 = root.clone();
            tab.run_command(&cmd, Rc::new(move || st2.close_tab_by_widget(&r2)));
        }
    }

    fn copy_selected(&self) {
        if let Some(tab) = self.current_tab() {
            let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
            if let Some((a, b)) = tab.buffer.selection_bounds() {
                if let Some(txt) = tab.buffer.text(&a, &b, true) {
                    cb.set_text(&txt);
                    self.win.show_toast("Copied selection", 1800);
                    return;
                }
            }
            if let Some(txt) = tab
                .buffer
                .text(&tab.buffer.start_iter(), &tab.buffer.end_iter(), true)
            {
                cb.set_text(&txt);
                self.win.show_toast("Copied terminal output", 1800);
            }
        }
    }

    fn paste_to_prompt(&self) {
        if let Some(tab) = self.current_tab() {
            let cb = gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD);
            if let Some(txt) = cb.wait_for_text() {
                let clean = txt.replace('\n', " ");
                let mut cur = tab.cmd_entry.text().to_string();
                cur.push_str(&clean);
                tab.cmd_entry.set_text(&cur);
                tab.cmd_entry.grab_focus();
                tab.cmd_entry.set_position(-1);
            }
        }
    }

    fn popup_context_menu(self: &Rc<Self>, tab: Rc<TermTab>, ev: &gdk::EventButton) {
        let st1 = self.clone();
        let st2 = self.clone();
        let st3 = self.clone();
        let st4 = self.clone();
        let st5 = self.clone();
        let t_cl = tab.clone();
        let t_in = tab.clone();
        let cwd = tab.cwd.borrow().clone();

        let menu = build_context_menu(vec![
            Some(("Copy".into(), Box::new(move || st1.copy_selected()))),
            Some((
                "Paste to Prompt".into(),
                Box::new(move || st2.paste_to_prompt()),
            )),
            None,
            Some(("Clear Terminal".into(), Box::new(move || t_cl.clear()))),
            Some((
                "Interrupt Command (Ctrl+C)".into(),
                Box::new(move || t_in.interrupt()),
            )),
            None,
            Some(("Zoom In".into(), Box::new(move || st3.zoom(1)))),
            Some(("Zoom Out".into(), Box::new(move || st4.zoom(-1)))),
            None,
            Some((
                "New Tab Here".into(),
                Box::new(move || st5.add_tab(cwd.clone(), None)),
            )),
        ]);
        menu.popup_at_pointer(Some(ev));
        *self.active_menu.borrow_mut() = Some(menu);
    }
}

fn main() -> glib::ExitCode {
    let cli = parse_cli();
    let app = MuaApplication::new("org.unity78.Terminal");
    app.app.set_flags(gio::ApplicationFlags::NON_UNIQUE);

    let start_dir = cli.workdir;
    let exec_cmd = cli.exec_cmd;

    app.app.connect_activate(move |gtk_app| {
        let win = Rc::new(MuaWindow::new(gtk_app, "Terminal", 960, 620, 10.0));
        win.set_icon_name("utilities-terminal");

        let css_provider = gtk::CssProvider::new();
        if let Some(screen) = gdk::Screen::default() {
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                &css_provider,
                gtk::STYLE_PROVIDER_PRIORITY_USER + 20,
            );
        }

        let notebook = gtk::Notebook::new();
        notebook.set_scrollable(true);
        win.content_area.pack_start(&notebook, true, true, 0);

        // Header controls: Shell switcher + New Tab
        let shell_combo = gtk::ComboBoxText::new();
        for sh in detect_shells() {
            shell_combo.append_text(&sh);
        }
        shell_combo.set_active(Some(0));

        let btn_new_tab = gtk::Button::with_label("+ Tab");
        btn_new_tab.style_context().add_class("mua-btn");

        win.header_right.pack_end(&btn_new_tab, false, false, 4);
        win.header_right.pack_end(&shell_combo, false, false, 4);

        let state = Rc::new(TerminalAppState {
            win: win.clone(),
            notebook: notebook.clone(),
            tabs: RefCell::new(Vec::new()),
            shell_combo: shell_combo.clone(),
            font_size: Cell::new(11),
            css_provider,
            active_menu: RefCell::new(None),
        });
        state.apply_font_size();

        // Switch shell for current tab on combo change
        {
            let st = state.clone();
            shell_combo.connect_changed(move |_| {
                let sh = st.current_shell();
                if let Some(tab) = st.current_tab() {
                    *tab.shell.borrow_mut() = sh.clone();
                    tab.append_styled(&format!("[Switched shell to {sh}]\n"), &["meta"]);
                }
            });
        }

        {
            let st = state.clone();
            btn_new_tab.connect_clicked(move |_| {
                let dir = st
                    .current_tab()
                    .map(|t| t.cwd.borrow().clone())
                    .unwrap_or_else(home_dir);
                st.add_tab(dir, None);
            });
        }

        // Global Menu: _File, _Edit, _View, _Terminal, _Help
        {
            let st_nt = state.clone();
            let st_ct = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_File",
                vec![
                    MuaMenuItem::action("New _Tab", "new-tab", Some("<Ctrl><Shift>t"), move || {
                        let dir = st_nt
                            .current_tab()
                            .map(|t| t.cwd.borrow().clone())
                            .unwrap_or_else(home_dir);
                        st_nt.add_tab(dir, None);
                    }),
                    MuaMenuItem::action("_Close Tab", "close-tab", Some("<Ctrl><Shift>w"), move || {
                        st_ct.close_current_tab();
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Ctrl><Shift>q"), move || w_q.close()),
                ],
            );

            let st_cp = state.clone();
            let st_ps = state.clone();
            let st_cl = state.clone();
            win.add_menu(
                gtk_app,
                "_Edit",
                vec![
                    MuaMenuItem::action("_Copy", "copy", Some("<Ctrl><Shift>c"), move || {
                        st_cp.copy_selected();
                    }),
                    MuaMenuItem::action("_Paste", "paste", Some("<Ctrl><Shift>v"), move || {
                        st_ps.paste_to_prompt();
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("C_lear Terminal", "clear", Some("<Ctrl>l"), move || {
                        if let Some(t) = st_cl.current_tab() {
                            t.clear();
                        }
                    }),
                ],
            );

            let st_zi = state.clone();
            let st_zo = state.clone();
            let st_zr = state.clone();
            win.add_menu(
                gtk_app,
                "_View",
                vec![
                    MuaMenuItem::action("Zoom _In", "zoom-in", Some("<Ctrl>plus"), move || st_zi.zoom(1)),
                    MuaMenuItem::action("Zoom _Out", "zoom-out", Some("<Ctrl>minus"), move || st_zo.zoom(-1)),
                    MuaMenuItem::action("_Reset Zoom", "zoom-reset", Some("<Ctrl>0"), move || st_zr.reset_zoom()),
                ],
            );

            let st_int = state.clone();
            let st_rst = state.clone();
            win.add_menu(
                gtk_app,
                "_Terminal",
                vec![
                    MuaMenuItem::action("_Interrupt Running Command", "interrupt", None, move || {
                        if let Some(t) = st_int.current_tab() {
                            t.interrupt();
                        }
                    }),
                    MuaMenuItem::action("_Reset & Clear Tab", "reset", None, move || {
                        if let Some(t) = st_rst.current_tab() {
                            t.interrupt();
                            t.clear();
                        }
                    }),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Terminal", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Terminal (Unity 7.8 Rust MUA)",
                        "Multi-tab native Rust MUA Terminal Emulator with live streaming I/O, ANSI color rendering, Tab completion, persistent history, and shell switching.",
                    );
                })],
            );
        }

        win.show_all();
        state.add_tab(start_dir.clone(), exec_cmd.clone());
    });

    app.app.run_with_args::<&str>(&[])
}
