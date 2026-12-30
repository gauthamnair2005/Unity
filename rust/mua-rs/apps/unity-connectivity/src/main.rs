//! Connectivity (`unity-connectivity`) — Native Rust Modern Unity App (MUA)
//! Full Unity 7.8 Network & Bluetooth Manager (`Wi-Fi`, `Ethernet & VPN`, `Bluetooth`)
//! powered by `nmcli`, `ip`, `rfkill`, and `bluetoothctl`.

use mua_sdk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::process::Command;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

#[derive(Clone)]
struct WifiNetwork {
    in_use: bool,
    ssid: String,
    signal: i32,
    security: String,
}

#[derive(Clone)]
struct NetDevice {
    device: String,
    dev_type: String,
    state: String,
    connection: String,
    ip_addrs: String,
}

#[derive(Clone)]
struct VpnProfile {
    name: String,
    vpn_type: String,
    active: bool,
}

#[derive(Clone)]
struct BtDevice {
    mac: String,
    name: String,
    paired: bool,
    trusted: bool,
    connected: bool,
}

/// Split `nmcli -t` colon-delimited fields while honoring `\:` escapes.
fn split_nmcli_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    for ch in line.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
        } else if ch == '\\' {
            escaped = true;
        } else if ch == ':' {
            fields.push(std::mem::take(&mut cur));
        } else {
            cur.push(ch);
        }
    }
    fields.push(cur);
    fields
}

fn run_bg<T: Send + 'static, F: FnOnce() -> T + Send + 'static, C: Fn(T) + 'static>(
    work: F,
    on_done: C,
) {
    let (tx, rx) = mpsc::channel::<T>();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    glib::timeout_add_local(Duration::from_millis(40), move || match rx.try_recv() {
        Ok(res) => {
            on_done(res);
            glib::ControlFlow::Break
        }
        Err(mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
        Err(mpsc::TryRecvError::Disconnected) => glib::ControlFlow::Break,
    });
}

fn run_cmd_capture(prog: &str, args: &[&str]) -> (bool, String) {
    match Command::new(prog).args(args).output() {
        Ok(out) => {
            let mut txt = String::from_utf8_lossy(&out.stdout).to_string();
            let err = String::from_utf8_lossy(&out.stderr);
            if !err.trim().is_empty() {
                if !txt.is_empty() {
                    txt.push('\n');
                }
                txt.push_str(&err);
            }
            (out.status.success(), txt.trim().to_string())
        }
        Err(e) => (false, format!("Failed to run {prog}: {e}")),
    }
}

fn query_wifi_state() -> (bool, Vec<WifiNetwork>, HashSet<String>) {
    let enabled = cmd_output("nmcli", &["radio", "wifi"])
        .map(|s| s.trim().eq_ignore_ascii_case("enabled"))
        .unwrap_or(false);

    let saved: HashSet<String> = cmd_output("nmcli", &["-t", "-f", "NAME", "con", "show"])
        .map(|s| s.lines().map(|l| l.trim().to_string()).collect())
        .unwrap_or_default();

    let mut best: HashMap<String, WifiNetwork> = HashMap::new();
    if let Some(raw) = cmd_output(
        "nmcli",
        &[
            "-t",
            "-f",
            "IN-USE,SSID,SIGNAL,SECURITY",
            "dev",
            "wifi",
            "list",
        ],
    ) {
        for line in raw.lines() {
            let parts = split_nmcli_line(line);
            if parts.len() < 4 {
                continue;
            }
            let in_use = parts[0].trim() == "*";
            let ssid = parts[1].trim().to_string();
            if ssid.is_empty() {
                continue;
            }
            let signal = parts[2].trim().parse::<i32>().unwrap_or(0);
            let security = if parts[3].trim().is_empty() || parts[3].trim() == "--" {
                "Open".to_string()
            } else {
                parts[3].trim().to_string()
            };
            let entry = WifiNetwork {
                in_use,
                ssid: ssid.clone(),
                signal,
                security,
            };
            let replace = match best.get(&ssid) {
                None => true,
                Some(old) => (entry.in_use && !old.in_use) || entry.signal > old.signal,
            };
            if replace {
                best.insert(ssid, entry);
            }
        }
    }
    let mut list: Vec<WifiNetwork> = best.into_values().collect();
    list.sort_by(|a, b| {
        b.in_use
            .cmp(&a.in_use)
            .then_with(|| b.signal.cmp(&a.signal))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    (enabled, list, saved)
}

fn query_eth_and_vpn() -> (Vec<NetDevice>, Vec<VpnProfile>) {
    let mut ip_map: HashMap<String, String> = HashMap::new();
    if let Some(raw) = cmd_output("ip", &["-br", "addr"]) {
        for line in raw.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 3 {
                let dev = parts[0].split('@').next().unwrap_or(parts[0]).to_string();
                let addrs = parts[2..].join("  ");
                ip_map.insert(dev, addrs);
            }
        }
    }

    let mut devices = Vec::new();
    if let Some(raw) = cmd_output("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "dev"]) {
        for line in raw.lines() {
            let parts = split_nmcli_line(line);
            if parts.len() < 4 {
                continue;
            }
            if parts[1] == "loopback" {
                continue;
            }
            let dev = parts[0].clone();
            let ip_addrs = ip_map
                .get(&dev)
                .cloned()
                .unwrap_or_else(|| "No IP address".to_string());
            devices.push(NetDevice {
                device: dev,
                dev_type: parts[1].clone(),
                state: parts[2].clone(),
                connection: if parts[3].is_empty() || parts[3] == "--" {
                    "—".into()
                } else {
                    parts[3].clone()
                },
                ip_addrs,
            });
        }
    }

    let mut vpns = Vec::new();
    if let Some(raw) = cmd_output("nmcli", &["-t", "-f", "NAME,TYPE,ACTIVE", "con", "show"]) {
        for line in raw.lines() {
            let parts = split_nmcli_line(line);
            if parts.len() >= 3 && (parts[1] == "vpn" || parts[1] == "wireguard") {
                vpns.push(VpnProfile {
                    name: parts[0].clone(),
                    vpn_type: parts[1].clone(),
                    active: parts[2].eq_ignore_ascii_case("yes"),
                });
            }
        }
    }
    (devices, vpns)
}

fn parse_bt_macs(raw: Option<String>) -> HashSet<String> {
    let mut set = HashSet::new();
    if let Some(txt) = raw {
        for line in txt.lines() {
            if let Some(rest) = line.trim().strip_prefix("Device ") {
                if let Some(mac) = rest.split_whitespace().next() {
                    set.insert(mac.to_string());
                }
            }
        }
    }
    set
}

fn query_bluetooth_state() -> (bool, Vec<BtDevice>) {
    let powered = cmd_output("bluetoothctl", &["show"])
        .map(|s| s.lines().any(|l| l.trim() == "Powered: yes"))
        .unwrap_or(false);

    let paired_set = parse_bt_macs(cmd_output("bluetoothctl", &["devices", "Paired"]));
    let connected_set = parse_bt_macs(cmd_output("bluetoothctl", &["devices", "Connected"]));
    let trusted_set = parse_bt_macs(cmd_output("bluetoothctl", &["devices", "Trusted"]));

    let mut devices = Vec::new();
    if let Some(raw) = cmd_output("bluetoothctl", &["devices"]) {
        for line in raw.lines() {
            if let Some(rest) = line.trim().strip_prefix("Device ") {
                let mut sp = rest.splitn(2, ' ');
                if let (Some(mac), Some(name)) = (sp.next(), sp.next()) {
                    let mac_s = mac.to_string();
                    devices.push(BtDevice {
                        paired: paired_set.contains(&mac_s),
                        trusted: trusted_set.contains(&mac_s),
                        connected: connected_set.contains(&mac_s),
                        mac: mac_s,
                        name: name.trim().to_string(),
                    });
                }
            }
        }
    }
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.paired.cmp(&a.paired))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    (powered, devices)
}

fn wifi_icon_for_signal(signal: i32) -> &'static str {
    if signal >= 75 {
        "network-wireless-signal-excellent-symbolic"
    } else if signal >= 50 {
        "network-wireless-signal-good-symbolic"
    } else if signal >= 25 {
        "network-wireless-signal-ok-symbolic"
    } else {
        "network-wireless-signal-weak-symbolic"
    }
}

fn show_wifi_password_dialog<F: Fn(String) + 'static>(
    parent: &gtk::ApplicationWindow,
    chameleon: &ChameleonEngine,
    ssid: &str,
    security: &str,
    on_connect: F,
) {
    let dlg = gtk::Window::new(gtk::WindowType::Toplevel);
    dlg.set_title(&format!("Connect to {ssid}"));
    dlg.set_transient_for(Some(parent));
    dlg.set_modal(true);
    dlg.set_decorated(false);
    dlg.set_resizable(false);
    dlg.set_position(gtk::WindowPosition::CenterOnParent);
    dlg.set_app_paintable(true);
    dlg.style_context().add_class("mua-window");
    if let Some(screen) = gtk::prelude::WidgetExt::screen(&dlg) {
        if let Some(visual) = screen.rgba_visual() {
            dlg.set_visual(Some(&visual));
        }
    }
    let ch_r = chameleon.clone();
    dlg.connect_realize(move |w| apply_mua_glass_hint_window(w, ch_r.glass_enabled(), 10));
    let ch_d = chameleon.clone();
    dlg.connect_draw(move |w, cr| {
        let a = w.allocation();
        paint_mua_glass(cr, a.width() as f64, a.height() as f64, &ch_d, 10.0, true);
        glib::Propagation::Proceed
    });

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 10);
    vb.set_border_width(20);
    vb.set_size_request(360, -1);

    let title = gtk::Label::new(None);
    title.set_xalign(0.0);
    title.set_markup(&format!(
        "<span size='large'><b>Connect to {}</b></span>",
        glib::markup_escape_text(ssid)
    ));
    vb.pack_start(&title, false, false, 0);

    let sub = gtk::Label::new(Some(&format!("Security: {security} — Enter Wi-Fi passphrase:")));
    sub.set_xalign(0.0);
    sub.style_context().add_class("mua-dim");
    vb.pack_start(&sub, false, false, 0);

    let pw = gtk::Entry::new();
    pw.set_visibility(false);
    pw.set_placeholder_text(Some("Password…"));
    pw.style_context().add_class("mua-search");
    vb.pack_start(&pw, false, false, 2);

    let show_cb = gtk::CheckButton::with_label("Show password");
    {
        let pw_c = pw.clone();
        show_cb.connect_toggled(move |b| pw_c.set_visibility(b.is_active()));
    }
    vb.pack_start(&show_cb, false, false, 0);

    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.set_halign(gtk::Align::End);
    let btn_cancel = gtk::Button::with_label("Cancel");
    btn_cancel.style_context().add_class("mua-btn");
    let btn_ok = gtk::Button::with_label("Connect");
    btn_ok.style_context().add_class("mua-btn");
    btn_ok.style_context().add_class("mua-btn-accent");
    row.pack_start(&btn_cancel, false, false, 0);
    row.pack_start(&btn_ok, false, false, 0);
    vb.pack_start(&row, false, false, 4);

    let on_connect = Rc::new(on_connect);
    {
        let d = dlg.clone();
        btn_cancel.connect_clicked(move |_| d.close());
    }
    {
        let d = dlg.clone();
        let e = pw.clone();
        let cb = on_connect.clone();
        btn_ok.connect_clicked(move |_| {
            let pass = e.text().to_string();
            d.close();
            if !pass.is_empty() {
                cb(pass);
            }
        });
    }
    {
        let d = dlg.clone();
        let cb = on_connect.clone();
        pw.connect_activate(move |e| {
            let pass = e.text().to_string();
            d.close();
            if !pass.is_empty() {
                cb(pass);
            }
        });
    }

    dlg.add(&vb);
    dlg.show_all();
    pw.grab_focus();
}

struct ConnState {
    win: Rc<MuaWindow>,
    wifi_switch: gtk::Switch,
    wifi_status_lbl: gtk::Label,
    wifi_list_box: gtk::Box,
    wifi_saved: RefCell<HashSet<String>>,
    syncing_wifi_sw: Cell<bool>,

    eth_list_box: gtk::Box,
    vpn_list_box: gtk::Box,

    bt_switch: gtk::Switch,
    bt_status_lbl: gtk::Label,
    bt_list_box: gtk::Box,
    syncing_bt_sw: Cell<bool>,
}

impl ConnState {
    fn reload_wifi(self: &Rc<Self>, rescan: bool) {
        self.wifi_status_lbl.set_text(if rescan {
            "Rescanning Wi-Fi networks…"
        } else {
            "Refreshing Wi-Fi…"
        });
        let st = self.clone();
        run_bg(
            move || {
                if rescan {
                    let _ = Command::new("nmcli")
                        .args(["dev", "wifi", "rescan"])
                        .output();
                }
                query_wifi_state()
            },
            move |(enabled, nets, saved)| {
                st.syncing_wifi_sw.set(true);
                st.wifi_switch.set_active(enabled);
                st.syncing_wifi_sw.set(false);
                *st.wifi_saved.borrow_mut() = saved;

                let active_ssid = nets
                    .iter()
                    .find(|n| n.in_use)
                    .map(|n| n.ssid.clone());
                st.wifi_status_lbl.set_text(&if !enabled {
                    "Wi-Fi radio is turned off".to_string()
                } else if let Some(ref s) = active_ssid {
                    format!("Connected to {s}  •  {} networks nearby", nets.len())
                } else {
                    format!("Not connected  •  {} networks nearby", nets.len())
                });

                for ch in st.wifi_list_box.children() {
                    st.wifi_list_box.remove(&ch);
                }
                if !enabled {
                    let l = gtk::Label::new(Some("Turn on Wi-Fi above to view nearby networks."));
                    l.style_context().add_class("mua-dim");
                    st.wifi_list_box.pack_start(&l, false, false, 8);
                } else if nets.is_empty() {
                    let l = gtk::Label::new(Some("No Wi-Fi networks found. Click Rescan."));
                    l.style_context().add_class("mua-dim");
                    st.wifi_list_box.pack_start(&l, false, false, 8);
                } else {
                    for net in nets {
                        let card = MuaGlassCard::new(4);
                        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                        row.pack_start(
                            &load_icon_widget(wifi_icon_for_signal(net.signal), 22),
                            false,
                            false,
                            2,
                        );
                        let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
                        let title = gtk::Label::new(None);
                        title.set_xalign(0.0);
                        let badge = if net.in_use { "  •  Connected" } else { "" };
                        title.set_markup(&format!(
                            "<b>{}</b>{}",
                            glib::markup_escape_text(&net.ssid),
                            badge
                        ));
                        let sub = gtk::Label::new(Some(&format!(
                            "Signal: {}%   •   Security: {}",
                            net.signal, net.security
                        )));
                        sub.set_xalign(0.0);
                        sub.style_context().add_class("mua-dim");
                        col.pack_start(&title, false, false, 0);
                        col.pack_start(&sub, false, false, 0);
                        row.pack_start(&col, true, true, 0);

                        if net.in_use {
                            let b_disc = gtk::Button::with_label("Disconnect");
                            b_disc.style_context().add_class("mua-btn");
                            let st2 = st.clone();
                            let ssid_c = net.ssid.clone();
                            b_disc.connect_clicked(move |_| st2.disconnect_wifi(&ssid_c));
                            row.pack_end(&b_disc, false, false, 0);
                        } else {
                            let b_conn = gtk::Button::with_label("Connect");
                            b_conn.style_context().add_class("mua-btn");
                            b_conn.style_context().add_class("mua-btn-accent");
                            let st2 = st.clone();
                            let net_c = net.clone();
                            b_conn.connect_clicked(move |_| st2.connect_wifi(net_c.clone()));
                            row.pack_end(&b_conn, false, false, 0);
                        }

                        if st.wifi_saved.borrow().contains(&net.ssid) {
                            let b_fgt = gtk::Button::with_label("Forget");
                            b_fgt.style_context().add_class("mua-btn");
                            let st2 = st.clone();
                            let ssid_c = net.ssid.clone();
                            b_fgt.connect_clicked(move |_| st2.forget_wifi(&ssid_c));
                            row.pack_end(&b_fgt, false, false, 0);
                        }

                        card.widget.pack_start(&row, false, false, 2);
                        st.wifi_list_box.pack_start(&card.widget, false, false, 3);
                    }
                }
                st.wifi_list_box.show_all();
            },
        );
    }

    fn connect_wifi(self: &Rc<Self>, net: WifiNetwork) {
        let is_saved = self.wifi_saved.borrow().contains(&net.ssid);
        let is_open = net.security.eq_ignore_ascii_case("open");
        if is_saved || is_open {
            let ssid = net.ssid.clone();
            self.wifi_status_lbl
                .set_text(&format!("Connecting to {ssid}…"));
            let st = self.clone();
            run_bg(
                move || {
                    if is_saved {
                        let r = run_cmd_capture("nmcli", &["con", "up", &ssid]);
                        if r.0 {
                            return r;
                        }
                    }
                    run_cmd_capture("nmcli", &["dev", "wifi", "connect", &ssid])
                },
                move |(ok, out)| {
                    let msg = if ok {
                        "Connected to Wi-Fi".to_string()
                    } else {
                        format!("Wi-Fi connect failed: {out}")
                    };
                    st.win.show_toast(&msg, 3500);
                    st.reload_wifi(false);
                },
            );
        } else {
            let st = self.clone();
            let ssid = net.ssid.clone();
            show_wifi_password_dialog(
                &self.win.window,
                &self.win.chameleon,
                &net.ssid,
                &net.security,
                move |pass| {
                    let s2 = ssid.clone();
                    st.wifi_status_lbl
                        .set_text(&format!("Authenticating with {s2}…"));
                    let st2 = st.clone();
                    run_bg(
                        move || {
                            run_cmd_capture(
                                "nmcli",
                                &["dev", "wifi", "connect", &s2, "password", &pass],
                            )
                        },
                        move |(ok, out)| {
                            let msg = if ok {
                                "Connected to Wi-Fi".to_string()
                            } else {
                                format!("Connection failed: {out}")
                            };
                            st2.win.show_toast(&msg, 3800);
                            st2.reload_wifi(false);
                        },
                    );
                },
            );
        }
    }

    fn disconnect_wifi(self: &Rc<Self>, ssid: &str) {
        let s = ssid.to_string();
        let st = self.clone();
        run_bg(
            move || run_cmd_capture("nmcli", &["con", "down", &s]),
            move |(ok, out)| {
                let msg = if ok {
                    "Disconnected Wi-Fi".to_string()
                } else {
                    format!("Disconnect failed: {out}")
                };
                st.win.show_toast(&msg, 3000);
                st.reload_wifi(false);
            },
        );
    }

    fn forget_wifi(self: &Rc<Self>, ssid: &str) {
        let s = ssid.to_string();
        let st = self.clone();
        run_bg(
            move || run_cmd_capture("nmcli", &["con", "delete", &s]),
            move |(ok, out)| {
                let msg = if ok {
                    "Forgot saved network".to_string()
                } else {
                    format!("Forget failed: {out}")
                };
                st.win.show_toast(&msg, 3000);
                st.reload_wifi(false);
            },
        );
    }

    fn set_wifi_radio(self: &Rc<Self>, enabled: bool) {
        let arg = if enabled { "on" } else { "off" };
        let st = self.clone();
        run_bg(
            move || run_cmd_capture("nmcli", &["radio", "wifi", arg]),
            move |(ok, out)| {
                if !ok {
                    st.win.show_toast(&format!("Wi-Fi toggle error: {out}"), 3000);
                }
                st.reload_wifi(enabled);
            },
        );
    }

    fn reload_eth_vpn(self: &Rc<Self>) {
        let st = self.clone();
        run_bg(query_eth_and_vpn, move |(devs, vpns)| {
            for ch in st.eth_list_box.children() {
                st.eth_list_box.remove(&ch);
            }
            for dev in devs {
                let card = MuaGlassCard::new(4);
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let icon = match dev.dev_type.as_str() {
                    "wifi" => "network-wireless-symbolic",
                    "ethernet" => "network-wired-symbolic",
                    "bridge" | "tun" | "wireguard" => "network-vpn-symbolic",
                    _ => "network-transmit-receive-symbolic",
                };
                row.pack_start(&load_icon_widget(icon, 22), false, false, 2);
                let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
                let t = gtk::Label::new(None);
                t.set_xalign(0.0);
                t.set_markup(&format!(
                    "<b>{}</b>  ({})  —  {}",
                    glib::markup_escape_text(&dev.device),
                    glib::markup_escape_text(&dev.dev_type),
                    glib::markup_escape_text(&dev.state)
                ));
                let sub = gtk::Label::new(Some(&format!(
                    "Profile: {}   •   IP: {}",
                    dev.connection, dev.ip_addrs
                )));
                sub.set_xalign(0.0);
                sub.set_selectable(true);
                sub.style_context().add_class("mua-dim");
                col.pack_start(&t, false, false, 0);
                col.pack_start(&sub, false, false, 0);
                row.pack_start(&col, true, true, 0);

                let is_conn = dev.state.starts_with("connected");
                let btn = gtk::Button::with_label(if is_conn { "Disconnect" } else { "Connect" });
                btn.style_context().add_class("mua-btn");
                if !is_conn {
                    btn.style_context().add_class("mua-btn-accent");
                }
                let dname = dev.device.clone();
                let st2 = st.clone();
                btn.connect_clicked(move |_| {
                    let act = if is_conn { "disconnect" } else { "connect" };
                    let dn = dname.clone();
                    let st3 = st2.clone();
                    run_bg(
                        move || run_cmd_capture("nmcli", &["dev", act, &dn]),
                        move |(ok, out)| {
                            let msg = if ok {
                                "Interface updated".to_string()
                            } else {
                                format!("Action failed: {out}")
                            };
                            st3.win.show_toast(&msg, 3000);
                            st3.reload_eth_vpn();
                        },
                    );
                });
                row.pack_end(&btn, false, false, 0);

                card.widget.pack_start(&row, false, false, 2);
                st.eth_list_box.pack_start(&card.widget, false, false, 3);
            }
            st.eth_list_box.show_all();

            for ch in st.vpn_list_box.children() {
                st.vpn_list_box.remove(&ch);
            }
            if vpns.is_empty() {
                let l = gtk::Label::new(Some("No VPN or WireGuard profiles configured in NetworkManager."));
                l.set_xalign(0.0);
                l.style_context().add_class("mua-dim");
                st.vpn_list_box.pack_start(&l, false, false, 4);
            } else {
                for v in vpns {
                    let card = MuaGlassCard::new(4);
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                    row.pack_start(&load_icon_widget("network-vpn-symbolic", 20), false, false, 2);
                    let lbl = gtk::Label::new(Some(&format!(
                        "{}  ({})  —  {}",
                        v.name,
                        v.vpn_type,
                        if v.active { "Active" } else { "Inactive" }
                    )));
                    lbl.set_xalign(0.0);
                    row.pack_start(&lbl, true, true, 0);

                    let btn = gtk::Button::with_label(if v.active { "Disconnect" } else { "Connect" });
                    btn.style_context().add_class("mua-btn");
                    let vname = v.name.clone();
                    let act = if v.active { "down" } else { "up" };
                    let st2 = st.clone();
                    btn.connect_clicked(move |_| {
                        let vn = vname.clone();
                        let st3 = st2.clone();
                        run_bg(
                            move || run_cmd_capture("nmcli", &["con", act, &vn]),
                            move |(ok, out)| {
                                let msg = if ok {
                                    "VPN state updated".to_string()
                                } else {
                                    format!("VPN error: {out}")
                                };
                                st3.win.show_toast(&msg, 3000);
                                st3.reload_eth_vpn();
                            },
                        );
                    });
                    row.pack_end(&btn, false, false, 0);
                    card.widget.pack_start(&row, false, false, 2);
                    st.vpn_list_box.pack_start(&card.widget, false, false, 3);
                }
            }
            st.vpn_list_box.show_all();
        });
    }

    fn reload_bluetooth(self: &Rc<Self>) {
        let st = self.clone();
        run_bg(query_bluetooth_state, move |(powered, devices)| {
            st.syncing_bt_sw.set(true);
            st.bt_switch.set_active(powered);
            st.syncing_bt_sw.set(false);
            st.bt_status_lbl.set_text(&if powered {
                format!("Bluetooth On  •  {} device(s) known", devices.len())
            } else {
                "Bluetooth radio is turned off".to_string()
            });

            for ch in st.bt_list_box.children() {
                st.bt_list_box.remove(&ch);
            }
            if !powered {
                let l = gtk::Label::new(Some("Enable Bluetooth above to pair or connect devices."));
                l.style_context().add_class("mua-dim");
                st.bt_list_box.pack_start(&l, false, false, 8);
            } else if devices.is_empty() {
                let l = gtk::Label::new(Some("No Bluetooth devices found. Click Scan Nearby."));
                l.style_context().add_class("mua-dim");
                st.bt_list_box.pack_start(&l, false, false, 8);
            } else {
                for dev in devices {
                    let card = MuaGlassCard::new(4);
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                    row.pack_start(
                        &load_icon_widget("bluetooth-active-symbolic", 20),
                        false,
                        false,
                        2,
                    );
                    let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
                    let title = gtk::Label::new(None);
                    title.set_xalign(0.0);
                    title.set_markup(&format!("<b>{}</b>", glib::markup_escape_text(&dev.name)));
                    let mut flags = Vec::new();
                    if dev.connected {
                        flags.push("Connected");
                    }
                    if dev.paired {
                        flags.push("Paired");
                    }
                    if dev.trusted {
                        flags.push("Trusted");
                    }
                    if flags.is_empty() {
                        flags.push("Discovered");
                    }
                    let sub = gtk::Label::new(Some(&format!(
                        "{}   •   {}",
                        dev.mac,
                        flags.join(", ")
                    )));
                    sub.set_xalign(0.0);
                    sub.style_context().add_class("mua-dim");
                    col.pack_start(&title, false, false, 0);
                    col.pack_start(&sub, false, false, 0);
                    row.pack_start(&col, true, true, 0);

                    let add_bt_btn = |label: &str, cmd: &'static str, accent: bool| {
                        let b = gtk::Button::with_label(label);
                        b.style_context().add_class("mua-btn");
                        if accent {
                            b.style_context().add_class("mua-btn-accent");
                        }
                        let mac = dev.mac.clone();
                        let st2 = st.clone();
                        b.connect_clicked(move |_| st2.run_bt_action(cmd, &mac));
                        b
                    };

                    if dev.connected {
                        row.pack_end(&add_bt_btn("Disconnect", "disconnect", false), false, false, 0);
                    } else {
                        row.pack_end(&add_bt_btn("Connect", "connect", true), false, false, 0);
                    }
                    if !dev.paired {
                        row.pack_end(&add_bt_btn("Pair", "pair", false), false, false, 0);
                    }
                    if !dev.trusted {
                        row.pack_end(&add_bt_btn("Trust", "trust", false), false, false, 0);
                    }
                    row.pack_end(&add_bt_btn("Remove", "remove", false), false, false, 0);

                    card.widget.pack_start(&row, false, false, 2);
                    st.bt_list_box.pack_start(&card.widget, false, false, 3);
                }
            }
            st.bt_list_box.show_all();
        });
    }

    fn set_bt_radio(self: &Rc<Self>, enabled: bool) {
        let st = self.clone();
        run_bg(
            move || {
                if enabled {
                    let _ = Command::new("rfkill")
                        .args(["unblock", "bluetooth"])
                        .output();
                }
                let arg = if enabled { "on" } else { "off" };
                run_cmd_capture("bluetoothctl", &["power", arg])
            },
            move |(ok, out)| {
                if !ok {
                    st.win
                        .show_toast(&format!("Bluetooth power failed: {out}"), 3000);
                }
                st.reload_bluetooth();
            },
        );
    }

    fn scan_bluetooth(self: &Rc<Self>) {
        self.bt_status_lbl
            .set_text("Scanning for nearby Bluetooth devices (5s)…");
        let st = self.clone();
        run_bg(
            || run_cmd_capture("bluetoothctl", &["--timeout", "5", "scan", "on"]),
            move |_| {
                st.win.show_toast("Bluetooth scan complete", 2000);
                st.reload_bluetooth();
            },
        );
    }

    fn run_bt_action(self: &Rc<Self>, action: &'static str, mac: &str) {
        let m = mac.to_string();
        self.bt_status_lbl
            .set_text(&format!("Running bluetoothctl {action} {m}…"));
        let st = self.clone();
        run_bg(
            move || run_cmd_capture("bluetoothctl", &[action, &m]),
            move |(ok, out)| {
                let msg = if ok {
                    format!("Bluetooth {action} succeeded")
                } else {
                    format!("Bluetooth {action} failed: {out}")
                };
                st.win.show_toast(&msg, 3200);
                st.reload_bluetooth();
            },
        );
    }
}

fn main() -> glib::ExitCode {
    let app = MuaApplication::new("org.unity78.Connectivity");
    app.run_with(|gtk_app| {
        if let Some(existing) = gtk_app.active_window() {
            existing.present();
            return;
        }

        let win = Rc::new(MuaWindow::new(gtk_app, "Connectivity", 960, 640, 10.0));
        win.set_icon_name("preferences-system-network");

        let stack = gtk::Stack::new();
        stack.set_transition_type(gtk::StackTransitionType::Crossfade);
        stack.set_transition_duration(140);
        win.content_area.pack_start(&stack, true, true, 0);

        // --- LENS 1: WI-FI ---
        let wifi_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        wifi_page.set_border_width(14);

        let wifi_hdr = MuaGlassCard::new(6);
        let wh_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        wh_row.pack_start(
            &mua_section_header("Wi-Fi Radio", Some("network-wireless-symbolic")),
            false,
            false,
            0,
        );
        let wifi_status_lbl = gtk::Label::new(Some("Checking Wi-Fi…"));
        wifi_status_lbl.set_xalign(0.0);
        wifi_status_lbl.style_context().add_class("mua-dim");
        wh_row.pack_start(&wifi_status_lbl, true, true, 6);

        let btn_rescan = gtk::Button::with_label("↻ Rescan");
        btn_rescan.style_context().add_class("mua-btn");
        let wifi_switch = gtk::Switch::new();
        wifi_switch.set_valign(gtk::Align::Center);
        wifi_switch.style_context().add_class("mua-switch");
        wh_row.pack_end(&wifi_switch, false, false, 0);
        wh_row.pack_end(&btn_rescan, false, false, 4);
        wifi_hdr.widget.pack_start(&wh_row, false, false, 0);
        wifi_page.pack_start(&wifi_hdr.widget, false, false, 0);

        let wifi_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        wifi_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let wifi_list_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        wifi_sc.add(&wifi_list_box);
        wifi_page.pack_start(&wifi_sc, true, true, 0);
        stack.add_named(&wifi_page, "wifi");

        // --- LENS 2: ETHERNET & VPN ---
        let eth_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        eth_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let eth_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        eth_page.set_border_width(14);
        let eth_top = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        eth_top.pack_start(
            &mua_section_header("Network Interfaces", Some("network-wired-symbolic")),
            true,
            true,
            0,
        );
        let btn_eth_ref = gtk::Button::with_label("↻ Refresh");
        btn_eth_ref.style_context().add_class("mua-btn");
        eth_top.pack_end(&btn_eth_ref, false, false, 0);
        eth_page.pack_start(&eth_top, false, false, 0);

        let eth_list_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        eth_page.pack_start(&eth_list_box, false, false, 0);
        eth_page.pack_start(
            &mua_section_header("VPN & WireGuard", Some("network-vpn-symbolic")),
            false,
            false,
            6,
        );
        let vpn_list_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        eth_page.pack_start(&vpn_list_box, false, false, 0);
        eth_sc.add(&eth_page);
        stack.add_named(&eth_sc, "eth");

        // --- LENS 3: BLUETOOTH ---
        let bt_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
        bt_page.set_border_width(14);

        let bt_hdr = MuaGlassCard::new(6);
        let bh_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        bh_row.pack_start(
            &mua_section_header("Bluetooth", Some("bluetooth-active-symbolic")),
            false,
            false,
            0,
        );
        let bt_status_lbl = gtk::Label::new(Some("Checking Bluetooth…"));
        bt_status_lbl.set_xalign(0.0);
        bt_status_lbl.style_context().add_class("mua-dim");
        bh_row.pack_start(&bt_status_lbl, true, true, 6);

        let btn_bt_scan = gtk::Button::with_label("Scan Nearby (5s)");
        btn_bt_scan.style_context().add_class("mua-btn");
        btn_bt_scan.style_context().add_class("mua-btn-accent");
        let bt_switch = gtk::Switch::new();
        bt_switch.set_valign(gtk::Align::Center);
        bt_switch.style_context().add_class("mua-switch");
        bh_row.pack_end(&bt_switch, false, false, 0);
        bh_row.pack_end(&btn_bt_scan, false, false, 4);
        bt_hdr.widget.pack_start(&bh_row, false, false, 0);
        bt_page.pack_start(&bt_hdr.widget, false, false, 0);

        let bt_sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
        bt_sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        let bt_list_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
        bt_sc.add(&bt_list_box);
        bt_page.pack_start(&bt_sc, true, true, 0);
        stack.add_named(&bt_page, "bluetooth");

        let state = Rc::new(ConnState {
            win: win.clone(),
            wifi_switch: wifi_switch.clone(),
            wifi_status_lbl,
            wifi_list_box,
            wifi_saved: RefCell::new(HashSet::new()),
            syncing_wifi_sw: Cell::new(false),
            eth_list_box,
            vpn_list_box,
            bt_switch: bt_switch.clone(),
            bt_status_lbl,
            bt_list_box,
            syncing_bt_sw: Cell::new(false),
        });

        // Wire controls
        {
            let st = state.clone();
            wifi_switch.connect_active_notify(move |s| {
                if !st.syncing_wifi_sw.get() {
                    st.set_wifi_radio(s.is_active());
                }
            });
        }
        {
            let st = state.clone();
            btn_rescan.connect_clicked(move |_| st.reload_wifi(true));
        }
        {
            let st = state.clone();
            btn_eth_ref.connect_clicked(move |_| st.reload_eth_vpn());
        }
        {
            let st = state.clone();
            bt_switch.connect_active_notify(move |s| {
                if !st.syncing_bt_sw.get() {
                    st.set_bt_radio(s.is_active());
                }
            });
        }
        {
            let st = state.clone();
            btn_bt_scan.connect_clicked(move |_| st.scan_bluetooth());
        }

        // Bottom MuaLensBar
        let st_stack = stack.clone();
        let st_l = state.clone();
        let lens_bar = MuaLensBar::new(
            &[
                ("wifi", "Wi-Fi", "network-wireless-symbolic"),
                ("eth", "Ethernet & VPN", "network-wired-symbolic"),
                ("bluetooth", "Bluetooth", "bluetooth-active-symbolic"),
            ],
            move |lid| {
                st_stack.set_visible_child_name(lid);
                match lid {
                    "wifi" => st_l.reload_wifi(false),
                    "eth" => st_l.reload_eth_vpn(),
                    "bluetooth" => st_l.reload_bluetooth(),
                    _ => {}
                }
            },
        );
        win.set_lens_bar(&lens_bar);
        lens_bar.select("wifi");

        // Global Menu: _Network, _Bluetooth, _Help
        {
            let st1 = state.clone();
            let st2 = state.clone();
            let st3 = state.clone();
            let w_q = win.window.clone();
            win.add_menu(
                gtk_app,
                "_Network",
                vec![
                    MuaMenuItem::action("_Rescan Wi-Fi", "rescan-wifi", Some("<Ctrl>r"), move || {
                        st1.reload_wifi(true);
                    }),
                    MuaMenuItem::action("Refresh _Interfaces & VPN", "refresh-eth", Some("F5"), move || {
                        st2.reload_eth_vpn();
                    }),
                    MuaMenuItem::action("Toggle _Wi-Fi Radio", "toggle-wifi", None, move || {
                        let next = !st3.wifi_switch.is_active();
                        st3.set_wifi_radio(next);
                    }),
                    MuaMenuItem::Separator,
                    MuaMenuItem::action("_Quit", "quit", Some("<Ctrl>q"), move || w_q.close()),
                ],
            );

            let st_bs = state.clone();
            let st_bt = state.clone();
            let st_br = state.clone();
            win.add_menu(
                gtk_app,
                "_Bluetooth",
                vec![
                    MuaMenuItem::action("_Scan Nearby Devices", "bt-scan", Some("<Ctrl>b"), move || {
                        st_bs.scan_bluetooth();
                    }),
                    MuaMenuItem::action("Toggle _Bluetooth Radio", "bt-toggle", None, move || {
                        let next = !st_bt.bt_switch.is_active();
                        st_bt.set_bt_radio(next);
                    }),
                    MuaMenuItem::action("_Refresh Devices", "bt-refresh", None, move || {
                        st_br.reload_bluetooth();
                    }),
                ],
            );

            let w_ab = win.clone();
            win.add_menu(
                gtk_app,
                "_Help",
                vec![MuaMenuItem::action("_About Connectivity", "about", None, move || {
                    show_mua_dialog(
                        &w_ab.window,
                        &w_ab.chameleon,
                        "Connectivity (Unity 7.8 Rust MUA)",
                        "Native Rust Network & Bluetooth Manager powered by NetworkManager (nmcli), iproute2, rfkill, and BlueZ (bluetoothctl).",
                    );
                })],
            );
        }

        win.show_all();
    })
}
