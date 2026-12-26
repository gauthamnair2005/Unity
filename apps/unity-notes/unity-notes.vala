/*
 * Unity 7.8.1 Notes — Native GTK3 + GIO Gedit-like Text & Code Editor
 * Multi-tab editor with Global Menu / HUD support, Find & Replace, Undo/Redo,
 * Word Wrap, Font Zoom, Line/Col/Word status bar, and unsaved-change protection.
 */

using Gtk;
using Gdk;
using GLib;

namespace UnityNotes {

    private class NoteTab : Gtk.Box {
        public File? file = null;
        public Gtk.TextView view;
        public Gtk.TextBuffer buf;
        public Gtk.Label tab_label;
        public Gtk.Box tab_header;
        public bool dirty = false;
        private GenericArray<string> undo_stack = new GenericArray<string> ();
        private GenericArray<string> redo_stack = new GenericArray<string> ();
        private bool internal_change = false;
        private string last_snapshot = "";

        public signal void modified_changed ();
        public signal void cursor_moved ();
        public signal void close_requested (NoteTab tab);

        public NoteTab (File? initial_file = null) {
            Object (orientation: Gtk.Orientation.VERTICAL, spacing: 0);
            file = initial_file;

            buf = new Gtk.TextBuffer (null);
            view = new Gtk.TextView.with_buffer (buf);
            view.set_left_margin (10);
            view.set_right_margin (10);
            view.set_top_margin (8);
            view.set_bottom_margin (8);
            view.set_wrap_mode (Gtk.WrapMode.WORD_CHAR);
            view.get_style_context ().add_class ("unity-notes-editor");

            var sw = new Gtk.ScrolledWindow (null, null);
            sw.set_policy (Gtk.PolicyType.AUTOMATIC, Gtk.PolicyType.AUTOMATIC);
            sw.add (view);
            pack_start (sw, true, true, 0);

            /* Tab Header with Close button */
            tab_header = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 6);
            tab_label = new Gtk.Label (display_title ());
            tab_header.pack_start (tab_label, false, false, 0);
            var close_btn = new Gtk.Button.from_icon_name ("window-close-symbolic", Gtk.IconSize.MENU);
            close_btn.relief = Gtk.ReliefStyle.NONE;
            close_btn.focus_on_click = false;
            close_btn.clicked.connect (() => close_requested (this));
            tab_header.pack_end (close_btn, false, false, 0);
            tab_header.show_all ();

            if (file != null && file.query_exists ()) {
                load_from_file (file);
            }
            last_snapshot = get_text ();

            buf.changed.connect (() => {
                if (!internal_change) {
                    if (undo_stack.length > 80) undo_stack.remove_index (0);
                    undo_stack.add (last_snapshot);
                    redo_stack.remove_range (0, redo_stack.length);
                    last_snapshot = get_text ();
                    if (!dirty) {
                        dirty = true;
                        update_tab_title ();
                        modified_changed ();
                    }
                }
                cursor_moved ();
            });

            buf.notify["cursor-position"].connect (() => cursor_moved ());
        }

        public string get_text () {
            Gtk.TextIter s, e;
            buf.get_bounds (out s, out e);
            return buf.get_text (s, e, true);
        }

        public string display_title () {
            string name = (file != null) ? (file.get_basename () ?? "Untitled") : "Untitled Document";
            return dirty ? @"• $name" : name;
        }

        public void update_tab_title () {
            tab_label.label = display_title ();
        }

        public bool load_from_file (File f) {
            try {
                uint8[] raw;
                f.load_contents (null, out raw, null);
                string txt = ((string) raw).make_valid ();
                internal_change = true;
                buf.set_text (txt, -1);
                internal_change = false;
                file = f;
                dirty = false;
                last_snapshot = txt;
                undo_stack.remove_range (0, undo_stack.length);
                redo_stack.remove_range (0, redo_stack.length);
                update_tab_title ();
                modified_changed ();
                cursor_moved ();
                return true;
            } catch (Error e) {
                return false;
            }
        }

        public bool save_to_file (File f) throws Error {
            string txt = get_text ();
            f.replace_contents (txt.data, null, false, FileCreateFlags.NONE, null, null);
            file = f;
            dirty = false;
            update_tab_title ();
            modified_changed ();
            return true;
        }

        public void do_undo () {
            if (undo_stack.length == 0) return;
            string cur = get_text ();
            redo_stack.add (cur);
            string prev = undo_stack[undo_stack.length - 1];
            undo_stack.remove_index (undo_stack.length - 1);
            internal_change = true;
            buf.set_text (prev, -1);
            internal_change = false;
            last_snapshot = prev;
            dirty = true;
            update_tab_title ();
            cursor_moved ();
        }

        public void do_redo () {
            if (redo_stack.length == 0) return;
            string cur = get_text ();
            undo_stack.add (cur);
            string next = redo_stack[redo_stack.length - 1];
            redo_stack.remove_index (redo_stack.length - 1);
            internal_change = true;
            buf.set_text (next, -1);
            internal_change = false;
            last_snapshot = next;
            dirty = true;
            update_tab_title ();
            cursor_moved ();
        }
    }

    public class NotesWindow : Gtk.ApplicationWindow {
        private Gtk.Notebook notebook;
        private Gtk.Revealer find_revealer;
        private Gtk.SearchEntry find_entry;
        private Gtk.Entry replace_entry;
        private Gtk.CheckButton cb_case;
        private Gtk.Label status_left;
        private Gtk.Label status_right;
        private Gtk.CssProvider font_css;
        private int font_pt = 11;
        private bool word_wrap = true;
        private bool mono_font = true;

        public NotesWindow (Gtk.Application app, string[] initial_files) {
            Object (application: app, title: "Text Editor");
            set_default_size (880, 600);
            set_icon_name ("accessories-text-editor");

            font_css = new Gtk.CssProvider ();
            Gtk.StyleContext.add_provider_for_screen (
                Gdk.Screen.get_default (), font_css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION);
            apply_font_css ();

            build_ui ();

            if (initial_files.length > 0) {
                foreach (var path in initial_files) {
                    var f = File.new_for_commandline_arg (path);
                    add_tab (f);
                }
            } else {
                add_tab (null);
            }

            delete_event.connect (() => {
                return !confirm_close_all ();
            });
        }

        private void apply_font_css () {
            string fam = mono_font ? "Ubuntu Mono, DejaVu Sans Mono, monospace" : "Ubuntu, Sans";
            try {
                font_css.load_from_data (@".unity-notes-editor { font-family: $fam; font-size: $(font_pt)pt; }");
            } catch (Error e) {}
        }

        private NoteTab? current_tab () {
            int p = notebook.get_current_page ();
            if (p < 0) return null;
            return notebook.get_nth_page (p) as NoteTab;
        }

        private void build_ui () {
            var root = new Gtk.Box (Gtk.Orientation.VERTICAL, 0);
            add (root);

            var ag = new Gtk.AccelGroup ();
            add_accel_group (ag);

            /* Classic Unity 7 Global Menu Bar (HUD + Top Panel) */
            var mb = new Gtk.MenuBar ();
            root.pack_start (mb, false, false, 0);

            var m_file = new Gtk.Menu ();
            var mi_file = new Gtk.MenuItem.with_mnemonic ("_File");
            mi_file.set_submenu (m_file);
            add_mi (m_file, "_New Tab", ag, Gdk.Key.n, Gdk.ModifierType.CONTROL_MASK, () => add_tab (null));
            add_mi (m_file, "_Open…", ag, Gdk.Key.o, Gdk.ModifierType.CONTROL_MASK, () => action_open ());
            add_mi (m_file, "_Save", ag, Gdk.Key.s, Gdk.ModifierType.CONTROL_MASK, () => action_save (false));
            add_mi (m_file, "Save _As…", ag, Gdk.Key.s, Gdk.ModifierType.CONTROL_MASK | Gdk.ModifierType.SHIFT_MASK, () => action_save (true));
            m_file.append (new Gtk.SeparatorMenuItem ());
            add_mi (m_file, "_Close Tab", ag, Gdk.Key.w, Gdk.ModifierType.CONTROL_MASK, () => {
                var t = current_tab ();
                if (t != null) try_close_tab (t);
            });
            add_mi (m_file, "_Quit", ag, Gdk.Key.q, Gdk.ModifierType.CONTROL_MASK, () => {
                if (confirm_close_all ()) destroy ();
            });
            mb.append (mi_file);

            var m_edit = new Gtk.Menu ();
            var mi_edit = new Gtk.MenuItem.with_mnemonic ("_Edit");
            mi_edit.set_submenu (m_edit);
            add_mi (m_edit, "_Undo", ag, Gdk.Key.z, Gdk.ModifierType.CONTROL_MASK, () => {
                var t = current_tab ();
                if (t != null) t.do_undo ();
            });
            add_mi (m_edit, "_Redo", ag, Gdk.Key.y, Gdk.ModifierType.CONTROL_MASK, () => {
                var t = current_tab ();
                if (t != null) t.do_redo ();
            });
            m_edit.append (new Gtk.SeparatorMenuItem ());
            add_mi (m_edit, "Cu_t", ag, Gdk.Key.x, Gdk.ModifierType.CONTROL_MASK, () => {
                var t = current_tab ();
                if (t != null) t.buf.cut_clipboard (Gtk.Clipboard.get (Gdk.SELECTION_CLIPBOARD), true);
            });
            add_mi (m_edit, "_Copy", ag, Gdk.Key.c, Gdk.ModifierType.CONTROL_MASK, () => {
                var t = current_tab ();
                if (t != null) t.buf.copy_clipboard (Gtk.Clipboard.get (Gdk.SELECTION_CLIPBOARD));
            });
            add_mi (m_edit, "_Paste", ag, Gdk.Key.v, Gdk.ModifierType.CONTROL_MASK, () => {
                var t = current_tab ();
                if (t != null) t.buf.paste_clipboard (Gtk.Clipboard.get (Gdk.SELECTION_CLIPBOARD), null, true);
            });
            add_mi (m_edit, "Select _All", ag, Gdk.Key.a, Gdk.ModifierType.CONTROL_MASK, () => {
                var t = current_tab ();
                if (t != null) {
                    Gtk.TextIter s, e;
                    t.buf.get_bounds (out s, out e);
                    t.buf.select_range (s, e);
                }
            });
            mb.append (mi_edit);

            var m_search = new Gtk.Menu ();
            var mi_search = new Gtk.MenuItem.with_mnemonic ("_Search");
            mi_search.set_submenu (m_search);
            add_mi (m_search, "_Find / Replace…", ag, Gdk.Key.f, Gdk.ModifierType.CONTROL_MASK, () => toggle_find (true));
            add_mi (m_search, "_Replace…", ag, Gdk.Key.h, Gdk.ModifierType.CONTROL_MASK, () => {
                toggle_find (true);
                replace_entry.grab_focus ();
            });
            add_mi (m_search, "Find _Next", ag, Gdk.Key.g, Gdk.ModifierType.CONTROL_MASK, () => find_next ());
            mb.append (mi_search);

            var m_view = new Gtk.Menu ();
            var mi_view = new Gtk.MenuItem.with_mnemonic ("_View");
            mi_view.set_submenu (m_view);
            var mi_wrap = new Gtk.CheckMenuItem.with_mnemonic ("_Word Wrap");
            mi_wrap.active = word_wrap;
            mi_wrap.toggled.connect (() => {
                word_wrap = mi_wrap.active;
                for (int i = 0; i < notebook.get_n_pages (); i++) {
                    var t = notebook.get_nth_page (i) as NoteTab;
                    if (t != null) t.view.set_wrap_mode (word_wrap ? Gtk.WrapMode.WORD_CHAR : Gtk.WrapMode.NONE);
                }
            });
            m_view.append (mi_wrap);
            var mi_mono = new Gtk.CheckMenuItem.with_mnemonic ("_Monospace Font");
            mi_mono.active = mono_font;
            mi_mono.toggled.connect (() => {
                mono_font = mi_mono.active;
                apply_font_css ();
            });
            m_view.append (mi_mono);
            m_view.append (new Gtk.SeparatorMenuItem ());
            add_mi (m_view, "Zoom _In", ag, Gdk.Key.plus, Gdk.ModifierType.CONTROL_MASK, () => {
                font_pt = (font_pt + 1).clamp (8, 32);
                apply_font_css ();
            });
            add_mi (m_view, "Zoom _Out", ag, Gdk.Key.minus, Gdk.ModifierType.CONTROL_MASK, () => {
                font_pt = (font_pt - 1).clamp (8, 32);
                apply_font_css ();
            });
            add_mi (m_view, "_Reset Zoom", ag, Gdk.Key.@0, Gdk.ModifierType.CONTROL_MASK, () => {
                font_pt = 11;
                apply_font_css ();
            });
            mb.append (mi_view);

            var m_help = new Gtk.Menu ();
            var mi_help = new Gtk.MenuItem.with_mnemonic ("_Help");
            mi_help.set_submenu (m_help);
            add_mi (m_help, "_About Text Editor", null, 0, 0, () => {
                var dlg = new Gtk.AboutDialog ();
                dlg.transient_for = this;
                dlg.program_name = "Text Editor";
                dlg.version = "7.8.1";
                dlg.comments = "Fast native GTK3 text and code editor";
                dlg.logo_icon_name = "accessories-text-editor";
                dlg.run ();
                dlg.destroy ();
            });
            mb.append (mi_help);

            /* Compact Toolbar */
            var tb = new Gtk.Toolbar ();
            tb.toolbar_style = Gtk.ToolbarStyle.ICONS;
            tb.icon_size = Gtk.IconSize.SMALL_TOOLBAR;
            add_tb (tb, "document-new", "New Tab (Ctrl+N)", () => add_tab (null));
            add_tb (tb, "document-open", "Open File (Ctrl+O)", () => action_open ());
            add_tb (tb, "document-save", "Save (Ctrl+S)", () => action_save (false));
            tb.insert (new Gtk.SeparatorToolItem (), -1);
            add_tb (tb, "edit-undo", "Undo (Ctrl+Z)", () => { var t = current_tab (); if (t != null) t.do_undo (); });
            add_tb (tb, "edit-redo", "Redo (Ctrl+Y)", () => { var t = current_tab (); if (t != null) t.do_redo (); });
            tb.insert (new Gtk.SeparatorToolItem (), -1);
            add_tb (tb, "edit-find", "Find & Replace (Ctrl+F)", () => toggle_find (!find_revealer.reveal_child));
            root.pack_start (tb, false, false, 0);

            /* Collapsible Find & Replace Bar */
            find_revealer = new Gtk.Revealer ();
            var fbox = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 6);
            fbox.margin = 6;
            find_entry = new Gtk.SearchEntry ();
            find_entry.placeholder_text = "Find…";
            find_entry.activate.connect (() => find_next ());
            fbox.pack_start (find_entry, true, true, 0);

            replace_entry = new Gtk.Entry ();
            replace_entry.placeholder_text = "Replace with…";
            replace_entry.activate.connect (() => replace_one ());
            fbox.pack_start (replace_entry, true, true, 0);

            cb_case = new Gtk.CheckButton.with_label ("Match Case");
            fbox.pack_start (cb_case, false, false, 0);

            var b_find = new Gtk.Button.with_label ("Find Next");
            b_find.clicked.connect (() => find_next ());
            fbox.pack_start (b_find, false, false, 0);

            var b_rep = new Gtk.Button.with_label ("Replace");
            b_rep.clicked.connect (() => replace_one ());
            fbox.pack_start (b_rep, false, false, 0);

            var b_rep_all = new Gtk.Button.with_label ("Replace All");
            b_rep_all.clicked.connect (() => replace_all ());
            fbox.pack_start (b_rep_all, false, false, 0);

            var b_close = new Gtk.Button.from_icon_name ("window-close-symbolic", Gtk.IconSize.MENU);
            b_close.relief = Gtk.ReliefStyle.NONE;
            b_close.clicked.connect (() => toggle_find (false));
            fbox.pack_end (b_close, false, false, 0);

            find_revealer.add (fbox);
            root.pack_start (find_revealer, false, false, 0);

            /* Tabbed Editor Area */
            notebook = new Gtk.Notebook ();
            notebook.scrollable = true;
            notebook.show_border = false;
            notebook.switch_page.connect ((page, num) => {
                Idle.add (() => { update_window_and_status (); return false; });
            });
            root.pack_start (notebook, true, true, 0);

            /* Status Bar */
            var sb = new Gtk.Box (Gtk.Orientation.HORIZONTAL, 12);
            sb.margin_start = 10;
            sb.margin_end = 10;
            sb.margin_top = 3;
            sb.margin_bottom = 3;
            status_left = new Gtk.Label ("Plain Text  •  UTF-8");
            status_left.halign = Gtk.Align.START;
            status_right = new Gtk.Label ("Ln 1, Col 1");
            status_right.halign = Gtk.Align.END;
            sb.pack_start (status_left, true, true, 0);
            sb.pack_end (status_right, false, false, 0);
            root.pack_start (new Gtk.Separator (Gtk.Orientation.HORIZONTAL), false, false, 0);
            root.pack_start (sb, false, false, 0);
        }

        private delegate void Act ();

        private void add_mi (Gtk.Menu m, string label, Gtk.AccelGroup? ag, uint key, Gdk.ModifierType mods, owned Act cb) {
            var mi = new Gtk.MenuItem.with_mnemonic (label);
            if (ag != null && key != 0) mi.add_accelerator ("activate", ag, key, mods, Gtk.AccelFlags.VISIBLE);
            mi.activate.connect (() => cb ());
            m.append (mi);
        }

        private void add_tb (Gtk.Toolbar tb, string icon, string tip, owned Act cb) {
            var b = new Gtk.ToolButton (new Gtk.Image.from_icon_name (icon, Gtk.IconSize.SMALL_TOOLBAR), tip);
            b.tooltip_text = tip;
            b.clicked.connect (() => cb ());
            tb.insert (b, -1);
        }

        private void add_tab (File? f) {
            var tab = new NoteTab (f);
            tab.view.set_wrap_mode (word_wrap ? Gtk.WrapMode.WORD_CHAR : Gtk.WrapMode.NONE);
            tab.modified_changed.connect (() => update_window_and_status ());
            tab.cursor_moved.connect (() => update_window_and_status ());
            tab.close_requested.connect ((t) => try_close_tab (t));
            int idx = notebook.append_page (tab, tab.tab_header);
            notebook.set_tab_reorderable (tab, true);
            tab.show_all ();
            notebook.set_current_page (idx);
            tab.view.grab_focus ();
            update_window_and_status ();
        }

        private void update_window_and_status () {
            var t = current_tab ();
            if (t == null) {
                title = "Text Editor";
                return;
            }
            title = @"$(t.display_title ()) — Text Editor";
            string path_txt = (t.file != null) ? (t.file.get_path () ?? t.file.get_uri ()) : "Unsaved Buffer";
            status_left.label = @"$path_txt  •  UTF-8";

            Gtk.TextIter it;
            t.buf.get_iter_at_offset (out it, t.buf.cursor_position);
            int ln = it.get_line () + 1;
            int col = it.get_line_offset () + 1;
            int chars = t.buf.get_char_count ();
            string txt = t.get_text ();
            int words = 0;
            bool in_w = false;
            for (int i = 0; i < txt.length; i++) {
                bool sp = (txt[i] == ' ' || txt[i] == '\n' || txt[i] == '\t' || txt[i] == '\r');
                if (!sp && !in_w) { words++; in_w = true; }
                else if (sp) in_w = false;
            }
            status_right.label = @"Ln $ln, Col $col   •   $words words   •   $chars chars";
        }

        private void toggle_find (bool show) {
            find_revealer.reveal_child = show;
            if (show) find_entry.grab_focus ();
        }

        private void find_next () {
            var t = current_tab ();
            if (t == null) return;
            string q = find_entry.get_text ();
            if (q.length == 0) return;

            Gtk.TextSearchFlags flags = cb_case.active ? 0 : Gtk.TextSearchFlags.CASE_INSENSITIVE;
            Gtk.TextIter cur, ms, me;
            t.buf.get_iter_at_mark (out cur, t.buf.get_selection_bound ());
            bool found = cur.forward_search (q, flags, out ms, out me, null);
            if (!found) {
                t.buf.get_start_iter (out cur);
                found = cur.forward_search (q, flags, out ms, out me, null);
            }
            if (found) {
                t.buf.select_range (ms, me);
                t.view.scroll_to_iter (ms, 0.15, false, 0, 0);
                status_left.label = @"Found \"$q\"";
            } else {
                status_left.label = @"No matches for \"$q\"";
            }
        }

        private void replace_one () {
            var t = current_tab ();
            if (t == null) return;
            Gtk.TextIter s, e;
            if (t.buf.get_selection_bounds (out s, out e)) {
                string sel = t.buf.get_text (s, e, true);
                string q = find_entry.get_text ();
                bool match = cb_case.active ? (sel == q) : (sel.down () == q.down ());
                if (match) {
                    t.buf.delete (ref s, ref e);
                    t.buf.insert (ref s, replace_entry.get_text (), -1);
                }
            }
            find_next ();
        }

        private void replace_all () {
            var t = current_tab ();
            if (t == null) return;
            string q = find_entry.get_text ();
            if (q.length == 0) return;
            string rep = replace_entry.get_text ();
            Gtk.TextSearchFlags flags = cb_case.active ? 0 : Gtk.TextSearchFlags.CASE_INSENSITIVE;
            Gtk.TextIter cur, ms, me;
            t.buf.get_start_iter (out cur);
            int count = 0;
            while (cur.forward_search (q, flags, out ms, out me, null)) {
                t.buf.delete (ref ms, ref me);
                t.buf.insert (ref ms, rep, -1);
                cur = ms;
                count++;
            }
            status_left.label = @"Replaced $count occurrence(s)";
        }

        private string[] run_native_picker (string[] extra_args) {
            string[] argv = { "/opt/unity-7.8/bin/unity-file-dialog" };
            foreach (var a in extra_args) argv += a;
            string so = "";
            string se = "";
            int st = 1;
            try {
                Process.spawn_sync (Environment.get_home_dir (), argv, Environ.get (),
                    SpawnFlags.SEARCH_PATH, null, out so, out se, out st);
            } catch (Error e) { return {}; }
            if (st != 0) return {};
            string[] out_paths = {};
            foreach (var ln in so.split ("\n")) {
                string t = ln.strip ();
                if (t.length > 0) out_paths += t;
            }
            return out_paths;
        }

        private void action_open () {
            string[] picked = run_native_picker ({ "--open", "--multiple", "--title", "Open File" });
            if (picked.length > 0) {
                var cur = current_tab ();
                bool first = true;
                foreach (var p in picked) {
                    var f = File.new_for_path (p);
                    if (first && cur != null && cur.file == null && !cur.dirty && cur.get_text ().length == 0) {
                        cur.load_from_file (f);
                    } else {
                        add_tab (f);
                    }
                    first = false;
                }
            }
        }

        private bool action_save (bool save_as) {
            var t = current_tab ();
            if (t == null) return true;
            File? target = save_as ? null : t.file;
            if (target == null) {
                string cur_name = (t.file != null) ? (t.file.get_basename () ?? "Untitled.txt") : "Untitled.txt";
                string cur_dir = (t.file != null && t.file.get_parent () != null && t.file.get_parent ().get_path () != null)
                    ? t.file.get_parent ().get_path () : Environment.get_home_dir ();
                string[] picked = run_native_picker ({ "--save", "--title", "Save File", "--dir", cur_dir, "--filename", cur_name });
                if (picked.length > 0) target = File.new_for_path (picked[0]);
            }
            if (target == null) return false;
            try {
                t.save_to_file (target);
                status_left.label = @"Saved $(target.get_basename ())";
                return true;
            } catch (Error e) {
                var err = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, Gtk.MessageType.ERROR,
                    Gtk.ButtonsType.OK, "Save failed: %s", e.message);
                err.run ();
                err.destroy ();
                return false;
            }
        }

        private bool try_close_tab (NoteTab tab) {
            if (tab.dirty) {
                var dlg = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, Gtk.MessageType.WARNING,
                    Gtk.ButtonsType.NONE, "Save changes to \"%s\" before closing?", tab.display_title ());
                dlg.add_button ("Close Without Saving", Gtk.ResponseType.NO);
                dlg.add_button ("Cancel", Gtk.ResponseType.CANCEL);
                dlg.add_button ("Save", Gtk.ResponseType.YES);
                int r = dlg.run ();
                dlg.destroy ();
                if (r == Gtk.ResponseType.CANCEL) return false;
                if (r == Gtk.ResponseType.YES) {
                    notebook.set_current_page (notebook.page_num (tab));
                    if (!action_save (false)) return false;
                }
            }
            int p = notebook.page_num (tab);
            if (p >= 0) notebook.remove_page (p);
            if (notebook.get_n_pages () == 0) add_tab (null);
            update_window_and_status ();
            return true;
        }

        private bool confirm_close_all () {
            for (int i = notebook.get_n_pages () - 1; i >= 0; i--) {
                var t = notebook.get_nth_page (i) as NoteTab;
                if (t != null && t.dirty) {
                    notebook.set_current_page (i);
                    var dlg = new Gtk.MessageDialog (this, Gtk.DialogFlags.MODAL, Gtk.MessageType.WARNING,
                        Gtk.ButtonsType.NONE, "Save changes to \"%s\" before quitting?", t.display_title ());
                    dlg.add_button ("Discard", Gtk.ResponseType.NO);
                    dlg.add_button ("Cancel", Gtk.ResponseType.CANCEL);
                    dlg.add_button ("Save", Gtk.ResponseType.YES);
                    int r = dlg.run ();
                    dlg.destroy ();
                    if (r == Gtk.ResponseType.CANCEL) return false;
                    if (r == Gtk.ResponseType.YES && !action_save (false)) return false;
                }
            }
            return true;
        }
    }

    public class NotesApp : Gtk.Application {
        private string[] files_to_open;
        public NotesApp (string[] files) {
            Object (application_id: "org.unity78.Notes", flags: ApplicationFlags.NON_UNIQUE);
            files_to_open = files;
        }
        protected override void activate () {
            var w = new NotesWindow (this, files_to_open);
            w.show_all ();
        }
    }

    public static int main (string[] args) {
        string[] files = {};
        for (int i = 1; i < args.length; i++) files += args[i];
        var app = new NotesApp (files);
        return app.run ({ args[0] });
    }
}
