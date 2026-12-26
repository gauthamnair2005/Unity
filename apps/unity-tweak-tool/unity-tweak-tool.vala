/*
 * Unity 7.8.1 Tweak Tool — Native GTK3 Configuration Suite
 * Unified controls for Launcher, Panel, Virtual Desktops, 3/4-Finger Touchpad Gestures,
 * Animations, Themes & Desktop across BOTH X11 Unity 7.8.1 and Native Wayland Unity 7.8.1.
 */

using Gtk;
using Gdk;
using GLib;

namespace UnityTweak {

    public class TweakWindow : Gtk.ApplicationWindow {
        private Gtk.Stack stack;
        private string cfg_dir;
        private string tweak_path;
        private string gestures_path;

        private GLib.Settings iface_settings;
        private GLib.Settings unity_settings;
        private GLib.Settings launcher_settings;
        private GLib.Settings dt_settings;
        private GLib.Settings pwr_settings;

        private HashTable<string, string> gesture_map = new HashTable<string, string> (str_hash, str_equal);
        private HashTable<string, string> tweak_map = new HashTable<string, string> (str_hash, str_equal);

        private string[] gesture_actions = {
            "overview",
            "show-desktop",
            "next-window",
            "prev-window",
            "desktop-next",
            "desktop-prev",
            "expo",
            "toggle-dash",
            "toggle-hud",
            "none"
        };

        private string[] gesture_labels = {
            "Window Overview / Spread (Super+W)",
            "Show Desktop (Ctrl+Super+D)",
            "Switch to Next Window (Alt+Tab)",
            "Switch to Previous Window (Alt+Shift+Tab)",
            "Switch to Next Virtual Desktop",
            "Switch to Previous Virtual Desktop",
            "Virtual Desktops Grid / Expo (Super+S)",
            "Toggle Unity Dash (Super)",
            "Toggle Unity HUD (Alt)",
            "Disabled"
        };

        public TweakWindow (Gtk.Application app, string? start_page = null) {
            Object (application: app, title: "Unity Tweak Tool 7.8.1");
            set_default_size (820, 580);
            set_icon_name ("preferences-desktop");

            cfg_dir = GLib.Path.build_filename (Environment.get_user_config_dir (), "unity-7.8");
            DirUtils.create_with_parents (cfg_dir, 0755);
            tweak_path = GLib.Path.build_filename (cfg_dir, "tweak.json");
            gestures_path = GLib.Path.build_filename (cfg_dir, "gestures.json");

            iface_settings = new GLib.Settings ("org.gnome.desktop.interface");
            unity_settings = safe_settings ("com.canonical.Unity");
            launcher_settings = safe_settings ("com.canonical.Unity.Launcher");
            dt_settings = safe_settings ("com.canonical.indicator.datetime");
            pwr_settings = safe_settings ("com.canonical.indicator.power");

            load_defaults ();
            load_json_map (tweak_path, tweak_map);
            load_json_map (gestures_path, gesture_map);

            build_ui ();
            if (start_page != null) stack.set_visible_child_name (start_page);
        }

        private GLib.Settings? safe_settings (string schema_id) {
            var src = SettingsSchemaSource.get_default ();
            if (src != null && src.lookup (schema_id, true) != null) {
                return new GLib.Settings (schema_id);
            }
            return null;
        }

        private void load_defaults () {
            /* Default 3- & 4-finger multi-touch touchpad gestures */
            gesture_map["enabled"] = "true";
            gesture_map["swipe_3_up"] = "overview";
            gesture_map["swipe_3_down"] = "show-desktop";
            gesture_map["swipe_3_left"] = "next-window";
            gesture_map["swipe_3_right"] = "prev-window";
            gesture_map["swipe_4_left"] = "desktop-next";
            gesture_map["swipe_4_right"] = "desktop-prev";
            gesture_map["swipe_4_up"] = "expo";
            gesture_map["swipe_4_down"] = "toggle-dash";
            gesture_map["pinch_in"] = "expo";
            gesture_map["pinch_out"] = "toggle-dash";

            /* Default visual/animation/desktop tweaks */
            tweak_map["launcher_size"] = "48";
            tweak_map["launcher_autohide"] = "false";
            tweak_map["launcher_opacity"] = "0.85";
            tweak_map["launcher_position"] = "Left";
            tweak_map["panel_opacity"] = "0.92";
            tweak_map["desktops_count"] = "4";
            tweak_map["desktops_hsize"] = "2";
            tweak_map["desktops_vsize"] = "2";
            tweak_map["animations_enabled"] = "true";
            tweak_map["animation_style"] = "Glide";
            tweak_map["animation_duration_ms"] = "200";
            tweak_map["window_snapping"] = "true";
            tweak_map["window_shadows"] = "true";
            tweak_map["show_desktop_icons"] = "true";
            tweak_map["desktop_icon_spacing"] = "4";
        }

        private void load_json_map (string path, HashTable<string, string> target) {
            if (!FileUtils.test (path, FileTest.IS_REGULAR)) return;
            try {
                var p = new Json.Parser ();
                p.load_from_file (path);
                var obj = p.get_root ().get_object ();
                foreach (var k in obj.get_members ()) {
                    var node = obj.get_member (k);
                    if (node.get_node_type () == Json.NodeType.VALUE) {
                        var v = node.get_string ();
                        if (v != null) target[k] = v;
                    }
                }
            } catch (Error e) {}
        }

        private void save_json_map (string path, HashTable<string, string> src) {
            var b = new Json.Builder ();
            b.begin_object ();
            src.foreach ((k, v) => {
                b.set_member_name (k);
                b.add_string_value (v);
            });
            b.end_object ();
            var gen = new Json.Generator ();
            gen.pretty = true;
            gen.set_root (b.get_root ());
            try { gen.to_file (path); } catch (Error e) {}
        }

        private void dconf_set (string key, string gvariant_val) {
            try {
                Process.spawn_command_line_async (@"dconf write $key \"$gvariant_val\"");
            } catch (Error e) {}
        }

        private void notify_wayland_reload () {
            save_json_map (tweak_path, tweak_map);
            save_json_map (gestures_path, gesture_map);
            try {
                Process.spawn_command_line_async ("pkill -HUP -f unity-78-gestures");
            } catch (Error e) {}
        }

        private void build_ui () {
            var root = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);
            add (root);

            /* Classic Unity Global Menu */
            var mb = new Gtk.MenuBar ();
            var m_app = new Gtk.Menu ();
            var mi_app = new Gtk.MenuItem.with_mnemonic ("_Tweak");
            mi_app.set_submenu (m_app);
            var mi_apply = new Gtk.MenuItem.with_mnemonic ("_Apply & Reload Shell");
            mi_apply.activate.connect (() => notify_wayland_reload ());
            m_app.append (mi_apply);
            var mi_reset = new Gtk.MenuItem.with_mnemonic ("_Reset Defaults");
            mi_reset.activate.connect (() => {
                load_defaults ();
                notify_wayland_reload ();
            });
            m_app.append (mi_reset);
            m_app.append (new Gtk.SeparatorMenuItem ());
            var mi_q = new Gtk.MenuItem.with_mnemonic ("_Quit");
            mi_q.activate.connect (() => close ());
            m_app.append (mi_q);
            mb.append (mi_app);

            var m_help = new Gtk.Menu ();
            var mi_help = new Gtk.MenuItem.with_mnemonic ("_Help");
            mi_help.set_submenu (m_help);
            var mi_ab = new Gtk.MenuItem.with_mnemonic ("_About Unity Tweak Tool");
            mi_ab.activate.connect (() => {
                var dlg = new Gtk.AboutDialog ();
                dlg.transient_for = this;
                dlg.program_name = "Unity Tweak Tool";
                dlg.version = "7.8.1";
                dlg.comments = "Native GTK3 configuration suite for Unity 7.8.1";
                dlg.logo_icon_name = "preferences-desktop";
                dlg.run ();
                dlg.destroy ();
            });
            m_help.append (mi_ab);
            mb.append (mi_help);
            root.pack_start (mb, false, false, 0);

            var hbox = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 0);
            root.pack_start (hbox, true, true, 0);

            stack = new Gtk.Stack ();
            stack.transition_type = Gtk.StackTransitionType.CROSSFADE;
            stack.transition_duration = 120;

            var sidebar = new Gtk.StackSidebar ();
            sidebar.stack = stack;
            sidebar.set_size_request (195, -1);
            hbox.pack_start (sidebar, false, false, 0);
            hbox.pack_start (new Gtk.Separator (Gtk.Orientation.VERTICAL), false, false, 0);

            stack.add_titled (wrap_scroll (build_launcher_page ()), "launcher", "Launcher & Dash");
            stack.add_titled (wrap_scroll (build_panel_page ()), "panel", "Panel & Menus");
            stack.add_titled (wrap_scroll (build_desktops_page ()), "desktops", "Virtual Desktops");
            stack.add_titled (wrap_scroll (build_gestures_page ()), "gestures", "Touchpad Gestures");
            stack.add_titled (wrap_scroll (build_animations_page ()), "animations", "Animations & Effects");
            stack.add_titled (wrap_scroll (build_theme_page ()), "theme", "Theme & Fonts");
            stack.add_titled (wrap_scroll (build_desktop_files_page ()), "desktop", "Desktop & System");
            hbox.pack_start (stack, true, true, 0);
        }

        private Gtk.Widget wrap_scroll (Gtk.Widget child) {
            var sw = new Gtk.ScrolledWindow (null, null);
            sw.set_policy (Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC);
            sw.add (child);
            return sw;
        }

        private Gtk.Box make_page (string title_txt, string subtitle_txt) {
            var box = new Gtk.Box (Gtk.Orientation.VERTICAL, 10);
            box.margin = 18;
            var lbl = new Gtk.Label (null);
            lbl.set_markup (@"<span size='large' weight='bold'>$title_txt</span>");
            lbl.halign = Gtk.Align.START;
            box.pack_start (lbl, false, false, 0);
            var sub = new Gtk.Label (subtitle_txt);
            sub.halign = Gtk.Align.START;
            sub.get_style_context ().add_class ("dim-label");
            sub.wrap = true;
            box.pack_start (sub, false, false, 0);
            box.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 4);
            return box;
        }

        private void add_row (Gtk.Box page, string label_txt, Gtk.Widget control) {
            var r = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 12);
            var l = new Gtk.Label (label_txt);
            l.halign = Gtk.Align.START;
            r.pack_start (l, true, true, 0);
            control.valign = Gtk.Align.CENTER;
            r.pack_end (control, false, false, 0);
            page.pack_start (r, false, false, 0);
        }

        private Gtk.Widget build_launcher_page () {
            var p = make_page ("Launcher & Dash", "Customize the Unity 7.8.1 Launcher bar, Host OS Logo Dash overlay, and chameleon tinting.");

            var sc_size = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 32, 64, 2);
            sc_size.set_size_request (200, -1);
            sc_size.set_value (double.parse (tweak_map["launcher_size"] ?? "48"));
            sc_size.value_changed.connect (() => {
                int v = (int) sc_size.get_value ();
                tweak_map["launcher_size"] = v.to_string ();
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/unityshell/icon-size", v.to_string ());
                notify_wayland_reload ();
            });
            add_row (p, "Launcher Icon Size (px)", sc_size);

            var sw_hide = new Gtk.Switch ();
            sw_hide.active = (tweak_map["launcher_autohide"] == "true");
            sw_hide.notify["active"].connect (() => {
                tweak_map["launcher_autohide"] = sw_hide.active ? "true" : "false";
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/unityshell/launcher-hide-mode", sw_hide.active ? "1" : "0");
                notify_wayland_reload ();
            });
            add_row (p, "Auto-hide Launcher", sw_hide);

            var sc_op = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 0.3, 1.0, 0.05);
            sc_op.set_size_request (200, -1);
            sc_op.set_value (double.parse (tweak_map["launcher_opacity"] ?? "0.85"));
            sc_op.value_changed.connect (() => {
                tweak_map["launcher_opacity"] = "%.2f".printf (sc_op.get_value ());
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/unityshell/launcher-opacity", "%.2f".printf (sc_op.get_value ()));
                notify_wayland_reload ();
            });
            add_row (p, "Launcher Opacity", sc_op);

            var cb_pos = new Gtk.ComboBoxText ();
            cb_pos.append ("Left", "Left (Classic Unity 7)");
            cb_pos.append ("Bottom", "Bottom");
            cb_pos.active_id = tweak_map["launcher_position"] ?? "Left";
            cb_pos.changed.connect (() => {
                string pos = cb_pos.active_id ?? "Left";
                tweak_map["launcher_position"] = pos;
                if (launcher_settings != null) launcher_settings.set_string ("launcher-position", pos);
                notify_wayland_reload ();
            });
            add_row (p, "Launcher Position", cb_pos);

            var cb_blur = new Gtk.ComboBoxText ();
            cb_blur.append ("2", "Active Blur");
            cb_blur.append ("1", "Static Blur");
            cb_blur.append ("0", "No Blur");
            cb_blur.active_id = "2";
            cb_blur.changed.connect (() => {
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/unityshell/dash-blur-experimental", cb_blur.active_id ?? "2");
            });
            add_row (p, "Dash Background Blur", cb_blur);

            return p;
        }

        private Gtk.Widget build_panel_page () {
            var p = make_page ("Panel & Global Menus", "Configure the 24px Unity top bar, indicators, clock, and global application menus.");

            var sc_pop = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 0.4, 1.0, 0.05);
            sc_pop.set_size_request (200, -1);
            sc_pop.set_value (double.parse (tweak_map["panel_opacity"] ?? "0.92"));
            sc_pop.value_changed.connect (() => {
                tweak_map["panel_opacity"] = "%.2f".printf (sc_pop.get_value ());
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/unityshell/panel-opacity", "%.2f".printf (sc_pop.get_value ()));
                notify_wayland_reload ();
            });
            add_row (p, "Panel Opacity", sc_pop);

            var sw_lim = new Gtk.Switch ();
            if (unity_settings != null) sw_lim.active = unity_settings.get_boolean ("integrated-menus");
            sw_lim.notify["active"].connect (() => {
                if (unity_settings != null) unity_settings.set_boolean ("integrated-menus", sw_lim.active);
            });
            add_row (p, "Show Menus in Window Titlebar (instead of Top Panel)", sw_lim);

            var sw_sec = new Gtk.Switch ();
            if (dt_settings != null) sw_sec.active = dt_settings.get_boolean ("show-seconds");
            sw_sec.notify["active"].connect (() => {
                if (dt_settings != null) dt_settings.set_boolean ("show-seconds", sw_sec.active);
                notify_wayland_reload ();
            });
            add_row (p, "Show Seconds in Panel Clock", sw_sec);

            var sw_date = new Gtk.Switch ();
            if (dt_settings != null) sw_date.active = dt_settings.get_boolean ("show-date");
            sw_date.notify["active"].connect (() => {
                if (dt_settings != null) dt_settings.set_boolean ("show-date", sw_date.active);
                notify_wayland_reload ();
            });
            add_row (p, "Show Date in Panel Clock", sw_date);

            var sw_bat = new Gtk.Switch ();
            if (pwr_settings != null) sw_bat.active = pwr_settings.get_boolean ("show-percentage");
            sw_bat.notify["active"].connect (() => {
                if (pwr_settings != null) pwr_settings.set_boolean ("show-percentage", sw_bat.active);
                notify_wayland_reload ();
            });
            add_row (p, "Show Battery Percentage", sw_bat);

            return p;
        }

        private Gtk.Widget build_desktops_page () {
            var p = make_page ("Virtual Desktops & Workspaces", "Manage multiple desktops, Expo grid overview (Super+S), and smooth workspace switching.");

            var sp_cnt = new Gtk.SpinButton.with_range (1, 8, 1);
            sp_cnt.value = double.parse (tweak_map["desktops_count"] ?? "4");
            sp_cnt.value_changed.connect (() => {
                int c = sp_cnt.get_value_as_int ();
                tweak_map["desktops_count"] = c.to_string ();
                int hs = c <= 2 ? c : (int) Math.ceil (c / 2.0);
                int vs = c <= 2 ? 1 : 2;
                tweak_map["desktops_hsize"] = hs.to_string ();
                tweak_map["desktops_vsize"] = vs.to_string ();
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/core/hsize", hs.to_string ());
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/core/vsize", vs.to_string ());
                notify_wayland_reload ();
            });
            add_row (p, "Number of Virtual Desktops", sp_cnt);

            var sp_h = new Gtk.SpinButton.with_range (1, 4, 1);
            sp_h.value = double.parse (tweak_map["desktops_hsize"] ?? "2");
            sp_h.value_changed.connect (() => {
                int hs = sp_h.get_value_as_int ();
                tweak_map["desktops_hsize"] = hs.to_string ();
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/core/hsize", hs.to_string ());
                notify_wayland_reload ();
            });
            add_row (p, "Horizontal Columns (Compiz Wall / Expo)", sp_h);

            var sp_v = new Gtk.SpinButton.with_range (1, 4, 1);
            sp_v.value = double.parse (tweak_map["desktops_vsize"] ?? "2");
            sp_v.value_changed.connect (() => {
                int vs = sp_v.get_value_as_int ();
                tweak_map["desktops_vsize"] = vs.to_string ();
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/core/vsize", vs.to_string ());
                notify_wayland_reload ();
            });
            add_row (p, "Vertical Rows (Compiz Wall / Expo)", sp_v);

            var btn_expo = new Gtk.Button.with_label ("Open Virtual Desktops Overview (Super+S)");
            btn_expo.clicked.connect (() => {
                try {
                    Process.spawn_command_line_async ("/opt/unity-7.8/libexec/unity-78-gestures --trigger expo");
                } catch (Error e) {}
            });
            p.pack_start (btn_expo, false, false, 8);

            return p;
        }

        private Gtk.ComboBoxText make_gesture_combo (string key) {
            var cb = new Gtk.ComboBoxText ();
            for (int i = 0; i < gesture_actions.length; i++) {
                cb.append (gesture_actions[i], gesture_labels[i]);
            }
            cb.active_id = gesture_map[key] ?? "none";
            cb.changed.connect (() => {
                gesture_map[key] = cb.active_id ?? "none";
                notify_wayland_reload ();
            });
            return cb;
        }

        private Gtk.Widget build_gestures_page () {
            var p = make_page ("3-Finger & 4-Finger Touchpad Gestures", "Configure smooth multi-touch touchpad gestures handled natively by the Unity 7.8 Wayland compositor.");

            var sw_en = new Gtk.Switch ();
            sw_en.active = (gesture_map["enabled"] != "false");
            sw_en.notify["active"].connect (() => {
                gesture_map["enabled"] = sw_en.active ? "true" : "false";
                notify_wayland_reload ();
            });
            add_row (p, "Enable Multi-Finger Touchpad Gestures", sw_en);

            p.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 4);

            add_row (p, "3-Finger Swipe Up", make_gesture_combo ("swipe_3_up"));
            add_row (p, "3-Finger Swipe Down", make_gesture_combo ("swipe_3_down"));
            add_row (p, "3-Finger Swipe Left", make_gesture_combo ("swipe_3_left"));
            add_row (p, "3-Finger Swipe Right", make_gesture_combo ("swipe_3_right"));

            p.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 4);

            add_row (p, "4-Finger Swipe Left", make_gesture_combo ("swipe_4_left"));
            add_row (p, "4-Finger Swipe Right", make_gesture_combo ("swipe_4_right"));
            add_row (p, "4-Finger Swipe Up", make_gesture_combo ("swipe_4_up"));
            add_row (p, "4-Finger Swipe Down", make_gesture_combo ("swipe_4_down"));
            add_row (p, "Pinch In (2/3 Fingers)", make_gesture_combo ("pinch_in"));
            add_row (p, "Pinch Out (2/3 Fingers)", make_gesture_combo ("pinch_out"));

            var note = new Gtk.Label ("Changes apply immediately — the Rust Wayland compositor reads ~/.config/unity-7.8/gestures.json live on every touchpad gesture.");
            note.wrap = true;
            note.halign = Gtk.Align.START;
            note.get_style_context ().add_class ("dim-label");
            p.pack_start (note, false, false, 8);

            return p;
        }

        private Gtk.Widget build_animations_page () {
            var p = make_page ("Animations & Window Effects", "Fine-tune window open/close/minimize animations, speed, snapping, and shadows.");

            var sw_anim = new Gtk.Switch ();
            sw_anim.active = (tweak_map["animations_enabled"] != "false");
            sw_anim.notify["active"].connect (() => {
                tweak_map["animations_enabled"] = sw_anim.active ? "true" : "false";
                iface_settings.set_boolean ("enable-animations", sw_anim.active);
                notify_wayland_reload ();
            });
            add_row (p, "Enable Smooth Desktop & Window Animations", sw_anim);

            var cb_style = new Gtk.ComboBoxText ();
            string[] styles = { "Glide", "Zoom", "Magic Lamp", "Fade", "Sidekick" };
            foreach (var s in styles) cb_style.append (s, s);
            cb_style.active_id = tweak_map["animation_style"] ?? "Glide";
            cb_style.changed.connect (() => {
                string s = cb_style.active_id ?? "Glide";
                tweak_map["animation_style"] = s;
                string compiz_effect = "animation:Glide 2";
                if (s == "Zoom") compiz_effect = "animation:Zoom";
                else if (s == "Magic Lamp") compiz_effect = "animation:Magic Lamp";
                else if (s == "Fade") compiz_effect = "animation:Fade";
                else if (s == "Sidekick") compiz_effect = "animation:Sidekick";
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/animation/open-effects", @"['$compiz_effect', 'animation:Fade', 'animation:Fade']");
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/animation/close-effects", @"['$compiz_effect', 'animation:Fade', 'animation:Fade']");
                notify_wayland_reload ();
            });
            add_row (p, "Window Animation Style", cb_style);

            var sc_dur = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 80, 450, 20);
            sc_dur.set_size_request (200, -1);
            sc_dur.set_value (double.parse (tweak_map["animation_duration_ms"] ?? "220"));
            sc_dur.value_changed.connect (() => {
                int ms = (int) sc_dur.get_value ();
                tweak_map["animation_duration_ms"] = ms.to_string ();
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/animation/open-durations", @"[$ms, 150, 150]");
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/animation/close-durations", @"[$ms, 150, 150]");
                notify_wayland_reload ();
            });
            add_row (p, "Animation Duration (ms)", sc_dur);

            var sw_snap = new Gtk.Switch ();
            sw_snap.active = (tweak_map["window_snapping"] != "false");
            sw_snap.notify["active"].connect (() => {
                tweak_map["window_snapping"] = sw_snap.active ? "true" : "false";
                notify_wayland_reload ();
            });
            add_row (p, "Edge Window Snapping & Grid (Super+Arrows)", sw_snap);

            var sw_sh = new Gtk.Switch ();
            sw_sh.active = (tweak_map["window_shadows"] != "false");
            sw_sh.notify["active"].connect (() => {
                tweak_map["window_shadows"] = sw_sh.active ? "true" : "false";
                notify_wayland_reload ();
            });
            add_row (p, "Window Drop Shadows", sw_sh);

            return p;
        }

        private string[] scan_dirs (string[] roots, string marker) {
            var set = new GenericSet<string> (str_hash, str_equal);
            foreach (var r in roots) {
                if (!FileUtils.test (r, FileTest.IS_DIR)) continue;
                try {
                    var dir = Dir.open (r);
                    string? name;
                    while ((name = dir.read_name ()) != null) {
                        string full = GLib.Path.build_filename (r, name, marker);
                        if (FileUtils.test (full, FileTest.EXISTS)) set.add (name);
                    }
                } catch (Error e) {}
            }
            string[] arr = {};
            set.foreach ((k) => { arr += k; });
            return arr;
        }

        private Gtk.Widget build_theme_page () {
            var p = make_page ("Theme & Typography", "Choose GTK themes (Ambiance, Radiance, Yaru), icon packs, cursors, and UI scaling.");

            var cb_gtk = new Gtk.ComboBoxText ();
            string cur_gtk = iface_settings.get_string ("gtk-theme");
            foreach (var t in scan_dirs ({ "/usr/share/themes", "/opt/unity-7.8/share/themes" }, "gtk-3.0")) {
                cb_gtk.append (t, t);
            }
            cb_gtk.active_id = cur_gtk;
            cb_gtk.changed.connect (() => {
                if (cb_gtk.active_id != null) iface_settings.set_string ("gtk-theme", cb_gtk.active_id);
            });
            add_row (p, "GTK Application Theme", cb_gtk);

            var cb_icon = new Gtk.ComboBoxText ();
            string cur_ic = iface_settings.get_string ("icon-theme");
            foreach (var t in scan_dirs ({ "/usr/share/icons" }, "index.theme")) {
                cb_icon.append (t, t);
            }
            cb_icon.active_id = cur_ic;
            cb_icon.changed.connect (() => {
                if (cb_icon.active_id != null) iface_settings.set_string ("icon-theme", cb_icon.active_id);
            });
            add_row (p, "Icon Theme", cb_icon);

            var sc_txt = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 0.8, 1.5, 0.05);
            sc_txt.set_size_request (200, -1);
            sc_txt.set_value (iface_settings.get_double ("text-scaling-factor"));
            sc_txt.value_changed.connect (() => {
                iface_settings.set_double ("text-scaling-factor", sc_txt.get_value ());
            });
            add_row (p, "Text Scaling Factor", sc_txt);

            return p;
        }

        private Gtk.Widget build_desktop_files_page () {
            var p = make_page ("Desktop & Unity 7.8.1 System", "Control desktop icons, spacing, and native Unity 7.8.1 applications.");

            var sw_icons = new Gtk.Switch ();
            sw_icons.active = (tweak_map["show_desktop_icons"] != "false");
            sw_icons.notify["active"].connect (() => {
                tweak_map["show_desktop_icons"] = sw_icons.active ? "true" : "false";
                notify_wayland_reload ();
            });
            add_row (p, "Show Desktop Icons (Files, Home & Trash)", sw_icons);

            var sc_sp = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 0, 24, 2);
            sc_sp.set_size_request (200, -1);
            sc_sp.set_value (double.parse (tweak_map["desktop_icon_spacing"] ?? "4"));
            sc_sp.value_changed.connect (() => {
                tweak_map["desktop_icon_spacing"] = ((int) sc_sp.get_value ()).to_string ();
                notify_wayland_reload ();
            });
            add_row (p, "Desktop Icon Spacing (px)", sc_sp);

            p.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 6);

            bool wl_hosted = (Environment.get_variable ("UNITY_78_WAYLAND_HOSTED") == "1");
            string mode_str = wl_hosted ? "Wayland DRM/KMS + Hardware GLAMOR" : "Legacy X11";
            var st = new Gtk.Label (@"Active Display Stack: $mode_str   •   Unity 7.8.1");
            st.halign = Gtk.Align.START;
            p.pack_start (st, false, false, 4);

            var app_grid = new Gtk.Grid ();
            app_grid.column_spacing = 8;
            app_grid.row_spacing = 8;
            app_grid.column_homogeneous = true;

            var b1 = new Gtk.Button.with_label ("System Settings");
            b1.clicked.connect (() => { try { Process.spawn_command_line_async ("/opt/unity-7.8/bin/unity-control-center"); } catch (Error e) {} });
            app_grid.attach (b1, 0, 0, 1, 1);

            var b2 = new Gtk.Button.with_label ("Unity Files");
            b2.clicked.connect (() => { try { Process.spawn_command_line_async ("/opt/unity-7.8/bin/unity-files"); } catch (Error e) {} });
            app_grid.attach (b2, 1, 0, 1, 1);

            var b3 = new Gtk.Button.with_label ("Unity Notes");
            b3.clicked.connect (() => { try { Process.spawn_command_line_async ("/opt/unity-7.8/bin/unity-notes"); } catch (Error e) {} });
            app_grid.attach (b3, 0, 1, 1, 1);

            var b4 = new Gtk.Button.with_label ("Archive Manager");
            b4.clicked.connect (() => { try { Process.spawn_command_line_async ("/opt/unity-7.8/bin/unity-archiver"); } catch (Error e) {} });
            app_grid.attach (b4, 1, 1, 1, 1);

            p.pack_start (app_grid, false, false, 6);

            var b5 = new Gtk.Button.with_label ("Restart Unity Desktop Backend");
            b5.clicked.connect (() => {
                try { Process.spawn_command_line_async ("systemctl --user restart unity-78-desktop.service"); } catch (Error e) {}
            });
            p.pack_start (b5, false, false, 4);

            return p;
        }
    }

    public class TweakApp : Gtk.Application {
        private string? page = null;
        public TweakApp (string? p) {
            Object (application_id: "org.unity78.TweakTool", flags: ApplicationFlags.FLAGS_NONE);
            page = p;
        }
        protected override void activate () {
            var w = new TweakWindow (this, page);
            w.show_all ();
        }
    }

    public static int main (string[] args) {
        string? page = null;
        for (int i = 1; i < args.length; i++) {
            if (args[i] == "--page" && i + 1 < args.length) page = args[i + 1];
        }
        var app = new TweakApp (page);
        return app.run ({ args[0] });
    }
}
