/*
 * Tweak Tool — Classic 7.5-Era Icon-Grid Overview UI (System Settings Style)
 * Native GTK3 configuration suite with Global Menu / HUD integration:
 *   - Desktop Shell: Launcher, Panel, HUD & Search
 *   - Window Manager: Animations & Effects, Virtual Desktops, Touchpad Gestures
 *   - Appearance: GTK Theme (Ambiance default), Icons, Cursor Themes & Size, Fonts
 *   - System: Desktop Icons & Spacing, Mouse & Touchpad Scrolling
 */

using Gtk;
using Gdk;
using GLib;

namespace UnityTweak {

    public class TweakWindow : Gtk.ApplicationWindow {
        private Gtk.Stack stack;
        private Gtk.Button btn_overview;
        private Gtk.Label header_title;
        private Gtk.SearchEntry search_entry;
        private string cfg_dir;
        private string tweak_path;
        private string gestures_path;

        private GLib.Settings iface_settings;
        private GLib.Settings? wm_settings;
        private GLib.Settings? unity_settings;
        private GLib.Settings? launcher_settings;
        private GLib.Settings? dt_settings;
        private GLib.Settings? pwr_settings;
        private GLib.Settings? mouse_settings;
        private GLib.Settings? touchpad_settings;

        private HashTable<string, string> gesture_map = new HashTable<string, string> (str_hash, str_equal);
        private HashTable<string, string> tweak_map = new HashTable<string, string> (str_hash, str_equal);
        private HashTable<string, string> page_titles = new HashTable<string, string> (str_hash, str_equal);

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
            "Switch to Next Workspace",
            "Switch to Previous Workspace",
            "Workspace Grid / Expo (Super+S)",
            "Toggle Application Dash (Super)",
            "Toggle HUD Menu Search (Alt)",
            "Disabled"
        };

        public TweakWindow (Gtk.Application app, string? start_page = null) {
            Object (application: app, title: "Tweak Tool");
            set_default_size (780, 560);
            set_icon_name ("preferences-desktop");

            cfg_dir = GLib.Path.build_filename (Environment.get_user_config_dir (), "unity-7.8");
            DirUtils.create_with_parents (cfg_dir, 0755);
            tweak_path = GLib.Path.build_filename (cfg_dir, "tweak.json");
            gestures_path = GLib.Path.build_filename (cfg_dir, "gestures.json");

            iface_settings = new GLib.Settings ("org.gnome.desktop.interface");
            wm_settings = safe_settings ("org.gnome.desktop.wm.preferences");
            unity_settings = safe_settings ("com.canonical.Unity");
            launcher_settings = safe_settings ("com.canonical.Unity.Launcher");
            dt_settings = safe_settings ("com.canonical.indicator.datetime");
            pwr_settings = safe_settings ("com.canonical.indicator.power");
            mouse_settings = safe_settings ("org.gnome.desktop.peripherals.mouse");
            touchpad_settings = safe_settings ("org.gnome.desktop.peripherals.touchpad");

            load_defaults ();
            load_json_map (tweak_path, tweak_map);
            load_json_map (gestures_path, gesture_map);

            build_ui ();
            if (start_page != null && page_titles.contains (start_page)) {
                open_page (start_page);
            } else {
                open_page ("overview");
            }
        }

        private GLib.Settings? safe_settings (string schema_id) {
            var src = SettingsSchemaSource.get_default ();
            if (src != null && src.lookup (schema_id, true) != null) {
                return new GLib.Settings (schema_id);
            }
            return null;
        }

        private void load_defaults () {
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

        private void save_all () {
            save_json_map (tweak_path, tweak_map);
            save_json_map (gestures_path, gesture_map);
        }

        private void open_page (string id) {
            stack.set_visible_child_name (id);
            bool is_ov = (id == "overview");
            btn_overview.sensitive = !is_ov;
            header_title.set_markup (@"<b>$(page_titles[id] ?? "Overview")</b>");
            title = is_ov ? "Tweak Tool" : @"$(page_titles[id] ?? id) — Tweak Tool";
        }

        private void build_ui () {
            var css = new Gtk.CssProvider ();
            try {
                css.load_from_data ("""
                    .tweak-tile {
                        padding: 8px 6px;
                        border-radius: 6px;
                    }
                    .tweak-tile:hover {
                        background-color: rgba(233, 84, 32, 0.16);
                    }
                    .tweak-cat-header {
                        font-weight: bold;
                        font-size: 10.5pt;
                    }
                """);
                Gtk.StyleContext.add_provider_for_screen (
                    Gdk.Screen.get_default (), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION);
            } catch (Error e) {}

            var root = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);
            add (root);

            /* Classic Global Menu Bar (100% HUD-searchable via Alt!) */
            var mb = build_menubar ();
            root.pack_start (mb, false, false, 0);

            /* Classic 7.5 System Settings / Tweak Tool Top Navigation Bar */
            var nav = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 10);
            nav.margin_start = 10;
            nav.margin_end = 10;
            nav.margin_top = 6;
            nav.margin_bottom = 6;

            btn_overview = new Gtk.Button.with_label ("All Settings");
            btn_overview.set_image (new Gtk.Image.from_icon_name ("view-grid-symbolic", Gtk.IconSize.BUTTON));
            btn_overview.always_show_image = true;
            btn_overview.clicked.connect (() => open_page ("overview"));
            nav.pack_start (btn_overview, false, false, 0);

            header_title = new Gtk.Label (null);
            header_title.set_markup ("<b>Overview</b>");
            nav.pack_start (header_title, true, true, 0);

            search_entry = new Gtk.SearchEntry ();
            search_entry.placeholder_text = "Jump to section…";
            search_entry.set_size_request (190, -1);
            search_entry.activate.connect (() => {
                string q = search_entry.text.strip ().down ();
                if (q.length == 0) { open_page ("overview"); return; }
                page_titles.foreach ((id, lbl) => {
                    if (id != "overview" && (id.down ().contains (q) || lbl.down ().contains (q))) {
                        open_page (id);
                    }
                });
            });
            nav.pack_end (search_entry, false, false, 0);

            root.pack_start (nav, false, false, 0);
            root.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);

            stack = new Gtk.Stack ();
            stack.transition_type = Gtk.StackTransitionType.CROSSFADE;
            stack.transition_duration = 120;

            register_page ("overview", "Overview", build_overview_page ());
            register_page ("launcher", "Launcher", build_launcher_page ());
            register_page ("panel", "Panel & Global Menu", build_panel_page ());
            register_page ("desktops", "Workspaces", build_desktops_page ());
            register_page ("gestures", "Touchpad Gestures", build_gestures_page ());
            register_page ("animations", "Animations & Effects", build_animations_page ());
            register_page ("theme", "Theme", build_theme_page ());
            register_page ("icons", "Icons", build_icons_page ());
            register_page ("cursors", "Cursors", build_cursors_page ());
            register_page ("fonts", "Fonts", build_fonts_page ());
            register_page ("desktop", "Desktop Icons", build_desktop_icons_page ());
            register_page ("scrolling", "Scrolling & Input", build_scrolling_page ());

            root.pack_start (stack, true, true, 0);
        }

        private void register_page (string id, string title_txt, Gtk.Widget content) {
            page_titles[id] = title_txt;
            stack.add_named (wrap_scroll (content), id);
        }

        private delegate void Act ();

        private void add_mi (Gtk.Menu m, string label, owned Act cb) {
            var mi = new Gtk.MenuItem.with_mnemonic (label);
            mi.activate.connect (() => cb ());
            m.append (mi);
        }

        private Gtk.MenuBar build_menubar () {
            var mb = new Gtk.MenuBar ();

            var m_file = new Gtk.Menu ();
            var mi_file = new Gtk.MenuItem.with_mnemonic ("_File");
            mi_file.set_submenu (m_file);
            add_mi (m_file, "_Overview", () => open_page ("overview"));
            add_mi (m_file, "_Reset All Defaults", () => { load_defaults (); save_all (); });
            m_file.append (new Gtk.SeparatorMenuItem ());
            add_mi (m_file, "_Quit", () => close ());
            mb.append (mi_file);

            var m_go = new Gtk.Menu ();
            var mi_go = new Gtk.MenuItem.with_mnemonic ("_Sections");
            mi_go.set_submenu (m_go);
            add_mi (m_go, "_Launcher", () => open_page ("launcher"));
            add_mi (m_go, "_Panel & Global Menu", () => open_page ("panel"));
            add_mi (m_go, "_Workspaces", () => open_page ("desktops"));
            add_mi (m_go, "Touchpad _Gestures", () => open_page ("gestures"));
            add_mi (m_go, "_Animations & Effects", () => open_page ("animations"));
            m_go.append (new Gtk.SeparatorMenuItem ());
            add_mi (m_go, "_Theme", () => open_page ("theme"));
            add_mi (m_go, "_Icons", () => open_page ("icons"));
            add_mi (m_go, "_Cursors", () => open_page ("cursors"));
            add_mi (m_go, "_Fonts", () => open_page ("fonts"));
            m_go.append (new Gtk.SeparatorMenuItem ());
            add_mi (m_go, "_Desktop Icons", () => open_page ("desktop"));
            add_mi (m_go, "_Scrolling & Input", () => open_page ("scrolling"));
            mb.append (mi_go);

            var m_help = new Gtk.Menu ();
            var mi_help = new Gtk.MenuItem.with_mnemonic ("_Help");
            mi_help.set_submenu (m_help);
            add_mi (m_help, "_About Tweak Tool", () => {
                var dlg = new Gtk.AboutDialog ();
                dlg.transient_for = this;
                dlg.program_name = "Tweak Tool";
                dlg.version = "7.8.1";
                dlg.comments = "Classic icon-grid desktop configuration suite";
                dlg.logo_icon_name = "preferences-desktop";
                dlg.run ();
                dlg.destroy ();
            });
            mb.append (mi_help);

            return mb;
        }

        private Gtk.Widget wrap_scroll (Gtk.Widget child) {
            var sw = new Gtk.ScrolledWindow (null, null);
            sw.set_policy (Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC);
            sw.add (child);
            return sw;
        }

        private Gtk.Button make_icon_tile (string icon_name, string label_txt, string target_page) {
            var btn = new Gtk.Button ();
            btn.relief = Gtk.ReliefStyle.NONE;
            btn.get_style_context ().add_class ("tweak-tile");
            btn.set_size_request (120, 88);

            var box = new Gtk.Box (Gtk.Orientation.VERTICAL, 5);
            box.halign = Gtk.Align.CENTER;
            box.valign = Gtk.Align.CENTER;

            var img = new Gtk.Image.from_icon_name (icon_name, Gtk.IconSize.DIALOG);
            img.pixel_size = 42;
            box.pack_start (img, false, false, 0);

            var lbl = new Gtk.Label (label_txt);
            lbl.wrap = true;
            lbl.justify = Gtk.Justification.CENTER;
            lbl.max_width_chars = 14;
            box.pack_start (lbl, false, false, 0);

            btn.add (box);
            btn.clicked.connect (() => open_page (target_page));
            return btn;
        }

        private void add_category (Gtk.Box parent, string cat_title, Gtk.Button[] tiles) {
            var lbl = new Gtk.Label (cat_title);
            lbl.halign = Gtk.Align.START;
            lbl.get_style_context ().add_class ("tweak-cat-header");
            lbl.margin_top = 4;
            parent.pack_start (lbl, false, false, 0);

            var flow = new Gtk.FlowBox ();
            flow.selection_mode = Gtk.SelectionMode.NONE;
            flow.homogeneous = true;
            flow.max_children_per_line = 5;
            flow.min_children_per_line = 3;
            flow.column_spacing = 8;
            flow.row_spacing = 6;
            foreach (var t in tiles) flow.add (t);
            parent.pack_start (flow, false, false, 0);
            parent.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 4);
        }

        private Gtk.Widget build_overview_page () {
            var box = new Gtk.Box (Gtk.Orientation.VERTICAL, 6);
            box.margin = 16;

            add_category (box, "Desktop Shell", {
                make_icon_tile ("preferences-desktop-launch-feedback", "Launcher", "launcher"),
                make_icon_tile ("preferences-desktop-display", "Panel & Menu", "panel"),
                make_icon_tile ("user-desktop", "Desktop Icons", "desktop")
            });

            add_category (box, "Window Manager", {
                make_icon_tile ("preferences-system-windows", "Animations", "animations"),
                make_icon_tile ("preferences-desktop-workspaces", "Workspaces", "desktops"),
                make_icon_tile ("input-touchpad", "Gestures", "gestures")
            });

            add_category (box, "Appearance", {
                make_icon_tile ("preferences-desktop-theme", "Theme", "theme"),
                make_icon_tile ("preferences-desktop-icons", "Icons", "icons"),
                make_icon_tile ("input-mouse", "Cursors", "cursors"),
                make_icon_tile ("preferences-desktop-font", "Fonts", "fonts")
            });

            add_category (box, "System & Input", {
                make_icon_tile ("preferences-desktop-peripherals", "Scrolling", "scrolling")
            });

            return box;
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
            var p = make_page ("Launcher", "Adjust icon size, opacity, auto-hide, position, and Dash blur.");

            var sc_size = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 32, 64, 2);
            sc_size.set_size_request (200, -1);
            sc_size.set_value (double.parse (tweak_map["launcher_size"] ?? "48"));
            sc_size.value_changed.connect (() => {
                int v = (int) sc_size.get_value ();
                tweak_map["launcher_size"] = v.to_string ();
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/unityshell/icon-size", v.to_string ());
                save_all ();
            });
            add_row (p, "Launcher Icon Size (px)", sc_size);

            var sw_hide = new Gtk.Switch ();
            sw_hide.active = (tweak_map["launcher_autohide"] == "true");
            sw_hide.notify["active"].connect (() => {
                tweak_map["launcher_autohide"] = sw_hide.active ? "true" : "false";
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/unityshell/launcher-hide-mode", sw_hide.active ? "1" : "0");
                save_all ();
            });
            add_row (p, "Auto-hide Launcher", sw_hide);

            var sc_op = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 0.3, 1.0, 0.05);
            sc_op.set_size_request (200, -1);
            sc_op.set_value (double.parse (tweak_map["launcher_opacity"] ?? "0.85"));
            sc_op.value_changed.connect (() => {
                tweak_map["launcher_opacity"] = "%.2f".printf (sc_op.get_value ());
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/unityshell/launcher-opacity", "%.2f".printf (sc_op.get_value ()));
                save_all ();
            });
            add_row (p, "Launcher Opacity", sc_op);

            var cb_pos = new Gtk.ComboBoxText ();
            cb_pos.append ("Left", "Left (Classic)");
            cb_pos.append ("Bottom", "Bottom");
            cb_pos.active_id = tweak_map["launcher_position"] ?? "Left";
            cb_pos.changed.connect (() => {
                string pos = cb_pos.active_id ?? "Left";
                tweak_map["launcher_position"] = pos;
                if (launcher_settings != null) launcher_settings.set_string ("launcher-position", pos);
                save_all ();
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
            var p = make_page ("Panel & Global Menu", "Configure top panel opacity, HUD/Global Menus, clock, and battery readout.");

            var sc_pop = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 0.4, 1.0, 0.05);
            sc_pop.set_size_request (200, -1);
            sc_pop.set_value (double.parse (tweak_map["panel_opacity"] ?? "0.92"));
            sc_pop.value_changed.connect (() => {
                tweak_map["panel_opacity"] = "%.2f".printf (sc_pop.get_value ());
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/unityshell/panel-opacity", "%.2f".printf (sc_pop.get_value ()));
                save_all ();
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
            });
            add_row (p, "Show Seconds in Clock", sw_sec);

            var sw_date = new Gtk.Switch ();
            if (dt_settings != null) sw_date.active = dt_settings.get_boolean ("show-date");
            sw_date.notify["active"].connect (() => {
                if (dt_settings != null) dt_settings.set_boolean ("show-date", sw_date.active);
            });
            add_row (p, "Show Date in Clock", sw_date);

            var sw_bat = new Gtk.Switch ();
            if (pwr_settings != null) sw_bat.active = pwr_settings.get_boolean ("show-percentage");
            sw_bat.notify["active"].connect (() => {
                if (pwr_settings != null) pwr_settings.set_boolean ("show-percentage", sw_bat.active);
            });
            add_row (p, "Show Battery Percentage", sw_bat);
            return p;
        }

        private Gtk.Widget build_desktops_page () {
            var p = make_page ("Workspaces", "Configure virtual desktop grid dimensions and Expo overview (Super+S).");

            var sp_h = new Gtk.SpinButton.with_range (1, 4, 1);
            sp_h.value = double.parse (tweak_map["desktops_hsize"] ?? "2");
            sp_h.value_changed.connect (() => {
                int hs = sp_h.get_value_as_int ();
                tweak_map["desktops_hsize"] = hs.to_string ();
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/core/hsize", hs.to_string ());
                save_all ();
            });
            add_row (p, "Horizontal Workspaces", sp_h);

            var sp_v = new Gtk.SpinButton.with_range (1, 4, 1);
            sp_v.value = double.parse (tweak_map["desktops_vsize"] ?? "2");
            sp_v.value_changed.connect (() => {
                int vs = sp_v.get_value_as_int ();
                tweak_map["desktops_vsize"] = vs.to_string ();
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/core/vsize", vs.to_string ());
                save_all ();
            });
            add_row (p, "Vertical Workspaces", sp_v);
            return p;
        }

        private Gtk.ComboBoxText make_gesture_combo (string key) {
            var cb = new Gtk.ComboBoxText ();
            for (int i = 0; i < gesture_actions.length; i++) cb.append (gesture_actions[i], gesture_labels[i]);
            cb.active_id = gesture_map[key] ?? "none";
            cb.changed.connect (() => {
                gesture_map[key] = cb.active_id ?? "none";
                save_all ();
            });
            return cb;
        }

        private Gtk.Widget build_gestures_page () {
            var p = make_page ("Touchpad Gestures", "Customize smooth 3-finger and 4-finger multi-touch gestures (applied immediately).");

            var sw_en = new Gtk.Switch ();
            sw_en.active = (gesture_map["enabled"] != "false");
            sw_en.notify["active"].connect (() => {
                gesture_map["enabled"] = sw_en.active ? "true" : "false";
                save_all ();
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
            add_row (p, "Pinch In", make_gesture_combo ("pinch_in"));
            add_row (p, "Pinch Out", make_gesture_combo ("pinch_out"));
            return p;
        }

        private Gtk.Widget build_animations_page () {
            var p = make_page ("Animations & Effects", "Configure window open, close, minimize animations, and workspace transitions.");

            var sw_anim = new Gtk.Switch ();
            sw_anim.active = (tweak_map["animations_enabled"] != "false");
            sw_anim.notify["active"].connect (() => {
                tweak_map["animations_enabled"] = sw_anim.active ? "true" : "false";
                iface_settings.set_boolean ("enable-animations", sw_anim.active);
                save_all ();
            });
            add_row (p, "Enable Smooth Animations", sw_anim);

            var cb_style = new Gtk.ComboBoxText ();
            string[] styles = { "Glide", "Zoom", "Magic Lamp", "Fade", "Sidekick" };
            foreach (var s in styles) cb_style.append (s, s);
            cb_style.active_id = tweak_map["animation_style"] ?? "Glide";
            cb_style.changed.connect (() => {
                string s = cb_style.active_id ?? "Glide";
                tweak_map["animation_style"] = s;
                string eff = "animation:Glide 2";
                if (s == "Zoom") eff = "animation:Zoom";
                else if (s == "Magic Lamp") eff = "animation:Magic Lamp";
                else if (s == "Fade") eff = "animation:Fade";
                else if (s == "Sidekick") eff = "animation:Sidekick";
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/animation/open-effects", @"['$eff', 'animation:Fade', 'animation:Fade']");
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/animation/close-effects", @"['$eff', 'animation:Fade', 'animation:Fade']");
                save_all ();
            });
            add_row (p, "Window Animation Style", cb_style);

            var sc_dur = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 80, 400, 20);
            sc_dur.set_size_request (200, -1);
            sc_dur.set_value (double.parse (tweak_map["animation_duration_ms"] ?? "200"));
            sc_dur.value_changed.connect (() => {
                int ms = (int) sc_dur.get_value ();
                tweak_map["animation_duration_ms"] = ms.to_string ();
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/animation/open-durations", @"[$ms, 140, 120]");
                dconf_set ("/org/compiz/profiles/unity-7.8/plugins/animation/close-durations", @"[$ms, 120, 100]");
                save_all ();
            });
            add_row (p, "Animation Duration (ms)", sc_dur);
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
            var p = make_page ("Theme", "Choose application GTK theme and window decorations (Ambiance is the classic default).");

            var cb_gtk = new Gtk.ComboBoxText ();
            string cur_gtk = iface_settings.get_string ("gtk-theme");
            string home_themes = GLib.Path.build_filename (Environment.get_home_dir (), ".themes");
            foreach (var t in scan_dirs ({ "/usr/share/themes", "/opt/unity-7.8/share/themes", home_themes }, "gtk-3.0")) {
                cb_gtk.append (t, t == "Ambiance" ? "Ambiance (Default)" : t);
            }
            cb_gtk.active_id = cur_gtk;
            cb_gtk.changed.connect (() => {
                if (cb_gtk.active_id != null) {
                    iface_settings.set_string ("gtk-theme", cb_gtk.active_id);
                    if (wm_settings != null) wm_settings.set_string ("theme", cb_gtk.active_id);
                }
            });
            add_row (p, "GTK & Window Theme", cb_gtk);

            var btn_amb = new Gtk.Button.with_label ("Restore Classic Ambiance Theme");
            btn_amb.clicked.connect (() => {
                iface_settings.set_string ("gtk-theme", "Ambiance");
                if (wm_settings != null) wm_settings.set_string ("theme", "Ambiance");
                cb_gtk.active_id = "Ambiance";
            });
            p.pack_start (btn_amb, false, false, 6);
            return p;
        }

        private Gtk.Widget build_icons_page () {
            var p = make_page ("Icon Theme", "Select system icon pack (Humanity, Humanity-Dark, Adwaita, etc.).");

            var cb_icon = new Gtk.ComboBoxText ();
            string cur_ic = iface_settings.get_string ("icon-theme");
            string home_icons = GLib.Path.build_filename (Environment.get_home_dir (), ".icons");
            foreach (var t in scan_dirs ({ "/usr/share/icons", home_icons }, "index.theme")) {
                cb_icon.append (t, t);
            }
            cb_icon.active_id = cur_ic;
            cb_icon.changed.connect (() => {
                if (cb_icon.active_id != null) iface_settings.set_string ("icon-theme", cb_icon.active_id);
            });
            add_row (p, "System Icon Theme", cb_icon);
            return p;
        }

        private Gtk.Widget build_cursors_page () {
            var p = make_page ("Cursor Theme", "Choose mouse pointer cursor theme and pointer size.");

            var cb_cur = new Gtk.ComboBoxText ();
            string cur_theme = iface_settings.get_string ("cursor-theme");
            string home_icons = GLib.Path.build_filename (Environment.get_home_dir (), ".icons");
            foreach (var t in scan_dirs ({ "/usr/share/icons", home_icons }, "cursors")) {
                cb_cur.append (t, t);
            }
            cb_cur.active_id = cur_theme;
            cb_cur.changed.connect (() => {
                if (cb_cur.active_id != null) {
                    iface_settings.set_string ("cursor-theme", cb_cur.active_id);
                }
            });
            add_row (p, "Cursor Theme", cb_cur);

            var cb_sz = new Gtk.ComboBoxText ();
            cb_sz.append ("18", "Small (18 px)");
            cb_sz.append ("24", "Default (24 px)");
            cb_sz.append ("32", "Medium (32 px)");
            cb_sz.append ("48", "Large (48 px)");
            int cur_sz = iface_settings.get_int ("cursor-size");
            cb_sz.active_id = cur_sz.to_string ();
            if (cb_sz.active_id == null) cb_sz.active_id = "24";
            cb_sz.changed.connect (() => {
                if (cb_sz.active_id != null) {
                    iface_settings.set_int ("cursor-size", int.parse (cb_sz.active_id));
                }
            });
            add_row (p, "Cursor Size", cb_sz);
            return p;
        }

        private Gtk.Widget build_fonts_page () {
            var p = make_page ("Fonts", "Adjust interface, document, and monospace fonts and text scaling.");

            var fb_ui = new Gtk.FontButton.with_font (iface_settings.get_string ("font-name"));
            fb_ui.font_set.connect (() => iface_settings.set_string ("font-name", fb_ui.get_font ()));
            add_row (p, "Default Interface Font", fb_ui);

            var fb_doc = new Gtk.FontButton.with_font (iface_settings.get_string ("document-font-name"));
            fb_doc.font_set.connect (() => iface_settings.set_string ("document-font-name", fb_doc.get_font ()));
            add_row (p, "Document Font", fb_doc);

            var fb_mono = new Gtk.FontButton.with_font (iface_settings.get_string ("monospace-font-name"));
            fb_mono.font_set.connect (() => iface_settings.set_string ("monospace-font-name", fb_mono.get_font ()));
            add_row (p, "Monospace Font", fb_mono);

            var sc_txt = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 0.8, 1.5, 0.05);
            sc_txt.set_size_request (200, -1);
            sc_txt.set_value (iface_settings.get_double ("text-scaling-factor"));
            sc_txt.value_changed.connect (() => iface_settings.set_double ("text-scaling-factor", sc_txt.get_value ()));
            add_row (p, "Text Scaling Factor", sc_txt);
            return p;
        }

        private Gtk.Widget build_desktop_icons_page () {
            var p = make_page ("Desktop Icons", "Show or hide desktop icons, adjust icon spacing, or refresh the desktop.");

            var sw_icons = new Gtk.Switch ();
            sw_icons.active = (tweak_map["show_desktop_icons"] != "false");
            sw_icons.notify["active"].connect (() => {
                tweak_map["show_desktop_icons"] = sw_icons.active ? "true" : "false";
                save_all ();
            });
            add_row (p, "Show Desktop Icons (Files, Home & Trash)", sw_icons);

            var sc_sp = new Gtk.Scale.with_range (Gtk.Orientation.HORIZONTAL, 0, 24, 2);
            sc_sp.set_size_request (200, -1);
            sc_sp.set_value (double.parse (tweak_map["desktop_icon_spacing"] ?? "4"));
            sc_sp.value_changed.connect (() => {
                tweak_map["desktop_icon_spacing"] = ((int) sc_sp.get_value ()).to_string ();
                save_all ();
            });
            add_row (p, "Icon Grid Spacing (px)", sc_sp);

            var btn_r = new Gtk.Button.with_label ("Restart Desktop Backend");
            btn_r.clicked.connect (() => {
                try { Process.spawn_command_line_async ("systemctl --user restart unity-78-desktop.service"); } catch (Error e) {}
            });
            p.pack_start (btn_r, false, false, 6);
            return p;
        }

        private Gtk.Widget build_scrolling_page () {
            var p = make_page ("Scrolling & Input", "Control reverse/natural scrolling for mouse and touchpad live.");

            var sw_m = new Gtk.Switch ();
            if (mouse_settings != null) sw_m.active = mouse_settings.get_boolean ("natural-scroll");
            sw_m.notify["active"].connect (() => {
                if (mouse_settings != null) mouse_settings.set_boolean ("natural-scroll", sw_m.active);
            });
            add_row (p, "Mouse Reverse Scrolling (Natural Scroll)", sw_m);

            var sw_t = new Gtk.Switch ();
            if (touchpad_settings != null) sw_t.active = touchpad_settings.get_boolean ("natural-scroll");
            sw_t.notify["active"].connect (() => {
                if (touchpad_settings != null) touchpad_settings.set_boolean ("natural-scroll", sw_t.active);
            });
            add_row (p, "Touchpad Reverse Scrolling (Natural Scroll)", sw_t);

            var sw_tap = new Gtk.Switch ();
            if (touchpad_settings != null) sw_tap.active = touchpad_settings.get_boolean ("tap-to-click");
            sw_tap.notify["active"].connect (() => {
                if (touchpad_settings != null) touchpad_settings.set_boolean ("tap-to-click", sw_tap.active);
            });
            add_row (p, "Touchpad Tap to Click", sw_tap);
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
