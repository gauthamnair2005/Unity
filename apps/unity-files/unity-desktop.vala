/*
 * Unity 7.8 Desktop Backend — Native GTK3 + GIO + gtk-layer-shell
 *
 * Dual-display-server desktop surface:
 *  - X11 (Unity 7.8 X11): GDK_WINDOW_TYPE_HINT_DESKTOP, stick, keep_below
 *  - Wayland / Mir (Phase 2 ready): GTK_LAYER_SHELL_LAYER_BACKGROUND via libgtk-layer-shell
 *
 * Renders wallpaper from org.gnome.desktop.background, displays live ~/Desktop icons
 * plus Home & Trash, and provides the classic Unity 7 desktop context menu launching
 * Unity 7.8's own Control Center and Unity Files.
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
        IS_VIRTUAL,
        COUNT
    }

    public class DesktopWindow : Gtk.Window {
        private GLib.Settings bg_settings;
        private Gdk.Pixbuf? wallpaper_pixbuf = null;
        private Gdk.RGBA primary_color;

        private Gtk.IconView icon_view;
        private Gtk.ListStore store;
        private File desktop_dir;
        private FileMonitor? desktop_monitor = null;

        private bool using_layer_shell = false;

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

            string dpath = Environment.get_user_special_dir (UserDirectory.DESKTOP)
                ?? GLib.Path.build_filename (Environment.get_home_dir (), "Desktop");
            desktop_dir = File.new_for_path (dpath);

            configure_surface_backend ();
            build_ui ();
            load_wallpaper ();
            reload_desktop_icons ();
            setup_monitor ();

            draw.connect (on_draw_background);

            var screen = get_screen ();
            screen.size_changed.connect (() => update_geometry ());
            screen.monitors_changed.connect (() => update_geometry ());
        }

        private void configure_surface_backend () {
            if (GtkLayerShell.is_supported ()) {
                /* Native Wayland / Mir layer-shell background surface (zero Lomiri!) */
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
                /* Classic X11 Desktop Window */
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

        private void build_ui () {
            /* CSS for transparent IconView with crisp Unity 7 shadow text over any wallpaper */
            var css = new Gtk.CssProvider ();
            try {
                css.load_from_data ("""
                    window.unity-desktop-root,
                    scrolledwindow.unity-desktop-scroll,
                    scrolledwindow.unity-desktop-scroll viewport,
                    iconview.unity-desktop-icons {
                        background-color: transparent;
                        background-image: none;
                        border: none;
                    }
                    iconview.unity-desktop-icons {
                        color: #ffffff;
                        text-shadow: 0 1px 3px rgba(0, 0, 0, 0.92), 0 0 6px rgba(0, 0, 0, 0.65);
                        font-weight: 500;
                    }
                    iconview.unity-desktop-icons:selected {
                        background-color: rgba(233, 84, 32, 0.55);
                        border-radius: 6px;
                        color: #ffffff;
                    }
                """);
                Gtk.StyleContext.add_provider_for_screen (
                    Gdk.Screen.get_default (), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION);
            } catch (Error e) {}

            get_style_context ().add_class ("unity-desktop-root");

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
            icon_view.item_width = 92;
            icon_view.column_spacing = 12;
            icon_view.row_spacing = 12;
            /* Leave clear margins for Unity 7 Top Panel (28px) & Left Launcher (68px) */
            icon_view.margin_top = 36;
            icon_view.margin_start = 76;
            icon_view.margin_end = 16;
            icon_view.margin_bottom = 16;

            icon_view.item_activated.connect ((path) => activate_item (path));
            icon_view.button_press_event.connect (on_button_press);
            icon_view.key_press_event.connect (on_key_press);

            var sw = new Gtk.ScrolledWindow (null, null);
            sw.get_style_context ().add_class ("unity-desktop-scroll");
            sw.set_policy (Gtk.PolicyType.NEVER, Gtk.PolicyType.NEVER);
            sw.add (icon_view);
            add (sw);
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

        private Gdk.Pixbuf load_icon_named (string icon_name, int size = 48) {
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

        private Gdk.Pixbuf load_gicon (Icon? icon, int size = 48) {
            if (icon != null) {
                var theme = Gtk.IconTheme.get_default ();
                var info = theme.lookup_by_gicon (icon, size, Gtk.IconLookupFlags.FORCE_SIZE);
                if (info != null) {
                    try { return info.load_icon (); } catch (Error e) {}
                }
            }
            return load_icon_named ("text-x-generic", size);
        }

        private void setup_monitor () {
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
        }

        private void reload_desktop_icons () {
            store.clear ();

            /* Virtual Home & Trash icons */
            Gtk.TreeIter it;
            store.append (out it);
            store.set (it, DCol.ICON, load_icon_named ("user-home"), DCol.NAME, "Home",
                DCol.URI, File.new_for_path (Environment.get_home_dir ()).get_uri (),
                DCol.IS_DESKTOP_FILE, false, DCol.IS_VIRTUAL, true);

            store.append (out it);
            store.set (it, DCol.ICON, load_icon_named ("user-trash"), DCol.NAME, "Trash",
                DCol.URI, "trash:///", DCol.IS_DESKTOP_FILE, false, DCol.IS_VIRTUAL, true);

            /* Real ~/Desktop entries */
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

                    if (is_df && child.get_path () != null) {
                        var kf = new KeyFile ();
                        try {
                            kf.load_from_file (child.get_path (), KeyFileFlags.NONE);
                            if (kf.has_key ("Desktop Entry", "Name")) disp = kf.get_string ("Desktop Entry", "Name");
                            string iname = kf.has_key ("Desktop Entry", "Icon") ? kf.get_string ("Desktop Entry", "Icon") : "application-x-executable";
                            pix = load_icon_named (iname);
                        } catch (Error e) {
                            pix = load_gicon (info.get_icon ());
                        }
                    } else {
                        pix = load_gicon (info.get_icon ());
                    }

                    store.append (out it);
                    store.set (it, DCol.ICON, pix, DCol.NAME, disp, DCol.URI, child.get_uri (),
                        DCol.IS_DESKTOP_FILE, is_df, DCol.IS_VIRTUAL, false);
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
            try {
                var info = target.query_info ("standard::type", FileQueryInfoFlags.NONE, null);
                if (info.get_file_type () == FileType.DIRECTORY) {
                    spawn_cmd ({ "/opt/unity-7.8/bin/unity-files", target.get_path () ?? uri });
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
                    bool is_virt;
                    store.get (it, DCol.URI, out uri, DCol.IS_VIRTUAL, out is_virt);
                    if (!is_virt) {
                        try { File.new_for_uri (uri).trash (null); } catch (Error e) {}
                    }
                }
            }
            reload_desktop_icons ();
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
            bool is_df, is_virt;
            store.get (it, DCol.URI, out uri, DCol.IS_DESKTOP_FILE, out is_df, DCol.IS_VIRTUAL, out is_virt);

            var menu = new Gtk.Menu ();
            add_mi (menu, "_Open", () => open_uri (uri, is_df));
            if (!is_virt) {
                menu.append (new Gtk.SeparatorMenuItem ());
                add_mi (menu, "Move to _Trash", () => trash_selected ());
            }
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
                spawn_cmd ({ "gnome-terminal" }, desktop_dir.get_path ());
            });
            add_mi (menu, "Open _Files", () => {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-files", desktop_dir.get_path () });
            });
            add_mi (menu, "_Refresh Desktop", () => {
                load_wallpaper ();
                reload_desktop_icons ();
                queue_draw ();
            });
            menu.append (new Gtk.SeparatorMenuItem ());
            add_mi (menu, "Change Desktop _Background…", () => {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-control-center", "appearance" });
            });
            add_mi (menu, "_Display Settings…", () => {
                spawn_cmd ({ "/opt/unity-7.8/bin/unity-control-center", "display" });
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
        Gtk.main ();
        return 0;
    }
}
