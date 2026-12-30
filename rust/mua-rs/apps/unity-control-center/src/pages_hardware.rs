//! Displays, Sound, Network & Bluetooth, and Power pages for `unity-control-center`.

use crate::sys;
use mua_sdk::prelude::*;
use std::rc::Rc;

pub fn build_display_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    // ── Connected Displays ──
    let c_disp = MuaGlassCard::new(10);
    let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    hdr.pack_start(
        &mua_section_header("Connected Displays", Some("video-display-symbolic")),
        true,
        true,
        0,
    );
    let btn_refresh = gtk::Button::with_label("Refresh");
    btn_refresh.style_context().add_class("mua-btn");
    hdr.pack_end(&btn_refresh, false, false, 0);
    c_disp.widget.pack_start(&hdr, false, false, 0);

    let disp_list = gtk::Box::new(gtk::Orientation::Vertical, 8);
    c_disp.widget.pack_start(&disp_list, false, false, 0);

    let populate_displays = {
        let box_c = disp_list.clone();
        let w = win.clone();
        Rc::new(move || {
            for ch in box_c.children() {
                box_c.remove(&ch);
            }
            let displays = sys::detect_displays();
            if displays.is_empty() {
                let lbl = gtk::Label::new(Some("No connected outputs reported by wlr-randr, xrandr, or DRM sysfs."));
                lbl.set_xalign(0.0);
                lbl.style_context().add_class("mua-dim");
                box_c.pack_start(&lbl, false, false, 4);
            } else {
                for disp in displays {
                    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                    let col = gtk::Box::new(gtk::Orientation::Vertical, 2);
                    let t = gtk::Label::new(None);
                    t.set_xalign(0.0);
                    t.set_markup(&format!(
                        "<b>{}</b>  <span alpha='70%'>({})</span>",
                        glib::markup_escape_text(&disp.name),
                        glib::markup_escape_text(&disp.status)
                    ));
                    let sub = gtk::Label::new(Some(&format!(
                        "Active mode: {}  ·  Backend: {}",
                        if disp.current_mode.is_empty() { "Auto" } else { &disp.current_mode },
                        disp.backend
                    )));
                    sub.set_xalign(0.0);
                    sub.style_context().add_class("mua-dim");
                    col.pack_start(&t, false, false, 0);
                    col.pack_start(&sub, false, false, 0);
                    row.pack_start(&col, true, true, 0);

                    if !disp.modes.is_empty() {
                        let combo = gtk::ComboBoxText::new();
                        for m in disp.modes.iter().take(16) {
                            combo.append(Some(m), m);
                        }
                        if !disp.current_mode.is_empty() {
                            combo.set_active_id(Some(&disp.current_mode));
                        } else {
                            combo.set_active(Some(0));
                        }
                        let btn_apply = gtk::Button::with_label("Apply");
                        btn_apply.style_context().add_class("mua-btn");
                        let d_c = disp.clone();
                        let cb_c = combo.clone();
                        let w_c = w.clone();
                        btn_apply.connect_clicked(move |_| {
                            if let Some(mode) = cb_c.active_id() {
                                if sys::apply_display_mode(&d_c, &mode) {
                                    w_c.show_toast(&format!("{} set to {}", d_c.name, mode), 2000);
                                } else {
                                    w_c.show_toast("Could not change mode on this compositor", 2200);
                                }
                            }
                        });
                        row.pack_end(&btn_apply, false, false, 0);
                        row.pack_end(&combo, false, false, 0);
                    }
                    box_c.pack_start(&row, false, false, 4);
                }
            }
            box_c.show_all();
        })
    };
    populate_displays();
    {
        let pop = populate_displays.clone();
        btn_refresh.connect_clicked(move |_| pop());
    }
    vb.pack_start(&c_disp.widget, false, false, 0);

    // ── Brightness & Night Light ──
    let c_br = MuaGlassCard::new(10);
    c_br.widget.pack_start(
        &mua_section_header("Brightness & Night Light", Some("display-brightness-symbolic")),
        false,
        false,
        0,
    );

    let (has_bl, cur_br) = sys::read_brightness_pct();
    let br_title = if has_bl {
        "Screen Brightness (%)"
    } else {
        "Screen Brightness (%) — via brightnessctl"
    };
    c_br.widget.pack_start(
        &mua_slider_row(br_title, 5.0, 100.0, 1.0, cur_br, |v| {
            sys::set_brightness_pct(v);
        }),
        false,
        false,
        0,
    );

    let tweak = sys::load_tweak_map();
    let cur_nl = sys::gsettings_get_bool(
        "org.gnome.settings-daemon.plugins.color",
        "night-light-enabled",
        sys::tweak_get_bool(&tweak, "night_light_enabled", false),
    );
    {
        let w = win.clone();
        c_br.widget.pack_start(
            &mua_switch_row(
                "Night Light",
                "Warm display color temperature at night to reduce eye strain",
                cur_nl,
                move |on| {
                    sys::gsettings_set_bool(
                        "org.gnome.settings-daemon.plugins.color",
                        "night-light-enabled",
                        on,
                    );
                    sys::save_tweak_kv("night_light_enabled", serde_json::json!(on));
                    w.show_toast(
                        if on { "Night Light enabled" } else { "Night Light disabled" },
                        1800,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }

    let cur_temp = sys::tweak_get_str(&tweak, "night_light_temp", "4200")
        .parse::<f64>()
        .unwrap_or(4200.0)
        .clamp(2500.0, 6500.0);
    c_br.widget.pack_start(
        &mua_slider_row("Night Light Temperature (K)", 2500.0, 6500.0, 100.0, cur_temp, |v| {
            let k = v.round() as u32;
            sys::save_tweak_kv("night_light_temp", serde_json::json!(k));
        }),
        false,
        false,
        0,
    );

    vb.pack_start(&c_br.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}

pub fn build_sound_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    // ── Output Volume & Mute ──
    let c_out = MuaGlassCard::new(10);
    c_out.widget.pack_start(
        &mua_section_header("Output Audio", Some("audio-volume-high-symbolic")),
        false,
        false,
        0,
    );

    let (vol, muted) = sys::read_output_volume();
    c_out.widget.pack_start(
        &mua_slider_row("Output Volume (%)", 0.0, 150.0, 2.0, vol, |v| {
            sys::set_output_volume(v);
        }),
        false,
        false,
        0,
    );
    {
        let w = win.clone();
        c_out.widget.pack_start(
            &mua_switch_row(
                "Mute Output",
                "Silence default speakers / headphones",
                muted,
                move |on| {
                    sys::set_output_mute(on);
                    w.show_toast(if on { "Audio muted" } else { "Audio unmuted" }, 1400);
                },
            ),
            false,
            false,
            0,
        );
    }

    // Output Sink Selector
    let sink_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let sink_lbl = gtk::Label::new(Some("Output Device"));
    sink_lbl.set_xalign(0.0);
    let sink_combo = gtk::ComboBoxText::new();
    let btn_ref_sinks = gtk::Button::with_label("Refresh");
    btn_ref_sinks.style_context().add_class("mua-btn");

    let fill_sinks = {
        let cb = sink_combo.clone();
        Rc::new(move || {
            cb.remove_all();
            let (sinks, def) = sys::list_audio_sinks();
            if sinks.is_empty() {
                cb.append(Some(""), "No output sinks detected");
                cb.set_active(Some(0));
            } else {
                for (name, desc) in &sinks {
                    cb.append(Some(name), desc);
                }
                if !def.is_empty() && cb.set_active_id(Some(&def)) {
                    // selected default
                } else {
                    cb.set_active(Some(0));
                }
            }
        })
    };
    fill_sinks();

    {
        let w = win.clone();
        sink_combo.connect_changed(move |cb| {
            if let Some(id) = cb.active_id() {
                let name = id.to_string();
                if !name.is_empty() {
                    sys::set_default_sink(&name);
                    if let Some(txt) = cb.active_text() {
                        w.show_toast(&format!("Output device: {txt}"), 1600);
                    }
                }
            }
        });
    }
    {
        let fs = fill_sinks.clone();
        btn_ref_sinks.connect_clicked(move |_| fs());
    }

    sink_row.pack_start(&sink_lbl, true, true, 0);
    sink_row.pack_end(&btn_ref_sinks, false, false, 0);
    sink_row.pack_end(&sink_combo, false, false, 0);
    c_out.widget.pack_start(&sink_row, false, false, 4);

    vb.pack_start(&c_out.widget, false, false, 0);

    // ── Input Microphone ──
    let c_in = MuaGlassCard::new(10);
    c_in.widget.pack_start(
        &mua_section_header("Input Microphone", Some("audio-input-microphone-symbolic")),
        false,
        false,
        0,
    );
    let mic_muted = sys::read_mic_mute();
    {
        let w = win.clone();
        c_in.widget.pack_start(
            &mua_switch_row(
                "Mute Microphone",
                "Mute the default system audio capture device",
                mic_muted,
                move |on| {
                    sys::set_mic_mute(on);
                    w.show_toast(
                        if on { "Microphone muted" } else { "Microphone active" },
                        1400,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }
    vb.pack_start(&c_in.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}

pub fn build_network_bt_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    // ── Connectivity Quick Launch Hero ──
    let c_top = MuaGlassCard::new(10);
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let col = gtk::Box::new(gtk::Orientation::Vertical, 4);
    let t = gtk::Label::new(None);
    t.set_xalign(0.0);
    t.set_markup("<b>Unity Connectivity Manager</b>");
    let sub = gtk::Label::new(Some(
        "Scan Wi-Fi networks, manage VPNs, and pair Bluetooth devices in the dedicated MUA Connectivity app.",
    ));
    sub.set_xalign(0.0);
    sub.set_line_wrap(true);
    sub.style_context().add_class("mua-dim");
    col.pack_start(&t, false, false, 0);
    col.pack_start(&sub, false, false, 0);
    row.pack_start(&col, true, true, 0);

    let btn_conn = gtk::Button::with_label("Open Connectivity Manager");
    btn_conn.style_context().add_class("mua-btn");
    btn_conn.style_context().add_class("mua-btn-accent");
    btn_conn.set_valign(gtk::Align::Center);
    {
        let w = win.clone();
        btn_conn.connect_clicked(move |_| {
            spawn_detached("/opt/unity-7.8/bin/unity-connectivity || unity-connectivity");
            w.show_toast("Launching Unity Connectivity…", 1800);
        });
    }
    row.pack_end(&btn_conn, false, false, 0);
    c_top.widget.pack_start(&row, false, false, 0);
    vb.pack_start(&c_top.widget, false, false, 0);

    // ── Radio Toggles ──
    let c_rad = MuaGlassCard::new(10);
    c_rad.widget.pack_start(
        &mua_section_header("Wireless Radios", Some("network-wireless-symbolic")),
        false,
        false,
        0,
    );
    {
        let w = win.clone();
        c_rad.widget.pack_start(
            &mua_switch_row(
                "Wi-Fi Radio",
                "Enable or disable wireless networking via NetworkManager",
                sys::read_wifi_enabled(),
                move |on| {
                    sys::set_wifi_enabled(on);
                    w.show_toast(if on { "Wi-Fi turned on" } else { "Wi-Fi turned off" }, 1600);
                },
            ),
            false,
            false,
            0,
        );
    }
    {
        let w = win.clone();
        c_rad.widget.pack_start(
            &mua_switch_row(
                "Bluetooth Radio",
                "Power Bluetooth adapter on or off",
                sys::read_bt_enabled(),
                move |on| {
                    sys::set_bt_enabled(on);
                    w.show_toast(
                        if on { "Bluetooth turned on" } else { "Bluetooth turned off" },
                        1600,
                    );
                },
            ),
            false,
            false,
            0,
        );
    }
    vb.pack_start(&c_rad.widget, false, false, 0);

    // ── Live Network & Bluetooth Status ──
    let c_st = MuaGlassCard::new(10);
    let hdr = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    hdr.pack_start(
        &mua_section_header("Live Status Summary", Some("network-transmit-receive-symbolic")),
        true,
        true,
        0,
    );
    let btn_ref = gtk::Button::with_label("Refresh");
    btn_ref.style_context().add_class("mua-btn");
    hdr.pack_end(&btn_ref, false, false, 0);
    c_st.widget.pack_start(&hdr, false, false, 0);

    let net_lbl = gtk::Label::new(Some(&sys::read_network_summary()));
    net_lbl.set_xalign(0.0);
    net_lbl.set_selectable(true);
    net_lbl.set_line_wrap(true);
    c_st.widget.pack_start(&net_lbl, false, false, 2);

    let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
    sep.style_context().add_class("mua-sep");
    c_st.widget.pack_start(&sep, false, false, 4);

    let bt_lbl = gtk::Label::new(Some(&sys::read_bt_summary()));
    bt_lbl.set_xalign(0.0);
    bt_lbl.set_selectable(true);
    bt_lbl.set_line_wrap(true);
    c_st.widget.pack_start(&bt_lbl, false, false, 2);

    {
        let nl = net_lbl.clone();
        let bl = bt_lbl.clone();
        btn_ref.connect_clicked(move |_| {
            nl.set_text(&sys::read_network_summary());
            bl.set_text(&sys::read_bt_summary());
        });
    }

    vb.pack_start(&c_st.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}

pub fn build_power_page(win: &Rc<MuaWindow>) -> gtk::Widget {
    let sc = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    sc.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);

    let vb = gtk::Box::new(gtk::Orientation::Vertical, 14);
    vb.set_border_width(20);

    // ── Battery & AC Status ──
    let c_bat = MuaGlassCard::new(10);
    c_bat.widget.pack_start(
        &mua_section_header("Battery & Power Supply", Some("battery-good-symbolic")),
        false,
        false,
        0,
    );

    let info = sys::read_battery_info();
    let status_lbl = gtk::Label::new(None);
    status_lbl.set_xalign(0.0);
    if info.present {
        status_lbl.set_markup(&format!(
            "<span size='large'><b>{}%</b></span>  —  {}  (AC: {})",
            info.capacity,
            glib::markup_escape_text(&info.status),
            if info.ac_online { "Connected" } else { "Unplugged" }
        ));
    } else {
        status_lbl.set_markup("<span size='large'><b>AC Power</b></span>  —  Desktop / No battery detected");
    }
    c_bat.widget.pack_start(&status_lbl, false, false, 0);

    let bar = gtk::ProgressBar::new();
    bar.set_fraction((info.capacity as f64 / 100.0).clamp(0.0, 1.0));
    bar.set_show_text(false);
    c_bat.widget.pack_start(&bar, false, false, 4);

    let mut telemetry = Vec::new();
    if let Some(h) = info.health_pct {
        telemetry.push(format!("Battery Health: {h}%"));
    }
    if let Some(w) = info.watts {
        telemetry.push(format!("Power Draw: {w:.1} W"));
    }
    if let Some(c) = info.cycles {
        telemetry.push(format!("Charge Cycles: {c}"));
    }
    if !telemetry.is_empty() {
        let tel_lbl = gtk::Label::new(Some(&telemetry.join("   ·   ")));
        tel_lbl.set_xalign(0.0);
        tel_lbl.style_context().add_class("mua-dim");
        c_bat.widget.pack_start(&tel_lbl, false, false, 0);
    }
    vb.pack_start(&c_bat.widget, false, false, 0);

    // ── Power Profile Selector ──
    let c_prof = MuaGlassCard::new(10);
    c_prof.widget.pack_start(
        &mua_section_header("Power Profile", Some("power-profile-balanced-symbolic")),
        false,
        false,
        0,
    );

    let cur_prof = sys::read_power_profile();
    let prof_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let mut prof_btns: Vec<(String, gtk::Button)> = Vec::new();
    for (id, label) in [
        ("power-saver", "Power Saver"),
        ("balanced", "Balanced"),
        ("performance", "Performance"),
    ] {
        let b = gtk::Button::with_label(label);
        b.style_context().add_class("mua-btn");
        if cur_prof == id {
            b.style_context().add_class("mua-btn-accent");
        }
        prof_row.pack_start(&b, true, true, 0);
        prof_btns.push((id.to_string(), b));
    }
    let prof_btns_rc = Rc::new(prof_btns);
    for (id, b) in prof_btns_rc.iter() {
        let all = prof_btns_rc.clone();
        let target = id.clone();
        let w = win.clone();
        b.connect_clicked(move |_| {
            let ok = sys::set_power_profile(&target);
            for (pid, btn) in all.iter() {
                if *pid == target {
                    btn.style_context().add_class("mua-btn-accent");
                } else {
                    btn.style_context().remove_class("mua-btn-accent");
                }
            }
            w.show_toast(
                if ok {
                    format!("Power profile set to {target}")
                } else {
                    format!("Selected {target} (powerprofilesctl unavailable)")
                }
                .as_str(),
                1800,
            );
        });
    }
    c_prof.widget.pack_start(&prof_row, false, false, 4);

    // Quick Session Actions
    let act_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let b_lock = gtk::Button::with_label("Lock Screen");
    b_lock.style_context().add_class("mua-btn");
    b_lock.connect_clicked(|_| {
        spawn_detached("/opt/unity-7.8/bin/unity-lockscreen || loginctl lock-session");
    });
    let b_susp = gtk::Button::with_label("Suspend Now");
    b_susp.style_context().add_class("mua-btn");
    b_susp.connect_clicked(|_| {
        spawn_detached("systemctl suspend");
    });
    act_row.pack_start(&b_lock, false, false, 0);
    act_row.pack_start(&b_susp, false, false, 0);
    c_prof.widget.pack_start(&act_row, false, false, 6);

    vb.pack_start(&c_prof.widget, false, false, 0);

    sc.add(&vb);
    sc.upcast()
}
