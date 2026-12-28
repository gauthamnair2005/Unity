/*
 * Generic Native File Picker & Save Dialog (Files-style)
 * Shared Open / Save / Folder Chooser with Places + Online Account Cloud Drives sidebar,
 * Breadcrumb navigation, Search filter, Show Hidden toggle, New Folder, and Overwrite check.
 *
 * Usage:
 *   unity-file-dialog --open [--multiple] [--title "..."] [--dir "..."]
 *   unity-file-dialog --save [--title "..."] [--dir "..."] [--filename "Untitled.txt"]
 *   unity-file-dialog --folder [--title "..."] [--dir "..."]
 * Prints selected path(s) to stdout (exit 0 on accept, 1 on cancel).
 */

using Gtk;
using Gdk;
using GLib;

namespace GenericFileDialog {

    private enum FCol {
        ICON = 0,
        NAME,
        PATH,
        SIZE_STR,
        IS_DIR,
        COUNT
    }

    public class PickerDialog : Gtk.Window {
        private string mode;
        private bool allow_multiple;
        private File current_dir;
        private bool show_hidden = false;
        private string query = "";
        public string[] result_paths = {};
        public bool accepted = false;

        private Gtk.ListStore store;
        private Gtk.TreeModelFilter filter;
        private Gtk.TreeView tree;
        private Gtk.Box breadcrumb_box;
        private Gtk.Entry filename_entry;
        private Gtk.SearchEntry search_entry;
        private Gtk.ListBox cloud_list;

        public PickerDialog (string m, bool mult, string title_txt, string start_dir, string default_fn) {
            Object (type: Gtk.WindowType.TOPLEVEL, title: title_txt);
            mode = m;
            allow_multiple = mult;
            set_default_size (820, 520);
            set_icon_name ("system-file-manager");
            set_type_hint (Gdk.WindowTypeHint.DIALOG);

            current_dir = File.new_for_path (start_dir);
            if (!current_dir.query_exists ()) current_dir = File.new_for_path (Environment.get_home_dir ());

            build_ui (default_fn);
            navigate_to (current_dir);
        }

        private void build_ui (string default_fn) {
            var root = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);
            add (root);

            /* Top Toolbar: Up, Breadcrumbs, New Folder, Hidden, Search */
            var top = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 6);
            top.margin = 8;

            var btn_up = new Gtk.Button.from_icon_name ("go-up-symbolic", Gtk.IconSize.BUTTON);
            btn_up.tooltip_text = "Parent Folder";
            btn_up.clicked.connect (() => {
                var p = current_dir.get_parent ();
                if (p != null) navigate_to (p);
            });
            top.pack_start (btn_up, false, false, 0);

            breadcrumb_box = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 2);
            top.pack_start (breadcrumb_box, true, true, 0);

            if (mode == "save" || mode == "folder") {
                var btn_nf = new Gtk.Button.from_icon_name ("folder-new-symbolic", Gtk.IconSize.BUTTON);
                btn_nf.tooltip_text = "New Folder";
                btn_nf.clicked.connect (() => create_new_folder ());
                top.pack_end (btn_nf, false, false, 0);
            }

            var btn_hid = new Gtk.ToggleButton ();
            btn_hid.set_image (new Gtk.Image.from_icon_name ("view-reveal-symbolic", Gtk.IconSize.BUTTON));
            btn_hid.tooltip_text = "Show Hidden Files (Ctrl+H)";
            btn_hid.toggled.connect (() => {
                show_hidden = btn_hid.active;
                filter.refilter ();
            });
            top.pack_end (btn_hid, false, false, 0);

            search_entry = new Gtk.SearchEntry ();
            search_entry.placeholder_text = "Filter…";
            search_entry.set_size_request (160, -1);
            search_entry.search_changed.connect (() => {
                query = search_entry.text.strip ().down ();
                filter.refilter ();
            });
            top.pack_end (search_entry, false, false, 0);

            root.pack_start (top, false, false, 0);
            root.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);

            /* Main Paned: Places + Cloud Drives | File List */
            var paned = new Gtk.Paned (Gtk.Orientation.HORIZONTAL);
            paned.position = 200;
            root.pack_start (paned, true, true, 0);

            var sb = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);
            var places = new Gtk.PlacesSidebar ();
            places.show_desktop = true;
            places.show_trash = false;
            places.open_location.connect ((loc, flags) => navigate_to (loc));
            sb.pack_start (places, true, true, 0);

            /* Cloud & Account Drives synced from System Settings */
            string acc_path = GLib.Path.build_filename (Environment.get_user_config_dir (), "unity-7.8", "online-accounts.ini");
            if (FileUtils.test (acc_path, FileTest.IS_REGULAR)) {
                sb.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);
                var clbl = new Gtk.Label (null);
                clbl.set_markup ("<span size='small' weight='bold'>Account Drives</span>");
                clbl.halign = Gtk.Align.START;
                clbl.margin = 6;
                sb.pack_start (clbl, false, false, 0);
                cloud_list = new Gtk.ListBox ();
                cloud_list.row_activated.connect ((row) => {
                    string? uri = row.get_data<string> ("uri");
                    if (uri != null) navigate_to (File.new_for_uri (uri));
                });
                var kf = new KeyFile ();
                try {
                    kf.load_from_file (acc_path, KeyFileFlags.NONE);
                    foreach (var g in kf.get_groups ()) {
                        string name = kf.get_string (g, "Name");
                        string uri = kf.get_string (g, "Uri");
                        var r = new Gtk.ListBoxRow ();
                        r.set_data<string> ("uri", uri);
                        var hb = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 6);
                        hb.margin = 4;
                        hb.pack_start (new Gtk.Image.from_icon_name ("folder-remote", Gtk.IconSize.MENU), false, false, 0);
                        hb.pack_start (new Gtk.Label (name), false, false, 0);
                        r.add (hb);
                        cloud_list.add (r);
                    }
                } catch (Error e) {}
                sb.pack_start (cloud_list, false, false, 0);
            }
            paned.pack1 (sb, false, false);

            store = new Gtk.ListStore (FCol.COUNT, typeof (string), typeof (string), typeof (string), typeof (string), typeof (bool));
            filter = new Gtk.TreeModelFilter (store, null);
            filter.set_visible_func ((m, it) => {
                string name;
                bool is_dir;
                m.get (it, FCol.NAME, out name, FCol.IS_DIR, out is_dir);
                if (name == null) return false;
                if (!show_hidden && name.has_prefix (".")) return false;
                if (mode == "folder" && !is_dir) return false;
                if (query.length > 0 && !name.down ().contains (query)) return false;
                return true;
            });

            tree = new Gtk.TreeView.with_model (filter);
            tree.get_selection ().set_mode (allow_multiple ? Gtk.SelectionMode.MULTIPLE : Gtk.SelectionMode.SINGLE);

            var c_name = new Gtk.TreeViewColumn ();
            c_name.title = "Name";
            c_name.expand = true;
            var ri = new Gtk.CellRendererPixbuf ();
            var rt = new Gtk.CellRendererText ();
            c_name.pack_start (ri, false);
            c_name.add_attribute (ri, "icon-name", FCol.ICON);
            c_name.pack_start (rt, true);
            c_name.add_attribute (rt, "text", FCol.NAME);
            tree.append_column (c_name);

            tree.append_column (new Gtk.TreeViewColumn.with_attributes ("Size", new Gtk.CellRendererText (), "text", FCol.SIZE_STR));

            tree.row_activated.connect ((path, col) => {
                Gtk.TreeIter it;
                if (!filter.get_iter (out it, path)) return;
                string p;
                bool is_dir;
                filter.get (it, FCol.PATH, out p, FCol.IS_DIR, out is_dir);
                if (is_dir) {
                    navigate_to (File.new_for_path (p));
                } else if (mode == "open") {
                    result_paths = { p };
                    accepted = true;
                    destroy ();
                } else if (mode == "save") {
                    filename_entry.text = GLib.Path.get_basename (p);
                }
            });

            tree.get_selection ().changed.connect (() => {
                if (mode == "save") {
                    Gtk.TreeModel m;
                    var rows = tree.get_selection ().get_selected_rows (out m);
                    if (rows.length () == 1) {
                        Gtk.TreeIter it;
                        if (m.get_iter (out it, rows.nth_data (0))) {
                            string name;
                            bool is_dir;
                            m.get (it, FCol.NAME, out name, FCol.IS_DIR, out is_dir);
                            if (!is_dir && name != null) filename_entry.text = name;
                        }
                    }
                }
            });

            var sw = new Gtk.ScrolledWindow (null, null);
            sw.add (tree);
            paned.pack2 (sw, true, true);

            /* Bottom Action Bar */
            root.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);
            var bot = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 8);
            bot.margin = 10;

            filename_entry = new Gtk.Entry ();
            filename_entry.text = default_fn;
            filename_entry.activate.connect (() => confirm_selection ());
            if (mode == "save") {
                bot.pack_start (new Gtk.Label ("Filename:"), false, false, 0);
                bot.pack_start (filename_entry, true, true, 0);
            } else {
                bot.pack_start (new Gtk.Label (""), true, true, 0);
            }

            var btn_cancel = new Gtk.Button.with_mnemonic ("_Cancel");
            btn_cancel.clicked.connect (() => { accepted = false; destroy (); });
            string ok_lbl = (mode == "save") ? "_Save" : (mode == "folder" ? "_Select Folder" : "_Open");
            var btn_ok = new Gtk.Button.with_mnemonic (ok_lbl);
            btn_ok.get_style_context ().add_class ("suggested-action");
            btn_ok.clicked.connect (() => confirm_selection ());

            bot.pack_end (btn_ok, false, false, 0);
            bot.pack_end (btn_cancel, false, false, 0);
            root.pack_start (bot, false, false, 0);

            key_press_event.connect ((ev) => {
                if (ev.keyval == Gdk.Key.Escape) { accepted = false; destroy (); return true; }
                return false;
            });
        }

        private void navigate_to (File dir) {
            current_dir = dir;
            /* Rebuild breadcrumbs */
            foreach (var c in breadcrumb_box.get_children ()) breadcrumb_box.remove (c);
            string? local_path = dir.get_path ();
            if (local_path != null) {
                string[] segs = local_path.split ("/");
                string acc = "";
                for (int i = 0; i < segs.length; i++) {
                    if (i == 0 && segs[0] == "") { acc = "/"; }
                    else if (segs[i].length == 0) continue;
                    else acc = (acc == "/") ? ("/" + segs[i]) : (acc + "/" + segs[i]);
                    string target = acc;
                    var b = new Gtk.Button.with_label (segs[i].length == 0 ? "/" : segs[i]);
                    b.relief = Gtk.ReliefStyle.NONE;
                    b.clicked.connect (() => navigate_to (File.new_for_path (target)));
                    breadcrumb_box.pack_start (b, false, false, 0);
                }
            } else {
                var b = new Gtk.Button.with_label (dir.get_parse_name ());
                b.relief = Gtk.ReliefStyle.NONE;
                breadcrumb_box.pack_start (b, false, false, 0);
            }
            breadcrumb_box.show_all ();

            /* Populate files */
            store.clear ();
            var dirs = new GenericArray<FileInfo> ();
            var files = new GenericArray<FileInfo> ();
            try {
                var en = dir.enumerate_children ("standard::name,standard::type,standard::size", FileQueryInfoFlags.NONE, null);
                FileInfo? fi;
                while ((fi = en.next_file (null)) != null) {
                    if (fi.get_file_type () == FileType.DIRECTORY) dirs.add (fi);
                    else files.add (fi);
                }
            } catch (Error e) {}

            dirs.sort ((a, b) => a.get_name ().collate (b.get_name ()));
            files.sort ((a, b) => a.get_name ().collate (b.get_name ()));

            for (uint i = 0; i < dirs.length; i++) {
                var fi = dirs[i];
                Gtk.TreeIter it;
                store.append (out it);
                string child_p = dir.get_child (fi.get_name ()).get_path () ?? dir.get_child (fi.get_name ()).get_uri ();
                store.set (it, FCol.ICON, "folder", FCol.NAME, fi.get_name (), FCol.PATH, child_p, FCol.SIZE_STR, "Folder", FCol.IS_DIR, true);
            }
            for (uint i = 0; i < files.length; i++) {
                var fi = files[i];
                Gtk.TreeIter it;
                store.append (out it);
                string child_p = dir.get_child (fi.get_name ()).get_path () ?? dir.get_child (fi.get_name ()).get_uri ();
                int64 sz = fi.get_size ();
                string sstr = sz < 1024 ? @"$sz B" : (sz < 1048576 ? "%.1f KB".printf (sz / 1024.0) : "%.1f MB".printf (sz / 1048576.0));
                store.set (it, FCol.ICON, "text-x-generic", FCol.NAME, fi.get_name (), FCol.PATH, child_p, FCol.SIZE_STR, sstr, FCol.IS_DIR, false);
            }
        }

        private void create_new_folder () {
            var dlg = new Gtk.Dialog.with_buttons ("New Folder", this, Gtk.DialogFlags.MODAL,
                "_Cancel", Gtk.ResponseType.CANCEL, "_Create", Gtk.ResponseType.ACCEPT);
            var area = dlg.get_content_area ();
            area.margin = 12;
            var ent = new Gtk.Entry ();
            ent.text = "New Folder";
            area.pack_start (ent, false, false, 0);
            dlg.show_all ();
            if (dlg.run () == Gtk.ResponseType.ACCEPT) {
                string n = ent.text.strip ();
                if (n.length > 0) {
                    try {
                        var nf = current_dir.get_child (n);
                        nf.make_directory (null);
                        navigate_to (nf);
                    } catch (Error e) {}
                }
            }
            dlg.destroy ();
        }

        private void confirm_selection () {
            if (mode == "save") {
                string fn = filename_entry.text.strip ();
                if (fn.length == 0) return;
                string full = GLib.Path.build_filename (current_dir.get_path () ?? Environment.get_home_dir (), fn);
                if (FileUtils.test (full, FileTest.IS_REGULAR)) {
                    var ov = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, Gtk.MessageType.WARNING,
                        Gtk.ButtonsType.YES_NO, "Replace existing file \"%s\"?", fn);
                    int r = ov.run ();
                    ov.destroy ();
                    if (r != Gtk.ResponseType.YES) return;
                }
                result_paths = { full };
                accepted = true;
                destroy ();
                return;
            }
            if (mode == "folder") {
                Gtk.TreeModel m;
                var rows = tree.get_selection ().get_selected_rows (out m);
                if (rows.length () == 1) {
                    Gtk.TreeIter it;
                    if (m.get_iter (out it, rows.nth_data (0))) {
                        string p;
                        bool is_dir;
                        m.get (it, FCol.PATH, out p, FCol.IS_DIR, out is_dir);
                        if (is_dir) {
                            result_paths = { p };
                            accepted = true;
                            destroy ();
                            return;
                        }
                    }
                }
                result_paths = { current_dir.get_path () ?? current_dir.get_uri () };
                accepted = true;
                destroy ();
                return;
            }
            /* Open mode */
            Gtk.TreeModel m;
            var rows = tree.get_selection ().get_selected_rows (out m);
            string[] out_list = {};
            foreach (var r in rows) {
                Gtk.TreeIter it;
                if (m.get_iter (out it, r)) {
                    string p;
                    bool is_dir;
                    m.get (it, FCol.PATH, out p, FCol.IS_DIR, out is_dir);
                    if (!is_dir) out_list += p;
                    else if (rows.length () == 1) {
                        navigate_to (File.new_for_path (p));
                        return;
                    }
                }
            }
            if (out_list.length > 0) {
                result_paths = out_list;
                accepted = true;
                destroy ();
            }
        }
    }

    public static int main (string[] args) {
        Gtk.init (ref args);
        string mode = "open";
        bool mult = false;
        string title = "Select File";
        string dir = Environment.get_home_dir ();
        string fn = "Untitled.txt";

        for (int i = 1; i < args.length; i++) {
            if (args[i] == "--open") { mode = "open"; title = "Open File"; }
            else if (args[i] == "--save") { mode = "save"; title = "Save File"; }
            else if (args[i] == "--folder") { mode = "folder"; title = "Select Folder"; }
            else if (args[i] == "--multiple") mult = true;
            else if (args[i] == "--title" && i + 1 < args.length) title = args[++i];
            else if (args[i] == "--dir" && i + 1 < args.length) dir = args[++i];
            else if (args[i] == "--filename" && i + 1 < args.length) fn = args[++i];
        }

        var dlg = new PickerDialog (mode, mult, title, dir, fn);
        dlg.destroy.connect (Gtk.main_quit);
        dlg.show_all ();
        Gtk.main ();

        if (dlg.accepted && dlg.result_paths.length > 0) {
            foreach (var p in dlg.result_paths) stdout.printf ("%s\n", p);
            return 0;
        }
        return 1;
    }
}
