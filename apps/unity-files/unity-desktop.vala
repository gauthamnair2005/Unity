/*
 * Unity 7.8.1 Desktop Backend — Native GTK3 + GIO + gtk-layer-shell
 *
 * Features:
 *  - Renders wallpaper from org.gnome.desktop.background (auto-resizes cleanly)
 *  - Tight, classic Ubuntu Unity 7 desktop icon grid (configurable spacing)
 *  - Home & Trash (Recycle Bin) aligned to the bottom-right corner like classic Ubuntu
 *  - Toggleable Desktop Icons (live-synced with ~/.config/unity-7.8/tweak.json & context menu)
 *  - Full desktop right-click menu even when desktop icons are disabled
 *  - Integrated with Unity Files, Unity Notes, Unity Archive Manager, and Control Center 7.8.1
 */

using Gtk;
using Gdk;
using GLib;
using Cairo;

namespace UnityDesktop {

    private enum DCol {
        ICON = 0,
        NAME,
        URI,
        IS_DESKTOP_FILE,
        IS_ARCHIVE,
        COUNT
    }

    public class DesktopWindow : Gtk.Window {
        private GLib.Settings bg_settings;
        private Gdk.Pixbuf? wallpaper_pixbuf = null;
        private Gdk.RGBA primary_color;

        private Gtk.Overlay overlay;
        private Gtk.ScrolledWindow sw;
        private Gtk.IconView icon_view;
        private Gtk.ListStore store;
        private Gtk.Box corner_box;
        private Gtk.EventBox home_tile;
        private Gtk.EventBox trash_tile;

        private File desktop_dir;
        private FileMonitor? desktop_monitor = null;
        private FileMonitor? cfg_monitor = null;
        private string cfg_path;

        private bool using_layer_shell = false;
        private bool show_icons = true;
        private int icon_spacing = 4;
        private int icon_px = 42;

        public DesktopWindow () {
            Object (type: Gtk.WindowType.TOPLEVEL, title: "Unity 7.8 Desktop");
            set_decorated (false);
            set_app_paintable (true);

            primary_color.parse ("#2c001e");
            bg_settings = new GLib.Settings ("org.gnome.desktop.background");
            bg_settings.changed.connect (() => {
                load_wallpaper ();
                queue_draw ();
            });

            string cfg_dir = GLib.Path.build_filename (Environment.get_user_config_dir (), "unity-7.8");
            DirUtils.create_with_parents (cfg_dir, 0755);
            cfg_path = GLib.Path.build_filename (cfg_dir, "tweak.json");

            string dpath = Environment.get_user_special_dir (UserDirectory.DESKTOP)
                ?? GLib.Path.build_filename (Environment.get_home_dir (), "Desktop");
            desktop_dir = File.new_for_path (dpath);

            load_tweak_prefs ();
            configure_surface_backend ();
            build_ui ();
            apply_icon_prefs ();
            load_wallpaper ();
            reload_desktop_icons ();
            setup_monitors ();

            draw.connect (on_draw_background);
            button_press_event.connect (on_window_button_press);

            var screen = get_screen ();
            screen.size_changed.connect (() => update_geometry ());
            screen.monitors_changed.connect (() => update_geometry ());
        }

        private void load_tweak_prefs () {
            show_icons = true;
            icon_spacing = 4;
            if (!FileUtils.test (cfg_path, FileTest.IS_REGULAR)) return;
            try {
                string txt;
                FileUtils.get_contents (cfg_path, out txt);
                if (txt.contains ("\"show_desktop_icons\"") && txt.contains ("\"false\"")) {
                    /* Precise line/key parse */
                    foreach (var line in txt.split ("\n")) {
                        if (line.contains ("\"show_desktop_icons\"")) {
                            show_icons = !line.contains ("\"false\"");
                        } else if (line.contains ("\"desktop_icon_spacing\"")) {
                            var parts = line.split (":");
                            if (parts.length >= 2) {
                                string v = parts[1].replace ("\"", "").replace (",", "").strip ();
                                int parsed = int.parse (v);
                                if (parsed >= 0 && parsed <= 32) icon_spacing = parsed;
                            }
                        }
                    }
                } else {
                    foreach (var line in txt.split ("\n")) {
                        if (line.contains ("\"show_desktop_icons\"")) {
                            show_icons = !line.contains ("\"false\"");
                        } else if (line.contains ("\"desktop_icon_spacing\"")) {
                            var parts = line.split (":");
                            if (parts.length >= 2) {
                                string v = parts[1].replace ("\"", "").replace (",", "").strip ();
                                int parsed = int.parse (v);
                                if (parsed >= 0 && parsed <= 32) icon_spacing = parsed;
                            }
                        }
                    }
                }
            } catch (Error e) {}
        }

        private void save_show_icons_pref (bool val) {
            show_icons = val;
            string s = val ? "true" : "false";
            string txt = "{}";
            if (FileUtils.test (cfg_path, FileTest.IS_REGULAR)) {
                try { FileUtils.get_contents (cfg_path, out txt); } catch (Error e) {}
            }
            if (txt.contains ("\"show_desktop_icons\"")) {
                var sb = new StringBuilder ();
                foreach (var line in txt.split ("\n")) {
                    if (line.contains ("\"show_desktop_icons\"")) {
                        bool has_comma = line.strip ().has_suffix (",");
                        sb.append (@"  \"show_desktop_icons\" : \"$s\"$(has_comma ? "," : "")\n");
                    } else {
                        sb.append (line);
                        sb.append ("\n");
                    }
                }
                txt = sb.str.strip ();
            } else {
                int idx = txt.last_index_of ("}");
                if (idx > 0) {
                    string before = txt.substring (0, idx).strip ();
                    string comma = (before.length > 1 && !before.has_suffix ("{") && !before.has_suffix (",")) ? "," : "";
                    txt = @"$before$comma\n  \"show_desktop_icons\" : \"$s\"\n}\n";
                } else {
                    txt = @"{\n  \"show_desktop_icons\" : \"$s\"\n}\n";
                }
            }
            try { FileUtils.set_contents (cfg_path, txt); } catch (Error e) {}
            apply_icon_prefs ();
        }

        private void configure_surface_backend () {
            if (GtkLayerShell.is_supported ()) {
                using_layer_shell = true;
                GtkLayerShell.init_for_window (this);
                GtkLayerShell.set_layer (this, GtkLayerShell.Layer.BACKGROUND);
                GtkLayerShell.set_exclusive_zone (this, -1);
                GtkLayerShell.set_keyboard_mode (this, GtkLayerShell.KeyboardMode.ON_DEMAND);
                GtkLayerShell.set_anchor (this, GtkLayerShell.Edge.TOP, true);
                GtkLayerShell.set_anchor (this, GtkLayerShell.Edge.BOTTOM, true);
                GtkLayerShell.set_anchor (this, GtkLayerShell.Edge.LEFT, true);
                GtkLayerShell.set_anchor (this, GtkLayerShell.Edge.RIGHT, true);
                GtkLayerShell.set_namespace (this, "unity-78-desktop");
            } else {
                using_layer_shell = false;
                set_type_hint (Gdk.WindowTypeHint.DESKTOP);
                set_skip_taskbar_hint (true);
                set_skip_pager_hint (true);
                stick ();
                set_keep_below (true);
                update_geometry ();
            }
        }

        private void update_geometry () {
            if (using_layer_shell) {
                load_wallpaper ();
                queue_draw ();
                return;
            }
            var display = Gdk.Display.get_default ();
            if (display == null) return;
            var mon = display.get_primary_monitor () ?? display.get_monitor (0);
            if (mon == null) return;
            var geo = mon.get_geometry ();
            move (geo.x, geo.y);
            resize (geo.width, geo.height);
            set_default_size (geo.width, geo.height);
            load_wallpaper ();
            queue_draw ();
        }

        private Gtk.EventBox make_corner_tile (string icon_name, string label_text, string uri, bool is_trash) {
            var eb = new Gtk.EventBox ();
            eb.set_visible_window (false);
            eb.get_style_context ().add_class ("unity-corner-tile");

            var box = new Gtk.Box (Gtk.Orientation.VERTICAL, 2);
            box.set_size_request (72, -1);
            box.halign = Gtk.Align.CENTER;

            var img = new Gtk.Image.from_pixbuf (load_icon_named (icon_name, icon_px));
            box.pack_start (img, false, false, 0);

            var lbl = new Gtk.Label (label_text);
            lbl.get_style_context ().add_class ("unity-corner-label");
            lbl.set_ellipsize (Pango.EllipsizeMode.END);
            lbl.set_max_width_chars (12);
            box.pack_start (lbl, false, false, 0);

            eb.add (box);
            eb.add_events (Gdk.EventMask.BUTTON_PRESS_MASK | Gdk.EventMask.ENTER_NOTIFY_MASK | Gdk.EventMask.LEAVE_NOTIFY_MASK);

            eb.enter_notify_event.connect (() => {
                eb.get_style_context ().add_class ("unity-corner-hover");
                return false;
            });
            eb.leave_notify_event.connect (() => {
                eb.get_style_context ().remove_class ("unity-corner-hover");
                return false;
            });

            eb.button_press_event.connect ((ev) => {
                icon_view.unselect_all ();
                if (ev.button == 1 && ev.type == Gdk.EventType.DOUBLE_BUTTON_PRESS) {
                    open_uri (uri, false);
                    return true;
                }
                if (ev.button == 3) {
                    var menu = new Gtk.Menu ();
                    add_mi (menu, is_trash ? "_Open Trash" : "_Open Home", () => open_uri (uri, false));
                    if (is_trash) {
                        menu.append (new Gtk.SeparatorMenuItem ());
                        add_mi (menu, "_Empty Trash", () => empty_trash ());
                    }
                    menu.show_all ();
                    menu.popup_at_pointer (ev);
                    return true;
                }
                return true;
            });
            return eb;
        }

        private void empty_trash () {
            var dlg = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, Gtk.MessageType.WARNING,
                Gtk.ButtonsType.NONE, "Empty all items from Trash?");
            dlg.format_secondary_text ("All items in the Trash will be permanently deleted.");
            dlg.add_button ("Cancel", Gtk.ResponseType.CANCEL);
            dlg.add_button ("Empty Trash", Gtk.ResponseType.ACCEPT);
            if (dlg.run () == Gtk.ResponseType.ACCEPT) {
                try {
                    var trash = File.new_for_uri ("trash:///");
                    var en = trash.enumerate_children ("standard::name", FileQueryInfoFlags.NONE, null);
                    FileInfo? info;
                    while ((info = en.next_file (null)) != null) {
                        try { trash.get_child (info.get_name ()).delete (null); } catch (Error e) {}
                    }
                } catch (Error e) {}
            }
            dlg.destroy ();
        }

        private Gtk.CssProvider? mua_css = null;
        private FileMonitor? mua_css_mon = null;

        private string resolve_mua_stylesheet () {
            string? env_p = Environment.get_variable ("MUA_STYLESHEET");
            if (env_p != null && env_p.strip () != "" && FileUtils.test (env_p, FileTest.IS_REGULAR)) {
                return env_p;
            }
            string[] cands = { "/opt/unity-7.8/share/mua/mua.css", "/usr/share/mua/mua.css" };
            foreach (var c in cands) {
                if (FileUtils.test (c, FileTest.IS_REGULAR)) return c;
            }
            return "/opt/unity-7.8/share/mua/mua.css";
        }

        private void reload_mua_stylesheet () {
            if (mua_css == null) return;
            string p = resolve_mua_stylesheet ();
            try {
                if (FileUtils.test (p, FileTest.IS_REGULAR)) {
                    mua_css.load_from_path (p);
                }
            } catch (Error e) {}
        }

        private void build_ui () {
            mua_css = new Gtk.CssProvider ();
            Gtk.StyleContext.add_provider_for_screen (
                Gdk.Screen.get_default (), mua_css, Gtk.STYLE_PROVIDER_PRIORITY_USER);
            reload_mua_stylesheet ();
            try {
                string sheet_path = resolve_mua_stylesheet ();
                string dir_path = GLib.Path.get_dirname (sheet_path);
                string base_name = GLib.Path.get_basename (sheet_path);
                if (FileUtils.test (dir_path, FileTest.IS_DIR)) {
                    mua_css_mon = File.new_for_path (dir_path).monitor_directory (FileMonitorFlags.WATCH_MOVES, null);
                    mua_css_mon.changed.connect ((f, other, ev) => {
                        if ((f != null && f.get_basename () == base_name) ||
                            (other != null && other.get_basename () == base_name)) {
                            Timeout.add (60, () => { reload_mua_stylesheet (); return false; });
                        }
                    });
                }
            } catch (Error e) {}

            get_style_context ().add_class ("unity-desktop-root");
            add_events (Gdk.EventMask.BUTTON_PRESS_MASK);

            store = new Gtk.ListStore (
                DCol.COUNT,
                typeof (Gdk.Pixbuf),
                typeof (string),
                typeof (string),
                typeof (bool),
                typeof (bool)
            );

            icon_view = new Gtk.IconView.with_model (store);
            icon_view.get_style_context ().add_class ("unity-desktop-icons");
            icon_view.pixbuf_column = DCol.ICON;
            icon_view.text_column = DCol.NAME;
            icon_view.selection_mode = Gtk.SelectionMode.MULTIPLE;
            icon_view.item_width = 74;
            icon_view.item_padding = 2;
            icon_view.column_spacing = icon_spacing;
            icon_view.row_spacing = icon_spacing;
            /* Clear margins for Unity 7 Top Panel (24px) & Left Launcher (64px) */
            icon_view.margin_top = 32;
            icon_view.margin_start = 74;
            icon_view.margin_end = 104;
            icon_view.margin_bottom = 14;

            icon_view.item_activated.connect ((path) => activate_item (path));
            icon_view.button_press_event.connect (on_button_press);
            icon_view.key_press_event.connect (on_key_press);

            sw = new Gtk.ScrolledWindow (null, null);
            sw.get_style_context ().add_class ("unity-desktop-scroll");
            sw.set_policy (Gtk.PolicyType.NEVER, Gtk.PolicyType.NEVER);
            sw.add (icon_view);

            overlay = new Gtk.Overlay ();
            overlay.add (sw);

            /* Classic Ubuntu bottom-right corner: Home folder above Trash (Recycle Bin) */
            corner_box = new Gtk.Box (Gtk.Orientation.VERTICAL, 6);
            corner_box.halign = Gtk.Align.END;
            corner_box.valign = Gtk.Align.END;
            corner_box.margin_end = 16;
            corner_box.margin_bottom = 16;

            home_tile = make_corner_tile ("user-home", "Home",
                File.new_for_path (Environment.get_home_dir ()).get_uri (), false);
            trash_tile = make_corner_tile ("user-trash", "Trash", "trash:///", true);
            corner_box.pack_start (home_tile, false, false, 0);
            corner_box.pack_start (trash_tile, false, false, 0);

            overlay.add_overlay (corner_box);
            add (overlay);
        }

        public void apply_icon_prefs () {
            icon_view.column_spacing = icon_spacing;
            icon_view.row_spacing = icon_spacing;
            icon_view.set_visible (show_icons);
            corner_box.set_visible (show_icons);
            queue_draw ();
        }

        private void load_wallpaper () {
            string pcol = bg_settings.get_string ("primary-color");
            if (pcol != null && pcol.length > 0) primary_color.parse (pcol);

            string uri = bg_settings.get_string ("picture-uri") ?? "";
            if (uri.length == 0) {
                wallpaper_pixbuf = null;
                return;
            }
            string path = uri;
            if (uri.has_prefix ("file://")) {
                try {
                    path = Filename.from_uri (uri);
                } catch (Error e) {
                    path = uri.substring (7);
                }
            }
            if (!FileUtils.test (path, FileTest.IS_REGULAR)) {
                wallpaper_pixbuf = null;
                return;
            }
            try {
                wallpaper_pixbuf = new Gdk.Pixbuf.from_file (path);
            } catch (Error e) {
                wallpaper_pixbuf = null;
            }
        }

        private bool on_draw_background (Cairo.Context cr) {
            int w = get_allocated_width ();
            int h = get_allocated_height ();

            cr.set_source_rgb (primary_color.red, primary_color.green, primary_color.blue);
            cr.paint ();

            if (wallpaper_pixbuf != null && w > 0 && h > 0) {
                int pw = wallpaper_pixbuf.get_width ();
                int ph = wallpaper_pixbuf.get_height ();
                if (pw > 0 && ph > 0) {
                    string opts = bg_settings.get_string ("picture-options") ?? "zoom";
                    if (opts != "none") {
                        double sx = (double) w / (double) pw;
                        double sy = (double) h / (double) ph;
                        double scale = (opts == "scaled") ? double.min (sx, sy) : double.max (sx, sy);
                        if (opts == "stretched") {
                            cr.save ();
                            cr.scale (sx, sy);
                            Gdk.cairo_set_source_pixbuf (cr, wallpaper_pixbuf, 0, 0);
                            cr.paint ();
                            cr.restore ();
                        } else {
                            double dw = pw * scale;
                            double dh = ph * scale;
                            double ox = (w - dw) / 2.0;
                            double oy = (h - dh) / 2.0;
                            cr.save ();
                            cr.translate (ox, oy);
                            cr.scale (scale, scale);
                            Gdk.cairo_set_source_pixbuf (cr, wallpaper_pixbuf, 0, 0);
                            cr.paint ();
                            cr.restore ();
                        }
                    }
                }
            }
            return false;
        }

        private Gdk.Pixbuf load_icon_named (string icon_name, int size = 42) {
            var theme = Gtk.IconTheme.get_default ();
            if (icon_name.has_prefix ("/") && FileUtils.test (icon_name, FileTest.IS_REGULAR)) {
                try {
                    return new Gdk.Pixbuf.from_file_at_scale (icon_name, size, size, true);
                } catch (Error e) {}
            }
            try {
                return theme.load_icon (icon_name, size, Gtk.IconLookupFlags.FORCE_SIZE);
            } catch (Error e) {
                try {
                    return theme.load_icon ("application-x-executable", size, Gtk.IconLookupFlags.FORCE_SIZE);
                } catch (Error e2) {
                    return new Gdk.Pixbuf (Gdk.Colorspace.RGB, true, 8, size, size);
                }
            }
        }

        private Gdk.Pixbuf load_gicon (Icon? icon, int size = 42) {
            if (icon != null) {
                var theme = Gtk.IconTheme.get_default ();
                var info = theme.lookup_by_gicon (icon, size, Gtk.IconLookupFlags.FORCE_SIZE);
                if (info != null) {
                    try { return info.load_icon (); } catch (Error e) {}
                }
            }
            return load_icon_named ("text-x-generic", size);
        }

        private bool is_archive_name (string name) {
            string low = name.down ();
            return low.has_suffix (".zip") || low.has_suffix (".tar") ||
                   low.has_suffix (".tar.gz") || low.has_suffix (".tgz") ||
                   low.has_suffix (".tar.bz2") || low.has_suffix (".tar.xz") ||
                   low.has_suffix (".tar.zst") || low.has_suffix (".7z") || low.has_suffix (".rar");
        }

        private void setup_monitors () {
            if (!desktop_dir.query_exists ()) {
                try { desktop_dir.make_directory_with_parents (null); } catch (Error e) {}
            }
            try {
                desktop_monitor = desktop_dir.monitor_directory (FileMonitorFlags.NONE, null);
                desktop_monitor.changed.connect ((f, other, ev) => {
                    if (ev == FileMonitorEvent.CREATED || ev == FileMonitorEvent.DELETED ||
                        ev == FileMonitorEvent.MOVED_IN || ev == FileMonitorEvent.MOVED_OUT ||
                        ev == FileMonitorEvent.RENAMED || ev == FileMonitorEvent.CHANGES_DONE_HINT) {
                        reload_desktop_icons ();
                    }
                });
            } catch (Error e) {}

            try {
                var cfg_dir_f = File.new_for_path (GLib.Path.get_dirname (cfg_path));
                cfg_monitor = cfg_dir_f.monitor_directory (FileMonitorFlags.NONE, null);
                cfg_monitor.changed.connect ((f, other, ev) => {
                    if (f.get_path () == cfg_path &&
                        (ev == FileMonitorEvent.CHANGED || ev == FileMonitorEvent.CREATED ||
                         ev == FileMonitorEvent.CHANGES_DONE_HINT)) {
                        load_tweak_prefs ();
                        apply_icon_prefs ();
                    }
                });
            } catch (Error e) {}
        }

        private void reload_desktop_icons () {
            store.clear ();
            const string ATTRS = "standard::name,standard::display-name,standard::type,standard::icon,standard::content-type";
            try {
                var en = desktop_dir.enumerate_children (ATTRS, FileQueryInfoFlags.NONE, null);
                FileInfo? info;
                while ((info = en.next_file (null)) != null) {
                    string name = info.get_name ();
                    if (name.has_prefix (".")) continue;
                    var child = desktop_dir.get_child (name);
                    string disp = info.get_display_name ();
                    Gdk.Pixbuf pix;
                    bool is_df = name.has_suffix (".desktop");
                    bool is_arch = is_archive_name (name);

                    if (is_df && child.get_path () != null) {
                        var kf = new KeyFile ();
                        try {
                            kf.load_from_file (child.get_path (), KeyFileFlags.NONE);
                            if (kf.has_key ("Desktop Entry", "Name")) disp = kf.get_string ("Desktop Entry", "Name");
                            string iname = kf.has_key ("Desktop Entry", "Icon") ? kf.get_string ("Desktop Entry", "Icon") : "application-x-executable";
                            pix = load_icon_named (iname, icon_px);
                        } catch (Error e) {
                            pix = load_gicon (info.get_icon (), icon_px);
                        }
                    } else {
                        pix = load_gicon (info.get_icon (), icon_px);
                    }

                    Gtk.TreeIter it;
                    store.append (out it);
                    store.set (it, DCol.ICON, pix, DCol.NAME, disp, DCol.URI, child.get_uri (),
                        DCol.IS_DESKTOP_FILE, is_df, DCol.IS_ARCHIVE, is_arch);
                }
            } catch (Error e) {}
        }

        private void spawn_cmd (string[] argv, string? cwd = null) {
            try {
                Process.spawn_async (cwd ?? Environment.get_home_dir (), argv, Environ.get (), SpawnFlags.SEARCH_PATH, null, null);
            } catch (Error e) {}
        }

        private void open_uri (string uri, bool is_df) {
            if (is_df) {
                var f = File.new_for_uri (uri);
                if (f.get_path () != null) {
                    var app = new DesktopAppInfo.from_filename (f.get_path ());
                    if (app != null) {
                        try { app.launch (null, null); return; } catch (Error e) {}
                    }
                }
            }
            var target = File.new_for_uri (uri);
            if (uri.has_prefix ("trash://")) {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-files", uri });
                return;
            }
            string? fpath = target.get_path ();
            if (fpath != null && is_archive_name (fpath)) {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-archiver", fpath });
                return;
            }
            try {
                var info = target.query_info ("standard::type,standard::content-type", FileQueryInfoFlags.NONE, null);
                if (info.get_file_type () == FileType.DIRECTORY) {
                    spawn_cmd ({ "/opt/unity-7.8/bin/unity-files", fpath ?? uri });
                    return;
                }
                string ctype = info.get_content_type () ?? "";
                if (fpath != null && ctype.has_prefix ("text/")) {
                    spawn_cmd ({ "/opt/unity-7.8/bin/unity-notes", fpath });
                    return;
                }
            } catch (Error e) {}
            try {
                AppInfo.launch_default_for_uri (uri, null);
            } catch (Error e) {}
        }

        private void activate_item (Gtk.TreePath path) {
            Gtk.TreeIter it;
            if (!store.get_iter (out it, path)) return;
            string uri;
            bool is_df;
            store.get (it, DCol.URI, out uri, DCol.IS_DESKTOP_FILE, out is_df);
            open_uri (uri, is_df);
        }

        private bool on_key_press (Gdk.EventKey ev) {
            if (ev.keyval == Gdk.Key.Delete) {
                trash_selected ();
                return true;
            }
            if (ev.keyval == Gdk.Key.F5) {
                load_tweak_prefs ();
                apply_icon_prefs ();
                reload_desktop_icons ();
                return true;
            }
            return false;
        }

        private void trash_selected () {
            foreach (var p in icon_view.get_selected_items ()) {
                Gtk.TreeIter it;
                if (store.get_iter (out it, p)) {
                    string uri;
                    store.get (it, DCol.URI, out uri);
                    try { File.new_for_uri (uri).trash (null); } catch (Error e) {}
                }
            }
            reload_desktop_icons ();
        }

        private bool on_window_button_press (Gdk.EventButton ev) {
            if (ev.button == 3 && !show_icons) {
                popup_desktop_menu (ev);
                return true;
            }
            return false;
        }

        private bool on_button_press (Gdk.EventButton ev) {
            if (ev.button == 3) {
                var path = icon_view.get_path_at_pos ((int) ev.x, (int) ev.y);
                if (path != null) {
                    if (!icon_view.path_is_selected (path)) {
                        icon_view.unselect_all ();
                        icon_view.select_path (path);
                    }
                    popup_item_menu (ev, path);
                } else {
                    icon_view.unselect_all ();
                    popup_desktop_menu (ev);
                }
                return true;
            }
            return false;
        }

        private delegate void Act ();

        private void add_mi (Gtk.Menu m, string label, owned Act cb) {
            var mi = new Gtk.MenuItem.with_mnemonic (label);
            mi.activate.connect (() => cb ());
            m.append (mi);
        }

        private void popup_item_menu (Gdk.EventButton ev, Gtk.TreePath path) {
            Gtk.TreeIter it;
            if (!store.get_iter (out it, path)) return;
            string uri;
            bool is_df, is_arch;
            store.get (it, DCol.URI, out uri, DCol.IS_DESKTOP_FILE, out is_df, DCol.IS_ARCHIVE, out is_arch);
            string? fpath = File.new_for_uri (uri).get_path ();

            var menu = new Gtk.Menu ();
            add_mi (menu, "_Open", () => open_uri (uri, is_df));
            if (fpath != null) {
                add_mi (menu, "Open with _Text Editor", () => {
                    spawn_cmd ({ "/opt/unity-7.8/bin/unity-notes", fpath });
                });
                if (is_arch) {
                    add_mi (menu, "_Extract Here", () => {
                        spawn_cmd ({ "/opt/unity-7.8/bin/unity-archiver", "--extract-here", fpath });
                    });
                } else {
                    add_mi (menu, "_Compress…", () => {
                        spawn_cmd ({ "/opt/unity-7.8/bin/unity-archiver", "--compress", fpath });
                    });
                }
            }
            menu.append (new Gtk.SeparatorMenuItem ());
            add_mi (menu, "Move to _Trash", () => trash_selected ());
            menu.show_all ();
            menu.popup_at_pointer (ev);
        }

        private void popup_desktop_menu (Gdk.EventButton ev) {
            var menu = new Gtk.Menu ();
            add_mi (menu, "New _Folder", () => {
                string base_p = GLib.Path.build_filename (desktop_dir.get_path (), "Untitled Folder");
                int idx = 1;
                string cand = base_p;
                while (FileUtils.test (cand, FileTest.EXISTS)) {
                    idx++;
                    cand = @"$base_p $idx";
                }
                try { File.new_for_path (cand).make_directory (null); } catch (Error e) {}
                reload_desktop_icons ();
            });
            add_mi (menu, "New _Document", () => {
                string base_p = GLib.Path.build_filename (desktop_dir.get_path (), "Untitled Document.txt");
                int idx = 1;
                string cand = base_p;
                while (FileUtils.test (cand, FileTest.EXISTS)) {
                    idx++;
                    cand = GLib.Path.build_filename (desktop_dir.get_path (), @"Untitled Document $idx.txt");
                }
                try {
                    var s = File.new_for_path (cand).create (FileCreateFlags.NONE, null);
                    s.close (null);
                } catch (Error e) {}
                reload_desktop_icons ();
            });
            menu.append (new Gtk.SeparatorMenuItem ());
            add_mi (menu, "Open in _Terminal", () => {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-terminal", "--working-directory", desktop_dir.get_path () }, desktop_dir.get_path ());
            });
            add_mi (menu, "Open _Files", () => {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-files", desktop_dir.get_path () });
            });
            add_mi (menu, "_Refresh Desktop", () => {
                load_tweak_prefs ();
                apply_icon_prefs ();
                load_wallpaper ();
                reload_desktop_icons ();
                queue_draw ();
            });
            menu.append (new Gtk.SeparatorMenuItem ());
            var show_mi = new Gtk.CheckMenuItem.with_mnemonic ("Show Desktop _Icons");
            show_mi.active = show_icons;
            show_mi.toggled.connect (() => {
                save_show_icons_pref (show_mi.active);
            });
            menu.append (show_mi);
            menu.append (new Gtk.SeparatorMenuItem ());
            add_mi (menu, "Change Desktop _Background…", () => {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-control-center", "appearance" });
            });
            add_mi (menu, "_Tweak Tool…", () => {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-tweak-tool" });
            });
            add_mi (menu, "_System Settings…", () => {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-control-center" });
            });
            menu.show_all ();
            menu.popup_at_pointer (ev);
        }
    }

    public static int main (string[] args) {
        Gtk.init (ref args);
        var win = new DesktopWindow ();
        win.destroy.connect (Gtk.main_quit);
        win.show_all ();
        /* Re-apply show_icons after show_all() so disabled icons stay hidden */
        win.apply_icon_prefs ();
        Gtk.main ();
        return 0;
    }
}
