/*
 * Unity 7.8.1 Archive Manager — Native GTK3 + GIO Archiver (File Roller-style)
 * Supports .zip, .tar, .tar.gz/.tgz, .tar.bz2, .tar.xz, .tar.zst, .7z, .rar
 * CLI modes for Unity Files & Desktop integration:
 *   unity-archiver <archive>
 *   unity-archiver --extract-here <archive>
 *   unity-archiver --compress <file1> [file2...]
 */

using Gtk;
using Gdk;
using GLib;

namespace UnityArchiver {

    private enum ACol {
        ICON = 0,
        NAME,
        SIZE_STR,
        MODIFIED,
        COUNT
    }

    public class ArchiverWindow : Gtk.ApplicationWindow {
        private string? current_archive = null;
        private Gtk.ListStore store;
        private Gtk.TreeView tree;
        private Gtk.Label status_label;

        public ArchiverWindow (Gtk.Application app, string? archive_path = null) {
            Object (application: app, title: "Unity Archive Manager");
            set_default_size (780, 520);
            set_icon_name ("file-roller");

            build_ui ();
            if (archive_path != null && FileUtils.test (archive_path, FileTest.IS_REGULAR)) {
                open_archive (archive_path);
            }
        }

        private void build_ui () {
            var root = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);
            add (root);

            var ag = new Gtk.AccelGroup ();
            add_accel_group (ag);

            /* Unity Global Menu */
            var mb = new Gtk.MenuBar ();
            root.pack_start (mb, false, false, 0);

            var m_arc = new Gtk.Menu ();
            var mi_arc = new Gtk.MenuItem.with_mnemonic ("_Archive");
            mi_arc.set_submenu (m_arc);
            add_mi (m_arc, "_New Archive…", ag, Gdk.Key.n, Gdk.ModifierType.CONTROL_MASK, () => action_create_new ({}));
            add_mi (m_arc, "_Open Archive…", ag, Gdk.Key.o, Gdk.ModifierType.CONTROL_MASK, () => action_open_dialog ());
            m_arc.append (new Gtk.SeparatorMenuItem ());
            add_mi (m_arc, "_Extract To…", ag, Gdk.Key.e, Gdk.ModifierType.CONTROL_MASK, () => action_extract_dialog ());
            add_mi (m_arc, "Extract _Here", null, 0, 0, () => {
                if (current_archive != null) extract_here (current_archive);
            });
            add_mi (m_arc, "_Test Integrity", null, 0, 0, () => action_test ());
            m_arc.append (new Gtk.SeparatorMenuItem ());
            add_mi (m_arc, "_Quit", ag, Gdk.Key.q, Gdk.ModifierType.CONTROL_MASK, () => close ());
            mb.append (mi_arc);

            var m_edit = new Gtk.Menu ();
            var mi_edit = new Gtk.MenuItem.with_mnemonic ("_Edit");
            mi_edit.set_submenu (m_edit);
            add_mi (m_edit, "Add _Files…", null, 0, 0, () => action_add_items (false));
            add_mi (m_edit, "Add F_older…", null, 0, 0, () => action_add_items (true));
            mb.append (mi_edit);

            var m_help = new Gtk.Menu ();
            var mi_help = new Gtk.MenuItem.with_mnemonic ("_Help");
            mi_help.set_submenu (m_help);
            add_mi (m_help, "_About Archive Manager", null, 0, 0, () => {
                var dlg = new Gtk.AboutDialog ();
                dlg.transient_for = this;
                dlg.program_name = "Unity Archive Manager";
                dlg.version = "7.8.1";
                dlg.comments = "Native GTK3 Archive Manager for Unity 7.8.1 (zip, tar, gz, bz2, xz, zst, 7z)";
                dlg.logo_icon_name = "file-roller";
                dlg.run ();
                dlg.destroy ();
            });
            mb.append (mi_help);

            /* Toolbar */
            var tb = new Gtk.Toolbar ();
            tb.toolbar_style = Gtk.ToolbarStyle.BOTH_HORIZ;
            tb.icon_size = Gtk.IconSize.SMALL_TOOLBAR;
            add_tb (tb, "archive-insert", "New", "Create New Archive", () => action_create_new ({}));
            add_tb (tb, "document-open", "Open", "Open Archive", () => action_open_dialog ());
            tb.insert (new Gtk.SeparatorToolItem (), -1);
            add_tb (tb, "archive-extract", "Extract", "Extract Archive", () => action_extract_dialog ());
            add_tb (tb, "list-add", "Add Files", "Add Files to Archive", () => action_add_items (false));
            add_tb (tb, "folder-new", "Add Folder", "Add Folder to Archive", () => action_add_items (true));
            add_tb (tb, "emblem-ok-symbolic", "Test", "Test Archive Integrity", () => action_test ());
            root.pack_start (tb, false, false, 0);

            /* Archive Contents TreeView */
            store = new Gtk.ListStore (ACol.COUNT, typeof (string), typeof (string), typeof (string), typeof (string));
            tree = new Gtk.TreeView.with_model (store);
            tree.headers_visible = true;
            tree.rules_hint = true;

            var c_name = new Gtk.TreeViewColumn ();
            c_name.title = "Name";
            c_name.expand = true;
            c_name.sort_column_id = ACol.NAME;
            var r_icon = new Gtk.CellRendererPixbuf ();
            var r_txt = new Gtk.CellRendererText ();
            c_name.pack_start (r_icon, false);
            c_name.add_attribute (r_icon, "icon-name", ACol.ICON);
            c_name.pack_start (r_txt, true);
            c_name.add_attribute (r_txt, "text", ACol.NAME);
            tree.append_column (c_name);

            var c_sz = new Gtk.TreeViewColumn.with_attributes ("Size", new Gtk.CellRendererText (), "text", ACol.SIZE_STR);
            c_sz.sort_column_id = ACol.SIZE_STR;
            tree.append_column (c_sz);

            var c_mod = new Gtk.TreeViewColumn.with_attributes ("Modified", new Gtk.CellRendererText (), "text", ACol.MODIFIED);
            c_mod.sort_column_id = ACol.MODIFIED;
            tree.append_column (c_mod);

            var sw = new Gtk.ScrolledWindow (null, null);
            sw.add (tree);
            root.pack_start (sw, true, true, 0);

            /* Status Bar */
            status_label = new Gtk.Label ("Open or create an archive to begin.");
            status_label.halign = Gtk.Align.START;
            status_label.margin = 6;
            root.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);
            root.pack_start (status_label, false, false, 0);
        }

        private delegate void Act ();

        private void add_mi (Gtk.Menu m, string label, Gtk.AccelGroup? ag, uint key, Gdk.ModifierType mods, owned Act cb) {
            var mi = new Gtk.MenuItem.with_mnemonic (label);
            if (ag != null && key != 0) mi.add_accelerator ("activate", ag, key, mods, Gtk.AccelFlags.VISIBLE);
            mi.activate.connect (() => cb ());
            m.append (mi);
        }

        private void add_tb (Gtk.Toolbar tb, string icon, string label, string tip, owned Act cb) {
            var b = new Gtk.ToolButton (new Gtk.Image.from_icon_name (icon, Gtk.IconSize.SMALL_TOOLBAR), label);
            b.is_important = true;
            b.tooltip_text = tip;
            b.clicked.connect (() => cb ());
            tb.insert (b, -1);
        }

        private void show_msg (Gtk.MessageType t, string title_txt, string body) {
            var dlg = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, t, Gtk.ButtonsType.OK, "%s", title_txt);
            dlg.format_secondary_text ("%s", body);
            dlg.run ();
            dlg.destroy ();
        }

        private bool run_sync (string[] argv, string? cwd, out string std_out, out string std_err) {
            std_out = "";
            std_err = "";
            int status = 0;
            try {
                Process.spawn_sync (cwd ?? Environment.get_home_dir (), argv, Environ.get (),
                    SpawnFlags.SEARCH_PATH, null, out std_out, out std_err, out status);
                return status == 0;
            } catch (Error e) {
                std_err = e.message;
                return false;
            }
        }

        public void open_archive (string path) {
            current_archive = path;
            title = @"$(GLib.Path.get_basename (path)) — Unity Archive Manager";
            store.clear ();

            string low = path.down ();
            string so, se;
            int count = 0;

            if (low.has_suffix (".zip")) {
                if (run_sync ({ "unzip", "-l", path }, null, out so, out se)) {
                    foreach (var line in so.split ("\n")) {
                        string tr = line.strip ();
                        if (tr.length == 0 || tr.has_prefix ("Archive:") || tr.has_prefix ("Length") || tr.has_prefix ("---")) continue;
                        var toks = Regex.split_simple ("\\s+", tr);
                        if (toks.length >= 4 && toks[1].contains ("-")) {
                            string sz = toks[0];
                            string dt = @"$(toks[1]) $(toks[2])";
                            int idx = line.index_of (toks[2]) + toks[2].length;
                            string name = (idx < line.length) ? line.substring (idx).strip () : toks[3];
                            if (name.has_suffix ("files") || name.has_suffix ("file")) continue;
                            append_entry (name, sz, dt);
                            count++;
                        }
                    }
                }
            } else if (low.has_suffix (".7z") || low.has_suffix (".rar")) {
                if (run_sync ({ "7z", "l", "-slt", path }, null, out so, out se)) {
                    string cur_p = "";
                    string cur_sz = "";
                    string cur_m = "";
                    foreach (var line in so.split ("\n")) {
                        string tr = line.strip ();
                        if (tr.has_prefix ("Path = ")) cur_p = tr.substring (7);
                        else if (tr.has_prefix ("Size = ")) cur_sz = tr.substring (7);
                        else if (tr.has_prefix ("Modified = ")) cur_m = tr.substring (11);
                        else if (tr.length == 0 && cur_p.length > 0 && cur_p != path) {
                            append_entry (cur_p, cur_sz, cur_m);
                            count++;
                            cur_p = ""; cur_sz = ""; cur_m = "";
                        }
                    }
                }
            } else {
                /* tar / tar.gz / tgz / tar.bz2 / tar.xz / tar.zst */
                if (run_sync ({ "tar", "-tvf", path }, null, out so, out se)) {
                    foreach (var line in so.split ("\n")) {
                        string tr = line.strip ();
                        if (tr.length == 0) continue;
                        var toks = Regex.split_simple ("\\s+", tr);
                        if (toks.length >= 6) {
                            string sz = toks[2];
                            string dt = @"$(toks[3]) $(toks[4])";
                            int idx = line.index_of (toks[4]) + toks[4].length;
                            string name = (idx < line.length) ? line.substring (idx).strip () : toks[5];
                            append_entry (name, sz, dt);
                            count++;
                        }
                    }
                }
            }

            status_label.label = @"$count item(s) in $(GLib.Path.get_basename (path))";
        }

        private void append_entry (string name, string sz_bytes, string mod) {
            bool is_dir = name.has_suffix ("/");
            string icon = is_dir ? "folder" : "text-x-generic";
            int64 b = int64.parse (sz_bytes);
            string sz_str = is_dir ? "Folder" : format_size (b);
            Gtk.TreeIter it;
            store.append (out it);
            store.set (it, ACol.ICON, icon, ACol.NAME, name, ACol.SIZE_STR, sz_str, ACol.MODIFIED, mod);
        }

        private string format_size (int64 b) {
            if (b < 1024) return @"$b B";
            if (b < 1024 * 1024) return "%.1f KB".printf (b / 1024.0);
            if (b < 1024 * 1024 * 1024) return "%.1f MB".printf (b / (1024.0 * 1024.0));
            return "%.2f GB".printf (b / (1024.0 * 1024.0 * 1024.0));
        }

        private void action_open_dialog () {
            var dlg = new Gtk.FileChooserDialog ("Open Archive", this, Gtk.FileChooserAction.OPEN,
                "_Cancel", Gtk.ResponseType.CANCEL, "_Open", Gtk.ResponseType.ACCEPT);
            var ff = new Gtk.FileFilter ();
            ff.set_filter_name ("Archives (*.zip, *.tar*, *.7z, *.rar)");
            ff.add_pattern ("*.zip"); ff.add_pattern ("*.tar"); ff.add_pattern ("*.tar.gz");
            ff.add_pattern ("*.tgz"); ff.add_pattern ("*.tar.bz2"); ff.add_pattern ("*.tar.xz");
            ff.add_pattern ("*.tar.zst"); ff.add_pattern ("*.7z"); ff.add_pattern ("*.rar");
            dlg.add_filter (ff);
            if (dlg.run () == Gtk.ResponseType.ACCEPT) {
                string? p = dlg.get_filename ();
                if (p != null) open_archive (p);
            }
            dlg.destroy ();
        }

        public bool extract_to (string archive_path, string dest_dir) {
            DirUtils.create_with_parents (dest_dir, 0755);
            string low = archive_path.down ();
            string so, se;
            bool ok;
            if (low.has_suffix (".zip")) {
                ok = run_sync ({ "unzip", "-o", archive_path, "-d", dest_dir }, dest_dir, out so, out se);
            } else if (low.has_suffix (".7z") || low.has_suffix (".rar")) {
                ok = run_sync ({ "7z", "x", "-y", @"-o$dest_dir", archive_path }, dest_dir, out so, out se);
            } else {
                ok = run_sync ({ "tar", "-xf", archive_path, "-C", dest_dir }, dest_dir, out so, out se);
            }
            if (!ok) {
                show_msg (Gtk.MessageType.ERROR, "Extraction Failed", se.length > 0 ? se : so);
            } else {
                status_label.label = @"Extracted to $dest_dir";
            }
            return ok;
        }

        public void extract_here (string archive_path) {
            string parent = GLib.Path.get_dirname (archive_path);
            string base_n = GLib.Path.get_basename (archive_path);
            string stem = base_n;
            string[] exts = { ".tar.gz", ".tar.bz2", ".tar.xz", ".tar.zst", ".tgz", ".zip", ".tar", ".7z", ".rar" };
            foreach (var ex in exts) {
                if (stem.down ().has_suffix (ex)) {
                    stem = stem.substring (0, stem.length - ex.length);
                    break;
                }
            }
            string dest = GLib.Path.build_filename (parent, stem);
            if (extract_to (archive_path, dest)) {
                try {
                    Process.spawn_async (parent, { "/opt/unity-7.8/bin/unity-files", dest }, Environ.get (),
                        SpawnFlags.SEARCH_PATH, null, null);
                } catch (Error e) {}
            }
        }

        private void action_extract_dialog () {
            if (current_archive == null) return;
            var dlg = new Gtk.FileChooserDialog ("Extract Archive To", this, Gtk.FileChooserAction.SELECT_FOLDER,
                "_Cancel", Gtk.ResponseType.CANCEL, "_Extract", Gtk.ResponseType.ACCEPT);
            dlg.set_current_folder (GLib.Path.get_dirname (current_archive));
            if (dlg.run () == Gtk.ResponseType.ACCEPT) {
                string? dir = dlg.get_filename ();
                if (dir != null) extract_to (current_archive, dir);
            }
            dlg.destroy ();
        }

        public void action_create_new (string[] initial_sources) {
            var dlg = new Gtk.Dialog.with_buttons ("Create Archive", this, Gtk.DialogFlags.MODAL,
                "_Cancel", Gtk.ResponseType.CANCEL, "_Create", Gtk.ResponseType.ACCEPT);
            dlg.set_default_size (420, -1);
            var area = dlg.get_content_area ();
            area.margin = 14;
            area.spacing = 10;

            string default_name = "archive";
            string default_dir = Environment.get_home_dir ();
            if (initial_sources.length > 0) {
                default_dir = GLib.Path.get_dirname (initial_sources[0]);
                default_name = (initial_sources.length == 1)
                    ? GLib.Path.get_basename (initial_sources[0])
                    : "Archive";
            }

            var row1 = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 8);
            row1.pack_start (new Gtk.Label ("Filename:"), false, false, 0);
            var ent_name = new Gtk.Entry ();
            ent_name.text = default_name;
            row1.pack_start (ent_name, true, true, 0);
            var cb_fmt = new Gtk.ComboBoxText ();
            cb_fmt.append (".zip", ".zip");
            cb_fmt.append (".tar.gz", ".tar.gz");
            cb_fmt.append (".tar.xz", ".tar.xz");
            cb_fmt.append (".tar.zst", ".tar.zst");
            cb_fmt.append (".7z", ".7z");
            cb_fmt.active_id = ".zip";
            row1.pack_end (cb_fmt, false, false, 0);
            area.pack_start (row1, false, false, 0);

            var row2 = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 8);
            row2.pack_start (new Gtk.Label ("Location:"), false, false, 0);
            var fc = new Gtk.FileChooserButton ("Select Folder", Gtk.FileChooserAction.SELECT_FOLDER);
            fc.set_current_folder (default_dir);
            row2.pack_start (fc, true, true, 0);
            area.pack_start (row2, false, false, 0);

            dlg.show_all ();
            if (dlg.run () == Gtk.ResponseType.ACCEPT) {
                string name = ent_name.text.strip ();
                string ext = cb_fmt.active_id ?? ".zip";
                string dir = fc.get_filename () ?? default_dir;
                if (name.length > 0) {
                    if (!name.down ().has_suffix (ext)) name += ext;
                    string out_path = GLib.Path.build_filename (dir, name);
                    if (initial_sources.length > 0) {
                        compress_paths (out_path, initial_sources);
                    } else {
                        current_archive = out_path;
                        title = @"$(GLib.Path.get_basename (out_path)) — Unity Archive Manager";
                        status_label.label = @"Ready: click 'Add Files' or 'Add Folder' to populate $name";
                    }
                }
            }
            dlg.destroy ();
        }

        private void compress_paths (string out_path, string[] sources) {
            if (sources.length == 0) return;
            string cwd = GLib.Path.get_dirname (sources[0]);
            string low = out_path.down ();
            string[] rels = {};
            foreach (var s in sources) rels += GLib.Path.get_basename (s);

            string[] argv = {};
            if (low.has_suffix (".zip")) {
                argv = { "zip", "-r", out_path };
            } else if (low.has_suffix (".7z")) {
                argv = { "7z", "a", out_path };
            } else if (low.has_suffix (".tar.gz") || low.has_suffix (".tgz")) {
                argv = { "tar", "-czf", out_path };
            } else if (low.has_suffix (".tar.xz")) {
                argv = { "tar", "-cJf", out_path };
            } else if (low.has_suffix (".tar.zst")) {
                argv = { "tar", "--zstd", "-cf", out_path };
            } else {
                argv = { "tar", "-cf", out_path };
            }
            foreach (var r in rels) argv += r;

            string so, se;
            if (run_sync (argv, cwd, out so, out se)) {
                open_archive (out_path);
                status_label.label = @"Created $(GLib.Path.get_basename (out_path))";
            } else {
                show_msg (Gtk.MessageType.ERROR, "Compression Failed", se.length > 0 ? se : so);
            }
        }

        private void action_add_items (bool folders) {
            if (current_archive == null) {
                action_create_new ({});
                if (current_archive == null) return;
            }
            var dlg = new Gtk.FileChooserDialog (folders ? "Add Folder" : "Add Files", this,
                folders ? Gtk.FileChooserAction.SELECT_FOLDER : Gtk.FileChooserAction.OPEN,
                "_Cancel", Gtk.ResponseType.CANCEL, "_Add", Gtk.ResponseType.ACCEPT);
            dlg.select_multiple = !folders;
            if (dlg.run () == Gtk.ResponseType.ACCEPT) {
                string[] paths = {};
                foreach (var fn in dlg.get_filenames ()) paths += fn;
                compress_paths (current_archive, paths);
            }
            dlg.destroy ();
        }

        private void action_test () {
            if (current_archive == null) return;
            string low = current_archive.down ();
            string so, se;
            bool ok;
            if (low.has_suffix (".zip")) ok = run_sync ({ "unzip", "-t", current_archive }, null, out so, out se);
            else if (low.has_suffix (".7z") || low.has_suffix (".rar")) ok = run_sync ({ "7z", "t", current_archive }, null, out so, out se);
            else ok = run_sync ({ "tar", "-tf", current_archive }, null, out so, out se);
            if (ok) show_msg (Gtk.MessageType.INFO, "Archive Integrity OK", "No errors detected in this archive.");
            else show_msg (Gtk.MessageType.ERROR, "Archive Integrity Failed", se.length > 0 ? se : so);
        }
    }

    public class ArchiverApp : Gtk.Application {
        private string mode = "open";
        private string[] targets = {};

        public ArchiverApp (string m, string[] t) {
            Object (application_id: "org.unity78.Archiver", flags: ApplicationFlags.NON_UNIQUE);
            mode = m;
            targets = t;
        }

        protected override void activate () {
            var w = new ArchiverWindow (this, (mode == "open" && targets.length > 0) ? targets[0] : null);
            if (mode == "extract-here" && targets.length > 0) {
                w.extract_here (targets[0]);
                w.destroy ();
                return;
            }
            w.show_all ();
            if (mode == "compress" && targets.length > 0) {
                w.action_create_new (targets);
            }
        }
    }

    public static int main (string[] args) {
        string mode = "open";
        string[] targets = {};
        for (int i = 1; i < args.length; i++) {
            if (args[i] == "--extract-here") mode = "extract-here";
            else if (args[i] == "--compress") mode = "compress";
            else targets += args[i];
        }
        var app = new ArchiverApp (mode, targets);
        return app.run ({ args[0] });
    }
}
